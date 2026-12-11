//! The ribbon of the modelling view, an adaptive family's {3D} (egui's `draw_panel`, `work_plane_panel`, `form_panel` and
//! `test_placement_panel`): slice 9's tools in Revit's places, keyed as the three rows of buttons they replace were (`family-adaptive-*`).
//! Create has Draw, Work Plane, Form (with lines selected in the modelling view), Adaptive Component (with points selected) and Test
//! Placement; Modify has the tools that take the selection. They replace Create and Modify only while that view is shown
//! (`FamilyDoc::modelling`): the plan and the elevations of an adaptive family have the ordinary tabs, whose tools work there.

use super::{FamilyDoc, Panel, keyed, p, tool};
use crate::family::adaptive::selected;

/// The points and the lines the modelling view has selected.
fn selection(doc: &FamilyDoc) -> (Vec<String>, Vec<String>) {
    doc.adaptive.seen.as_ref().map(|s| selected(&s.eval, &doc.adaptive.modeller.selection)).unwrap_or_default()
}

pub(super) fn create(doc: &FamilyDoc) -> Vec<Panel> {
    let (points, lines) = selection(doc);
    let mut out = vec![
        p("Draw", vec![keyed("family", "adaptive-line", "Line"), keyed("family", "adaptive-point", "Point Element")]),
        p("Work Plane", vec![keyed("family", "adaptive-set", "Set"), keyed("family", "adaptive-show", "Show")]),
    ];
    if !lines.is_empty() {
        out.push(p("Form", vec![keyed("family", "adaptive-solid", "Solid Form"), keyed("family", "adaptive-void", "Void Form")]));
    }
    if !points.is_empty() {
        out.push(p("Adaptive Component", vec![tool("family-adaptive-adaptive", "adaptive-points", "Make Adaptive")]));
    }
    let mut test = Vec::new();
    if doc.adaptive.source.is_some() {
        test.push(keyed("family", "adaptive-replay", "Replay Instance"));
    }
    test.push(keyed("family", "adaptive-capture", "Capture Placement"));
    if doc.adaptive.replay.is_some() {
        test.push(keyed("family", "adaptive-apply", "Apply to Instance"));
    }
    test.push(keyed("family", "adaptive-place", "Place Instance"));
    test.push(keyed("family", "adaptive-reset", "Reset test placement to definition frames"));
    out.push(p("Test Placement", test));
    out
}

pub(super) fn modify() -> Vec<Panel> {
    vec![p(
        "Modify",
        vec![
            keyed("family", "adaptive-move", "Move"),
            keyed("family", "adaptive-copy", "Copy"),
            keyed("family", "adaptive-rotate", "Rotate"),
            keyed("family", "adaptive-delete", "Delete"),
        ],
    )]
}
