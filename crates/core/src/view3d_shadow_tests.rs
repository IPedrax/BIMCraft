//! Cast shadows (`view3d/shadow.rs`): what stands between a 3D view's light and a face darkens it.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::Look;
use crate::model::Model;
use crate::view3d::light::{Light, toward};
use crate::view3d::{Camera, P3, Scene};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

/// A floor 12 m square with a wall 3 m high across its middle, east to west, 200 thick about y = 6000.
fn yard() -> (Session, u64) {
    let mut s = Session::new();
    run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 12000], [0, 12000]]}));
    let wall = run(&mut s, "wall", json!({"points": [[3000, 6000], [9000, 6000]], "height": 3000}));
    let id = wall["id"].as_u64().or_else(|| wall["ids"][0].as_u64()).expect("the wall's id");
    (s, id)
}

/// The yard lit from `azimuth` at `altitude`, casting shadows.
fn lit(azimuth: f64, altitude: f64) -> Session {
    let (mut s, _) = yard();
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": azimuth, "altitude": altitude}, "cast_shadows": true}));
    s
}

/// The yard seen from high in the south-east, turned `turn` degrees more.
fn camera(m: &Model, turn: f64) -> Camera {
    Scene::new(m).fit(-45.0 + turn, 60.0, 480, 400)
}

/// The colour the picture `scene` makes of `m`'s default 3D view shows at model point `p`.
fn colour(scene: &Scene, m: &Model, cam: &Camera, p: P3) -> [u8; 3] {
    let image = scene.render_in(cam, &[], &Look::of_3d(m));
    let (x, y, _) = cam.project(p);
    let k = (y as usize * image.width as usize + x as usize) * 4;
    [image.rgba[k], image.rgba[k + 1], image.rgba[k + 2]]
}

fn brightness(m: &Model, cam: &Camera, p: P3) -> u32 {
    colour(&Scene::new(m), m, cam, p).iter().map(|c| u32::from(*c)).sum()
}

/// Points of the floor's top 2.5 m north of the wall and 2.5 m south of it.
const NORTH: P3 = [6000.0, 8500.0, 0.0];
const SOUTH: P3 = [6000.0, 3500.0, 0.0];

#[test]
fn a_wall_casts_its_shadow_on_the_floor_away_from_the_light_and_nowhere_else() {
    // The light low in the south: the wall's shadow lies 5.2 m north of it.
    let s = lit(180.0, 30.0);
    let cam = camera(&s.model, 0.0);
    let (mut plain, _) = yard();
    run(&mut plain, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}}));
    let (shaded, open) = (brightness(&s.model, &cam, NORTH), brightness(&plain.model, &cam, NORTH));
    assert!(shaded < open, "the floor north of the wall is in its shadow: {shaded} against {open}");
    // In shadow a face shows what one turned straight from the light does, 52%: as dark as the darkest wall, never darker.
    let lit_share = 0.62 + 0.38 * 30f64.to_radians().sin();
    let ratio = f64::from(shaded) / f64::from(open);
    assert!((ratio - 0.52 / lit_share).abs() < 0.02, "a shadow leaves 52% of the colour: {ratio}");
    // South of it the floor is lit as before.
    assert_eq!(brightness(&s.model, &cam, SOUTH), brightness(&plain.model, &cam, SOUTH));
    // The light in the north: the shadow lies to the south.
    let s = lit(0.0, 30.0);
    assert!(brightness(&s.model, &cam, SOUTH) < brightness(&plain.model, &cam, SOUTH));
    assert_eq!(brightness(&s.model, &cam, NORTH), open);
}

#[test]
fn a_shadow_stays_where_it_is_when_the_camera_turns_and_the_scene_makes_its_map_once() {
    let s = lit(180.0, 30.0);
    let scene = Scene::new(&s.model);
    let look = Look::of_3d(&s.model);
    assert_eq!(scene.shadow_maps(), 0, "no map before a picture asks for one");
    let mut seen = Vec::new();
    for turn in [0.0, 40.0, 90.0, 200.0, 310.0] {
        let cam = camera(&s.model, turn);
        let (north, south) = (colour(&scene, &s.model, &cam, NORTH), colour(&scene, &s.model, &cam, SOUTH));
        assert!(north.iter().map(|c| u32::from(*c)).sum::<u32>() < south.iter().map(|c| u32::from(*c)).sum::<u32>(), "turned {turn}");
        seen.push((north, south));
    }
    // A light fixed on the building: the floor's colours are the same from every side.
    assert!(seen.iter().all(|c| *c == seen[0]), "{seen:?}");
    assert_eq!(scene.shadow_maps(), 1, "five cameras, one map");
    // The same map again for the same light, another for another light, and both are kept.
    let l = toward(180.0, 30.0);
    let none = || false;
    let (a, b) = (scene.shadow_map(&look, l, &none).unwrap(), scene.shadow_map(&look, l, &none).unwrap());
    assert!(Arc::ptr_eq(&a, &b));
    let other = scene.shadow_map(&look, toward(90.0, 50.0), &none).unwrap();
    assert!(!Arc::ptr_eq(&a, &other));
    assert_eq!(scene.shadow_maps(), 2);
    assert!(Arc::ptr_eq(&a, &scene.shadow_map(&look, l, &none).unwrap()), "the first is still kept");
}

#[test]
fn a_change_of_style_or_of_display_keeps_the_map_and_hiding_what_casts_makes_another() {
    let (mut s, wall) = yard();
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}, "cast_shadows": true}));
    let scene = Scene::new(&s.model);
    let l = toward(180.0, 30.0);
    let none = || false;
    let first = scene.shadow_map(&Look::of_3d(&s.model), l, &none).unwrap();
    run(&mut s, "visual_style", json!({"style": "hidden_line"}));
    run(&mut s, "graphic_display_options", json!({"ambient_shadows": true, "silhouette": 3, "edges": false}));
    let restyled = Look::of_3d(&s.model);
    assert!(Arc::ptr_eq(&first, &scene.shadow_map(&restyled, l, &none).unwrap()), "how it is drawn changes nothing that casts");
    run(&mut s, "graphics", json!({"view": "{3D}", "hide_elements": [wall]}));
    let hidden = Look::of_3d(&s.model);
    assert!(!hidden.casts_as(&restyled));
    // Nothing but the ground... the floor still casts, so there is a map; the wall is not in it.
    let cam = camera(&s.model, 0.0);
    run(&mut s, "visual_style", json!({"style": "shaded"}));
    let (mut plain, _) = yard();
    run(
        &mut plain,
        "graphic_display_options",
        json!({"light": {"azimuth": 180, "altitude": 30}, "ambient_shadows": true, "silhouette": 3, "edges": false}),
    );
    run(&mut plain, "graphics", json!({"view": "{3D}", "hide_elements": [wall]}));
    assert_eq!(brightness(&s.model, &cam, NORTH), brightness(&plain.model, &cam, NORTH), "a hidden wall casts no shadow");
}

#[test]
fn the_viewers_light_casts_nothing_and_the_command_says_why() {
    let (mut s, _) = yard();
    let before = Scene::new(&s.model).render_in(&camera(&s.model, 0.0), &[], &Look::of_3d(&s.model)).rgba;
    let r = run(&mut s, "graphic_display_options", json!({"cast_shadows": true}));
    assert_eq!(r["cast_shadows"], true);
    assert_eq!(r["shadows_cast"], false);
    assert!(r["shadows_why_not"].as_str().is_some_and(|w| w.contains("viewer")), "{r}");
    let scene = Scene::new(&s.model);
    let after = scene.render_in(&camera(&s.model, 0.0), &[], &Look::of_3d(&s.model)).rgba;
    assert!(before == after, "the picture is the one without the tick");
    assert_eq!(scene.shadow_maps(), 0);
    // With a light in the model it casts, and says so.
    let r = run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}}));
    assert_eq!(r["shadows_cast"], true);
    assert!(r.get("shadows_why_not").is_none());
    // The sun with no place to stand over is refused; the sun down is the viewer's light, and it says so.
    let name = s.model.coordinates.active.clone();
    run(&mut s, "location", json!({"name": name, "crs": "EPSG:32631", "latitude": 48.8584, "longitude": 2.2945}));
    let r = run(&mut s, "graphic_display_options", json!({"light": {"date": "2026-12-21", "time": "23:00", "utc_offset_minutes": 60}}));
    assert_eq!(r["shadows_cast"], false);
    assert!(r["shadows_why_not"].as_str().is_some_and(|w| w.contains("down")), "{r}");
    // Off again: nothing is said of it.
    let r = run(&mut s, "graphic_display_options", json!({"cast_shadows": false}));
    assert!(r.get("shadows_cast").is_none());
    for bad in [json!(1), json!("yes"), json!([true])] {
        assert!(s.execute("graphic_display_options", &json!({"cast_shadows": bad})).is_err());
    }
}

#[test]
fn a_lit_face_is_never_shaded_by_itself() {
    // A floor alone under a low light, and the yard's wall grazed by a light almost along it: nothing stands in the light's
    // way of the floor, nor of the wall's south face, so the pictures are those without shadows.
    for (azimuth, altitude) in [(180.0, 8.0), (97.0, 20.0), (265.0, 75.0), (180.0, 90.0)] {
        let mut s = Session::new();
        run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 12000], [0, 12000]]}));
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": azimuth, "altitude": altitude}}));
        let cam = camera(&s.model, 20.0);
        let open = Scene::new(&s.model).render_in(&cam, &[], &Look::of_3d(&s.model)).rgba;
        run(&mut s, "graphic_display_options", json!({"cast_shadows": true}));
        let cast = Scene::new(&s.model).render_in(&cam, &[], &Look::of_3d(&s.model)).rgba;
        let differ = open.chunks(4).zip(cast.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "light at {azimuth}, {altitude}: a floor alone has no shadow on it");
    }
    // A sloped floor under a low light that crosses its slope: the map's depths change along both of its axes.
    for (azimuth, altitude) in [(180.0, 12.0), (200.0, 18.0), (120.0, 35.0), (250.0, 6.0)] {
        let mut s = Session::new();
        let sloped = json!({"boundary": [[0, 0], [12000, 0], [12000, 12000], [0, 12000]], "slope": 25, "arrow": [[0, 12000], [9000, 0]]});
        run(&mut s, "floor", sloped);
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": azimuth, "altitude": altitude}}));
        run(&mut s, "visual_style", json!({"style": "hidden_line"}));
        let cam = camera(&s.model, 20.0);
        let open = Scene::new(&s.model).render_in(&cam, &[], &Look::of_3d(&s.model)).rgba;
        run(&mut s, "graphic_display_options", json!({"cast_shadows": true}));
        let cast = Scene::new(&s.model).render_in(&cam, &[], &Look::of_3d(&s.model)).rgba;
        // Its top faces the light, its edges turned from it take the tone: no pixel of the top is anything between.
        let speckled = open.chunks(4).zip(cast.chunks(4)).filter(|(a, b)| a != b && b[0] != 204).count();
        assert_eq!(speckled, 0, "light at {azimuth}, {altitude}: a slope alone has no shadow on it");
    }
    let s = lit(97.0, 20.0);
    let (mut plain, _) = yard();
    run(&mut plain, "graphic_display_options", json!({"light": {"azimuth": 97, "altitude": 20}}));
    // Seen from the south, a little to the east.
    let cam = Scene::new(&s.model).fit(-80.0, 15.0, 480, 400);
    let (cast, open) = (Scene::new(&s.model), Scene::new(&plain.model));
    for x in (3200..=8800).step_by(200) {
        for z in (200..=2800).step_by(200) {
            let p = [f64::from(x), 5900.0, f64::from(z)];
            assert_eq!(colour(&cast, &s.model, &cam, p), colour(&open, &plain.model, &cam, p), "the wall's lit face at {p:?}");
        }
    }
}

#[test]
fn a_wall_under_an_overhang_is_dark_up_to_the_soffit_under_a_high_sun() {
    // A slab 3 m up that stands 1 m out over the wall's south face, the light at 70 degrees in the south: its shadow
    // reaches 2.7 m down the wall, and no light leaks in under the slab.
    let build = |cast: bool| {
        let (mut s, _) = yard();
        run(&mut s, "level", json!({"elevation": 3300, "name": "Roof"}));
        run(&mut s, "floor", json!({"boundary": [[3000, 4900], [9000, 4900], [9000, 7000], [3000, 7000]], "level": "Roof"}));
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 70}, "cast_shadows": cast}));
        s
    };
    let (cast, open) = (build(true), build(false));
    // Seen from the south, level, so the slab's edge hides none of the wall under it.
    let cam = Scene::new(&cast.model).fit(-90.0, 0.0, 480, 400);
    let (a, b) = (Scene::new(&cast.model), Scene::new(&open.model));
    for z in [2900.0, 2800.0, 2500.0, 1500.0, 700.0] {
        let p = [6000.0, 5900.0, z];
        let (dark, lit) = (colour(&a, &cast.model, &cam, p), colour(&b, &open.model, &cam, p));
        assert!(dark.iter().zip(&lit).all(|(d, l)| d < l), "the wall at {z} is in the slab's shadow: {dark:?} against {lit:?}");
    }
    // Below the shadow's edge the wall is lit.
    let p = [6000.0, 5900.0, 150.0];
    assert_eq!(colour(&a, &cast.model, &cam, p), colour(&b, &open.model, &cam, p));
}

#[test]
fn what_is_half_clear_or_clearer_casts_no_shadow() {
    let shadow_with = |transparency: u32| {
        let (mut s, wall) = yard();
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}}));
        run(&mut s, "graphics", json!({"view": "{3D}", "elements": {wall.to_string(): {"transparency": transparency}}}));
        let cam = camera(&s.model, 0.0);
        let open = brightness(&s.model, &cam, NORTH);
        run(&mut s, "graphic_display_options", json!({"cast_shadows": true}));
        brightness(&s.model, &cam, NORTH) < open
    };
    assert!(shadow_with(0));
    assert!(shadow_with(30), "a wall made a little see-through still casts");
    assert!(!shadow_with(50));
    assert!(!shadow_with(90));
}

#[test]
fn hidden_line_shows_a_shadow_and_a_face_turned_from_the_light_in_one_tone() {
    let mut s = lit(180.0, 30.0);
    run(&mut s, "visual_style", json!({"style": "hidden_line"}));
    let cam = camera(&s.model, 0.0);
    let scene = Scene::new(&s.model);
    assert_eq!(colour(&scene, &s.model, &cam, SOUTH), [255, 255, 255], "paper in the light");
    assert_eq!(colour(&scene, &s.model, &cam, NORTH), [204, 204, 204], "80% in the shadow");
    // The wall's north face, turned from the light, seen from the north.
    let cam = Scene::new(&s.model).fit(80.0, 20.0, 480, 400);
    assert_eq!(colour(&scene, &s.model, &cam, [6000.0, 6100.0, 2600.0]), [204, 204, 204]);
    // Without the tick Hidden Line is paper and lines, as ever.
    run(&mut s, "graphic_display_options", json!({"cast_shadows": false}));
    assert_eq!(colour(&Scene::new(&s.model), &s.model, &camera(&s.model, 0.0), NORTH), [255, 255, 255]);
}

#[test]
fn the_map_is_as_fine_as_25_mm_for_a_house_and_coarser_for_a_town_than_grow_past_four_million_texels() {
    let s = lit(180.0, 30.0);
    let look = Look::of_3d(&s.model);
    let map = Scene::new(&s.model).shadow_map(&look, toward(180.0, 30.0), &|| false).unwrap();
    assert!((map.texel() - 25.0).abs() < 1e-9, "{}", map.texel());
    let (w, h) = map.size();
    assert!(w <= 1000 && h <= 1000, "12 m at 25 mm is under 1,000 texels: {w} x {h}");
    // A floor 400 m across: the map stops at four million texels, none of its sides past 4,096, and its texels grow.
    let mut big = Session::new();
    run(&mut big, "floor", json!({"boundary": [[0, 0], [400000, 0], [400000, 300000], [0, 300000]]}));
    let map = Scene::new(&big.model).shadow_map(&Look::of_3d(&big.model), toward(180.0, 30.0), &|| false).unwrap();
    let (w, h) = map.size();
    assert!(w.max(h) <= 4096 && w * h <= 4_300_000 && w * h > 3_900_000, "{w} x {h}");
    assert!(map.texel() > 100.0 && map.texel() < 140.0, "{}", map.texel());
    // A strip 400 m long and 3 m wide: its longer side stops at 4,096.
    let mut long = Session::new();
    run(&mut long, "floor", json!({"boundary": [[0, 0], [400000, 0], [400000, 3000], [0, 3000]]}));
    let map = Scene::new(&long.model).shadow_map(&Look::of_3d(&long.model), toward(180.0, 30.0), &|| false).unwrap();
    assert!(map.size().0.max(map.size().1) <= 4096 && map.size().0.max(map.size().1) > 4000, "{:?}", map.size());
    // An empty model casts nothing, and a light that isn't a direction makes no map.
    let empty = Session::new();
    assert!(Scene::new(&empty.model).shadow_map(&Look::of_3d(&empty.model), toward(180.0, 30.0), &|| false).is_none());
    assert!(Scene::new(&s.model).shadow_map(&look, [f64::NAN, 0.0, 1.0], &|| false).is_none());
}

#[test]
fn the_tick_is_kept_by_a_file_only_when_on_and_undone_as_any_edit() {
    let (mut s, _) = yard();
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}}));
    let off = s.model.to_json().unwrap();
    assert!(!off.contains("cast_shadows"), "a view that casts none says nothing of it");
    run(&mut s, "graphic_display_options", json!({"cast_shadows": true}));
    let on = s.model.to_json().unwrap();
    assert!(on.replace(' ', "").contains("\"cast_shadows\":true"));
    let back = Model::read(&on).unwrap();
    assert!(back.1.is_empty(), "{:?}", back.1);
    assert!(Look::of_3d(&back.0).display().cast_shadows);
    assert_eq!(Look::of_3d(&back.0).display().light, Light::Fixed { azimuth: 180.0, altitude: 30.0 });
    run(&mut s, "undo", json!({}));
    assert!(!Look::of_3d(&s.model).display().cast_shadows);
}

/// The picture of `m`'s default 3D view with its section box's caps on it, and its colour at model point `p`.
fn capped(m: &Model, cam: &Camera, p: P3) -> [u8; 3] {
    let look = Look::of_3d(m);
    let mut image = Scene::new(m).render_in(cam, &[], &look);
    let caps = crate::view3d::CapSource::new(m).caps_in(m, None, &look);
    assert!(!caps.is_empty());
    image.capped(cam, &caps, &[], &look);
    let (x, y, _) = cam.project(p);
    let k = (y as usize * image.width as usize + x as usize) * 4;
    [image.rgba[k], image.rgba[k + 1], image.rgba[k + 2]]
}

#[test]
fn what_a_section_box_cuts_away_casts_nothing_and_its_caps_are_lit_as_the_faces_round_them() {
    // The light low in the south; the box keeps the wall's lower half, whose shadow is half as long.
    let far: P3 = [6000.0, 9500.0, 0.0];
    let build = |cast: bool, boxed: bool, from: f64| {
        let (mut s, _) = yard();
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": from, "altitude": 30}, "cast_shadows": cast}));
        if boxed {
            run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [13000, 13000, 1500]}));
        }
        s
    };
    let cam = Scene::new(&yard().0.model).fit(-45.0, 60.0, 960, 800);
    let whole = (build(true, false, 180.0), build(false, false, 180.0));
    assert!(
        colour(&Scene::new(&whole.0.model), &whole.0.model, &cam, far) != colour(&Scene::new(&whole.1.model), &whole.1.model, &cam, far)
    );
    let cut = (build(true, true, 180.0), build(false, true, 180.0));
    assert_eq!(capped(&cut.0.model, &cam, far), capped(&cut.1.model, &cam, far), "the half cut away casts nothing");
    assert!(capped(&cut.0.model, &cam, NORTH) != capped(&cut.1.model, &cam, NORTH), "the half kept still does");
    // The wall's cap looks up into the light: lit, as without shadows.
    let top: P3 = [6000.0, 6000.0, 1500.0];
    assert_eq!(capped(&cut.0.model, &cam, top), capped(&cut.1.model, &cam, top));
    // Hidden Line: a cap is paper in the light and the one tone turned from it. The box cuts the wall in two at x = 6000,
    // its cap looking east.
    let east = Scene::new(&yard().0.model).fit(0.0, 10.0, 960, 800);
    let side = |from: f64| {
        let mut s = build(true, false, from);
        run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [6000, 13000, 4000]}));
        run(&mut s, "visual_style", json!({"style": "hidden_line"}));
        capped(&s.model, &east, [6000.0, 6000.0, 1500.0])
    };
    assert_eq!(side(90.0), [255, 255, 255], "lit from the east");
    assert_eq!(side(270.0), [204, 204, 204], "lit from the west, the cap is turned from the light");
}

#[test]
fn a_section_box_being_dragged_keeps_the_map_until_its_command_runs() {
    let mut s = lit(180.0, 30.0);
    run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [13000, 13000, 4000]}));
    let scene = Scene::new(&s.model);
    let (look, l, none) = (Look::of_3d(&s.model), toward(180.0, 30.0), || false);
    let map = scene.shadow_map(&look, l, &none).unwrap();
    // Each move of the mouse is another box: the picture is cut to it, the shadows are those of the box before.
    for top in [3500.0, 2500.0, 1500.0] {
        let dragged = look.clone().dragging_section_box(Some(([-1000.0, -1000.0, -1000.0], [13000.0, 13000.0, top])));
        assert_eq!(dragged.section_box().map(|b| b.1[2]), Some(top));
        assert!(Arc::ptr_eq(&map, &scene.shadow_map(&dragged, l, &none).unwrap()), "dragged to {top}");
        let again = dragged.dragging_section_box(Some(([-1000.0, -1000.0, -1000.0], [13000.0, 13000.0, top - 100.0])));
        assert!(Arc::ptr_eq(&map, &scene.shadow_map(&again, l, &none).unwrap()));
    }
    assert_eq!(scene.shadow_maps(), 1);
    // The command ran: the view's own box is the new one, and its map is another.
    run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [13000, 13000, 1500]}));
    let cut = Look::of_3d(&s.model);
    assert!(!cut.casts_as(&look));
    assert!(!Arc::ptr_eq(&map, &scene.shadow_map(&cut, l, &none).unwrap()));
}

#[test]
fn a_building_cut_open_by_a_section_box_that_holds_none_of_its_corners_still_casts_inside() {
    // A slab over the wall and the floor; the box runs through the middle of all three, so no corner of any lies in it.
    let build = |cast: bool| {
        let (mut s, _) = yard();
        run(&mut s, "level", json!({"elevation": 3300, "name": "Roof"}));
        run(&mut s, "floor", json!({"boundary": [[3000, 4900], [9000, 4900], [9000, 9000], [3000, 9000]], "level": "Roof"}));
        run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 60}, "cast_shadows": cast}));
        run(&mut s, "section_box", json!({"min": [4000, 1000, -1000], "max": [8000, 11000, 5000]}));
        s
    };
    let (cast, open) = (build(true), build(false));
    let look = Look::of_3d(&cast.model);
    let scene = Scene::new(&cast.model);
    let map = scene.shadow_map(&look, toward(180.0, 60.0), &|| false).expect("what the box keeps of them casts");
    // Fitted to what the box keeps: 4 m across the light, at the 25 mm a house gets.
    assert!((map.texel() - 25.0).abs() < 1e-9 && map.size().0 > 160 && map.size().0 < 180, "{:?} of {}", map.size(), map.texel());
    // Seen from the east, into the cut: the floor under the slab, north of the wall, is dark; south of it, in the sun.
    let cam = scene.fit(-20.0, 25.0, 960, 800);
    let under: P3 = [7000.0, 7500.0, 0.0];
    let dark = capped(&cast.model, &cam, under);
    let lit = capped(&open.model, &cam, under);
    assert!(dark.iter().zip(&lit).all(|(d, l)| d < l), "the floor under the slab: {dark:?} against {lit:?}");
    let sunny: P3 = [7000.0, 2500.0, 0.0];
    assert_eq!(capped(&cast.model, &cam, sunny), capped(&open.model, &cam, sunny));
}

#[test]
fn a_shadows_edge_is_smooth_up_close_not_a_comb_of_texels() {
    // The wall's shadow on the floor, its edge running east to west 5.2 m north of the wall, seen from above so near
    // that a texel of the map is 16 px: along a line across the edge the tone falls step by small step.
    let s = lit(180.0, 30.0);
    let scene = Scene::new(&s.model);
    let look = Look::of_3d(&s.model);
    let edge = 6100.0 + 3000.0 / 30f64.to_radians().tan();
    let cam = Camera { scale: 16.0 / 25.0, target: [6000.0, edge, 0.0], width: 200, height: 200, ..scene.fit(-90.0, 89.0, 200, 200) };
    let image = scene.render_in(&cam, &[], &look);
    let column: Vec<u8> = (0..200).map(|y| image.rgba[(y * 200 + 100) * 4]).collect();
    let (darkest, lightest) = (*column.iter().min().unwrap(), *column.iter().max().unwrap());
    assert!(lightest > darkest + 20, "the edge crosses the picture: {darkest} to {lightest}");
    let most = column.windows(2).map(|w| w[0].abs_diff(w[1])).max().unwrap();
    assert!(most <= (lightest - darkest) / 8, "no step of more than an eighth of the way: {most} of {}", lightest - darkest);
    let tones: std::collections::BTreeSet<u8> = column.iter().copied().collect();
    assert!(tones.len() >= 12, "many tones across the edge, not the four of whole texels: {}", tones.len());
}

#[test]
fn a_map_says_where_it_lies_so_a_painter_can_sample_it_itself() {
    let s = lit(180.0, 30.0);
    let look = Look::of_3d(&s.model);
    let scene = Scene::new(&s.model);
    let map = scene.shadow_map(&look, toward(180.0, 30.0), &|| false).expect("a map");
    let (w, h) = map.size();
    assert_eq!(map.depths().len(), w * h);
    let f = map.frame();
    assert!((1.0 / f.scale - map.texel()).abs() < 1e-9);
    // A point of the wall's top, which the light sees: the texel the frame puts it in holds its own depth.
    let p: P3 = [6000.0, 6000.0, 3000.0];
    let d: P3 = std::array::from_fn(|k| p[k] - f.target[k]);
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (x, y, z) = (w as f64 / 2.0 + dot(d, f.right) * f.scale, h as f64 / 2.0 - dot(d, f.up) * f.scale, dot(d, f.back));
    let held = f64::from(map.depths()[y as usize * w + x as usize]);
    assert!((held - z).abs() < map.texel(), "the map holds {held} where the wall's top is {z} toward the light");
}

#[test]
fn an_edit_s_patch_has_a_map_of_its_own_and_the_scene_keeps_the_one_it_had() {
    use crate::view3d::Patched;
    let (mut s, wall) = yard();
    // Columns along the east edge, so one wall moved is an edit of a small part of the model, which is drawn as a patch.
    for k in 0..12 {
        run(&mut s, "column", json!({"at": [11_000, 600 + 900 * k]}));
    }
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}, "cast_shadows": true}));
    let before = s.model.clone();
    let base = Scene::new(&before);
    let look = Look::of_3d(&before);
    let light = toward(180.0, 30.0);
    let was = base.shadow_map(&look, light, &|| false).expect("a map");
    let up: P3 = [0.0, 0.0, 1.0];
    let out = |p: P3| -> P3 { [p[0], p[1], p[2] + 1.0] };
    assert!(was.lit(out(NORTH), up) < 0.01 && was.lit(out(SOUTH), up) > 0.99);
    // The wall goes 5 m south: its shadow now lies where the floor south of it was lit, and the north is in the open.
    run(&mut s, "move", json!({"ids": [wall], "by": [0, -5000]}));
    let Patched::Some(patch) = base.patch(&before, &s.model, &|| false) else { panic!("moving a wall is a patch") };
    let over = base.shadow_map_over(&look, light, &patch, &s.model, &|| false).expect("a map of the patched scene");
    assert!(over.lit(out(NORTH), up) > 0.99, "the wall's old shadow is gone");
    assert!(over.lit(out(SOUTH), up) < 0.01, "the wall's shadow went with it");
    // As a scene made afresh casts it.
    let fresh = Scene::new(&s.model).shadow_map(&look, light, &|| false).expect("a map");
    assert_eq!(over.size(), fresh.size());
    for p in [NORTH, SOUTH, [2000.0, 2000.0, 0.0], [6000.0, 1000.0, 3000.0]] {
        assert_eq!(over.lit(out(p), up), fresh.lit(out(p), up), "at {p:?}");
    }
    // Only the texels round where the wall stood and stands were drawn again, not the map.
    let all = over.size().0 * over.size().1;
    assert!(over.drawn() > 0 && over.drawn() * 2 < all, "{} of {all} texels drawn", over.drawn());
    assert_eq!(was.drawn(), all);
    // An edit that leaves the map (the wall goes off the floor) has a map made whole, fitted again.
    run(&mut s, "move", json!({"ids": [wall], "by": [0, -4000]}));
    let Patched::Some(patch) = base.patch(&before, &s.model, &|| false) else { panic!("moving a wall is a patch") };
    let off = base.shadow_map_over(&look, light, &patch, &s.model, &|| false).expect("a map of the patched scene");
    assert_eq!(off.drawn(), off.size().0 * off.size().1);
    assert_ne!(off.size(), was.size());
    // A change of light alone, a patch of nothing: the scene's own map.
    let Patched::Some(nothing) = base.patch(&before, &before, &|| false) else { panic!("no edit is a patch of nothing") };
    assert!(Arc::ptr_eq(&was, &base.shadow_map_over(&look, light, &nothing, &before, &|| false).expect("a map")));
    // The scene's own map is still the scene's.
    assert_eq!(base.shadow_maps(), 1);
    // An edit that changes nothing that casts (the wall back where it stood) has the scene's own map, the same one: whoever
    // holds it has nothing to send again.
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 9000]}));
    if let Patched::Some(patch) = base.patch(&before, &s.model, &|| false) {
        assert!(Arc::ptr_eq(&was, &base.shadow_map_over(&look, light, &patch, &s.model, &|| false).expect("a map")));
    }
    // A light the scene has no map for yet, with a patch standing: the scene's own is made and kept, and this edit and
    // the next each draw a part of it.
    let other = toward(120.0, 40.0);
    for by in [-5000, -500] {
        run(&mut s, "move", json!({"ids": [wall], "by": [0, by]}));
        let Patched::Some(patch) = base.patch(&before, &s.model, &|| false) else { panic!("moving a wall is a patch") };
        let map = base.shadow_map_over(&look, other, &patch, &s.model, &|| false).expect("a map");
        let all = map.size().0 * map.size().1;
        assert!(map.drawn() > 0 && map.drawn() * 2 < all, "{} of {all} texels drawn", map.drawn());
        assert_eq!(base.shadow_maps(), 2, "the scene keeps its own map for the new light");
    }
    assert!(Arc::ptr_eq(&was, &base.shadow_map(&look, light, &|| false).expect("a map")));
}
