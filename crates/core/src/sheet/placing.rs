//! How one viewport shows its schedule: with or without its title and headings, its columns fitted to a width; and where its columns
//! are on the paper, for a front end to drag.

use serde::{Deserialize, Serialize};

use super::{DENSITY, Table, table_as};
use crate::geom::P2;
use crate::ids::Key;
use crate::model::{Element, Id, Model, Schedule, Viewport};
use crate::schedule::layout::Side;

/// How wide a placed schedule's columns may be told to be together, mm on paper.
pub const WIDTH_MM: std::ops::RangeInclusive<f64> = 5.0..=5000.0;

/// How one viewport shows its schedule's table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placing {
    /// Whether it has its title and its headings there; as the schedule says without them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headings: Option<bool>,
    /// How wide its columns are together on paper, mm; each as the schedule has it without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
}

impl Placing {
    pub fn is_default(&self) -> bool {
        *self == Placing::default()
    }

    /// What is wrong with it, if anything.
    pub fn check(&self) -> Result<(), String> {
        if self.width_mm.is_some_and(|w| !(w.is_finite() && WIDTH_MM.contains(&w))) {
            return Err(format!("`table`: `width_mm` is {} to {} mm on paper", WIDTH_MM.start(), WIDTH_MM.end()));
        }
        Ok(())
    }
}

/// A [`Placing`], or null for none: `modify {table: null}` shows it as the schedule is.
pub(crate) fn or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Placing, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// The whole table of schedule `sc` as viewport `vp` has it.
pub(super) fn table(m: &Model, vp: &Viewport, sc: &Schedule) -> Table {
    let mut t = table_as(m, m.elements.id(vp.view), sc, m.elements.id(vp.sheet), &vp.table);
    if vp.table.title == Some(false) {
        (t.title_visible, t.title_row) = (false, 0.0);
        t.lines.clear();
    }
    if vp.table.headings == Some(false) {
        t.head = 0.0;
        t.headings.clear();
        t.over.clear();
    }
    t
}

/// Where viewport `vp`, of size `was`, has its middle to keep its top left corner at size `is`, mm.
pub(crate) fn same_corner(vp: &Viewport, was: P2, is: P2) -> P2 {
    let (sin, cos) = vp.angle.to_radians().sin_cos();
    let (dx, dy) = ((is.0 - was.0) / 2.0, (was.1 - is.1) / 2.0);
    P2(vp.at.0 + dx * cos - dy * sin, vp.at.1 + dx * sin + dy * cos)
}

/// The viewports that show schedule `view`, and how large each is, mm.
pub(crate) fn stands(m: &Model, view: Id) -> Vec<(Id, P2)> {
    let guid = m.guid(view);
    let of = |id: Id| match m.elements.get(id) {
        Some(Element::Viewport(vp)) if vp.view == guid => Some((id, super::viewport_size(m, vp)?)),
        _ => None,
    };
    m.lookup().referrers(&guid).filter_map(of).collect()
}

/// Those viewports moved so that each keeps the top left corner it had at the size `was` says.
pub(crate) fn keep_corners(m: &mut Model, was: &[(Id, P2)]) {
    for (id, was) in was {
        let Some(Element::Viewport(vp)) = m.elements.get(*id) else { continue };
        let Some(is) = super::viewport_size(m, vp).filter(|is| is != was) else { continue };
        let at = same_corner(vp, *was, is);
        if let Some(Element::Viewport(vp)) = m.elements.get_mut(*id) {
            vp.at = at;
        }
    }
}

/// Where the columns of a placed schedule are.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns {
    /// Its first corner on paper, mm, and how it is turned, degrees counter-clockwise.
    pub corner: P2,
    pub angle: f64,
    /// The edges of its columns, mm across from its corner, one more than there are; of its first block, where it stands in several.
    pub edges: Vec<f64>,
    /// How tall it is, mm.
    pub tall: f64,
}

impl Columns {
    /// `(across, down)` mm from its corner, on paper.
    pub fn out(&self, across: f64, down: f64) -> P2 {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        P2(self.corner.0 + across * cos + down * sin, self.corner.1 + across * sin - down * cos)
    }

    /// How far across and down it paper point `p` is, mm.
    pub fn within(&self, p: P2) -> P2 {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let (x, y) = (p.0 - self.corner.0, p.1 - self.corner.1);
        P2(x * cos + y * sin, x * sin - y * cos)
    }
}

/// The columns of viewport `id`'s table, when it is a schedule's with its headings over them.
pub fn columns(m: &Model, id: impl Key) -> Option<Columns> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let Some(Element::Schedule(sc)) = m.elements.get(vp.view) else { return None };
    if sc.is_graphic() || sc.layout.headings != Side::Top {
        return None;
    }
    let t = table(m, vp, sc);
    let size = super::viewport_size(m, vp)?;
    let mut edges = vec![0.0];
    let mut at = 0.0;
    for w in &t.widths {
        at += f64::from(*w) / DENSITY;
        edges.push(at);
    }
    let (sin, cos) = vp.angle.to_radians().sin_cos();
    let (x, y) = (-size.0 / 2.0, size.1 / 2.0);
    let corner = P2(vp.at.0 + x * cos - y * sin, vp.at.1 + x * sin + y * cos);
    Some(Columns { corner, angle: vp.angle, edges, tall: size.1 })
}
