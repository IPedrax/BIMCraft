//! Ellipses and splines as a family's symbolic lines ([`Symbol::curve`]): drawn in plan as a `line` or an `arc` is, their
//! numbers numbers or formulas as a form's sketch line's are, and written in the same fields (`family/sketch.rs`).

use serde::{Deserialize, Serialize};

use super::sketch::{FormCurve, FormLine};
use super::{Expr, MAX_PROFILE, Symbol};
use crate::curves::Curve;
use crate::geom::P2;

/// The most chords one is drawn with, however it winds.
const MOST: usize = 1024;

/// An ellipse, whole or part of one, or a spline: a sketch line's shape with no id of its own, its symbol having one.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolCurve(FormLine);

impl SymbolCurve {
    /// `c` as one: none for a line, an arc or a circle, which a symbol's `line` and `arc` are.
    pub fn new(curve: FormCurve) -> Option<SymbolCurve> {
        let l = FormLine { id: 0, guid: crate::ids::Guid::default(), curve, axis: false };
        l.bent().then_some(SymbolCurve(l))
    }

    /// What `c` is as one, its numbers plain: none for a line, an arc or a circle.
    pub fn of(c: &Curve) -> Option<SymbolCurve> {
        SymbolCurve::new(super::sketch::line_of(&crate::sketch::SketchLine::from(c.clone()))?.curve)
    }

    pub fn shape(&self) -> &FormCurve {
        &self.0.curve
    }

    pub fn exprs(&self) -> Vec<&Expr> {
        self.0.exprs()
    }

    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        self.0.exprs_mut()
    }

    /// The points a spline is written by; none, an ellipse.
    pub fn points(&self) -> Option<&[[Expr; 2]]> {
        match &self.0.curve {
            FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => Some(points),
            _ => None,
        }
    }

    /// A spline's points made `to`: knots of its own go where the points are no longer as many.
    pub fn set_points(&mut self, to: Vec<[Expr; 2]>) {
        match &mut self.0.curve {
            FormCurve::Spline { control, knots } => {
                if control.len() != to.len() {
                    *knots = None;
                }
                *control = to;
            }
            FormCurve::Fit { points, .. } => *points = to,
            _ => {}
        }
    }

    /// Its points (an ellipse's centre, a spline's points), each to be moved.
    pub fn points_mut(&mut self) -> Vec<&mut [Expr; 2]> {
        self.0.points_mut()
    }

    /// The line it is written as.
    pub(super) fn line_mut(&mut self) -> &mut FormLine {
        &mut self.0
    }

    /// The curve it is, its numbers read by `num`; refused where a number can't be read, or what it comes to is no curve.
    pub fn curve<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Curve, String> {
        let c = self.0.curve(num)?.curve;
        c.check("its curve")?;
        Ok(c)
    }

    /// Its handle at `from` dragged to `to` (`draw::drag`), its numbers read by `num`: what moves is written, a formula kept
    /// with the move added. Whether it could be.
    pub fn drag(&mut self, from: P2, to: P2, num: &mut dyn FnMut(&Expr) -> Result<f64, String>) -> bool {
        let Ok(was) = self.0.curve(&mut |e| num(e)) else { return false };
        // Worked out a hundred times as large, so what a symbol a few millimetres across on paper has close together is apart.
        let large = scaled(&was.curve, 100.0);
        let Some(now) = crate::draw::drag(&[large], from * 100.0, to * 100.0).pop() else { return false };
        let now = scaled(&now, 0.01);
        let span = |c: &Curve| if let Curve::Ellipse { span, .. } = c { *span } else { None };
        // An end slid round its ellipse is a new angle.
        if let (Some(a), Some(b), FormCurve::Ellipse { span: Some(e), .. }) = (span(&was.curve), span(&now), &mut self.0.curve) {
            for (e, (a, b)) in e.iter_mut().zip(a.into_iter().zip(b)) {
                *e = super::handles::moved(e, b - a);
            }
        }
        self.0.follow(&now, num).is_ok()
    }
}

/// `c` made `k` times as large about the origin.
fn scaled(c: &Curve, k: f64) -> Curve {
    let mut c = c.clone();
    match &mut c {
        Curve::Poly { points, .. } | Curve::Spline { control: points, .. } | Curve::Fit { points, .. } => {
            points.iter_mut().for_each(|p| *p = *p * k);
        }
        Curve::Circle { centre, radius } => (*centre, *radius) = (*centre * k, *radius * k),
        Curve::Ellipse { centre, radii, .. } => (*centre, *radii) = (*centre * k, radii.map(|r| r * k)),
    }
    c
}

impl Serialize for SymbolCurve {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for SymbolCurve {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<SymbolCurve, D::Error> {
        let l = FormLine::deserialize(d)?;
        if l.id != 0 || !l.guid.is_nil() {
            return Err(serde::de::Error::custom("a symbol's `curve` has no id or guid of its own: its symbol has them"));
        }
        SymbolCurve::new(l.curve).ok_or_else(|| {
            serde::de::Error::custom("a symbol's `curve` is an ellipse or a spline: its `line` is a line, its `arc` an arc or a circle")
        })
    }
}

impl Symbol {
    /// Refused unless it is one thing, and a line of no more points than it may have.
    pub(super) fn check_kind(&self) -> Result<(), String> {
        let ways = [
            !self.line.is_empty(),
            self.arc.is_some(),
            self.curve.is_some(),
            self.text.is_some(),
            self.dot.is_some(),
            self.fill.is_some(),
            self.revisions.is_some(),
            self.flip.is_some(),
        ];
        if ways.into_iter().filter(|w| *w).count() != 1 || self.line.len() > MAX_PROFILE {
            return Err(format!(
                "it takes a `line` of up to {MAX_PROFILE} points, an `arc`, a `curve`, a `text`, a `dot`, a `fill`, a title block's \
                 `revisions` or a `flip`, one of them"
            ));
        }
        Ok(())
    }

    /// The points its `curve` is drawn through, turning no more from one to the next than an arc's do; none without one.
    pub(super) fn curve_points<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Vec<P2>, String> {
        let Some(c) = &self.curve else { return Ok(Vec::new()) };
        Ok(c.curve(num)?.chorded(super::ARC_STEP.to_radians(), 0.02, None, MOST).0)
    }
}
