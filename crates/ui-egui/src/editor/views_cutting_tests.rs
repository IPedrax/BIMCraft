use super::*;
use bimcraft_core::graphics::Look;
use bimcraft_core::render::{Part, Prim};

const CUTTER: &str = "fe16b111-0000-4000-8000-00000000000b";

fn editor(relation: &str, cutter_visible: f64) -> FamilyEditor {
    let family: Family = serde_json::from_value(json!({
        "types": {"T": {}},
        "forms": [
            {"guid": "fe16b111-0000-4000-8000-00000000000a",
             (relation): [CUTTER], "profile": [[0, 100], [600, 100], [600, 700], [0, 700]], "to": 2000},
            {"guid": CUTTER, "profile": [[400, 100], [900, 100], [900, 700], [400, 700]], "to": 2000,
             "visible": cutter_visible}
        ]
    }))
    .unwrap();
    FamilyEditor::of("Cut solids", &family)
}

fn pick(st: &Staged, which: Which, p: [f64; 3]) -> Option<usize> {
    fv::cutting_form_at(&fv::cutting_pieces(st, which), st, which, st.to_view(which, p), 1.0)
}

#[test]
fn overrides_and_reveal_keep_solid_cutters_across_scratch_components() {
    let base = Session::new();
    for relation in ["cut_by", "joined_by"] {
        for which in [Which::Plan, Which::Elevation(Side::Front)] {
            for (apart, reveal) in [(0, false), (1, false), (0, true), (1, true)] {
                let mut ed = editor(relation, 1.0);
                ed.views.shown = Some(which);
                let guid = ed.form_guid(apart).unwrap();
                if reveal {
                    ed.views.kept.hide(Some(which), &[guid]);
                    ed.toggle_reveal();
                } else {
                    let mut graphics = ed.views.kept.graphics_of(Some(which));
                    graphics.elements.insert(guid, Override { halftone: true, ..Default::default() });
                    ed.views.kept.set_graphics(Some(which), graphics);
                }
                let mut st = ed.staged(&base.model, which).unwrap();
                let target_family = if apart == 0 { "Cut solids (form 1)" } else { "Cut solids" };
                let (id, target) = st
                    .model
                    .elements
                    .iter()
                    .find_map(|(&id, e)| match e {
                        Element::Component(c) if c.family == target_family => Some((id, c)),
                        _ => None,
                    })
                    .unwrap();
                let pieces = st.model.component_pieces(target);
                assert_eq!(pieces.len(), 1);
                let xmax = pieces[0].tris.iter().flatten().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
                assert!((xmax - 400.0).abs() < 1e-6, "{relation}: {which:?}, {apart}, reveal={reveal}, xmax={xmax}");
                assert_eq!(pick(&st, which, [500.0, 350.0, 1400.0]), Some(1));
                if which == Which::Plan {
                    let d = st.draw_lines(which, 1200, 900, 1.0, P2(0.0, 0.0)).unwrap().drawing;
                    let cut_xmax = d
                        .prims
                        .iter()
                        .zip(&d.owners)
                        .zip(&d.parts)
                        .filter_map(|((p, owner), part)| match p {
                            Prim::Line { pts, .. } if *owner == Some(id) && *part == Part::Cut => Some(pts),
                            _ => None,
                        })
                        .flatten()
                        .map(|&px| d.view.mm(px).0)
                        .fold(f64::NEG_INFINITY, f64::max);
                    assert!((cut_xmax - 400.0).abs() < 0.1, "the plan's cut ends at {cut_xmax}");
                }
            }
        }
    }
}

#[test]
fn temporary_hide_removes_the_solid_cutter_from_cutting_tool_picks() {
    let base = Session::new();
    for which in [Which::Plan, Which::Elevation(Side::Front)] {
        let mut ed = editor("cut_by", 1.0);
        ed.views.shown = Some(which);
        ed.select_only_form(1);
        ed.temp(temp_hide::Asked::Hide { category: false }).unwrap();
        let st = ed.staged(&base.model, which).unwrap();
        assert_eq!(pick(&st, which, [500.0, 350.0, 1400.0]), Some(0));
        assert_eq!(pick(&st, which, [750.0, 350.0, 1400.0]), None);
    }
}

#[test]
fn the_cutting_tools_can_pick_the_halftone_form_until_preview_visibility_is_on() {
    let base = Session::new();
    for which in [Which::Plan, Which::Elevation(Side::Front)] {
        let mut ed = editor("joined_by", 0.0);
        ed.views.shown = Some(which);
        let st = ed.staged(&base.model, which).unwrap();
        let (id, _) = st.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(c) if c.family.ends_with(GHOST))).unwrap();
        assert!(Look::of(&st.model, st.view_id(which).unwrap()).halftone(*id));
        assert_eq!(pick(&st, which, [750.0, 350.0, 1400.0]), Some(1));
        ed.document.preview_visibility = true;
        let st = ed.staged(&base.model, which).unwrap();
        assert_eq!(pick(&st, which, [750.0, 350.0, 1400.0]), None);
        assert_eq!(pick(&st, which, [500.0, 350.0, 1400.0]), Some(0));
    }
}

#[test]
fn the_ceiling_plan_cannot_pick_generic_solids_that_only_the_floor_plan_draws() {
    let base = Session::new();
    let mut ed = editor("joined_by", 1.0);
    for which in [Which::Plan, Which::Ceiling] {
        ed.views.shown = Some(which);
        let st = ed.staged(&base.model, which).unwrap();
        assert!(st.view_id(which).is_some());
        for (i, x) in [(0, 150.0), (1, 750.0)] {
            assert_eq!(pick(&st, which, [x, 350.0, 1400.0]), (which == Which::Plan).then_some(i), "{which:?}");
        }
    }
}
