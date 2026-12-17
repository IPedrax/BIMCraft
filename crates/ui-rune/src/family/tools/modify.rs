//! The Modify tools of a family document's plans and elevations (slice 6, egui's `editor/modify.rs` without its sketch and {3D} halves):
//! Move, Copy, Rotate, Mirror - Pick Axis, Mirror - Draw Axis, Scale and Offset on what is selected or clicked. Pure: the tool in hand
//! with the points clicked so far (`Tool`), the Options Bar's settings (`Options`), what a click comes to (`click`, a `Next`: the next
//! state of the tool, or the edit it asks for), the view's way into the family's axes (`Space`), the status line's prompt and why a tool
//! cannot be picked (`blocked`), and the map a tool would do with the pointer where it is (`preview_map`). `edit.rs` does the edits.

use bimcraft_core::family::constraints::Transform;
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::geom::P2;
use bimcraft_core::units::Units;

use crate::family::select::Picked;
use crate::lang::{t, tf};

/// A Modify tool in hand, with the points clicked so far (the view's millimetres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    /// Move, or Copy (`copy`): the point it moves from.
    Move {
        copy: bool,
        from: Option<P2>,
    },
    /// Rotate: the centre (none until it is found where the selection is shown), the ray it turns from, and Place Centre waiting for a click.
    Rotate {
        centre: Option<P2>,
        start: Option<P2>,
        placing: bool,
    },
    /// Mirror: Pick Axis, or Draw Axis (`draw`) with its first point.
    Mirror {
        draw: bool,
        start: Option<P2>,
    },
    /// Scale: its origin, then (Graphical) the point it is measured from.
    Scale {
        origin: Option<P2>,
        first: Option<P2>,
    },
    Offset,
}

/// The tools as the Modify panel lists them, nothing clicked.
pub const ALL: [Tool; 7] = [
    Tool::Move { copy: false, from: None },
    Tool::Move { copy: true, from: None },
    Tool::Rotate { centre: None, start: None, placing: false },
    Tool::Mirror { draw: false, start: None },
    Tool::Mirror { draw: true, start: None },
    Tool::Scale { origin: None, first: None },
    Tool::Offset,
];

impl Tool {
    /// Its name on the ribbon, in English.
    pub fn label(&self) -> &'static str {
        match self {
            Tool::Move { copy: false, .. } => "Move",
            Tool::Move { copy: true, .. } => "Copy",
            Tool::Rotate { .. } => "Rotate",
            Tool::Mirror { draw: false, .. } => "Mirror - Pick Axis",
            Tool::Mirror { draw: true, .. } => "Mirror - Draw Axis",
            Tool::Scale { .. } => "Scale",
            Tool::Offset => "Offset",
        }
    }

    /// What its button is keyed by.
    pub fn key(&self) -> &'static str {
        match self {
            Tool::Move { copy: false, .. } => "move",
            Tool::Move { copy: true, .. } => "copy",
            Tool::Rotate { .. } => "rotate",
            Tool::Mirror { draw: false, .. } => "mirror-pick",
            Tool::Mirror { draw: true, .. } => "mirror-draw",
            Tool::Scale { .. } => "scale",
            Tool::Offset => "offset",
        }
    }

    /// Whether it is the same tool as `other`, whatever has been clicked.
    pub fn same(&self, other: &Tool) -> bool {
        match (self, other) {
            (Tool::Move { copy: a, .. }, Tool::Move { copy: b, .. }) => a == b,
            (Tool::Mirror { draw: a, .. }, Tool::Mirror { draw: b, .. }) => a == b,
            (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
        }
    }

    /// The tool as it is picked, nothing clicked, Rotate's centre to be found again: what another view starts from.
    pub fn fresh(&self) -> Tool {
        match *self {
            Tool::Move { copy, .. } => Tool::Move { copy, from: None },
            Tool::Rotate { .. } => Tool::Rotate { centre: None, start: None, placing: false },
            Tool::Mirror { draw, .. } => Tool::Mirror { draw, start: None },
            Tool::Scale { .. } => Tool::Scale { origin: None, first: None },
            Tool::Offset => Tool::Offset,
        }
    }

    /// The tool as it was picked, the points clicked let go (the centre Rotate found kept); none when there were none.
    pub fn back(&self) -> Option<Tool> {
        let back = match *self {
            Tool::Move { copy, from: Some(_) } => Tool::Move { copy, from: None },
            Tool::Rotate { centre, start, placing } if start.is_some() || placing => Tool::Rotate { centre, start: None, placing: false },
            Tool::Mirror { draw, start: Some(_) } => Tool::Mirror { draw, start: None },
            Tool::Scale { origin: Some(_), .. } => Tool::Scale { origin: None, first: None },
            _ => return None,
        };
        Some(back)
    }

    /// Whether it acts on what is selected, rather than on what is clicked.
    pub fn on_selection(&self) -> bool {
        !matches!(self, Tool::Offset)
    }
}

/// The Options Bar's switches, kept for the session: Move's and Copy's Constrain and Multiple, Rotate's Copy, Mirror's Copy (on at first),
/// Scale's Graphical or Numerical, Offset's Copy (on at first). The typed angle, factor and distance are boxes of `Tools`.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub constrain: bool,
    pub multiple: bool,
    pub rotate_copy: bool,
    pub mirror_copy: bool,
    pub numerical: bool,
    pub offset_copy: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { constrain: false, multiple: false, rotate_copy: false, mirror_copy: true, numerical: false, offset_copy: true }
    }
}

/// The view's way into the family's space: where its origin is and its two ways, so a point of it (mm) is a point of the family's.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    pub origin: [f64; 3],
    pub across: [f64; 3],
    pub up: [f64; 3],
}

impl Space {
    pub fn of(st: &Staged, which: Which) -> Space {
        Space { origin: st.from_view(which, P2(0.0, 0.0)), across: st.vector(which, P2(1.0, 0.0)), up: st.vector(which, P2(0.0, 1.0)) }
    }

    pub fn point(&self, q: P2) -> [f64; 3] {
        std::array::from_fn(|k| self.origin[k] + self.across[k] * q.0 + self.up[k] * q.1)
    }

    /// A step `v` in the view as a step in the family's axes.
    pub fn vector(&self, v: P2) -> [f64; 3] {
        std::array::from_fn(|k| self.across[k] * v.0 + self.up[k] * v.1)
    }

    /// Toward whoever looks at the view: what a turn counter-clockwise on screen turns about.
    pub fn toward(&self) -> [f64; 3] {
        let (a, b) = (self.across, self.up);
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    /// A turn of `degrees` counter-clockwise on screen about `centre`.
    pub fn rotate(&self, centre: P2, degrees: f64) -> Transform {
        Transform::Rotate { centre: self.point(centre), axis: self.toward(), degrees }
    }

    /// A mirror across the line through `a` and `b`, square to the view.
    pub fn mirror(&self, (a, b): (P2, P2)) -> Transform {
        let d = self.vector(b - a);
        let n = self.toward();
        let normal = [d[1] * n[2] - d[2] * n[1], d[2] * n[0] - d[0] * n[2], d[0] * n[1] - d[1] * n[0]];
        Transform::Mirror { point: self.point(a), normal }
    }

    /// A scale by `factor` about `centre`, in the view's plane alone.
    pub fn scale(&self, centre: P2, factor: f64) -> Transform {
        Transform::Scale { centre: self.point(centre), factor, normal: self.toward() }
    }
}

/// The drag's way in the view, from where the button went down: what the selection moves by. With Shift held it is square to the view's
/// axes, from where the drag began; nothing else reads the pointer for a move.
pub fn delta(from: P2, to: P2, shift: bool) -> P2 {
    let to = if shift { bimcraft_core::snap::orthogonal_step(from, to).0 } else { to };
    P2(to.0 - from.0, to.1 - from.1)
}

/// What a click where the Scale tool is gives as its factor: Numerical, the typed one; Graphical, how far `to` is from `origin` over how
/// far `first` is.
fn factor_of(o: &Options, text: &str, origin: P2, first: Option<P2>, to: P2) -> Option<f64> {
    if o.numerical {
        return text.trim().parse::<f64>().ok();
    }
    let d = origin.dist(first?);
    (d > 1e-6).then(|| origin.dist(to) / d)
}

/// The map of the view's points a tool would do with the pointer at `to`: what its preview draws the selection through.
pub fn preview_map(tool: &Tool, o: &Options, factor: &str, to: P2, shift: bool, axis: Option<(P2, P2)>) -> Option<Box<dyn Fn(P2) -> P2>> {
    match *tool {
        Tool::Move { from: Some(a), .. } => {
            let d = delta(a, to, shift || o.constrain);
            Some(Box::new(move |q| q + d))
        }
        Tool::Rotate { centre: Some(c), start: Some(s), placing: false } => {
            let (sn, cs) = crate::tooling::angle_between(c, s, to).to_radians().sin_cos();
            Some(Box::new(move |q| {
                let v = q - c;
                P2(c.0 + v.0 * cs - v.1 * sn, c.1 + v.0 * sn + v.1 * cs)
            }))
        }
        Tool::Mirror { draw: true, start: Some(a) } => mirror_map(a, to),
        Tool::Mirror { draw: false, .. } => axis.and_then(|(a, b)| mirror_map(a, b)),
        Tool::Scale { origin: Some(c), first } if first.is_some() || o.numerical => {
            let k = factor_of(o, factor, c, first, to).filter(|k| k.is_finite() && *k > 0.0)?;
            Some(Box::new(move |q| c + (q - c) * k))
        }
        _ => None,
    }
}

fn mirror_map(a: P2, b: P2) -> Option<Box<dyn Fn(P2) -> P2>> {
    let d = b - a;
    let l = d.length();
    if l < 1e-9 {
        return None;
    }
    let u = P2(d.0 / l, d.1 / l);
    Some(Box::new(move |q| {
        let v = q - a;
        a + u * (2.0 * v.dot(u)) - v
    }))
}

/// The unit way square to the line `(a, b)` toward `q`; none for a line of no length.
fn side((a, b): (P2, P2), q: P2) -> Option<P2> {
    let way = b - a;
    let len = way.length();
    if len < 1e-9 {
        return None;
    }
    let n = P2(-way.1 / len, way.0 / len);
    Some(if (q - a).dot(n) < 0.0 { P2(-n.0, -n.1) } else { n })
}

/// Where Offset would put the line `line` (the view's mm) with the pointer at `q`, `distance` mm off: its preview.
pub fn offset_line(line: (P2, P2), q: P2, distance: f64) -> Option<(P2, P2)> {
    let n = side(line, q)? * distance;
    Some((line.0 + n, line.1 + n))
}

/// `q` (the view's mm) snapped to the traces of the planes and lines `traces` within `reach`: where two cross near it, there; else onto the
/// nearest. A point clicked for a Modify tool lands on the references it is meant to, so a half turn about a point on the level line keeps
/// what is drawn on the level on it.
pub fn snap_to(q: P2, traces: &[(P2, P2)], reach: f64) -> P2 {
    let near: Vec<(f64, (P2, P2))> = traces
        .iter()
        .filter(|(a, b)| a.dist(*b) > 1e-9)
        .map(|s| (bimcraft_core::geom::dist_to_segment(q, s.0, s.1), *s))
        .filter(|(d, _)| *d <= reach)
        .collect();
    let crossing = |(a, b): (P2, P2), (c, d): (P2, P2)| -> Option<P2> {
        let (r, s) = (b - a, d - c);
        let den = r.cross(s);
        if den.abs() < 1e-9 * r.length() * s.length() {
            return None;
        }
        let along = (c - a).cross(s) / den;
        Some(a + r * along)
    };
    let mut best: Option<(f64, P2)> = None;
    for (i, (_, s)) in near.iter().enumerate() {
        for (_, u) in &near[i + 1..] {
            if let Some(x) = crossing(*s, *u).filter(|x| x.dist(q) <= reach * 1.5)
                && best.is_none_or(|(d, _)| x.dist(q) < d)
            {
                best = Some((x.dist(q), x));
            }
        }
    }
    if let Some((_, x)) = best {
        return x;
    }
    near.iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, (a, b))| {
            let r = *b - *a;
            *a + r * ((q - *a).dot(r) / r.dot(r))
        })
        .unwrap_or(q)
}

/// What the status line asks for while `tool` is in hand.
pub fn prompt(tool: &Tool, o: &Options) -> &'static str {
    match *tool {
        Tool::Move { copy: false, from: None } => "Move: click the point to move from.",
        Tool::Move { copy: true, from: None } => "Copy: click the point to copy from.",
        Tool::Move { copy: false, .. } => "Move: click the point to move to (Shift or Constrain keeps it square). Esc picks another start.",
        Tool::Move { copy: true, .. } if o.multiple => {
            "Copy: click where each copy goes (Multiple is on: one more copy each click). Esc stops."
        }
        Tool::Move { copy: true, .. } => "Copy: click the point to copy to (Shift or Constrain keeps it square).",
        Tool::Rotate { placing: true, .. } => "Rotate: click the centre of rotation.",
        Tool::Rotate { start: None, .. } => {
            "Rotate: click a point on the ray to turn from (Place Centre moves the centre), or type an Angle and press Enter."
        }
        Tool::Rotate { .. } => "Rotate: click a point on the ray to turn to. Esc picks the first ray again.",
        Tool::Mirror { draw: false, .. } => "Mirror - Pick Axis: click a reference plane, a reference line or a form's edge as the axis.",
        Tool::Mirror { start: None, .. } => "Mirror - Draw Axis: click the axis' first point.",
        Tool::Mirror { .. } => "Mirror - Draw Axis: click the axis' second point.",
        Tool::Scale { origin: None, .. } => "Scale: click the origin it scales about.",
        Tool::Scale { .. } if o.numerical => "Scale: click the origin; it scales by the Options Bar's factor.",
        Tool::Scale { first: None, .. } => "Scale: click the point to measure from.",
        Tool::Scale { .. } => "Scale: click where that point goes; the scale is how far it is from the origin over how far it was.",
        Tool::Offset => "Offset: click a reference plane or a reference line; it goes the Options Bar's distance toward the side clicked.",
    }
}

/// Why `tool` can't be picked with `items` selected, if it can't: what its button's note and its key say.
pub fn blocked(tool: &Tool, items: &[Picked]) -> Option<String> {
    if !tool.on_selection() {
        return None;
    }
    let label = t(tool.label());
    if items.is_empty() {
        return Some(tf("Select what {} takes first.", &[label]));
    }
    let turns = matches!(tool, Tool::Rotate { .. } | Tool::Mirror { .. } | Tool::Scale { .. });
    if turns && items.iter().any(|p| matches!(p, Picked::Symbol(_) | Picked::Connector(_) | Picked::Nested(_))) {
        return Some(tf(
            "{} takes forms, reference planes, reference lines and dimensions: take symbols, connectors and nested instances out of the selection, or move them.",
            &[label],
        ));
    }
    if turns && !items.iter().any(|p| matches!(p, Picked::Form(_) | Picked::Plane(_) | Picked::Line(_))) {
        return Some(tf("{} takes forms, reference planes and reference lines: a dimension goes with what it measures.", &[label]));
    }
    if matches!(tool, Tool::Scale { .. }) && items.iter().any(|p| matches!(p, Picked::Form(_))) {
        return Some(t("Scale takes reference planes and reference lines: a form is sized by its dimensions and parameters.").to_string());
    }
    None
}

/// What Offset takes where a click is: a plane or a reference line and its trace in the view, or why not; none, nothing.
pub type OffsetHit = Option<Result<(Picked, (P2, P2)), String>>;

/// What a click with a Modify tool in hand is given: where (the view's mm, snapped but for Offset's), whether Shift is held, the axis
/// Mirror - Pick Axis takes there, what Offset takes there, the Options Bar's switches and what is typed there.
pub struct Click<'a> {
    pub q: P2,
    pub shift: bool,
    pub axis: Option<(P2, P2)>,
    pub offset: OffsetHit,
    pub o: &'a Options,
    pub units: Units,
    pub offset_text: &'a str,
    pub factor_text: &'a str,
}

/// What a click comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// The tool goes on, with the point clicked kept.
    Tool(Tool),
    /// The selection moved by `d` (the view's mm), or copied there; `again`, Copy with Multiple: the tool goes on from where the copy went.
    Shift {
        d: P2,
        copy: bool,
        again: Option<Tool>,
    },
    Rotate {
        centre: P2,
        degrees: f64,
        copy: bool,
    },
    Mirror {
        axis: (P2, P2),
        copy: bool,
    },
    Scale {
        origin: P2,
        factor: f64,
    },
    /// The plane or line `hit` moved by `by` (the view's mm), or copied there.
    Offset {
        hit: Picked,
        by: P2,
        copy: bool,
    },
    /// Nothing is done, and why.
    Said(String),
}

fn said(s: &str) -> Next {
    Next::Said(t(s).to_string())
}

fn scale_by(c: &Click, origin: P2, first: Option<P2>, to: P2) -> Next {
    match factor_of(c.o, c.factor_text, origin, first, to).filter(|k| k.is_finite() && *k > 0.0) {
        Some(factor) => Next::Scale { origin, factor },
        None => Next::Said(tf("Scale: `{}` isn't a factor above 0.", &[c.factor_text])),
    }
}

/// What a click `c` with `tool` in hand comes to.
pub fn click(tool: Tool, c: &Click) -> Next {
    let (o, q) = (c.o, c.q);
    match tool {
        Tool::Move { copy, from: None } => Next::Tool(Tool::Move { copy, from: Some(q) }),
        Tool::Move { copy, from: Some(a) } => {
            let d = delta(a, q, c.shift || o.constrain);
            // The next copy from here, of the copies just made (as copies of the originals, a step further).
            let again = (copy && o.multiple).then_some(Tool::Move { copy, from: Some(a + d) });
            Next::Shift { d, copy, again }
        }
        Tool::Rotate { placing: true, start, .. } => Next::Tool(Tool::Rotate { centre: Some(q), start, placing: false }),
        Tool::Rotate { centre: Some(m), start: None, .. } => Next::Tool(Tool::Rotate { centre: Some(m), start: Some(q), placing: false }),
        Tool::Rotate { centre: Some(m), start: Some(s), .. } => {
            if m.dist(q) < 1e-6 || m.dist(s) < 1e-6 {
                return said("Click away from the centre of rotation.");
            }
            Next::Rotate { centre: m, degrees: crate::tooling::angle_between(m, s, q), copy: o.rotate_copy }
        }
        Tool::Rotate { centre: None, .. } => said("Rotate: nothing selected is shown in this view to turn."),
        Tool::Mirror { draw: false, .. } => match c.axis {
            Some(axis) => Next::Mirror { axis, copy: o.mirror_copy },
            None => said("Pick a reference plane, a reference line or a form's edge as the axis."),
        },
        Tool::Mirror { draw: true, start: None } => Next::Tool(Tool::Mirror { draw: true, start: Some(q) }),
        Tool::Mirror { draw: true, start: Some(a) } => {
            let b = if c.shift { bimcraft_core::snap::orthogonal_step(a, q).0 } else { q };
            if a.dist(b) < 1e-6 {
                return said("Click the axis' second point away from its first.");
            }
            Next::Mirror { axis: (a, b), copy: o.mirror_copy }
        }
        Tool::Scale { origin: None, .. } if o.numerical => scale_by(c, q, None, q),
        Tool::Scale { origin: None, .. } => Next::Tool(Tool::Scale { origin: Some(q), first: None }),
        Tool::Scale { origin: Some(m), first: None } if !o.numerical => {
            if m.dist(q) < 1e-6 {
                return said("Click away from the origin.");
            }
            Next::Tool(Tool::Scale { origin: Some(m), first: Some(q) })
        }
        Tool::Scale { origin: Some(m), first } => scale_by(c, m, first, q),
        Tool::Offset => {
            let (hit, line) = match &c.offset {
                Some(Ok((hit, line))) => (*hit, *line),
                Some(Err(why)) => return Next::Said(why.clone()),
                None => return said("Pick a reference plane or a reference line to offset."),
            };
            let Some(distance) = c.units.parse(c.offset_text).filter(|d| d.is_finite() && *d > 0.0) else {
                return Next::Said(tf("Offset: `{}` isn't a distance above 0.", &[c.offset_text]));
            };
            let Some(n) = side(line, q) else { return said("The view sees it end-on: offset it in a view that sees its trace.") };
            Next::Offset { hit, by: n * distance, copy: o.offset_copy }
        }
    }
}
