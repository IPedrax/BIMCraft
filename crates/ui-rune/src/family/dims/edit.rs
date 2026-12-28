//! What a dimension, a drag or Align changes in the draft (egui's `editor/dimensions.rs`, its editing half). egui writes into text drafts;
//! here every change is worked out on a copy of the family, solved for the type previewed, and sent as one `family` command (`commit`:
//! only the lists that differ), so it is one step of the document's history, a refusal leaves the draft as it was, and the core says again
//! what it will not take. The edits a solve answers with (`constraints::Edit`) are written to the copy by `apply_edits`.

use std::collections::BTreeMap;

use bimcraft_core::family::constraints::{self, Edit, NOT_SATISFIED, Unsat};
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::{DimKind, DimRef, DimView, Expr, Extent, Family, FamilyDimension, Parameter, PlaneRef, Spot, Val};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Lock;
use serde_json::{Value, json};

use super::{AlignLock, Retry, Unsatisfied};
use crate::family::FamilyDoc;
use crate::family::scene::worth;
use crate::family::select::Picked;
use crate::lang::{t, tf};

/// What a label, lock or EQ that adds nothing to the constraints there are says.
pub const OVER: &str = "The dimension is over-constrained";

/// Why a change was not made: words for the status line, or constraints that cannot hold (which are asked about).
#[derive(Debug)]
pub enum Refusal {
    Said(String),
    Unsat(Unsat),
}

impl Refusal {
    /// What it says, as the desktop says it.
    pub fn text(self) -> String {
        match self {
            Refusal::Said(s) => s,
            Refusal::Unsat(e) => said(e),
        }
    }
}

impl From<String> for Refusal {
    fn from(s: String) -> Refusal {
        Refusal::Said(s)
    }
}

impl From<Unsat> for Refusal {
    fn from(e: Unsat) -> Refusal {
        Refusal::Unsat(e)
    }
}

/// What `e` says: the words for a constraint that adds nothing, in front of the core's.
pub fn said(e: Unsat) -> String {
    if e.over && !e.message.starts_with(NOT_SATISFIED) { format!("{}: {}", t(OVER), e.message) } else { e.message }
}

/// A number as a status line says it: a whole one with no point, the rest to six places.
pub fn number_text(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if r == r.trunc() && r.abs() < 1e15 { format!("{}", r as i64) } else { format!("{r}") }
}

/// The `family` command's parameters that make `before` what `after` is: only the lists that differ (a type's values merged), none when
/// nothing does. Reference planes go as the family's own (the datums are pinned), forms, lines and dimensions by their place.
pub fn patch_between(before: &Family, after: &Family) -> Value {
    let mut p = serde_json::Map::new();
    let mut put = |key: &str, v: serde_json::Result<Value>| {
        if let Ok(v) = v {
            p.insert(key.to_string(), v);
        }
    };
    if before.planes != after.planes {
        let own: Vec<_> = after.planes.iter().filter(|q| !q.datum()).collect();
        put("ref_planes", serde_json::to_value(own));
    }
    if before.lines != after.lines {
        put("ref_lines", serde_json::to_value(&after.lines));
    }
    if before.forms != after.forms {
        put("forms", serde_json::to_value(&after.forms));
    }
    if before.dimensions != after.dimensions {
        put("dimensions", serde_json::to_value(&after.dimensions));
    }
    if before.parameters != after.parameters {
        put("parameters", serde_json::to_value(&after.parameters));
    }
    if before.types != after.types {
        let changed: BTreeMap<_, _> = after.types.iter().filter(|(n, set)| before.types.get(*n) != Some(*set)).collect();
        put("types", serde_json::to_value(changed));
    }
    Value::Object(p)
}

/// Line `g` and the lines drawn on it, as far down as they go, moved `by` (the family's axes).
fn move_line(f: &mut Family, g: Guid, by: [f64; 3]) {
    let mut moving = vec![g];
    for l in f.lines.iter_mut() {
        let on = match l.host {
            PlaneRef::Line(h, _) => moving.contains(&h),
            PlaneRef::Plane(_) => false,
        };
        if l.guid == g || on {
            for (k, d) in by.iter().enumerate() {
                l.start[k] += d;
                l.end[k] += d;
            }
            moving.push(l.guid);
        }
    }
}

/// Point `spot` of line `k` (of its sketch and top) of form `i` put at `p` (its host's axes): only the coordinates that change written, as
/// numbers; the rest keep what they are, a formula too.
fn shift_point(f: &mut Family, values: &BTreeMap<String, Val>, i: usize, k: usize, spot: Spot, p: [f64; 2]) {
    let Some(line) = f.forms.get_mut(i).and_then(|x| x.plane_line_mut(k)) else { return };
    let at = match (&mut line.curve, spot) {
        (FormCurve::Line { start, .. }, Spot::Start) => start,
        (FormCurve::Line { end, .. }, Spot::End) => end,
        (FormCurve::Circle { centre, .. }, Spot::Centre) => centre,
        _ => return,
    };
    for (e, v) in at.iter_mut().zip(p) {
        if !worth(e, values).is_some_and(|was| (was - v).abs() <= 1e-9) {
            *e = Expr::Number(v);
        }
    }
}

/// Form `i`'s sketch (and a blend's top) slid `by` along its plane's axes, each coordinate keeping its formula.
fn shift_form(f: &mut Family, i: usize, by: [f64; 2]) {
    let Some(form) = f.forms.get_mut(i) else { return };
    let plus = |e: &mut Expr, d: f64| {
        *e = match &*e {
            Expr::Number(v) => Expr::Number(v + d),
            Expr::Formula(s) if d < 0.0 => Expr::Formula(format!("({s}) - {}", number_text(-d))),
            Expr::Formula(s) => Expr::Formula(format!("({s}) + {}", number_text(d))),
        }
    };
    let at = |p: &mut [Expr; 2]| {
        plus(&mut p[0], by[0]);
        plus(&mut p[1], by[1]);
    };
    for l in form.sketch.iter_mut().chain(form.top.iter_mut()) {
        match &mut l.curve {
            FormCurve::Line { start, end, .. } => {
                at(start);
                at(end);
            }
            FormCurve::Circle { centre, .. } | FormCurve::Ellipse { centre, .. } => at(centre),
            FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => points.iter_mut().for_each(at),
        }
    }
}

/// Parameter `name` given `v` for type `ty`: an instance parameter its own value, a type parameter its value in the type.
fn set_parameter(f: &mut Family, ty: &str, name: &str, v: f64) {
    if !v.is_finite() {
        return;
    }
    let Some(at) = f.parameters.iter().position(|p| p.name == name) else { return };
    if f.parameters[at].instance {
        f.parameters[at].value = json!(v);
    } else if let Some(set) = f.types.get_mut(ty) {
        set.insert(name.to_string(), json!(v));
    }
}

/// The edits a solve answered with (`values` what it read), written to `f`: planes moved along their normals, extrusion ends given numbers,
/// a label's parameter given its new value in type `ty`.
pub fn apply_edits(f: &mut Family, values: &BTreeMap<String, Val>, ty: &str, edits: Vec<Edit>) {
    for e in edits {
        match e {
            Edit::Plane(g, at) => {
                if let Some(p) = f.planes.iter_mut().find(|p| p.guid == g) {
                    let z = p.frame().z;
                    let d = at - (p.start[0] * z[0] + p.start[1] * z[1] + p.start[2] * z[2]);
                    for (k, n) in z.iter().enumerate() {
                        p.start[k] += n * d;
                        p.end[k] += n * d;
                    }
                }
            }
            Edit::End(i, end, v) => {
                if let Some(form) = f.forms.get_mut(i) {
                    let slot = match end {
                        Extent::Start => &mut form.from,
                        Extent::End => &mut form.to,
                    };
                    *slot = Expr::Number(v);
                }
            }
            Edit::Point(i, k, spot, p) => shift_point(f, values, i, k, spot, p),
            Edit::Line(g, by) => move_line(f, g, by),
            Edit::LineEnds(g, start, end) => {
                if let Some(l) = f.lines.iter_mut().find(|l| l.guid == g) {
                    l.start = start;
                    l.end = end;
                }
            }
            Edit::Curve(i, k, now) => {
                if let Some(line) = f.forms.get_mut(i).and_then(|form| form.plane_line_mut(k)) {
                    // One that can't go there stays: the solve that made it has checked it.
                    let _ = line.follow(&now, &mut |e| worth(e, values).ok_or_else(String::new));
                }
            }
            Edit::Turn(i, k, turn) => {
                if let Some(FormCurve::Line { turn: slot, .. }) = f.forms.get_mut(i).and_then(|x| x.sketch.get_mut(k)).map(|l| &mut l.curve)
                {
                    *slot = Some(Expr::Number(turn));
                }
            }
            Edit::PivotAngle(g, v) => {
                let slot = match f.lines.iter_mut().find(|l| l.guid == g) {
                    Some(l) => l.pivot.as_mut(),
                    None => f.planes.iter_mut().find(|p| p.guid == g).and_then(|p| p.pivot.as_mut()),
                };
                if let Some(p) = slot {
                    p.angle = v;
                }
            }
            Edit::PlaneTurn(g, [start, end, up]) => {
                if let Some(p) = f.planes.iter_mut().find(|p| p.guid == g) {
                    (p.start, p.end, p.up) = (start, end, up);
                }
            }
            Edit::FormShift(i, by) => shift_form(f, i, by),
            Edit::Parameter(name, v) => set_parameter(f, ty, &name, v),
        }
    }
}

fn no_family() -> String {
    "the document has no family".to_string()
}

impl FamilyDoc {
    /// The draft's family and the values of the type previewed, which a solve reads.
    pub fn draft_and_values(&self) -> Result<(Family, BTreeMap<String, Val>), String> {
        let f = self.family().ok_or_else(no_family)?;
        let values = f.values(&self.preview_type(), &BTreeMap::new())?;
        Ok((f.clone(), values))
    }

    /// The type previewed's values.
    pub fn type_values(&self) -> Result<BTreeMap<String, Val>, String> {
        self.draft_and_values().map(|(_, v)| v)
    }

    /// `after` made the draft's family: one command with what differs from the draft now, nothing sent when nothing does. The core's
    /// refusal comes back as it says it.
    pub fn commit(&mut self, after: &Family) -> Result<(), String> {
        let patch = patch_between(self.family().ok_or_else(no_family)?, after);
        if patch.as_object().is_none_or(|m| m.is_empty()) {
            return Ok(());
        }
        self.edit(patch).map(|_| ())
    }

    /// `f` made the draft's family if its constraints still solve for the type previewed: else why not, nothing changed.
    fn try_family(&mut self, f: Family) -> Result<(), Refusal> {
        let values = f.values(&self.preview_type(), &BTreeMap::new())?;
        f.solve(&values)?;
        self.commit(&f)?;
        Ok(())
    }

    /// The draft with `change` made to its dimensions, if its constraints still solve: else why not, nothing changed.
    fn try_dimensions(&mut self, change: impl FnOnce(&mut Vec<FamilyDimension>)) -> Result<(), Refusal> {
        let mut f = self.family().cloned().ok_or_else(no_family)?;
        change(&mut f.dimensions);
        self.try_family(f)
    }

    /// The dimension selected, while it alone is and the family has it.
    pub fn selected_dimension(&self) -> Option<Guid> {
        match self.selection.only() {
            Some(Picked::Dimension(g)) if self.family().is_some_and(|f| f.dimensions.iter().any(|d| d.guid == g)) => Some(g),
            _ => None,
        }
    }

    /// A dimension added.
    pub fn add_dimension(&mut self, d: FamilyDimension) -> Result<(), Refusal> {
        self.try_dimensions(|dims| dims.push(d))
    }

    /// Dimension `g`'s label set (`None`: taken off). Refused as over-constrained where it adds nothing to what holds the planes already,
    /// and a reporting parameter is one dimension's: one another dimension reports already is refused.
    pub fn set_label(&mut self, g: Guid, label: Option<String>) -> Result<(), String> {
        if let (Some(l), Some(f)) = (label.as_deref(), self.family())
            && f.parameters.iter().any(|p| p.name == l && p.reporting)
            && let Some(k) = f.dimensions.iter().position(|d| d.guid != g && d.label.as_deref() == Some(l))
        {
            return Err(tf("Dimension {} reports `{}` already: a reporting parameter is one dimension's.", &[&(k + 1).to_string(), l]));
        }
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                d.label = label;
            }
        })
        .map_err(Refusal::text)
    }

    /// Segment `i` of dimension `g` locked at `length`, or unlocked.
    pub fn toggle_lock(&mut self, g: Guid, i: usize, length: f64) -> Result<(), String> {
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                if d.is_locked(i) {
                    d.locked.retain(|l| l.segment != i);
                } else {
                    d.locked.push(Lock { segment: i, length });
                    d.locked.sort_by_key(|l| l.segment);
                }
            }
        })
        .map_err(Refusal::text)
    }

    /// Dimension `g`'s equality turned on or off.
    pub fn toggle_equal(&mut self, g: Guid) -> Result<(), String> {
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                d.equal = !d.equal;
            }
        })
        .map_err(Refusal::text)
    }

    /// Dimension `g`'s first segment's length, flexed for the type previewed.
    pub fn dimension_length(&self, g: Guid) -> Option<f64> {
        let (f, values) = self.draft_and_values().ok()?;
        let at = f.dimensions.iter().position(|d| d.guid == g)?;
        f.measured(&values).ok()?.get(at)?.first().copied()
    }

    /// Plane `g` dragged to `to` along its normal, through its constraints: done, or why not.
    pub fn drag_plane(&mut self, g: Guid, to: f64) -> Result<(), Refusal> {
        let (f, values) = self.draft_and_values()?;
        let edits = f.drag_plane(&values, g, to)?;
        let mut after = f.clone();
        apply_edits(&mut after, &values, &self.preview_type(), edits);
        self.commit(&after)?;
        Ok(())
    }

    /// Align: `a.target` moved onto `a.reference`. What it turned or moved must still build (a draft sound before stays sound). The
    /// padlock to offer, unless the target is pivoted (its swing holds it there, which a lock cannot add to).
    pub fn align(&mut self, a: AlignLock) -> Result<Option<AlignLock>, Refusal> {
        let (f, values) = self.draft_and_values()?;
        let edits = match constraints::align(&f, &values, &a.reference, &a.target) {
            Ok(e) => e,
            Err(e) if e.dims.is_empty() && !e.message.starts_with(NOT_SATISFIED) => return Err(Refusal::Said(e.message)),
            Err(e) => return Err(Refusal::Unsat(e)),
        };
        let mut after = f.clone();
        apply_edits(&mut after, &values, &self.preview_type(), edits);
        if f.check(&|_| true).is_ok()
            && let Err(e) = after.check(&|_| true)
        {
            return Err(Refusal::Said(tf("Align can't put it there: {}", &[&e])));
        }
        self.commit(&after)?;
        let pivoted = match a.target {
            DimRef::Plane(g) => f.planes.iter().any(|p| p.guid == g && p.pivot.is_some()),
            DimRef::Line(g, _) => f.lines.iter().any(|l| l.guid == g && l.pivot.is_some()),
            _ => false,
        };
        Ok((!pivoted).then_some(a))
    }

    /// Align's padlock clicked: the two references it aligned locked together, as a dimension that is a padlock alone.
    pub fn lock_alignment(&mut self, a: AlignLock) -> Result<(), String> {
        let (mut f, values) = self.draft_and_values()?;
        f.dimensions.push(FamilyDimension {
            id: 0,
            pinned: false,
            guid: Guid::new(),
            view: DimView::of(a.which),
            refs: vec![a.reference, a.target],
            at: a.at,
            label: None,
            locked: vec![Lock { segment: 0, length: 0.0 }],
            equal: false,
            alignment: true,
            kind: DimKind::Aligned,
        });
        // A lock the family cannot keep (references that are not parallel as drawn) is not left behind.
        f.check(&|_| true)?;
        f.solve(&values).map_err(said)?;
        self.commit(&f)
    }

    /// The constraints of dimensions `dims` taken off (Remove Constraints): labels, locks and equality; Align's locks go.
    pub fn remove_constraints(&mut self, dims: &[Guid]) -> Result<(), String> {
        let mut f = self.family().cloned().ok_or_else(no_family)?;
        let places: Vec<usize> = dims.iter().filter_map(|g| f.dimensions.iter().position(|d| d.guid == *g)).collect();
        f.remove_constraints(&places);
        self.commit(&f)
    }

    /// "Constraints are not satisfied" asked, about what `e` says.
    pub fn ask_unsatisfied(&mut self, e: Unsat, retry: Retry) {
        let dims: Vec<Guid> =
            self.family().map(|f| e.dims.iter().filter_map(|k| f.dimensions.get(*k).map(|d| d.guid)).collect()).unwrap_or_default();
        self.dims.unsatisfied = Some(Unsatisfied { message: e.message, dims, retry });
    }

    /// A refusal said or asked: its words for the status line, or the question opened (none).
    pub fn refused(&mut self, r: Refusal, retry: Retry) -> Option<String> {
        match r {
            Refusal::Said(s) => Some(s),
            Refusal::Unsat(e) => {
                self.ask_unsatisfied(e, retry);
                None
            }
        }
    }

    /// Plane `g` dragged to `to`; the words for the status line when it is refused, the question opened when the constraints cannot hold.
    pub fn drag_plane_or_ask(&mut self, g: Guid, to: f64) -> Option<String> {
        match self.drag_plane(g, to) {
            Ok(()) => None,
            Err(r) => self.refused(r, Retry::Drag(g, to)),
        }
    }

    /// Align done, its padlock offered; refused as `drag_plane_or_ask` is.
    pub fn align_or_ask(&mut self, a: AlignLock) -> Option<String> {
        match self.align(a) {
            Ok(lock) => {
                self.dims.align_lock = lock;
                None
            }
            Err(r) => self.refused(r, Retry::Align(a)),
        }
    }

    /// The question answered: Remove Constraints takes the constraints of the dimensions in it off and does what was being done again;
    /// Cancel lets it go. The words for the status line when something is refused.
    pub fn answer_unsatisfied(&mut self, remove: bool) -> Option<String> {
        let u = self.dims.unsatisfied.take()?;
        if !remove {
            return None;
        }
        if let Err(e) = self.remove_constraints(&u.dims) {
            return Some(e);
        }
        match u.retry {
            Retry::Drag(g, to) => self.drag_plane_or_ask(g, to),
            Retry::Align(a) => self.align_or_ask(a),
            Retry::Patch(p) => self.edit(p).err(),
        }
    }

    /// Create Parameter: a length (an angle, for an angular dimension) named `name`, Type or Instance, reporting or not, made with the
    /// dimension's length as its value and given to dimension `dim` as its label, as one step. Refused, the draft as it was, where the name
    /// is taken or empty or the label would over-constrain.
    pub fn create_label(&mut self, dim: Guid, name: &str, instance: bool, reporting: bool) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(t("a parameter needs a name").to_string());
        }
        let (mut f, _) = self.draft_and_values()?;
        if f.parameters.iter().any(|p| p.name == name) {
            return Err(tf("there's a parameter `{}` already", &[name]));
        }
        let angular = f.dimensions.iter().any(|d| d.guid == dim && d.kind == DimKind::Angular);
        let length = self.dimension_length(dim).unwrap_or(if angular { 90.0 } else { 1000.0 });
        let kind = if angular { "angle" } else { "length" };
        let p: Parameter =
            serde_json::from_value(json!({"name": name, "kind": kind, "instance": instance, "reporting": reporting, "value": length}))
                .map_err(|e| e.to_string())?;
        f.parameters.push(p);
        match f.dimensions.iter_mut().find(|d| d.guid == dim) {
            Some(d) => d.label = Some(name.to_string()),
            None => return Err(t("It is no longer there.").to_string()),
        }
        self.try_family(f).map_err(Refusal::text)
    }
}
