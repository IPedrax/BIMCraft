use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::graphics::Look;

use crate::tests::family_tab_cycle::JAMB_AND_FLANGE;

/// Looking down on the perforated cabinet top, with its plinth directly below it.
fn cabinet_from_above() -> Harness<'static, BimApp> {
    let (mut h, _) = super::super::family_views::open(CABINET, "Cabinet");
    view(&mut h, None);
    let ed = ed_mut(&mut h);
    let cam = ed.orbit.camera.as_mut().unwrap();
    cam.elevation = 89.0;
    cam.azimuth = 0.0;
    h.run();
    h
}

/// Hover where the sample projects. Independently check the front surface of the displayed scene.
fn hover_on(h: &mut Harness<BimApp>, sample: [f64; 3], front: Part) {
    let ed = editor(h);
    let drawn = ed.drawn_3d().unwrap();
    let cam = drawn.cam;
    let (x, y, _) = cam.project(sample);
    let staged = ed.scene3d.as_ref().unwrap();
    let scene = &ed.orbit.scene.as_ref().unwrap().1;
    let face = scene.face_at(&cam, (x, y), &Look::of_3d(&staged.model)).expect("a drawn surface");
    assert_eq!(staged.part.get(&face.owner), Some(&front), "front surface at {sample:?}");
    let pointer = drawn.screen(h.state().view_rect, sample);
    h.hover_at(pointer);
    h.run();
}

#[test]
fn tab_through_a_hole_only_offers_the_solid_below_it() {
    let mut h = cabinet_from_above();
    // At x = −200 the top is solid. At x = 200 the through-hole spans the entire top's depth.
    hover_on(&mut h, [-200., 0., 750.], Part::Form(1));
    assert_eq!(editor(&h).views.stack, [Picked::Form(1), Picked::Form(0)]);
    hover_on(&mut h, [200., 0., 750.], Part::Form(0));
    assert_eq!(editor(&h).views.stack, [Picked::Form(0)], "the top has no material on this ray");
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(0)));
}

#[test]
fn tab_skips_a_solid_entirely_outside_the_3d_section_box() {
    let mut h = cabinet_from_above();
    let point = [-200., 0., 250.];
    hover_on(&mut h, point, Part::Form(1));
    assert_eq!(editor(&h).views.stack, [Picked::Form(1), Picked::Form(0)]);
    ed_mut(&mut h).views.kept.section_box = Some(([-450., -450., -10.], [450., 450., 400.]));
    h.run();
    hover_on(&mut h, point, Part::Form(0));
    assert_eq!(editor(&h).views.stack, [Picked::Form(0)], "the 700–800 mm top is entirely outside the box");
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(0)));
}

#[test]
fn the_wall_in_front_of_a_flange_agrees_for_hover_and_an_ordinary_click_in_3d() {
    let (mut h, _) = super::super::family_views::open(JAMB_AND_FLANGE, "Jamb and flange");
    view(&mut h, None);
    let camera = ed_mut(&mut h).orbit.camera.as_mut().unwrap();
    camera.azimuth = -90.;
    camera.elevation = 0.;
    camera.lens = None;
    h.run();

    let sample = [750., 240., 700.];
    for wall_hidden in [false, true] {
        if wall_hidden {
            ed_mut(&mut h).views.kept.hide_category(None, "wall", true);
            h.run();
        }
        let ed = editor(&h);
        let drawn = ed.drawn_3d().unwrap();
        let (x, y, _) = drawn.cam.project(sample);
        let staged = ed.scene3d.as_ref().unwrap();
        let owners = ed.orbit.scene.as_ref().unwrap().1.owners_at(&drawn.cam, (x, y), &Look::of_3d(&staged.model));
        let first = *owners.first().expect("a surface on the ray through the flange");
        assert!(owners.iter().any(|id| staged.part.get(id) == Some(&Part::Form(1))), "the ray crosses the rear flange");
        if wall_hidden {
            assert_eq!(staged.part.get(&first), Some(&Part::Form(1)), "the flange is visible");
        } else {
            assert!(staged.model.wall(first).is_some(), "the host wall covers the flange");
        }
        let at = drawn.screen(h.state().view_rect, sample);
        h.hover_at(at);
        h.run();
        let lit = editor(&h).lit();
        click_at(&mut h, at);
        let selected = super::super::family_box_select::selected(&h);
        assert_eq!(
            selected,
            lit.into_iter().collect::<Vec<_>>(),
            "ordinary click and hover at the same pixel with wall_hidden={wall_hidden}"
        );
        assert_eq!(lit, wall_hidden.then_some(Picked::Form(1)), "only the exposed flange is pickable");
    }
}
