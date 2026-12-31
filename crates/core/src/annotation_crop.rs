//! Annotation crop: what of a view's annotation shows, apart from its crop region, which cuts the model. On, the annotation
//! placed in the crop region or the margins round it shows, each piece whole; off, the crop region leaves annotation alone.
//! The margins are on paper, so they hold when the view's scale changes, and they go with the crop region when it moves.
//!
//! The annotation is what a view's own annotation is: dimensions, tags, notes, symbols, tables, spot elevations and north
//! arrows, each by one point: a note, a symbol, a table and a spot elevation by where it was placed (a leader's end doesn't
//! count), a tag by its head, a dimension by the point its line was placed through. Datums, marks, rooms' names, detail lines and filled regions are cropped as
//! the model is.
//!
//! A view says nothing of it until it is set: a plan (and a detail of one) is then as on with no margins, and a section, an
//! elevation or a detail of one as off, which is how each drew its annotation before it could be set.

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::graphics::scale_of;
use crate::ids::Id;
use crate::model::{Dimension, Element, Key, Model, Reference, Tag};
use crate::render::{self, Crop};
use crate::units::Units;

/// The widest a margin may be, mm on paper: more than any row of dimensions takes.
pub const MAX_MARGIN: f64 = 300.0;

/// A view's annotation crop: whether it is on, and how far past each side of the crop region it reaches, mm on paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationCrop {
    pub on: bool,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

impl AnnotationCrop {
    /// The same margin on every side.
    pub fn even(on: bool, margin: f64) -> AnnotationCrop {
        AnnotationCrop { on, left: margin, bottom: margin, right: margin, top: margin }
    }

    /// Its margins: left, bottom, right, top.
    pub fn margins(&self) -> [f64; 4] {
        [self.left, self.bottom, self.right, self.top]
    }

    /// Whether its margins are numbers a view can have; `who` holds it.
    pub fn check(&self, who: &str) -> Result<(), String> {
        for (side, v) in ["left", "bottom", "right", "top"].into_iter().zip(self.margins()) {
            if !(v.is_finite() && (0.0..=MAX_MARGIN).contains(&v)) {
                return Err(format!("{who}: its annotation crop's {side} margin is 0 to {MAX_MARGIN} mm on paper, not {v}"));
            }
        }
        Ok(())
    }

    /// The box `lo`–`hi` grown by its margins on a view at 1 : `n`.
    fn grown(&self, [lo, hi]: [P2; 2], n: f64) -> [P2; 2] {
        [P2(lo.0 - self.left * n, lo.1 - self.bottom * n), P2(hi.0 + self.right * n, hi.1 + self.top * n)]
    }
}

/// The margin an annotation crop starts with, mm on paper: an inch, or 25 mm.
pub fn first_margin(units: Units) -> f64 {
    if units.imperial() { 25.4 } else { 25.0 }
}

/// What view `key` holds of it; none for an element that has none, or one never set.
pub(crate) fn held(m: &Model, key: impl Key) -> Option<AnnotationCrop> {
    match m.elements.get(key)? {
        Element::Level(l) => l.annotation_crop,
        Element::PlanView(v) => v.annotation_crop,
        Element::Section(v) | Element::Elevation(v) => v.annotation_crop,
        Element::DetailView(v) => v.annotation_crop,
        _ => None,
    }
}

/// Where view element `e` holds it, to change; none for an element that has none.
pub(crate) fn slot(e: &mut Element) -> Option<&mut Option<AnnotationCrop>> {
    match e {
        Element::Level(l) => Some(&mut l.annotation_crop),
        Element::PlanView(v) => Some(&mut v.annotation_crop),
        Element::Section(v) | Element::Elevation(v) => Some(&mut v.annotation_crop),
        Element::DetailView(v) => Some(&mut v.annotation_crop),
        _ => None,
    }
}

/// View `key`'s annotation crop as it stands: its own, or what a view of its kind has until it is set. None for what isn't a
/// plan, a section, an elevation or a detail.
pub fn of(m: &Model, key: impl Key) -> Option<AnnotationCrop> {
    let key = m.guid(key);
    let section = match m.elements.get(key)? {
        Element::Level(_) | Element::PlanView(_) => false,
        Element::Section(_) | Element::Elevation(_) => true,
        Element::DetailView(v) => m.plan_level(v.parent).is_none(),
        _ => return None,
    };
    Some(held(m, key).unwrap_or(if section { AnnotationCrop::even(false, first_margin(m.units)) } else { AnnotationCrop::even(true, 0.0) }))
}

/// The crop region of view `key` as its annotation is placed: a plan's in its own terms, a section's along its line and up.
/// None for a view that isn't cropped.
fn model_crop(m: &Model, key: impl Key) -> Option<Crop> {
    let key = m.guid(key);
    if m.plan_level(key).is_some() {
        return Crop::of(m, key);
    }
    render::crop_region(m, key).map(|[lo, hi]| Crop { lo, hi, turn: 0.0 })
}

/// The box view `key`'s annotation crop keeps when it is on: its crop region and the margins. None for a view that isn't cropped.
pub fn region(m: &Model, key: impl Key) -> Option<Crop> {
    let key = m.guid(key);
    region_with(m, key, of(m, key)?)
}

/// [`region`] with `a` in place of what the view has: what a drag previews.
pub fn region_with(m: &Model, key: impl Key, a: AnnotationCrop) -> Option<Crop> {
    let key = m.guid(key);
    let crop = model_crop(m, key)?;
    let [lo, hi] = a.grown([crop.lo, crop.hi], scale_of(m, key));
    Some(Crop { lo, hi, ..crop })
}

/// A view with crop region `was` gets `crop`: cropped for the first time with nothing of `slot` set, a plan keeps the annotation
/// round its crop region, [`first_margin`] of it.
pub(crate) fn start(slot: &mut Option<AnnotationCrop>, was: Option<[P2; 2]>, crop: Option<[P2; 2]>, units: Units) {
    if was.is_none() && crop.is_some() && slot.is_none() {
        *slot = Some(AnnotationCrop::even(true, first_margin(units)));
    }
}

/// Where the handles of annotation crop `c` stand, one on each side: left, bottom, right, top. A quarter of the way along,
/// clear of the crop region's own in the middles, which they would lie on with no margin.
pub fn grips(c: &Crop) -> [P2; 4] {
    let q = c.lo + (c.hi - c.lo) * 0.25;
    [P2(c.lo.0, q.1), P2(q.0, c.lo.1), P2(c.hi.0, q.1), P2(q.0, c.hi.1)].map(|p| c.out_of_frame(p))
}

/// The point annotation `e` of a view (a plan or not) is placed by, where the view's annotation is; none for what isn't
/// annotation the crop goes by.
fn point(m: &Model, plan: bool, e: &Element) -> Option<P2> {
    match e {
        Element::Text(n) => Some(n.at),
        Element::Annotation(a) => Some(a.at),
        Element::Table(t) => Some(t.at),
        Element::GraphicLegend(g) => Some(g.at),
        Element::NorthArrow(n) => Some(n.at),
        Element::Spot(sp) if plan => Some(sp.at),
        Element::Spot(sp) if !sp.slope => Some(P2(sp.at.0, m.spot_value(sp).unwrap_or(sp.at.1))),
        Element::Dimension(d) => Some(d.at),
        Element::Tag(t) => m.tag_head(t).map(|(_, head)| head),
        _ => None,
    }
}

/// How far past each side of view `key`'s crop region (left, bottom, right, top) annotation of its own that shows was placed, mm
/// in the view: 0 on a side with none past it. What stands more than `most` out is a stray, and left out.
pub(crate) fn reach(m: &Model, key: impl Key, most: f64) -> [f64; 4] {
    let key = m.guid(key);
    let shown = Shown::of(m, key);
    let mut far = [0.0; 4];
    let Some(crop) = &shown.model else { return far };
    let plan = m.plan_level(key).is_some();
    let lookup = m.lookup();
    // A dependent view shows its parent's too.
    let mut from = Some(key);
    for _ in 0..64 {
        let Some(view) = from else { break };
        for e in lookup.referrers(&view).filter_map(|id| m.elements.get(id)).filter(|e| m.annotation_in(e, key, false)) {
            if let Some(p) = point(m, plan, e).filter(|p| shown.shows(m, plan, e, *p)).map(|p| crop.framed(p)) {
                for (side, past) in far.iter_mut().zip([crop.lo.0 - p.0, crop.lo.1 - p.1, p.0 - crop.hi.0, p.1 - crop.hi.1]) {
                    if past <= most {
                        *side = f64::max(*side, past);
                    }
                }
            }
        }
        from = match m.elements.get(view) {
            Some(Element::PlanView(v)) => v.parent,
            _ => None,
        };
    }
    far
}

/// Whether view `key` has annotation `id` and its annotation crop hides it: what a front end says of a note placed out there,
/// which is otherwise gone without a word.
pub fn hides(m: &Model, key: impl Key, id: Id) -> bool {
    let key = m.guid(key);
    let Some(e) = m.elements.get(id).filter(|e| m.annotation_in(e, key, false)) else { return false };
    let shown = Shown::of(m, key);
    let plan = m.plan_level(key).is_some();
    shown.area.is_some() && point(m, plan, e).is_some_and(|p| !shown.shows(m, plan, e, p))
}

/// View `key`'s annotation crop with side `k` (as [`grips`] orders them) dragged to `p`, where the view's annotation is placed:
/// its margin to half a millimetre, or a 16th of an inch, on paper. None for a view that isn't cropped.
pub fn dragged(m: &Model, key: impl Key, k: usize, p: P2) -> Option<AnnotationCrop> {
    let key = m.guid(key);
    let crop = model_crop(m, key)?;
    let mut now = of(m, key)?;
    let p = crop.framed(p);
    let (side, past) = match k {
        0 => (&mut now.left, crop.lo.0 - p.0),
        1 => (&mut now.bottom, crop.lo.1 - p.1),
        2 => (&mut now.right, p.0 - crop.hi.0),
        _ => (&mut now.top, p.1 - crop.hi.1),
    };
    let step = if m.units.imperial() { 25.4 / 16.0 } else { 0.5 };
    let margin = (past / scale_of(m, key) / step).round() * step;
    if margin.is_finite() {
        *side = margin.clamp(0.0, MAX_MARGIN);
    }
    Some(now)
}

/// Which of a view's annotation shows.
pub(crate) struct Shown {
    /// The crop region; none, the view isn't cropped and all of it shows.
    model: Option<Crop>,
    /// The crop region and the margins; none, off.
    area: Option<Crop>,
}

impl Shown {
    /// View `key`'s.
    pub(crate) fn of(m: &Model, key: impl Key) -> Shown {
        let key = m.guid(key);
        let model = model_crop(m, key);
        let on = model.is_some() && of(m, key).is_some_and(|a| a.on);
        Shown { model, area: if on { region(m, key) } else { None } }
    }

    /// All of it.
    pub(crate) fn all() -> Shown {
        Shown { model: None, area: None }
    }

    /// Whether what was placed at `p` shows.
    pub(crate) fn takes(&self, p: P2) -> bool {
        self.area.is_none_or(|a| a.inside(p))
    }

    /// Whether annotation `e`, placed at `p`, shows.
    fn shows(&self, m: &Model, plan: bool, e: &Element, p: P2) -> bool {
        match e {
            Element::Tag(t) => self.tag(m, t),
            Element::Dimension(d) if plan => self.dimension(m, d),
            _ => self.takes(p),
        }
    }

    /// Whether `p` is in the crop region, not only in the margins or past them.
    fn in_model(&self, p: P2) -> bool {
        self.model.is_none_or(|c| c.inside(p))
    }

    /// Whether some of element `id` may lie in a plan's crop region: what a label in the margins names is there to see.
    fn reaches(&self, m: &Model, id: Id) -> bool {
        let Some(crop) = self.model else { return true };
        if m.anchor(id).is_some_and(|a| crop.inside(a)) {
            return true;
        }
        match m.elements.get(id) {
            // Its box is its wall's, which says nothing of where it stands along it.
            Some(Element::Door(_) | Element::Window(_)) => false,
            Some(e) => render::plan_box(m, id, e).is_some_and(|b| crop.meets(b)),
            None => false,
        }
    }

    /// Whether plan tag `t` shows: its head where it is taken, and past the crop region only when what it names is in it.
    pub(crate) fn tag(&self, m: &Model, t: &Tag) -> bool {
        let Some((_, head)) = m.tag_head(t) else { return false };
        self.takes(head) && (self.in_model(head) || m.elements.id(t.host).is_some_and(|h| self.reaches(m, h)))
    }

    /// Whether plan dimension `d` shows: its line where it is taken, and past the crop region only when something it measures to
    /// is in it.
    pub(crate) fn dimension(&self, m: &Model, d: &Dimension) -> bool {
        // What it can't tell of (a linked model's) is taken to be there.
        let seen = |r: &Reference| match m.elements.id(r.id) {
            Some(id) if r.link.is_none() => {
                m.elements.get(id).is_none_or(|e| m.anchor(id).is_none() && render::plan_box(m, id, e).is_none()) || self.reaches(m, id)
            }
            _ => true,
        };
        self.takes(d.at) && (self.in_model(d.at) || d.refs.iter().any(seen))
    }
}
