//! What a family document selects, and what its plans and elevations pick and box (slice 2, egui's `editor/select_box.rs`): the set
//! (`Selection`: forms, nested instances, reference planes, reference lines and symbols, each once, in the order picked, held as the core's
//! `Picked`: a form by its place in the family's list) and the `Scene` a view is picked in: the family as the type previewed flexes it, the
//! scratch model and drawing it is drawn from, and the frame they are shown through. A click takes what egui's takes, in the same order
//! (a nested instance by its face, a reference line, a plane, then a form by its face or an edge); a box dragged left to right takes what
//! lies wholly inside it, right to left what it touches too, each element by what it is drawn with (a form's edges as the view draws
//! them, never the hull's chord across an L). Not here yet: dimensions and connectors (slice 7), Select Elements by Face as a setting
//! (it is on), Tab through planes that lie on one another, Select Previous.

use std::collections::BTreeMap;

use bimcraft_core::family::select::holds;
use bimcraft_core::family::views::{self as fv, Staged, Which};
use bimcraft_core::family::{Family, Val};
use bimcraft_core::geom::{P2, SelectBox};
use bimcraft_core::ids::Guid;
use bimcraft_core::render::{Drawing, View};

pub use crate::select::How;
pub use bimcraft_core::family::select::Picked;

/// A point of the canvas, points from its top left, and a segment of two.
pub type Pt = (f32, f32);
pub type Seg = [Pt; 2];

/// What is selected in a family document, in the order it was picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    items: Vec<Picked>,
}

impl Selection {
    pub fn items(&self) -> &[Picked] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn contains(&self, p: Picked) -> bool {
        self.items.contains(&p)
    }

    /// The one thing selected, while there is exactly one.
    pub fn only(&self) -> Option<Picked> {
        match self.items.as_slice() {
            [p] => Some(*p),
            _ => None,
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// What a click or a box took, `taken`, made the selection, added to it or taken away from it, as `how` says.
    pub fn apply(&mut self, taken: &[Picked], how: How) {
        if how == How::Replace {
            self.items.clear();
        }
        for p in taken {
            match how {
                How::Remove => self.items.retain(|q| q != p),
                How::Replace | How::Add => {
                    if !self.items.contains(p) {
                        self.items.push(*p);
                    }
                }
            }
        }
    }

    /// What of it `keep` says stays.
    pub fn retain(&mut self, keep: impl FnMut(&Picked) -> bool) {
        self.items.retain(keep);
    }

    /// What of it the family still holds: after an edit, an undo or a redo.
    pub fn prune(&mut self, family: &Family) {
        self.items.retain(|p| holds(family, *p));
    }

    /// `gone`, held by its place in a list (a form, a symbol, a connector, a nested instance), taken out of that list: it goes from the
    /// selection, and what is selected of the same list after it moves up one place.
    pub fn taken_out(&mut self, gone: Picked) {
        self.items.retain(|q| *q != gone);
        for p in &mut self.items {
            *p = match (*p, gone) {
                (Picked::Form(j), Picked::Form(i)) if j > i => Picked::Form(j - 1),
                (Picked::Symbol(j), Picked::Symbol(i)) if j > i => Picked::Symbol(j - 1),
                (Picked::Connector(j), Picked::Connector(i)) if j > i => Picked::Connector(j - 1),
                (Picked::Nested(j), Picked::Nested(i)) if j > i => Picked::Nested(j - 1),
                (same, _) => same,
            };
        }
    }
}

/// What a plan or an elevation shows of the family, for picking, boxing and the selection's outlines: the family as the type previewed
/// flexes it and its values, the scratch model and drawing it is drawn from, and the frame they are shown through.
pub struct Scene<'a> {
    pub family: &'a Family,
    pub values: &'a BTreeMap<String, Val>,
    pub staged: &'a Staged,
    pub drawing: &'a Drawing,
    pub which: Which,
    pub view: View,
    /// The document's Detail Level, which says which symbols its plans draw.
    pub detail: bimcraft_core::graphics::Detail,
    /// The forms the view leaves out, by place; no box takes them and no click picks them. Empty: none.
    pub hidden: &'a [bool],
    /// Select Elements by Face: a face selects what it is of, by a click and by a crossing box.
    pub by_face: bool,
}

impl Scene<'_> {
    fn screen(&self, q: P2) -> Pt {
        self.view.px(q)
    }

    /// Point `p` of the family's axes on the canvas.
    fn at(&self, p: [f64; 3]) -> Pt {
        self.screen(self.staged.to_view(self.which, p))
    }

    fn shows(&self, i: usize) -> bool {
        !self.hidden.get(i).copied().unwrap_or(false)
    }

    /// How far a click reaches, in the view's millimetres.
    fn reach(&self) -> f64 {
        6.0 / self.view.scale.max(1e-9)
    }

    /// The edges form or nested instance `p` is seen with, as the view draws them; none for anything else.
    pub fn edges(&self, p: Picked) -> Vec<Seg> {
        let edges = match p {
            Picked::Form(i) => fv::outline_edges(self.family, self.values, self.staged, self.which, i),
            Picked::Nested(i) => fv::nested_outline_edges(self.family, self.values, self.staged, self.which, i),
            _ => Vec::new(),
        };
        edges.into_iter().map(|(a, b)| [self.screen(a), self.screen(b)]).collect()
    }

    /// The strokes the view's drawing draws plane `g`'s trace with (none where the drawing hasn't it).
    fn plane_strokes(&self, g: Guid) -> Vec<Seg> {
        let mut out = Vec::new();
        for (prim, owner) in self.drawing.prims.iter().zip(&self.drawing.owners) {
            if owner.and_then(|o| self.staged.plane_of(o)) == Some(g)
                && let bimcraft_core::render::Prim::Line { pts, .. } = prim
            {
                out.extend(pts.windows(2).map(|w| [w[0], w[1]]));
            }
        }
        out
    }

    /// What `p` is drawn with on the canvas, as segments (a point, one of no length): what a box takes it by, and what lights it.
    pub fn pieces(&self, p: Picked) -> Vec<Seg> {
        let open = |pts: &[P2]| -> Vec<Seg> {
            let on: Vec<Pt> = pts.iter().map(|q| self.at([q.0, q.1, 0.0])).collect();
            match on.as_slice() {
                [one] => vec![[*one, *one]],
                _ => on.windows(2).map(|w| [w[0], w[1]]).collect(),
            }
        };
        match p {
            Picked::Form(_) | Picked::Nested(_) => self.edges(p),
            Picked::Plane(g) => {
                let strokes = self.plane_strokes(g);
                if !strokes.is_empty() {
                    return strokes;
                }
                let trace = self.family.planes.iter().find(|q| q.guid == g).and_then(|q| plane_trace(self.staged, self.which, &q.frame()));
                trace.map(|(a, b)| vec![[self.screen(a), self.screen(b)]]).unwrap_or_default()
            }
            Picked::Line(g) => match self.family.lines.iter().find(|l| l.guid == g) {
                Some(l) => vec![[self.at(l.start), self.at(l.end)]],
                None => Vec::new(),
            },
            // Symbols are annotation of the plans: the elevations draw none.
            Picked::Symbol(i) if matches!(self.which, Which::Plan | Which::Ceiling) => {
                use bimcraft_core::family::Mark;
                match self.family.symbol_mark(i, self.values, Some(self.detail)) {
                    Ok(Some(Mark::Line { pts, .. })) => open(&pts),
                    Ok(Some(Mark::Dot { centre, radius })) => {
                        let ring: Vec<P2> = (0..=12)
                            .map(|k| {
                                let (s, c) = (std::f64::consts::TAU * f64::from(k) / 12.0).sin_cos();
                                P2(centre.0 + radius * c, centre.1 + radius * s)
                            })
                            .collect();
                        open(&ring)
                    }
                    Ok(Some(Mark::Label { at, height, text, align })) => {
                        bimcraft_core::family::lettering(&text, at, height, align).iter().flat_map(|stroke| open(stroke)).collect()
                    }
                    // A fill's rings, each closed: picked and boxed by its outline, as its lines would be.
                    Ok(Some(Mark::Fill { rings, .. })) => rings
                        .iter()
                        .flat_map(|ring| {
                            let mut closed = ring.clone();
                            closed.extend(ring.first().copied());
                            open(&closed)
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            }
            // Dimensions and connectors wait for their slice.
            Picked::Symbol(_) | Picked::Dimension(_) | Picked::Connector(_) => Vec::new(),
        }
    }

    /// Everything the view shows that a box may take: what a click there could select, and the symbols the plans draw.
    fn candidates(&self) -> Vec<Picked> {
        let mut out: Vec<Picked> =
            (0..self.family.forms.len()).filter(|i| !self.family.forms[*i].void && self.shows(*i)).map(Picked::Form).collect();
        out.extend((0..self.family.nested_instances.len()).map(Picked::Nested));
        let mut planes: Vec<Guid> = Vec::new();
        for g in self.drawing.owners.iter().filter_map(|o| o.and_then(|o| self.staged.plane_of(o))) {
            if !planes.contains(&g) {
                planes.push(g);
            }
        }
        out.extend(planes.into_iter().map(Picked::Plane));
        out.extend(self.family.lines.iter().map(|l| Picked::Line(l.guid)));
        out.extend((0..self.family.symbols.len()).map(Picked::Symbol));
        out
    }

    /// What a box from `from` to `to` on the canvas takes: left to right what lies wholly inside it, right to left what it touches too,
    /// and with Select Elements by Face a crossing takes a form or a nested instance by its faces as by its edges.
    pub fn in_box(&self, from: Pt, to: Pt) -> Vec<Picked> {
        let mm = |p: Pt| P2(f64::from(p.0), f64::from(p.1));
        let boxed = SelectBox::dragged(mm(from), mm(to));
        // The same box in the view's millimetres, where its faces are.
        let across = SelectBox { crossing: boxed.crossing, ..SelectBox::dragged(self.view.mm(from), self.view.mm(to)) };
        let by_face = |p: Picked| {
            let part = match p {
                Picked::Form(i) => fv::Part::Form(i),
                Picked::Nested(i) => fv::Part::Nested(i),
                _ => return false,
            };
            self.by_face && across.crossing && fv::face_in_box(self.family, self.values, self.staged, self.which, part, &across)
        };
        self.candidates()
            .into_iter()
            .filter(|p| {
                let pieces: Vec<(P2, P2)> = self.pieces(*p).into_iter().map(|[a, b]| (mm(a), mm(b))).collect();
                boxed.takes(&pieces) || by_face(*p)
            })
            .collect()
    }

    /// The planes the view draws under `p` (within reach), each once, nearest first.
    pub fn planes_under(&self, p: Pt) -> Vec<Guid> {
        let mut out: Vec<Guid> = Vec::new();
        for g in self.drawing.pick_all(p, 6.0).into_iter().filter_map(|id| self.staged.plane_of(id)) {
            if !out.contains(&g) {
                out.push(g);
            }
        }
        out
    }

    /// The form whose face the view draws at `q` (the view's millimetres), nearest the eye: past one it leaves out.
    fn form_face(&self, q: P2) -> Option<usize> {
        fv::form_at_among(self.family, self.values, self.staged, self.which, q, &|i| self.shows(i))
    }

    /// The form an edge of which, as the view draws it, passes within `reach` of `q`: none it leaves out.
    fn form_edge(&self, q: P2, reach: f64) -> Option<usize> {
        fv::form_edge_at_among(self.family, self.values, self.staged, self.which, q, reach, &|i| self.shows(i))
    }

    /// The nested instance whose face a click at `q` is on, while a face selects.
    fn nested_face(&self, q: P2) -> Option<usize> {
        if self.by_face { fv::nested_at(self.family, self.values, self.staged, self.which, q) } else { None }
    }

    /// What a click at `q` takes where no reference line and no plane is: the form whose face is there (while a face selects), else the
    /// nested instance, else the form, an edge of which, as the view draws it, passes within the click's reach.
    fn body_hit(&self, q: P2) -> Option<Picked> {
        let reach = self.reach();
        let face = if self.by_face { self.form_face(q) } else { None };
        face.map(Picked::Form)
            .or_else(|| fv::nested_edge_at(self.family, self.values, self.staged, self.which, q, reach).map(Picked::Nested))
            .or_else(|| self.form_edge(q, reach).map(Picked::Form))
    }

    /// What a click at `p` takes, in egui's order: a nested instance by its face, a reference line, a plane (`plane`: the first the view
    /// draws there), then a form or a nested instance by its face or its edge.
    pub fn hit(&self, p: Pt, plane: Option<Guid>) -> Option<Picked> {
        let q = self.view.mm(p);
        if let Some(i) = self.nested_face(q) {
            return Some(Picked::Nested(i));
        }
        let line = self.staged.line_at(self.which, q, self.reach()).and_then(|i| self.family.lines.get(i)).map(|l| Picked::Line(l.guid));
        line.or(plane.map(Picked::Plane)).or_else(|| self.body_hit(q))
    }

    /// The same click, finding the plane under the point itself.
    pub fn pick(&self, p: Pt) -> Option<Picked> {
        self.hit(p, self.planes_under(p).first().copied())
    }
}

/// Where a plane of frame `f` crosses view `which`: its trace across the view's room, ends in the view's millimetres. None for a plane
/// the view looks straight at (or askew), which has none.
pub(crate) fn plane_trace(st: &Staged, which: Which, f: &bimcraft_core::family::Frame) -> Option<(P2, P2)> {
    let eye = which.eye();
    let n = f.z;
    if (n[0] * eye[0] + n[1] * eye[1] + n[2] * eye[2]).abs() > 1e-6 {
        return None;
    }
    // Along it, square to the way the view looks.
    let d = [n[1] * eye[2] - n[2] * eye[1], n[2] * eye[0] - n[0] * eye[2], n[0] * eye[1] - n[1] * eye[0]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len < 1e-9 {
        return None;
    }
    let reach = (0..3).map(|i| (st.room.1[i] - st.room.0[i]).abs()).fold(0.0, f64::max);
    let at = |k: f64| std::array::from_fn(|i| f.origin[i] + d[i] / len * k * reach);
    Some((st.to_view(which, at(-1.0)), st.to_view(which, at(1.0))))
}

#[cfg(test)]
mod tests;
