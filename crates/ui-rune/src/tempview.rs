//! Temporary Hide/Isolate and Reveal Hidden Elements, pure: what a view leaves out for now, and the copy of the model it is drawn from
//! while it does. It is the window's, one setting for each view: not in the project, never saved, never undone. The copy goes through
//! the core's own `graphics` command, as a hide in the project does, so a view draws exactly what hiding it for good would draw;
//! egui's `footer.rs` does the same. [The views](../../../docs/areas/rune-ui-views.md).

use std::collections::BTreeSet;
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::graphics::{self, ANNOTATION, MODEL};
use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use serde_json::json;

use crate::views::ViewKind;

/// What Reveal Hidden Elements draws what a view hides in.
const REVEALED: &str = "#FF00FF";

/// What one view hides for now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Temp {
    pub elements: BTreeSet<Id>,
    pub categories: BTreeSet<String>,
    /// What the view hides for good is drawn instead, in magenta.
    pub reveal: bool,
}

impl Temp {
    /// Whether something is hidden or isolated for now.
    pub fn hides(&self) -> bool {
        !self.elements.is_empty() || !self.categories.is_empty()
    }

    /// Whether the view is drawn other than as the project says: it hides, isolates or reveals.
    pub fn active(&self) -> bool {
        self.hides() || self.reveal
    }

    /// Temporary Hide Element, or with `category` Hide Category: what is picked goes, with what was hidden already.
    pub fn hide(&mut self, picked: &Picked, category: bool) {
        if category {
            self.categories.extend(picked.categories.iter().map(|c| c.to_string()));
        } else {
            self.elements.extend(picked.elements.iter().copied());
        }
    }

    /// Temporary Isolate Element, or with `category` Isolate Category: all but what is picked goes, and what was hidden before is
    /// let go.
    pub fn isolate(&mut self, m: &Model, picked: &Picked, category: bool) {
        (self.elements, self.categories) = if category {
            (BTreeSet::new(), MODEL.iter().chain(&ANNOTATION).filter(|c| !picked.categories.contains(**c)).map(|c| c.to_string()).collect())
        } else {
            (
                m.elements.iter().filter(|(id, e)| graphics::draws(m, e) && !picked.elements.contains(*id)).map(|(id, _)| *id).collect(),
                BTreeSet::new(),
            )
        };
    }
}

/// What a selection is of what a view draws: those of its elements that have graphics, and their categories.
#[derive(Debug, Default, PartialEq)]
pub struct Picked {
    pub elements: BTreeSet<Id>,
    pub categories: BTreeSet<&'static str>,
}

impl Picked {
    /// The elements of `selection` a view draws, and their categories (a subcategory's own, as the view's rows name them).
    pub fn of(m: &Model, selection: &[Id]) -> Picked {
        let elements: BTreeSet<Id> =
            selection.iter().copied().filter(|id| m.elements.get(*id).is_some_and(|e| graphics::draws(m, e))).collect();
        let categories = elements.iter().filter_map(|id| m.elements.get(*id)).map(|e| graphics::category_of(m, e)).collect();
        Picked { elements, categories }
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
}

/// Whether a view of this kind has graphics to hide in: a plan, a ceiling plan, a section or an elevation, a 3D view.
pub fn has_graphics(kind: ViewKind) -> bool {
    matches!(kind, ViewKind::Plan(_) | ViewKind::Ceiling(_) | ViewKind::Section(_) | ViewKind::View3D(_))
}

/// `base` with the graphics of the view `kind` changed as `temp` says: the model that view is drawn from. Another kind of view draws the
/// project's. The core refuses a hide a view template controls, and says why.
pub fn shadow(base: &Arc<Model>, kind: ViewKind, temp: &Temp) -> Result<Arc<Model>, String> {
    let (view, id) = match kind {
        // A dependent view hides what its parent does.
        ViewKind::Plan(l) | ViewKind::Ceiling(l) => {
            let source = base.elements.id(base.plan_source(l)).unwrap_or(l);
            (json!(source), Some(source))
        }
        ViewKind::Section(s) => (json!(s), Some(s)),
        ViewKind::View3D(v) => (v.map_or_else(|| json!("{3D}"), |id| json!(id)), v.or_else(|| base.default_3d())),
        _ => return Ok(Arc::clone(base)),
    };
    if !temp.active() {
        return Ok(Arc::clone(base));
    }
    let drawn = |i: &Id| graphics::draws_in(base, id, *i);
    let mut p = json!({
        "view": view,
        "hide_elements": temp.elements.iter().copied().filter(drawn).collect::<Vec<_>>(),
    });
    // An empty list is still asking for categories, which a view template that controls them refuses.
    if !temp.categories.is_empty() {
        p["hide"] = json!(temp.categories);
    }
    if temp.reveal
        && let Some(own) = id.and_then(|id| graphics::graphics_of(base, id))
    {
        let g = own.resolved(base);
        // What is hidden for now stays hidden: revealing shows only what the view hides for good.
        let cats: Vec<&str> =
            g.categories.iter().filter(|(c, o)| o.hidden && !temp.categories.contains(c.as_str())).map(|(c, _)| c.as_str()).collect();
        let els: Vec<Id> = g
            .elements
            .iter()
            .filter(|(_, o)| o.hidden)
            .filter_map(|(g, _)| base.elements.id(g))
            .filter(|i| drawn(i) && !temp.elements.contains(i))
            .collect();
        // Each of them, and each element of a category hidden (the view's section box of its own), in magenta.
        let paint = json!({"projection": {"color": REVEALED}, "cut": {"color": REVEALED}});
        // Hidden with its own category, or with `component`, which an older project may say of all of them.
        let hidden_whole = |i: &Id| {
            graphics::category_in(base, id, *i)
                .is_some_and(|c| cats.contains(&c) || (graphics::COMPONENTS.contains(&c) && cats.contains(&graphics::COMPONENT)))
        };
        let by_category = base.elements.keys().copied().filter(hidden_whole);
        if !cats.is_empty() {
            p["show"] = json!(cats);
        }
        p["show_elements"] = json!(els);
        p["elements"] =
            els.iter().copied().chain(by_category).map(|i| (i.to_string(), paint.clone())).collect::<serde_json::Map<_, _>>().into();
    }
    let mut s = Session::new();
    s.reset((**base).clone(), None);
    s.execute("graphics", &p)?;
    Ok(s.model)
}

/// The settings of every view that has one, and the model the view last asked about, kept while nothing it was made from changes.
#[derive(Default)]
pub struct Views {
    shown: Vec<(ViewKind, Temp)>,
    made: Option<Made>,
}

struct Made {
    base: Arc<Model>,
    kind: ViewKind,
    temp: Temp,
    model: Arc<Model>,
}

impl Views {
    /// What `kind` hides or reveals for now.
    pub fn get(&self, kind: ViewKind) -> Option<&Temp> {
        self.shown.iter().find(|(k, _)| *k == kind).map(|(_, t)| t)
    }

    /// The setting of `kind`, begun if it has none.
    pub fn of(&mut self, kind: ViewKind) -> &mut Temp {
        let at = match self.shown.iter().position(|(k, _)| *k == kind) {
            Some(at) => at,
            None => {
                self.shown.push((kind, Temp::default()));
                self.shown.len() - 1
            }
        };
        &mut self.shown[at].1
    }

    /// `kind` goes back to what the project says.
    pub fn reset(&mut self, kind: ViewKind) -> bool {
        let had = self.get(kind).is_some();
        self.shown.retain(|(k, _)| *k != kind);
        had
    }

    /// Whether `kind` is drawn other than as the project says.
    pub fn active(&self, kind: ViewKind) -> bool {
        self.get(kind).is_some_and(Temp::active)
    }

    /// The model `kind` was last drawn from, while neither `base` nor what the view hides for now has changed since: what
    /// [`Views::model`] keeps, else `base`.
    pub fn drawn<'a>(&'a self, base: &'a Arc<Model>, kind: ViewKind) -> &'a Arc<Model> {
        let temp = self.get(kind).filter(|t| t.active());
        match &self.made {
            Some(m) if m.kind == kind && temp == Some(&m.temp) && Arc::ptr_eq(&m.base, base) => &m.model,
            _ => base,
        }
    }

    /// The model `kind` is drawn from: `base`, or the copy of it with what the view hides for now. An error (a hide the project's
    /// view template refuses) ends the setting and is the answer; the view is drawn as the project says.
    pub fn model(&mut self, base: &Arc<Model>, kind: ViewKind) -> Result<Arc<Model>, String> {
        let Some(temp) = self.get(kind).filter(|t| t.active()) else { return Ok(Arc::clone(base)) };
        if let Some(m) = &self.made
            && m.kind == kind
            && m.temp == *temp
            && Arc::ptr_eq(&m.base, base)
        {
            return Ok(Arc::clone(&m.model));
        }
        let temp = temp.clone();
        match shadow(base, kind, &temp) {
            Ok(model) => {
                self.made = Some(Made { base: Arc::clone(base), kind, temp, model: Arc::clone(&model) });
                Ok(model)
            }
            Err(why) => {
                self.reset(kind);
                Err(why)
            }
        }
    }
}

#[cfg(test)]
mod tests;
