//! The family's browser (egui's `family_browser`): the forms, plan symbols, connectors and nested components it lists, one row each, which a
//! click selects so Properties show it. What its menu does is here as functions of the document: Move Up and Move Down (the order of the
//! forms says which a void cuts: the ones listed above it), Delete, Select. Moving gives the forms again in their new order with each
//! form's id and GUID, so every GUID stays with its form and the dimensions measuring to it; the selection follows.

use bimcraft_core::family::Family;
use bimcraft_core::ids::{Guid, Id};
use serde_json::{Value, json};

use super::{connector, form, symbol};
use crate::family::FamilyDoc;
use crate::family::select::{How, Picked};

/// A row of the browser: what it selects, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub picked: Picked,
    pub label: String,
}

/// What each list of the browser holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub forms: Vec<Entry>,
    pub symbols: Vec<Entry>,
    pub connectors: Vec<Entry>,
    pub nested: Vec<Entry>,
}

/// The browser's lists for `family`, each row named as Properties name what it selects.
pub fn lists(family: &Family) -> Lists {
    let entry = |picked: Picked, label: String| Entry { picked, label };
    Lists {
        forms: family.forms.iter().enumerate().map(|(i, f)| entry(Picked::Form(i), format!("{}. {}", i + 1, form::describe(f)))).collect(),
        symbols: family.symbols.iter().enumerate().map(|(i, y)| entry(Picked::Symbol(i), symbol::name(i, y))).collect(),
        connectors: family
            .connectors
            .iter()
            .enumerate()
            .map(|(i, c)| entry(Picked::Connector(i), format!("{}. {}", i + 1, connector::describe(c))))
            .collect(),
        nested: family
            .nested_instances
            .iter()
            .enumerate()
            .map(|(i, n)| entry(Picked::Nested(i), format!("{}. {} : {}", i + 1, n.family, n.type_name)))
            .collect(),
    }
}

/// What a command names a part by: its GUID, else its id.
fn key(id: Id, guid: Guid) -> Result<Value, String> {
    if !guid.is_nil() {
        Ok(json!(guid))
    } else if !bimcraft_core::ids::unset(&id) {
        Ok(json!(id))
    } else {
        Err(crate::lang::t("It has no id yet: apply what is open first").to_string())
    }
}

/// `p` alone selected, as a click on its row selects it: whatever else was selected let go.
pub fn select(doc: &mut FamilyDoc, p: Picked) {
    doc.selection.apply(&[p], How::Replace);
}

/// Form `i` taken one place up (`by` -1) or down (1) the list, staying selected if it was. False where there is no place to go to.
pub fn move_form(doc: &mut FamilyDoc, i: usize, by: isize) -> Result<bool, String> {
    let Some(family) = doc.family() else { return Ok(false) };
    let count = family.forms.len();
    let Some(j) = i.checked_add_signed(by).filter(|j| *j < count && i < count) else { return Ok(false) };
    let mut forms = family.forms.clone();
    forms.swap(i, j);
    let follow = |p: Picked| match p {
        Picked::Form(k) if k == i => Picked::Form(j),
        Picked::Form(k) if k == j => Picked::Form(i),
        other => other,
    };
    let selected: Vec<Picked> = doc.selection.items().iter().copied().map(follow).collect();
    doc.edit(json!({"forms": forms}))?;
    doc.selection.clear();
    doc.selection.apply(&selected, How::Add);
    Ok(true)
}

/// `p` taken away, with what depends on it (the core takes a form out of the dimensions measuring to it): a form, a symbol, a connector or
/// a nested instance. False for anything the browser does not list. A refusal leaves the selection as it was.
pub fn delete(doc: &mut FamilyDoc, p: Picked) -> Result<bool, String> {
    let Some(family) = doc.family() else { return Ok(false) };
    let patch = match p {
        Picked::Form(i) => family.forms.get(i).map(|f| key(f.id, f.guid).map(|k| json!({"delete_form": [k]}))),
        Picked::Symbol(i) => family.symbols.get(i).map(|y| key(y.id, y.guid).map(|k| json!({"delete_symbol": [k]}))),
        Picked::Nested(i) => family.nested_instances.get(i).map(|n| key(n.id, n.guid).map(|k| json!({"delete_nested_instance": [k]}))),
        Picked::Connector(i) => (i < family.connectors.len()).then(|| {
            let mut left = family.connectors.clone();
            left.remove(i);
            Ok(json!({"connectors": left}))
        }),
        Picked::ModelLine(g) => {
            family.model_lines.iter().find(|l| l.guid == g).map(|l| key(l.id, l.guid).map(|k| json!({"delete_model_line": [k]})))
        }
        Picked::Plane(_) | Picked::Line(_) | Picked::Dimension(_) => return Ok(false),
    };
    let Some(patch) = patch else { return Ok(false) };
    let patch = patch?;
    let before = doc.selection.clone();
    doc.selection.taken_out(p);
    if let Err(why) = doc.edit(patch) {
        doc.selection = before;
        return Err(why);
    }
    Ok(true)
}
