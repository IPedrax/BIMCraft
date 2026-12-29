//! A structural code's usual limits on the bars `reinforce` makes, as notes: the check asks, it never refuses, and it designs
//! nothing. The limits are the Structural tab's Concrete section of a building code ([`ConcreteRules`]), and one set of checks
//! reads any code's: BIMCraft's library has NBR 6118:2023's (`data/codes/structural/nbr-6118.json`, checked against the
//! standard's text) and EN 1992-1-1:2004's recommended values (`data/codes/structural/eurocode.json`, typed from public guides),
//! over which a country's National Annex is an amendment: check one against your copy before relying on it. Where two codes differ in a formula and not only in a number, the section says
//! which (`ratio_min_fctm`, `ratio_max_each_face`, `stirrup_spacing_thinnest`): the method is here, the numbers never are.
//! Each note cites the code's standard and the item its rule names. A limit that needs what a bar list doesn't hold (shear, the
//! load) is not here. The detailing rules (the computed cover, bond, anchorage, laps and the clear distance between bars) are
//! in [`detailing`](super::detailing), read from the same section.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::detailing::{self, AnchorageRules, BondRules, CoverMethod, CoverRules, LapRules, Row, SpacingRules};
use super::{Bar, Cover, Frame, along};
use crate::model::TOL;
use crate::view3d::P3;

/// The limits bars are checked against: the code's section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcreteRules {
    /// What `reinforce {check}` names and each note cites: `NBR 6118`, `EN 1992-1-1`.
    pub standard: String,
    /// The exposure classes, by the names the code gives them (NBR 6118's I to IV, EN 1992-1-1's X0 to XS3), in order:
    /// `aggressiveness` 1 is the first, and `exposure` names one.
    pub classes: Vec<String>,
    /// The nominal cover (mm) by member (`beam`, `column`, `floor`, `ground`: in contact with the ground), one for each class:
    /// the table `cover`'s method reads, the default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub covers: BTreeMap<String, Vec<f64>>,
    /// How the cover is found: from `covers` (`table`, when left out) or computed (`computed`, and what it reads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<CoverRules>,
    /// The least nominal cover of a member cast on the ground, mm, whatever the class (EN 1992-1-1 4.4.1.3: on blinding).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_least: Option<f64>,
    pub beam: BeamRules,
    pub column: ColumnRules,
    pub floor: FloorRules,
    /// A footing's main bars, where the code has a rule for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footing: Option<FootingRules>,
    /// A footing's mesh on its bottom by a document of its own over the code (Romania's NP 112-2014), where one is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footing_net: Option<NetRules>,
    /// The detailing rules: each optional, and a check a code hasn't the rules of is skipped with a note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bond: Option<BondRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchorage: Option<AnchorageRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lap: Option<LapRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<SpacingRules>,
    /// The item of the code each check cites, by the check: `cover`, `cover_ground`, `beam_ratio`, `beam_skin`,
    /// `beam_stirrup`, `column_bars`, `column_ratio`, `column_spacing`, `column_stirrup`, `floor`, `footing`,
    /// `footing_anchorage`, `spacing`, `anchorage`, `lap`, `lap_bar_max`.
    pub items: BTreeMap<String, String>,
}

/// A beam's limits. A rule a code hasn't is left out, and isn't checked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeamRules {
    /// The most longitudinal steel, a fraction of the section: of all the bars, or of each face's (`ratio_max_each_face`:
    /// the bottom ones and the top ones apart).
    pub ratio_max: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ratio_max_each_face: bool,
    /// The least tension steel, a fraction of the section (of b d with `ratio_min_of_d`, else of b h), and at least
    /// `ratio_min_fctm` fctm / fyk of it where the code has that term; given up to concrete of `ratio_min_fck_max` MPa only,
    /// where the code stops there.
    pub ratio_min: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_min_fctm: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ratio_min_of_d: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_min_fck_max: Option<f64>,
    /// A beam deeper than `skin_from_depth` (mm) wants skin bars of `skin_ratio` of the section on each face, at most
    /// `skin_spacing_max` mm apart: the three together, or none. And at most d / `skin_spacing_d` apart, where the code has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_from_depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_spacing_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_spacing_d: Option<f64>,
    /// Stirrups: the least diameter (mm), at most the width over `stirrup_width_ratio`, at most `stirrup_spacing_d` d and
    /// `stirrup_spacing_max` mm apart, and at least `stirrup_ratio_sqrt_fck` sqrt(fck) / fyk of b s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stirrup_dia_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stirrup_width_ratio: Option<f64>,
    pub stirrup_spacing_d: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stirrup_spacing_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stirrup_ratio_sqrt_fck: Option<f64>,
}

/// A column's limits. A rule a code hasn't is left out, and isn't checked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnRules {
    /// Bars: the least diameter (mm), at most the smaller side over `bar_side_ratio`, the fewest in a rectangular and a round
    /// column.
    pub bar_dia_min: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_side_ratio: Option<f64>,
    pub bars_min_rect: u32,
    pub bars_min_round: u32,
    /// The least and the most steel, fractions of the section.
    pub ratio_min: f64,
    pub ratio_max: f64,
    /// Bars along a face at most `bar_spacing_sides` times the smaller side and `bar_spacing_max` mm apart: both, or neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_spacing_sides: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_spacing_max: Option<f64>,
    /// Stirrups: at least `stirrup_dia_min` mm and the thickest bar's diameter over `stirrup_bar_ratio`; at most
    /// `stirrup_spacing_max` mm, the smaller side and `stirrup_spacing_bars` bar diameters apart, of the thickest bar or, with
    /// `stirrup_spacing_thinnest`, the thinnest.
    pub stirrup_dia_min: f64,
    pub stirrup_bar_ratio: f64,
    pub stirrup_spacing_max: f64,
    pub stirrup_spacing_bars: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stirrup_spacing_thinnest: bool,
}

/// A slab's limits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorRules {
    /// Bars at most the thickness over `bar_thickness_ratio`, where the code has it, and at most `spacing_thickness` times it
    /// and `spacing_max` mm apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_thickness_ratio: Option<f64>,
    pub spacing_thickness: f64,
    pub spacing_max: f64,
    /// Where the code sets a slab's secondary bars apart from its main ones: at most `secondary_spacing_max` mm apart, and at
    /// least `secondary_share` of the main bars' steel a metre; both, or neither. A bar list doesn't say which bars are the main
    /// ones: the lighter layer of a face (less steel a metre than the other) is taken as secondary, and where only that keeps
    /// it from a note the reply's `not_checked` says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_spacing_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_share: Option<f64>,
}

/// A footing's main bars (a strip footing's are the bars across it): the least diameter, mm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootingRules {
    pub bar_dia_min: f64,
}

/// A footing's mesh on its bottom (a strip footing's bars across it), by a document other than the code's standard, which its
/// notes cite: the least diameter, the least and the most distance between the bars' centres (mm), and their ends turned up by
/// `hook_d` times d, the bar's depth under the top, or as far as the top cover lets the hooks reach where that is less.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetRules {
    /// The document and its item, as a note cites them: `NP 112-2014`, `II.6.1.1 (3) a`.
    pub standard: String,
    pub item: String,
    pub bar_dia_min: f64,
    pub spacing_min: f64,
    pub spacing_max: f64,
    pub hook_d: f64,
    /// The item that sends the bars along a strip footing under a concrete wall to other rules, which a bar list can't tell:
    /// said as not checked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub along_item: String,
}

pub(super) fn is_false(b: &bool) -> bool {
    !*b
}

impl crate::codes::Section for ConcreteRules {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Structural;
    const KEY: &'static str = "concrete";
    fn check(&self) -> Result<(), String> {
        if self.standard.trim().is_empty() || self.standard.chars().count() > 64 {
            return Err("concrete: `standard` is what notes cite, 1 to 64 characters".into());
        }
        if self.classes.is_empty() || self.classes.len() > 20 || self.covers.len() > 20 {
            return Err("concrete: 1 to 20 exposure classes, and covers for 20 members at most".into());
        }
        if self.classes.iter().any(|c| c.trim().is_empty() || c.chars().count() > 16) {
            return Err("concrete: a class is named, in 16 characters at most".into());
        }
        for (member, row) in &self.covers {
            if row.len() != self.classes.len() || row.iter().any(|c| !c.is_finite() || !(0.0..=500.0).contains(c)) {
                return Err(format!("concrete: the `{member}` covers are one for each class, from 0 to 500 mm"));
            }
        }
        if self.ground_least.is_some_and(|c| !c.is_finite() || !(0.0..=500.0).contains(&c)) {
            return Err("concrete: `ground_least` is a cover from 0 to 500 mm".into());
        }
        let (b, c, f) = (&self.beam, &self.column, &self.floor);
        let skin = [b.skin_from_depth, b.skin_ratio, b.skin_spacing_max];
        if (skin.iter().any(Option::is_some) && skin.iter().any(Option::is_none))
            || (b.skin_spacing_d.is_some() && b.skin_from_depth.is_none())
        {
            return Err(
                "concrete: a beam's skin rules go together: `skin_from_depth`, `skin_ratio` and `skin_spacing_max`, and `skin_spacing_d` with them"
                    .into(),
            );
        }
        if f.secondary_spacing_max.is_some() != f.secondary_share.is_some() || f.secondary_share.is_some_and(|k| k > 1.0) {
            return Err("concrete: a floor's `secondary_spacing_max` and `secondary_share` go together, the share a fraction".into());
        }
        if c.bar_spacing_sides.is_some() != c.bar_spacing_max.is_some() {
            return Err("concrete: a column's `bar_spacing_sides` and `bar_spacing_max` go together".into());
        }
        let given = [
            b.ratio_min_fctm,
            b.ratio_min_fck_max,
            b.stirrup_dia_min,
            b.stirrup_width_ratio,
            b.stirrup_spacing_max,
            b.stirrup_ratio_sqrt_fck,
            b.skin_spacing_d,
            c.bar_side_ratio,
            c.bar_spacing_sides,
            c.bar_spacing_max,
            f.bar_thickness_ratio,
            f.secondary_spacing_max,
            f.secondary_share,
        ];
        let numbers = [
            b.ratio_max,
            b.ratio_min,
            b.stirrup_spacing_d,
            c.bar_dia_min,
            c.ratio_min,
            c.ratio_max,
            c.stirrup_dia_min,
            c.stirrup_bar_ratio,
            c.stirrup_spacing_max,
            c.stirrup_spacing_bars,
            f.spacing_thickness,
            f.spacing_max,
        ];
        if numbers.iter().chain(skin.iter().chain(given.iter()).flatten()).any(|v| !v.is_finite() || *v <= 0.0 || *v > 100_000.0) {
            return Err("concrete: every limit is a positive number".into());
        }
        if c.bars_min_rect == 0 || c.bars_min_round == 0 || c.bars_min_rect > 1000 || c.bars_min_round > 1000 {
            return Err("concrete: a column's fewest bars are 1 to 1000".into());
        }
        if b.ratio_min > b.ratio_max
            || c.ratio_min > c.ratio_max
            || b.ratio_max > 1.0
            || c.ratio_max > 1.0
            || b.skin_ratio.is_some_and(|r| r > 1.0)
        {
            return Err("concrete: a steel ratio is a fraction of the section, the least no more than the most".into());
        }
        if self.footing.as_ref().is_some_and(|f| !f.bar_dia_min.is_finite() || f.bar_dia_min <= 0.0 || f.bar_dia_min > 100.0) {
            return Err("concrete: a footing's `bar_dia_min` is from 0 to 100 mm".into());
        }
        if let Some(n) = &self.footing_net {
            let numbers = [n.bar_dia_min, n.spacing_min, n.spacing_max, n.hook_d];
            if numbers.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 100_000.0) || n.spacing_min > n.spacing_max || n.hook_d > 10.0 {
                return Err("concrete: a footing's net limits are positive, its least spacing no more than its most".into());
            }
            if [&n.standard, &n.item, &n.along_item].iter().any(|s| s.chars().count() > 64) || n.standard.trim().is_empty() {
                return Err("concrete: a footing net's `standard` is named, and it and its items are 64 characters at most".into());
            }
        }
        detailing::check(
            &self.classes,
            self.cover.as_ref(),
            self.bond.as_ref(),
            self.anchorage.as_ref(),
            self.lap.as_ref(),
            self.spacing.as_ref(),
        )?;
        if self.items.len() > 50 || self.items.iter().any(|(k, v)| k.chars().count() > 64 || v.chars().count() > 64) {
            return Err("concrete: 50 items at most, of 64 characters".into());
        }
        Ok(())
    }
}

/// What the check is told besides the bars: the exposure class (0 for the code's first), the concrete's `fck` and the
/// steel's `fyk` in MPa, the aggregate's largest size `aggregate` (dg, mm), and the code's limits.
pub(super) struct Norm {
    pub class: Option<usize>,
    pub fck: Option<f64>,
    pub fyk: Option<f64>,
    pub aggregate: Option<f64>,
    pub rules: Arc<ConcreteRules>,
}

/// The most notes one host gets.
pub(super) const MAX_NOTES: usize = 24;

/// What a check says of one host: its notes, on what it found off, and apart from them what it couldn't check and why
/// ("spacing's dg term (no aggregate)"), which a dialog shows without staying open for it.
#[derive(Debug, Default)]
pub struct Said {
    pub notes: Vec<String>,
    pub not_checked: Vec<String>,
}

impl Said {
    /// A note on what the check found.
    pub(super) fn push(&mut self, note: String) {
        self.notes.push(note);
    }

    /// What wasn't checked, as `what (why)`, said once.
    pub(super) fn skip(&mut self, what: String) {
        if !self.not_checked.contains(&what) {
            self.not_checked.push(what);
        }
    }

    fn done(mut self) -> Self {
        self.notes.truncate(MAX_NOTES);
        self.not_checked.truncate(MAX_NOTES);
        self
    }
}
/// Slack for comparing a figure with a limit: the limits are exact, so a bar of 4 mm is under 5.
pub(super) const EPS: f64 = 1e-6;

pub(super) fn area(d: f64) -> f64 {
    PI * d * d / 4.0
}

pub(super) fn on<'a>(bars: &'a [Bar], layers: &'a [&str]) -> impl Iterator<Item = &'a Bar> {
    bars.iter().filter(move |b| layers.contains(&b.layer))
}

pub(super) fn steel(bars: &[Bar], layers: &[&str]) -> f64 {
    on(bars, layers).map(|b| area(b.diameter)).sum()
}

pub(super) fn thickest(bars: &[Bar], layers: &[&str]) -> f64 {
    on(bars, layers).map(|b| b.diameter).fold(0.0, f64::max)
}

fn thinnest(bars: &[Bar], layers: &[&str]) -> f64 {
    on(bars, layers).map(|b| b.diameter).reduce(f64::min).unwrap_or(0.0)
}

/// The widest gap between neighbours among `xs`, the ones within `TOL` of each other being one.
pub(super) fn widest(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < TOL);
    xs.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}

/// The closest neighbours among `xs`, the ones within `TOL` of each other being one; none for fewer than two.
fn closest(mut xs: Vec<f64>) -> Option<f64> {
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < TOL);
    xs.windows(2).map(|w| w[1] - w[0]).reduce(f64::min)
}

/// `x` as a percentage, as a note says it: 0.0015 is 0.15, never 0.15000000000000002.
fn pc(x: f64) -> f64 {
    (100.0 * x * 1e9).round() / 1e9
}

/// The concrete's mean tensile strength, MPa, from its characteristic strength (EN 1992-1-1 Table 3.1; NBR 6118:2023 8.2.5
/// has the same): the material's physics, which a code's ratio of it reads.
pub(super) fn fctm(fck: f64) -> f64 {
    if fck <= 50.0 { 0.30 * fck.powf(2.0 / 3.0) } else { 2.12 * (1.0 + (fck + 8.0) / 10.0).ln() }
}

impl Norm {
    /// What a note of check `which` cites: the standard and the item.
    pub(super) fn cite(&self, which: &str) -> String {
        match self.rules.items.get(which) {
            Some(item) => format!("{} {item}", self.rules.standard),
            None => self.rules.standard.clone(),
        }
    }

    /// The concrete's and the steel's strengths, where both were told.
    pub(super) fn strengths(&self) -> Option<(f64, f64)> {
        self.fck.zip(self.fyk)
    }

    /// The nominal cover, mm, for the class and the kind of member: the code's for the class, if one was told, and its
    /// least on the ground for a member cast there; looked up in its table or computed for the bars, as the code says.
    fn cover(&self, kind: &str, ground: bool, cv: &Cover, bars: &[Bar], notes: &mut Said) {
        let r = &self.rules;
        if r.cover.as_ref().is_some_and(|c| c.method == CoverMethod::Computed) {
            return self.cover_computed(kind, ground, cv, bars, notes);
        }
        let member = if r.covers.contains_key(kind) { kind } else { "ground" };
        let table = self.class.and_then(|i| Some((*r.covers.get(member)?.get(i)?, r.classes.get(i)?)));
        let on_ground = if ground { r.ground_least } else { None };
        let least = table.map_or(0.0, |t| t.0).max(on_ground.unwrap_or(0.0));
        if least <= 0.0 {
            return;
        }
        for (face, c) in [("top", cv.top), ("bottom", cv.bottom), ("sides", cv.sides)] {
            if c >= least - EPS {
                continue;
            }
            notes.push(match table {
                Some((t, name)) if t >= least => {
                    format!(
                        "{}: the {kind}'s {face} cover of {c} mm is under the {least} mm the code gives for class {name}",
                        self.cite("cover")
                    )
                }
                _ => format!(
                    "{}: the {kind}'s {face} cover of {c} mm is under the {least} mm least for concrete cast on the ground",
                    self.cite(if r.items.contains_key("cover_ground") { "cover_ground" } else { "cover" })
                ),
            });
        }
    }

    /// A beam `len` long, `w` wide and `h` deep, its bars `bars` in the frame `f`.
    pub(super) fn beam(&self, (len, w, h): (f64, f64, f64), cv: &Cover, f: &Frame, bars: &[Bar]) -> Said {
        let r = &self.rules.beam;
        let mut notes = Said::default();
        self.cover("beam", false, cv, bars, &mut notes);
        let ac = w * h;
        let (all, tension) = (steel(bars, &["bottom", "bent", "top", "skin"]), steel(bars, &["bottom", "bent"]));
        let ratio = self.cite("beam_ratio");
        if r.ratio_max_each_face {
            for (name, a) in [("bottom", tension), ("top", steel(bars, &["top"]))] {
                if a > r.ratio_max * ac {
                    notes.push(format!(
                        "{ratio}: the {name} bars are {:.1} % of the section, over the {} % most",
                        pc(a / ac),
                        pc(r.ratio_max)
                    ));
                }
            }
        } else if all > r.ratio_max * ac {
            notes.push(format!(
                "{ratio}: the longitudinal bars are {:.1} % of the section, over the {} % most",
                pc(all / ac),
                pc(r.ratio_max)
            ));
        }
        let dst = thickest(bars, &["stirrup"]);
        let dl = bars.iter().find(|b| b.layer == "bottom").map_or(0.0, |b| b.diameter);
        let d = h - cv.bottom - dst - dl / 2.0;
        let needs = (r.ratio_min_fctm.is_some() && tension > 0.0) || (r.stirrup_ratio_sqrt_fck.is_some() && dst > 0.0);
        if needs && self.strengths().is_none() {
            notes.skip("least steel and stirrup ratio (no fck, fyk)".into());
        }
        match (r.ratio_min_fck_max, self.fck) {
            (Some(top), Some(c)) if c > top && tension > 0.0 => {
                notes.skip(format!("least steel for C{c} (the code's rules go up to C{top})"));
            }
            _ if tension > 0.0 => match (r.ratio_min_fctm, self.strengths()) {
                (Some(k), Some((c, y))) => {
                    let (of, base) = if r.ratio_min_of_d { ("b d", w * d) } else { ("b h", ac) };
                    let least = (k * fctm(c) / y).max(r.ratio_min) * base;
                    if tension < least - EPS {
                        notes.push(format!(
                            "{ratio}: the bottom bars are {tension:.0} mm2, under the {least:.0} mm2 least ({k} fctm / fyk of {of}, and {} % at least) for C{c} and a d of {d:.0} mm",
                            pc(r.ratio_min)
                        ));
                    }
                }
                (Some(_), None) => {}
                (None, _) => {
                    let base = if r.ratio_min_of_d { w * d } else { ac };
                    if tension < r.ratio_min * base {
                        let upto = r.ratio_min_fck_max.map(|t| format!(" up to C{t}")).unwrap_or_default();
                        notes.push(format!(
                            "{ratio}: the bottom bars are {:.3} % of the section, under the {} % the code gives{upto}",
                            pc(tension / base),
                            pc(r.ratio_min)
                        ));
                    }
                }
            },
            _ => {}
        }
        if let (Some(from), Some(ratio), Some(most)) = (r.skin_from_depth, r.skin_ratio, r.skin_spacing_max)
            && h > from
        {
            let skin = self.cite("beam_skin");
            let per_face = steel(bars, &["skin"]) / 2.0;
            if per_face < ratio * ac - EPS {
                notes.push(format!(
                    "{skin}: a beam over {from} mm deep wants skin bars of {:.2} % of the section on each face, and these have {:.3} %",
                    pc(ratio),
                    pc(per_face / ac)
                ));
            } else {
                let gap = widest(on(bars, &["skin"]).filter_map(|b| b.path.first().map(|p| along(f, f.c, *p))).collect());
                let limit = r.skin_spacing_d.map_or(most, |over_d| (d / over_d).min(most));
                if gap > limit + EPS {
                    notes.push(match r.skin_spacing_d {
                        Some(over_d) => {
                            format!("{skin}: skin bars {gap:.0} mm apart, over the d/{over_d} or {most} mm limit ({limit:.0} mm)")
                        }
                        None => format!("{skin}: skin bars {gap:.0} mm apart, over the {most} mm most"),
                    });
                }
            }
        }
        if dst > 0.0 {
            let stirrup = self.cite("beam_stirrup");
            if let Some(least) = r.stirrup_dia_min
                && dst < least - EPS
            {
                notes.push(format!("{stirrup}: stirrups of {dst} mm are under the {least} mm least"));
            }
            if let Some(k) = r.stirrup_width_ratio
                && dst > w / k + EPS
            {
                notes.push(format!("{stirrup}: stirrups of {dst} mm are over 1/{k} of the beam's width ({:.1} mm)", w / k));
            }
            let gap = widest(on(bars, &["stirrup"]).filter_map(|b| b.path.first().map(|p| along(f, f.a, *p))).collect());
            let (limit, said) = match r.stirrup_spacing_max {
                Some(most) => ((r.stirrup_spacing_d * d).min(most), format!("min({} d, {most})", r.stirrup_spacing_d)),
                None => (r.stirrup_spacing_d * d, format!("{} d", r.stirrup_spacing_d)),
            };
            if gap > limit + EPS {
                notes.push(format!("{stirrup}: stirrups {gap:.0} mm apart, over {said} = {limit:.0} mm (closer where shear is high)"));
            }
            if let (Some(k), Some((c, y))) = (r.stirrup_ratio_sqrt_fck, self.strengths())
                && gap > 0.0
            {
                // Two legs: each stirrup is a closed rectangle.
                let (have, least) = (2.0 * area(dst) / (gap * w), k * c.sqrt() / y);
                if have < least - EPS {
                    notes.push(format!(
                        "{stirrup}: stirrups of {dst} mm {gap:.0} mm apart are {:.3} % of b s, under the {:.3} % least ({k} sqrt(fck) / fyk), counting two legs",
                        100.0 * have,
                        100.0 * least
                    ));
                }
            }
        }
        // Side by side across the beam, at mid-length: the bottom row (the bent-up bars there too) and the top one.
        let row = |layers: &[&str]| -> Row {
            on(bars, layers).filter_map(|b| b.path.get(b.path.len() / 2).map(|p| (along(f, f.b, *p), b.diameter))).collect()
        };
        self.spacing(vec![("bottom", row(&["bottom", "bent"])), ("top", row(&["top"]))], Vec::new(), &mut notes);
        let side = cv.sides + thickest(bars, &["stirrup"]);
        self.ends("beam", (f, len, h), bars, &["bottom", "top", "bent"], side, false, &mut notes);
        notes.done()
    }

    /// A column `len` long and `w` by `d` (`w` across when `round`), its bars `bars` in the frame `f`.
    pub(super) fn column(&self, (len, w, d): (f64, f64, f64), round: bool, cv: &Cover, f: &Frame, bars: &[Bar]) -> Said {
        let r = &self.rules.column;
        let mut notes = Said::default();
        self.cover("column", false, cv, bars, &mut notes);
        let least = if round { w } else { w.min(d) };
        let (dl, thin, n) = (thickest(bars, &["bars"]), thinnest(bars, &["bars"]), on(bars, &["bars"]).count());
        if n > 0 {
            let cite = self.cite("column_bars");
            if thin < r.bar_dia_min - EPS {
                notes.push(format!("{cite}: bars of {thin} mm are under the {} mm least for a column", r.bar_dia_min));
            }
            if let Some(k) = r.bar_side_ratio
                && dl > least / k + EPS
            {
                notes.push(format!("{cite}: bars of {dl} mm are over 1/{k} of the column's smaller side ({:.1} mm)", least / k));
            }
            let fewest = if round { r.bars_min_round } else { r.bars_min_rect };
            if (n as u32) < fewest {
                notes.push(format!(
                    "{cite}: a {} column has at least {fewest} bars, and this has {n}",
                    if round { "round" } else { "rectangular" }
                ));
            }
            let ac = if round { PI * w * w / 4.0 } else { w * d };
            let as_ = steel(bars, &["bars"]);
            let ratio = self.cite("column_ratio");
            if as_ < r.ratio_min * ac - EPS {
                notes.push(format!("{ratio}: the bars are {:.2} % of the section, under the {} % least", pc(as_ / ac), pc(r.ratio_min)));
            } else if as_ > r.ratio_max * ac {
                notes.push(format!("{ratio}: the bars are {:.2} % of the section, over the {} % most", pc(as_ / ac), pc(r.ratio_max)));
            }
            if let (false, Some(sides), Some(most)) = (round, r.bar_spacing_sides, r.bar_spacing_max) {
                // Where a bar stands in the section: its outermost point, since a leg and a jog both go inward.
                let spots: Vec<(f64, f64)> = on(bars, &["bars"])
                    .filter_map(|b| {
                        let at = |p: &P3| (along(f, f.b, *p), along(f, f.c, *p));
                        b.path.iter().map(at).max_by(|p, q| (p.0 * p.0 + p.1 * p.1).total_cmp(&(q.0 * q.0 + q.1 * q.1)))
                    })
                    .collect();
                let (bmax, cmax) =
                    (spots.iter().map(|s| s.0.abs()).fold(0.0, f64::max), spots.iter().map(|s| s.1.abs()).fold(0.0, f64::max));
                let on_c = spots.iter().filter(|s| (s.1.abs() - cmax).abs() < TOL).map(|s| s.0).collect();
                let on_b = spots.iter().filter(|s| (s.0.abs() - bmax).abs() < TOL).map(|s| s.1).collect();
                let (gap, limit) = (widest(on_c).max(widest(on_b)), (sides * least).min(most));
                if gap > limit + EPS {
                    notes
                        .push(format!("{}: bars {gap:.0} mm apart along a face, over the {limit:.0} mm most", self.cite("column_spacing")));
                }
            }
        }
        let dst = thickest(bars, &["stirrup"]);
        if dst > 0.0 {
            let cite = self.cite("column_stirrup");
            let need = r.stirrup_dia_min.max(dl / r.stirrup_bar_ratio);
            if dst < need - EPS {
                notes.push(format!(
                    "{cite}: stirrups of {dst} mm are under the {need} mm least ({} mm, or 1/{} of the bars' diameter)",
                    r.stirrup_dia_min, r.stirrup_bar_ratio
                ));
            }
            let (bar, which) = if r.stirrup_spacing_thinnest { (thin, "smallest") } else { (dl, "") };
            let gap = widest(on(bars, &["stirrup"]).filter_map(|b| b.path.first().map(|p| along(f, f.a, *p))).collect());
            let limit = r.stirrup_spacing_max.min(least).min(r.stirrup_spacing_bars * bar);
            if bar > 0.0 && gap > limit + EPS {
                let which = if which.is_empty() { String::new() } else { format!("{which} ") };
                notes.push(format!(
                    "{cite}: stirrups {gap:.0} mm apart, over min({}, the smaller side, {} {which}bar diameters) = {limit:.0} mm",
                    r.stirrup_spacing_max, r.stirrup_spacing_bars
                ));
            }
        }
        // Where each bar stands in the section, at its base: its outermost point there, before a jog.
        let spots = on(bars, &["bars"])
            .filter_map(|b| {
                let low = b.path.iter().map(|p| along(f, f.a, *p)).fold(f64::INFINITY, f64::min);
                let base = b.path.iter().filter(|p| along(f, f.a, **p) <= low.max(0.0) + TOL);
                let at = |p: &P3| (along(f, f.b, *p), along(f, f.c, *p));
                base.map(at).max_by(|p, q| (p.0 * p.0 + p.1 * p.1).total_cmp(&(q.0 * q.0 + q.1 * q.1))).map(|s| (s, b.diameter))
            })
            .collect();
        self.spacing(Vec::new(), spots, &mut notes);
        let side = cv.sides + thickest(bars, &["stirrup"]);
        self.ends("column", (f, len, 0.0), bars, &["bars"], side, true, &mut notes);
        notes.done()
    }

    /// A floor `thick` mm thick.
    pub(super) fn floor(&self, thick: f64, cv: &Cover, bars: &[Bar]) -> Said {
        let r = &self.rules.floor;
        let cite = self.cite("floor");
        let mut notes = Said::default();
        self.cover("floor", false, cv, bars, &mut notes);
        let dl = bars.iter().map(|b| b.diameter).fold(0.0, f64::max);
        if let Some(k) = r.bar_thickness_ratio
            && dl > thick / k + EPS
        {
            notes.push(format!("{cite}: bars of {dl} mm are over 1/{k} of the slab's thickness ({:.1} mm)", thick / k));
        }
        let limit = (r.spacing_thickness * thick).min(r.spacing_max);
        let across = |name: &str, b: &Bar| b.path.get(b.path.len() / 2).map(|p| if name.ends_with('x') { p[1] } else { p[0] });
        // A layer's steel a metre: its bars' mean area over the mean distance between them, two bars or more.
        let per_metre = |name: &str| {
            let mut xs: Vec<f64> = bars.iter().filter(|b| b.layer == name).filter_map(|b| across(name, b)).collect();
            xs.sort_by(f64::total_cmp);
            xs.dedup_by(|a, b| (*a - *b).abs() < TOL);
            let layer: Vec<f64> = bars.iter().filter(|b| b.layer == name).map(|b| area(b.diameter)).collect();
            let (Some(first), Some(last)) = (xs.first(), xs.last()) else { return None };
            let mean = (last - first) / (xs.len() - 1).max(1) as f64;
            (xs.len() >= 2 && mean > TOL).then(|| layer.iter().sum::<f64>() / layer.len() as f64 * 1000.0 / mean)
        };
        let mut rows = Vec::new();
        for name in ["bottom x", "bottom y", "top x", "top y"] {
            rows.push((name, bars.iter().filter(|b| b.layer == name).filter_map(|b| Some((across(name, b)?, b.diameter))).collect()));
            let gap = widest(bars.iter().filter(|b| b.layer == name).filter_map(|b| across(name, b)).collect());
            let other = if name.ends_with('x') { name.replace(" x", " y") } else { name.replace(" y", " x") };
            // Alike within rounding (a hole that cuts some bars in two) is not lighter.
            let lighter = per_metre(name).zip(per_metre(&other)).filter(|(mine, main)| *mine < *main * (1.0 - EPS));
            if let (Some(most), Some(share), Some((mine, main))) = (r.secondary_spacing_max, r.secondary_share, lighter) {
                if mine < share * main - EPS {
                    notes.push(format!(
                        "{cite}: the {name} bars are {mine:.0} mm2/m, under {} % of the {other} bars' {main:.0} mm2/m, the least for secondary bars",
                        pc(share)
                    ));
                }
                if gap > most + EPS {
                    notes.push(format!("{cite}: the {name} bars are {gap:.0} mm apart, over the {most} mm most for secondary bars"));
                } else if gap > limit + EPS {
                    notes.skip(format!(
                        "the {name} bars' {gap:.0} mm spacing as main bars (lighter than the {other} bars: taken as secondary, {most} mm most)"
                    ));
                }
                continue;
            }
            if gap > limit + EPS {
                notes.push(format!(
                    "{cite}: the {name} bars are {gap:.0} mm apart, over the {limit:.0} mm most ({} h, and {} mm)",
                    r.spacing_thickness, r.spacing_max
                ));
            }
        }
        self.spacing(rows, Vec::new(), &mut notes);
        notes.done()
    }

    /// A footing, cast on the ground: its cover, the clear distance between its bars, its frame `f` (`c` up from its bottom),
    /// `thick` thick.
    pub(super) fn footing(&self, thick: f64, cv: &Cover, f: &Frame, bars: &[Bar]) -> Said {
        let mut notes = Said::default();
        self.cover("footing", true, cv, bars, &mut notes);
        let row = |layer: &str, axis| -> Row {
            on(bars, &[layer]).filter_map(|b| b.path.get(b.path.len() / 2).map(|p| (along(f, axis, *p), b.diameter))).collect()
        };
        self.spacing(vec![("mesh x", row("mesh x", f.b)), ("mesh y", row("mesh y", f.a))], Vec::new(), &mut notes);
        let mesh = [("mesh x", f.b), ("mesh y", f.a)];
        self.main_bars(&mesh, bars, &mut notes);
        self.net(&mesh, (f, thick), cv, bars, &mut notes);
        notes.done()
    }

    /// A strip footing `h` thick, in the frame `f` of its centre line (`a` along it, `b` across, `c` up from mid-height): its
    /// cover, the clear distance between its bars, and its bars across it as a footing's main bars and its mesh.
    pub(super) fn strip(&self, h: f64, cv: &Cover, f: &Frame, bars: &[Bar]) -> Said {
        let mut notes = Said::default();
        self.cover("footing", true, cv, bars, &mut notes);
        let row = |layer: &str, axis| -> Row {
            on(bars, &[layer]).filter_map(|b| b.path.get(b.path.len() / 2).map(|p| (along(f, axis, *p), b.diameter))).collect()
        };
        self.spacing(vec![("transverse", row("transverse", f.a)), ("longitudinal", row("longitudinal", f.b))], Vec::new(), &mut notes);
        let across = [("transverse", f.a)];
        self.main_bars(&across, bars, &mut notes);
        self.net(&across, (f, h / 2.0), cv, bars, &mut notes);
        self.corner_arms(h, f, bars, &mut notes);
        if let Some(n) = &self.rules.footing_net
            && !n.along_item.is_empty()
            && on(bars, &["longitudinal"]).next().is_some()
        {
            notes.skip(format!("the bars along it under a concrete wall ({} {}: a foundation beam's)", n.standard, n.along_item));
        }
        notes.done()
    }

    /// The arms the bars along a strip footing `h` thick bend by in plan into a strip they meet (a leg that doesn't run along
    /// the frame's `a`): each an anchorage in tension in the strip it bends into, checked against lbd with α1 to α5 1 (the
    /// bend is in plan, its cover to the side not known), σsd = fyd.
    fn corner_arms(&self, h: f64, f: &Frame, bars: &[Bar], notes: &mut Said) {
        let a = [f.a[0], f.a[1]];
        let leg = |p: &P3, q: &P3| {
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let l = (dx * dx + dy * dy).sqrt();
            ((dx * a[0] + dy * a[1]).abs() < l * (1.0 - 1e-6) && l > TOL).then_some(l)
        };
        // The shortest arm of each diameter and grade, with its bar's height over the bottom.
        let mut arms: BTreeMap<(u64, String), (f64, f64, f64)> = BTreeMap::new();
        for b in on(bars, &["longitudinal"]) {
            let n = b.path.len();
            if n < 3 {
                continue;
            }
            let height = along(f, f.c, b.path[1]) + h / 2.0;
            for l in [leg(&b.path[0], &b.path[1]), leg(&b.path[n - 2], &b.path[n - 1])].into_iter().flatten() {
                let e = arms.entry(((b.diameter * 1000.0) as u64, b.grade.clone())).or_insert((l, b.diameter, height));
                if l < e.0 {
                    *e = (l, b.diameter, height);
                }
            }
        }
        if arms.is_empty() || self.unchecked("corner arm anchorage", &["bond", "anchorage"], notes) {
            return;
        }
        let Some(r) = self.rules.anchorage.as_ref() else { return };
        for ((_, grade), (l, d, height)) in arms {
            let good = self.good(Some(height), h);
            let Ok(lb) = self.lb_rqd(d, &grade, good) else {
                notes.skip(format!("corner arm anchorage of {d} mm bars of {grade} (no bond factor for their surface)"));
                continue;
            };
            let lbd = lb.max(r.tension_min.of(lb, d));
            if l < lbd - EPS {
                notes.push(format!(
                    "{}: the bars of {d} mm along it bend by a corner arm of {l:.0} mm, under the lbd of {lbd:.0} mm in tension (α1 to α5 1, {} bond, σsd = fyd, C{})",
                    self.cite("anchorage"),
                    if good { "good" } else { "poor" },
                    self.fck.unwrap_or_default()
                ));
            }
        }
    }

    /// A footing's main bars (`layers`, by the axis they're spaced along): the code's least diameter, and their anchorage, which
    /// is found from the soil's pressure and isn't checked.
    fn main_bars(&self, layers: &[(&str, P3)], bars: &[Bar], notes: &mut Said) {
        let Some(r) = &self.rules.footing else { return };
        let names: Vec<&str> = layers.iter().map(|l| l.0).collect();
        if on(bars, &names).next().is_none() {
            return;
        }
        let cite = self.cite("footing");
        for (layer, _) in layers {
            let thin = thinnest(bars, &[layer]);
            if thin > 0.0 && thin < r.bar_dia_min - EPS {
                notes.push(format!(
                    "{cite}: the {layer} bars of {thin} mm are under the {} mm least for a footing's main bars",
                    r.bar_dia_min
                ));
            }
        }
        notes.skip(format!("anchorage of the main bars ({}: from the soil's pressure)", self.cite("footing_anchorage")));
    }

    /// A footing's mesh on its bottom (`layers`, by the axis they're spaced along), by the document over the code that has one:
    /// the least diameter, the distance between the bars' centres, and the hooks, d long or as far as the top cover lets them
    /// reach (`top`, the top face's height on the frame's `c`).
    fn net(&self, layers: &[(&str, P3)], (f, top): (&Frame, f64), cv: &Cover, bars: &[Bar], notes: &mut Said) {
        let Some(n) = &self.rules.footing_net else { return };
        let cite = format!("{} {}", n.standard, n.item);
        // A bar lies at its lowest point; a hook is its first leg, where it has one at each end.
        let low = |b: &Bar| b.path.iter().map(|p| along(f, f.c, *p)).fold(f64::INFINITY, f64::min);
        let hook = |b: &Bar| match b.path.as_slice() {
            [p, q, _, _] => (along(f, f.c, *p) - along(f, f.c, *q)).abs(),
            _ => 0.0,
        };
        let names: Vec<&str> = layers.iter().map(|l| l.0).collect();
        // One hook is turned up for all the layers: it reaches no higher than the top cover lets the highest layer's.
        let room = on(bars, &names).map(|b| top - cv.top - low(b) - b.diameter / 2.0).fold(f64::INFINITY, f64::min);
        for (layer, axis) in layers {
            let one = [*layer];
            let Some(first) = on(bars, &one).next() else { continue };
            let thin = thinnest(bars, &[layer]);
            if thin < n.bar_dia_min - EPS {
                notes.push(format!("{cite}: the {layer} bars of {thin} mm are under the {} mm least", n.bar_dia_min));
            }
            let xs: Vec<f64> = on(bars, &[layer]).filter_map(|b| b.path.get(b.path.len() / 2).map(|p| along(f, *axis, *p))).collect();
            let gap = widest(xs.clone());
            if gap > n.spacing_max + EPS {
                notes.push(format!("{cite}: the {layer} bars are {gap:.0} mm apart, over the {} mm most", n.spacing_max));
            }
            let close = closest(xs);
            if close.is_some_and(|c| c < n.spacing_min - EPS) {
                notes.push(format!(
                    "{cite}: the {layer} bars are {:.0} mm apart, under the {} mm least",
                    close.unwrap_or_default(),
                    n.spacing_min
                ));
            }
            let d = top - low(first);
            let need = (n.hook_d * d).min(room);
            let have = on(bars, &[layer]).map(hook).fold(f64::INFINITY, f64::min);
            let reach =
                if need < n.hook_d * d - EPS { format!(", as far as the top cover lets them: {need:.0} mm") } else { String::new() };
            if have <= EPS {
                notes.push(format!("{cite}: the {layer} bars have no ends turned up; they turn up {need:.0} mm (d = {d:.0} mm{reach})"));
            } else if have < need - EPS {
                notes.push(format!(
                    "{cite}: the {layer} bars' ends turn up {have:.0} mm, under the {need:.0} mm they should (d = {d:.0} mm{reach})"
                ));
            }
        }
    }
}
