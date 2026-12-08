//! A selected scope box's grips in a plan: a square at each corner and a triangle at each edge's middle. A corner dragged
//! goes where the point snaps (`modify {outline}`); an edge dragged moves square to itself out to the snapped point, its
//! neighbours keeping their lines (`scope_box_edge {to}`), so a rectangle stays one, turned or not. Its datums and views
//! follow it in the core.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::View;
use bimcraft_core::scope_box::ScopeBox;
use egui::{Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui, vec2};
use serde_json::json;

use crate::style::{canvas_pal, pal};
use crate::{BimApp, Tool};

/// What a scope box's grip moves: a corner, or the edge from that corner to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grip {
    Corner(usize),
    Edge(usize),
}

/// How near, in pixels, a press must be to a grip to take it.
const REACH: f32 = 8.0;

/// The outline box `b` would take with grip `g` dragged to `to`.
pub(crate) fn dragged(b: &ScopeBox, g: Grip, to: P2) -> Option<Vec<P2>> {
    match g {
        // A corner takes the two edges that meet there through the point, each square to itself, so the box stays a rectangle.
        Grip::Corner(k) => {
            let n = b.outline.len();
            let before = edge(b, (k + n - 1) % n, to)?;
            edge(&ScopeBox { outline: before, ..b.clone() }, k, to)
        }
        Grip::Edge(k) => edge(b, k, to),
    }
}

/// The outline box `b` takes with edge `k` moved, square to itself, through `to`.
fn edge(b: &ScopeBox, k: usize, to: P2) -> Option<Vec<P2>> {
    let n = b.outline.len();
    let (a, c) = (*b.outline.get(k)?, *b.outline.get((k + 1) % n)?);
    b.edge_moved(k, (to - a).dot((c - a).unit().perp() * -1.0))
}

/// Each grip of box `b` and where it stands: its corners, then its edges' middles.
fn grips(b: &ScopeBox) -> Vec<(Grip, P2)> {
    let n = b.outline.len();
    let corners = b.outline.iter().enumerate().map(|(k, p)| (Grip::Corner(k), *p));
    let edges = (0..n).map(move |k| (Grip::Edge(k), (b.outline[k] + b.outline[(k + 1) % n]) * 0.5));
    corners.chain(edges.collect::<Vec<_>>()).collect()
}

impl BimApp {
    /// The scope box selected alone, with Modify: what has grips.
    pub(crate) fn scope_box_gripped(&self) -> Option<(Id, ScopeBox)> {
        match (self.selection.as_slice(), &self.tool, self.sketch.is_some()) {
            (&[id], Tool::Modify, false) => match self.session.model.elements.get(id) {
                Some(Element::ScopeBox(b)) => Some((id, b.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    /// Where a scope box's grip dragged to the pointer lands: snapped as a drawn point is, but never to the box itself.
    fn scope_box_target(&self, m: &Model, level: Id, view: &View, rect: Rect, id: Id, q: Pos2) -> P2 {
        self.snap_point_without(m, level, view, (q.x - rect.min.x, q.y - rect.min.y), &[], false, &[id])
    }

    /// A drag from a grip of the selected scope box: held while it goes, and on release the box changed to where it stopped.
    pub(crate) fn scope_box_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, level: Id) {
        let Some((id, b)) = self.scope_box_gripped() else {
            self.scope_box_grip = None;
            return;
        };
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some((g, _)) = grips(&b).into_iter().find(|(_, p)| at(*p).distance(o) <= REACH)
        {
            self.scope_box_grip = Some((id, g));
        }
        let Some((held, g)) = self.scope_box_grip else { return };
        if held != id {
            self.scope_box_grip = None;
            return;
        }
        if response.drag_stopped() {
            self.scope_box_grip = None;
            let Some(q) = ui.input(|i| i.pointer.latest_pos()) else { return };
            let model = std::sync::Arc::clone(&self.session.model);
            let to = self.scope_box_target(&model, level, view, rect, id, q);
            match g {
                Grip::Corner(_) => {
                    if let Some(ring) = dragged(&b, g, to) {
                        let outline: Vec<[f64; 2]> = ring.iter().map(|p| [p.0, p.1]).collect();
                        self.run("modify", json!({"id": id, "outline": outline}));
                    }
                }
                Grip::Edge(k) => {
                    self.run("scope_box_edge", json!({"id": id, "edge": k, "to": [to.0, to.1]}));
                }
            }
        }
    }

    /// The selected scope box's grips, and while one is dragged, the outline it would take.
    pub(crate) fn scope_box_grip_overlay(&self, ui: &Ui, p: &Painter, rect: Rect, view: &View, level: Id) {
        let Some((id, b)) = self.scope_box_gripped() else { return };
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        let live = self.scope_box_grip.filter(|(held, _)| *held == id).map(|(_, g)| g);
        let mut shown = b.clone();
        if let (Some(g), Some(q)) = (live, ui.input(|i| i.pointer.latest_pos())) {
            let to = self.scope_box_target(&self.session.model, level, view, rect, id, q);
            if let Some(ring) = dragged(&b, g, to) {
                let px: Vec<Pos2> = ring.iter().map(|q| at(*q)).collect();
                p.add(egui::Shape::closed_line(px, Stroke::new(1.5, pal().accent)));
                shown.outline = ring;
            }
        }
        for (g, q) in grips(&shown) {
            let held = live == Some(g);
            let fill = if held { pal().accent } else { canvas_pal().surface };
            let c = at(q);
            match g {
                Grip::Corner(_) => {
                    let r = Rect::from_center_size(c, vec2(9.0, 9.0));
                    p.rect_filled(r, 1.0, fill);
                    p.rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
                }
                Grip::Edge(_) => {
                    p.circle_filled(c, 4.5, fill);
                    p.circle_stroke(c, 4.5, Stroke::new(1.5, pal().accent));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> ScopeBox {
        ScopeBox {
            name: "A".into(),
            outline: bimcraft_core::scope_box::rectangle(P2(0.0, 0.0), P2(4000.0, 2000.0), 0.0),
            bottom: 0.0,
            top: 3000.0,
            hidden_in: vec![],
            shown_in: vec![],
        }
    }

    #[test]
    fn a_corner_dragged_goes_where_it_is_dropped_and_the_box_stays_a_rectangle() {
        let b = square();
        let ring = dragged(&b, Grip::Corner(2), P2(5000.0, 2500.0)).unwrap();
        assert_eq!(ring, vec![P2(0.0, 0.0), P2(5000.0, 0.0), P2(5000.0, 2500.0), P2(0.0, 2500.0)]);
        // A turned box's corner takes its two edges along with it, and the box stays square.
        let turned = ScopeBox { outline: bimcraft_core::scope_box::rectangle(P2(0.0, 0.0), P2(4000.0, 2000.0), 30.0), ..square() };
        let far = turned.outline[2] + P2(700.0, 300.0);
        let ring = dragged(&turned, Grip::Corner(2), far).unwrap();
        assert!(ring[2].dist(far) < 0.01 && ScopeBox { outline: ring.clone(), ..square() }.is_rectangle(), "{ring:?}");
        assert!(ring[0].dist(turned.outline[0]) < 0.01, "the opposite corner stays: {ring:?}");
        // The east edge (corner 1 to corner 2) dragged out to a point 1 m east and anywhere north: it moves 1 m, square.
        assert_eq!(
            dragged(&b, Grip::Edge(1), P2(5000.0, 9999.0)).unwrap(),
            vec![P2(0.0, 0.0), P2(5000.0, 0.0), P2(5000.0, 2000.0), P2(0.0, 2000.0)]
        );
        assert_eq!(grips(&b).len(), 8);
    }
}
