//! What a callout across a run of trusses reads, as a framing plan letters it: how many there are, their mark, and how far apart
//! they stand (`(14) T1 TRUSSES @ 24" O.C.`). It is a framing callout ([`crate::framing::tags`]) whose host is the truss: worked out
//! whenever it is drawn, never stored.

use bimcraft_i18n::msg;

use crate::geom::{self, P2};
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::units::Units;

/// Whether truss `id` is a run of them, which a callout may name.
pub fn is_run(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::Truss(t)) if t.run.is_some())
}

/// What a callout from `a` to `b` across truss `id` reads; `?` where it crosses none of its run. None where it isn't a truss.
pub fn text(m: &Model, id: Id, [a, b]: [P2; 2]) -> Option<String> {
    let Some(Element::Truss(t)) = m.elements.get(id) else { return None };
    let worked = super::worked(m, id);
    let Some(Ok(laid)) = worked.as_deref() else { return Some("?".into()) };
    if !laid.places.iter().any(|p| geom::crossing(a, b, p.truss.start, p.truss.end).is_some()) {
        return Some("?".into());
    }
    let mark = t.mark.trim();
    let word = |w: &'static str| m.language.word(w).to_string();
    let n = laid.places.len();
    let Some(by) = t.spacing.filter(|_| t.run.is_some() && n > 1) else {
        return Some(format!("{mark} {}", word(msg!("TRUSS"))).trim().to_string());
    };
    let named = match (mark.is_empty(), t.attach_top.is_some()) {
        (true, true) => word(msg!("ROOF TRUSSES")),
        (true, false) => word(msg!("TRUSSES")),
        (false, _) => format!("{mark} {}", word(msg!("TRUSSES"))),
    };
    // In inches in a project in feet, as framing plans write it.
    let by = if m.units.imperial() { Units::Inches.length(by) } else { m.units.length(by) };
    Some(format!("({n}) {named} @ {by} {}", m.language.word("O.C.")))
}

/// The line a callout of truss `id` takes when none is given: square to its run from the first to the last, a third of the way along
/// them, clear of a ridge. None where they aren't a run.
pub fn span(m: &Model, id: Id) -> Option<[P2; 2]> {
    let worked = super::worked(m, id)?;
    let places = &worked.as_ref().as_ref().ok()?.places;
    let [first, .., last] = places.as_slice() else { return None };
    let at = |p: &super::Placed| p.truss.at(p.truss.span() / 3.0, 0.0);
    Some([at(first), at(last)])
}
