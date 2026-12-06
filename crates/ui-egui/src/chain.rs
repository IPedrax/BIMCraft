//! Tab's candidates in the project's views: a single line, or the tangent chain of lines it belongs to.
//!
//! [`bimcraft_core::chain`] builds the chain from geometry alone; this module says which elements of a view are lines and
//! which of them may join: only the same category (a detail line never joins a wall), and only what the view draws (hidden
//! categories and elements are not in `drawn`). The family editor builds its own candidates from its reference lines and
//! planes, which are not model elements.

use std::collections::BTreeSet;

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
    match m.elements.get(id)? {
        Element::DetailLine(l) if m.same(l.view, view) => ChainEnds::of_curve(&l.curve),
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

/// Tab's candidates for the lines under the pointer, in order: each line's chain first (when it has two or more lines and
/// no earlier chain has the same members), then the line alone. A chain is built within `seed`'s own category.
pub(crate) fn plan_candidates(m: &Model, view: Id, under: &[Id], drawn: &BTreeSet<Id>, cap: usize) -> Vec<Candidate<Id>> {
    let mut kinds: Vec<(Kind, Vec<ChainLine<Id>>)> = Vec::new();
    candidates(under, cap, |seed| {
        let Some(kind) = kind(m, seed) else { return Vec::new() };
        match kinds.iter().position(|(k, _)| *k == kind) {
            Some(i) => kinds[i].1.clone(),
            None => {
                let list = lines(m, view, kind, drawn);
                kinds.push((kind, list.clone()));
                list
            }
        }
    })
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
