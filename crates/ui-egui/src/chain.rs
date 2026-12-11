//! Tab's candidates in the project's views: a single line, or the tangent chain of lines it belongs to.
//!
//! [`bimcraft_core::chain`] builds the chain from geometry alone; this module says which elements of a view are lines and
//! which of them may join: only the same category (a detail line never joins a wall), and only what the view draws (hidden
//! categories and elements are not in `drawn`). The family editor builds its own candidates from its reference lines and
//! planes, which are not model elements.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::chain::{
    CHAIN_ANGLE_TOL, CHAIN_JOIN_TOL, CHAIN_MAX, Chain, ChainEnds, ChainLine, ChainPoint, tangent_chain, tangent_chain3d,
};
use bimcraft_core::curves::Curve;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};

use crate::lang::{t, tf};

/// The linear categories a plan or a section chains, each on its own: a line of one never joins a line of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Detail,
    Grid,
    RefPlane,
    Wall,
    Beam,
    Pipe,
    Duct,
    Conduit,
    CableTray,
    RoomSeparator,
}

/// What Tab may light: one line, or a chain of lines with the one the pointer is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Candidate<K> {
    Single { line: K },
    Chain { seed: K, members: Vec<K>, truncated: bool },
}

impl<K: Copy> Candidate<K> {
    pub(crate) fn seed(&self) -> K {
        match self {
            Candidate::Single { line } => *line,
            Candidate::Chain { seed, .. } => *seed,
        }
    }

    pub(crate) fn members(&self) -> Vec<K> {
        match self {
            Candidate::Single { line } => vec![*line],
            Candidate::Chain { members, .. } => members.clone(),
        }
    }

    pub(crate) fn is_chain(&self) -> bool {
        matches!(self, Candidate::Chain { members, .. } if members.len() > 1)
    }

    pub(crate) fn truncated(&self) -> bool {
        matches!(self, Candidate::Chain { truncated: true, .. })
    }
}

/// What the status bar says of one highlighted element: its category and id.
pub(crate) fn element_status(m: &Model, id: Id) -> String {
    match m.elements.get(id) {
        Some(e) => {
            let category = crate::lang::category(e.category(), false);
            let type_name = serde_json::to_value(e).ok().and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string));
            match type_name {
                Some(t) => tf("{}: {} ({})", &[&category, &t, &id.to_string()]),
                None => tf("{} ({})", &[&category, &id.to_string()]),
            }
        }
        None => tf("Element {}", &[&id.to_string()]),
    }
}

/// What the status bar says of a chain of `n` lines, with the key that takes it; a chain cut at the cap says so.
pub(crate) fn status(n: usize, truncated: bool) -> String {
    let chain = if truncated { tf("Chain truncated at {} lines", &[&n.to_string()]) } else { tf("Chain: {} lines", &[&n.to_string()]) };
    format!("{chain} — {}", t("Tab: select the chain, Shift+Tab: previous"))
}

/// The category of an element that a plan chains, if it is one.
pub(crate) fn kind(m: &Model, id: Id) -> Option<Kind> {
    Some(match m.elements.get(id)? {
        Element::DetailLine(_) => Kind::Detail,
        Element::Grid(_) => Kind::Grid,
        Element::RefPlane(_) => Kind::RefPlane,
        Element::Wall(_) => Kind::Wall,
        Element::Beam(_) => Kind::Beam,
        Element::Pipe(_) => Kind::Pipe,
        Element::Duct(_) => Kind::Duct,
        Element::Conduit(_) => Kind::Conduit,
        Element::CableTray(_) => Kind::CableTray,
        Element::RoomSeparator(_) => Kind::RoomSeparator,
        _ => return None,
    })
}

/// A line's ends and the directions its geometry leaves them by in `view` (a plan's), or none when it isn't a line there.
pub(crate) fn ends(m: &Model, view: Id, id: Id) -> Option<ChainEnds> {
    let e = m.elements.get(id)?;
    match e {
        // The view's own, or its parent's showing in it (a dependent view, a renamed level plan).
        Element::DetailLine(l) if m.annotation_in(e, view, l.ceiling) => ChainEnds::of_curve(&l.curve),
        Element::Grid(g) => ChainEnds::of_line(g.start, g.end),
        // In a plan a reference plane's trace is its start and end seen from above.
        Element::RefPlane(p) => ChainEnds::of_line(P2(p.start[0], p.start[1]), P2(p.end[0], p.end[1])),
        Element::Wall(w) => ChainEnds::of_curve(&Curve::arc(w.start, w.end, w.arc)),
        Element::RoomSeparator(r) => ChainEnds::of_line(r.start, r.end),
        Element::Beam(r) | Element::Pipe(r) | Element::Duct(r) | Element::Conduit(r) | Element::CableTray(r) => {
            ChainEnds::of_line(r.start, r.end)
        }
        _ => None,
    }
}

/// Every line of `kind` the view draws: the lines a chain of that category may use.
pub(crate) fn lines(m: &Model, view: Id, want: Kind, drawn: &BTreeSet<Id>) -> Vec<ChainLine<Id>> {
    m.elements
        .iter()
        .filter(|(id, _)| drawn.contains(*id))
        .filter(|(id, _)| kind(m, **id) == Some(want))
        .filter_map(|(id, _)| Some(ChainLine { key: *id, ends: ends(m, view, *id)? }))
        .collect()
}

/// A line's axis in 3D: a wall at its base, a run at its level and offset, a grid or room separator on its level. None for
/// anything that is not a chainable line.
pub(crate) fn axis3d(m: &Model, id: Id) -> Option<ChainEnds<[f64; 3]>> {
    let at = |a: P2, b: P2, z: f64| ChainEnds::of_segment([a.0, a.1, z], [b.0, b.1, z]);
    match m.elements.get(id)? {
        Element::Wall(w) => at(w.start, w.end, m.own_base(w)),
        Element::Grid(g) => at(g.start, g.end, 0.0),
        Element::Beam(r) | Element::Pipe(r) | Element::Duct(r) | Element::Conduit(r) | Element::CableTray(r) => {
            at(r.start, r.end, m.elevation(r.level) + r.offset)
        }
        Element::RoomSeparator(r) => at(r.start, r.end, m.elevation(r.level)),
        _ => None,
    }
}

/// The 3D lines a view may chain: the walls and runs the scene draws, and the grids and separators (drawn as overlays,
/// not as triangles).
pub(crate) fn lines3d(m: &Model, drawn: &BTreeSet<Id>) -> Vec<ChainLine<Id, [f64; 3]>> {
    m.elements
        .iter()
        .filter(|(id, e)| {
            matches!(e, Element::Grid(_) | Element::RoomSeparator(_))
                || matches!(
                    e,
                    Element::Wall(_) | Element::Beam(_) | Element::Pipe(_) | Element::Duct(_) | Element::Conduit(_) | Element::CableTray(_)
                ) && drawn.contains(*id)
        })
        .filter_map(|(id, _)| Some(ChainLine { key: *id, ends: axis3d(m, *id)? }))
        .collect()
}

/// The 3D candidates nearest first, then by category and id.
pub(crate) fn order_3d(m: &Model, near: Vec<(Id, f64)>) -> Vec<Id> {
    let mut near = near;
    near.sort_by(|a, b| a.1.total_cmp(&b.1).then(rank(m, a.0).cmp(&rank(m, b.0))).then(a.0.cmp(&b.0)));
    near.into_iter().map(|(id, _)| id).collect()
}

/// The candidates under the pointer after the first in ТЗ-017's order: nearest first, then by category (walls, grids,
/// planes, detail lines, runs, the rest), then an element whose end is at the cursor before one whose middle is, then by
/// id. The first element stays where it is: it is what a plain click takes, and reordering it would make a click on a
/// door take the wall behind it. `ranked` holds the drawn distance of each element (pixels); an element it does not name
/// (a group) takes the nearest of its members.
pub(crate) fn order_under(m: &Model, view: Id, at: P2, under: Vec<Id>, ranked: &BTreeMap<Id, f64>) -> Vec<Id> {
    let distance = |id: Id| {
        ranked.get(&id).copied().or_else(|| {
            bimcraft_core::groups::members(m, id)
                .into_iter()
                .filter_map(|member| ranked.get(&member).copied())
                .min_by(|a, b| a.total_cmp(b))
        })
    };
    let mut out = under;
    if out.len() < 2 {
        return out;
    }
    out[1..].sort_by(|a, b| {
        let key = |id: Id| {
            let d = distance(id).unwrap_or(f64::INFINITY);
            let at_end = kind(m, id)
                .and_then(|_| ends(m, view, id))
                .is_some_and(|e| at.dist(e.a) <= CHAIN_JOIN_TOL || at.dist(e.b) <= CHAIN_JOIN_TOL);
            (d, rank(m, id), at_end, id)
        };
        let (da, ra, ea, ia) = key(*a);
        let (db, rb, eb, ib) = key(*b);
        da.total_cmp(&db).then(ra.cmp(&rb)).then(ea.cmp(&eb)).then(ia.cmp(&ib))
    });
    out
}

/// A category's place in ТЗ-017's candidate order: walls, grids, planes, detail lines, runs, then anything else.
fn rank(m: &Model, id: Id) -> u8 {
    match kind(m, id) {
        Some(Kind::Wall) => 0,
        Some(Kind::Grid) => 1,
        Some(Kind::RefPlane) => 2,
        Some(Kind::Detail) => 3,
        Some(Kind::Beam | Kind::Pipe | Kind::Duct | Kind::Conduit | Kind::CableTray | Kind::RoomSeparator) => 4,
        None => 5,
    }
}

/// Tab's candidates for everything under the pointer: each line's chain (when it has two or more lines and no earlier
/// chain has the same members) and the line alone, and every other element under it as a single candidate (a door, a
/// window, a group, a dimension). When the nearest element is a line its chain comes first, as ТЗ-052 asks; the
/// elements below it are still reachable. When the nearest is not a line it comes first, as ТЗ-017 asks, and the
/// lines' chains follow their single candidates.
pub(crate) fn plan_candidates(m: &Model, view: Id, under: &[Id], drawn: &BTreeSet<Id>, cap: usize) -> Vec<Candidate<Id>> {
    let mut out: Vec<Candidate<Id>> = Vec::new();
    let mut chains: Vec<Vec<Id>> = Vec::new();
    let mut singles: Vec<Id> = Vec::new();
    let mut kinds: Vec<(Kind, Vec<ChainLine<Id>>)> = Vec::new();
    let first_is_line = under.first().is_some_and(|id| kind(m, *id).is_some());
    // A line under the pointer leads with its chain (ТЗ-052); anything else leads with the element after it, as ТЗ-017
    // has always stepped from what is hovered, and the hovered one itself comes round last.
    let mut ordered: Vec<(Id, bool)> = Vec::new();
    if first_is_line {
        ordered.extend(under.iter().copied().take(64).map(|id| (id, true)));
    } else {
        ordered.extend(under.iter().copied().skip(1).take(63).map(|id| (id, false)));
        if let Some(first) = under.first() {
            ordered.push((*first, false));
        }
    }
    for (seed, chain_first) in ordered {
        let chain = kind(m, seed).and_then(|kind| {
            let entry = match kinds.iter().position(|(k, _)| *k == kind) {
                Some(i) => i,
                None => {
                    kinds.push((kind, lines(m, view, kind, drawn)));
                    kinds.len() - 1
                }
            };
            let list = &kinds[entry].1;
            let at = list.iter().position(|l| l.key == seed)?;
            let chain = tangent_chain(list, at, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
            if chain.members.len() < 2 {
                return None;
            }
            let mut key = chain.members.clone();
            key.sort_unstable();
            key.dedup();
            if chains.contains(&key) {
                return None;
            }
            chains.push(key);
            Some(Candidate::Chain { seed, members: chain.members, truncated: chain.truncated })
        });
        let new_single = !singles.contains(&seed);
        let mut push_single = |out: &mut Vec<Candidate<Id>>| {
            if new_single {
                singles.push(seed);
                out.push(Candidate::Single { line: seed });
            }
        };
        if chain_first {
            if let Some(chain) = chain {
                out.push(chain);
            }
            push_single(&mut out);
        } else {
            push_single(&mut out);
            if let Some(chain) = chain {
                out.push(chain);
            }
        }
        if out.len() >= cap {
            out.truncate(cap);
            break;
        }
    }
    out
}

/// [`plan_candidates`] for any set of lines: a sketch's.
pub(crate) fn candidates<K: Copy + Ord>(under: &[K], cap: usize, lines_for: impl FnMut(K) -> Vec<ChainLine<K>>) -> Vec<Candidate<K>> {
    candidates_with(under, cap, lines_for, |list, at| tangent_chain(list, at, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX))
}

/// [`candidates`] for lines in 3D, a family's reference lines.
pub(crate) fn candidates3d<K: Copy + Ord>(
    under: &[K],
    cap: usize,
    lines_for: impl FnMut(K) -> Vec<ChainLine<K, [f64; 3]>>,
) -> Vec<Candidate<K>> {
    candidates_with(under, cap, lines_for, |list, at| tangent_chain3d(list, at, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX))
}

fn candidates_with<K: Copy + Ord, P: ChainPoint>(
    under: &[K],
    cap: usize,
    mut lines_for: impl FnMut(K) -> Vec<ChainLine<K, P>>,
    build: impl Fn(&[ChainLine<K, P>], usize) -> Chain<K>,
) -> Vec<Candidate<K>> {
    let mut out: Vec<Candidate<K>> = Vec::new();
    let mut chains: Vec<Vec<K>> = Vec::new();
    let mut singles: Vec<K> = Vec::new();
    for seed in under.iter().copied().take(64) {
        let list = lines_for(seed);
        let Some(at) = list.iter().position(|l| l.key == seed) else { continue };
        let chain = build(&list, at);
        if chain.members.len() > 1 {
            let mut key = chain.members.clone();
            key.sort_unstable();
            key.dedup();
            if !chains.contains(&key) {
                chains.push(key);
                out.push(Candidate::Chain { seed, members: chain.members, truncated: chain.truncated });
            }
        }
        if !singles.contains(&seed) {
            singles.push(seed);
            out.push(Candidate::Single { line: seed });
        }
        if out.len() >= cap {
            out.truncate(cap);
            break;
        }
    }
    out
}
