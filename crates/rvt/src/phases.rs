//! Phases: the project's phases in their order, and the phase each element was created and demolished in.
//!
//! Found from byte observations of files a user gave (Revit 2024; see "Phases" in `docs/rvt-provenance.md`), each a mini
//! project saved again with one property changed:
//! - **A phase's name entry**: `01 00 00 00`, the phase's `u64` id, a run of `ff`, up to three `00`, a `u32` length in UTF-16
//!   code units, and the name.
//! - **The order**: in the same place after a run of `ff` and its `00`s, a `u32` count of two or more, that many `u64` phase
//!   ids in the project's order, and `ff ff ff ff`.
//! - **An element's phases**: its first reference list, in ascending id order, holds the ids of the phase it was created in
//!   and, if it is demolished, of the phase it is demolished in. A list holds ids only, so which is which is told by the
//!   order: the earlier phase is the one it was created in.
//!
//! Only the 64-bit form (2024 and later) is read; a file whose order is not found keeps every element in the first phase, as
//! before.

use std::collections::BTreeMap;

use bimcraft_core::model::{Element, Id};
use bimcraft_core::phasing::{CREATED, DEMOLISHED};
use serde_json::Value;

use crate::import::{Facts, Import, clip, origin};
use crate::records::{u32_at, u64_at};

/// The most phases a project's order may hold to be read.
const MAX_PHASES: usize = 64;
/// The most UTF-16 code units a phase's name may have to be read.
const MAX_UNITS: usize = 128;
/// The shortest run of `ff` before a name entry or the order.
const MIN_RUN: usize = 16;

/// What the partitions hold of phases, the newest partition's winning.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    names: BTreeMap<u64, (u32, String)>,
    orders: Vec<(u32, Vec<u64>)>,
}

/// The project's phases, in order: each one's id and name.
pub(crate) type Order = Vec<(u64, String)>;

fn name_at(buf: &[u8], at: usize, units: usize) -> Option<String> {
    let bytes = buf.get(at..at.checked_add(units.checked_mul(2)?)?)?;
    let text = String::from_utf16(&bytes.as_chunks::<2>().0.iter().map(|u| u16::from_le_bytes(*u)).collect::<Vec<_>>()).ok()?;
    (!text.trim().is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

/// Reads one inflated partition, number `partition`, into `out`.
pub(crate) fn scan(buf: &[u8], partition: u32, out: &mut Scan) {
    let mut from = 0;
    while let Some(hit) = memchr::memmem::find(buf.get(from..).unwrap_or_default(), &[0xff; MIN_RUN]) {
        let start = from + hit;
        let mut end = start + MIN_RUN;
        while buf.get(end) == Some(&0xff) {
            end += 1;
        }
        from = end;
        // The run is a whole one: what is before it is no `ff`.
        if start > 0 && buf.get(start - 1) == Some(&0xff) {
            continue;
        }
        let zeros = (0..=3).take_while(|k| buf.get(end + k) == Some(&0)).count();
        let at = end + zeros;
        let Some(count) = u32_at(buf, at).and_then(|c| usize::try_from(c).ok()) else { continue };
        // A name entry: `01 00 00 00` and the id before the run, the name after it. Tried first, since the ids of an
        // order can't be told from a name followed by another run of `ff`.
        if (1..=MAX_UNITS).contains(&count)
            && let Some(before) = start.checked_sub(12)
            && u32_at(buf, before) == Some(1)
            && let Some(id) = u64_at(buf, before + 4)
            && let Some(name) = name_at(buf, at + 4, count)
        {
            if out.names.get(&id).is_none_or(|(held, _)| *held <= partition) {
                out.names.insert(id, (partition, name));
            }
            continue;
        }
        // The order: a count, the ids, and `ff ff ff ff`.
        if (2..=MAX_PHASES).contains(&count) {
            let ids: Option<Vec<u64>> = (0..count).map(|k| u64_at(buf, at + 4 + 8 * k)).collect();
            let after = at + 4 + 8 * count;
            if let Some(ids) = ids
                && !ids.contains(&u64::MAX)
                && buf.get(after..after + 4) == Some(&[0xff; 4])
            {
                out.orders.push((partition, ids));
            }
        }
    }
}

/// The project's order: the newest one found whose phases all have names, each one once.
pub(crate) fn order(scan: &Scan) -> Option<Order> {
    scan.orders
        .iter()
        .rev()
        .filter_map(|(partition, ids)| {
            let named: Option<Order> = ids.iter().map(|id| scan.names.get(id).map(|(_, n)| (*id, n.clone()))).collect();
            let named = named?;
            let mut seen_ids: Vec<u64> = ids.clone();
            seen_ids.sort_unstable();
            seen_ids.dedup();
            let mut seen_names: Vec<&str> = named.iter().map(|(_, n)| n.as_str()).collect();
            seen_names.sort_unstable();
            seen_names.dedup();
            (seen_ids.len() == ids.len() && seen_names.len() == ids.len()).then_some((*partition, named))
        })
        .max_by_key(|(partition, _)| *partition)
        .map(|(_, named)| named)
}

/// The places in `order` of the phase an element whose first reference list is `refs` was created in and, if it was
/// demolished, of the phase it was demolished in. None where the list names no phase.
pub(crate) fn of(order: &Order, refs: &[u64]) -> Option<(usize, Option<usize>)> {
    let mut at: Vec<usize> = order.iter().enumerate().filter(|(_, (id, _))| refs.contains(id)).map(|(k, _)| k).collect();
    at.sort_unstable();
    let created = *at.first()?;
    Some((created, at.get(1).copied()))
}

/// Gives the model the file's phases, in their order, and each element made from the file the phases its record names:
/// `Phase Created` where it is not the first phase (a door or window always, so it never only follows its wall), and
/// `Phase Demolished` where it is demolished.
pub(crate) fn apply(cx: &mut Import, f: &Facts, order: Option<&Order>) {
    let Some(order) = order else { return };
    let names: Vec<String> = order.iter().map(|(_, n)| clip(n)).collect();
    let mut distinct = names.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() != names.len() {
        return;
    }
    cx.model.phases = names.clone();
    let made: Vec<(Id, String)> = cx.from.iter().map(|(id, from)| (*id, from.clone())).collect();
    for (id, from) in made {
        let Some((_, Ok(rvt))) = origin(&from) else { continue };
        let Some(r) = f.current.get(&rvt) else { continue };
        let Some((created, demolished)) = of(order, &r.refs) else { continue };
        let opening = matches!(cx.model.elements.get(id), Some(Element::Door(_) | Element::Window(_)));
        let Some(params) = cx.model.elements.get_mut(id).and_then(Element::params_mut) else { continue };
        if (created > 0 || opening)
            && let Some(name) = names.get(created)
        {
            params.insert(CREATED.to_string(), Value::from(name.as_str()));
        }
        if let Some(name) = demolished.and_then(|d| names.get(d)) {
            params.insert(DEMOLISHED.to_string(), Value::from(name.as_str()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(v: u64) -> [u8; 8] {
        v.to_le_bytes()
    }

    /// A partition laid out as the files observed: two name entries and the order, each after a run of `ff`.
    fn partition(names: &[(u64, &str)], order: &[u64]) -> Vec<u8> {
        let mut b = vec![0x11; 40];
        for (id, name) in names {
            b.extend(1u32.to_le_bytes());
            b.extend(q(*id));
            b.extend([0xff; 37]);
            b.extend([0, 0, 0]);
            let units: Vec<u16> = name.encode_utf16().collect();
            b.extend(u32::try_from(units.len()).unwrap_or(0).to_le_bytes());
            b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            b.extend([0x22; 30]);
        }
        b.extend([0xff; 37]);
        b.extend([0, 0, 0]);
        b.extend(u32::try_from(order.len()).unwrap_or(0).to_le_bytes());
        for id in order {
            b.extend(q(*id));
        }
        b.extend([0xff, 0xff, 0xff, 0xff, 0x15, 0x0c]);
        b
    }

    #[test]
    fn the_order_and_the_names_are_read() {
        let buf = partition(&[(0, "Nouvelle construction"), (3, "Existante")], &[3, 0]);
        let mut s = Scan::default();
        scan(&buf, 2, &mut s);
        assert_eq!(order(&s), Some(vec![(3, "Existante".to_string()), (0, "Nouvelle construction".to_string())]));
    }

    #[test]
    fn an_order_whose_phases_have_no_names_is_none() {
        let buf = partition(&[(0, "Nouvelle construction")], &[3, 0]);
        let mut s = Scan::default();
        scan(&buf, 2, &mut s);
        assert_eq!(order(&s), None);
    }

    #[test]
    fn created_is_the_earlier_phase_and_demolished_the_later() {
        let o: Order = vec![(3, "Existante".into()), (0, "Nouvelle construction".into())];
        assert_eq!(of(&o, &[0, 608, 29331, 253235]), Some((1, None)));
        assert_eq!(of(&o, &[3, 608, 29331, 253235]), Some((0, None)));
        assert_eq!(of(&o, &[0, 3, 608, 29331, 253235]), Some((0, Some(1))));
        assert_eq!(of(&o, &[608, 29331]), None);
    }
}
