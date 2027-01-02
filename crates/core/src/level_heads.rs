//! Level heads: what stands at the ends of a level's line in a section, an elevation or a callout of one. A level's type
//! says which ends have a head ([`Sides`]); a view may turn either end's on or off for one level, and give it a jog, a step
//! in the line that takes the head up or down clear of its neighbour's. Left and right are as the view is seen. A jog is mm
//! on paper, so it holds at any scale, and the level itself stays where it is: only its head moves.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::elevation_types::{ElevationLettering, LevelSymbol, LevelType};
use crate::ids::{Guid, Key};
use crate::model::{Element, Id, Level, Model};

/// The farthest in from the end of the line a jog starts, mm on paper.
pub const MAX_ALONG: f64 = 300.0;
/// The farthest up or down a jog takes a head, mm on paper.
pub const MAX_UP: f64 = 100.0;
/// How far in from the end of the line a new jog comes to its head's height, mm on paper.
const KNEE: f64 = 5.0;
/// The room a new jog leaves between two heads, mm on paper.
const CLEAR: f64 = 0.8;
/// A jog shorter than this isn't worth its kink, mm on paper: several placed together give a head none where they can.
const HAIR: f64 = 0.5;
/// How far a level's lettering stands off its line, mm on paper.
pub(crate) const GAP: f64 = 0.6;

/// The ends of its line a level type puts a head at, where a view doesn't say otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sides {
    Left,
    #[default]
    Right,
    Both,
}

impl Sides {
    pub fn is_default(&self) -> bool {
        *self == Sides::default()
    }

    /// Whether `end` has a head.
    pub fn has(self, end: End) -> bool {
        matches!((self, end), (Sides::Both, _) | (Sides::Left, End::Left) | (Sides::Right, End::Right))
    }
}

/// An end of a level's line, as the view is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Left,
    Right,
}

impl End {
    pub const ALL: [End; 2] = [End::Left, End::Right];

    pub fn name(self) -> &'static str {
        match self {
            End::Left => "left",
            End::Right => "right",
        }
    }

    /// The way out of the line at it: 1 to the right, -1 to the left.
    pub fn out(self) -> f64 {
        match self {
            End::Left => -1.0,
            End::Right => 1.0,
        }
    }
}

/// A step in a level's line, mm on paper: the line leaves its height `bend` in from its end, comes to its head's height,
/// `up` higher (or lower, negative), `knee` in from it, and runs level to its head.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Jog {
    pub bend: f64,
    pub knee: f64,
    pub up: f64,
}

impl Jog {
    fn check(&self) -> Result<(), String> {
        let along = 0.0..=MAX_ALONG;
        if !(along.contains(&self.knee) && along.contains(&self.bend) && self.knee <= self.bend) {
            return Err(format!(
                "a jog's `bend` and `knee` are mm on paper in from the end of the line, 0 to {MAX_ALONG}, the bend no nearer the end than \
                 the knee, not {} and {}",
                self.bend, self.knee
            ));
        }
        if !(-MAX_UP..=MAX_UP).contains(&self.up) || self.up == 0.0 {
            return Err(format!("a jog's `up` is mm on paper, up to {MAX_UP} above the line or below it (negative), not {}", self.up));
        }
        Ok(())
    }
}

/// What a view says of one end of a datum's line: whether it has a head, and its jog. A level's; a grid's would be the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineEnd {
    /// Whether its head shows; none, as the level's type says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jog: Option<Jog>,
}

impl LineEnd {
    fn is_default(&self) -> bool {
        *self == LineEnd::default()
    }
}

/// Both ends of a level's line in a view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelEnds {
    #[serde(default, skip_serializing_if = "LineEnd::is_default")]
    pub left: LineEnd,
    #[serde(default, skip_serializing_if = "LineEnd::is_default")]
    pub right: LineEnd,
}

impl LevelEnds {
    pub fn end(&self, end: End) -> &LineEnd {
        match end {
            End::Left => &self.left,
            End::Right => &self.right,
        }
    }

    pub fn end_mut(&mut self, end: End) -> &mut LineEnd {
        match end {
            End::Left => &mut self.left,
            End::Right => &mut self.right,
        }
    }

    pub fn is_default(&self) -> bool {
        *self == LevelEnds::default()
    }

    /// Whether `end` has a head, of a level of type `t`.
    pub fn shows(&self, t: &LevelType, end: End) -> bool {
        self.end(end).on.unwrap_or(t.heads.has(end))
    }

    /// The jog drawn at `end`, of a level of type `t`: none where it has no head.
    pub fn jog(&self, t: &LevelType, end: End) -> Option<Jog> {
        self.end(end).jog.filter(|_| self.shows(t, end))
    }
}

/// What a view says of its levels' ends, by level: only of those it changes.
pub type LevelHeads = BTreeMap<Guid, LevelEnds>;

/// What view `e` says of its levels' ends: a section, an elevation or a callout. None of another element.
pub fn of_element(e: &Element) -> Option<&LevelHeads> {
    match e {
        Element::Section(v) | Element::Elevation(v) => Some(&v.level_heads),
        Element::DetailView(v) => Some(&v.level_heads),
        _ => None,
    }
}

/// [`of_element`], to change.
pub fn of_element_mut(e: &mut Element) -> Option<&mut LevelHeads> {
    match e {
        Element::Section(v) | Element::Elevation(v) => Some(&mut v.level_heads),
        Element::DetailView(v) => Some(&mut v.level_heads),
        _ => None,
    }
}

/// View `e`, no longer saying anything of the elements in `gone`.
pub(crate) fn forget(e: &mut Element, gone: &BTreeSet<Guid>) {
    if let Some(heads) = of_element_mut(e) {
        heads.retain(|level, _| !gone.contains(level));
    }
}

/// An error saying what to fix, unless `heads` are of levels of `m`, their jogs in range.
pub(crate) fn check(m: &Model, heads: &LevelHeads) -> Result<(), String> {
    for (&level, ends) in heads {
        let Some(l) = m.level(level) else { return Err(format!("its level heads name {}, which isn't a level", m.shown(level))) };
        for end in End::ALL {
            if let Some(jog) = &ends.end(end).jog {
                jog.check().map_err(|e| format!("level `{}`, its {} end: {e}", l.name, end.name()))?;
            }
        }
    }
    Ok(())
}

/// How far a head of level `l` reaches above the end of its line and below it, mm on paper, in a view at 1 : `scale`.
pub(crate) fn reach(m: &Model, l: &Level, t: &LevelType, scale: f64) -> (f64, f64) {
    if t.symbol == LevelSymbol::AnnotationFamily
        && let Some(placed) = &t.heading.family
        && let Some(family) = m.heading_family(&t.heading)
        && let Ok(values) = m.heading_values(&t.heading, &crate::render::level_values(m, l, scale), &m.level_heading_text(l))
        && let Ok(Some([lo, hi])) = crate::family::annotation::bounds(m, family, &values)
    {
        // A family that doesn't scale with its view is drawn in the model's millimetres.
        let k = if family.scale_with_view { 1.0 } else { 1.0 / scale };
        return (((hi.1 + placed.offset[1]) * k).max(0.0), ((-lo.1 - placed.offset[1]) * k).max(0.0));
    }
    let text = GAP + t.lettering().size;
    let (name, mark) = (t.show_name && t.heading.label.is_none(), t.symbol_size);
    let (above, below) = match t.symbol {
        LevelSymbol::Triangle => (mark, 0.0),
        LevelSymbol::Circle => (mark / 2.0, mark / 2.0),
        LevelSymbol::None | LevelSymbol::AnnotationFamily => (0.0, 0.0),
    };
    (above.max(if name { text } else { 0.0 }), below.max(text))
}

/// A head standing at one end of the levels' lines in a view, mm on paper.
struct Head {
    id: Id,
    guid: Guid,
    /// Its level's height, and how far its jog takes it from there; none where it has no jog.
    z: f64,
    up: Option<f64>,
    above: f64,
    below: f64,
}

/// The heads at `end` in `view`, the lowest level's first, `heads` being what the view says.
fn standing(m: &Model, view: impl Key, end: End, heads: &LevelHeads) -> Vec<Head> {
    let Some(v) = m.section_geometry(view) else { return Vec::new() };
    let look = crate::graphics::Look::of(m, view);
    let scale = crate::graphics::scale_of(m, view);
    let mut all: Vec<Head> = m
        .levels()
        .into_iter()
        .filter(|(id, l)| look.shows(*id) && v.crop.is_none_or(|[lo, hi]| (lo..=hi).contains(&l.elevation)))
        .filter_map(|(id, l)| {
            let (t, guid) = (m.level_type(l), m.guid(id));
            let ends = heads.get(&guid).copied().unwrap_or_default();
            let (above, below) = reach(m, l, &t, scale);
            ends.shows(&t, end).then(|| Head { id, guid, z: l.elevation / scale, up: ends.jog(&t, end).map(|j| j.up), above, below })
        })
        .collect();
    all.sort_by(|a, b| a.z.total_cmp(&b.z).then(a.id.cmp(&b.id)));
    all
}

/// Where the head of level `level` at `end` of its line in `view` may not stand, for each other head there: whether that is of
/// a level over it, and the least and the greatest height over its own line, mm on paper, at which the two would touch.
fn others(m: &Model, view: impl Key, level: impl Key, end: End, heads: &LevelHeads) -> Option<Vec<(bool, f64, f64)>> {
    let (level, l) = (m.elements.id(level)?, m.level(level)?);
    let scale = crate::graphics::scale_of(m, view);
    let (above, below) = reach(m, l, &m.level_type(l), scale);
    let z = l.elevation / scale;
    let taken = standing(m, view, end, heads).into_iter().filter(|o| o.id != level).map(|o| {
        let at = o.z - z + o.up.unwrap_or(0.0);
        (o.z > z, at - o.below - above - CLEAR, at + o.above + below + CLEAR)
    });
    Some(taken.collect())
}

/// Whether `end` of level `level`'s line in `view` has a head that another level's prints on, `heads` being what the view says.
fn overlaps(m: &Model, view: impl Key, level: impl Key, end: End, heads: &LevelHeads) -> bool {
    let Some(l) = m.level(level) else { return false };
    let up = heads.get(&m.guid(level)).and_then(|ends| ends.jog(&m.level_type(l), end)).map_or(0.0, |j| j.up);
    others(m, view, level, end, heads).is_some_and(|all| all.iter().any(|&(_, lo, hi)| up > lo + 1e-6 && up < hi - 1e-6))
}

/// The jog to start with at `end` of level `level` in `view`: the least that takes its head clear of the other heads at that
/// end, away from the nearest; its own height's worth up (or down, where that is taken) when it is clear already.
/// `heads` is what the view says of its levels' ends.
pub fn start_jog(m: &Model, view: impl Key, level: impl Key, end: End, heads: &LevelHeads) -> Option<Jog> {
    let l = m.level(level)?;
    let (above, below) = reach(m, l, &m.level_type(l), crate::graphics::scale_of(m, view));
    let taken = others(m, view, level, end, heads)?;
    let free = |up: f64| !taken.iter().any(|&(_, lo, hi)| up > lo + 1e-6 && up < hi - 1e-6);
    // Best is every head in its level's order: over those of the levels under it, under those of the ones over it.
    let ordered = |up: f64| taken.iter().all(|&(over, lo, hi)| if over { up <= lo + 1e-6 } else { up >= hi - 1e-6 });
    let own = above + below + CLEAR;
    // Just past each of the others, the nearest first; clear already, by its own height.
    let mut tries: Vec<f64> = if free(0.0) { vec![own, -own] } else { Vec::new() };
    let mut past: Vec<f64> = taken.iter().flat_map(|&(_, lo, hi)| [hi, lo]).filter(|up| up.abs() > 1.0).collect();
    past.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
    tries.extend(past);
    let up = tries.iter().find(|up| ordered(**up)).or_else(|| tries.iter().find(|up| free(**up))).copied().unwrap_or(own);
    // Rounded out, to a tenth of a millimetre.
    Some(new_jog(((up.abs() * 10.0 - 1e-6).ceil() / 10.0).clamp(0.1, MAX_UP).copysign(up)))
}

/// A new jog that takes a head `up`, at 45 degrees on paper.
fn new_jog(up: f64) -> Jog {
    Jog { bend: KNEE + up.abs(), knee: KNEE, up }
}

/// Jogs at `end` in `view` for those of `levels` whose heads print on another's, placed together: the heads stay in their
/// levels' order, whichever order `levels` names them in, so no line crosses another. Those that overlap spread evenly about
/// their middle, and a spread that meets the next joins it. A head jogged already, and one of a level not named, stays where
/// it is; between two such with no room for the rest in order, each goes where there is some, as [`start_jog`] finds it.
pub fn spread(m: &Model, view: impl Key, levels: &[Id], end: End, heads: &mut LevelHeads) {
    let all = standing(m, view, end, heads);
    let free = |h: &Head| h.up.is_none() && levels.contains(&h.id);
    // How far apart a head and the next one up stand.
    let pitch = |low: &Head, high: &Head| low.above + high.below + CLEAR;
    let at = |h: &Head| h.z + h.up.unwrap_or(0.0);
    let (mut set, mut tight): (Vec<(Guid, f64)>, Vec<&Head>) = (Vec::new(), Vec::new());
    let mut from = 0;
    while from < all.len() {
        let len = all[from..].iter().take_while(|h| free(h)).count();
        let Some((run, first)) = all.get(from..from + len).and_then(|run| Some((run, run.first()?))) else {
            from += 1;
            continue;
        };
        // Each head's height less the pitches under it: in order and clear when these never fall.
        let mut under = vec![0.0];
        for w in run.windows(2) {
            under.push(under[under.len() - 1] + pitch(&w[0], &w[1]));
        }
        let height = under[under.len() - 1];
        let last = &run[run.len() - 1];
        let lo = all[..from].iter().filter(|h| !free(h)).map(|h| at(h) + pitch(h, first)).fold(f64::NEG_INFINITY, f64::max);
        let hi = all[from + len..].iter().filter(|h| !free(h)).map(|h| at(h) - pitch(last, h) - height).fold(f64::INFINITY, f64::min);
        from += len;
        if lo > hi {
            tight.extend(run);
            continue;
        }
        // The groups, each by how many heads it has and the sum of their heights: one that meets the group under it joins it.
        let mut groups: Vec<(usize, f64)> = Vec::new();
        for (h, under) in run.iter().zip(&under) {
            let mut group = (1, h.z - under);
            while let Some(&(n, sum)) = groups.last()
                && sum / n as f64 >= group.1 / group.0 as f64
            {
                group = (group.0 + n, group.1 + sum);
                groups.pop();
            }
            groups.push(group);
        }
        let mut middles: Vec<(usize, f64)> = groups.iter().map(|&(n, sum)| (n, (sum / n as f64).clamp(lo, hi))).collect();
        // A head a hair off its level stays on it, the rest of its group going with it, where the next groups leave the room.
        let mut first = 0;
        for i in 0..middles.len() {
            let (n, middle) = middles[i];
            let ups = run[first..first + n].iter().zip(&under[first..]).map(|(h, under)| middle + under - h.z);
            let least = ups.min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
            let floor = if i == 0 { lo } else { middles[i - 1].1 };
            let ceiling = middles.get(i + 1).map_or(hi, |next| next.1);
            if least.abs() < HAIR && (floor..=ceiling).contains(&(middle - least)) {
                middles[i].1 = middle - least;
            }
            first += n;
        }
        let middles = middles.into_iter().flat_map(|(n, middle)| std::iter::repeat_n(middle, n));
        let mut ups: Vec<f64> = run.iter().zip(&under).zip(middles).map(|((h, under), middle)| middle + under - h.z).collect();
        // One still off by a hair needs no jog either, or one long enough to see, while it, the next ones and the heads that stay
        // keep some of the room between them.
        for i in 0..run.len() {
            let was = ups[i];
            if was.abs() >= HAIR {
                continue;
            }
            let near = |ups: &[f64], low: usize, high: usize| {
                run[high].z + ups[high] - run[low].z - ups[low] < pitch(&run[low], &run[high]) - HAIR - 1e-6
            };
            let fits = |ups: &[f64]| {
                let middle = run[i].z + ups[i] - under[i];
                (lo - HAIR..=hi + HAIR).contains(&middle) && !(i > 0 && near(ups, i - 1, i)) && !(i + 1 < run.len() && near(ups, i, i + 1))
            };
            for up in [0.0, HAIR.copysign(was), -HAIR.copysign(was), was] {
                ups[i] = up;
                if fits(&ups) {
                    break;
                }
            }
        }
        set.extend(run.iter().zip(ups).map(|(h, up)| (h.guid, up)));
    }
    for (guid, up) in set {
        let up = ((up * 10.0).round() / 10.0).clamp(-MAX_UP, MAX_UP);
        if up != 0.0 {
            heads.entry(guid).or_default().end_mut(end).jog = Some(new_jog(up));
        }
    }
    for h in tight {
        if overlaps(m, view, h.guid, end, heads) {
            let jog = start_jog(m, view, h.guid, end, heads);
            heads.entry(h.guid).or_default().end_mut(end).jog = jog;
        }
    }
}

/// What view `view` says of level `level`'s ends: nothing, where it leaves both to the level's type.
pub fn ends_of(m: &Model, view: impl Key, level: impl Key) -> LevelEnds {
    m.elements.get(view).and_then(of_element).and_then(|h| h.get(&m.guid(level))).copied().unwrap_or_default()
}

/// Whether a head of level `l` stands at `end` of its line in view `view`.
pub fn shows(m: &Model, view: impl Key, level: impl Key, end: End) -> bool {
    let Some(l) = m.level(level) else { return false };
    ends_of(m, view, level).shows(&m.level_type(l), end)
}
