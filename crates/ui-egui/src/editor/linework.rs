//! Edit Lines: a family's symbolic lines selected (lines, arcs, circles, ellipses and splines its plans draw, which the line
//! tool makes: `line_tool.rs`) sketched again together on Ref. Level, with the whole Draw panel, their handles and
//! Trim/Extend. What isn't changed keeps its formulas; what is keeps its line style, subcategory, colour and visibility. An
//! ellipse's and a spline's grips and Properties are here too, and Join into Polyline: those that meet made one.

use std::collections::BTreeMap;

use bimcraft_core::curves::Curve;
use bimcraft_core::family::linework::SymbolCurve;
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{Expr, Kind as Holds, MAX_SYMBOLS, PlaneRef, REF_LEVEL, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Model;
use bimcraft_core::sketch::SketchLine;
use bimcraft_i18n::msg;
use eframe::egui::{Align, Layout, Ui};

use super::line_tool::symbols_of;
use super::select_box::{How, Picked};
use super::sketch::reader;
use super::{FamilyEditor, Part, SymbolText, expr_text, text_expr, text_profile};
use crate::adaptive_editor::{Field, Slot};
use crate::draw::Shape;
use crate::lang::{t, tf};

/// The symbols a linework sketch opened, each by its place among the family's, with the line it is in the sketch and where
/// that was: one still there keeps its formulas.
pub(crate) struct Linework {
    opened: Vec<(usize, Guid, Curve)>,
}

impl Linework {
    /// The symbols it opened, by their places.
    pub(super) fn symbols(&self) -> Vec<usize> {
        self.opened.iter().map(|(i, ..)| *i).collect()
    }
}

impl SymbolText {
    /// Whether it is a spline, whose points Properties show as a line's.
    pub(super) fn spline(&self) -> bool {
        self.part == Part::Curve && self.curve.as_ref().is_some_and(|c| c.points().is_some())
    }

    /// The Draw panel's shape that draws another like it: an ellipse or part of one, a spline by its points or through them.
    pub(super) fn curve_shape(&self) -> Shape {
        match self.curve.as_ref().map(|c| c.shape()) {
            Some(FormCurve::Ellipse { span: Some(_), .. }) => Shape::PartialEllipse,
            Some(FormCurve::Spline { .. }) => Shape::Spline,
            Some(FormCurve::Fit { .. }) => Shape::FitSpline,
            _ => Shape::Ellipse,
        }
    }

    /// Whether any number of its line, arc or curve is a formula.
    fn formulas(&self) -> bool {
        let Ok(y) = self.symbol() else { return false };
        let arc = y.arc.iter().flat_map(|a| a.centre.iter().chain([&a.radius, &a.from, &a.to]));
        let curve = y.curve.iter().flat_map(|c| c.exprs());
        y.line.iter().flatten().chain(arc).chain(curve).any(|e| matches!(e, Expr::Formula(_)))
    }

    /// Its ellipse or spline as typed now; none for another symbol.
    pub(super) fn curve_now(&self) -> Result<Option<SymbolCurve>, String> {
        let Some(mut c) = self.curve.as_deref().cloned() else { return Ok(None) };
        if c.points().is_some() {
            c.set_points(text_profile(&self.line)?);
        } else {
            c.exprs_mut().into_iter().zip(&self.nums).for_each(|(e, s)| *e = text_expr(s));
        }
        Ok(Some(c))
    }

    /// Made the ellipse or spline `c`.
    pub(super) fn set_curve(&mut self, c: SymbolCurve) {
        self.part = Part::Curve;
        self.line = c.points().map(super::profile_text).unwrap_or_default();
        self.nums = if c.points().is_some() { Vec::new() } else { c.exprs().into_iter().map(expr_text).collect() };
        self.curve = Some(Box::new(c));
    }

    /// The curve it is, its numbers read by `num`; none for a text, a dot or a fill.
    fn drawn(&self, num: &mut dyn FnMut(&Expr) -> Result<f64, String>) -> Result<Option<Curve>, String> {
        let c = match self.part {
            Part::Line => {
                let mut points = Vec::new();
                for [x, y] in text_profile(&self.line)? {
                    points.push(P2(num(&x)?, num(&y)?));
                }
                Curve::Poly { points, arcs: Vec::new(), closed: false }
            }
            Part::Arc => {
                let mut n = |s: &str| num(&text_expr(s));
                let (centre, radius) = (P2(n(&self.centre[0])?, n(&self.centre[1])?), n(&self.radius)?);
                let (from, to) = (n(&self.from)?, n(&self.to)?);
                if (to - from).abs() >= 360.0 {
                    Curve::Circle { centre, radius }
                } else {
                    let at = |a: f64| centre + P2(a.to_radians().cos(), a.to_radians().sin()) * radius;
                    Curve::arc(at(from), at(to), to - from)
                }
            }
            Part::Curve => match self.curve_now()? {
                Some(c) => c.curve(&mut |e| num(e))?,
                None => return Ok(None),
            },
            Part::Text | Part::Dot | Part::Fill | Part::Revisions | Part::Flip(_) => return Ok(None),
        };
        c.check("its line")?;
        Ok(Some(c))
    }
}

impl FamilyEditor {
    /// The symbolic lines, arcs and curves of the plan selected, by their places; none where anything else is selected with
    /// them, one drawn on an upright plane too.
    pub(crate) fn selected_linework(&self) -> Vec<usize> {
        let line = |p: &Picked| match p {
            Picked::Symbol(i) => self
                .symbols
                .get(*i)
                .is_some_and(|y| y.host.is_ref_level() && matches!(y.part, Part::Line | Part::Arc | Part::Curve))
                .then_some(*i),
            _ => None,
        };
        self.selection.items().iter().map(line).collect::<Option<Vec<usize>>>().unwrap_or_default()
    }

    /// The symbols a linework sketch has open: the view leaves them out, the sketch standing for them.
    pub(super) fn sketched_symbols(&self) -> Vec<usize> {
        self.sketch.as_ref().and_then(|s| s.linework.as_ref()).map(Linework::symbols).unwrap_or_default()
    }

    /// Edit Lines: the symbolic lines selected, sketched again.
    pub(crate) fn edit_linework(&mut self) -> Result<(), String> {
        let selected = self.selected_linework();
        self.linework_sketch(selected)?;
        if let Some(s) = self.sketch.as_mut() {
            s.set_tool(None, false);
        }
        Ok(())
    }

    /// Join into Polyline: the straight symbolic lines at `of` (all of them when none) that meet end to end made polylines where they look
    /// the same joined (`family/join.rs`), drawn by project `m`'s styles; how many symbols fewer there are. Those joined stay
    /// selected as the ones they went into.
    pub(crate) fn join_linework(&mut self, of: &[usize], m: &Model) -> Result<usize, String> {
        let mut family = self.family()?;
        let among = (!of.is_empty()).then(|| of.iter().copied().collect());
        let done = family.join_lines(among.as_ref(), m);
        let mut left = family.symbols.iter();
        for (i, slot) in self.symbols.iter_mut().enumerate().filter(|(i, _)| !done.gone.contains(i)) {
            let Some(y) = left.next() else { break };
            if done.longer.contains(&i) {
                *slot = SymbolText { ident: slot.ident, ..SymbolText::of(y) };
            }
        }
        for i in done.gone.iter().rev() {
            self.remove_symbol(*i);
        }
        Ok(done.gone.len())
    }

    /// How many symbols a family of its category holds.
    pub(crate) fn most_symbols(&self) -> usize {
        if self.category == bimcraft_core::family::Category::TitleBlock {
            bimcraft_core::family::title_block::MAX_SYMBOLS
        } else {
            MAX_SYMBOLS
        }
    }

    /// Sketch mode on Ref. Level, in a plan, on the symbols at `of` as the type previewed works them out.
    fn linework_sketch(&mut self, of: Vec<usize>) -> Result<(), String> {
        self.last_tool = None;
        if self.adaptive.is_some() || self.sketch.is_some() {
            return Err(t("Finish or cancel the sketch first.").to_string());
        }
        let values = self.values();
        let mut num = reader(&values);
        let (mut lines, mut opened) = (Vec::new(), Vec::new());
        for i in of {
            let Some(y) = self.symbols.get(i) else { continue };
            let Some(curve) = y.drawn(&mut num).map_err(|e| format!("{}: {e}", self.symbol_name(i)))? else { continue };
            let line = SketchLine { guid: Guid::new(), ..SketchLine::from(curve.clone()) };
            opened.push((i, line.guid, curve));
            lines.push(line);
        }
        if !matches!(self.views.shown, Some(Which::Plan | Which::Ceiling)) {
            self.views.show(Some(Which::Plan));
        }
        self.views.symbol = None;
        self.start_form_sketch(None, bimcraft_core::family::forms::FormKind::Extrusion, false, PlaneRef::Plane(REF_LEVEL), lines);
        if let Some(s) = self.sketch.as_mut() {
            s.linework = Some(Linework { opened });
        }
        Ok(())
    }

    /// Cancel Edit Mode for symbolic lines: those opened selected again, as they were.
    pub(super) fn cancel_linework(&mut self) {
        let of: Vec<Picked> = self.sketched_symbols().into_iter().map(Picked::Symbol).collect();
        self.sketch = None;
        self.selection.apply(&of, How::Replace);
    }

    /// Finish Edit Mode for symbolic lines: each line that is still where it was opened stays the symbol it was, formulas and
    /// all; one changed is that symbol made again; one taken out goes with its symbol, and one drawn is a new symbol, in the
    /// line style, subcategory and colour of the first opened. Refused where nothing is drawn, or there would be too many.
    pub(super) fn finish_linework(&mut self) -> Result<(), String> {
        let Some(s) = self.sketch.as_ref() else { return Ok(()) };
        let Some(work) = s.linework.as_ref() else { return Ok(()) };
        if s.sketch.lines.is_empty() {
            return Err(t("Nothing is drawn: draw a line or a curve, or Cancel Edit Mode.").to_string());
        }
        let first = work.opened.first().and_then(|(i, ..)| self.symbols.get(*i)).cloned();
        let blank = SymbolText::blank(Part::Line);
        let look = match first {
            Some(f) => SymbolText { style: f.style, subcategory: f.subcategory, color: f.color, ..blank },
            None => blank,
        };
        // What each symbol opened becomes, and what is new; a line split in two goes on as the symbol and a new one.
        let mut kept: Vec<Option<SymbolText>> = vec![None; work.opened.len()];
        let mut new: Vec<SymbolText> = Vec::new();
        let mut worked_out = 0;
        for l in &s.sketch.lines {
            l.curve.check("the line")?;
            let was = work.opened.iter().position(|(_, g, _)| *g == l.guid).filter(|k| kept[*k].is_none());
            let Some((k, y)) = was.and_then(|k| Some((k, self.symbols.get(work.opened[k].0)?))) else {
                new.extend(symbols_of(&l.curve, &look));
                continue;
            };
            if super::sketch_dims::same(&l.curve, &work.opened[k].2) {
                kept[k] = Some(y.clone());
                continue;
            }
            worked_out += usize::from(y.formulas());
            let mut made = symbols_of(&l.curve, y).into_iter();
            kept[k] = made.next().map(|m| SymbolText { ident: y.ident, ..m });
            new.extend(made);
        }
        let mut places = work.symbols();
        let count = self.symbols.len() + new.len() - kept.iter().filter(|k| k.is_none()).count();
        if count > self.most_symbols() {
            return Err(tf(
                "This makes {} symbols, and a family's plans draw up to {}: draw fewer, or cancel and use Join into Polyline on those that meet.",
                &[&count.to_string(), &self.most_symbols().to_string()],
            ));
        }
        self.sketch = None;
        let mut gone = Vec::new();
        for (i, y) in places.iter().zip(kept) {
            match (self.symbols.get_mut(*i), y) {
                (Some(slot), Some(y)) => *slot = y,
                _ => gone.push(*i),
            }
        }
        places.retain(|i| !gone.contains(i));
        places.extend(self.symbols.len()..self.symbols.len() + new.len());
        self.symbols.extend(new);
        gone.sort_unstable();
        for i in gone.into_iter().rev() {
            self.remove_symbol(i);
            places.iter_mut().filter(|p| **p > i).for_each(|p| *p -= 1);
        }
        let made: Vec<Picked> = places.into_iter().map(Picked::Symbol).collect();
        self.selection.apply(&made, How::Replace);
        if worked_out > 0 {
            self.views.note = Some(tf("Symbolic lines changed whose formulas are now numbers: {}", &[&worked_out.to_string()]));
        }
        Ok(())
    }

    /// The grips ellipse or spline `i` shows where it is selected: its handles, as the type previewed works it out.
    pub(super) fn curve_grips(&self, i: usize, values: &BTreeMap<String, Val>) -> Option<Vec<P2>> {
        let y = self.symbols.get(i).filter(|y| y.part == Part::Curve)?;
        Some(y.curve_now().ok()??.curve(&mut reader(values)).ok()?.handles())
    }

    /// Handle `k` of ellipse or spline `i` dragged to `to`.
    pub(super) fn drag_curve(&mut self, i: usize, k: usize, to: P2) {
        let values = self.values();
        let Some(from) = self.curve_grips(i, &values).and_then(|g| g.get(k).copied()) else { return };
        let Some(y) = self.symbols.get_mut(i) else { return };
        if let Ok(Some(mut c)) = y.curve_now()
            && c.drag(from, to, &mut reader(&values))
        {
            y.set_curve(c);
        }
    }
}

/// An ellipse's rows in Properties: its centre, its radii, its angle, and where part of one begins and ends, each with "=".
pub(super) fn rows(ui: &mut Ui, y: &mut SymbolText, links: &mut super::association::Controls, i: usize, w: f32) {
    let Some(FormCurve::Ellipse { angle, span, .. }) = y.curve.as_ref().map(|c| c.shape()) else { return };
    let mut names = vec![
        (msg!("Centre X"), Holds::Length),
        (msg!("Centre Y"), Holds::Length),
        (msg!("First Radius"), Holds::Length),
        (msg!("Second Radius"), Holds::Length),
    ];
    if angle.is_some() {
        names.push((msg!("Angle"), Holds::Angle));
    }
    if span.is_some() {
        names.extend([(msg!("From (degrees)"), Holds::Angle), (msg!("To (degrees)"), Holds::Angle)]);
    }
    for (k, ((name, kind), text)) in names.into_iter().zip(&mut y.nums).enumerate() {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(t(name)));
        links.field(ui, format!("{} {}", t(name), i + 1), text, w, kind, (Field::Symbol(Slot::Number(k)), i));
        ui.end_row();
    }
}
