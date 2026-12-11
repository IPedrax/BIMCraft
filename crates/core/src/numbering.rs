//! Marks and numbers: the next free door or window mark, room number, or grid name.

use std::collections::{BTreeMap, HashSet};

use crate::model::{Element, MAX_TEXT, Model};

/// The next in the series `taken` is numbered in: one past its largest number, "1" when there is none.
/// A series is plain numbers ("1", "2") or numbers after a prefix ("P1", "P2", "J-01"); a prefix
/// counts as a series once two marks share it and they outnumber the plain numbers, so a lone "D2"
/// among numbered doors stays an exception. Zero padding is kept ("P09" → "P10"), and the result
/// is never one already taken. A mark longer than a name may be (`MAX_TEXT`) is no part of a series.
/// The next free mark of doors (`door`) or windows.
pub(crate) fn next_mark(m: &Model, door: bool) -> String {
    next_number(m.elements.values().filter_map(|e| match e {
        Element::Door(o) if door => Some(o.mark.as_str()),
        Element::Window(o) if !door => Some(o.mark.as_str()),
        _ => None,
    }))
}

/// The next free room number.
pub(crate) fn next_room_number(m: &Model) -> String {
    next_number(m.elements.values().filter_map(|e| match e {
        Element::Room(r) => Some(r.number.as_str()),
        _ => None,
    }))
}

pub(crate) fn next_number<'a>(taken: impl Iterator<Item = &'a str>) -> String {
    Numbering::new(taken).peek()
}

/// The marks taken, for [`next_number`] asked again and again as they grow by what it gives (an import's doors and rooms):
/// each mark read once as it is taken, not every mark at each.
pub(crate) struct Numbering {
    taken: HashSet<String>,
    /// Each series by its prefix: how many marks it has, its largest number and the width its zero-padded ones keep.
    series: BTreeMap<String, (usize, u64, usize)>,
}

impl Numbering {
    pub(crate) fn new<'a>(taken: impl Iterator<Item = &'a str>) -> Numbering {
        let mut numbering = Numbering { taken: HashSet::new(), series: BTreeMap::new() };
        for t in taken {
            numbering.take(t);
        }
        numbering
    }

    /// `t` taken too.
    pub(crate) fn take(&mut self, t: &str) {
        let t = t.trim();
        self.taken.insert(t.to_string());
        if t.len() > MAX_TEXT {
            return;
        }
        let digits = t.len() - t.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (prefix, number) = t.split_at(t.len() - digits);
        let Ok(n) = number.parse::<u64>() else { return };
        let s = self.series.entry(prefix.to_string()).or_insert((0, 0, 0));
        s.0 += 1;
        s.1 = s.1.max(n);
        if number.len() > 1 && number.starts_with('0') {
            s.2 = s.2.max(digits);
        }
    }

    /// The next number, taken.
    pub(crate) fn next(&mut self) -> String {
        let next = self.peek();
        self.take(&next);
        next
    }

    /// The next number: on in the series most marks are of (numbers alone, unless one with a prefix has more), past every
    /// mark taken.
    fn peek(&self) -> String {
        let plain = self.series.get("").map_or(0, |s| s.0);
        let (prefix, (_, last, width)) = self
            .series
            .iter()
            .filter(|(p, s)| p.is_empty() || (s.0 >= 2 && s.0 > plain))
            .max_by_key(|(p, s)| (s.0, s.1, std::cmp::Reverse(p.as_str())))
            .map_or(("", (0, 0, 0)), |(p, s)| (p.as_str(), *s));
        // A mark longer than a name may be starts no series, so no width passes MAX_TEXT; this keeps it so.
        let width = if prefix.is_empty() { 0 } else { width.min(MAX_TEXT) };
        let mut n = last;
        loop {
            n = n.saturating_add(1);
            let next = format!("{prefix}{n:0width$}");
            if !self.taken.contains(&next) || n == u64::MAX {
                return next;
            }
        }
    }
}
