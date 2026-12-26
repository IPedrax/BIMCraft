//! Insert > Asset Manager on this project, driven as a user drives it: each kind, where an asset is used, and a .bima out and in.

use super::*;

/// The category at the left called `label`, whatever its count.
fn category(h: &mut Harness<BimApp>, label: &str) {
    let start = format!("{label} ");
    let find = |h: &Harness<BimApp>, act: &dyn Fn(egui_kittest::Node<'_>)| {
        act(h.get_by(|n| n.label().is_some_and(|l| l.strip_prefix(&start).is_some_and(|c| c.parse::<usize>().is_ok()))));
    };
    // Down the list, as a user scrolls to it.
    find(h, &|n| n.scroll_to_me());
    h.run();
    find(h, &|n| n.click());
    h.run();
}

/// The window open on this project, at `label`.
fn open(h: &mut Harness<BimApp>, label: &str) {
    let ctx = h.ctx.clone();
    h.state_mut().open_asset_manager(&ctx);
    h.run();
    category(h, label);
}

#[test]
fn the_asset_manager_lists_what_the_project_draws_with_and_where_it_is_used() {
    let mut h = app(&format!("{BOX}\nline_style {{\"name\": \"Site\", \"pen\": 3}}"));
    let line =
        h.state_mut().run("detail_line", json!({"view": "Level 1", "points": [[0, 0], [1000, 0]], "style": "Site"})).unwrap()["id"].clone();
    press(&mut h, "Insert");
    press(&mut h, "Asset Manager");
    assert!(h.state().asset_manager.is_some());
    category(&mut h, "Line Styles");
    // The line style's row, not the ribbon's Site tab of the same name.
    h.get_all_by_label("Site").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("Used by").is_some());
    assert!(h.query_by_label_contains(&line.to_string()).is_some(), "the detail line drawn in it, by its id");
    // Import's choice for duplicates is under it, as it says.
    let import = h.get_by_label("Import…").rect();
    let choice = h.get_by_label("When importing duplicates:").rect();
    assert!(choice.top() >= import.bottom() - 1.0, "{import:?} {choice:?}");
    press(&mut h, "Close");
    assert!(h.state().asset_manager.is_none());
}

#[test]
fn assets_go_out_to_a_bima_and_come_into_another_project() {
    let path = std::env::temp_dir().join(format!("bimcraft-ui-assets-{}.bima", std::process::id()));
    let mut a = app("material {\"name\": \"Oak\", \"color\": \"#a0522d\"}");
    open(&mut a, "Materials");
    let mut d = a.state_mut().asset_manager.take().unwrap();
    d.chosen.insert(("material".into(), "Oak".into()));
    let chosen = crate::asset_manager::AssetManager::assets_of(&d.chosen);
    assert_eq!(chosen, json!({"materials": ["Oak"]}));
    assert!(a.state_mut().export_assets_to(&path, chosen), "{}", a.state().status.text);
    let mut b = app("");
    assert!(b.state_mut().import_assets_from(&path, "skip"), "{}", b.state().status.text);
    assert_eq!(b.state().session.model.materials["Oak"].color, [0xa0, 0x52, 0x2d]);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn hovering_the_asset_managers_rows_leaves_it_where_it_stands() {
    let mut h = app(&format!("{BOX}\nmaterial {{\"name\": \"Oak\", \"color\": \"#a0522d\"}}"));
    open(&mut h, "Materials");
    let rect = |h: &Harness<BimApp>| h.ctx.memory(|m| m.area_rect(egui::Id::unique("asset-manager"))).expect("the window");
    let first = rect(&h);
    let names: Vec<String> = h.state().asset_manager.as_ref().unwrap().rows().take(6).map(|i| i.name.clone()).collect();
    for _ in 0..3 {
        for name in &names {
            h.get_all_by_label(name).next().unwrap().hover();
            h.run();
            // Picked, it shows where it's used beside the list; the window stays as it was.
            h.get_all_by_label(name).next().unwrap().click();
            h.run();
            let now = rect(&h);
            assert!(
                (now.top() - first.top()).abs() < 0.5 && (now.height() - first.height()).abs() < 0.5,
                "{name}: {first:?} became {now:?}"
            );
        }
    }
}

#[test]
fn delete_takes_an_unused_asset_out_and_says_why_a_used_one_stays() {
    let mut h = app("material {\"name\": \"Spare\", \"color\": \"#00ff00\"}\nline_style {\"name\": \"Site\", \"pen\": 3}");
    let line = h.state_mut().run("detail_line", json!({"view": "Level 1", "points": [[0, 0], [1000, 0]], "style": "Site"}));
    assert!(line.is_some());
    open(&mut h, "Materials");
    // Down the list, as a user scrolls to it.
    h.get_by_label("Spare").scroll_to_me();
    h.run();
    h.get_by_label("Spare").click();
    h.run();
    press(&mut h, "Delete 1");
    assert!(!h.state().session.model.materials.contains_key("Spare"));
    category(&mut h, "Line Styles");
    h.get_all_by_label("Site").last().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_label("Site").last().unwrap().click();
    h.run();
    press(&mut h, "Delete 1");
    assert!(h.state().session.model.line_styles.contains_key("Site"));
    assert!(h.query_by_label_contains("take it off them first").is_some(), "said in the window");
}

#[test]
fn a_long_name_leaves_the_asset_manager_its_width() {
    let long = "A material named at such length that no window could ever hope to show the whole of it on one line";
    let mut h = app(&format!("material {{\"name\": \"{long}\", \"color\": \"#a0522d\"}}"));
    open(&mut h, "Materials");
    let w = h.ctx.memory(|m| m.area_rect(egui::Id::unique("asset-manager"))).unwrap().width();
    // Its 900 and the Studio frame's padding, a long name adding nothing.
    assert!(w < 960.0, "{w} wide");
}

#[test]
fn the_projects_types_and_families_say_where_they_are_used_and_stay_out_of_export() {
    let mut h = app(BOX);
    open(&mut h, "Walls");
    let d = h.state().asset_manager.as_ref().unwrap();
    let at = d.uses.iter().position(|u| u["category"] == "wall" && u["uses"].as_u64().unwrap() > 0).expect("a wall type in use");
    let name = d.items[at].name.clone();
    h.get_all_by_label(&name).next().unwrap().click();
    h.run();
    assert!(h.query_by_label("Used by").is_some() && h.query_all_by_label_contains("wall 1").next().is_some());
    // Neither ticked nor deleted.
    assert!(h.query_by_label(&format!("Choose {name}")).is_none());
    press(&mut h, "Delete 0");
    assert!(h.state().session.model.types.wall.contains_key(&name));
}

#[test]
fn the_materials_window_leads_to_it() {
    let mut h = app("");
    press(&mut h, "Manage");
    press(&mut h, "Materials");
    press(&mut h, "Asset Manager…");
    assert!(h.state().materials_dialog.is_none());
    assert_eq!(h.state().asset_manager.as_ref().unwrap().category, "material");
}

#[test]
fn find_opens_it_by_either_name() {
    let mut h = app("");
    for name in ["asset manager", "starter library"] {
        let found = h.state().find_matches(name);
        let [(label, _, crate::find::Found::Action(id))] = &found[..] else { panic!("{name}: {found:?}") };
        assert_eq!(label, "Asset Manager");
        let ctx = h.ctx.clone();
        assert!(h.state_mut().execute_action(&ctx, id));
        assert!(h.state_mut().asset_manager.take().is_some());
    }
}
