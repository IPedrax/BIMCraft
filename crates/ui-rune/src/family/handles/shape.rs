//! Shape handles on a selected form's profile (egui's `editor/shape_handles.rs`). With one extrusion selected (solid or void) or a Blend (its
//! base), a plan or an elevation that sees its plane flat shows a handle at the middle of each edge of its profile, pointing out of the
//! solid; an elevation that sees an extrusion's plane edge-on shows one at mid-depth on each side it sees edge-on. A drag offsets that edge
//! along its normal, the lines at its ends following (`family::handles`), or changes an arc's radius. That side alone moves: one whose
//! numbers are formulas keeps them, the move added. A drag that would leave no profile, or that the constraints would undo, is refused
//! saying why, and the form is left as it was.
//!
//! A side dragged to within [`SNAP`] points of a reference plane, or of another form's side or end that faces its way, lines up with it
//! (`Family::handle_targets`); let go there, Align's padlock is offered open beside it, and a click on it locks the two (a drag through a
//! parameter offers none: its label holds it). Nothing is written while the hand moves: `edge_to` makes the family the drag comes to, and
//! the document commits it once the button is up.

use std::collections::BTreeMap;

use bimcraft_core::family::constraints;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::handles::{self as hs, Held, Refused};
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::family::{DimRef, Extent, Family, Val};
use bimcraft_core::geom::P2;

use super::params::{Drive, Target, drive};
use super::reader;
use crate::lang::{t, tf};

/// How near, in points, a dragged side or end comes to what it can line up with before it is taken onto it.
pub const SNAP: f32 = 8.0;
/// How near a handle, in points, a press takes it.
pub const REACH: f32 = 10.0;

/// A handle on an edge of the selected form's profile, as a view shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeHandle {
    /// Where it shows, in the view's millimetres.
    pub at: P2,
    /// The way out of the solid, in the family's axes: what a drag moves it along.
    pub way: [f64; 3],
    /// The line's place in the form's sketch, and the way out in the plane's own axes.
    pub line: usize,
    pub out: P2,
    /// Why it can't be dragged, if it can't: it is drawn greyed.
    pub blocked: Option<String>,
    /// The parameters its drag goes through, where its place is theirs: the first that moves it.
    pub param: Option<Vec<String>>,
}

pub fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The way view `which` looks.
pub fn looking(which: Which) -> [f64; 3] {
    match which {
        Which::Plan => [0.0, 0.0, -1.0],
        Which::Ceiling => [0.0, 0.0, 1.0],
        Which::Elevation(side) => {
            let l = side.looking();
            [l.0, l.1, 0.0]
        }
    }
}

/// What a refused drag says.
fn said(r: Refused) -> String {
    match r {
        Refused::Invalid => t("The profile can't take this: its lines would cross, overlap or no longer close.").to_string(),
    }
}

/// What a constraint holding an edge or an end says, `end` naming which.
pub fn held_said(h: &Held, end: bool) -> String {
    match (h, end) {
        (Held::Label(p), false) => tf("Dimension label {} sets this edge: change it in Family Types.", &[p]),
        (Held::Label(p), true) => tf("Dimension label {} sets this end: change it in Family Types.", &[p]),
        (Held::Locked, false) => t("This edge is locked: unlock it to drag it.").to_string(),
        (Held::Locked, true) => t("This end is locked: unlock it to drag it.").to_string(),
        (Held::Equal, false) => t("An equality (EQ) holds this edge: take it off to drag it.").to_string(),
        (Held::Equal, true) => t("An equality (EQ) holds this end: take it off to drag it.").to_string(),
    }
}

/// The handles of form `i` (an extrusion or a Blend, not a mesh) in view `which`: `drawn` is the family as drawn, `shown` as the type `ty`
/// flexes it (`values` its values), which they sit on. In a view that sees its plane flat, one on each edge; in one that sees it edge-on
/// (an extrusion's), one at mid-depth on each straight side seen edge-on and in sight.
pub fn shape_handles(
    drawn: &Family,
    shown: &Family,
    st: &Staged,
    which: Which,
    ty: &str,
    values: &BTreeMap<String, Val>,
    i: usize,
) -> Vec<ShapeHandle> {
    let Some(form) = drawn.forms.get(i) else { return Vec::new() };
    let kind = form.kind();
    if !matches!(kind, FormKind::Extrusion | FormKind::Blend) || !form.mesh.is_empty() {
        return Vec::new();
    }
    let flexed = if form.guid.is_nil() { shown.forms.get(i) } else { shown.forms.iter().find(|f| f.guid == form.guid) };
    let Some(flexed) = flexed else { return Vec::new() };
    let Ok(frame) = shown.frame(&flexed.host) else { return Vec::new() };
    let mut num = reader(values);
    let sees_flat = which.faces(frame.z);
    let sides = kind == FormKind::Extrusion && dot3(looking(which), frame.z).abs() < 1e-6;
    if !sees_flat && !sides {
        return Vec::new();
    }
    let (Ok(from), Ok(to)) = (num(&flexed.from), num(&flexed.to)) else { return Vec::new() };
    let look = looking(which);
    let mut out: Vec<ShapeHandle> = Vec::new();
    for h in hs::edge_handles(&flexed.sketch, &mut num) {
        let way: [f64; 3] = std::array::from_fn(|k| frame.x[k] * h.out.0 + frame.y[k] * h.out.1);
        let at = if sees_flat {
            st.to_view(which, frame.point(h.at, to.max(from)))
        } else {
            // A side seen edge-on: straight, its way out square to the way the view looks, and not behind another part of the profile.
            let toward = P2(-dot3(look, frame.x), -dot3(look, frame.y)).unit();
            if h.round || dot3(way, look).abs() > 1e-6 || !hs::in_sight(&flexed.sketch, &h, toward, &mut num) {
                continue;
            }
            st.to_view(which, frame.point(h.at, (from + to) / 2.0))
        };
        // Two sides one behind the other show one handle, the first's.
        if out.iter().any(|o| (o.at.0 - at.0).hypot(o.at.1 - at.1) < 1e-6) {
            continue;
        }
        // Tied to a parameter, its drag goes through it; a lock or EQ holding it, no handle.
        let (blocked, param) = match drive(drawn, ty, i, Target::Edge(h.line, h.out)) {
            Drive::Free => (None, None),
            Drive::Param(names) => (None, Some(names)),
            Drive::Refused(why) => (Some(why), None),
            Drive::Hidden => continue,
        };
        out.push(ShapeHandle { at, way, line: h.line, out: h.out, blocked, param });
    }
    out
}

/// What the side or end being dragged by its handle can line up with: itself as a reference, where it stood along its way as the drag
/// began, how near (mm) takes it, the references that face its way with where each is, what it is lined up with now, and whether a padlock
/// may be offered (a drag through a parameter offers none).
#[derive(Clone, Debug)]
pub struct HandleSnap {
    own: DimRef,
    way: [f64; 3],
    from: f64,
    reach: f64,
    targets: Vec<(DimRef, f64)>,
    /// What it is lined up with now, and where that is along its way.
    pub on: Option<(DimRef, f64)>,
    free: bool,
}

impl HandleSnap {
    /// A drag of form `i`'s `target` along `way` begun: what it can line up with within `reach` mm (`shown` says which references the view
    /// shows); `free` where no parameter is dragged, so a padlock may be offered. None for a form or a line with no GUID yet, which nothing can
    /// refer to.
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        drawn: &Family,
        values: &BTreeMap<String, Val>,
        i: usize,
        target: Target,
        way: [f64; 3],
        reach: f64,
        free: bool,
        shown: &dyn Fn(&DimRef) -> bool,
    ) -> Option<HandleSnap> {
        let form = drawn.forms.get(i).filter(|x| !x.guid.is_nil())?;
        let own = match target {
            Target::Edge(k, _) => DimRef::Sketch(form.guid, form.sketch.get(k).map(|l| l.guid).filter(|g| !g.is_nil())?),
            Target::End(end) => DimRef::Form(form.guid, if end { Extent::End } else { Extent::Start }),
        };
        let flexed = drawn.flexed(values).ok()?;
        let from = constraints::place(&flexed, &own, values, way).ok().filter(|x| x.is_finite())?;
        let targets = drawn.handle_targets(values, way, form.guid, shown);
        (reach.is_finite() && reach > 0.0).then_some(HandleSnap { own, way, from, reach, targets, on: None, free })
    }

    /// The side or end dragged `d` mm along its way: as far as takes it onto what it lines up with there, else `d`.
    pub fn snap_to(&mut self, d: f64) -> f64 {
        self.on = hs::snapped(&self.targets, self.from + d, self.reach);
        self.on.map_or(d, |(_, at)| at - self.from)
    }

    /// The drag refused where it would have lined up: lined up with nothing.
    pub fn refused(&mut self) {
        self.on = None;
    }

    /// What a padlock would lock, the reference first: what the side or end is lined up with, where no parameter is dragged and the form,
    /// as the type previewed builds it, stands there now (`drawn` the family after the drag).
    pub fn lock(&self, drawn: &Family, values: &BTreeMap<String, Val>) -> Option<(DimRef, DimRef)> {
        if !self.free {
            return None;
        }
        let (on, at) = self.on?;
        let flexed = drawn.flexed(values).ok()?;
        let now = constraints::place(&flexed, &self.own, values, self.way).ok()?;
        ((now - at).abs() <= 1e-3).then_some((on, self.own))
    }
}

/// Form `i` with edge `line` of its profile offset `d` mm along `out` (the plane's axes): the family `drawn` made again with it there,
/// where the profile and every type take it; else why not (the draft is not touched). `shown` is the family as the type previewed flexes it
/// before the drag, which the constraints are held to.
pub fn edge_to(drawn: &Family, shown: &Family, ty: &str, i: usize, line: usize, out: P2, d: f64) -> Result<Family, String> {
    let values = drawn.values(ty, &BTreeMap::new())?;
    let mut num = reader(&values);
    let form = drawn.forms.get(i).ok_or_else(|| t("It is no longer there.").to_string())?;
    let lines = hs::offset_edge(&form.sketch, line, out, d, &mut num).map_err(said)?;
    let mut after = drawn.clone();
    if let Some(x) = after.forms.get_mut(i) {
        x.sketch = lines;
    }
    // Constraints flex it: the type previewed shows the edge where the drag put it, or a lock or a dimension holds it.
    if after.constrained() {
        let was = if form.guid.is_nil() { shown.forms.get(i) } else { shown.forms.iter().find(|f| f.guid == form.guid) };
        let was = was.map(|f| f.sketch.clone()).unwrap_or_default();
        let expected = hs::offset_edge(&was, line, out, d, &mut num).map_err(said)?;
        let flexed = after.flexed(&values).map_err(|e| e.to_string())?;
        let now = flexed.forms.iter().find(|x| x.guid == form.guid && !form.guid.is_nil()).or_else(|| flexed.forms.get(i));
        if !now.is_some_and(|x| hs::same_place(&x.sketch, &expected, 1e-3, &mut num)) {
            return Err(t("Constraints are not satisfied: a lock or a dimension holds the profile where it is.").to_string());
        }
    }
    // Each type built with it, as Finish builds a form.
    let mine = format!("form {}:", i + 1);
    for name in after.types.keys() {
        let values = after.values(name, &BTreeMap::new())?;
        if let Err(e) = after.solve(&values) {
            return Err(format!("{name}: {e}"));
        }
        if let Err(e) = after.pieces(&values)
            && e.contains(&mine)
        {
            return Err(format!("{name}: {e}"));
        }
    }
    Ok(after)
}
