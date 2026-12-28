//! The Modify tools that edit a symbol's own lines in a family's plan, as they edit a project's detail lines: Offset (a
//! line or an arc a distance off, moved or copied, shown as the pointer goes), Trim/Extend Single and Multiple (a straight
//! line cut back or run on to a boundary, the part clicked kept), Trim/Extend to Corner (two lines to where they cross) and
//! Split Element (a line cut in two where clicked). A line's numbers are worked out for the type shown, so a formula in a
//! line edited becomes its number.
use super::{FamilyEditor, Part, SymbolText};
use crate::lang::t;
use bimcraft_core::family::linework::SymbolCurve;
use bimcraft_core::family::{Expr, Symbol, worth};
use bimcraft_core::geom::P2;

/// Points as a symbol's line holds them.
fn exprs(pts: &[P2]) -> Vec<[Expr; 2]> {
    pts.iter().map(|p| [Expr::Number(p.0), Expr::Number(p.1)]).collect()
}

/// Where `q` falls along the line from `a` to `b`: 0 at `a`, 1 at `b`.
fn along(a: P2, b: P2, q: P2) -> f64 {
    let d = b - a;
    let l = d.dot(d);
    if l <= 1e-18 { 0.0 } else { (q - a).dot(d) / l }
}

/// The straight line `(a, b)` taken to `x`, a point of the line it runs along: cut back where `x` falls on it, the part
/// `q` is on kept; run on from the end nearer `x` where it falls past it.
pub(crate) fn trimmed((a, b): (P2, P2), x: P2, q: P2) -> (P2, P2) {
    let tx = along(a, b, x);
    if tx > 1e-9 && tx < 1.0 - 1e-9 {
        if along(a, b, q) < tx { (a, x) } else { (x, b) }
    } else if tx <= 0.5 {
        (x, b)
    } else {
        (a, x)
    }
}

/// The open line through `pts` `d` off to its left (a negative `d`, its right): each piece moved square to itself, the
/// corners where the pieces moved meet.
pub(crate) fn offset_points(pts: &[P2], d: f64) -> Option<Vec<P2>> {
    let left = |a: P2, b: P2| {
        let w = b - a;
        let l = w.length();
        (l > 1e-9).then_some(P2(-w.1 / l, w.0 / l))
    };
    let pieces: Vec<(P2, P2)> = pts.windows(2).filter_map(|w| left(w[0], w[1]).map(|n| (w[0] + n * d, w[1] + n * d))).collect();
    let (first, last) = (pieces.first()?, pieces.last()?);
    let mut out = vec![first.0];
    for w in pieces.windows(2) {
        out.push(bimcraft_core::geom::line_intersection(w[0].0, w[0].1, w[1].0, w[1].1).unwrap_or(w[0].1));
    }
    out.push(last.1);
    Some(out)
}

impl FamilyEditor {
    /// Symbol `i` as the family has it, and its line's points worked out (none for what isn't a line).
    fn symbol_now(&self, i: usize) -> Result<(Symbol, Vec<P2>), String> {
        let f = self.family()?;
        let values = self.values();
        let y = f.symbols.get(i).cloned().ok_or_else(|| t("That symbol is no longer there.").to_string())?;
        let mut pts = Vec::with_capacity(y.line.len());
        for [x, z] in &y.line {
            pts.push(P2(worth(x, &values)?, worth(z, &values)?));
        }
        Ok((y, pts))
    }

    /// Symbol `i`'s straight line, when it is a line of two points.
    fn straight_symbol(&self, i: usize) -> Result<(Symbol, (P2, P2)), String> {
        let (y, pts) = self.symbol_now(i)?;
        match (self.symbols.get(i).map(|s| s.part), pts.as_slice()) {
            (Some(Part::Line), [a, b]) => Ok((y, (*a, *b))),
            _ => {
                Err(t("Trim/Extend takes a straight line of two points: an arc, a curve, a region or a line of more points stays as it is. Edit Lines trims an ellipse or a spline.")
                    .to_string())
            }
        }
    }

    /// Symbol `i` made `y`, kept where it is in the list.
    fn put_symbol(&mut self, i: usize, y: &Symbol) {
        if let Some(slot) = self.symbols.get_mut(i) {
            *slot = SymbolText::of(y);
        }
    }

    /// Trim/Extend Single or Multiple: symbol `i`'s line cut back or run on to the line through `onto`, the part clicked at
    /// `q` kept.
    pub(crate) fn trim_symbol(&mut self, i: usize, (c, d): (P2, P2), q: P2) -> Result<(), String> {
        let (mut y, (a, b)) = self.straight_symbol(i)?;
        let Some(x) = bimcraft_core::geom::line_intersection(a, b, c, d) else {
            return Err(t("They run the same way: they never meet.").to_string());
        };
        let (a, b) = trimmed((a, b), x, q);
        if a.dist(b) < 1e-6 {
            return Err(t("Nothing of the line would be left.").to_string());
        }
        y.line = exprs(&[a, b]);
        self.put_symbol(i, &y);
        Ok(())
    }

    /// Trim/Extend to Corner: symbol `i`'s line and symbol `j`'s run on or cut back to where they cross, each keeping the
    /// part it was clicked on (`qi`, `qj`).
    pub(crate) fn corner_symbols(&mut self, (i, qi): (usize, P2), (j, qj): (usize, P2)) -> Result<(), String> {
        if i == j {
            return Err(t("Pick a second line.").to_string());
        }
        let (mut yi, li) = self.straight_symbol(i)?;
        let (mut yj, lj) = self.straight_symbol(j)?;
        let Some(x) = bimcraft_core::geom::line_intersection(li.0, li.1, lj.0, lj.1) else {
            return Err(t("They run the same way: they never meet.").to_string());
        };
        let (ni, nj) = (trimmed(li, x, qi), trimmed(lj, x, qj));
        if ni.0.dist(ni.1) < 1e-6 || nj.0.dist(nj.1) < 1e-6 {
            return Err(t("Nothing of the line would be left.").to_string());
        }
        yi.line = exprs(&[ni.0, ni.1]);
        yj.line = exprs(&[nj.0, nj.1]);
        self.put_symbol(i, &yi);
        self.put_symbol(j, &yj);
        Ok(())
    }

    /// Split Element: symbol `i`'s line cut in two where `q` falls on it, the second part a symbol of its own in the same
    /// groups, right after it.
    pub(crate) fn split_symbol(&mut self, i: usize, q: P2) -> Result<(), String> {
        let (y, pts) = self.symbol_now(i)?;
        if self.symbols.get(i).map(|s| s.part) != Some(Part::Line) || pts.len() < 2 {
            return Err(t("Split Element takes a line: an arc, a curve, a text or a region stays whole.").to_string());
        }
        // The piece clicked, and the point on it.
        let (k, x) = pts
            .windows(2)
            .enumerate()
            .map(|(k, w)| (k, w[0] + (w[1] - w[0]) * along(w[0], w[1], q).clamp(0.0, 1.0)))
            .min_by(|a, b| a.1.dist(q).total_cmp(&b.1.dist(q)))
            .ok_or_else(|| t("Split Element takes a line.").to_string())?;
        let (first, second): (Vec<P2>, Vec<P2>) =
            (pts[..=k].iter().copied().chain([x]).collect(), [x].into_iter().chain(pts[k + 1..].iter().copied()).collect());
        if first.windows(2).all(|w| w[0].dist(w[1]) < 1e-6) || second.windows(2).all(|w| w[0].dist(w[1]) < 1e-6) {
            return Err(t("Click along the line, not at its end.").to_string());
        }
        let mut a = y.clone();
        a.line = exprs(&first);
        let mut b = y.clone();
        b.line = exprs(&second);
        (b.id, b.guid) = (Default::default(), bimcraft_core::model::Guid::new());
        for g in self.groups.iter_mut().filter(|g| g.symbols.contains(&y.guid)) {
            g.symbols.push(b.guid);
        }
        for d in &mut self.dimensions {
            for r in &mut d.refs {
                if let bimcraft_core::family::DimRef::Symbol(g, None, edge, _) = r
                    && *g == y.guid
                    && *edge > k
                {
                    (*g, *edge) = (b.guid, *edge - k);
                }
            }
        }
        self.put_symbol(i, &a);
        self.symbols.insert(i + 1, SymbolText::of(&b));
        Ok(())
    }

    /// Offset: symbol `i` (a line, an arc or a curve) `d` off the piece `(a, b)` of it that was picked, toward `q`: a line moved
    /// square to each of its pieces, an arc its radius more or less, an ellipse or a spline a spline beside it.
    pub(crate) fn offset_symbol(&self, i: usize, (a, b): (P2, P2), q: P2, d: f64) -> Result<Symbol, String> {
        let (mut y, pts) = self.symbol_now(i)?;
        let values = self.values();
        let toward_left = (q - a).cross(b - a) < 0.0;
        match self.symbols.get(i).map(|s| s.part) {
            Some(Part::Line) => {
                let moved =
                    offset_points(&pts, if toward_left { d } else { -d }).ok_or_else(|| t("The line has no length.").to_string())?;
                y.line = exprs(&moved);
                Ok(y)
            }
            Some(Part::Arc) => {
                let c = y.arc.as_mut().ok_or_else(|| t("The arc is no longer there.").to_string())?;
                let (centre, r) = (P2(worth(&c.centre[0], &values)?, worth(&c.centre[1], &values)?), worth(&c.radius, &values)?);
                let r2 = if q.dist(centre) > r { r + d } else { r - d };
                if r2 <= 1e-6 {
                    return Err(t("The arc would have no radius left: offset it outward, or by less.").to_string());
                }
                c.radius = Expr::Number(r2);
                Ok(y)
            }
            // An ellipse or a spline beside itself, a spline of numbers, on the side of `q`.
            Some(Part::Curve) => {
                let c = y.curve.as_deref().ok_or_else(|| t("The curve is no longer there.").to_string())?;
                let beside = bimcraft_core::draw::pick(&c.curve(&mut |e| worth(e, &values))?, q, d);
                let made = beside.as_ref().and_then(SymbolCurve::of);
                y.curve = Some(Box::new(made.ok_or_else(|| t("That line can't be offset so far.").to_string())?));
                Ok(y)
            }
            _ => Err(t("Offset takes a symbol's lines, arcs and curves.").to_string()),
        }
    }

    /// Offset done: symbol `i` made `y`, or (`copy`) `y` added after it as a new symbol, selected.
    pub(crate) fn offset_done(&mut self, i: usize, mut y: Symbol, copy: bool) {
        if copy {
            (y.id, y.guid) = (Default::default(), bimcraft_core::model::Guid::new());
            self.symbols.push(SymbolText::of(&y));
            let k = self.symbols.len() - 1;
            self.selection.apply(&[super::select_box::Picked::Symbol(k)], super::select_box::How::Replace);
        } else {
            self.put_symbol(i, &y);
        }
    }
}

/// The points a line, an arc or a curve symbol `y` is drawn through, for an offset's preview.
pub(crate) fn outline(y: &Symbol, values: &std::collections::BTreeMap<String, bimcraft_core::family::Val>) -> Vec<P2> {
    let n = |e: &Expr| worth(e, values).unwrap_or(0.0);
    if let Some(c) = &y.arc {
        let (centre, r, from, to) = (P2(n(&c.centre[0]), n(&c.centre[1])), n(&c.radius), n(&c.from), n(&c.to));
        let steps = 48;
        return (0..=steps)
            .map(|k| {
                let (s, cs) = (from + (to - from) * f64::from(k) / f64::from(steps)).to_radians().sin_cos();
                P2(centre.0 + r * cs, centre.1 + r * s)
            })
            .collect();
    }
    if let Some(c) = &y.curve {
        return c.curve(&mut |e| worth(e, values)).map(|c| c.points()).unwrap_or_default();
    }
    y.line.iter().map(|[x, z]| P2(n(x), n(z))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_back_on_the_side_clicked_or_run_on_from_its_nearer_end() {
        let l = (P2(0.0, 0.0), P2(10.0, 0.0));
        assert_eq!(trimmed(l, P2(4.0, 0.0), P2(8.0, 0.0)), (P2(4.0, 0.0), P2(10.0, 0.0)));
        assert_eq!(trimmed(l, P2(4.0, 0.0), P2(1.0, 0.0)), (P2(0.0, 0.0), P2(4.0, 0.0)));
        assert_eq!(trimmed(l, P2(15.0, 0.0), P2(1.0, 0.0)), (P2(0.0, 0.0), P2(15.0, 0.0)));
        assert_eq!(trimmed(l, P2(-5.0, 0.0), P2(9.0, 0.0)), (P2(-5.0, 0.0), P2(10.0, 0.0)));
    }

    #[test]
    fn an_offset_line_keeps_its_corners_mitred() {
        let pts = [P2(0.0, 0.0), P2(10.0, 0.0), P2(10.0, 10.0)];
        // To its left (inside the turn).
        assert_eq!(offset_points(&pts, 1.0).unwrap(), [P2(0.0, 1.0), P2(9.0, 1.0), P2(9.0, 10.0)]);
    }
}
