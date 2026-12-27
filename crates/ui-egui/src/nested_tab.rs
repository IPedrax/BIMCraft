//! The shared nested instances visible under the cursor in a section, an elevation or the 3D view, and their selection outlines.
use std::collections::BTreeSet;

use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render;
use egui::{Painter, Pos2, Shape, Stroke};

use crate::style::canvas_pal;

/// The host's shared nested instances under the pointer, in the order Tab reaches them.
pub(crate) fn at(model: &Model, host: Id, at: (f32, f32), reach: f32, project: &dyn Fn([f64; 3]) -> Option<(f32, f32)>) -> Vec<Id> {
    render::nested_at(&model.nested_seen(host, project), at, reach)
}

/// Draw the rings of hovered and selected nested instances in the host's projected geometry.
pub(crate) fn outline(
    p: &Painter,
    model: &Model,
    hovered: Option<Id>,
    selection: &[Id],
    project: &dyn Fn([f64; 3]) -> Option<(f32, f32)>,
    to_screen: impl Fn((f32, f32)) -> Pos2,
) {
    outline_seen(p, model, hovered, selection, |host| model.nested_seen(host, project), to_screen);
}

pub(crate) fn outline_seen(
    p: &Painter,
    model: &Model,
    hovered: Option<Id>,
    selection: &[Id],
    seen: impl FnMut(Id) -> Vec<render::NestedPick>,
    to_screen: impl Fn((f32, f32)) -> Pos2,
) {
    let hosts: BTreeSet<_> = hovered
        .into_iter()
        .chain(selection.iter().copied())
        .filter_map(|id| match model.elements.get(id) {
            Some(Element::Nested(n)) => model.elements.id(n.host),
            _ => None,
        })
        .collect();
    for n in hosts.into_iter().flat_map(seen) {
        let ink = if hovered == Some(n.id) {
            canvas_pal().hover
        } else if selection.contains(&n.id) {
            canvas_pal().accent
        } else {
            continue;
        };
        for ring in n.rings {
            p.add(Shape::closed_line(ring.into_iter().map(&to_screen).collect(), Stroke::new(2.0, ink)));
        }
    }
}
