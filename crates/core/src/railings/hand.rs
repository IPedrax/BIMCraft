//! Changes made to a railing by hand, kept with their place along it: on which tread, landing or stretch of its line and how far
//! along that, not the how-manyth part it is. So one stays where it was made when its type's spacing changes, or a part before
//! it goes. And its posts moved, taken out and added one at a time, which its type's rule then lays its balusters out between.

use super::{Part, Stretch, Under};
use crate::model::{PartAt, PlaceOn, RailingPartEdit, RailingPartKind, RailingPlace};

/// How far off a part of a plain stretch may be from where one was changed and be taken for it, where it is the only one, mm.
const NEAR: f64 = 500.0;
/// How far along what they stand on two kinds of post may be apart and be the one post there, mm: on a landing each stands half its
/// own depth in; along a plain line both stand on the very spot.
const SAME: (f64, f64) = (250.0, 1.0);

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
/// file, before it is given one) goes by its number; a post added by hand is `added`'s, by the edit it is. A post taken out or
/// moved where none of its kind stands now is the post of another kind there, unless that one has a change of its own
/// ([`carried`]): the place is what was meant.
pub(crate) fn resolved(edits: &[RailingPartEdit], there: &[(PartAt, RailingPlace, Option<usize>)]) -> Vec<Option<PartAt>> {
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
    let mut take = |pairs: Vec<(f64, usize, usize)>| {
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
    };
    let named: std::collections::BTreeSet<usize> = pairs.iter().map(|x| x.1).collect();
    take(pairs);
    let mut others: Vec<(f64, usize, usize)> = Vec::new();
    for (i, e) in edits.iter().enumerate() {
        let about_place = e.at.kind == RailingPartKind::Post && !e.added && (e.excluded || e.moved != 0.0);
        let Some(at) = e.place.as_ref().filter(|_| about_place && !named.contains(&i)) else { continue };
        let reach = if at.on == PlaceOn::Line { SAME.1 } else { SAME.0 };
        let on = |x: &RailingPlace| (x.on, x.host, x.flight, x.step) == (at.on, at.host, at.flight, at.step);
        let there = there.iter().enumerate().filter(|(_, x)| x.2.is_none() && x.0.kind == e.at.kind && x.0.name != e.at.name && on(&x.1));
        others.extend(there.map(|(k, x)| ((x.1.along - at.along).abs(), i, k)).filter(|x| x.0 <= reach));
    }
    others.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    take(others);
    out
}

/// What of `e` changes the part `at` it was found to be: all of it, or, where that is a post of another kind on its place, that it
/// is taken out and moved. Its height, its material and its values are its own kind's, and wait.
pub fn carried(e: &RailingPartEdit, at: &PartAt) -> RailingPartEdit {
    if e.added || at.name == e.at.name {
        return RailingPartEdit { at: at.clone(), ..e.clone() };
    }
    RailingPartEdit { id: e.id, guid: e.guid, at: at.clone(), place: e.place, moved: e.moved, excluded: e.excluded, ..Default::default() }
}

/// Whether some of `e`, found to be the part `at`, waits for a post of its own kind there.
pub fn waits(e: &RailingPartEdit, at: &PartAt) -> bool {
    let rest = RailingPartEdit { moved: 0.0, excluded: false, ..e.clone() };
    !e.added && at.name != e.at.name && !rest.is_empty()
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

/// The posts each of the `kinds` of post (its name, and where its type's rule stands it along a line `len` long) has, as `edits` move
/// them and take them out; and those `edits` add to it, the first of `names` taking the ones of kinds the type no longer has.
pub(super) fn posts(
    edits: &[RailingPartEdit],
    kinds: &[(&str, Vec<f64>)],
    names: &[&str],
    stretches: &[Stretch],
    len: f64,
) -> Vec<Vec<Stand>> {
    let stand = |(index, s): (usize, &f64)| Stand { rule: *s, s: *s, place: place(stretches, len, *s), index, added: None, gone: false };
    let mut all: Vec<Vec<Stand>> = kinds.iter().map(|(_, rule)| rule.iter().enumerate().map(stand).collect()).collect();
    if edits.iter().all(|e| e.at.kind != RailingPartKind::Post) {
        return all;
    }
    let at = |name: &str, index: usize| PartAt { kind: RailingPartKind::Post, name: name.to_string(), index };
    let there: Vec<_> = kinds.iter().zip(&all).flat_map(|((name, _), of)| of.iter().map(|x| (at(name, x.index), x.place, None))).collect();
    let found = resolved(edits, &there);
    for ((name, rule), out) in kinds.iter().zip(&mut all) {
        for (e, to) in edits.iter().zip(&found).filter(|(e, _)| !e.added) {
            if let Some(x) = to.as_ref().filter(|to| to.name == *name).and_then(|to| out.get_mut(to.index)) {
                x.gone = e.excluded;
                x.s = (x.rule + e.moved).clamp(0.0, len);
            }
        }
        add(out, edits, (name, names), rule.len(), stretches, len);
    }
    all
}

/// Puts the posts `edits` add to the kind `name` in `out`, numbered after the `count` its rule stands.
fn add(out: &mut Vec<Stand>, edits: &[RailingPartEdit], (name, others): (&str, &[&str]), count: usize, stretches: &[Stretch], len: f64) {
    // Each keeping its number while another isn't there.
    let mine = |e: &RailingPartEdit| {
        e.added
            && e.at.kind == RailingPartKind::Post
            && (e.at.name == name || (others.first() == Some(&name) && !others.contains(&e.at.name.as_str())))
    };
    for (n, (i, e)) in edits.iter().enumerate().filter(|(_, e)| mine(e)).enumerate() {
        let Some(s) = e.place.as_ref().and_then(|p| station(p, stretches, len)) else { continue };
        let s = (s + e.moved).clamp(0.0, len);
        out.push(Stand { rule: s, s, place: place(stretches, len, s), index: count + n, added: Some(i), gone: false });
    }
}
