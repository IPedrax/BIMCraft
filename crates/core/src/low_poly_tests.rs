//! Low-poly plants driven through commands ([planting](../../../docs/areas/planting.md#low-poly-plants)): a 3D view's `plants`,
//! what its pictures show, and that no view but Hidden Line outlines one.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::{Look, Plants};
use crate::model::Id;
use crate::plants::generic::MODELS;
use crate::render::Rgb;
use crate::view3d::{Camera, Image, Scene};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

/// A tree on flat ground (a floor), a wall in front of it to the south.
fn yard() -> (Session, Id, Id) {
    let mut s = Session::new();
    run(&mut s, "floor", json!({"boundary": [[-9000, -9000], [9000, -9000], [9000, 9000], [-9000, 9000]]}));
    let tree = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]})));
    let wall = run(&mut s, "wall", json!({"points": [[-2500, -6000], [2500, -6000]], "height": 2400}));
    let wall = wall["ids"][0].as_u64().unwrap();
    (s, tree, wall)
}

fn draw(s: &mut Session, p: Value) {
    let mut p = p;
    p["view"] = json!("{3D}");
    run(s, "graphics", p);
}

fn picture(s: &Session, cam: &Camera) -> Image {
    Scene::new(&s.model).render_in(cam, &[], &Look::of_3d(&s.model))
}

fn camera(s: &Session) -> Camera {
    Scene::new(&s.model).fit_in(-80.0, 14.0, 500, 400, &Look::of_3d(&s.model))
}

fn at(i: &Image, k: usize) -> Rgb {
    Rgb(i.rgba[4 * k], i.rgba[4 * k + 1], i.rgba[4 * k + 2])
}

/// The picture, kept where `LOW_POLY_PICTURES` says, to look at.
fn keep(i: &Image, name: &str) {
    if let Ok(dir) = std::env::var("LOW_POLY_PICTURES") {
        std::fs::write(format!("{dir}/{name}.png"), i.png().unwrap()).unwrap();
    }
}

const LINE: Rgb = Rgb(48, 48, 48);

/// How many pixels are in the colour of edges, and of them those with a pixel of `id` next to them but none of `but`.
///
/// Where the floor under a plant ends against the sky is the floor's own line, up to the plant's very edge.
fn lines(i: &Image, id: Id, but: Id) -> (usize, usize) {
    let (w, h) = (i.width as i64, i.height as i64);
    let owner = |x: i64, y: i64| (x >= 0 && y >= 0 && x < w && y < h).then(|| i.pick(x as f64 + 0.5, y as f64 + 0.5)).flatten();
    let (mut all, mut of) = (0, 0);
    for k in 0..(w * h) as usize {
        if at(i, k) != LINE {
            continue;
        }
        all += 1;
        let (x, y) = (k as i64 % w, k as i64 / w);
        let round = [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1)].map(|(a, b)| owner(x + a, y + b));
        let near: Vec<_> = (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))).map(|(a, b)| owner(x + a, y + b)).collect();
        let floor_s = near.contains(&None) && near.iter().flatten().any(|o| *o != id);
        if round.contains(&Some(id)) && !round.contains(&Some(but)) && !floor_s {
            of += 1;
        }
    }
    (all, of)
}

#[test]
fn a_view_that_draws_its_plants_another_way_has_its_scene_made_again() {
    let (mut s, _, _) = yard();
    draw(&mut s, json!({"plants": "simple"}));
    let before = s.model.clone();
    draw(&mut s, json!({"plants": "low_poly"}));
    assert!(!crate::view3d::scene_kept(&before, &s.model), "the scene of simple plants is no picture of low-poly ones");
    assert_eq!(Scene::new(&before).update(&before, &s.model).plants(), Plants::LowPoly);
}

#[test]
fn a_view_s_plants_are_a_setting_of_its_own_refused_where_it_means_nothing() {
    let (mut s, ..) = yard();
    assert_eq!(run(&mut s, "graphics", json!({"view": "{3D}"}))["plants"], "simple");
    for plants in Plants::ALL {
        assert_eq!(run(&mut s, "graphics", json!({"view": "{3D}", "plants": plants.key()}))["plants"], plants.key());
    }
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "graphics", json!({"view": "{3D}"}))["plants"], "simple");
    draw(&mut s, json!({"plants": "low_poly"}));
    let kept = crate::model::Model::from_json(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    assert_eq!(crate::graphics::graphics_of(&kept, kept.default_3d().unwrap()).unwrap().plants, Plants::LowPoly);
    draw(&mut s, json!({"plants": null}));
    assert!(!serde_json::to_string(&*s.model).unwrap().contains("\"plants\":\"simple\""), "the default isn't written");
    assert!(s.execute("graphics", &json!({"view": "{3D}", "plants": "outline"})).unwrap_err().contains("low_poly"));
    assert!(s.execute("graphics", &json!({"view": "Level 1", "plants": "low_poly"})).unwrap_err().contains("no 3D view"));
}

#[test]
fn a_low_poly_plant_has_no_line_of_its_own_and_what_stands_round_it_keeps_its_lines() {
    let (mut s, tree, wall) = yard();
    let cam = camera(&s);
    let simple = picture(&s, &cam);
    assert!(lines(&simple, tree, wall).1 > 200, "a simple plant is outlined, as ever");
    draw(&mut s, json!({"plants": "low_poly"}));
    let low = picture(&s, &cam);
    assert!(low.rgba != simple.rgba);
    let (all, of) = lines(&low, tree, wall);
    keep(&low, "shaded");
    assert_eq!(of, 0, "no line at the plant's edges, its facets' or its foot");
    assert!(all > 200, "the floor's and the wall's lines stay: {all}");
    // The wall stands before the tree: its top is a line across it all the same.
    let owners = |x: u32, y: u32| low.pick(f64::from(x) + 0.5, f64::from(y) + 0.5);
    let tops: Vec<(u32, u32)> = (0..low.width)
        .flat_map(|x| (1..low.height).map(move |y| (x, y)))
        .filter(|&(x, y)| owners(x, y) == Some(wall) && owners(x, y - 1) == Some(tree))
        .collect();
    let lined = tops.iter().filter(|(x, y)| [y - 1, *y].iter().any(|y| at(&low, (y * low.width + x) as usize) == LINE)).count();
    assert!(!tops.is_empty() && lined == tops.len(), "{lined} of {} pixels of the wall's top before the tree", tops.len());
    // Nor a silhouette, however wide the view draws them.
    run(&mut s, "graphic_display_options", json!({"silhouette": 1}));
    assert_eq!(lines(&picture(&s, &cam), tree, wall).1, 0, "no silhouette either");
}

#[test]
fn hidden_line_draws_a_low_poly_plant_s_outline_and_no_facet_and_a_wireframe_its_facets() {
    let (mut s, tree, wall) = yard();
    let cam = camera(&s);
    draw(&mut s, json!({"plants": "low_poly"}));
    run(&mut s, "visual_style", json!({"style": "hidden_line"}));
    let hidden = picture(&s, &cam);
    keep(&hidden, "hidden");
    let outline = lines(&hidden, tree, wall).1;
    assert!(outline > 200, "{outline}");
    // Inside its outline, paper: a line pixel has something else than the plant beside it.
    let (w, h) = (i64::from(hidden.width), i64::from(hidden.height));
    let owner = |x: i64, y: i64| hidden.pick(x as f64 + 0.5, y as f64 + 0.5);
    let inner = (2..w - 2)
        .flat_map(|x| (2..h - 2).map(move |y| (x, y)))
        .filter(|&(x, y)| at(&hidden, (y * w + x) as usize) == LINE)
        .filter(|&(x, y)| (-2..=2).all(|a| (-2..=2).all(|b| owner(x + a, y + b) == Some(tree))))
        .count();
    assert_eq!(inner, 0, "no facet is outlined");
    run(&mut s, "visual_style", json!({"style": "wireframe"}));
    let scene = Scene::new(&s.model);
    let wires = scene.edges_cancellable(&|| false).unwrap().len();
    draw(&mut s, json!({"plants": "none"}));
    let without = Scene::new(&s.model).edges_cancellable(&|| false).unwrap().len();
    assert!(wires > without + 500, "{wires} against {without}");
}

#[test]
fn every_model_a_planting_area_and_a_hedge_are_drawn_low_poly_once_a_shape_and_none_hides_them() {
    let mut s = Session::new();
    for (i, model) in MODELS.iter().enumerate() {
        let name = format!("T{i}");
        run(&mut s, "family", json!({"name": "Plant", "types": {&name: {"Model": model.name}}}));
        for k in 0..2 {
            run(&mut s, "component", json!({"family": "Plant", "type": name, "at": [i * 14_000, k * 14_000], "angle": 30 * k}));
        }
    }
    let bed = id_of(&run(
        &mut s,
        "planting_area",
        json!({"boundary": [[0, -20000], [8000, -20000], [8000, -12000], [0, -12000]], "mix": [{"family": "Plant", "type": "Generic Shrub", "share": 100}], "density": 0.5}),
    ));
    let hedge = id_of(&run(
        &mut s,
        "hedge",
        json!({"line": [[20000, -20000], [30000, -20000]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 900}),
    ));
    let count = |s: &Session| Scene::new(&s.model).sizes().0;
    let simple = count(&s);
    draw(&mut s, json!({"plants": "low_poly"}));
    let scene = Scene::new(&s.model);
    assert!(scene.sizes().0 > 0 && scene.sizes().0 != simple);
    let low = scene.soft_owners();
    assert_eq!(low.len(), MODELS.len() * 2 + 2, "each plant, the area and the hedge");
    assert!(low.contains(&bed) && low.contains(&hedge));
    assert_eq!(scene.sizes().1, scene.sizes().0, "each held once a shape, as the card draws copies");
    draw(&mut s, json!({"plants": "none"}));
    assert_eq!(count(&s), 0);
    draw(&mut s, json!({"plants": "simple"}));
    assert_eq!(count(&s), simple);
}

#[test]
fn a_low_poly_plant_takes_its_material_s_colour_and_its_season_s_and_stands_as_tall_as_it_is() {
    let (mut s, tree, _) = yard();
    draw(&mut s, json!({"plants": "low_poly"}));
    let look = Look::of_3d(&s.model);
    let before = Scene::new(&s.model).shaded_of(tree, &look);
    let foliage = crate::plants::generic::foliage(&s.model.families["Plant"], "Generic Tree").unwrap().to_string();
    run(&mut s, "material", json!({"name": foliage, "color": [180, 40, 40]}));
    let after = Scene::new(&s.model).shaded_of(tree, &Look::of_3d(&s.model));
    assert!(after.contains(&Rgb(180, 40, 40)) && !before.contains(&Rgb(180, 40, 40)));
    assert!(before.iter().zip(&after).any(|(a, b)| a == b), "its bark stays as it was");
    let model = crate::plants::generic::model_said(&s.model.families["Plant"], "Generic Tree").unwrap().1;
    let high = Scene::new(&s.model).points_of(tree).into_iter().fold(0.0, |h: f64, p| h.max(p[2]));
    assert!((high - model.size.0).abs() < 1.0, "{high}");
}

#[test]
fn an_edit_brings_a_low_poly_scene_up_to_date_as_made_whole_and_a_change_of_plants_makes_it_again() {
    let (mut s, tree, _) = yard();
    for (cmd, p) in [
        ("graphics", json!({"view": "{3D}", "plants": "low_poly"})),
        ("move", json!({"ids": [tree], "by": [1500, 0]})),
        ("component", json!({"family": "Plant", "type": "Generic Shrub", "at": [4000, 4000]})),
        ("hedge", json!({"line": [[-8000, 5000], [-2000, 5000]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 900})),
        ("graphics", json!({"view": "{3D}", "plants": "none"})),
        ("graphics", json!({"view": "{3D}", "plants": "simple"})),
    ] {
        let (before, scene) = (s.model.clone(), Scene::new(&s.model));
        run(&mut s, cmd, p.clone());
        let (updated, whole) = (scene.update(&before, &s.model), Scene::new(&s.model));
        assert_eq!(updated.tris_list(), whole.tris_list(), "{cmd} {p}");
        assert_eq!(updated.sizes(), whole.sizes(), "{cmd} {p}: copies");
    }
}

#[test]
fn a_section_keeps_its_plants_simple_and_a_sheet_draws_each_3d_view_s_own() {
    let (mut s, ..) = yard();
    let section = id_of(&run(&mut s, "section", json!({"start": [-9000, -8000], "end": [9000, -8000]})));
    let picture = |s: &Session| {
        let view = crate::render::section_fit(&s.model, section, 400, 300);
        crate::render::section_image(&s.model, &Scene::of_sections(&s.model), section, view, &[]).unwrap().rgba
    };
    let before = picture(&s);
    draw(&mut s, json!({"plants": "low_poly"}));
    assert!(picture(&s) == before);
}

/// Each model from four sides and from above, to look at: `LOW_POLY_PICTURES=<folder>` with `--run-ignored only`.
#[test]
#[ignore = "draws pictures to look at"]
fn pictures_of_every_model() {
    for (i, model) in MODELS.iter().enumerate() {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({"name": "Plant", "types": {"T": {"Model": model.name, "Height": model.size.0, "Spread": model.size.1}}}),
        );
        run(&mut s, "component", json!({"family": "Plant", "type": "T", "at": [0, 0]}));
        draw(&mut s, json!({"plants": "low_poly", "hide": ["levels"]}));
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        for (k, (az, el)) in [(-60.0, 12.0), (30.0, 12.0), (120.0, 12.0), (210.0, 30.0), (-60.0, 65.0)].into_iter().enumerate() {
            keep(&scene.render_in(&scene.fit_in(az, el, 360, 360, &look), &[], &look), &format!("{i:02}_{k}"));
        }
    }
}
