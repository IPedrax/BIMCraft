//! A nested void cutting its host in the family document, including host forms drawn apart.
use super::family_box_select::selected;
use super::family_views::{click_family, editor, open, view};
use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::family::views::{Part, Side, Which};
use bimcraft_core::model::Element;

fn host_script(elevation: bool, ghost: bool) -> String {
    let mut slab = json!({"profile":[[0,0],[1000,0],[1000,1000],[0,1000]],"to":2000});
    if ghost {
        slab["visible"] = json!(0);
    }
    let mut hole = json!({"void":true, "profile":[[300,300],[700,300],[700,700],[300,700]],"from":-10,"to":2010});
    if elevation {
        hole = json!({"void":true, "profile":[[300,-10],[700,-10],[700,1010],[300,1010]],"from":700,"to":1300});
    }
    // The child's other solid and its symbol must remain on the child's own part when the host is drawn apart.
    let child = json!({"category":"generic","types":{"V":{}},"forms":[hole,
        {"profile":[[1250,100],[1400,100],[1400,250],[1250,250]],"to":300}],
        "symbols":[{"line":[[1100,400],[1400,400]]}]});
    let host = json!({"category":"generic","types":{"A":{}},"forms":[slab],
        "nested":[{"name":"Cutter","family":child,"cut_host":true}],"nested_instances":[{"family":"Cutter","type":"V"}]});
    format!("family {}", json!({"name":"Host", "definition":host}))
}

#[test]
fn nested_cut_host_3d_isolated_host_form_shows_its_hole_and_only_its_own_mesh() {
    let script = host_script(false, false);
    let mut h = app(&script);
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Host");
    h.run();
    view(&mut h, None);
    for _ in 0..4 {
        h.run();
    }
    let scene = editor(&h).scene3d.as_ref().expect("staged family 3D view");
    let part_pieces = |part| {
        let id = *scene.part.iter().find(|(_, shown)| **shown == part).expect("part of the scene").0;
        let Some(Element::Component(c)) = scene.model.elements.get(id) else { panic!("a staged component") };
        scene.model.component_local_pieces(c)
    };
    let host = part_pieces(Part::Form(0));
    assert_eq!(host.len(), 1, "the cutter's solid is drawn only as its nested part");
    let child = part_pieces(Part::Nested(0));
    assert_eq!(child.len(), 1, "the nested solid still appears on the child part");
    let volume = |p: &bimcraft_core::family::Piece| -> i64 {
        (p.tris
            .iter()
            .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
            .sum::<f64>()
            / 6.0)
            .round() as i64
    };
    assert_eq!(volume(&host[0]), 1_680_000_000);
    assert_eq!(volume(&child[0]), 6_750_000);
    if let Some(folder) = std::env::var_os("BIMCRAFT_N3_DUMP") {
        let dir = std::path::Path::new(&folder);
        std::fs::create_dir_all(dir).unwrap();
        for (name, profile) in [("bimcraft", crate::style::Profile::BimCraft), ("rev", crate::style::Profile::Rev)] {
            let mut h = harness(&script, 0.25, profile);
            h.set_size(vec2(1600.0, 1100.0));
            h.state_mut().edit_family("Host");
            h.run();
            view(&mut h, None);
            for (mode, theme, light_canvas) in
                [("light", egui::Theme::Light, false), ("dark", egui::Theme::Dark, false), ("mixed", egui::Theme::Dark, true)]
            {
                h.ctx.set_theme(theme);
                h.state_mut().light_canvas = light_canvas;
                h.run();
                h.run();
                h.render().unwrap().save(dir.join(format!("nested-cut-{name}-{mode}-3d.png"))).unwrap();
                cutter_menu(&mut h);
                assert!(h.query_by_label("Cut Host with Voids").is_some());
                h.render().unwrap().save(dir.join(format!("nested-cut-{name}-{mode}-menu.png"))).unwrap();
                h.key_press(egui::Key::Escape);
                h.run();
            }
        }
    }
}

#[test]
fn nested_cut_host_pick_passes_through_the_ordinary_and_overridden_plan_and_elevation() {
    for (which, elevation, hole, body) in [
        (Which::Plan, false, [500.0, 500.0, 0.0], [850.0, 500.0, 0.0]),
        (Which::Elevation(Side::Front), true, [500.0, 0.0, 1000.0], [850.0, 0.0, 1000.0]),
    ] {
        let (mut h, _) = open(&host_script(elevation, false), "Host");
        h.state_mut().select_by_face = true;
        view(&mut h, Some(which));
        for overridden in [false, true] {
            if overridden {
                let ed = h.state_mut().active_family_mut().unwrap();
                let g = ed.form_guid(0).unwrap();
                let mut graphics = ed.views.kept.graphics_of(Some(which));
                graphics.elements.insert(g, bimcraft_core::graphics::Override { halftone: true, ..Default::default() });
                ed.views.kept.set_graphics(Some(which), graphics);
                h.run();
                h.run();
            }
            click_family(&mut h, body);
            assert_eq!(selected(&h), vec![Picked::Form(0)], "solid projects beside the hole, override {overridden}");
            click_family(&mut h, hole);
            assert!(selected(&h).is_empty(), "the hole stays open, override {overridden}");
        }
    }
}

fn cutter_menu(h: &mut Harness<BimApp>) {
    h.get_by_role_and_label(Role::DisclosureTriangle, "Cutter").scroll_to_me();
    h.run();
    let at = h.get_by_role_and_label(Role::DisclosureTriangle, "Cutter").rect().center();
    right_click_at(h, at);
}

#[test]
fn nested_cut_host_switch_is_on_the_nested_family_browser_entry() {
    let (mut h, _) = open(&host_script(false, false), "Host");
    let child = editor(&h).nested[0].family.clone();
    let instances = editor(&h).nested_instances.clone();
    assert!(editor(&h).nested[0].cut_host);
    cutter_menu(&mut h);
    pick(&mut h, Role::CheckBox, "Cut Host with Voids");
    let now = editor(&h);
    assert!(!now.nested[0].cut_host);
    assert_eq!(now.nested[0].family, child, "only the wrapper belongs to this host");
    assert_eq!(now.nested_instances, instances);
}

#[test]
fn nested_cut_host_remains_visible_on_the_ghost_and_the_revealed_form() {
    use super::family_views::{around, darkest};
    let (mut ghost, pixels) = open(&host_script(false, true), "Host");
    view(&mut ghost, Some(Which::Plan));
    assert!(darkest(&around(&ghost, &pixels, [300.0, 500.0, 0.0], 2)) < 700, "the ghost retains the west edge of the nested cut");
    assert!(darkest(&around(&ghost, &pixels, [500.0, 300.0, 0.0], 2)) < 700, "the ghost retains its south edge");

    let which = Some(Which::Elevation(Side::Front));
    let (mut revealed, pixels) = open(&host_script(true, false), "Host");
    view(&mut revealed, which);
    let ed = revealed.state_mut().active_family_mut().unwrap();
    let host = ed.form_guid(0).unwrap();
    ed.views.kept.hide(which, &[host]);
    super::family_selection::command(&mut revealed, "Reveal Hidden Elements");
    let magenta = |c: &egui::Color32| c.r() > 180 && c.b() > 180 && u16::from(c.g()) + 60 < u16::from(c.r().min(c.b()));
    assert!(around(&revealed, &pixels, [300.0, 0.0, 1000.0], 2).iter().any(magenta), "the cut boundary shows in the host's reveal colour");
}

#[test]
fn nested_cut_host_survives_temporary_isolation_of_its_host_form() {
    use super::family_views::{around, darkest, select_form};
    let (mut h, pictures) = open(&host_script(false, false), "Host");
    view(&mut h, Some(Which::Plan));
    select_form(&mut h, 1);
    shortcut(&mut h, "HI");
    assert!(darkest(&around(&h, &pictures, [300.0, 500.0, 0.0], 2)) < 700, "the isolated host still draws its cut");
    h.state_mut().select_by_face = true;
    click_family(&mut h, [500.0, 500.0, 0.0]);
    assert!(selected(&h).is_empty());
    click_family(&mut h, [850.0, 500.0, 0.0]);
    assert_eq!(selected(&h), vec![Picked::Form(0)]);
}

#[test]
fn nested_cut_host_unpaintable_cut_face_keeps_the_components_whole_paint() {
    use bimcraft_core::family::FormFace;
    let mut h = app(&format!("{}\ncomponent {{\"family\":\"Host\",\"type\":\"A\",\"at\":[0,0]}}", host_script(false, false)));
    let model = &h.state().session.model;
    let id = model.elements.iter().find_map(|(id, e)| matches!(e, Element::Component(_)).then_some(*id)).unwrap();
    let f = &model.families["Host"];
    let face = bimcraft_core::paint::FaceAt {
        form: f.forms[0].guid,
        nested: vec![],
        face: FormFace::Cut {
            by: f.nested_instances[0].guid,
            face: Box::new(FormFace::Cut { by: f.nested[0].family.forms[0].guid, face: Box::new(FormFace::Edge(0)) }),
        },
    };
    let material = model.materials.keys().next().unwrap().clone();
    h.state_mut().session.execute("paint", &json!({"id":id, "face":"all", "material":material})).unwrap();
    let before = field(&h, id, "params");
    h.state_mut().paint_component_face(id, face, true);
    assert_eq!(field(&h, id, "params"), before);
}

#[test]
fn nested_cut_host_an_adaptive_child_stays_on_its_own_3d_part() {
    let mut adaptive = bimcraft_core::adaptive::Definition::default();
    let points = [[400., 400., 0.], [600., 400., 0.], [600., 600., 0.], [400., 600., 0.]].map(|p| adaptive.add_point(p));
    let line = adaptive.add_chain(&points, true).unwrap();
    adaptive.create_form(&[line], 100., false).unwrap();
    let cmd = host_script(false, false);
    let mut args: serde_json::Value = serde_json::from_str(cmd.strip_prefix("family ").unwrap()).unwrap();
    args["definition"]["nested"][0]["family"]["adaptive"] = json!(adaptive);
    let (mut h, _) = open(&format!("family {args}"), "Host");
    view(&mut h, None);
    h.run();
    let scene = editor(&h).scene3d.as_ref().expect("family 3D scene");
    let pieces = |part| {
        let (&id, _) = scene.part.iter().find(|(_, got)| **got == part).unwrap();
        let Some(Element::Component(c)) = scene.model.elements.get(id) else { panic!("staged component") };
        scene.model.component_local_pieces(c)
    };
    assert_eq!(pieces(Part::Nested(0)).len(), 2, "the nested part has its own conventional and adaptive solids");
    let host = pieces(Part::Form(0));
    assert_eq!(host.len(), 1, "the adaptive child's pieces belong only to the child");
    assert_eq!(host[0].tris.len(), 12, "even an adaptive child with a conventional void supplies no cutter");
}

#[test]
fn nested_cut_host_remove_paint_follows_the_selected_family_type_to_its_cut_face() {
    let host: serde_json::Value = serde_json::from_str(host_script(false, false).strip_prefix("family ").unwrap()).unwrap();
    let plain = json!({"category":"generic","types":{"A":{}}});
    let assembly = json!({"category":"generic","parameters":[{"name":"Panel","kind":"familytype","of":"generic",
        "value":{"family":"Plain","type":"A"}}], "types":{"Active":{"Panel":{"family":"Cut panel","type":"A"}}},
        "nested":[{"name":"Plain","family":plain},{"name":"Cut panel","family":host["definition"]}],
        "nested_instances":[{"family":"Plain","type":"A","label":"Panel"}]});
    let mut h = app(&format!(
        "family {}\ncomponent {}",
        json!({"name":"Assembly","definition":assembly}),
        json!({"family":"Assembly","type":"Active","at":[0,0]})
    ));
    let model = &h.state().session.model;
    let id = model.elements.iter().find_map(|(id, e)| matches!(e, Element::Component(_)).then_some(*id)).unwrap();
    let f = &model.families["Assembly"];
    let hit = model.component_face(id, [300., 500., 1000.], [1., 0., 0.]).expect("inside face of the opening");
    assert_eq!(hit.nested, [f.nested_instances[0].guid]);
    assert!(f.nested_family("Cut panel").unwrap().family.nested_cut_face(&hit.face));
    let outside = model.component_face(id, [0., 500., 1000.], [1., 0., 0.]).expect("ordinary outside face");
    let paint = json!({"id":id,"face":"all","material":model.materials.keys().next().unwrap()});
    h.state_mut().session.execute("paint", &paint).unwrap();
    let before = field(&h, id, "params");
    h.state_mut().paint_component_face(id, hit, true);
    assert_eq!(field(&h, id, "params"), before, "clicking a nested cutter's face preserves whole-component paint");
    h.state_mut().paint_component_face(id, outside, true);
    assert_ne!(field(&h, id, "params"), before, "Remove Paint on the ordinary face keeps its previous action");
}

#[test]
fn nested_cut_host_keeps_a_childs_locked_model_line_when_the_host_is_drawn_apart() {
    use bimcraft_core::family::CENTER_FRONT_BACK;
    let mut host: serde_json::Value = serde_json::from_str(host_script(false, false).strip_prefix("family ").unwrap()).unwrap();
    let child = &mut host["definition"]["nested"][0]["family"];
    let line = "6a7b8c9d-0e1f-4a2b-9c3d-4e5f60718293";
    child["model_lines"] = json!([{"guid":line,"start":[-200,-300,0],"end":[400,-300,0]}]);
    child["dimensions"] = json!([{"view":"plan","refs":[{"plane":CENTER_FRONT_BACK},{"model_line":line}],
        "at":[600,-150,0],"locked":[{"segment":0,"length":300}]}]);
    let (mut h, pictures) = open(&format!("family {host}"), "Host");
    view(&mut h, None);
    let scene = editor(&h).scene3d.as_ref().expect("a constrained child must build the host's 3D scene");
    let id = *scene.part.iter().find(|(_, part)| **part == Part::Form(0)).unwrap().0;
    let Some(Element::Component(c)) = scene.model.elements.get(id) else { panic!("the host form is staged") };
    let pieces = scene.model.component_local_pieces(c);
    assert_eq!(pieces.len(), 1, "the host still has its cut mesh");
    assert!(pieces[0].keys.iter().any(|k| matches!(k, bimcraft_core::family::FormFace::Cut { .. })));
    assert!(scene.model.component_model_lines(c, None, false).is_empty(), "the constrained child line is not drawn on the host");
    view(&mut h, Some(Which::Plan));
    super::family_views::select_form(&mut h, 1);
    shortcut(&mut h, "HI");
    assert!(
        super::family_views::darkest(&super::family_views::around(&h, &pictures, [300., 500., 0.], 2)) < 700,
        "the isolated plan shows the west side of the hole"
    );
}
