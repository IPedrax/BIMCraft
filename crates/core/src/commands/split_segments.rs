//! `split_segments`: a column or a beam of several segments taken apart, each segment an element of its own where it stood, of
//! a type of that one section. The lowest one (a beam's first) stays the element it was, by its id and GUID.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{R, bad, ids_param, only, refuse_pinned};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Column, Element, Model};
use crate::segments::MemberType;

pub(super) fn split_segments(s: &mut Session, p: &Value) -> R {
    let c = "split_segments";
    only(c, p, &["id", "ids"])?;
    let ids = ids_param(c, &s.model, p)?;
    refuse_pinned(c, &s.model, &ids, "split")?;
    for id in &ids {
        let e = s.model.elements.get(*id).ok_or_else(|| bad(c, format!("element {id} doesn't exist")))?;
        if s.model.segment_count(e) < 2 {
            return Err(bad(c, format!("{} {id} is no column or beam of several segments: there is nothing to split", e.category())));
        }
    }
    let mut split = Vec::new();
    let mut all = Vec::new();
    for id in ids {
        let made = apart(s, id).map_err(|e| bad(c, e))?;
        all.extend(made.iter().copied());
        split.push(json!({"id": id, "ids": made}));
    }
    Ok(json!({"ids": all, "split": split}))
}

fn apart(s: &mut Session, id: Id) -> Result<Vec<Id>, String> {
    let m = &s.model;
    let whole = m.elements.get(id).cloned().ok_or("it is gone")?;
    let parts: Vec<Element> = m.member_parts(&whole).into_iter().map(|p| p.into_owned()).collect();
    if parts.is_empty() {
        return Err(format!("element {id} has no segment that stands"));
    }
    let host = m.guid(id);
    let bars: Vec<(Id, usize)> = bars_of(m, host, &parts);
    let system = crate::framing::beams::system_of(m, id);
    let mut made = Vec::new();
    for (k, part) in parts.iter().enumerate() {
        let own = own_type(s, part)?;
        let mut e = part.clone();
        if let Some(col) = e.column_mut() {
            col.type_name.clone_from(&own);
            held(&s.model, &whole, col);
            col.segment = None;
        }
        if let Some(run) = e.run_mut() {
            run.type_name = own;
            run.segment = None;
        }
        // The finish layers one element was given are for a plain section alone.
        if s.model.member_finish_refusal(&e).is_some() {
            match &mut e {
                Element::StructuralColumn(col) => col.compositions.clear(),
                Element::Beam(r) => r.compositions.clear(),
                _ => {}
            }
        }
        let m = s.model_mut();
        if k == 0 {
            m.elements.insert(id, e);
            made.push(id);
        } else {
            made.push(m.insert(e));
        }
    }
    // A beam a framing system laid: its pieces are the system's, in its place, as those an opening cuts it into are.
    if let Some(system) = system
        && let pieces = made.iter().map(|id| s.model.guid(*id)).collect::<Vec<_>>()
        && let Some(Element::FramingSystem(sys)) = s.model_mut().elements.get_mut(system)
        && let Some(at) = sys.members.iter().position(|g| *g == host)
    {
        sys.members.splice(at..=at, pieces);
    }
    // Each bar goes with the segment it is in.
    for (bar, k) in bars {
        let Some(to) = made.get(k).map(|id| s.model.guid(*id)) else { continue };
        if let Some(Element::Rebar(r)) = s.model_mut().elements.get_mut(bar) {
            r.host = Some(to);
        }
    }
    crate::connection::split(s.model_mut(), host, &made);
    Ok(made)
}

/// The name of the type of `part`'s one section: one the project has that is the same, else a new one.
fn own_type(s: &mut Session, part: &Element) -> Result<String, String> {
    let none = || "a segment has no type".to_string();
    let of = part.column().map(|c| c.type_name.clone()).or_else(|| part.run().map(|r| r.type_name.clone())).ok_or_else(none)?;
    let n = part.column().and_then(|c| c.segment).or_else(|| part.run().and_then(|r| r.segment)).map_or(1, |i| usize::from(i) + 1);
    macro_rules! own {
        ($t:expr, $types:expr) => {{
            let mut t = $t.cloned().ok_or_else(none)?;
            t.segments = Vec::new();
            t.length = 0.0;
            // Its name is the piece's type's now, and no segment's.
            let called = std::mem::take(&mut t.segment_name);
            let types = $types;
            if let Some((name, _)) = types.iter().find(|(_, x)| **x == t) {
                return Ok(name.clone());
            }
            let name = free_name(&t, &of, &called, n, types);
            types.insert(name.clone(), t);
            Ok(name)
        }};
    }
    let mut t = s.model.column_type(part).cloned();
    // The line over a plan's cut is the whole type's: each piece keeps it.
    let whole = match part {
        Element::Column(_) => s.model.types.column.get(&of),
        _ => s.model.types.structural_column.get(&of),
    };
    if let (Some(t), Some(whole)) = (&mut t, whole) {
        t.above_cut.clone_from(&whole.above_cut);
    }
    if part.column().is_some() {
        let architectural = matches!(part, Element::Column(_));
        let m = s.model_mut();
        return own!(t.as_ref(), if architectural { &mut m.types.column } else { &mut m.types.structural_column });
    }
    let t = s.model.run_type(part).cloned();
    own!(t.as_ref(), s.model_mut().types.runs.entry("beam".into()).or_default())
}

/// What a segment's type is called: by its stack's type and its own name, where it has one; else a steel one by its section, any
/// other by its place in the stack.
fn free_name<T: MemberType>(t: &T, of: &str, called: &str, n: usize, types: &BTreeMap<String, T>) -> String {
    let steel = t.section().profile.map(|p| p.name.clone()).filter(|p| !p.is_empty());
    let base = if called.is_empty() { steel.unwrap_or_else(|| format!("{of} - {n}")) } else { format!("{of} - {called}") };
    if !types.contains_key(&base) {
        return base;
    }
    (2..).map(|k| format!("{base} ({k})")).find(|x| !types.contains_key(x)).unwrap_or(base)
}

/// Column segment `col` held to the levels the whole of it was: its foot and its head to its neighbours' joints, so what
/// stretched with a level still does.
fn held(m: &Model, whole: &Element, col: &mut Column) {
    let (Some(was), Some(i)) = (whole.column(), col.segment.map(usize::from)) else { return };
    let z = m.elevation(col.level) + col.base_offset;
    let top = z + col.height;
    // A held top another segment's crowded out isn't where it says.
    let level_at = |i: usize, at: f64| -> Option<(Guid, f64)> {
        let t = was.segment_top(i)?;
        let l = t.level?;
        ((m.elevation(l) + t.offset - at).abs() <= 1e-6).then_some((l, t.offset))
    };
    let last = m.segment_count(whole).saturating_sub(1);
    if i == last {
        (col.top_level, col.top_offset) = (was.top_level, was.top_offset);
        if was.top_level.is_some() {
            col.height = was.height;
        }
    } else if let Some((l, offset)) = level_at(i, top) {
        (col.top_level, col.top_offset) = (Some(l), offset);
    }
    if i > 0
        && let Some((l, offset)) = level_at(i - 1, z)
    {
        (col.level, col.base_offset) = (l, offset);
    }
}

/// The bars of `host`, each with the one of `parts` its middle is in, or nearest.
fn bars_of(m: &Model, host: Guid, parts: &[Element]) -> Vec<(Id, usize)> {
    let far = |part: &Element, at: [f64; 3]| -> f64 {
        if part.column().is_some() {
            let (lo, hi) = m.column_span(part);
            return (lo - at[2]).max(at[2] - hi).max(0.0);
        }
        m.member_line(part).windows(2).map(|w| geom::dist_to_segment(P2(at[0], at[1]), w[0], w[1])).fold(f64::INFINITY, f64::min)
    };
    let hosted: BTreeSet<Id> = m.lookup().referrers(&host).collect();
    let mut out = Vec::new();
    for id in hosted {
        let Some(Element::Rebar(r)) = m.elements.get(id).filter(|e| matches!(e, Element::Rebar(r) if r.host == Some(host))) else {
            continue;
        };
        let n = r.path.len().max(1) as f64;
        let mut at = r.path.iter().fold([0.0; 3], |a, p| std::array::from_fn(|k| a[k] + p[k] / n));
        at[2] += m.elevation(r.level);
        let near = parts.iter().enumerate().min_by(|a, b| far(a.1, at).total_cmp(&far(b.1, at)));
        out.extend(near.map(|(k, _)| (id, k)));
    }
    out
}
