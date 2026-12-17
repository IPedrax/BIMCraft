//! Pivots in the document (egui's `editor/pivot.rs`): a reference line selected in a plan or an elevation, Pivot on it or on a selected plane
//! and the click that pins it (a crossing of planes, a line's end, a sketch's point, else where the click is), the pivot's marker, its swing
//! range and its rotate grip, a line's end grips, and what the Properties rows of a pivot (slice 4's palette) change: its Swing Angle, its
//! limits, Remove Pivot (`change_pivot`). Every change is worked out on a copy of the family, checked (`check_pivots`) and sent as one command.

use bimcraft_core::family::constraints;
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::family::{Family, Pivot, PivotAt, PivotMark, PivotPoint, Spot, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use std::collections::BTreeMap;

use super::Grip;
use crate::family::FamilyDoc;
use crate::family::dims::apply_edits;
use crate::family::dims::geom::V;
use crate::family::select::Picked;
use crate::lang::t;

/// How near a grip or a pivot's point a click or a press is, in points.
pub const REACH: f32 = 9.0;

/// What a grip dragged asks: a pivot turned toward a point, or a line's end moved by so much (the family's axes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GripMove {
    Rotate(Guid, [f64; 3]),
    End(Guid, Spot, [f64; 3]),
}

/// The point a click at `q` (the view's mm) pins a pivot to: the nearest of `targets` within reach, else the click's own point.
pub fn target(st: &Staged, which: Which, targets: &[(PivotPoint, P2)], q: P2, screen: &dyn Fn(P2) -> V) -> (PivotPoint, [f64; 3]) {
    let at = screen(q);
    let near = targets.iter().map(|(t, v)| (t, *v, (screen(*v) - at).length())).filter(|x| x.2 <= REACH).min_by(|a, b| a.2.total_cmp(&b.2));
    match near {
        Some((t, v, _)) => (*t, st.from_view(which, v)),
        None => {
            let p = st.from_view(which, q).map(|x| (x * 1000.0).round() / 1000.0);
            (PivotPoint::Fixed(p), p)
        }
    }
}

/// Pivot's click at `q` (the view's mm) on line or plane `g` of `flexed`: what it pins it to and where on it. `scale` is points to the
/// millimetre.
#[allow(clippy::too_many_arguments)]
pub fn picked(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    g: Guid,
    q: P2,
    screen: &dyn Fn(P2) -> V,
    scale: f64,
) -> Option<(PivotPoint, PivotAt)> {
    let targets: Vec<(PivotPoint, P2)> =
        constraints::pivot_targets(flexed, values, st, which).into_iter().filter(|(t, _)| !t.names(g)).collect();
    let (to, p) = target(st, which, &targets, q, screen);
    let at = flexed.pivot_at_near(g, p, f64::from(REACH) / scale.max(1e-9))?;
    Some((to, at))
}

/// Where the selected element's (`selected`) grips are on screen: a pivot's rotate grip, or an unpivoted line's ends.
pub fn grips(
    selected: Option<Guid>,
    marks: &[PivotMark],
    flexed: &Family,
    st: &Staged,
    which: Which,
    screen: &dyn Fn(P2) -> V,
) -> Vec<(Grip, V)> {
    let Some(g) = selected else { return Vec::new() };
    if let Some(m) = marks.iter().find(|m| m.element == g) {
        return m.grip.map(|p| vec![(Grip::Rotate(g), screen(p))]).unwrap_or_default();
    }
    let Some(l) = flexed.lines.iter().find(|l| l.guid == g) else { return Vec::new() };
    let (a, b) = (st.to_view(which, l.start), st.to_view(which, l.end));
    if a.dist(b) < 1e-6 {
        return Vec::new();
    }
    vec![(Grip::End(g, Spot::Start), screen(a)), (Grip::End(g, Spot::End), screen(b))]
}

impl FamilyDoc {
    /// The reference line selected, while it alone is.
    pub fn selected_line(&self) -> Option<Guid> {
        match self.selection.only() {
            Some(Picked::Line(g)) => Some(g),
            _ => None,
        }
    }

    /// The reference plane selected, while it alone is.
    pub fn selected_plane(&self) -> Option<Guid> {
        match self.selection.only() {
            Some(Picked::Plane(g)) => Some(g),
            _ => None,
        }
    }

    /// What Pivot takes: the reference line selected, or a plane of the family's own.
    pub fn pivot_candidate(&self) -> Option<Guid> {
        let f = self.family()?;
        self.selected_line().or_else(|| self.selected_plane().filter(|g| f.planes.iter().any(|p| p.guid == *g && !p.datum())))
    }

    /// The draft's pivot on line or plane `g`.
    pub fn draft_pivot(&self, g: Guid) -> Option<&Pivot> {
        let f = self.family()?;
        match f.lines.iter().find(|l| l.guid == g) {
            Some(l) => l.pivot.as_ref(),
            None => f.planes.iter().find(|p| p.guid == g)?.pivot.as_ref(),
        }
    }

    /// The pivot of line or plane `g` changed by `change`, if the family takes it: else why not, nothing changed.
    pub fn change_pivot(&mut self, g: Guid, change: impl FnOnce(&mut Option<Pivot>)) -> Result<(), String> {
        let mut f = self.family().cloned().ok_or_else(|| "the document has no family".to_string())?;
        let slot = match f.lines.iter_mut().find(|l| l.guid == g) {
            Some(l) => &mut l.pivot,
            None => match f.planes.iter_mut().find(|p| p.guid == g) {
                Some(p) => &mut p.pivot,
                None => return Err(t("It is no longer there.").to_string()),
            },
        };
        change(slot);
        f.check_pivots()?;
        self.commit(&f)
    }

    /// Line or plane `g` pinned to `to` at `at` (what it held before kept: its angle, its parameter, its limits).
    pub fn set_pivot(&mut self, g: Guid, to: PivotPoint, at: PivotAt) -> Result<(), String> {
        self.change_pivot(g, |slot| match slot {
            Some(p) => {
                p.to = to;
                p.at = at;
            }
            None => *slot = Some(Pivot::new(to, at)),
        })
    }

    /// The pivot of line or plane `g` taken off (Remove Pivot).
    pub fn remove_pivot(&mut self, g: Guid) -> Result<(), String> {
        self.change_pivot(g, |slot| *slot = None)
    }

    /// A grip dragged: a pivot turned toward a point through its parameter or its own angle, or a line's end moved by so much.
    pub fn drag_grip(&mut self, moved: GripMove) -> Result<(), String> {
        let (f, values) = self.draft_and_values()?;
        let edits = match moved {
            GripMove::Rotate(g, toward) => f.drag_pivot(&values, g, toward, true).map(|(_, e)| e).map_err(|e| e.message)?,
            GripMove::End(g, spot, by) => f.drag_line_end(&values, g, spot, by)?,
        };
        let mut after = f.clone();
        apply_edits(&mut after, &values, &self.preview_type(), edits);
        self.commit(&after)
    }
}
