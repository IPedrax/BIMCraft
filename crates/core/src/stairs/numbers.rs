//! Stairs by number: Stair 1, Stair 2, each kept as the stair's Mark (`type_mark::MARK`), which tags and schedules read like
//! any other; and the rows of the `stairstorey` schedule, one for each storey a stair climbs.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use super::storeys;
use crate::model::{Element, Id, Model, Stair};
use crate::type_mark;

/// What a stair's number follows until the project says otherwise, in its language.
pub const PREFIX: &str = msg!("Stair");

/// Stair `st`'s mark; none while it has none.
pub fn mark<'a>(m: &'a Model, st: &'a Stair) -> Option<&'a str> {
    let name = type_mark::named(m, type_mark::MARK)?;
    st.params.get(name).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// The model's stairs in the order people number them: from the lowest up, and on one storey from the top of the plan down
/// and from left to right.
fn ordered(m: &Model) -> Vec<Id> {
    let mut all: Vec<(f64, f64, f64, Id)> = m
        .rare("stair")
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Stair(st)) => Some((m.stair_span(st).0, -st.start.1, st.start.0, id)),
            _ => None,
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.cmp(&b.3)));
    all.into_iter().map(|(.., id)| id).collect()
}

/// `mark` as what comes before its number and the number, its zeros kept; none where it ends in none.
fn split(mark: &str) -> Option<(&str, &str)> {
    let digits = mark.chars().rev().take_while(char::is_ascii_digit).count();
    let (before, number) = mark.split_at(mark.len() - digits);
    number.parse::<u64>().ok().map(|_| (before, number))
}

/// The numbers of the series `prefix` among `taken`, to give the next of: the largest there is, and how wide its zeros keep them
/// (after ST-07, ST-08).
struct Series {
    prefix: String,
    last: u64,
    width: usize,
}

impl Series {
    fn of<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> Series {
        let mut out = Series { prefix: prefix.to_string(), last: 0, width: 0 };
        for (_, n) in taken.filter_map(split).filter(|(p, _)| *p == prefix) {
            out.last = out.last.max(n.parse().unwrap_or(0));
            out.width = out.width.max(if n.starts_with('0') { n.len() } else { 0 });
        }
        out
    }

    fn next(&mut self) -> String {
        self.last = self.last.saturating_add(1);
        format!("{}{:0width$}", self.prefix, self.last, width = self.width)
    }
}

/// What the project's stairs' numbers follow: what most of their marks have before the number, else "Stair ".
fn usual(m: &Model) -> String {
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for id in m.rare("stair") {
        if let Some(Element::Stair(st)) = m.elements.get(id)
            && let Some((before, _)) = mark(m, st).and_then(split)
        {
            *held.entry(before).or_default() += 1;
        }
    }
    held.into_iter().max_by_key(|(_, n)| *n).map_or_else(|| format!("{} ", m.language.word(PREFIX)), |(p, _)| p.to_string())
}

/// The marks to give: to the stairs that have none and to each that repeats another's, going on from the largest number there
/// is; or with `again`, to every stair whose number would change, from 1.
pub fn due(m: &Model, prefix: Option<&str>, again: bool) -> Vec<(Id, String)> {
    let prefix = prefix.map_or_else(|| usual(m), String::from);
    // Of two with one number, the one that was there first keeps it: it is the one on the drawings.
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut keep: BTreeSet<Id> = BTreeSet::new();
    if !again {
        let mut oldest = m.rare("stair");
        oldest.sort_unstable();
        for id in oldest {
            if let Some(Element::Stair(st)) = m.elements.get(id)
                && mark(m, st).is_some_and(|k| taken.insert(k.to_string()))
            {
                keep.insert(id);
            }
        }
    }
    let mut series = Series::of(&prefix, taken.iter().map(String::as_str));
    let mut out = Vec::new();
    for id in ordered(m).into_iter().filter(|id| !keep.contains(id)) {
        let to = series.next();
        let same = matches!(m.elements.get(id), Some(Element::Stair(st)) if mark(m, st) == Some(to.as_str()));
        if !same {
            out.push((id, to));
        }
    }
    out
}

/// The numbers for the stairs a command copied, arrayed or placed with a group, which came with the number of one that was in
/// `before`: each the next after it, as a copied door's mark is; and for those that came with none, where the project numbers its
/// stairs. A mark that is no number (`Egress`) is left as it is copied.
pub(crate) fn copied(m: &Model, before: &Model) -> Vec<(Id, String)> {
    let mut new: Vec<Id> = m.rare("stair").into_iter().filter(|id| before.elements.get(*id).is_none()).collect();
    if new.is_empty() {
        return Vec::new();
    }
    new.sort_unstable();
    let marks = |of: &Model| -> BTreeSet<String> {
        let held = of.rare("stair").into_iter().filter_map(|id| match of.elements.get(id) {
            Some(Element::Stair(st)) => mark(of, st).map(String::from),
            _ => None,
        });
        held.collect()
    };
    let (there, taken) = (marks(before), marks(m));
    let mut series: BTreeMap<String, Series> = BTreeMap::new();
    let mut out = Vec::new();
    for id in new {
        let Some(Element::Stair(st)) = m.elements.get(id) else { continue };
        let prefix = match mark(m, st) {
            Some(k) if there.contains(k) => match split(k) {
                Some((prefix, _)) => prefix.to_string(),
                None => continue,
            },
            None if !there.is_empty() => usual(before),
            _ => continue,
        };
        let of = series.entry(prefix.clone()).or_insert_with(|| Series::of(&prefix, taken.iter().map(String::as_str)));
        out.push((id, of.next()));
    }
    out
}

/// Give the stairs `marks`: the project gets its Mark parameter with the first.
pub fn give(m: &mut Model, marks: &[(Id, String)]) -> Result<(), String> {
    if marks.is_empty() {
        return Ok(());
    }
    if type_mark::unset(m, "stair", type_mark::MARK) {
        type_mark::declare(m, "stair", type_mark::MARK)?;
    }
    let name = type_mark::named(m, type_mark::MARK).unwrap_or(type_mark::MARK).to_string();
    if !m.parameters.get(&name).is_some_and(|p| p.categories.iter().any(|c| c == "stair")) {
        return Err(format!("the project's `{name}` isn't a parameter of stairs: add stairs to its categories first"));
    }
    // Each stair's own, in every instance of a group it is in: a core repeated floor by floor holds a stair each.
    if let Some(p) = m.parameters.get_mut(&name).filter(|p| !p.vary_by_group) {
        p.vary_by_group = true;
    }
    for (id, mark) in marks {
        if let Some(Element::Stair(st)) = m.elements.get_mut(*id) {
            st.params.insert(name.clone(), Value::String(mark.clone()));
        }
    }
    Ok(())
}

/// The mark a stair just placed gets, where the project numbers its stairs: none while no other has one.
pub fn placed(m: &Model, id: Id) -> Option<String> {
    let numbered =
        m.rare("stair").into_iter().any(|x| x != id && matches!(m.elements.get(x), Some(Element::Stair(st)) if mark(m, st).is_some()));
    if !numbered {
        return None;
    }
    due(m, None, false).into_iter().find(|(x, _)| *x == id).map(|(_, k)| k)
}

/// A row for each storey each stair climbs, lowest first, the stairs by number (Stair 2 before Stair 10), those with none
/// last: the stair's number, the levels it goes between, and its width,
/// risers and treads there.
pub fn rows(m: &Model) -> Vec<(Id, &Element, Value)> {
    let hundredth = |x: f64| (x * 100.0).round() / 100.0;
    let mut stairs = ordered(m);
    stairs.sort_by_cached_key(|id| {
        let k = match m.elements.get(*id) {
            Some(Element::Stair(st)) => mark(m, st),
            _ => None,
        };
        let (before, n) = k.map_or(("", 0), |k| split(k).map_or((k, 0), |(p, n)| (p, n.parse::<u64>().unwrap_or(0))));
        (k.is_none(), before.to_lowercase(), n)
    });
    let mut out = Vec::new();
    for id in stairs {
        let Some(e @ Element::Stair(st)) = m.elements.get(id) else { continue };
        let climbed = m.storeys(st);
        let layouts = storeys(m, st);
        for (i, ((level, _, rise), (_, l))) in climbed.iter().zip(&layouts).enumerate() {
            let (risers, each, _) = m.flight_of(st, *rise);
            let treads: u32 = l.runs.iter().map(|r| r.risers.saturating_sub(1)).sum();
            let wound = l.pads.iter().filter(|p| p.tread).count();
            out.push((
                id,
                e,
                json!({
                    "id": id, "mark": mark(m, st), "type": st.type_name, "level": level,
                    "top_level": climbed.get(i + 1).map(|n| n.0).or(st.top_level),
                    "width": hundredth(st.width), "height": hundredth(*rise), "risers": risers, "riser_height": hundredth(each),
                    "treads": u64::from(treads) + wound as u64, "tread": hundredth(st.tread),
                    "landings": l.pads.iter().filter(|p| !p.tread).count(),
                }),
            ));
        }
    }
    out
}
