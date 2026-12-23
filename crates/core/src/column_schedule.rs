//! The graphical column schedule: the project's columns drawn side by side against its levels, each under the grid lines it stands at.
//! It is a view of its own that goes on a sheet and prints with it, as a rebar detail is. It holds only what is chosen (the scale, the
//! levels, which columns): [`layout`] works out what it says from the model as it is each time, so a column moved or made longer
//! changes it with no command. [`crate::sheet`]'s `columns` module draws it.
//!
//! Columns that stand over one another at one place are one *stack*, its stretches from the bottom up. A stack's *location* is the
//! two grid lines nearest it that cross, `A-1`, with how far off each it stands: `B(-200)-1(300)`, positive to the north and the east.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::graphics::Graphics;
use crate::model::{Element, Grid, Guid, Id, MAX_TEXT, Model};
use crate::schedule::natural_text;

/// The most graphical column schedules a project holds.
pub const MAX_SCHEDULES: usize = 1_000;
/// The scales it is drawn at, 1 : n.
pub const SCALE: RangeInclusive<f64> = 1.0..=10_000.0;
/// The scale it is made at, 1 : n.
pub const SCALE_DEFAULT: f64 = 100.0;
/// How many columns a row of it may have.
pub const PER_ROW: RangeInclusive<usize> = 1..=200;
/// How many a row has unless told.
pub const PER_ROW_DEFAULT: usize = 12;
/// The most levels it leaves out.
pub const MAX_HIDDEN: usize = 1_000;
/// The most stacks it draws; the rest are counted.
pub const MAX_STACKS: usize = 5_000;
/// A column no further than this from a grid line stands on it, and two columns no further apart than this stand at one place, mm.
const NEAR: f64 = 5.0;
/// Two grid lines cross when the sine of the angle between them is more than this.
const CROSSING: f64 = 0.02;

/// Which columns it lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kinds {
    #[default]
    Structural,
    Architectural,
    Both,
}

impl Kinds {
    pub const ALL: [Kinds; 3] = [Kinds::Structural, Kinds::Architectural, Kinds::Both];

    pub fn name(self) -> &'static str {
        match self {
            Kinds::Structural => "structural",
            Kinds::Architectural => "architectural",
            Kinds::Both => "both",
        }
    }

    pub fn named(text: &str) -> Option<Kinds> {
        Kinds::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(text.trim()))
    }

    fn takes(self, e: &Element) -> bool {
        match e {
            Element::StructuralColumn(_) => self != Kinds::Architectural,
            Element::Column(_) => self != Kinds::Structural,
            _ => false,
        }
    }
}

fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn per_row() -> usize {
    PER_ROW_DEFAULT
}
fn is_per_row(n: &usize) -> bool {
    *n == PER_ROW_DEFAULT
}
fn is_structural(k: &Kinds) -> bool {
    *k == Kinds::Structural
}

/// A graphical column schedule: a view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnSchedule {
    pub name: String,
    /// Heights are drawn at 1 : `scale` unless a viewport says another.
    pub scale: f64,
    #[serde(default, skip_serializing_if = "is_structural")]
    pub kinds: Kinds,
    /// The level it starts at, by GUID; none, from the lowest column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Guid>,
    /// The level it ends at; none, to the highest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Guid>,
    /// The levels it draws no line for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_levels: Vec<Guid>,
    /// Whether places whose columns are alike are drawn once, their locations listed under it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub group: bool,
    /// Whether columns that stand off the grid lines are in it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub off_grid: bool,
    /// How many columns stand side by side before it goes on in another row.
    #[serde(default = "per_row", skip_serializing_if = "is_per_row")]
    pub per_row: usize,
}

impl ColumnSchedule {
    pub fn new(name: String) -> ColumnSchedule {
        ColumnSchedule {
            name,
            scale: SCALE_DEFAULT,
            kinds: Kinds::Structural,
            from: None,
            to: None,
            hidden_levels: Vec::new(),
            group: false,
            off_grid: true,
            per_row: PER_ROW_DEFAULT,
        }
    }

    /// Level `gone` left out of what it names, as the level is deleted.
    pub(crate) fn forget(&mut self, gone: &BTreeSet<Guid>) {
        for l in [&mut self.from, &mut self.to] {
            if l.is_some_and(|g| gone.contains(&g)) {
                *l = None;
            }
        }
        self.hidden_levels.retain(|g| !gone.contains(g));
    }

    /// Whether it names one of `gone`.
    pub(crate) fn names(&self, gone: &BTreeSet<Guid>) -> bool {
        self.from.iter().chain(&self.to).chain(&self.hidden_levels).any(|g| gone.contains(g))
    }
}

/// What the project must hold of one.
pub fn check(m: &Model, who: &str, cs: &ColumnSchedule) -> Result<(), String> {
    if cs.name.trim().is_empty() {
        return Err(format!("{who}: a view needs a name"));
    }
    if cs.name.chars().count() > MAX_TEXT {
        return Err(format!("{who}: its name is longer than {MAX_TEXT} characters"));
    }
    if !(cs.scale.is_finite() && SCALE.contains(&cs.scale)) {
        return Err(format!("{who}: `scale` is {} to {}, not {}", SCALE.start(), SCALE.end(), cs.scale));
    }
    if !PER_ROW.contains(&cs.per_row) {
        return Err(format!("{who}: `per_row` is {} to {}, not {}", PER_ROW.start(), PER_ROW.end(), cs.per_row));
    }
    if cs.hidden_levels.len() > MAX_HIDDEN {
        return Err(format!("{who}: `hidden_levels` lists more than {MAX_HIDDEN} levels"));
    }
    for g in cs.from.iter().chain(&cs.to).chain(&cs.hidden_levels) {
        if m.level(*g).is_none() {
            return Err(format!("{who}: a level it names isn't a level of the project"));
        }
    }
    Ok(())
}

/// A stretch of column in a stack.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub type_name: String,
    /// Heights in the project, mm.
    pub base: f64,
    pub top: f64,
    /// How wide its type is, mm.
    pub width: f64,
    /// The columns drawn as it: one at each of its stack's locations.
    pub ids: Vec<Id>,
}

/// The columns at one place, or at several places alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub locations: Vec<String>,
    /// From the bottom up.
    pub pieces: Vec<Piece>,
}

/// What a graphical column schedule says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The levels it draws a line for: name and elevation, from the bottom up.
    pub levels: Vec<(String, f64)>,
    pub stacks: Vec<Stack>,
    /// The heights it shows, mm.
    pub bottom: f64,
    pub top: f64,
    /// Places left out: off the grid lines when those aren't wanted, or past [`MAX_STACKS`].
    pub left_out: usize,
}

/// Where a place stands by the grid lines, and what puts it in order.
struct Location {
    text: String,
    on_grid: bool,
    names: Option<(String, String)>,
    offsets: (f64, f64),
}

/// A grid line as a location reads it.
struct Line<'a> {
    name: &'a str,
    a: P2,
    b: P2,
    /// Along it, and square to it to the east (or, for a line running east, the north): unit vectors.
    along: P2,
    normal: P2,
}

impl<'a> Line<'a> {
    fn of(g: &'a Grid) -> Option<Line<'a>> {
        let (dx, dy) = (g.end.0 - g.start.0, g.end.1 - g.start.1);
        let len = dx.hypot(dy);
        if !(len.is_finite() && len > 1e-6) {
            return None;
        }
        let along = P2(dx / len, dy / len);
        let n = P2(along.1, -along.0);
        let normal = if n.0 > 1e-9 || (n.0.abs() <= 1e-9 && n.1 > 0.0) { n } else { P2(-n.0, -n.1) };
        Some(Line { name: &g.name, a: g.start, b: g.end, along, normal })
    }

    /// How far off the line `p` stands, signed.
    fn off(&self, p: P2) -> f64 {
        (p.0 - self.a.0) * self.normal.0 + (p.1 - self.a.1) * self.normal.1
    }

    /// How far `p` is from the line as drawn: two lines may lie on one another further on, and the one that reaches `p` names it.
    fn reach(&self, p: P2) -> f64 {
        let t = (p.0 - self.a.0) * self.along.0 + (p.1 - self.a.1) * self.along.1;
        let len = (self.b.0 - self.a.0).hypot(self.b.1 - self.a.1);
        self.off(p).hypot(if t < 0.0 { -t } else { (t - len).max(0.0) })
    }
}

fn located(m: &Model, lines: &[Line<'_>], p: P2) -> Location {
    let mut near: Vec<(f64, &Line<'_>)> = lines.iter().map(|l| (l.reach(p), l)).collect();
    // The nearest first; two as near keep the order of their names.
    near.sort_by(|x, y| {
        if (x.0 - y.0).abs() <= NEAR { Ordering::Equal } else { x.0.total_cmp(&y.0) }.then(natural_text(x.1.name, y.1.name))
    });
    let pair = near.first().and_then(|(_, first)| {
        let crosses = |l: &Line<'_>| (first.along.0 * l.along.1 - first.along.1 * l.along.0).abs() > CROSSING;
        near.iter().map(|(_, l)| *l).find(|l| crosses(l)).map(|second| (*first, second))
    });
    let Some((x, y)) = pair else {
        let text = format!("({}, {})", m.units.length(p.0), m.units.length(p.1));
        return Location { text, on_grid: false, names: None, offsets: (p.0, p.1) };
    };
    // Letters before numbers, `A-1`; of two alike, the one lower in the natural order.
    let digit = |l: &Line<'_>| l.name.starts_with(|c: char| c.is_ascii_digit());
    let (x, y) = if digit(x).cmp(&digit(y)).then(natural_text(x.name, y.name)) == Ordering::Greater { (y, x) } else { (x, y) };
    let one = |l: &Line<'_>| {
        let off = l.off(p);
        if off.abs() <= NEAR { (l.name.to_string(), 0.0) } else { (format!("{}({})", l.name, m.units.length(off)), off) }
    };
    let ((a, da), (b, db)) = (one(x), one(y));
    Location {
        text: format!("{a}-{b}"),
        on_grid: da == 0.0 && db == 0.0,
        names: Some((x.name.to_string(), y.name.to_string())),
        offsets: (da, db),
    }
}

fn in_order(a: &Location, b: &Location) -> Ordering {
    match (&a.names, &b.names) {
        (Some(x), Some(y)) => natural_text(&x.0, &y.0).then_with(|| natural_text(&x.1, &y.1)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
    .then(a.offsets.0.total_cmp(&b.offsets.0))
    .then(a.offsets.1.total_cmp(&b.offsets.1))
}

/// The columns `cs` lists, by place: those within [`NEAR`] of the first one found there stand at it.
fn places<'a>(m: &'a Model, cs: &ColumnSchedule, (low, high): (f64, f64)) -> Vec<(P2, Vec<Piece>)> {
    let main = Graphics::default();
    let mut found: Vec<(P2, Vec<Piece>)> = Vec::new();
    // Places by the cell of a coarse grid they are in, so each column looks at the few near it.
    let mut cells: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    let cell = |x: f64| (x / 1000.0).floor() as i64;
    let mut ids: Vec<Id> = ["structuralcolumn", "column"].iter().flat_map(|c| m.lookup().rare(c).collect::<Vec<_>>()).collect();
    ids.sort_unstable();
    for id in ids {
        let Some(e) = m.elements.get(id).filter(|e| cs.kinds.takes(e) && crate::phasing::option_shown(m, &main, e)) else { continue };
        let Some(col) = e.column() else { continue };
        let (base, top) = m.column_span(e);
        let (base, top) = (base.max(low), top.min(high));
        if !(base.is_finite() && top.is_finite() && top - base > 1.0) {
            continue;
        }
        let width = m.column_type(e).map_or(0.0, |t| t.width);
        let piece = Piece { type_name: col.type_name.clone(), base, top, width, ids: vec![id] };
        let (cx, cy) = (cell(col.at.0), cell(col.at.1));
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (cx.saturating_add(i), cy.saturating_add(j))));
        let at = near
            .filter_map(|c| cells.get(&c))
            .flatten()
            .copied()
            .find(|i| found.get(*i).is_some_and(|(p, _)| (p.0 - col.at.0).hypot(p.1 - col.at.1) <= NEAR));
        match at.and_then(|i| found.get_mut(i)) {
            Some((_, pieces)) => pieces.push(piece),
            None => {
                cells.entry((cx, cy)).or_default().push(found.len());
                found.push((col.at, vec![piece]));
            }
        }
    }
    found
}

/// What `cs` says of the model as it is.
pub fn layout(m: &Model, cs: &ColumnSchedule) -> Layout {
    let height = |g: Option<Guid>| g.and_then(|g| m.level(g)).map(|l| l.elevation);
    let limits = (height(cs.from).unwrap_or(f64::NEG_INFINITY), height(cs.to).unwrap_or(f64::INFINITY));
    let lines: Vec<Line<'_>> = m.elements.values().filter_map(|e| if let Element::Grid(g) = e { Line::of(g) } else { None }).collect();
    let mut stacks: Vec<(Location, Vec<Piece>)> =
        places(m, cs, limits).into_iter().map(|(p, pieces)| (located(m, &lines, p), pieces)).collect();
    let all = stacks.len();
    stacks.retain(|(l, _)| cs.off_grid || l.on_grid);
    stacks.sort_by(|a, b| in_order(&a.0, &b.0));
    let mut out: Vec<Stack> = Vec::new();
    // Places alike, by the type and heights of their stretches to the millimetre.
    let mut alike: BTreeMap<Vec<(String, i64, i64)>, usize> = BTreeMap::new();
    let mut listed = 0;
    for (location, mut pieces) in stacks {
        pieces.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.top.total_cmp(&b.top)).then(a.type_name.cmp(&b.type_name)));
        if cs.group {
            let key = pieces.iter().map(|p| (p.type_name.clone(), p.base.round() as i64, p.top.round() as i64)).collect();
            if let Some(stack) = alike.get(&key).and_then(|i| out.get_mut(*i)) {
                stack.locations.push(location.text);
                stack.pieces.iter_mut().zip(pieces).for_each(|(p, q)| p.ids.extend(q.ids));
                listed += 1;
                continue;
            }
            if out.len() < MAX_STACKS {
                alike.insert(key, out.len());
            }
        }
        if out.len() < MAX_STACKS {
            out.push(Stack { locations: vec![location.text], pieces });
            listed += 1;
        }
    }
    let pieces = || out.iter().flat_map(|s| &s.pieces);
    let low = pieces().map(|p| p.base).fold(f64::INFINITY, f64::min);
    let high = pieces().map(|p| p.top).fold(f64::NEG_INFINITY, f64::max);
    let (bottom, top) = (if limits.0.is_finite() { limits.0 } else { low }, if limits.1.is_finite() { limits.1 } else { high });
    let hidden: BTreeSet<&Guid> = cs.hidden_levels.iter().collect();
    let mut levels: Vec<(String, f64)> = m
        .levels()
        .into_iter()
        .filter(|(id, l)| !hidden.contains(&m.guid(*id)) && l.elevation >= bottom - 1.0 && l.elevation <= top + 1.0)
        .map(|(_, l)| (l.name.clone(), l.elevation))
        .collect();
    levels.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    if out.is_empty() {
        return Layout { levels: Vec::new(), stacks: out, bottom: 0.0, top: 0.0, left_out: all };
    }
    Layout { levels, stacks: out, bottom, top, left_out: all - listed }
}
