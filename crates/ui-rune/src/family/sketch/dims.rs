//! Dimensions while a form is sketched (the part of egui's `editor/sketch_dims.rs` that needs no dimension tool of its own): a dimension
//! made in a plan or an elevation that sees the sketch's plane flat names the sketch's lines (`DimRef::Sketch`: the form's GUID and the
//! line's, each line having its GUID as it is drawn), is held with the sketch (`FormSketch::dims`), is tried against the constraints
//! when it is made (the sketch's family must still flex for the type previewed), is written with the form at Finish and dropped by
//! Cancel, and goes with Ctrl+Z as the lines do. A line the sketch no longer has takes its dimensions with it, as at Finish.
//!
//! Here: Aligned (two straight lines) and Radial or Diameter (a circle). Angular dimensions, a label that drives the lines, locks and
//! Align's padlock wait for slice 7's tools, which should make a dimension and hand it to `FamilyDoc::add_sketch_dimension`.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::curves::Curve;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DimKind, DimRef, DimView, Family, FamilyDimension, Frame, MAX_DIMENSIONS};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::sketch::SketchLine;

use super::form::{Dimensioning, FormSketch, is_axis};
use crate::family::FamilyDoc;
use crate::lang::t;

/// How far apart two lines' directions may be and still be parallel, as the sine of their angle: the core's own (`PARALLEL`).
const PARALLEL: f64 = 1e-6;

/// The unit direction of a straight line (two points, no turn); none for any other curve, which the core refuses its own way.
fn way(l: &SketchLine) -> Option<P2> {
    match &l.curve {
        Curve::Poly { points, arcs, .. } if arcs.iter().all(|a| *a == 0.0) => match points.as_slice() {
            [a, b] => Some((*b - *a).unit()),
            _ => None,
        },
        _ => None,
    }
}

impl FormSketch {
    /// The dimensions as Finish would write them: the draft's (`draft`) and those made while sketching, less what measures to a line
    /// the sketch no longer has (a reference taken from a dimension, and one left with too few goes).
    pub fn dimensions(&self, draft: &[FamilyDimension]) -> Vec<FamilyDimension> {
        let mut out: Vec<FamilyDimension> = draft.to_vec();
        out.extend(self.dims.iter().cloned());
        let now: BTreeSet<Guid> = self.lines.lines.iter().chain(self.parts.iter().flatten()).map(|l| l.guid).collect();
        let gone: BTreeSet<Guid> = out
            .iter()
            .flat_map(|d| d.refs.iter())
            .filter_map(|r| match r {
                DimRef::Sketch(f, l) | DimRef::Point(f, l, _) if *f == self.guid && !now.contains(l) => Some(*l),
                _ => None,
            })
            .collect();
        let mut f = Family { dimensions: out, ..Family::default() };
        for g in gone {
            f.forget_reference(g);
        }
        f.dimensions
    }

    /// A click at `p` (a point of the plane `frame`, `reach` mm round it, in view `which`) with the Dimension tool in hand: the first line
    /// of an Aligned dimension waits for the second; a circle makes a radius or a diameter at once. The dimension made, if one is, which
    /// the document tries before it holds it; or what to do.
    pub fn dimension_click(&mut self, p: P2, reach: f64, frame: &Frame, which: Which) -> Result<Option<FamilyDimension>, String> {
        let Some(tool) = self.dimensioning else { return Ok(None) };
        let Some(i) = self.lines.line_at(p, reach) else { return Err(t("Pick a line of the sketch.").to_string()) };
        let form = self.guid;
        let Some(line) = self.lines.lines.get_mut(i) else { return Ok(None) };
        if is_axis(line) {
            return Err(t("The axis line is not measured: pick a line of the profile.").to_string());
        }
        if line.guid.is_nil() {
            line.guid = Guid::new();
        }
        let (g, circle, here) = (line.guid, matches!(line.curve, Curve::Circle { .. }), way(line));
        let make = |refs: Vec<DimRef>| FamilyDimension {
            id: 0,
            pinned: false,
            guid: Guid::new(),
            view: DimView::of(which),
            refs,
            at: frame.point(p, 0.0),
            label: None,
            locked: Vec::new(),
            equal: false,
            alignment: false,
            kind: tool.kind,
        };
        match (tool.kind, tool.first) {
            (DimKind::Radial | DimKind::Diameter, _) if circle => Ok(Some(make(vec![DimRef::Sketch(form, g)]))),
            (DimKind::Radial | DimKind::Diameter, _) => Err(t("A radius or a diameter measures a circle of the sketch.").to_string()),
            (DimKind::Aligned, _) if circle => {
                Err(t("An aligned dimension measures straight lines: pick two that are parallel.").to_string())
            }
            (DimKind::Aligned, None) => {
                self.dimensioning = Some(Dimensioning { first: Some(g), ..tool });
                Ok(None)
            }
            (DimKind::Aligned, Some(first)) if first == g => Ok(None),
            (DimKind::Aligned, Some(first)) => {
                // Flexing says nothing of it (a family nothing constrains is not flexed), and Finish would refuse it, the sketch left open.
                let there = self.lines.lines.iter().find(|l| l.guid == first).and_then(way);
                if there.zip(here).is_some_and(|(a, b)| a.cross(b).abs() > PARALLEL) {
                    return Err(t("The two lines aren't parallel; a dimension measures between parallel ones.").to_string());
                }
                self.dimensioning = Some(Dimensioning { first: None, ..tool });
                Ok(Some(make(vec![DimRef::Sketch(form, first), DimRef::Sketch(form, g)])))
            }
            (DimKind::Angular, _) => Err(t("Angular dimensions are not offered while sketching yet.").to_string()),
        }
    }
}

impl FamilyDoc {
    /// A dimension made while sketching, held with the sketch once the sketch's family (the draft with the form as drawn, and every
    /// dimension in effect with this one) still flexes for the type previewed. Else why not, nothing held.
    pub fn add_sketch_dimension(&mut self, d: FamilyDimension) -> Result<(), String> {
        let (family, _) = self.sketch_family(Some(&d))?;
        if family.dimensions.len() > MAX_DIMENSIONS {
            return Err(t("There are too many dimensions.").to_string());
        }
        let values = family.values(&self.preview_type(), &BTreeMap::new())?;
        family.flexed(&values).map_err(|e| e.to_string())?;
        if let Some(s) = self.sketch.form.as_mut() {
            s.dims.push(d);
        }
        Ok(())
    }
}
