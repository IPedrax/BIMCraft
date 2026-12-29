//! Changes made to a railing by hand, kept with their place along it: on which tread, landing or stretch of its line and how far
//! along that, not the how-manyth part it is. So one stays where it was made when its type's spacing changes, or a part before
//! it goes. And its posts moved, taken out and added one at a time, which its type's rule then lays its balusters out between.

use super::{Part, Stretch, Under};
use crate::model::{PartAt, PlaceOn, RailingPartEdit, RailingPartKind, RailingPlace};

/// How far off a part of a plain stretch may be from where one was changed and be taken for it, where it is the only one, mm.
const NEAR: f64 = 500.0;

/// The place `s` along a line `len` long over `stretches`.
pub(super) fn place(stretches: &[Stretch], len: f64, s: f64) -> RailingPlace {
    let found = stretches.iter().find(|x| s >= x.from - 1e-3 && s < x.to - 1e-3);
    let (on, [host, flight, step], from) = match found.map(|x| (x.under, x.from)) {
        _ if s < 1.0 => (PlaceOn::Start, [0; 3], 0.0),
        _ if s > len - 1.0 => (PlaceOn::End, [0; 3], len),
        Some((Some(Under::Step(h, r, k)), from)) => (PlaceOn::Step, [h, r, k], from),
        Some((Some(Under::Landing(h, p)), from)) => (PlaceOn::Landing, [h, p, 0], from),
        _ => (PlaceOn::Line, [0; 3], 0.0),
    };
    // A hundredth: as fine as anything along a railing is found.
    let along = if matches!(on, PlaceOn::Start | PlaceOn::End) { 0.0 } else { ((s - from) * 100.0).round() / 100.0 };
    RailingPlace { on, host, flight, step, along }
}

/// How far along a line `len` long over `stretches` `at` is; none where what it is on is gone.
pub(super) fn station(at: &RailingPlace, stretches: &[Stretch], len: f64) -> Option<f64> {
    match at.on {
        PlaceOn::Start => Some(0.0),
        PlaceOn::End => Some(len),
        PlaceOn::Line => (-1.0..=len).contains(&at.along).then_some(at.along.max(0.0)),
        PlaceOn::Step | PlaceOn::Landing => {
            let under = match at.on {
                PlaceOn::Step => Under::Step(at.host, at.flight, at.step),
                _ => Under::Landing(at.host, at.flight),
            };
            let x = stretches.iter().find(|x| x.under == Some(under))?;
            Some(x.from + at.along.clamp(0.0, (x.to - x.from).max(0.0)))
        }
    }
}

/// Which part of `there` each of `edits` changes: of its kind and name, the nearest on what it was made on, one edit a part, the
/// nearer edit's. None where there is no such part now: it is kept, and is back when the part is. One with no place (of an older
/// file, before it is given one) goes by its number; a post added by hand is `added`'s, by the edit it is.
pub(super) fn resolved(edits: &[RailingPartEdit], there: &[(PartAt, RailingPlace, Option<usize>)]) -> Vec<Option<PartAt>> {
    let mut out: Vec<Option<PartAt>> = vec![None; edits.len()];
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, e) in edits.iter().enumerate() {
        if e.added {
            out[i] = there.iter().find(|x| x.2 == Some(i)).map(|x| x.0.clone());
            continue;
        }
        let same = |x: &&(PartAt, RailingPlace, Option<usize>)| x.2.is_none() && x.0.kind == e.at.kind && x.0.name == e.at.name;
        let Some(place) = &e.place else {
            out[i] = there.iter().filter(same).find(|x| x.0 == e.at).map(|x| x.0.clone());
            continue;
        };
        let on = |x: &RailingPlace| (x.on, x.host, x.flight, x.step) == (place.on, place.host, place.flight, place.step);
        let near: Vec<(usize, f64)> =
            there.iter().enumerate().filter(|(_, x)| same(x) && on(&x.1)).map(|(k, x)| (k, (x.1.along - place.along).abs())).collect();
        // On a plain stretch, no farther off than half the way to the next one: past the last, nothing is there.
        let gap = |k: usize| {
            let at = there.get(k).map_or(0.0, |x| x.1.along);
            let next = near.iter().filter(|(j, _)| *j != k).filter_map(|(j, _)| there.get(*j)).map(|x| (x.1.along - at).abs());
            next.filter(|d| *d > 1e-3).reduce(f64::min).map_or(NEAR, |d| d / 2.0 + 1.0)
        };
        pairs.extend(near.iter().filter(|(k, d)| place.on != PlaceOn::Line || *d <= gap(*k)).map(|(k, d)| (*d, i, *k)));
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut taken: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    let mut done: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for (_, i, k) in pairs {
        if done.contains(&i) || taken.contains(&k) {
            continue;
        }
        done.insert(i);
        taken.insert(k);
        if let (Some(o), Some(x)) = (out.get_mut(i), there.get(k)) {
            *o = Some(x.0.clone());
        }
    }
    out
}

/// Each part of `made` once: which it is, where, and the edit that added it, if one did.
pub(super) fn listed(made: &[Part]) -> Vec<(PartAt, RailingPlace, Option<usize>)> {
    let mut seen = std::collections::BTreeSet::new();
    made.iter().filter(|p| seen.insert(p.at.clone())).map(|p| (p.at.clone(), p.place, p.added)).collect()
}

/// Which of `edits` changes each part of `made`, by the part it is.
pub fn edits_of(edits: &[RailingPartEdit], made: &[Part]) -> std::collections::BTreeMap<PartAt, usize> {
    if edits.is_empty() {
        return Default::default();
    }
    resolved(edits, &listed(made)).into_iter().enumerate().filter_map(|(i, at)| Some((at?, i))).collect()
}

/// A post where its type or a hand puts it: how far along by the rule, how far along it stands, and what a hand did to it.
pub(super) struct Stand {
    pub rule: f64,
    pub s: f64,
    pub place: RailingPlace,
    pub index: usize,
    pub added: Option<usize>,
    pub gone: bool,
}

/// The posts of part `name` its type's rule stands at `rule` along a line `len` long, as `edits` move them and take them out; and
/// those `edits` add to it, the first of the type's post parts (`others`) taking the ones of parts it no longer has.
pub(super) fn posts(
    edits: &[RailingPartEdit],
    (name, others): (&str, &[&str]),
    rule: &[f64],
    stretches: &[Stretch],
    len: f64,
) -> Vec<Stand> {
    let mut out: Vec<Stand> = rule
        .iter()
        .enumerate()
        .map(|(index, s)| Stand { rule: *s, s: *s, place: place(stretches, len, *s), index, added: None, gone: false })
        .collect();
    if edits.iter().all(|e| e.at.kind != RailingPartKind::Post) {
        return out;
    }
    let at = |index: usize| PartAt { kind: RailingPartKind::Post, name: name.to_string(), index };
    let there: Vec<_> = out.iter().map(|x| (at(x.index), x.place, None)).collect();
    for (e, to) in edits.iter().zip(resolved(edits, &there)).filter(|(e, _)| !e.added) {
        if let Some(x) = to.and_then(|to| out.get_mut(to.index)) {
            x.gone = e.excluded;
            x.s = (x.rule + e.moved).clamp(0.0, len);
        }
    }
    // Numbered after the rule's, each keeping its number while another isn't there.
    let mine = |e: &RailingPartEdit| {
        e.added
            && e.at.kind == RailingPartKind::Post
            && (e.at.name == name || (others.first() == Some(&name) && !others.contains(&e.at.name.as_str())))
    };
    let count = rule.len();
    for (n, (i, e)) in edits.iter().enumerate().filter(|(_, e)| mine(e)).enumerate() {
        let Some(s) = e.place.as_ref().and_then(|p| station(p, stretches, len)) else { continue };
        let s = (s + e.moved).clamp(0.0, len);
        out.push(Stand { rule: s, s, place: place(stretches, len, s), index: count + n, added: Some(i), gone: false });
    }
    out
}
