//! Slice 7, the handles of a form and what hangs on them (egui's `editor/shape_handles.rs`, `handle_params.rs`, `pivot.rs`, `handles3d.rs`):
//! the shape handles of the form selected in a plan or an elevation (`shape`: a handle at the middle of each edge of its profile, a drag
//! offsets the edge, an edge that comes to rest on a reference plane or another form's side is offered Align's padlock), a drag that goes
//! through a parameter where the side's place is a parameter's (`params`), pivots and a reference line's end grips (`pivot`) and the
//! handles in {3D} (`h3d`).
//!
//! Nothing is written while the hand moves: a drag keeps what it comes to (`Held`: how far along its way, the value of the parameter found,
//! what it lines up with), the views draw the handle following the pointer, and once the button is up the family it comes to is made on a
//! copy and sent as one `family` command (`finish_held`), so it is one step of the document's history and a refusal leaves the draft as it
//! was.

use std::borrow::Cow;
use std::collections::BTreeMap;

use bimcraft_core::family::constraints::{self, Edit};
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DimRef, Expr, Family, PivotMark, Spot, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::render::View;

pub mod h3d;
pub mod params;
pub mod pivot;
pub mod shape;

use params::{ParamDrag, Target};
use shape::{HandleSnap, ShapeHandle, edge_to};

use super::dims::geom::{V, v};
use super::dims::{AlignLock, Tool, apply_edits, number_text};
use super::doc::FamilyDoc;
use super::scene::{Temp, worth};
use super::select::Picked;
use crate::lang::{t, tf};

/// A typed number or formula's worth for `values`, for the core's evaluation: unread, said.
pub fn reader(values: &BTreeMap<String, Val>) -> impl FnMut(&Expr) -> Result<f64, String> + '_ {
    move |e: &Expr| worth(e, values).ok_or_else(|| tf("{} can't be worked out", &[&expr_text(e)]))
}

/// A number or a formula, as typed.
fn expr_text(e: &Expr) -> String {
    match e {
        Expr::Number(x) => number_text(*x),
        Expr::Formula(s) => s.clone(),
    }
}

/// A phase of the primary button's press over a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Down,
    Move,
    Up,
    Cancel,
}

/// What a grip of the views drags: a pivot's rotate grip (its element's GUID), or a reference line's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Rotate(Guid),
    End(Guid, Spot),
}

/// What a held handle drags.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// A side of the selected form's profile.
    Edge(ShapeHandle),
    /// The selected form's End (true) or Start.
    End(bool),
    /// A pivot's rotate grip or a reference line's end.
    Grip(Grip),
}

/// A handle held: what it drags, where the button went down (the canvas's points) and the view as it was then (a plan's or an elevation's;
/// none in {3D}, where `per_mm`, the points on screen a millimetre along the handle's way makes, reads the pointer), how far along its way it
/// has been taken, and what the drag keeps: the parameter it goes through and what it can line up with. A refused handle is held too, doing
/// nothing (`live` false), so the press turns no view and draws no box.
pub struct Held {
    pub what: What,
    pub from: V,
    /// Where the pointer is now.
    pub now: V,
    pub view: Option<(Which, View)>,
    pub per_mm: V,
    pub way: [f64; 3],
    pub form: usize,
    pub d: f64,
    pub live: bool,
    pub reading: Option<String>,
    pub param: Option<ParamDrag>,
    pub snap: Option<HandleSnap>,
}

impl Held {
    /// A handle held at `from`: nothing yet kept of its drag.
    pub fn new(what: What, way: [f64; 3], form: usize, from: V, view: Option<(Which, View)>, per_mm: V) -> Held {
        Held { what, from, now: from, view, per_mm, way, form, d: 0.0, live: true, reading: None, param: None, snap: None }
    }

    /// The drag at `raw` mm along its way: as far as takes it onto what it lines up with there; the value a parameter comes to; what it
    /// would make, said. Why it is refused, where it is.
    pub fn advance(&mut self, raw: f64) -> Option<String> {
        if !self.live || !raw.is_finite() {
            return None;
        }
        // Up to something that faces its way, it lines up with it.
        let d = match self.snap.as_mut() {
            Some(s) => s.snap_to(raw),
            None => raw,
        };
        let Some(p) = self.param.as_mut() else {
            self.d = d;
            self.reading = Some(tf("Moved {} mm", &[&number_text((d * 100.0).round() / 100.0)]));
            return None;
        };
        match p.to(d) {
            Ok(found) => {
                self.d = d;
                self.reading = found.map(|x| tf("{} = {}", &[p.name(), &number_text(x)]));
                None
            }
            Err(why) => {
                if let Some(s) = self.snap.as_mut() {
                    s.refused();
                }
                self.reading = None;
                Some(why)
            }
        }
    }
}

/// What a document keeps for its handles.
#[derive(Default)]
pub struct Handles {
    /// What the view shown carries of them.
    pub shown: Shown,
    /// The one being dragged.
    pub held: Option<Held>,
}

/// Whether a view's handles show: no tool in hand, a dimension tool or one of slice 6's (a tool's clicks are its own).
pub fn enabled(doc: &FamilyDoc) -> bool {
    doc.dims.tool.is_none() && doc.tools.hand.is_none()
}

/// What `Shown` was worked out for.
#[derive(Clone, PartialEq)]
struct Key {
    model: usize,
    revision: u64,
    which: Which,
    scene: bool,
    selection: Vec<Picked>,
    tool: Option<Tool>,
    /// Whether one of slice 6's tools is in hand, which switches the handles off as a dimension tool does.
    hand: bool,
    /// What {3D}'s arrows are worked out from and `views.revision` does not follow there (no plan is made while {3D} is shown).
    ty: String,
    temp: Temp,
}

/// The handles of the view shown: the selected form's shape handles, pivots' marks and the selected element's grips (the canvas's points).
#[derive(Default)]
pub struct Shown {
    key: Option<Key>,
    /// The selected form's handles in {3D}, in the family's axes (the window projects them through the camera).
    pub three: Vec<h3d::Handle3d>,
    pub shape: Vec<ShapeHandle>,
    pub pivots: Vec<PivotMark>,
    pub grips: Vec<(Grip, V)>,
}

impl Shown {
    fn key_of(doc: &FamilyDoc) -> Key {
        Key {
            model: std::sync::Arc::as_ptr(doc.model()) as usize,
            revision: doc.views.revision,
            which: doc.views.shown,
            scene: doc.scene.on,
            selection: doc.selection.items().to_vec(),
            tool: doc.dims.tool,
            hand: doc.tools.hand.is_some(),
            ty: doc.preview_type(),
            temp: doc.scene.display.temp.clone(),
        }
    }

    /// Brings the document's up to date: true when it changed.
    pub fn refresh(doc: &mut FamilyDoc) -> bool {
        let key = Shown::key_of(doc);
        if doc.handles.shown.key.as_ref() == Some(&key) {
            return false;
        }
        let mut shown = Shown::compute(doc);
        shown.key = Some(key);
        doc.handles.shown = shown;
        true
    }

    /// The selected form's handles in {3D}.
    fn compute_3d(doc: &FamilyDoc) -> Vec<h3d::Handle3d> {
        let (Some(drawn), Some(Picked::Form(i))) = (doc.family(), doc.selection.only()) else { return Vec::new() };
        if !enabled(doc) || doc.scene.display.temp.form(drawn, i) {
            return Vec::new();
        }
        let ty = doc.preview_type();
        match drawn.values(&ty, &BTreeMap::new()) {
            Ok(values) => h3d::handles_3d(drawn, &ty, &values, i),
            Err(_) => Vec::new(),
        }
    }

    fn compute(doc: &FamilyDoc) -> Shown {
        if doc.scene.on {
            return Shown { three: Shown::compute_3d(doc), ..Shown::default() };
        }
        let Some(made) = doc.views.current() else { return Shown::default() };
        let Some(drawn) = doc.family() else { return Shown::default() };
        let ty = doc.preview_type();
        let screen = |q: P2| {
            let (x, y) = made.lines.view.px(q);
            v(x, y)
        };
        let on = enabled(doc);
        let shape = match doc.selection.only() {
            Some(Picked::Form(i)) if on && !made.hidden.get(i).copied().unwrap_or(false) => {
                shape::shape_handles(drawn, &made.family, &made.staged, made.which, &ty, &made.values, i)
            }
            _ => Vec::new(),
        };
        let pivots = constraints::pivot_marks(&made.family, &made.values, &made.staged, made.which);
        let selected = doc.selected_line().or_else(|| doc.selected_plane());
        let grips = if on { pivot::grips(selected, &pivots, &made.family, &made.staged, made.which, &screen) } else { Vec::new() };
        Shown { key: None, three: Vec::new(), shape, pivots, grips }
    }

    /// The shape handle a press at `p` takes in the view `view` shows, the nearest within [`shape::REACH`] points.
    pub fn shape_at(&self, view: &View, p: V) -> Option<&ShapeHandle> {
        self.shape
            .iter()
            .map(|h| {
                let (x, y) = view.px(h.at);
                (h, (v(x, y) - p).length())
            })
            .filter(|(_, d)| *d <= shape::REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(h, _)| h)
    }

    /// The grip a press at `p` takes, the nearest within [`pivot::REACH`] points.
    pub fn grip_at(&self, p: V) -> Option<Grip> {
        self.grips
            .iter()
            .map(|(g, at)| (*g, (*at - p).length()))
            .filter(|(_, d)| *d <= pivot::REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| g)
    }
}

impl FamilyDoc {
    /// The form selected alone, by its place.
    pub fn selected_form(&self) -> Option<usize> {
        match self.selection.only() {
            Some(Picked::Form(i)) => Some(i),
            _ => None,
        }
    }

    /// `held` taken: what the drag will keep (the parameter it goes through, what it can line up with, `reach` mm) is worked out; why it
    /// can't be dragged, where it can't (the handle is held doing nothing). `names`: the parameters its place is.
    pub fn hold(&mut self, mut held: Held, names: Option<&[String]>, blocked: Option<&str>, reach: f64) -> Result<(), String> {
        if let Some(why) = blocked {
            held.live = false;
            self.handles.held = Some(held);
            return Err(why.to_string());
        }
        let target = match &held.what {
            What::Edge(h) => Some(Target::Edge(h.line, h.out)),
            What::End(end) => Some(Target::End(*end)),
            What::Grip(_) => None,
        };
        let Some(target) = target else {
            self.handles.held = Some(held);
            return Ok(());
        };
        let (drawn, values) = self.draft_and_values()?;
        let ty = self.preview_type();
        let mut result = Ok(());
        if let Some(names) = names {
            match ParamDrag::start(&drawn, &ty, held.form, target, names) {
                Ok(p) => held.param = Some(p),
                Err(why) => {
                    held.live = false;
                    result = Err(why);
                }
            }
        }
        if held.live {
            // What the view hides is nothing to line up with.
            let temp = &self.scene.display.temp;
            let hidden: Vec<Guid> =
                (0..drawn.forms.len()).filter(|j| temp.form(&drawn, *j)).filter_map(|j| drawn.forms.get(j)).map(|x| x.guid).collect();
            let shown = |r: &DimRef| match *r {
                DimRef::Plane(g) => !temp.plane(g),
                DimRef::Form(g, _) | DimRef::Sketch(g, _) => !hidden.contains(&g),
                _ => true,
            };
            held.snap = HandleSnap::begin(&drawn, &values, held.form, target, held.way, reach, held.param.is_none(), &shown);
        }
        self.handles.held = Some(held);
        result
    }

    /// The handle held taken `raw` mm along its way: what that makes is kept (`Held::advance`). Why it is refused, where it is.
    pub fn move_held(&mut self, raw: f64) -> Option<String> {
        let mut h = self.handles.held.take()?;
        let said = h.advance(raw);
        self.handles.held = Some(h);
        said
    }

    /// The handle held given up: nothing was written. Whether there was one.
    pub fn cancel_held(&mut self) -> bool {
        self.handles.held.take().is_some()
    }

    /// The handle held let go: what the drag came to is made and sent as one command. Align's padlock to offer where the side came to rest
    /// on a reference (`at`: the family's axes where the button was let go, in the view the drag was in). Refused, the draft as it was, saying
    /// why.
    pub fn finish_held(&mut self, at: Option<[f64; 3]>) -> Result<Option<AlignLock>, String> {
        let Some(h) = self.handles.held.take() else { return Ok(None) };
        let found = h.param.as_ref().and_then(|p| p.pending.map(|x| (p.name().to_string(), x)));
        // A parameter drag whose last frame was refused has no value found, and `h.d` is the frame before's: writing it as a plain edit would
        // be another edit than the one the hand was making, so nothing is written.
        if !h.live || (found.is_none() && (h.param.is_some() || h.d.abs() < 1e-9)) {
            return Ok(None);
        }
        let (drawn, values) = self.draft_and_values()?;
        let ty = self.preview_type();
        let after: Family = match (&h.what, found) {
            (_, Some((name, x))) => {
                let mut f = drawn.clone();
                apply_edits(&mut f, &values, &ty, vec![Edit::Parameter(name, x)]);
                f
            }
            (What::Edge(sh), None) => {
                let shown = drawn.flexed(&values).map(Cow::into_owned).unwrap_or_else(|_| drawn.clone());
                edge_to(&drawn, &shown, &ty, h.form, sh.line, sh.out, h.d)?
            }
            (What::End(end), None) => {
                let mut f = drawn.clone();
                let form = f.forms.get_mut(h.form).ok_or_else(|| t("It is no longer there.").to_string())?;
                let slot = if *end { &mut form.to } else { &mut form.from };
                let Expr::Number(x) = *slot else {
                    return Err(t("This end is tied to a parameter or worked out by a formula: change it in Family Types.").to_string());
                };
                *slot = Expr::Number(x + if *end { h.d } else { -h.d });
                f
            }
            (What::Grip(_), None) => return Ok(None),
        };
        self.commit(&after)?;
        // Where a side came to rest on a reference, Align's padlock is offered open beside it.
        let (Some(snap), Some((which, _)), Some(at)) = (h.snap.as_ref(), h.view.as_ref(), at) else { return Ok(None) };
        let now = self.family().cloned().ok_or_else(|| "the document has no family".to_string())?;
        let values = self.type_values()?;
        Ok(snap.lock(&now, &values).map(|(reference, target)| AlignLock { reference, target, at, which: *which }))
    }
}

#[cfg(test)]
mod tests;
