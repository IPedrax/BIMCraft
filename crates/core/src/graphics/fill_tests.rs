use super::testing::*;
use crate::engine::Session;
use crate::geom::P2;
use crate::model::Model;
use crate::render::{self, Rgb};
use serde_json::json;

#[test]
fn fill_overrides_draw_two_layers_in_cut_and_projection_and_keep_library_references() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "floor", json!({"boundary": [[1000,1000],[7000,1000],[7000,5000],[1000,5000]]}));
    let style = json!({
        "foreground": {"pattern": "Horizontal", "color": [220,0,0]},
        "background": {"pattern": "Solid fill", "color": [30,180,50]}
    });
    run(
        &mut s,
        "graphics",
        json!({"view": "Level 1", "categories": {
            "wall": {"cut": style}, "floor": {"projection": style}
        }}),
    );
    let d = plan(&s, 100000);
    assert_eq!(pixel(&d, P2(4000.0, 20.0)), Rgb(30, 180, 50));
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    assert!(painted(&pm, |r, g, b| r > 180 && g < 60 && b < 60) > 200);
    assert_eq!(pixel(&d, P2(4000.0, 3020.0)), Rgb(30, 180, 50));
    run(&mut s, "fill_pattern", json!({"name": "Horizontal", "rename": "Courses"}));
    assert!(s.model.to_json().unwrap().contains("Courses"));
    let saved = s.model.to_json().unwrap();
    let (back, left) = Model::read(&saved).unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(back, *s.model);
    let before = s.model.clone();
    assert!(s.execute("fill_pattern", &json!({"name":"Courses", "delete":true})).is_err());
    assert_eq!(s.model, before);
    assert!(s.execute("graphics", &json!({"categories":{"wall":{"cut":{"foreground":{"pattern":"missing"}}}}})).is_err());
}

#[test]
fn fill_overrides_resolve_each_layer_through_templates_filters_and_elements_and_undo() {
    let mut s = Session::new();
    let wall = house(&mut s)[0];
    run(&mut s, "filter", json!({"name":"Walls", "categories":["wall"]}));
    run(
        &mut s,
        "graphics",
        json!({"categories":{"wall":{"cut":{
        "foreground":{"pattern":"Horizontal","color":[200,0,0]},
        "background":{"pattern":"Solid fill","color":[0,200,0]}
    }}}, "filters":[{"filter":"Walls","cut":{"foreground":{"pattern":"Vertical","color":[0,0,200]}}}]}),
    );
    run(&mut s, "template", json!({"name":"Pattern view", "from":100000, "controls":["categories","filters"]}));
    run(&mut s, "graphics", json!({"reset":true,"template":"Pattern view"}));
    let inherited = render::png(&plan(&s, 100000)).unwrap();
    run(&mut s, "graphics", json!({"elements":{wall.to_string():{"cut":{"background":{"pattern":"Solid fill","color":[220,220,0]}}}}}));
    let d = plan(&s, 100000);
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    assert!(painted(&pm, |r, g, b| r > 180 && g > 180 && b < 40) > 100, "the element's background");
    assert!(painted(&pm, |r, g, b| r < 40 && g < 40 && b > 160) > 100, "the filter's foreground");
    assert_eq!(painted(&pm, |r, g, b| r > 160 && g < 40 && b < 40), 0, "the category's foreground is replaced");
    run(&mut s, "undo", json!({}));
    assert_eq!(render::png(&plan(&s, 100000)).unwrap(), inherited);
    assert!(
        s.execute("graphics", &json!({"categories":{"wall":{"cut":{"background":{"pattern":null}}}}})).is_err(),
        "the template controls categories"
    );
    run(&mut s, "fill_pattern", json!({"name":"Vertical","rename":"Upright"}));
    assert_eq!(
        s.model.view_templates["Pattern view"].graphics.filters[0].over.cut.foreground.as_ref().unwrap().pattern.as_deref(),
        Some("Upright")
    );
    assert!(s.execute("fill_pattern", &json!({"name":"Upright","delete":true})).is_err());
}

#[test]
fn fill_overrides_render_section_cuts_and_regions_with_holes_without_changing_the_type() {
    let mut s = Session::new();
    house(&mut s);
    let section = run(&mut s, "section", json!({"start":[-1000,3000],"end":[9000,3000]}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "graphics",
        json!({"view":section,"categories":{"wall":{"cut":{
            "foreground":{"pattern":"Diagonal Up","color":[220,0,0]},
            "background":{"pattern":"Solid fill","color":[20,180,40]}
        }}}}),
    );
    let view = render::section_fit(&s.model, section, 1000, 800);
    let d = render::section(&s.model, section, view);
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    // At this zoom a fine red stroke is thinner than a pixel and blends with the green background.
    assert!(painted(&pm, |r, g, b| r > 100 && r > g && b < 80) > 20);
    assert!(painted(&pm, |r, g, b| r < 60 && g > 140 && b < 80) > 100);
    run(
        &mut s,
        "filled_region",
        json!({"type":"Solid Black", "sketch":[
            [[1000,1000],[7000,1000]],[[7000,1000],[7000,5000]],[[7000,5000],[1000,5000]],[[1000,5000],[1000,1000]],
            [[3000,2000],[5000,2000]],[[5000,2000],[5000,4000]],[[5000,4000],[3000,4000]],[[3000,4000],[3000,2000]]
        ]}),
    );
    let types = s.model.region_types.clone();
    run(
        &mut s,
        "graphics",
        json!({"categories":{"region":{"projection":{
            "foreground":{"pattern":null}, "background":{"pattern":"Solid fill","color":[20,180,40]}
        }}}}),
    );
    let d = plan(&s, 100000);
    // Sample away from the section marker, which is annotation drawn over the region at y = 3000.
    assert_eq!(pixel(&d, P2(2000.0, 2800.0)), Rgb(20, 180, 40));
    assert_eq!(pixel(&d, P2(4000.0, 2800.0)), PAPER, "the hole stays open");
    assert_eq!(s.model.region_types, types);
    if let Ok(path) = std::env::var("BIMCRAFT_VG_PLAN_PREVIEW") {
        std::fs::write(path, render::png(&d).unwrap()).unwrap();
    }
}

#[test]
fn fill_overrides_none_suppresses_a_pattern_and_clear_restores_the_original_drawing() {
    let mut s = Session::new();
    house(&mut s);
    coloured_floor(&mut s);
    let before = render::png(&plan(&s, 100000)).unwrap();
    run(
        &mut s,
        "graphics",
        json!({"categories":{"wall":{"cut":{
            "foreground":{"pattern":null}, "background":{"pattern":null}
        }}}}),
    );
    assert_eq!(pixel(&plan(&s, 100000), P2(4000.0, 20.0)), PAPER);
    let saved = s.model.to_json().unwrap();
    let (back, left) = Model::read(&saved).unwrap();
    assert!(left.is_empty());
    assert_eq!(back.to_json().unwrap(), saved);
    let legacy = render::png(&plan(&s, 100000)).unwrap();
    assert_eq!(render::png(&render::plan(&back, 100000, 1600, 1000)).unwrap(), legacy);
    run(&mut s, "graphics", json!({"categories":{"wall":{"cut":{"foreground":null,"background":null}}}}));
    assert_eq!(render::png(&plan(&s, 100000)).unwrap(), before);
}

#[test]
fn no_fill_resolution() {
    let mut s = Session::new();
    let wall = house(&mut s)[0];
    let view = 100000;
    let element = wall.to_string();
    run(&mut s, "modify", json!({"id":wall,"params":{"Phase Demolished":"New Construction"}}));
    run(&mut s, "graphics", json!({"phase_filter":"Show Previous + Demolished"}));
    run(&mut s, "phase", json!({"overrides":{"demolished":{"cut":{"no_fill":true}}}}));
    let cut = |s: &Session| super::Look::of(&s.model, view).no_fill(wall, true);
    assert!(cut(&s));
    run(&mut s, "graphics", json!({"categories":{"wall":{"cut":{"no_fill":false}}}}));
    assert!(!cut(&s));
    for name in ["First", "Second"] {
        run(&mut s, "filter", json!({"name":name,"categories":["wall"]}));
    }
    run(
        &mut s,
        "graphics",
        json!({"filters":[
            {"filter":"First","cut":{"no_fill":true}}, {"filter":"Second","cut":{"no_fill":false}}
        ]}),
    );
    assert!(cut(&s));
    run(&mut s, "graphics", json!({"elements":{&element:{"cut":{"no_fill":false},"projection":{"no_fill":true}}}}));
    assert!(!cut(&s));
    run(&mut s, "graphics", json!({"elements":{&element:{"cut":{"no_fill":null}}}}));
    assert!(cut(&s));
    assert!(super::Look::of(&s.model, view).no_fill(wall, false));
    let saved = s.model.to_json().unwrap();
    assert!(saved.contains("\"no_fill\":true") && saved.contains("\"no_fill\":false"));
    let (back, left) = Model::read(&saved).unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(back.to_json().unwrap(), saved);
    assert_eq!(render::png(&render::plan(&back, view, 1600, 1000)).unwrap(), render::png(&plan(&s, view)).unwrap());
}

const FLOOR_COLOR: Rgb = Rgb(30, 180, 50);

fn coloured_floor(s: &mut Session) {
    run(s, "floor", json!({"boundary":[[-1000,-1500],[9000,-1500],[9000,1500],[-1000,1500]]}));
    run(
        s,
        "graphics",
        json!({"categories":{"floor":{"projection":{
            "background":{"pattern":"Solid fill","color":[30,180,50]}
        }}}}),
    );
}

#[test]
fn no_fill_plan_demolition_keeps_background_line_and_pickable_perimeter() {
    let mut s = Session::new();
    s.script(
        r#"material {"name":"Banded","cut":"Horizontal"}
        type {"category":"wall","name":"Compound","layers":[{"material":"Banded","function":"structure","thickness":200},{"function":"finish","thickness":100}]}
        wall {"points":[[0,0],[8000,0]],"type":"Compound"}
        wall {"points":[[4000,-1000],[4000,1000]],"height":400}"#,
    )
    .unwrap();
    let wall = 100002;
    coloured_floor(&mut s);
    run(&mut s, "modify", json!({"id":wall,"params":{"Phase Demolished":"New Construction"}}));
    run(&mut s, "graphics", json!({"phase_filter":"Show Previous + Demolished"}));
    let (middle, crossing) = (P2(3000.0, 20.0), P2(4100.0, 20.0));
    let before = plan(&s, 100000);
    assert_ne!(pixel(&before, middle), FLOOR_COLOR);
    run(&mut s, "phase", json!({"overrides":{"demolished":{"cut":{"no_fill":true}}}}));
    let d = plan(&s, 100000);
    assert_eq!(pixel(&d, middle), FLOOR_COLOR);
    let line = pixel(&d, crossing);
    assert_ne!(line, FLOOR_COLOR);
    assert!(d.pick_all(d.view.px(P2(3000.0, 150.0)), 2.0).contains(&wall));
    assert!(!d.pick_all(d.view.px(middle), 2.0).contains(&wall));
    assert!(lines(&d, wall).contains(&(10, Rgb(200, 40, 30), Some(vec![10.0, 5.0]))));
    run(&mut s, "graphics", json!({"hide_elements":[wall]}));
    assert_eq!(line, pixel(&render::draw(&s.model, 100000, d.view), crossing));
}

#[test]
fn no_fill_plan_cut_and_projection_are_independent() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points":[[0,0],[8000,0]]}
        wall {"points":[[0,1500],[8000,1500]],"height":400}"#,
    )
    .unwrap();
    let style = json!({"background":{"pattern":"Solid fill","color":[30,180,50]},
        "foreground":{"pattern":"Horizontal","color":[220,0,0]}});
    run(&mut s, "graphics", json!({"categories":{"wall":{"cut":style,"projection":style}}}));
    let (cut, projection) = (P2(4000.0, 20.0), P2(4000.0, 1520.0));
    let before = plan(&s, 100000);
    assert_ne!(pixel(&before, cut), PAPER);
    assert_ne!(pixel(&before, projection), PAPER);
    run(&mut s, "graphics", json!({"categories":{"wall":{"projection":{"no_fill":true}}}}));
    let d = plan(&s, 100000);
    assert_eq!(pixel(&d, projection), PAPER);
    assert_eq!(pixel(&d, cut), pixel(&before, cut));
    run(&mut s, "graphics", json!({"categories":{"wall":{"projection":{"no_fill":false},"cut":{"no_fill":true}}}}));
    let d = plan(&s, 100000);
    assert_eq!(pixel(&d, cut), PAPER);
    assert_eq!(pixel(&d, projection), pixel(&before, projection));
}

#[test]
fn no_fill_opening_keeps_floor_jambs_and_leaf_without_bridging_gaps() {
    use crate::render::Prim;
    let mut s = Session::new();
    s.script(include_str!("../../../../ci/family-window.txt")).unwrap();
    let door = run(&mut s, "door", json!({"at":[2000,0]}))["id"].as_u64().unwrap();
    let window = 100006;
    coloured_floor(&mut s);
    let before = plan(&s, 100000);
    assert_eq!(pixel(&before, P2(2000.0, 70.0)), FLOOR_COLOR, "the floor runs through a doorway");
    assert_eq!(pixel(&before, P2(4000.0, 70.0)), PAPER, "a window's sill hides it");
    run(&mut s, "graphics", json!({"categories":{"wall":{"cut":{"no_fill":true}}}}));
    let d = plan(&s, 100000);
    for x in [2000.0, 4000.0] {
        assert_eq!(pixel(&d, P2(x, 70.0)), FLOOR_COLOR);
        for y in [-100.0, 100.0] {
            assert!(!d.pick_all(d.view.px(P2(x, y)), 1.0).contains(&100002), "wall bridges a gap at {x}, {y}");
        }
    }
    for id in [door, window] {
        let strokes = |d: &render::Drawing| owned(d, id).iter().filter(|p| matches!(p, Prim::Line { .. })).count();
        assert!(strokes(&before) >= 2);
        assert_eq!(lines(&before, id), lines(&d, id));
        assert!(owned(&d, id).iter().all(|p| matches!(p, Prim::Line { .. })));
    }
    assert!(
        owned(&d, door).iter().any(|p| match p {
            Prim::Line { pts, .. } if pts.len() == 2 => (d.view.mm(pts[0]).1 - d.view.mm(pts[1]).1).abs() > 300.0,
            _ => false,
        }),
        "the door leaf remains"
    );
    for x in [3400.0, 4600.0] {
        assert!(d.pick_all(d.view.px(P2(x, 40.0)), 2.0).contains(&window), "a void jamb at {x}");
    }
    if let Ok(path) = std::env::var("BIMCRAFT_VG_PLAN_PREVIEW") {
        std::fs::write(path, render::png(&d).unwrap()).unwrap();
    }
}

#[test]
fn no_fill_wall_face_void_keeps_floor_and_breaks_both_wall_edges() {
    use crate::render::Prim;
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points":[[0,0],[8000,0]],"height":3000}))["ids"][0].as_u64().unwrap();
    run(
        &mut s,
        "family",
        json!({"name":"Recess","category":"generic","types":{"A":{}},
            "options":{"work_plane_based":true,"always_vertical":false},
            "forms":[{"void":true,"profile":[[-300,-200],[300,-200],[300,200],[-300,200]],"from":-400,"to":10}]
        }),
    );
    let component =
        run(&mut s, "component", json!({"family":"Recess","at":[4000,100,1200],"host":{"face":{"element":wall,"face":"exterior"}}}))["id"]
            .as_u64()
            .unwrap();
    assert!(s.model.hosted_voids(wall).iter().any(|(id, _)| *id == component));
    coloured_floor(&mut s);
    let gap = P2(4000.0, 0.0);
    let before = plan(&s, 100000);
    assert_eq!(pixel(&before, gap), PAPER);
    run(&mut s, "graphics", json!({"categories":{"wall":{"cut":{"no_fill":true}}}}));
    let d = render::draw(&s.model, 100000, before.view);
    assert_eq!(pixel(&d, gap), FLOOR_COLOR, "the face-hosted void does not paint paper");
    for y in [-100.0, 100.0] {
        assert_eq!(pixel(&d, P2(4000.0, y)), FLOOR_COLOR, "no bridging outline at y={y}");
        assert!(!d.pick_all(d.view.px(P2(4000.0, y)), 1.0).contains(&wall), "wall bridges the void at y={y}");
        assert!(d.pick_all(d.view.px(P2(3000.0, y)), 1.0).contains(&wall), "wall edge survives outside the gap");
    }
    assert!(owned(&d, component).iter().all(|p| !matches!(p, Prim::Fill { color: PAPER, .. })));
    for x in [3700.0, 4300.0] {
        assert!(d.pick_all(d.view.px(P2(x, 0.0)), 2.0).contains(&component), "void jamb at x={x}");
    }
}

#[test]
fn no_fill_floor_projection_keeps_outline_and_section_cut() {
    use crate::render::Prim;
    let mut s = Session::new();
    let floor = run(&mut s, "floor", json!({"boundary":[[0,0],[6000,0],[6000,4000],[0,4000]]}))["id"].as_u64().unwrap();
    let section = run(&mut s, "section", json!({"start":[-1000,2000],"end":[7000,2000]}))["id"].as_u64().unwrap();
    let views = [100000, section];
    for view in views {
        run(
            &mut s,
            "graphics",
            json!({"view":view,"categories":{"floor":{
                "projection":{"foreground":{"pattern":"Horizontal","color":[220,0,0]},
                    "background":{"pattern":"Solid fill","color":[30,180,50]}},
                "cut":{"background":{"pattern":"Solid fill","color":[0,60,220]}}
            }}}),
        );
    }
    let before = plan(&s, 100000);
    let section_view = render::section_fit(&s.model, section, 1000, 800);
    let before_cut = render::section_png(&s.model, section, section_view).unwrap();
    let red_pixels = |d: &render::Drawing| {
        let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
        painted(&pm, |r, g, b| r > 120 && r > g && b < 80)
    };
    let outline = |d: &render::Drawing| {
        owned(d, floor)
            .into_iter()
            .filter_map(|p| match p {
                Prim::Line { pts, width, color, dash, closed: true } => Some((pts.clone(), *width, *color, dash.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let interior = P2(3000.0, 1000.0);
    assert!(red_pixels(&before) > 0, "the floor starts patterned");
    assert_eq!(pixel(&before, interior), FLOOR_COLOR);
    assert!(!outline(&before).is_empty());
    let cut = tiny_skia::Pixmap::decode_png(&before_cut).unwrap();
    assert!(painted(&cut, |r, g, b| r < 40 && g < 100 && b > 160) > 0, "the section shows the floor's cut paint");
    for view in views {
        run(&mut s, "graphics", json!({"view":view,"categories":{"floor":{"projection":{"no_fill":true}}}}));
    }
    let d = render::draw(&s.model, 100000, before.view);
    assert_eq!(red_pixels(&d), 0);
    assert_eq!(pixel(&d, interior), PAPER);
    assert_eq!(outline(&d), outline(&before));
    assert_eq!(render::section_png(&s.model, section, section_view).unwrap(), before_cut);
}
