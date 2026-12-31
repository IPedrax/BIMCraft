//! What the Modify tools and the drag do to a family, as pure functions of a `Family` (egui's `editor/drag_move.rs` and the edits of
//! `modify.rs`, which there change the draft's text fields): a move, a copy, a rotation, a mirror, a scale and a paste each make the
//! family as it would be (`Moved`), or say why not, changing nothing. The core does the work (`Family::move_by`, `copies`, `transformed`,
//! `paste`); what is here is the part egui's draft did: apply what the constraints solved to the lists, place again what no constraint
//! holds (a nested instance, a symbol, a connector, a dimension's line), and name what a refusal is about by the original, never its copy.
//! `put` then makes the draft that family in one `family` command, so it is one step of the document's history, and the core's own checks
//! refuse a family that would not build.

use std::collections::BTreeMap;

use bimcraft_core::family::clipboard::{Clip, PasteRefused};
use bimcraft_core::family::constraints::{
    Copies, CopyRefused, Copying, DimView, Edit, MoveRefused, Moving, Named, Stays, Transform, TransformRefused, Transforming,
};
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DATUMS, Expr, Extent, Family, PlaneRef, Spot, Unsat, Val};
use bimcraft_core::ids::Guid;
use serde_json::json;

use crate::family::FamilyDoc;
use crate::family::scene::worth;
use crate::family::select::Picked;
use crate::lang::{t, tf};

/// The family as an edit leaves it, what to select after it, and what to say (the constraints a paste left behind).
pub struct Moved {
    pub family: Family,
    pub selected: Vec<Picked>,
    pub said: Option<String>,
}

/// Why a rotation, a mirror or a scale was refused: what to say, or the constraints that would break.
pub enum Refusal {
    Said(String),
    Unsat(Unsat),
}

impl Refusal {
    /// Its words.
    pub fn message(self) -> String {
        match self {
            Refusal::Said(s) => s,
            Refusal::Unsat(u) => u.message,
        }
    }
}

impl From<String> for Refusal {
    fn from(s: String) -> Refusal {
        Refusal::Said(s)
    }
}

/// Makes the draft `new`, in one `family` command: the family given whole (as a file holds it), over the one the draft has, each part that
/// already has its id and GUID keeping them. A step of the document's history; the core refuses what would not build, in its own words,
/// and then nothing changes. A family equal to the draft's changes nothing.
pub fn put(doc: &mut FamilyDoc, new: &Family) -> Result<(), String> {
    let definition = serde_json::to_value(new).map_err(|e| e.to_string())?;
    doc.edit(json!({"definition": definition, "overwrite": "version_and_values"})).map(|_| ())
}

/// `v` to a micron's millionth, so a number comes back as typed after a whole turn.
fn tidy(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

/// `e` moved by `by`, a number; a formula refuses it (true for no move).
fn shifted(e: &mut Expr, by: f64) -> bool {
    if by.abs() <= 1e-9 {
        return true;
    }
    match e {
        Expr::Number(v) => {
            *v = tidy(*v + by);
            true
        }
        Expr::Formula(_) => false,
    }
}

/// Where what a copy put in the family came from: a refusal names the original, in the lists as they were before the copies, never a
/// copy, which isn't there once it is refused. As it is (`default`), each thing is itself.
#[derive(Default)]
pub struct Origin {
    /// Each form's place before the copies (a copy's, its original's); none, as it is.
    forms: Option<Vec<usize>>,
    /// The copies added at the end of a list: how long it was, and the original of each.
    symbols: (usize, Vec<usize>),
    connectors: (usize, Vec<usize>),
    nested: (usize, Vec<usize>),
    dimensions: (usize, Vec<usize>),
    /// A copied plane's or line's GUID, and its original's.
    guids: BTreeMap<Guid, Guid>,
}

impl Origin {
    fn back((before, of): &(usize, Vec<usize>), i: usize) -> usize {
        i.checked_sub(*before).and_then(|k| of.get(k).copied()).unwrap_or(i)
    }

    fn form(&self, i: usize) -> usize {
        self.forms.as_ref().and_then(|f| f.get(i).copied()).unwrap_or(i)
    }

    fn named(&self, n: Named) -> Named {
        match n {
            Named::Plane(g) => Named::Plane(self.guids.get(&g).copied().unwrap_or(g)),
            Named::Line(g) => Named::Line(self.guids.get(&g).copied().unwrap_or(g)),
            Named::Form(i) => Named::Form(self.form(i)),
        }
    }

    /// `u` naming the originals of the dimensions it names.
    fn unsat(&self, u: &Unsat) -> String {
        u.renumbered(&|k| Origin::back(&self.dimensions, k)).message
    }
}

/// How a refusal names what it is about: the family as it was (before any copy) and where each copy came from.
pub struct Names<'a> {
    pub family: &'a Family,
    pub origin: &'a Origin,
}

impl Names<'_> {
    fn said(&self, n: Named) -> String {
        self.family.said(self.origin.named(n))
    }
}

/// What a refusal before the constraints says, naming it as `names` does.
fn stays_said(s: &Stays, names: &Names) -> String {
    let said = |n: &Named| names.said(*n);
    match s {
        Stays::Pinned(n) => tf("{} is pinned.", &[&said(n)]),
        Stays::Datum(n) => tf("{} is a datum: it stays where it is.", &[&said(n)]),
        Stays::Origin(n) => tf("{} defines the origin: it stays where it is.", &[&said(n)]),
        Stays::Pivot(n) => tf("{} turns about its pivot: turn it by its rotate grip.", &[&said(n)]),
        Stays::Formula(n) => tf("A number of {} the move would change is worked out by a formula: change it in Family Types.", &[&said(n)]),
        Stays::Hosted(n) => tf("{} would leave the plane it is drawn on: move that plane with it.", &[&said(n)]),
        Stays::Follows(n) => tf("{} follows other parts of the family: take those along, or edit its path.", &[&said(n)]),
        Stays::Mesh(n) => tf("{} is a file's triangles: it has no sketch to move.", &[&said(n)]),
        Stays::Code(n) => tf("{} stands where its code puts it: change its code to move it.", &[&said(n)]),
    }
}

fn formula_said(what: &str) -> String {
    tf("A number of {} the move would change is worked out by a formula: change it in Family Types.", &[what])
}

/// What a copy's refusal says, naming what isn't copied in `f`.
pub fn copy_said(r: &CopyRefused, f: &Family) -> String {
    match r {
        CopyRefused::Datum(n) => tf("{} is a datum: it isn't copied.", &[&f.said(*n)]),
        CopyRefused::Origin(n) => tf("{} defines the origin: it isn't copied.", &[&f.said(*n)]),
        CopyRefused::Pivot(n) => tf("{} turns about a pivot, or is drawn on what does: it isn't copied.", &[&f.said(*n)]),
    }
}

/// What a refusal of a paste says.
pub fn paste_said(e: &PasteRefused) -> String {
    match e {
        PasteRefused::Host(_) => {
            t("A copy is drawn on a reference plane or a reference line the family no longer has: it can't be pasted.").to_string()
        }
        PasteRefused::Gone => t("The dimensions measure what the family no longer has: they can't be pasted.").to_string(),
        PasteRefused::Kind => {
            t("Dimensions copied alone are pasted into views: use Aligned to Current View or Aligned to Selected Views.").to_string()
        }
    }
}

/// What the status line says of the constraints a paste left behind.
pub fn dropped_said(n: usize) -> Option<String> {
    (n > 0).then(|| tf("{} constraint(s) to what wasn't copied were dropped.", &[&n.to_string()]))
}

/// The datum `n` (a form or a reference line, as `names` names it) is drawn on, by its name, if it is drawn on one.
fn datum_host(names: &Names, n: Named) -> Option<String> {
    let f = names.family;
    let host = match names.origin.named(n) {
        Named::Form(i) => f.forms.get(i)?.host,
        Named::Line(g) => f.lines.iter().find(|l| l.guid == g)?.host,
        Named::Plane(_) => return None,
    };
    match host {
        PlaneRef::Plane(g) if DATUMS.contains(&g) => Some(f.said(Named::Plane(g))),
        _ => None,
    }
}

/// What a refusal of a rotation, a mirror or a scale says, naming what it is about as `names` does.
fn refused_said(r: &TransformRefused, how: &Transform, names: &Names) -> String {
    let said = |n: &Named| names.said(*n);
    let done = match how {
        Transform::Rotate { .. } => t("rotated"),
        Transform::Mirror { .. } => t("mirrored"),
        Transform::Scale { .. } => t("scaled"),
    };
    match r {
        TransformRefused::Stays(s) => match s {
            Stays::Pinned(n) => tf("{} is pinned.", &[&said(n)]),
            Stays::Datum(n) => tf("{} is a datum: it stays where it is.", &[&said(n)]),
            Stays::Origin(n) => tf("{} defines the origin: it stays where it is.", &[&said(n)]),
            Stays::Pivot(n) => tf("{} turns about its pivot: turn it by its rotate grip.", &[&said(n)]),
            Stays::Formula(n) => tf("A number of {} it would change is worked out by a formula: change it in Family Types.", &[&said(n)]),
            Stays::Hosted(n) => match datum_host(names, *n) {
                // A datum can't be taken along: the view must see it flat.
                Some(d) => tf(
                    "{} is drawn on {}, a datum, which stays: it would leave it. Do it in a view that sees {} flat.",
                    &[&said(n), &d, &d],
                ),
                None => tf(
                    "{} would leave the plane it is drawn on: select that plane too, or do it in a view that sees the plane flat.",
                    &[&said(n)],
                ),
            },
            Stays::Follows(n) => tf("{} follows other parts of the family: take those along, or edit its path.", &[&said(n)]),
            Stays::Mesh(n) => tf("{} is a file's triangles: it has no sketch to change.", &[&said(n)]),
            Stays::Code(n) => tf("{} stands where its code puts it: change its code to change it.", &[&said(n)]),
        },
        TransformRefused::Unsat(u) => names.origin.unsat(u),
        TransformRefused::NotScaled(n) => tf(
            "{} isn't scaled: Scale takes reference planes and reference lines; a form is sized by its dimensions and parameters.",
            &[&said(n)],
        ),
        TransformRefused::NotMirrored(n) => {
            tf("{} is a sweep: its profile would face the wrong way, so it isn't mirrored or turned over.", &[&said(n)])
        }
        TransformRefused::Nested(i) => {
            tf("Nested instance {} is placed on what would be {}: move it off first.", &[&(i + 1).to_string(), done])
        }
        TransformRefused::Bad(e) => e.clone(),
    }
}

/// Point `spot` of line `k` (of its sketch and top) of form `i` put at `p` (its host's axes): only the coordinates that change written,
/// as numbers; the rest keep what they are, a formula too.
fn shift_point(f: &mut Family, i: usize, k: usize, spot: Spot, p: [f64; 2], values: &BTreeMap<String, Val>) {
    let Some(line) = f.forms.get_mut(i).and_then(|form| form.plane_line_mut(k)) else { return };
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

/// What a move's solve worked out, made to `f`: planes moved along their normals, extrusion ends given numbers, sketch points put where
/// they go, reference lines put at their ends, arcs turned. Align's and the handles' edits (a pivot's angle, a plane turned, a form
/// slid, a parameter) are slice 7's: a move never makes them.
pub fn apply_edits(f: &mut Family, values: &BTreeMap<String, Val>, edits: Vec<Edit>) {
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
                    *slot = Expr::Number(tidy(v));
                }
            }
            Edit::Point(i, k, spot, p) => shift_point(f, i, k, spot, p, values),
            Edit::Line(g, by) => {
                // The line and the lines drawn on it, as far down as they go.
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
            Edit::Turn(i, k, degrees) => {
                if let Some(FormCurve::Line { turn, .. }) = f.forms.get_mut(i).and_then(|form| form.plane_line_mut(k)).map(|l| &mut l.curve)
                {
                    *turn = Some(Expr::Number(degrees));
                }
            }
            Edit::PivotAngle(..) | Edit::PlaneTurn(..) | Edit::FormShift(..) | Edit::Parameter(..) => {}
        }
    }
}

/// `items` moved by `d` (the family's axes): planes, lines and forms through the constraints, the rest placed again. Refused, why; the
/// caller leaves the family it has. A refusal names what it is about as `names` does.
pub fn move_picked(work: &mut Family, values: &BTreeMap<String, Val>, items: &[Picked], d: [f64; 3], names: &Names) -> Result<(), String> {
    let f = work.clone();
    let mut moving = Moving::default();
    for p in items {
        match *p {
            Picked::Plane(g) => moving.planes.push(g),
            Picked::Line(g) => moving.lines.push(g),
            Picked::Form(i) => moving.forms.push(i),
            _ => {}
        }
    }
    if !moving.is_empty() {
        let edits = f.move_by(values, &moving, d).map_err(|e| match e {
            MoveRefused::Stays(s) => stays_said(&s, names),
            MoveRefused::Unsat(u) => names.origin.unsat(&u),
        })?;
        let (points, rest): (Vec<Edit>, Vec<Edit>) = edits.into_iter().partition(|e| matches!(e, Edit::Point(..)));
        apply_edits(work, values, rest);
        apply_edits(work, values, points);
        // A plane's trace slides along itself by the rest of the drag: its constraints saw only its normal's part.
        for g in &moving.planes {
            if let Some(p) = work.planes.iter_mut().find(|p| p.guid == *g) {
                let z = p.frame().z;
                let along = d[0] * z[0] + d[1] * z[1] + d[2] * z[2];
                for k in 0..3 {
                    let by = d[k] - z[k] * along;
                    p.start[k] += by;
                    p.end[k] += by;
                }
            }
        }
    }
    for p in items {
        match *p {
            Picked::Nested(i) => {
                let Some(n) = work.nested_instances.get_mut(i) else { continue };
                let fr = f.frame(&n.host)?;
                let host = moving.host_shift(&f, &n.host, d);
                let own = [d[0] - host[0], d[1] - host[1], d[2] - host[2]];
                let dot = |a: [f64; 3]| own[0] * a[0] + own[1] * a[1] + own[2] * a[2];
                let [x, y] = &mut n.at;
                if !(shifted(x, dot(fr.x)) && shifted(y, dot(fr.y)) && shifted(&mut n.offset, dot(fr.z))) {
                    let was = Origin::back(&names.origin.nested, i);
                    return Err(formula_said(&tf("nested instance {}", &[&(was + 1).to_string()])));
                }
            }
            Picked::Symbol(i) => {
                let Some(y) = work.symbols.get_mut(i) else { continue };
                let by = |p: &mut [Expr; 2]| shifted(&mut p[0], d[0]) && shifted(&mut p[1], d[1]);
                let mut ok = y.line.iter_mut().all(by);
                if let Some(c) = y.arc.as_mut() {
                    ok &= by(&mut c.centre);
                }
                if let Some(c) = y.curve.as_mut() {
                    ok &= c.points_mut().into_iter().all(by);
                }
                if let Some(l) = y.text.as_mut() {
                    ok &= by(&mut l.at);
                }
                if let Some(c) = y.dot.as_mut() {
                    ok &= by(&mut c.centre);
                }
                if !ok {
                    let was = Origin::back(&names.origin.symbols, i);
                    return Err(formula_said(&tf("symbol {}", &[&(was + 1).to_string()])));
                }
            }
            Picked::Connector(i) => {
                let Some(c) = work.connectors.get_mut(i) else { continue };
                if let Some(at) = c.at.as_mut()
                    && !at.iter_mut().zip(d).all(|(e, by)| shifted(e, by))
                {
                    let was = Origin::back(&names.origin.connectors, i);
                    return Err(formula_said(&tf("connector {}", &[&(was + 1).to_string()])));
                }
            }
            Picked::Dimension(g) => {
                if let Some(m) = work.dimensions.iter_mut().find(|m| m.guid == g) {
                    for (k, by) in d.iter().enumerate() {
                        m.at[k] += by;
                    }
                }
            }
            Picked::Form(_) | Picked::Plane(_) | Picked::Line(_) | Picked::ModelLine(_) => {}
        }
    }
    Ok(())
}

/// What `items` are, as the core's copy and clipboard take them.
pub fn copying_of(items: &[Picked]) -> Copying {
    let mut c = Copying::default();
    for p in items {
        match *p {
            Picked::Plane(g) => c.planes.push(g),
            Picked::Line(g) => c.lines.push(g),
            // The core's copies have no model lines.
            Picked::ModelLine(_) => {}
            Picked::Form(i) => c.forms.push(i),
            Picked::Symbol(i) => c.symbols.push(i),
            Picked::Connector(i) => c.connectors.push(i),
            Picked::Nested(i) => c.nested.push(i),
            Picked::Dimension(g) => c.dimensions.push(g),
        }
    }
    c
}

/// `copies` added to `work`: what then moves (every copy, the dimensions that hold constraints among them too), what is selected after
/// (the copies of what was selected), and where each came from. A form's copy goes right after the form `of` names in its place (as a
/// Ctrl+drag's, so a void's cuts what its original cuts); with none (a paste), and for the rest, at the end.
pub fn add_copies(work: &mut Family, copies: Copies, of: Option<&Copying>) -> (Vec<Picked>, Vec<Picked>, Origin) {
    let none = Copying::default();
    let c = of.unwrap_or(&none);
    let mut origin = Origin { guids: copies.guids.iter().map(|(a, b)| (*b, *a)).collect(), ..Origin::default() };
    let mut moved = Vec::new();
    // The forms again, each copy after its original.
    let mut forms = Vec::with_capacity(work.forms.len() + copies.forms.len());
    let mut was = Vec::with_capacity(forms.capacity());
    for (i, form) in work.forms.iter().enumerate() {
        forms.push(form.clone());
        was.push(i);
        if let Some(k) = c.forms.iter().position(|j| *j == i)
            && let Some(copy) = copies.forms.get(k)
        {
            moved.push(Picked::Form(forms.len()));
            forms.push(copy.clone());
            was.push(i);
        }
    }
    // Copies of no form of the family's (a paste): at the end, each its own.
    if of.is_none() {
        for copy in &copies.forms {
            moved.push(Picked::Form(forms.len()));
            was.push(forms.len());
            forms.push(copy.clone());
        }
    }
    work.forms = forms;
    origin.forms = Some(was);
    for p in copies.planes {
        moved.push(Picked::Plane(p.guid));
        work.planes.push(p);
    }
    for l in copies.lines {
        moved.push(Picked::Line(l.guid));
        work.lines.push(l);
    }
    origin.symbols = (work.symbols.len(), c.symbols.clone());
    for y in copies.symbols {
        moved.push(Picked::Symbol(work.symbols.len()));
        work.symbols.push(y);
    }
    origin.connectors = (work.connectors.len(), c.connectors.clone());
    for k in copies.connectors {
        moved.push(Picked::Connector(work.connectors.len()));
        work.connectors.push(k);
    }
    origin.nested = (work.nested_instances.len(), c.nested.clone());
    for n in copies.nested {
        moved.push(Picked::Nested(work.nested_instances.len()));
        work.nested_instances.push(n);
    }
    let mut selected: Vec<Picked> = moved.clone();
    let of_dims = if of.is_some() { copies.dimensions_of.clone() } else { Vec::new() };
    origin.dimensions = (work.dimensions.len(), of_dims);
    for m in copies.dimensions {
        moved.push(Picked::Dimension(m.guid));
        if copies.selected.contains(&m.guid) {
            selected.push(Picked::Dimension(m.guid));
        }
        work.dimensions.push(m);
    }
    (moved, selected, origin)
}

/// Copies of `items` made where they are (`Family::copies`) and added to `work`: what then moves, what is selected after, and where each
/// came from. Refused: why.
fn copy_picked(work: &mut Family, items: &[Picked]) -> Result<(Vec<Picked>, Vec<Picked>, Origin), String> {
    let c = copying_of(items);
    let copies = work.copies(&c).map_err(|r| copy_said(&r, work))?;
    let (moved, selected, origin) = add_copies(work, copies, Some(&c));
    if moved.is_empty() {
        return Err(t("Nothing selected here can be copied.").to_string());
    }
    Ok((moved, selected, origin))
}

/// `items` moved by `d` (the family's axes), or copies of them put there and selected in place of what they copy where `copy`: the family
/// as it would be. Refused, why.
pub fn shift(f: &Family, values: &BTreeMap<String, Val>, items: &[Picked], d: [f64; 3], copy: bool) -> Result<Moved, String> {
    if !d.iter().all(|v| v.is_finite()) {
        return Err(t("The move is no distance.").to_string());
    }
    let mut work = f.clone();
    let (moved, selected, origin) = if copy { copy_picked(&mut work, items)? } else { (items.to_vec(), items.to_vec(), Origin::default()) };
    // A refusal names what is copied, not its copy.
    move_picked(&mut work, values, &moved, d, &Names { family: f, origin: &origin })?;
    Ok(Moved { family: work, selected, said: None })
}

/// `items` rotated, mirrored or scaled by `how` (copies of them, with `copy`): the family as it would be. Refused: why, or the constraints
/// that would break.
pub fn transform(f: &Family, values: &BTreeMap<String, Val>, items: &[Picked], how: Transform, copy: bool) -> Result<Moved, Refusal> {
    let label = match how {
        Transform::Rotate { .. } => t("Rotate"),
        Transform::Mirror { .. } => t("Mirror"),
        Transform::Scale { .. } => t("Scale"),
    };
    let mut work = f.clone();
    let (moved, chosen, origin) = if copy {
        let (moved, selected, origin) = copy_picked(&mut work, items)?;
        (moved, Some(selected), origin)
    } else {
        (items.to_vec(), None, Origin::default())
    };
    let names = Names { family: f, origin: &origin };
    let mut taking = Transforming::default();
    for p in &moved {
        match *p {
            Picked::Plane(g) => taking.planes.push(g),
            Picked::Line(g) => taking.lines.push(g),
            Picked::Form(i) => taking.forms.push(i),
            Picked::Dimension(_) => {}
            Picked::ModelLine(_) => {
                return Err(Refusal::Said(tf(
                    "{} doesn't take model lines yet: take them out of the selection with Filter, or move or copy them.",
                    &[label],
                )));
            }
            Picked::Symbol(_) | Picked::Connector(_) | Picked::Nested(_) => {
                return Err(Refusal::Said(tf(
                    "{} takes forms, reference planes, reference lines and dimensions: take symbols, connectors and nested instances out of the selection, or move them.",
                    &[label],
                )));
            }
        }
    }
    if taking.planes.is_empty() && taking.lines.is_empty() && taking.forms.is_empty() {
        return Err(Refusal::Said(tf(
            "{} takes forms, reference planes and reference lines, and none selected is shown in this view.",
            &[label],
        )));
    }
    let done = match work.transformed(values, &taking, &how) {
        Ok(done) => done,
        Err(TransformRefused::Unsat(u)) if !copy => return Err(Refusal::Unsat(u)),
        Err(r) => return Err(Refusal::Said(refused_said(&r, &how, &names))),
    };
    let mut family = done.family;
    // A dimension that no longer measures (its references turned apart) is deleted.
    family.dimensions.retain(|d| !done.dropped.contains(&d.guid));
    let mut selected = chosen.unwrap_or_else(|| items.to_vec());
    selected.retain(|p| !matches!(p, Picked::Dimension(g) if done.dropped.contains(g)));
    Ok(Moved { family, selected, said: None })
}

/// The clipboard's model elements pasted where they were copied, moved by `d` (the family's axes) when it is given: the family as it
/// would be, the copies selected. Refused: why.
pub fn paste(f: &Family, values: &BTreeMap<String, Val>, clip: &Clip, d: Option<[f64; 3]>) -> Result<Moved, String> {
    let mut work = f.clone();
    let copies = f.paste(clip).map_err(|e| paste_said(&e))?;
    let (moved, chosen, _) = add_copies(&mut work, copies, None);
    if let Some(d) = d.filter(|d| d.iter().all(|v| v.is_finite()) && d.iter().any(|v| v.abs() > 1e-9)) {
        // A refusal names the copies where they are in the family now.
        let now = work.clone();
        move_picked(&mut work, values, &moved, d, &Names { family: &now, origin: &Origin::default() })?;
    }
    Ok(Moved { family: work, selected: chosen, said: dropped_said(clip.dropped) })
}

/// The clipboard's dimensions copied alone, drawn in view `which`: the family as it would be, the new ones selected. Refused: why.
pub fn paste_into_view(f: &Family, clip: &Clip, which: Which) -> Result<Moved, String> {
    let made = f.paste_into_view(clip, DimView::of(which)).map_err(|e| paste_said(&e))?;
    let selected = made.iter().map(|d| Picked::Dimension(d.guid)).collect();
    let mut work = f.clone();
    work.dimensions.extend(made);
    Ok(Moved { family: work, selected, said: dropped_said(clip.dropped) })
}
