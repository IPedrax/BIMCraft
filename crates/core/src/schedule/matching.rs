//! How a schedule's filters join: all of them, or any, and in groups that join the other way round, which says every
//! `(A or B) and C` and every `(A and B) or C`.

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{Filter, MAX_FIELDS};
use crate::model::Schedule;

/// What a schedule's rows match of its filters. Those of one [`Filter::group`] stand as one filter, and join the other way:
/// where all must hold, any of a group does; where any will do, all of a group must.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    #[default]
    All,
    Any,
}

impl Match {
    pub fn is_all(&self) -> bool {
        *self == Match::All
    }

    /// Whether a row is kept by `filters`, `holds` saying which it matches; one with none is.
    pub fn keeps(self, filters: &[Filter], mut holds: impl FnMut(&Filter) -> bool) -> bool {
        if self == Match::All && filters.iter().all(|f| f.group == 0) {
            return filters.iter().all(holds);
        }
        let mut seen = [false; MAX_FIELDS + 1];
        let mut one = |i: usize, f: &Filter| {
            if f.group == 0 {
                return Some(holds(f));
            }
            // A group is asked once, at its first filter.
            let done = seen.get_mut(usize::from(f.group))?;
            if std::mem::replace(done, true) {
                return None;
            }
            let mut all = filters.iter().skip(i).filter(|x| x.group == f.group);
            Some(match self {
                Match::All => all.any(&mut holds),
                Match::Any => all.all(&mut holds),
            })
        };
        let mut each = filters.iter().enumerate().filter_map(|(i, f)| one(i, f));
        match self {
            Match::All => each.all(|x| x),
            Match::Any => filters.is_empty() || each.any(|x| x),
        }
    }

    /// `filters` with `f` too, which every row left matches: where any will do, it goes with each of them.
    pub fn narrowed(self, filters: &[Filter], f: &Filter) -> Vec<Filter> {
        let mut out = filters.to_vec();
        if self == Match::All || filters.is_empty() {
            out.push(Filter { group: 0, ..f.clone() });
            return out;
        }
        for i in 0..out.len() {
            if out.get(i).is_some_and(|x| x.group == 0) {
                let group = free(&out);
                if let Some(x) = out.get_mut(i) {
                    x.group = group;
                }
            }
        }
        let mut groups: Vec<u8> = out.iter().map(|x| x.group).collect();
        groups.sort_unstable();
        groups.dedup();
        for group in groups {
            let with = Filter { group, ..f.clone() };
            if !out.contains(&with) {
                out.push(with);
            }
        }
        tidy(&mut out);
        out
    }
}

/// The first group none of `filters` is in.
pub fn free(filters: &[Filter]) -> u8 {
    (1..=u8::MAX).find(|g| filters.iter().all(|f| f.group != *g)).unwrap_or(u8::MAX)
}

/// Puts the filters of a group next to one another, where its first is, and takes one alone in its group out of it.
pub fn tidy(filters: &mut Vec<Filter>) {
    let mut left = std::mem::take(filters);
    while !left.is_empty() {
        let mut first = left.remove(0);
        let (with, rest): (Vec<Filter>, Vec<Filter>) = left.into_iter().partition(|f| first.group != 0 && f.group == first.group);
        if with.is_empty() {
            first.group = 0;
        }
        filters.push(first);
        filters.extend(with);
        left = rest;
    }
}

/// Settles how `sc`'s filters join after some are gone: a group left with one filter is none, and with no filters left the next
/// ones must all hold, as a new schedule's.
pub fn settle(sc: &mut Schedule) {
    tidy(&mut sc.filters);
    if sc.filters.is_empty() {
        sc.matching = Match::All;
    }
}

/// Reads a filter's group; null is none.
pub(super) fn group<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    match Value::deserialize(d)? {
        Value::Null => Ok(0),
        v => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| D::Error::custom(format!("a filter's `group` is a whole number, 1 to {MAX_FIELDS}, not {v}"))),
    }
}

/// Whether a filter's group is one there may be.
pub(super) fn sound(filters: &[Filter]) -> Result<(), String> {
    match filters.iter().find(|f| usize::from(f.group) > MAX_FIELDS) {
        Some(f) => Err(format!("filter on `{}`: a group is 1 to {MAX_FIELDS}, not {}", f.field, f.group)),
        None => Ok(()),
    }
}
