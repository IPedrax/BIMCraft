//! The drawings of a two-dimensional annotation family: its symbols laid out in its own millimetres, with line styles,
//! fills, text types and the labels that read its parameters. A sheet or a flat view draws them (`crate::render`), and the
//! family editor shows them as it edits them. A component's symbols never come here: they stay plan marks.

use std::collections::{BTreeMap, HashMap};

use super::{Align, Expr, Family, MAX_FORMULA, MAX_PROFILE, P2, VAlign, Val, lettering, not_a_parameter, number};
use crate::model::MAX_TEXT;

/// The most text types one family may hold of its own.
pub const MAX_TEXT_TYPES: usize = 64;

impl Family {
    /// The text type `name` its lettering is in: its own of that name, else the project's (a family made before families had
    /// text types names the project's); none, where neither has it.
    pub fn text_type<'a>(&'a self, project: &'a crate::model::Model, name: &str) -> Option<&'a crate::text::TextType> {
        self.text_types.get(name).or_else(|| project.text_types.get(name))
    }
}

/// A mark an annotation family draws, in its own millimetres and turned by its instance: a polyline or an arc, a solid
/// dot, a label or a fill.
#[derive(Clone, Debug, PartialEq)]
pub enum PaperMark {
    Line {
        pts: Vec<P2>,
        style: Option<String>,
    },
    Dot {
        centre: P2,
        radius: f64,
    },
    /// `angle`: its own Rotation, degrees counter-clockwise, on top of what its instance turns it by.
    Label {
        at: P2,
        height: f64,
        text: String,
        align: Align,
        text_type: Option<String>,
        valign: VAlign,
        wrap: Option<f64>,
        /// Its box's height; none, as tall as its lettering. Nothing is drawn of it.
        box_height: Option<f64>,
        angle: f64,
    },
    /// A Filled or Masking Region: its sketch lines and what they close into, as a drafting filled region's ([`super::Fill::shape`]),
    /// its type, and the line style its boundary is drawn in (none, invisible).
    Fill {
        shape: super::FillShape,
        type_name: Option<String>,
        style: Option<String>,
    },
}

impl PaperMark {
    /// Its mirror image about the family's upright axis, a label still reading left to right: it runs from its point the other
    /// way instead.
    pub(crate) fn flipped(self) -> PaperMark {
        let flip = |p: P2| P2(-p.0, p.1);
        match self {
            PaperMark::Line { pts, style } => PaperMark::Line { pts: pts.into_iter().map(flip).collect(), style },
            PaperMark::Dot { centre, radius } => PaperMark::Dot { centre: flip(centre), radius },
            PaperMark::Label { at, height, text, align, text_type, valign, wrap, box_height, angle } => PaperMark::Label {
                at: flip(at),
                height,
                text,
                align: match align {
                    Align::Left => Align::Right,
                    Align::Right => Align::Left,
                    other => other,
                },
                text_type,
                valign,
                wrap,
                box_height,
                angle: -angle,
            },
            PaperMark::Fill { shape, type_name, style } => PaperMark::Fill { shape: shape.map(flip), type_name, style },
        }
    }
}

/// The family's symbols worked out for `values`: its fills, lines and arcs, dots and labels, each in the order it is
/// listed. `visible` leaves one out; a detail level is the sheet's or a view's, not the family's.
pub fn marks(family: &Family, values: &BTreeMap<String, Val>) -> Result<Vec<PaperMark>, String> {
    Ok(marks_indexed(family, values)?.into_iter().map(|(_, mark)| mark).collect())
}

/// [`marks`], each with the place its symbol has in the family's list: what an editor picks and drags.
pub fn marks_indexed<'a>(family: &'a Family, values: &BTreeMap<String, Val>) -> Result<Vec<(usize, PaperMark)>, String> {
    let mut read: HashMap<&'a str, Result<super::Node, String>> = HashMap::new();
    let mut out = Vec::new();
    for (i, sym) in family.symbols.iter().enumerate() {
        let said = |e: String| format!("symbol {}: {e}", i + 1);
        let ways = usize::from(!sym.line.is_empty())
            + usize::from(sym.arc.is_some())
            + usize::from(sym.text.is_some())
            + usize::from(sym.dot.is_some())
            + usize::from(sym.fill.is_some())
            + usize::from(sym.revisions.is_some());
        if ways != 1 || sym.line.len() > MAX_PROFILE {
            return Err(said(format!(
                "it takes a `line` of up to {MAX_PROFILE} points, an `arc`, a `text`, a `dot`, a `fill` or a title block's `revisions`, one of them"
            )));
        }
        if let Some(v) = &sym.visible
            && number(v, values, &mut read).map_err(said)? == 0.0
        {
            continue;
        }
        let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
        if let Some(t) = &sym.revisions {
            out.extend(t.marks(family, values, sym.style.as_ref(), &mut n)?.into_iter().map(|mark| (i, mark)));
            continue;
        }
        if let Some(f) = &sym.fill {
            let shape = f.shape(&mut n).map_err(said)?;
            out.push((i, PaperMark::Fill { shape, type_name: f.type_name.clone(), style: sym.style.clone() }));
            continue;
        }
        if let Some(c) = &sym.dot {
            let (centre, radius) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?);
            if radius <= 0.0 {
                return Err(said(format!("its dot has radius {radius}; it needs a radius above zero")));
            }
            out.push((i, PaperMark::Dot { centre, radius }));
            continue;
        }
        if let Some(l) = &sym.text {
            let (at, height) = (P2(n(&l.at[0])?, n(&l.at[1])?), n(&l.height)?);
            if height <= 0.0 {
                return Err(said(format!("its text has height {height}; it needs a height above zero")));
            }
            let text = super::label_text(l, values, &family.parameters, family.samples, true).map_err(said)?;
            let wrap = l.wrap.as_ref().map(&mut n).transpose()?;
            if wrap.is_some_and(|w| w <= 0.0) {
                return Err(said("its text wrap needs a width above zero".into()));
            }
            let box_height = l.box_height.as_ref().map(&mut n).transpose()?;
            if box_height.is_some_and(|h| h <= 0.0) {
                return Err(said("its text box needs a height above zero".into()));
            }
            let angle = l.angle.as_ref().map(&mut n).transpose()?.unwrap_or(0.0);
            let (align, text_type, valign) = (l.align, l.text_type.clone(), l.valign);
            out.push((i, PaperMark::Label { at, height, text, align, text_type, valign, wrap, box_height, angle }));
            continue;
        }
        let mut pts = Vec::new();
        for [a, b] in &sym.line {
            pts.push(P2(n(a)?, n(b)?));
        }
        if let Some(c) = &sym.arc {
            let (centre, radius, from, to) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?, n(&c.from)?, n(&c.to)?);
            if radius <= 0.0 || (to - from).abs() > 360.0 || to == from {
                return Err(said(format!(
                    "its arc has radius {radius} and runs from {from} to {to} degrees; it needs a radius above zero and up to a full turn"
                )));
            }
            let steps = ((to - from).abs() / super::ARC_STEP).ceil().max(1.0) as usize;
            pts.extend((0..=steps).map(|k| {
                let (s, c) = (from + (to - from) * k as f64 / steps as f64).to_radians().sin_cos();
                P2(centre.0 + radius * c, centre.1 + radius * s)
            }));
        }
        out.push((i, PaperMark::Line { pts, style: sym.style.clone() }));
    }
    // An array's items but the first: its group's symbols drawn again where each stands, each under its first's place in the
    // list, which picks it.
    if family.arrays.is_empty() {
        return Ok(out);
    }
    let copies = family.arrayed(values)?;
    let mut all = Vec::with_capacity(out.len());
    for (i, mark) in out {
        if let Some(motions) = family.symbols.get(i).and_then(|s| copies.get(&s.guid)) {
            all.extend(motions.iter().map(|r| (i, mark.moved(r))));
        }
        all.push((i, mark));
    }
    Ok(all)
}

impl PaperMark {
    /// The same mark where motion `r` takes it: its points moved and turned, a label's lettering turned with it.
    pub fn moved(&self, r: &crate::array::Rigid) -> PaperMark {
        let f = |p: P2| r.map(p);
        match self {
            PaperMark::Line { pts, style } => PaperMark::Line { pts: pts.iter().map(|p| f(*p)).collect(), style: style.clone() },
            PaperMark::Dot { centre, radius } => PaperMark::Dot { centre: f(*centre), radius: *radius },
            PaperMark::Label { at, height, text, align, text_type, valign, wrap, box_height, angle } => PaperMark::Label {
                at: f(*at),
                height: *height,
                text: text.clone(),
                align: *align,
                text_type: text_type.clone(),
                valign: *valign,
                wrap: *wrap,
                box_height: *box_height,
                angle: angle + r.turn,
            },
            PaperMark::Fill { shape, type_name, style } => {
                PaperMark::Fill { shape: shape.map(f), type_name: type_name.clone(), style: style.clone() }
            }
        }
    }
}

/// A text's box `width` by `height` standing on its point `at` as `align` and `valign` say (its left side, middle or right
/// side on it; its top, middle or bottom), turned `angle` degrees counter-clockwise about it: its corners, bottom left, bottom
/// right, top right and top left as it stands unturned.
pub fn text_box(at: P2, align: Align, valign: VAlign, width: f64, height: f64, angle: f64) -> [P2; 4] {
    let x0 = match align {
        Align::Left => 0.0,
        Align::Center => -width / 2.0,
        Align::Right => -width,
    };
    let y0 = match valign {
        VAlign::Top => -height,
        VAlign::Middle => -height / 2.0,
        VAlign::Bottom => 0.0,
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    [(x0, y0), (x0 + width, y0), (x0 + width, y0 + height), (x0, y0 + height)]
        .map(|(x, y)| P2(at.0 + x * cos - y * sin, at.1 + x * sin + y * cos))
}

/// Where a text's point stands in its box of corners `[x0, y0]` to `[x1, y1]`, unturned, as `align` and `valign` say: what
/// [`text_box`] stands the box on.
pub fn text_box_point(align: Align, valign: VAlign, [x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> P2 {
    let x = match align {
        Align::Left => x0,
        Align::Center => (x0 + x1) / 2.0,
        Align::Right => x1,
    };
    let y = match valign {
        VAlign::Top => y1,
        VAlign::Middle => (y0 + y1) / 2.0,
        VAlign::Bottom => y0,
    };
    P2(x, y)
}

/// The box round what the family draws for `values`, in its own millimetres: `[lo, hi]`, none when it draws nothing.
pub fn bounds(family: &Family, values: &BTreeMap<String, Val>) -> Result<Option<[P2; 2]>, String> {
    let mut lo = P2(f64::INFINITY, f64::INFINITY);
    let mut hi = P2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    let mut at = |p: P2| {
        any = true;
        lo = P2(lo.0.min(p.0), lo.1.min(p.1));
        hi = P2(hi.0.max(p.0), hi.1.max(p.1));
    };
    for mark in marks(family, values)? {
        match mark {
            PaperMark::Line { pts, .. } => pts.into_iter().for_each(&mut at),
            PaperMark::Dot { centre, radius } => {
                at(P2(centre.0 - radius, centre.1 - radius));
                at(P2(centre.0 + radius, centre.1 + radius));
            }
            PaperMark::Label { at: p, height, text, wrap, box_height, align, valign, angle, .. } => {
                let wide = wrap
                    .unwrap_or_else(|| lettering(&text, P2(0.0, 0.0), height, Align::Left).iter().flatten().fold(0.0, |w, q| w.max(q.0)));
                match box_height {
                    // A box given its height: its corners.
                    Some(tall) => text_box(p, align, valign, wide, tall, angle).into_iter().for_each(&mut at),
                    None => {
                        at(p);
                        at(P2(p.0 + wide, p.1 + height));
                    }
                }
            }
            PaperMark::Fill { shape, .. } => shape.rings().flatten().copied().for_each(&mut at),
        }
    }
    Ok(any.then_some([lo, hi]))
}

/// Why its own text types aren't sound, if they aren't: at most [`MAX_TEXT_TYPES`], each named on one line without spaces round
/// it, and each one a note could be lettered in. Any family's, whatever its category.
pub fn check_text_types(family: &Family) -> Result<(), String> {
    if family.text_types.len() > MAX_TEXT_TYPES {
        return Err(format!("it has {} text types; a family holds at most {MAX_TEXT_TYPES}", family.text_types.len()));
    }
    for (name, t) in &family.text_types {
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT || name.chars().any(char::is_control) {
            return Err("a text type of it is named by 1 to 1024 characters on one line".into());
        }
        if name.trim() != name {
            return Err(format!("its text type `{name}` has spaces round its name; name it `{}`", name.trim()));
        }
        t.check_who(&format!("its text type `{name}`"))?;
    }
    Ok(())
}

/// Why its annotation content isn't sound, if it isn't: a fill has rings of three points or more, its formulas are within
/// reach, and its line styles and text types are named shortly. A style's name is the project's, and a text type's the
/// family's or the project's, so only its shape is checked here; a view that lacks it draws the default and says so.
pub fn check(family: &Family) -> Result<(), String> {
    let long = |f: &str| f.chars().count() > MAX_FORMULA;
    for (i, sym) in family.symbols.iter().enumerate() {
        let said = |e: String| format!("symbol {}: {e}", i + 1);
        let ways = usize::from(!sym.line.is_empty())
            + usize::from(sym.arc.is_some())
            + usize::from(sym.text.is_some())
            + usize::from(sym.dot.is_some())
            + usize::from(sym.fill.is_some())
            + usize::from(sym.revisions.is_some());
        if ways != 1 {
            return Err(said(
                "it takes a `line` of up to 64 points, an `arc`, a `text`, a `dot`, a `fill` or a title block's `revisions`, one of them"
                    .into(),
            ));
        }
        if let Some(f) = &sym.fill {
            if f.sketch.is_empty() || f.sketch.len() > super::sketch::MAX_SKETCH {
                return Err(said(format!("a fill's sketch takes 1 to {} lines", super::sketch::MAX_SKETCH)));
            }
            if f.exprs().any(|e| matches!(e, Expr::Formula(f) if long(f))) {
                return Err(said(format!("a formula of it is longer than {MAX_FORMULA} characters")));
            }
            if let Some(t) = &f.type_name
                && (t.trim().is_empty() || t.chars().count() > MAX_TEXT || t.chars().any(char::is_control))
            {
                return Err(said("its fill type is a name of up to 1024 characters on one line".into()));
            }
        }
        if let Some(t) = &sym.revisions {
            t.check(family).map_err(said)?;
        }
        if let Some(s) = &sym.style
            && (s.trim().is_empty() || s.chars().count() > MAX_TEXT || s.chars().any(char::is_control))
        {
            return Err(said("its line style is a name of up to 1024 characters on one line".into()));
        }
        if let Some(l) = &sym.text {
            if let Some(t) = &l.text_type
                && (t.trim().is_empty() || t.chars().count() > MAX_TEXT || t.chars().any(char::is_control))
            {
                return Err(said("its text type is a name of up to 1024 characters on one line".into()));
            }
            for name in super::fields(&l.value).map_err(said)? {
                if !family.reads(name) {
                    return Err(said(format!("its text `{{{name}}}`: {}", not_a_parameter(name, &family.parameters))));
                }
            }
            if l.wrap.as_ref().is_some_and(|w| matches!(w, Expr::Formula(f) if long(f))) {
                return Err(said(format!("its wrap formula is longer than {MAX_FORMULA} characters")));
            }
            // A box's width and height given as numbers are above zero; a formula's is checked where it is worked out.
            if [&l.wrap, &l.box_height].into_iter().flatten().any(|e| matches!(e, Expr::Number(x) if !(*x > 0.0 && x.is_finite()))) {
                return Err(said("its text box needs a width and a height above zero".into()));
            }
            if l.box_height.as_ref().is_some_and(|w| matches!(w, Expr::Formula(f) if long(f))) {
                return Err(said(format!("its box height formula is longer than {MAX_FORMULA} characters")));
            }
            if l.angle.as_ref().is_some_and(|a| matches!(a, Expr::Formula(f) if long(f))) {
                return Err(said(format!("its rotation formula is longer than {MAX_FORMULA} characters")));
            }
        }
    }
    Ok(())
}
