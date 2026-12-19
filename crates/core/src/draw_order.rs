//! Draw order among a view's detail elements, as Revit's Arrange panel (Bring to Front, Send to Back, Bring Forward, Send
//! Backward): detail items, detail lines (insulation and revision clouds among them), filled and masking regions, and
//! repeating details, each with an `order` in its view. They all draw over the model; text, tags, dimensions and Generic
//! Annotation stay over them, outside the stack ([detail items]).
//!
//! A view whose detail elements all have order 0 draws as it always has: its regions first, then the rest by id. `arrange`
//! numbers the view's whole stack below 0 (the lowest at minus the count, the highest at -1), so what is placed after it, at
//! 0, comes in on top, as a new detail element does in Revit.
//!
//! [detail items]: ../../../docs/areas/detail-items.md

use serde_json::{Value, json};

use crate::ids::Guid;
use crate::model::{Element, Id, Model};

/// The most an `order` may be either side of 0, and the most detail elements one view's stack may number.
pub const MAX_ORDER: i32 = 1_000_000;

/// Where an element stands in a view's stack: its view, whether in the plan's reflected ceiling plan, its order, and its
/// rank among those of one order (regions under the rest, as a view draws them without an order). None for what isn't
/// in a stack.
pub fn stacked(m: &Model, e: &Element) -> Option<(Guid, bool, i32, u8)> {
    match e {
        Element::FilledRegion(r) => Some((r.view, r.ceiling, r.order, 0)),
        Element::DetailLine(l) => Some((l.view, l.ceiling, l.order, 1)),
        Element::RepeatingDetail(r) => Some((r.view, false, r.order, 1)),
        Element::Annotation(a) if m.families.get(&a.family).is_some_and(|f| f.is_detail_item()) => Some((a.view, false, a.order, 1)),
        _ => None,
    }
}

/// An element's `order`, whatever its kind: 0 for one that has none.
pub fn order(e: &Element) -> i32 {
    match e {
        Element::FilledRegion(r) => r.order,
        Element::DetailLine(l) => l.order,
        Element::RepeatingDetail(r) => r.order,
        Element::Annotation(a) => a.order,
        _ => 0,
    }
}

fn set_order(e: &mut Element, to: i32) {
    match e {
        Element::FilledRegion(r) => r.order = to,
        Element::DetailLine(l) => l.order = to,
        Element::RepeatingDetail(r) => r.order = to,
        Element::Annotation(a) => a.order = to,
        _ => {}
    }
}

/// Whether any of `items` stands in a stack with an order other than 0: then a view draws its detail elements in their
/// order ([`sort`]) rather than as it always has.
pub fn arranged<'a>(m: &Model, items: impl IntoIterator<Item = (Id, &'a Element)>) -> bool {
    items.into_iter().any(|(_, e)| stacked(m, e).is_some_and(|(_, _, o, _)| o != 0))
}

/// Where an element sorts in its view's stack: its order, its rank, its id.
type Place = (i32, u8, Id);

/// The detail elements of `items`, bottom first: by order, then regions under the rest, then by id.
pub fn sort<'a>(m: &Model, items: impl IntoIterator<Item = (Id, &'a Element)>) -> Vec<(Id, &'a Element)> {
    let mut out: Vec<(Place, (Id, &'a Element))> =
        items.into_iter().filter_map(|(id, e)| stacked(m, e).map(|(_, _, o, r)| ((o, r, id), (id, e)))).collect();
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, item)| item).collect()
}

/// What `to` moves the selection to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Front,
    Back,
    Forward,
    Backward,
}

/// `arrange {ids, to}`.
pub(crate) fn arrange(s: &mut crate::engine::Session, p: &Value) -> Result<Value, String> {
    let c = "arrange";
    let bad = |msg: String| format!("{c}: {msg}");
    crate::commands::only(c, p, &["ids", "id", "to"])?;
    let to = match p.get("to").and_then(Value::as_str) {
        Some("front") => To::Front,
        Some("back") => To::Back,
        Some("forward") => To::Forward,
        Some("backward") => To::Backward,
        _ => return Err(bad("`to` is required: front, back, forward or backward".into())),
    };
    let m = &s.model;
    let ids = crate::commands::ids_param(c, m, p)?;
    let mut place: Option<(Guid, bool)> = None;
    for id in &ids {
        let Some(e) = m.elements.get(*id) else { return Err(bad(format!("no element {id}"))) };
        let Some((view, ceiling, _, _)) = stacked(m, e) else {
            return Err(bad(format!(
                "{id} is a {}: draw order is for detail items, detail lines, filled regions and repeating details",
                e.category()
            )));
        };
        match place {
            None => place = Some((view, ceiling)),
            Some(p) if p == (view, ceiling) => {}
            Some(_) => return Err(bad(format!("{id} is in another view: draw order is among one view's detail elements"))),
        }
    }
    let Some((view, ceiling)) = place else { return Err(bad("`ids` lists no element".into())) };
    if m.sheet(view).is_some() {
        return Err(bad("draw order on a sheet isn't kept yet: it is among a view's detail elements".into()));
    }
    let stack: Vec<Id> = sort(
        m,
        // What is drawn in the view points at it: the lookup has them, never a walk of every element.
        m.lookup()
            .referrers(&view)
            .filter_map(|id| Some((id, m.elements.get(id)?)))
            .filter(|(_, e)| stacked(m, e).is_some_and(|(v, c, _, _)| (v, c) == (view, ceiling))),
    )
    .into_iter()
    .map(|(id, _)| id)
    .collect();
    if stack.len() > MAX_ORDER as usize {
        return Err(bad(format!("the view has {} detail elements, more than {MAX_ORDER} to keep in order", stack.len())));
    }
    let chosen = |id: &Id| ids.contains(id);
    let moved: Vec<Id> = stack.iter().copied().filter(chosen).collect();
    let rest: Vec<Id> = stack.iter().copied().filter(|id| !chosen(id)).collect();
    let at = |id: Id| stack.iter().position(|s| *s == id);
    let list: Vec<Id> = match to {
        To::Front => rest.iter().chain(&moved).copied().collect(),
        To::Back => moved.iter().chain(&rest).copied().collect(),
        // Past the next one up that isn't moved, or down: one step, as Revit's Bring Forward and Send Backward.
        To::Forward | To::Backward => {
            let ends = moved.iter().filter_map(|id| at(*id));
            let edge = if to == To::Forward { ends.max() } else { ends.min() };
            let past = edge.and_then(|k| {
                if to == To::Forward {
                    stack[k + 1..].iter().find(|id| !chosen(id)).copied()
                } else {
                    stack[..k].iter().rev().find(|id| !chosen(id)).copied()
                }
            });
            match past {
                None => stack.clone(),
                Some(past) => {
                    let k = rest.iter().position(|id| *id == past).unwrap_or(0);
                    let k = if to == To::Forward { k + 1 } else { k };
                    let mut list = rest.clone();
                    list.splice(k..k, moved.iter().copied());
                    list
                }
            }
        }
    };
    let n = list.len() as i32;
    let model = s.model_mut();
    for (k, id) in list.iter().enumerate() {
        let to = k as i32 - n;
        if let Some(e) = model.elements.get_mut(*id)
            && order(e) != to
        {
            set_order(e, to);
        }
    }
    let orders: Vec<i32> = ids.iter().map(|id| s.model.elements.get(*id).map_or(0, order)).collect();
    Ok(json!({"ids": ids, "order": orders}))
}
