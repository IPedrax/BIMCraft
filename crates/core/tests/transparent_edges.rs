//! Issue 1429: a shaded roof keeps its edges when the nearest visible surface is translucent.
#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::graphics::Look;
use bimcraft_core::view3d::{Camera, Image, Scene};
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn roof() -> (Session, u64, Scene, Camera) {
    let mut s = Session::new();
    let id =
        run(&mut s, "roof", json!({"level":"Level 2","boundary":[[0,0],[8000,0],[8000,5400],[0,5400]],"slope":30}))["id"].as_u64().unwrap();
    run(&mut s, "graphics", json!({"view":"{3D}","hide":["level","grid"],"categories":{"roof":{"projection":{"fill":[235,190,120]}}}}));
    let scene = Scene::new(&s.model);
    let camera = scene.fit_in(-55.0, 28.0, 760, 450, &Look::of_3d(&s.model));
    (s, id, scene, camera)
}

fn show(s: &mut Session, scene: &Scene, cam: &Camera, alpha: u8, edges: bool, silhouette: u8) -> Image {
    run(s, "graphics", json!({"view":"{3D}","categories":{"roof":{"transparency":alpha}}}));
    run(s, "graphic_display_options", json!({"view":"{3D}","edges":edges,"silhouette":silhouette,"ambient_shadows":false}));
    scene.render_in(cam, &[], &Look::of_3d(&s.model))
}

fn pixels(im: &Image) -> &[[u8; 4]] {
    im.rgba.as_chunks::<4>().0
}

fn dark(im: &Image) -> Vec<usize> {
    pixels(im).iter().enumerate().filter_map(|(i, p)| p[..3].iter().all(|v| *v < 80).then_some(i)).collect()
}

#[test]
fn a_one_percent_override_keeps_the_ridges_hips_and_contour_in_the_same_pixels() {
    let (mut s, _, scene, cam) = roof();
    let solid = show(&mut s, &scene, &cam, 0, true, 2);
    let partly = show(&mut s, &scene, &cam, 1, true, 2);
    let off = show(&mut s, &scene, &cam, 1, false, 0);
    let strokes = dark(&solid);
    assert!(strokes.len() > 5000);
    assert_eq!(dark(&partly).len(), strokes.len());
    assert!(dark(&partly) == strokes);
    assert!(dark(&off).is_empty());
    assert!(partly.rgba != solid.rgba, "the transparency still affects the paint");
}

#[test]
fn edges_and_silhouettes_can_be_enabled_independently_on_a_translucent_surface() {
    let (mut s, _, scene, cam) = roof();
    let edges = dark(&show(&mut s, &scene, &cam, 1, true, 0));
    let contour = dark(&show(&mut s, &scene, &cam, 1, false, 2));
    let wide = dark(&show(&mut s, &scene, &cam, 1, false, 6));
    assert!(edges.len() > 1000 && contour.len() > 1000);
    assert!(wide.len() > 2 * contour.len());
    assert!(edges.iter().filter(|p| contour.binary_search(p).is_err()).count() > 250, "the ridges are not silhouettes");
}

#[test]
fn strokes_fade_with_the_roof_and_never_take_ownership_of_the_background() {
    let (mut s, id, scene, cam) = roof();
    let solid = show(&mut s, &scene, &cam, 0, true, 4);
    let half = show(&mut s, &scene, &cam, 50, true, 4);
    let clear = show(&mut s, &scene, &cam, 100, true, 4);
    assert!(clear.rgba.iter().all(|c| *c == 255));
    let strokes = dark(&solid);
    assert!(strokes.len() > 5000);
    let mut outside = 0;
    for k in strokes {
        let p = &half.rgba[k * 4..k * 4 + 3];
        assert!(p.iter().all(|v| (150..=153).contains(v)), "{k}: {p:?}");
        let (x, y) = ((k % 760) as f64, (k / 760) as f64);
        let picked = solid.pick(x, y);
        if picked.is_none() {
            outside += 1;
        }
        assert_eq!(half.pick(x, y), picked);
        assert_eq!(clear.pick(x, y), picked);
    }
    assert!(outside > 0);
    assert_eq!(clear.pick(380.0, 225.0), Some(id));
}

#[test]
fn the_near_surface_uses_the_views_edge_colour() {
    let (mut s, _, scene, cam) = roof();
    run(&mut s, "graphics", json!({"view":"{3D}","categories":{"roof":{"projection":{"color":[211,15,40]},"transparency":20}}}));
    run(&mut s, "graphic_display_options", json!({"view":"{3D}","edges":true,"silhouette":2}));
    let im = scene.render_in(&cam, &[], &Look::of_3d(&s.model));
    let red = pixels(&im).iter().filter(|p| p[0] > 200 && p[1] < 90 && p[2] < 100).count();
    assert!(red > 2000, "{red} edge pixels");
}

#[test]
fn a_stroke_never_paints_over_an_opaque_foreground() {
    let (mut s, id, _, _) = roof();
    run(&mut s, "level", json!({"name":"UPPER","elevation":7000}));
    let floor =
        run(&mut s, "floor", json!({"level":"UPPER","boundary":[[-500,-500],[4000,-500],[4000,6000],[-500,6000]]}))["id"].as_u64().unwrap();
    let scene = Scene::new(&s.model);
    let cam = scene.fit_in(-90.0, 85.0, 480, 320, &Look::of_3d(&s.model));
    let partly = show(&mut s, &scene, &cam, 1, true, 6);
    let clear = show(&mut s, &scene, &cam, 100, true, 6);
    let (mut in_front, mut visible) = (0, 0);
    for (k, (a, b)) in pixels(&partly).iter().zip(pixels(&clear)).enumerate() {
        let pick = partly.pick((k % 480) as f64, (k / 480) as f64);
        if pick == Some(floor) {
            assert_eq!(a, b, "ink crossed the floor at {k}");
            in_front += 1;
        } else if pick == Some(id) && a != b {
            visible += 1;
        }
    }
    assert!(in_front > 10000 && visible > 10000);
}

#[test]
fn selecting_an_invisible_roof_reveals_its_lines_in_the_selection_colour() {
    let (mut s, id, scene, cam) = roof();
    let solid = show(&mut s, &scene, &cam, 0, true, 2);
    show(&mut s, &scene, &cam, 100, true, 2);
    let selected = scene.render_in(&cam, &[(id, bimcraft_core::render::Rgb(255, 120, 0))], &Look::of_3d(&s.model));
    // Selected elements show at least 35% of their colour, even when 100% transparent.
    for k in dark(&solid) {
        assert_eq!(&selected.rgba[4 * k..4 * k + 3], &[255, 208, 166], "at {k}");
    }
}
