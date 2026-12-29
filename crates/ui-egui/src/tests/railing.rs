//! Railings in the desktop: Edit Railing (its parts, its fixed size) and the screenshots of it.

use super::*;
use bimcraft_core::model::{PostKind, PostStand};

/// Edit Railing for the project's plain railing type, "Railing - 1000mm", open over its Type Properties.
fn edit_railing(h: &mut Harness<BimApp>) {
    let name = "Railing - 1000mm".to_string();
    h.state_mut().open_railing_editor(&name);
    h.set_size(egui::vec2(1400.0, 900.0));
    h.run();
}

/// The window's rectangle, by its title.
fn window(h: &Harness<BimApp>) -> egui::Rect {
    h.get_by_label_contains("Edit Railing:").rect()
}

#[test]
fn edit_railing_adds_parts_beside_each_kind_and_keeps_its_size() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    let before = window(&h);
    // The older type opens as a top rail and balusters; a post added is picked, its parameters shown.
    assert!(h.query_by_label("Top Rail").is_some() && h.query_by_label("Baluster").is_some());
    press(&mut h, "+ Add Post");
    assert!(h.query_by_label("Line up with steps").is_some(), "a post's parameters");
    assert!(h.query_by_label("Space by").is_none(), "for balusters only");
    press(&mut h, "Baluster");
    assert!(h.query_by_label("Space by").is_some());
    press(&mut h, "+ Add Panel");
    assert!(h.query_by_label("Gap at the top").is_some(), "the panel's parameters");
    assert!(h.query_by_label("Gap at the posts").is_none(), "its sides are folded");
    press(&mut h, "Sides");
    assert!(h.query_by_label("Gap at the posts").is_some());
    press(&mut h, "Top Rail");
    assert!(h.query_by_label("Height of its top").is_some(), "a rail's parameters");
    assert_eq!(window(&h), before, "the window does not move or grow as parts are picked");
    press(&mut h, "OK");
    let t = h.state().session.model.types.railing.get("Railing - 1000mm").cloned().unwrap();
    assert_eq!((t.rails.len(), t.posts.len(), t.panel.is_some()), (1, 2, true));
}

#[test]
fn balusters_are_spaced_by_one_choice_that_shows_its_own_rows() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    press(&mut h, "Baluster");
    let choose = |h: &mut Harness<BimApp>, from: &str, to: &str| {
        h.get_all_by_role(Role::ComboBox).find(|c| c.value().as_deref() == Some(from)).unwrap().click_accesskit();
        h.run();
        press(h, to);
        h.run();
    };
    let shown = |h: &Harness<BimApp>| {
        ["Space between", "Placing", "Balusters per tread", "Space between on landings", "Pattern offset"]
            .map(|l| h.query_by_label(l).is_some())
    };
    assert_eq!(shown(&h), [true, true, false, false, false]);
    choose(&mut h, "Distance", "Number per tread");
    assert_eq!(shown(&h), [false, false, true, true, false]);
    press(&mut h, "Apply");
    let baluster = |h: &Harness<BimApp>| {
        let t = &h.state().session.model.types.railing["Railing - 1000mm"];
        let p = t.posts.iter().find(|p| p.name == "Baluster").unwrap();
        (p.per_tread, p.single)
    };
    assert_eq!(baluster(&h), (2, false));
    // One or the other, never both, which the engine refuses.
    choose(&mut h, "Number per tread", "One in each bay");
    assert_eq!(shown(&h), [false, true, false, false, true]);
    press(&mut h, "Apply");
    assert_eq!(baluster(&h), (0, true));
    choose(&mut h, "One in each bay", "Distance");
    press(&mut h, "Apply");
    assert_eq!(baluster(&h), (0, false));
}

/// + Post again adds a second post, named as any other; it is as the usual one is, at the start, and stands where it is ticked.
#[test]
fn a_second_kind_of_post_is_added_at_the_start_and_stands_where_it_is_ticked() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    press(&mut h, "+ Add Post");
    assert!(h.query_by_label("Stands at").is_none(), "the usual post stands everywhere");
    press(&mut h, "+ Add Post");
    assert!(h.query_by_label("Post 2").is_some() && h.query_by_label("Stands at").is_some());
    assert!(h.query_by_label("Most space between").is_none() && h.query_by_label("Line up with steps").is_none());
    // Its places are the first four boxes: the one it has stays, as it stands somewhere; another may be ticked.
    let tick = |h: &mut Harness<BimApp>, k: usize| {
        h.get_all_by_role(Role::CheckBox).filter(|c| c.accesskit_node().label().is_none()).nth(k).unwrap().click_accesskit();
        h.run();
    };
    tick(&mut h, 0);
    tick(&mut h, 2);
    press(&mut h, "Apply");
    let kinds = |h: &Harness<BimApp>| -> Vec<(String, Vec<PostStand>, f64)> {
        let posts = &h.state().session.model.types.railing["Railing - 1000mm"].posts;
        posts.iter().filter(|p| p.kind == PostKind::Post).map(|p| (p.name.clone(), p.stands.clone(), p.spacing)).collect()
    };
    let first = ("Post".to_string(), vec![], 1200.0);
    assert_eq!(kinds(&h), [first.clone(), ("Post 2".to_string(), vec![PostStand::Start, PostStand::Landings], 0.0)]);
    // The next ones take what is left, until nothing is.
    press(&mut h, "+ Add Post");
    press(&mut h, "Duplicate");
    press(&mut h, "+ Add Post");
    press(&mut h, "Apply");
    let all = kinds(&h);
    assert_eq!(all.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Post", "Post 2", "Post 3", "Post 4"]);
}

/// The drawings are made once and kept: a frame that changes nothing, or a part picked, makes none again; a part changed does.
#[test]
fn edit_railings_drawings_are_kept_until_the_type_being_made_changes() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    let made = |h: &Harness<BimApp>| h.state().railing_editor.as_ref().unwrap().drawings_made();
    h.run_steps(5);
    assert_eq!(made(&h), 1);
    press(&mut h, "Baluster");
    h.run_steps(3);
    assert_eq!(made(&h), 1, "picking a part draws the kept shapes");
    press(&mut h, "+ Add Panel");
    h.run_steps(3);
    assert_eq!(made(&h), 2, "a panel added is drawn at once");
}

/// A usual post's own family at the start is listed as a post standing there, since added posts say the same.
#[test]
fn a_start_newel_of_the_usual_post_is_listed_as_a_post_standing_at_the_start() {
    use bimcraft_core::model::PostStand;
    use serde_json::json;
    let mut h = app(BOX);
    {
        let s = &mut h.state_mut().session;
        let square = json!([[-45, -45], [45, -45], [45, 45], [-45, 45]]);
        s.execute(
            "family",
            &json!({"name": "Newel", "category": "baluster", "parameters": [{"name": "Height", "value": 900}],
                "types": {"Std": {}}, "forms": [{"profile": square, "from": 0, "to": "Height"}]}),
        )
        .unwrap();
        let of = json!({"family": "Newel", "type": "Std"});
        s.execute(
            "type",
            &json!({"category": "railing", "name": "Railing - 1000mm",
                "rails": [{"name": "Top Rail", "width": 50, "depth": 50, "height": 1000}],
                "posts": [{"name": "Post", "kind": "post", "width": 60, "depth": 60, "spacing": 1200, "start_family": of}]}),
        )
        .unwrap();
    }
    edit_railing(&mut h);
    let posts = h.state().railing_editor.as_ref().unwrap().post_names();
    assert!(posts.contains(&("Start Newel".to_string(), vec![PostStand::Start])), "{posts:?}");
    assert!(h.query_by_label("Start Newel").is_some(), "its row in the list");
    // Opened and saved, the type is the one it was: what was changed by hand on a first post goes by the post's name.
    let before = h.state().session.model.types.railing["Railing - 1000mm"].clone();
    press(&mut h, "OK");
    h.run_steps(3);
    assert!(h.state().railing_editor.is_none(), "OK closed the window");
    assert_eq!(h.state().session.model.types.railing["Railing - 1000mm"], before);
}

/// A click on a part in a drawing picks it and shows its parameters.
#[test]
fn a_click_on_a_part_in_edit_railings_drawing_picks_it() {
    use bimcraft_core::railings::Which;
    let mut h = app(BOX);
    edit_railing(&mut h);
    assert_eq!(h.state().railing_editor.as_ref().unwrap().picked(), Some(Which::Rail(0)));
    let at = h.state().railing_editor.as_ref().unwrap().spot(Which::Post(0)).expect("the baluster is drawn on the level floor");
    click_at(&mut h, at);
    assert_eq!(h.state().railing_editor.as_ref().unwrap().picked(), Some(Which::Post(0)));
    assert!(h.query_by_label("Space by").is_some(), "the baluster's parameters");
}

/// The cut across shows the whole height until Detail is picked from its label, which the settings keep.
#[test]
fn edit_railings_section_is_full_until_detail_is_picked_and_the_choice_is_kept() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    assert!(!h.state().railing_section_detail);
    h.get_by_label_contains("SECTION · Full").click();
    h.run();
    press(&mut h, "Detail");
    h.run();
    assert!(h.state().railing_section_detail);
    assert!(h.query_by_label_contains("SECTION · Detail").is_some());
}

/// What Edit Railing looks like: `BIMCRAFT_RAILING_DUMP=<folder>` writes it with a rail, a post and a baluster picked, in
/// the three looks.
#[test]
fn edit_railing_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_RAILING_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (dark, look) in [(false, "light"), (true, "dark")] {
        let mut h = app(BOX);
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        edit_railing(&mut h);
        press(&mut h, "+ Add Post");
        press(&mut h, "+ Add Post");
        for (pick, name) in [("Top Rail", "rail"), ("Post", "post"), ("Post 2", "post-2"), ("Baluster", "baluster")] {
            press(&mut h, pick);
            h.run_steps(6);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("railing-{name}-{look}.png"))).unwrap();
        }
    }
}

/// A project with the box and an L-shaped profile family "Shoe" (type `Std`), its top on its origin.
fn with_shoe() -> String {
    let pts = [[-20, -60], [40, -60], [40, -40], [0, -40], [0, 0], [-20, 0]];
    let lines: Vec<String> = (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            format!("{{\"start\": [{}, {}], \"end\": [{}, {}]}}", a[0], a[1], b[0], b[1])
        })
        .collect();
    format!(
        "{BOX}\nfamily {{\"name\": \"Shoe\", \"category\": \"profile\", \"types\": {{\"Std\": {{}}}}, \"profile\": [{}]}}",
        lines.join(", ")
    )
}

#[test]
fn edit_railing_shapes_a_rail_by_a_profile_family() {
    let mut h = app(&with_shoe());
    edit_railing(&mut h);
    press(&mut h, "Top Rail");
    assert!(h.query_by_label("Diameter").is_some() || h.query_by_label("Width").is_some(), "its own shape first");
    assert!(h.query_by_label("Height of its top").is_some());
    // One list of shapes, the rail's first drop-down: Rectangle, Circle, then each profile family's types.
    let shapes = |h: &mut Harness<BimApp>, reads: &str| {
        h.get_all_by_role(Role::ComboBox)
            .filter(|n| n.value().as_deref() == Some(reads))
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap_or_else(|| panic!("the Shape drop-down, reading {reads}"))
            .click_accesskit();
        h.run();
    };
    let own = if h.query_by_label("Diameter").is_some() { "Circle" } else { "Rectangle" };
    let other = if own == "Circle" { "Rectangle" } else { "Circle" };
    shapes(&mut h, own);
    press(&mut h, "Shoe : Std");
    assert!(h.query_by_label("Width").is_none() && h.query_by_label("Diameter").is_none(), "the profile takes the shape's place");
    // The height is its origin's now, not its top's.
    assert!(h.query_by_label("Height of its origin").is_some() && h.query_by_label("Height of its top").is_none());
    // The other plain shape, and the profile again.
    shapes(&mut h, "Shoe : Std");
    press(&mut h, other);
    assert_eq!(h.query_by_label("Diameter").is_some(), other == "Circle");
    assert!(h.query_by_label("Height of its top").is_some());
    shapes(&mut h, other);
    press(&mut h, "Shoe : Std");
    press(&mut h, "OK");
    let t = h.state().session.model.types.railing.get("Railing - 1000mm").cloned().unwrap();
    let p = t.rails[0].profile.clone().expect("the rail's profile");
    assert_eq!((p.family.as_str(), p.type_name.as_str()), ("Shoe", "Std"));
}

/// Edit Railing with the top rail shaped by a profile: `BIMCRAFT_RAILING_DUMP=<folder>` writes it in light and dark.
#[test]
fn edit_railing_profile_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_RAILING_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (dark, look) in [(false, "light"), (true, "dark")] {
        let mut h = app(&with_shoe());
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        h.state_mut()
            .session
            .execute(
                "type",
                &serde_json::json!({"category": "railing", "name": "Railing - 1000mm",
                    "rails": [{"name": "Top Rail", "profile": {"family": "Shoe", "type": "Std"}, "height": 1000}],
                    "posts": [{"name": "Baluster", "kind": "baluster", "width": 20, "spacing": 120, "top": "Top Rail"}]}),
            )
            .unwrap();
        edit_railing(&mut h);
        press(&mut h, "Top Rail");
        h.run_steps(6);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("railing-profile-{look}.png"))).unwrap();
    }
}

#[test]
fn a_railing_selected_offers_edit_path_and_edit_hosts() {
    let mut h = app(&format!("{BOX}\nstair {{\"start\": [2000, 1000], \"angle\": 90}}\nrailing {{\"path\": [[1000, 500], [1000, 5500]]}}"));
    let (stair, railing) = {
        let m = &h.state().session.model;
        let find = |c: &str| m.elements.iter().find(|(_, e)| e.category() == c).map(|(id, _)| *id).unwrap();
        (find("stair"), find("railing"))
    };
    h.state_mut().selection = vec![railing];
    h.state_mut().raise_context();
    h.run();
    // Edit Path: its line, redrawn as lines, and Finish keeps it.
    press(&mut h, "Edit Path");
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.lines.len()), Some(1));
    h.state_mut().finish_sketch();
    h.run();
    assert!(h.state().sketch.is_none() && h.state().selection == vec![railing]);
    // Edit Hosts: a click on the stair adds it.
    press(&mut h, "Edit Hosts");
    assert!(h.state_mut().railing_host_pick_up(&[stair]));
    let Some(Element::Railing(rl)) = h.state().session.model.elements.get(railing) else { panic!() };
    assert_eq!(rl.hosts.len(), 1);
    press(&mut h, "Finish");
    assert!(h.state().railing_hosts.is_none());
}

#[test]
fn tab_picks_a_part_of_the_selected_railing_and_delete_leaves_it_out_of_the_pattern() {
    let script = format!(
        "{BOX}\n{}\n{}",
        r#"type {"category": "railing", "name": "P", "rails": [{"name": "Top", "width": 50, "height": 1000}], "posts": [{"name": "Post", "width": 50, "spacing": 1000}]}"#,
        r#"railing {"path": [[1000, 500], [4000, 500]], "type": "P"}"#
    );
    let mut h = app(&script);
    let railing = h.state().session.model.elements.iter().find(|(_, e)| e.category() == "railing").map(|(id, _)| *id).unwrap();
    h.state_mut().selection = vec![railing];
    h.run();
    // Tab over the railing's start: its first post, then the rail over it, then the whole railing again.
    let list = {
        let m = &h.state().session.model;
        let Some(Element::Railing(rl)) = m.elements.get(railing) else { panic!() };
        bimcraft_core::railings::parts_near(m, rl, P2(1000.0, 500.0), 30.0)
    };
    assert_eq!(list.first().map(|p| p.kind), Some(bimcraft_core::model::RailingPartKind::Post), "{list:?}");
    assert!(h.state_mut().railing_tab(railing, &list));
    h.run();
    assert!(h.query_by_label("Post: Post 1").is_some(), "the post's own Properties");
    assert!(h.query_by_label("Delete from Pattern").is_some());
    // Delete from Pattern: the post left out, the railing kept and still selected.
    press(&mut h, "Delete from Pattern");
    let m = &h.state().session.model;
    let Some(Element::Railing(rl)) = m.elements.get(railing) else { panic!("the railing stays") };
    assert!(rl.parts.iter().any(|e| e.excluded && e.at.index == 0));
    assert_eq!(
        bimcraft_core::railings::parts(m, rl).iter().filter(|p| p.at.kind == bimcraft_core::model::RailingPartKind::Post).count(),
        3
    );
    // With the railing alone selected, its deleted parts can be put back.
    h.run();
    press(&mut h, "Put Back Deleted Parts (1)");
    let Some(Element::Railing(rl)) = h.state().session.model.elements.get(railing) else { panic!() };
    assert!(rl.parts.is_empty());
}

#[test]
fn undo_in_edit_path_takes_back_the_last_change_to_the_path_not_the_model() {
    let mut h = app(&format!("{BOX}\nrailing {{\"path\": [[1000, 500], [1000, 5500]]}}"));
    let railing = ids(&h, "railing")[0];
    h.state_mut().selection = vec![railing];
    h.state_mut().raise_context();
    h.run();
    let steps = h.state().session.history().len();
    press(&mut h, "Edit Path");
    let lines = |h: &Harness<BimApp>| h.state().sketch.as_ref().map(|sk| sk.lines.len());
    assert_eq!(lines(&h), Some(1));
    // A line on from its end.
    click(&mut h, P2(1000.0, 5500.0));
    click(&mut h, P2(3000.0, 5500.0));
    key(&mut h, Key::Escape);
    assert_eq!(lines(&h), Some(2));
    // Ctrl+Z takes the line back.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(lines(&h), Some(1));
    // Again, and Undo on the toolbar: the sketch's, never the model's behind it.
    click(&mut h, P2(1000.0, 5500.0));
    click(&mut h, P2(3000.0, 5500.0));
    key(&mut h, Key::Escape);
    assert_eq!(lines(&h), Some(2));
    press(&mut h, "Undo");
    assert_eq!(lines(&h), Some(1), "the toolbar's Undo takes back the line");
    assert_eq!(h.state().session.history().len(), steps, "and the model is as it was");
    assert!(h.state().sketch.is_some(), "still editing the path");
}

/// Edit Hosts' Finish starts the Options Bar in the Tools palette's layout.
#[test]
fn edit_hosts_has_finish_at_the_options_bars_start_in_the_tools_layout() {
    let mut h = bimcraft(&format!("{BOX}\nrailing {{\"path\": [[1000, 500], [1000, 5500]]}}"));
    let railing = ids(&h, "railing")[0];
    h.state_mut().railing_hosts = Some(crate::railingtype::HostEdit { railing, pick: None });
    h.run();
    let f = h.get_by_label("Finish Hosts").rect();
    assert!(f.left() >= h.state().view_rect.left(), "{f:?}");
    press(&mut h, "Finish Hosts");
    assert!(h.state().railing_hosts.is_none());
    assert_eq!(h.state().selection, vec![railing]);
}

#[test]
fn edit_railing_shapes_a_baluster_by_a_family() {
    let mut h = app(BOX);
    // A new family of the category starts as a turned baluster a railing can use.
    let family = crate::editor::FamilyEditor::blank(bimcraft_core::family::Category::Baluster);
    let mut json = serde_json::to_value(family.family().unwrap()).unwrap();
    json["name"] = serde_json::json!("Spindle");
    h.state_mut().session.execute("family", &json).unwrap();
    edit_railing(&mut h);
    press(&mut h, "Baluster");
    assert!(h.query_by_label("Width (across)").is_some());
    h.get_all_by_role(Role::ComboBox).find(|c| c.value().as_deref() == Some("Rectangle")).unwrap().click_accesskit();
    h.run();
    assert!(h.query_by_label("Circle").is_some(), "the plain shapes stay in the list");
    press(&mut h, "Spindle : Standard");
    assert!(h.query_by_label("Width (across)").is_none(), "its family sizes it");
    if let Ok(folder) = std::env::var("BIMCRAFT_RAILING_DUMP") {
        std::fs::create_dir_all(&folder).unwrap();
        h.run_steps(6);
        h.render().unwrap().save(std::path::Path::new(&folder).join("railing-family.png")).unwrap();
    }
    press(&mut h, "OK");
    let t = h.state().session.model.types.railing.get("Railing - 1000mm").cloned().unwrap();
    assert_eq!(t.posts[0].family.as_ref().map(|f| (f.family.as_str(), f.type_name.as_str())), Some(("Spindle", "Standard")));
}

#[test]
fn a_post_is_added_from_the_right_click_menu_and_moved_in_properties() {
    let script = format!(
        "{BOX}\n{}\n{}",
        r#"type {"category": "railing", "name": "P", "rails": [{"name": "Top", "width": 50, "height": 1000}], "posts": [{"name": "Post", "width": 50, "spacing": 1000}]}"#,
        r#"railing {"path": [[1000, 500], [4000, 500]], "type": "P"}"#
    );
    let mut h = app(&script);
    let railing = ids(&h, "railing")[0];
    let posts = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let Some(Element::Railing(rl)) = m.elements.get(railing) else { panic!() };
        bimcraft_core::railings::parts(m, rl).iter().filter(|p| p.at.kind == bimcraft_core::model::RailingPartKind::Post).count()
    };
    assert_eq!(posts(&h), 4);
    let offered =
        |h: &Harness<BimApp>| h.state().context_items().iter().flatten().any(|i| i.action == crate::context::Action::AddRailingPost);
    h.state_mut().selection = vec![railing];
    h.run();
    assert!(!offered(&h), "only where the railing was right clicked");
    let model = h.state().session.model.clone();
    h.state_mut().right_click_railing(&model, |_| Some(P2(2500.0, 520.0)));
    assert!(offered(&h));
    h.state_mut().act(crate::context::Action::AddRailingPost);
    h.run();
    assert_eq!(posts(&h), 5);
    assert!(h.query_by_label("Moved along the railing").is_some(), "the new post is the one picked");
    press(&mut h, "Delete from Pattern");
    assert_eq!(posts(&h), 4);
}

#[test]
fn a_rail_is_made_a_handrail_on_brackets_that_runs_on_past_its_stair() {
    let mut h = app(BOX);
    edit_railing(&mut h);
    press(&mut h, "Top Rail");
    let choose = |h: &mut Harness<BimApp>, from: &str, to: &str| {
        h.get_all_by_role(Role::ComboBox).find(|c| c.value().as_deref() == Some(from)).unwrap().click_accesskit();
        h.run();
        press(h, to);
        h.run();
    };
    let rail = |h: &Harness<BimApp>| h.state().session.model.types.railing["Railing - 1000mm"].rails[0].clone();
    // The less common settings are folded, each a row that opens.
    assert!(h.query_by_label("Used as").is_none() && h.query_by_label("At the stair's ends").is_none());
    press(&mut h, "Purpose");
    press(&mut h, "Past the Stair");
    choose(&mut h, "Neither", "Handrail");
    assert!(h.query_by_label("Bracket spacing").is_none(), "its bracket's rows once it has one");
    choose(&mut h, "No brackets", "Brackets off a wall");
    assert!(h.query_by_label("Wall to rail center").is_some());
    choose(&mut h, "Stops with the stair", "Runs on, then into the wall");
    press(&mut h, "Apply");
    let r = rail(&h);
    assert_eq!(r.role, bimcraft_core::model::RailRole::Handrail);
    let run = r.run_on.unwrap();
    assert_eq!(run, bimcraft_core::railings::run_on_code(&h.state().session.model, bimcraft_core::model::RailEnd::Wall));
    assert!(run.top > 0.0);
    // Its wall taken away, it runs on and ends in the air: the window never holds what the engine refuses.
    choose(&mut h, "Brackets off a wall", "No brackets");
    press(&mut h, "Apply");
    assert_eq!(rail(&h).run_on.unwrap().ends, bimcraft_core::model::RailEnd::Open);
}

#[test]
fn check_guards_lists_an_open_edge_and_a_click_goes_to_it() {
    let mut h = app(BOX);
    let ring = json!([[20000, 0], [24000, 0], [24000, 4000], [20000, 4000]]);
    h.state_mut().run("floor", json!({"level": "Level 2", "boundary": ring}));
    let floor = *ids(&h, "floor").last().unwrap();
    press(&mut h, "Manage");
    press_in_panel(&mut h, "Inquiry", "Check Guards");
    h.run();
    let rows: Vec<_> = h.get_all_by_label_contains("Level 2 · 4000 mm edge").map(|n| n.rect()).collect();
    assert_eq!(rows.len(), 4, "its four sides");
    h.get_all_by_label_contains("Level 2 · 4000 mm edge").next().unwrap().click();
    h.run();
    assert_eq!(h.state().selection, vec![floor]);
    let level = h.state().session.model.levels().iter().find(|(_, l)| l.name == "Level 2").unwrap().0;
    assert!(h.state().sheet == crate::Sheet::Plan(level));
    // The edge itself is lit, whole and clear of the window.
    let edge = h.state().guard_edge().expect("the edge picked is lit");
    let window = h.get_by_label_contains("Include Roof Edges").rect();
    for end in edge {
        let at = h.state().screen(end);
        assert!(h.state().canvas.rect.contains(at) && at.x < window.left(), "{at:?} beside {window:?}");
    }
    // A railing outside the rules is told in the project's units, without the engine's words.
    h.state_mut().run("units", json!({"length": "ft-in"}));
    let low = json!({"category": "railing", "name": "Low", "rails": [{"name": "Top", "width": 50, "height": 500}],
        "posts": [{"name": "Bar", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top"}]});
    h.state_mut().run("type", low);
    h.state_mut().run("railing", json!({"path": [[0, 9000], [3000, 9000]], "type": "Low"}));
    h.run();
    h.get_by_label("Low, Level 1: Guard height 1'-7 11/16\", at least 2'-11 7/16\"");
    h.state_mut().selection.clear();
    assert!(h.state().guard_edge().is_none(), "with the floor let go of, so is its edge");
    // A railing round it, and nothing is left to say of it.
    let round = json!([[20000, 0], [24000, 0], [24000, 4000], [20000, 4000], [20000, 0]]);
    h.state_mut().run("railing", json!({"level": "Level 2", "path": round}));
    h.run();
    assert!(h.query_by_label_contains(" edge ·").is_none());
    // Esc puts a tool down, then closes the window; Find (Ctrl+K) opens it again.
    h.state_mut().set_tool(crate::Tool::Railing(Vec::new()));
    key(&mut h, Key::Escape);
    assert!(h.state().guard_check.is_some() && h.state().tool == crate::Tool::Modify);
    key(&mut h, Key::Escape);
    assert!(h.state().guard_check.is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("check guards".to_string()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().guard_check.is_some());
}

/// In a 3D view, whatever is nearer the camera or further than what it turns about: Tab and a right click find each post.
#[test]
fn in_3d_tab_and_a_right_click_find_every_post_near_and_far() {
    let script = [
        r#"type {"category": "railing", "name": "P", "rails": [{"name": "Top", "width": 50, "height": 1000}], "posts": [{"name": "Post", "width": 80, "spacing": 1000}]}"#,
        r#"railing {"path": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "type": "P"}"#,
    ];
    let mut h = app(&script.join("\n"));
    press(&mut h, "Default 3D View");
    let railing = ids(&h, "railing")[0];
    for (x, y) in [(1000.0, 0.0), (4000.0, 2000.0), (2000.0, 4000.0), (1000.0, 4000.0)] {
        h.state_mut().selection = vec![railing];
        h.state_mut().railing_part = None;
        h.run();
        let at = h.state().screen3([x, y, 500.0]);
        h.hover_at(at);
        h.run();
        h.key_press(Key::Tab);
        h.run();
        let part = h.state().railing_part.clone().map(|(_, p)| p);
        let m = &h.state().session.model;
        let Some(Element::Railing(rl)) = m.elements.get(railing) else { panic!() };
        let near = bimcraft_core::railings::parts_near(m, rl, P2(x, y), 1.0);
        assert_eq!(part.as_ref(), near.first(), "the post at {x}, {y}");
        h.state_mut().railing_part = None;
        right_click_at(&mut h, at);
        assert!(h.state().railing_post_at.is_some_and(|(_, p)| p.dist(P2(x, y)) < 60.0), "{:?} at {x}, {y}", h.state().railing_post_at);
        key(&mut h, Key::Escape);
    }
}

#[test]
fn the_railing_types_lead_on_to_the_librarys() {
    let mut h = app(&format!("{BOX}\nrailing {{\"path\": [[1000, 500], [4000, 500]]}}"));
    let railing = ids(&h, "railing")[0];
    h.state_mut().selection = vec![railing];
    h.run();
    press(&mut h, "Type Selector");
    press(&mut h, "More Types…");
    h.run_steps(4);
    assert!(h.query_all_by_label_contains("Guard with Handrail - Pickets").next().is_some());
}

#[test]
fn a_railing_says_its_stair_by_name_and_sets_each_landing_in_a_group() {
    let mut h = app_wide_tall(BOX);
    let stair = json!({"start": [1500, 1000], "angle": 90, "width": 1000, "landings": [{"at": 6, "turn": 180}]});
    let stair = h.state_mut().run("stair", stair).unwrap()["id"].clone();
    h.state_mut().run("modify", json!({"id": stair, "params": {"Mark": "2"}}));
    h.state_mut().run("railing", json!({"host": stair}));
    let railing = ids(&h, "railing")[0];
    h.state_mut().selection = vec![railing];
    h.run();
    assert!(h.query_by_label("Stair 2").is_some(), "its host by its mark");
    h.get_by_label("Fittings");
    h.get_all_by_role(Role::ComboBox).rfind(|c| c.value().as_deref() == Some("By type")).unwrap().click_accesskit();
    h.run();
    press(&mut h, "Mitered");
    let own = |h: &Harness<BimApp>| match h.state().session.model.elements.get(railing) {
        Some(bimcraft_core::model::Element::Railing(r)) => r.junctions.first().and_then(|j| j.fitting),
        _ => None,
    };
    assert_eq!(own(&h), Some(bimcraft_core::model::Fitting::Mitred));
    assert!(h.query_by_label("Starting Newel Stands On").is_some());
    let ramp = h.state_mut().run("ramp", json!({"start": [9000, 0], "end": [9000, 100], "height": 600})).unwrap()["id"].clone();
    h.state_mut().run("railing", json!({"host": ramp}));
    let on_ramp = *ids(&h, "railing").last().unwrap();
    h.state_mut().selection = vec![on_ramp];
    h.run();
    for stairs in ["Starting Newel Stands On", "Newel Drop Below Landings", "Closes the Top Floor's Opening"] {
        assert!(h.query_by_label(stairs).is_none(), "{stairs} is of a stair's");
    }
    h.state_mut().selection = vec![railing];
    h.run();
    press(&mut h, "Landings");
    assert!(h.query_by_label("Fittings").is_none(), "folded away");
}

#[test]
fn check_guards_names_a_stair_by_its_mark_and_folds_its_parts() {
    let mut h = app(BOX);
    let stair = h.state_mut().run("stair", json!({"start": [1000, 1500], "end": [4500, 1500], "width": 1000}));
    let id = stair.unwrap()["id"].as_u64().unwrap();
    press(&mut h, "Manage");
    press_in_panel(&mut h, "Inquiry", "Check Guards");
    h.run();
    assert!(h.query_all_by_label_contains(", Level 1: no ").next().is_some(), "with no mark, its type and level");
    h.state_mut().run("modify", json!({"id": id, "params": {"Mark": "2"}}));
    h.run();
    assert!(h.query_all_by_label_contains("Stair 2: no ").next().is_some());
    h.get_by_label_contains("Stairs and ramps (").click();
    h.run();
    assert!(h.query_all_by_label_contains("Stair 2: no ").next().is_none(), "folded away");
}

/// Screenshots of Check Guards, light and dark: `SHOTS=<folder> … check_guards_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn check_guards_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = app(BOX);
        h.set_size(egui::vec2(1500.0, 850.0));
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        let s = h.state_mut();
        s.run("building_code", json!({"set": "ibc"}));
        s.run("units", json!({"length": "ft-in"}));
        let ring = json!([[20000, 0], [29000, 0], [29000, 7000], [20000, 7000]]);
        let well = json!([[23000, 2500], [26000, 2500], [26000, 4500], [23000, 4500]]);
        s.run("floor", json!({"level": "Level 2", "boundary": ring, "openings": [well]}));
        s.run("wall", json!({"level": "Level 2", "points": [[20000, 0], [20000, 7000]], "height": 2700}));
        s.run("wall", json!({"level": "Level 2", "points": [[20000, 0], [29000, 0]], "height": 600}));
        s.run("railing", json!({"level": "Level 2", "path": [[23000, 2500], [26000, 2500], [26000, 4500]]}));
        s.run("stair", json!({"start": [33480, 6000], "end": [29000, 6000], "width": 1200}));
        press(&mut h, "Manage");
        press_in_panel(&mut h, "Inquiry", "Check Guards");
        h.run_steps(4);
        h.get_all_by_label_contains(" drop").nth(1).unwrap().click();
        h.run_steps(4);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("check-guards-{look}.png"))).unwrap();
    }
}

/// Screenshots of what railings ask on the Options Bar, in Properties and in Edit Railing, in both layouts, light and dark:
/// `SHOTS=<folder> … railing_controls_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn railing_controls_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (layout, make) in [("ribbon", app as fn(&str) -> Harness<'static, BimApp>), ("tools", bimcraft)] {
        for (look, dark) in [("light", false), ("dark", true)] {
            let shot = |h: &mut Harness<BimApp>, name: &str| {
                h.run_steps(6);
                let file = format!("{name}-{layout}-{look}.png");
                h.render().unwrap().save(std::path::Path::new(&folder).join(file)).unwrap();
            };
            let mut h = make(BOX);
            h.set_size(egui::vec2(1400.0, 1300.0));
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            h.state_mut().run("units", json!({"length": "ft-in"}));
            let landings = json!([{"at": 6, "turn": 180}]);
            let stair = json!({"start": [1500, 1000], "angle": 90, "width": 1000, "landings": landings});
            let stair = h.state_mut().run("stair", stair).unwrap()["id"].clone();
            h.state_mut().run("railing", json!({"host": stair}));
            let railing = ids(&h, "railing")[0];
            h.state_mut().selection = vec![railing];
            h.run();
            shot(&mut h, "properties");
            h.get_by_label("Closes the Top Floor's Opening").scroll_to_me();
            shot(&mut h, "properties-close");
            h.state_mut().selection.clear();
            h.state_mut().set_tool(crate::Tool::Railing(Vec::new()));
            shot(&mut h, "options");
            h.state_mut().set_tool(crate::Tool::Modify);
            edit_railing(&mut h);
            press(&mut h, "Top Rail");
            press(&mut h, "Purpose");
            press(&mut h, "Past the Stair");
            for (from, to) in
                [("Neither", "Handrail"), ("No brackets", "Brackets off a wall"), ("Stops with the stair", "Runs on, then into the wall")]
            {
                h.get_all_by_role(Role::ComboBox).find(|c| c.value().as_deref() == Some(from)).unwrap().click_accesskit();
                h.run();
                press(&mut h, to);
            }
            h.get_all_by_label("Posts").last().unwrap().click();
            h.run();
            h.get_by_label("At the stair's ends").scroll_to_me();
            shot(&mut h, "edit-rail");
            h.get_by_label("Cap diameter").scroll_to_me();
            shot(&mut h, "edit-purpose");
            press(&mut h, "+ Add Panel");
            h.get_all_by_role(Role::CheckBox).next_back().unwrap().click_accesskit();
            h.run();
            h.get_by_label("Wire spacing up").scroll_to_me();
            shot(&mut h, "edit-mesh");
        }
    }
}

/// The new Edit Railing in light and dark, drawn on the processor, for a look (not a check):
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui edit_railing_window_shots -- --ignored`. A guard with pickets and a
/// handrail on brackets that runs on; then a glass panel; then the window on a small screen.
#[test]
#[ignore = "someone has to look"]
fn edit_railing_window_shots() {
    use bimcraft_core::model::{AtPosts, Bracket, BracketTo, PanelPart, PartShape, PostPart, RailEnd, RailPart, RailRole};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (dark, look) in [(false, "light"), (true, "dark")] {
        let mut h = super::software::drawn(BOX, crate::style::Profile::Rev, dark, false);
        h.set_size(egui::vec2(1400.0, 1000.0));
        h.state_mut().run("units", json!({"length": "ft-in"}));
        let run_on = bimcraft_core::railings::run_on_code(&h.state().session.model, RailEnd::Open);
        let rails = vec![
            RailPart { name: "Top Rail".into(), width: 64.0, depth: 38.0, height: 1067.0, ..RailPart::default() },
            RailPart {
                name: "Handrail".into(),
                shape: PartShape::Circle,
                width: 38.0,
                depth: 38.0,
                height: 864.0,
                offset: 76.0,
                role: RailRole::Handrail,
                at_posts: AtPosts::Beside,
                bracket: Some(Bracket { to: BracketTo::Post, ..Bracket::default() }),
                run_on: Some(run_on),
                ..RailPart::default()
            },
        ];
        let top = Some("Top Rail".to_string());
        let posts = vec![
            PostPart {
                name: "Post".into(),
                kind: PostKind::Post,
                width: 38.0,
                depth: 38.0,
                spacing: 1219.0,
                top: top.clone(),
                ..PostPart::default()
            },
            PostPart {
                name: "Picket".into(),
                kind: PostKind::Baluster,
                width: 19.0,
                depth: 19.0,
                spacing: 110.0,
                top: top.clone(),
                ..PostPart::default()
            },
        ];
        let set = |h: &mut Harness<BimApp>, posts: &[PostPart], panel: Option<PanelPart>| {
            let p = json!({"category": "railing", "name": "Railing - 1000mm", "rails": rails, "posts": posts, "panel": panel});
            h.state_mut().session.execute("type", &p).unwrap();
        };
        let shot = |h: &mut Harness<BimApp>, name: &str| {
            h.run_steps(6);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        };
        set(&mut h, &posts, None);
        h.state_mut().open_railing_editor("Railing - 1000mm");
        h.run();
        press(&mut h, "Handrail");
        press(&mut h, "Past the Stair");
        shot(&mut h, "handrail");
        press(&mut h, "Picket");
        h.state_mut().railing_section_detail = true;
        shot(&mut h, "picket-detail");
        h.set_size(egui::vec2(1280.0, 720.0));
        shot(&mut h, "small-screen");
        h.set_size(egui::vec2(1400.0, 1000.0));
        h.state_mut().railing_editor = None;
        let glass = PanelPart { thickness: 12.7, bottom: 100.0, top: top.clone(), top_gap: 50.0, side_gap: 25.0, ..PanelPart::default() };
        set(&mut h, &posts[..1], Some(glass));
        h.state_mut().railing_section_detail = false;
        h.state_mut().open_railing_editor("Railing - 1000mm");
        h.run();
        press(&mut h, "Panel");
        shot(&mut h, "panel");
    }
}
