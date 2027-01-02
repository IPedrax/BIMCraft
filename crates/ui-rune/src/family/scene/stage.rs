//! What the {3D} view's thread makes (egui's `editor/lit3d.rs`, `staged_3d`): the family staged in a scratch project, each of its parts a
//! family of its own, so the picture's tints colour each and its pick finds each (`Staged3::part`). The picture itself is the document's
//! `Orbit`'s, asked of the staged model. A form the type hides (or its Visibility Settings leave out of {3D} at the document's Detail Level)
//! is drawn ghosted unless Preview Visibility is on, a void is drawn see-through while it is selected, and what Temporary Hide/Isolate hides
//! is left out. The ghosts the plans and elevations draw (`ghosts`) are made here too, since they are the same rule.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::family::views::{self as fv, Part};
use bimcraft_core::family::{Category, DEFAULT_WALL, Expr, Family, Val, WALL};
use bimcraft_core::graphics::{Graphics, Override};
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Material, Model, View3D};
use bimcraft_core::view3d::{AZIMUTH, ELEVATION, P3};
use serde_json::json;

use super::{Display, GHOST, hide};
use crate::family::views::{at_origin, scratch};
use crate::worker::Cancelled;

/// The material a selected void is drawn in: see-through, the selection's tint over it. The scratch project's own.
const VOID: &str = "(selected void)";

/// What to stage: the family `name` of `model` (the draft's) as the type `type_name` flexes it, `display` the way it is looked at, `void` the
/// void selected (the one form, which is drawn only while it is).
#[derive(Clone)]
pub struct Request {
    pub model: Arc<Model>,
    pub name: String,
    pub type_name: String,
    pub display: Display,
    pub void: Option<usize>,
}

impl Request {
    /// Whether it asks for what `other` does.
    pub fn same(&self, other: &Request) -> bool {
        Arc::ptr_eq(&self.model, &other.model)
            && self.name == other.name
            && self.type_name == other.type_name
            && self.display == other.display
            && self.void == other.void
    }
}

/// The family's {3D} staged: the scratch model its picture is made of, which part each element is, the family as the type flexes it and
/// what it takes up (what the marks over the picture are worked out from).
pub struct Staged3 {
    pub model: Arc<Model>,
    pub part: BTreeMap<Id, Part>,
    pub family: Family,
    /// What the family takes up, its least and greatest corners.
    pub extents: (P3, P3),
}

impl Staged3 {
    /// The element that stands for part `p`.
    pub fn id_of(&self, p: Part) -> Option<Id> {
        self.part.iter().find(|(_, q)| **q == p).map(|(id, _)| *id)
    }
}

/// What `e` comes to with the type's `values`; none for a formula that does not work out.
pub fn worth(e: &Expr, values: &BTreeMap<String, Val>) -> Option<f64> {
    match e {
        Expr::Number(x) => Some(*x),
        Expr::Formula(f) => bimcraft_core::family::eval(f, &mut |n| match values.get(n) {
            Some(Val::Number(x)) => Ok(*x),
            Some(Val::Currency(amount)) => Ok(amount.number()),
            _ => Err(format!("`{n}` is not a number")),
        })
        .ok(),
    }
}

/// Whether a form's or an instance's `visible` says the type leaves it out.
fn left_out(e: &Option<Expr>, values: &BTreeMap<String, Val>) -> bool {
    e.as_ref().is_some_and(|v| worth(v, values) == Some(0.0))
}

/// One job: `None` when a newer request cancelled it, else the staged {3D} or why it could not be.
pub fn make(request: Request, cancelled: Cancelled<'_>) -> Option<Result<Staged3, String>> {
    if cancelled() {
        return None;
    }
    let made = stage(&request, cancelled).transpose();
    if cancelled() { None } else { made }
}

/// The family staged; `Ok(None)` when a newer request cancelled it between two parts.
fn stage(r: &Request, cancelled: Cancelled<'_>) -> Result<Option<Staged3>, String> {
    let family = r.model.families.get(r.name.as_str()).ok_or_else(|| format!("there is no family {}", r.name))?;
    let values = family.values(&r.type_name, &BTreeMap::new())?;
    let f = family.flexed(&values).map(Cow::into_owned).unwrap_or_else(|_| family.clone());
    let by_view = fv::hidden_in(&f, &values, None, r.display.detail, 0.0);
    let shown = if r.display.preview { f.clone() } else { ghosted(&f, &values, &by_view).unwrap_or_else(|| f.clone()) };
    let shown = hide::without(&shown, |i| r.display.temp.form(&f, i)).unwrap_or(shown);
    // The family placed once with its solids hidden (a door's or a window's opening still cuts its wall), and each solid form and
    // nested instance beside it as a family of its own, where the family is.
    let mut host = shown.clone();
    for form in host.forms.iter_mut().filter(|form| !form.void) {
        form.visible = Some(Expr::Number(0.0));
    }
    for n in &mut host.nested_instances {
        n.visible = Some(Expr::Number(0.0));
    }
    let mut s = Session::new();
    s.model = Arc::new(scratch(&r.model, &r.name, &r.type_name, &host)?);
    let mut place = json!({"type": r.type_name, "at": [0, 0], "params": {}});
    let hosted = shown.category.hosted();
    if hosted {
        let frame = s.model.elements.values().find_map(|e| match e {
            Element::Door(o) | Element::Window(o) => s.model.opening_frame(o),
            _ => None,
        });
        if let Some((p, _, z)) = frame {
            (place["at"], place["offset"], place["params"]) = (json!([p.0, p.1]), json!(z), json!({}));
        }
    }
    at_origin(&shown, &mut place);
    let parts: Vec<Part> = (0..shown.forms.len())
        .filter(|i| shown.forms.get(*i).is_some_and(|form| (!form.void || r.void == Some(*i)) && !left_out(&form.visible, &values)))
        .map(Part::Form)
        .chain((0..shown.nested_instances.len()).filter(|k| !left_out(&shown.nested_instances[*k].visible, &values)).map(Part::Nested))
        .collect();
    s.model_mut().materials.insert(VOID.into(), Material { color: [40, 120, 230], transparency: 55, ..Default::default() });
    // Every part's family goes into the library before the first is placed: the library is shared, and a command keeps the model it began
    // with, so a family added after a placement copies all the families before it.
    let mut named = Vec::new();
    for (k, p) in parts.into_iter().enumerate() {
        let mut g = alone(&shown, p);
        if hosted {
            generic(&mut g, &values);
        }
        let own = format!("{} (part {})", r.name, k + 1);
        s.model_mut().families.insert(own.clone(), g);
        named.push((p, own));
    }
    let mut part = BTreeMap::new();
    for (p, own) in named {
        if cancelled() {
            return Ok(None);
        }
        let mut at = place.clone();
        at["family"] = json!(own);
        let made = s.execute("component", &at)?;
        if let Some(id) = made["id"].as_u64() {
            part.insert(id, p);
        }
    }
    // The view it is seen in: the document's Detail Level, the scratch project's levels hidden, and the door's or the window's wall while
    // Temporary Hide/Isolate hides it.
    let mut graphics = Graphics { detail: r.display.detail, ..Default::default() };
    let hidden = Override { hidden: true, ..Default::default() };
    graphics.categories.insert("level".into(), hidden.clone());
    if r.display.temp.host() {
        graphics.categories.insert("wall".into(), hidden);
    }
    s.model_mut().insert(Element::View3D(View3D {
        name: "{3D}".into(),
        azimuth: AZIMUTH,
        elevation: ELEVATION,
        graphics,
        section_box: None,
        perspective: None,
        camera: None,
        display: Default::default(),
        work_plane: None,
        parallel_frame: None,
        oblique: None,
        oblique_angle: None,
        oblique_scale: None,
        axonometric: None,
        background: Default::default(),
        scope_box: None,
    }));
    let extents = fv::extents(&s.model, &f, &values);
    Ok(Some(Staged3 { model: Arc::clone(&s.model), part, family: f, extents }))
}

/// Family `f` with only part `p` of it seen: a form alone with the voids that cut it (a void, made a see-through solid), a nested instance
/// alone.
fn alone(f: &Family, p: Part) -> Family {
    let off = || Some(Expr::Number(0.0));
    let mut g = f.clone();
    for (k, form) in g.forms.iter_mut().enumerate() {
        if p == Part::Form(k) {
            if form.void {
                form.void = false;
                form.material = VOID.into();
            }
        } else if !form.void {
            form.visible = off();
        }
    }
    let keeps_cutters = matches!(p, Part::Form(i) if !f.forms[i].void) && g.keep_nested_cutters();
    if !keeps_cutters {
        for (k, n) in g.nested_instances.iter_mut().enumerate() {
            if p != Part::Nested(k) {
                n.visible = off();
            }
        }
    }
    // Its symbols are drawn in plans only.
    g.symbols.clear();
    g
}

/// A door's or a window's part made a generic family, its wall's thickness a parameter, so it stands as a component at the opening's frame
/// beside the opening rather than a second opening in the wall.
fn generic(g: &mut Family, values: &BTreeMap<String, Val>) {
    wall_parameter(g, values);
    g.category = Category::Generic;
    g.operation = None;
}

/// `g` with its wall's thickness among its parameters, as the type's values have it.
fn wall_parameter(g: &mut Family, values: &BTreeMap<String, Val>) -> Option<()> {
    let wall = match values.get(WALL) {
        Some(Val::Number(t)) => *t,
        _ => DEFAULT_WALL,
    };
    if !g.parameters.iter().any(|p| p.name == WALL) {
        let p = serde_json::from_value(json!({"name": WALL, "value": wall})).ok()?;
        g.parameters.push(p);
    }
    Some(())
}

/// The family as {3D} draws it while Preview Visibility is off: each solid form the type (its `values`) hides, or its Visibility Settings
/// leave out of {3D} at the document's Detail Level (`by_view`), shown, in the ghost's material, as Revit's family editor greys a form
/// hidden in a type so it can still be edited. A void stays as it builds: never seen, it cuts only where it is there. None when the type
/// hides no form.
pub fn ghosted(f: &Family, values: &BTreeMap<String, Val>, by_view: &[bool]) -> Option<Family> {
    let mut g = f.clone();
    let mut any = false;
    for (i, form) in g.forms.iter_mut().enumerate().filter(|(_, form)| !form.void) {
        if left_out(&form.visible, values) || by_view.get(i).copied().unwrap_or(false) {
            form.visible = None;
            form.visibility = None;
            form.material = GHOST.into();
            any = true;
        }
    }
    any.then_some(g)
}

/// The solid forms the type previewed (`values`) hides, and those the view's Visibility Settings leave out (`by_view`), alone: what a plan
/// or an elevation draws halftone while Preview Visibility is off. Every other form, and each `hidden` for now, is left out. A door's or a
/// window's is a generic family of its own, its wall's thickness a parameter, so it stands as a component beside the opening rather than a
/// second opening in the wall. None when nothing is hidden.
pub fn ghosts(f: &Family, values: &BTreeMap<String, Val>, hidden: impl Fn(usize) -> bool, by_view: &[bool]) -> Option<Family> {
    let mut g = f.clone();
    let mut any = false;
    for (i, form) in g.forms.iter_mut().enumerate() {
        let off = !form.void && !hidden(i) && (left_out(&form.visible, values) || by_view.get(i).copied().unwrap_or(false));
        form.visible = if off { None } else { Some(Expr::Number(0.0)) };
        form.visibility = None;
        any |= off;
    }
    if !any {
        return None;
    }
    if g.category.hosted() {
        wall_parameter(&mut g, values)?;
        g.category = Category::Generic;
        g.operation = None;
    }
    // Its symbols and nested pieces are drawn separately. The direct cutters still shape these forms.
    g.symbols.clear();
    if !g.keep_nested_cutters() {
        g.nested_instances.clear();
    }
    Some(g)
}
