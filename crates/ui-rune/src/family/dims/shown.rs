//! What the view shown carries of the dimensions: their marks (the core's, `constraints::marks`), where Align's padlocks stand clear of every
//! line drawn and of each other, and the one Align offers. Worked out when the view, the family or what is selected changes, not every
//! frame, and read by the canvas's layers and by a click.

use std::sync::Arc;

use bimcraft_core::family::constraints::{self, DimMark};
use bimcraft_core::family::views::{self as fv, Which};
use bimcraft_core::family::{DimKind, DimRef, DimView, FamilyDimension};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::render::Prim;

use super::AlignLock;
use super::geom::{V, padlock_spot, v, within};
use super::pick::marks_of;
use crate::family::FamilyDoc;
use crate::family::select::Picked;

/// Half the cross a dimension's tick makes, points: what a padlock keeps clear of.
const TICK: f32 = 5.0;

/// What `Shown` was worked out for.
#[derive(Clone, PartialEq)]
struct Key {
    model: usize,
    revision: u64,
    which: Which,
    scene: bool,
    selection: Vec<Picked>,
    offer: Option<AlignLock>,
    unsatisfied: Vec<Guid>,
}

/// The marks of the view shown, and where the padlocks stand.
#[derive(Default)]
pub struct Shown {
    key: Option<Key>,
    pub marks: Vec<DimMark>,
    /// Where each Align lock's padlock stands, by the mark's place in the family's dimensions.
    pub locks: Vec<(usize, V)>,
    /// The lock Align offers: its mark, and where its padlock stands.
    pub offer: Option<(DimMark, V)>,
}

impl Shown {
    fn key_of(doc: &FamilyDoc) -> Key {
        Key {
            model: Arc::as_ptr(doc.model()) as usize,
            revision: doc.views.revision,
            which: doc.views.shown,
            scene: doc.scene.on,
            selection: doc.selection.items().to_vec(),
            offer: doc.dims.align_lock,
            unsatisfied: doc.dims.unsatisfied.as_ref().map(|u| u.dims.clone()).unwrap_or_default(),
        }
    }

    /// Brings the document's up to date: true when it changed.
    pub fn refresh(doc: &mut FamilyDoc) -> bool {
        let key = Shown::key_of(doc);
        if doc.dims.shown.key.as_ref() == Some(&key) {
            return false;
        }
        let mut shown = Shown::compute(doc);
        shown.key = Some(key);
        doc.dims.shown = shown;
        true
    }

    /// The marks of the view shown, in plans and elevations only.
    fn compute(doc: &FamilyDoc) -> Shown {
        let Some(made) = doc.views.current().filter(|_| !doc.scene.on) else { return Shown::default() };
        let Some(drawn) = doc.family() else { return Shown::default() };
        let which = made.which;
        let (flexed, values, st) = (&made.family, &made.values, &made.staged);
        let screen = |q: P2| {
            let (x, y) = made.lines.view.px(q);
            v(x, y)
        };
        let marks = marks_of(drawn, flexed, values, st, which);
        // Every line drawn, and the dimensions' own (their lines and a small cross at each point), which a padlock keeps off.
        let mut lines: Vec<[V; 2]> = Vec::new();
        for prim in &made.lines.drawing.prims {
            if let Prim::Line { pts, .. } = prim {
                lines.extend(pts.windows(2).map(|w| [v(w[0].0, w[0].1), v(w[1].0, w[1].1)]));
            }
        }
        for m in marks.iter().filter(|m| !m.alignment) {
            if m.kind == DimKind::Angular {
                if let Some(first) = m.points.first() {
                    lines.extend(m.points.iter().skip(1).map(|p| [screen(*first), screen(*p)]));
                }
            } else if let (Some(a), Some(b)) = (m.points.first(), m.points.last()) {
                lines.push([screen(*a), screen(*b)]);
                for p in &m.points {
                    let c = screen(*p);
                    lines.push([c - v(TICK, 0.0), c + v(TICK, 0.0)]);
                    lines.push([c - v(0.0, TICK), c + v(0.0, TICK)]);
                }
            }
        }
        // The lock Align offers, drawn as a dimension that is a padlock alone.
        let offer = doc.dims.align_lock.filter(|a| a.which == which).and_then(|a| {
            let d = FamilyDimension {
                id: 0,
                pinned: false,
                guid: Guid::new(),
                view: DimView::of(which),
                refs: vec![a.reference, a.target],
                at: a.at,
                label: None,
                locked: Vec::new(),
                equal: false,
                alignment: true,
                kind: DimKind::Aligned,
            };
            let mut f = flexed.clone();
            f.dimensions.push(d);
            constraints::marks(drawn, &f, values, st, which).pop()
        });
        let mut pending: Vec<(DimMark, Vec<DimRef>)> = marks
            .iter()
            .filter(|m| m.alignment)
            .map(|m| (m.clone(), drawn.dimensions.get(m.index).map(|d| d.refs.clone()).unwrap_or_default()))
            .collect();
        if let (Some(o), Some(a)) = (offer.as_ref(), doc.dims.align_lock) {
            pending.push((o.clone(), vec![a.reference, a.target]));
        }
        let mut locks: Vec<(usize, V)> = Vec::new();
        for (m, refs) in pending {
            let Some(base) = m.points.first() else { continue };
            let base_at = screen(*base);
            let dir = screen(*base + m.across) - base_at;
            // The form one of its references belongs to: its outline is the inside the padlock keeps out of. Planes and lines alone: every
            // solid form's, so a plane's padlock is not left inside a form it runs through.
            let ring = |i: usize| -> Vec<V> { fv::outline(flexed, values, st, which, i).into_iter().map(screen).collect() };
            let own = refs.iter().find_map(|r| match r {
                DimRef::Form(g, _) | DimRef::Sketch(g, _) | DimRef::Point(g, ..) => flexed.forms.iter().position(|x| x.guid == *g),
                _ => None,
            });
            let rings: Vec<Vec<V>> = match own {
                Some(i) => vec![ring(i)],
                None => (0..flexed.forms.len()).filter(|i| !flexed.forms[*i].void).map(ring).collect(),
            };
            let taken: Vec<V> = locks.iter().map(|(_, p)| *p).collect();
            let inside = |p: V| rings.iter().any(|r| r.len() > 2 && within(r, p));
            locks.push((m.index, padlock_spot(base_at, dir, &inside, &lines, &taken)));
        }
        let offered = offer.as_ref().and_then(|o| locks.iter().find(|(i, _)| *i == o.index).map(|(_, p)| *p));
        Shown { key: None, marks, locks, offer: offer.zip(offered) }
    }

    /// Where the padlock Align offers stands.
    pub fn offer_at(&self) -> Option<V> {
        self.offer.as_ref().map(|(_, at)| *at)
    }
}
