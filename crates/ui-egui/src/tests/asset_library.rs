//! The Asset Manager on a library, driven as a user drives it: from Insert, Load Family and Select Title Block, on BIMCraft's own
//! library and on a file.

use bimcraft_core::starters::Have;

use super::*;
use crate::asset_manager::{Back, Source};

fn open(h: &mut Harness<BimApp>) {
    press(h, "Insert");
    press(h, "Asset Manager");
    assert_eq!(h.state().asset_manager.as_ref().unwrap().source, Source::Project, "this project at first");
    show(h, Source::Own);
}

/// `source` picked in the window's list.
fn show(h: &mut Harness<BimApp>, source: Source) {
    let ctx = h.ctx.clone();
    let mut d = h.state_mut().asset_manager.take().unwrap();
    h.state_mut().show_source(&ctx, &mut d, source);
    h.state_mut().asset_manager = Some(d);
    h.run();
}

/// Frames until the library is read and every picture of the rows shown is drawn.
fn settle(h: &mut Harness<BimApp>) {
    for _ in 0..2000 {
        h.step();
        if h.state().asset_manager.as_ref().is_none_or(|d| d.settled()) {
            h.run();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the pictures never came");
}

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

/// A project of the user's with a bench in it, saved.
fn library(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = Session::new();
    for (id, p) in [
        ("material", json!({"name": "Teak", "color": "#8b5a2b"})),
        (
            "family",
            json!({"name": "Garden Bench", "category": "furniture", "parameters": [],
                "types": {"Long": {}, "Short": {}},
                "forms": [{"profile": [[0, 0], [1200, 0], [1200, 400], [0, 400]], "from": 0, "to": 450, "material": "Teak"}]}),
        ),
    ] {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    let path = dir.join("Our Library.bimc");
    s.execute("save", &json!({"path": path})).unwrap();
    path
}

#[test]
fn what_an_emptied_project_lacks_comes_back_in_one_step() {
    let mut h = app("");
    // A project with none of its ceiling types, as one from before them.
    let had: Vec<String> = h.state().session.model.types.ceiling.keys().cloned().collect();
    assert!(!had.is_empty());
    let mut m = (*h.state().session.model).clone();
    m.types.ceiling.clear();
    m.sync_library();
    h.state_mut().session.reset(m, None);
    h.run();
    open(&mut h);
    category(&mut h, "Ceilings");
    settle(&mut h);
    assert!(h.query_by_label("0 chosen").is_none(), "nothing is said of a choice until there is one");
    for name in &had {
        press(&mut h, name);
    }
    assert_eq!(h.state().asset_manager.as_ref().unwrap().chosen.len(), had.len());
    assert!(h.query_by_label(&format!("{} chosen", had.len())).is_some());
    press(&mut h, "Add to Project");
    assert_eq!(h.state().session.model.types.ceiling.keys().cloned().collect::<Vec<_>>(), had);
    assert!(h.state().status.text.starts_with("Added "), "{}", h.state().status.text);
    // It stays open, with nothing chosen, and says they are in the project now.
    let d = h.state().asset_manager.as_ref().unwrap();
    assert!(d.chosen.is_empty() && d.rows().all(|i| i.have == Have::Same));
    // What is in the project can't be chosen again.
    press(&mut h, &had[0]);
    assert!(h.state().asset_manager.as_ref().unwrap().chosen.is_empty());
    press(&mut h, "Close");
    assert!(h.state().asset_manager.is_none());
    assert!(h.state_mut().run("undo", json!({})).is_some(), "{}", h.state().status.text);
    assert!(h.state().session.model.types.ceiling.is_empty(), "one step");
}

#[test]
fn a_file_of_the_users_is_a_library_searched_pictured_and_kept_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = library(dir.path());
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, "{}").unwrap();
    let mut h = app("");
    h.state_mut().use_settings(settings.clone());
    open(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().add_library_file(&ctx, path.clone());
    settle(&mut h);
    category(&mut h, "Furniture");
    settle(&mut h);
    // Searched for, in every category.
    h.state_mut().asset_manager.as_mut().unwrap().search = "teak".into();
    settle(&mut h);
    let names: Vec<String> = h.state().asset_manager.as_ref().unwrap().rows().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["Teak"]);
    h.state_mut().asset_manager.as_mut().unwrap().search = "short".into();
    settle(&mut h);
    // A double click brings one in, with its material.
    let at = h.get_by_label("Garden Bench").rect().center();
    double_click_at(&mut h, at);
    let m = &h.state().session.model;
    assert!(m.families.contains_key("Garden Bench") && m.materials.contains_key("Teak"));
    assert_eq!(h.state().status.text, "Added Garden Bench to the project");
    assert!(h.state().session.ready.is_none());
    press(&mut h, "Close");
    // The next start has it, and a tool that opens the library opens on it.
    let mut next = app("");
    next.state_mut().use_settings(settings);
    assert_eq!(next.state().library_files, [path]);
    let ctx = next.ctx.clone();
    next.state_mut().open_library(&ctx, None, Back::Stay);
    settle(&mut next);
    let d = next.state().asset_manager.as_ref().unwrap();
    assert!(d.items.iter().any(|i| i.name == "Garden Bench"));
    // Taken off the list, the file stays, and BIMCraft's own is shown.
    press(&mut next, "Source");
    press(&mut next, "Remove from List");
    settle(&mut next);
    assert!(next.state().library_files.is_empty() && dir.path().join("Our Library.bimc").exists());
    assert!(!next.state().asset_manager.as_ref().unwrap().items.iter().any(|i| i.name == "Garden Bench"));
}

#[test]
fn a_file_that_cant_be_read_is_said_in_the_window() {
    let mut h = app("");
    open(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().add_library_file(&ctx, "/nowhere/library.bimc".into());
    settle(&mut h);
    assert!(h.state().asset_manager.as_ref().unwrap().error.is_some());
    assert!(h.query_by_label_contains("/nowhere/library.bimc").is_some());
}

#[test]
fn a_different_one_of_the_same_name_comes_in_beside_the_projects() {
    let dir = tempfile::tempdir().unwrap();
    let path = library(dir.path());
    let mut h = app("material {\"name\": \"Teak\", \"color\": \"#000000\"}");
    open(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().add_library_file(&ctx, path);
    settle(&mut h);
    // The bench uses the project's own Teak, not the library's, and the window says it.
    h.state_mut().asset_manager.as_mut().unwrap().search = "bench".into();
    settle(&mut h);
    press(&mut h, "Garden Bench");
    press(&mut h, "Add to Project");
    let said = "Garden Bench uses this project's Teak, which differs from the library's.";
    assert_eq!(h.state().asset_manager.as_ref().unwrap().note.as_deref(), Some(said));
    assert!(h.query_by_label(said).is_some());
    h.state_mut().asset_manager.as_mut().unwrap().search = "teak".into();
    settle(&mut h);
    press(&mut h, "Teak");
    press(&mut h, "Add to Project");
    let m = &h.state().session.model;
    assert_eq!((m.materials["Teak"].color, m.materials["Teak 2"].color), ([0; 3], [0x8b, 0x5a, 0x2b]));
    assert_eq!(h.state().status.text, "Added Teak 2 to the project");
    // Its row says so, and it isn't brought in a second time.
    settle(&mut h);
    press(&mut h, "Teak");
    assert!(h.state().asset_manager.as_ref().unwrap().chosen.is_empty());
    // Taken out of the project, it is offered again. (Its details name it too: the row is the first.)
    h.state_mut().run("undo", json!({}));
    settle(&mut h);
    h.get_all_by_label("Teak").next().unwrap().click();
    h.run();
    assert_eq!(h.state().asset_manager.as_ref().unwrap().chosen.len(), 1);
}

#[test]
fn a_search_counts_its_hits_by_category_and_a_click_on_one_keeps_it() {
    let mut h = app("");
    open(&mut h);
    settle(&mut h);
    h.state_mut().asset_manager.as_mut().unwrap().search = "wardrobe".into();
    settle(&mut h);
    assert!(h.query_by_label("Casework 1").is_some() && h.query_by_label("Beams 0").is_some());
    category(&mut h, "Casework");
    let d = h.state().asset_manager.as_ref().unwrap();
    assert_eq!((d.search.as_str(), d.rows().count()), ("wardrobe", 1));
}

#[test]
fn select_title_block_takes_what_was_added_and_comes_back() {
    let mut h = app("");
    h.state_mut().open_select_title_block(None);
    h.run();
    press(&mut h, "Asset Manager…");
    settle(&mut h);
    assert!(h.state().select_title_block.is_none());
    let d = h.state().asset_manager.as_ref().unwrap();
    assert_eq!(d.category, "title_block");
    let name = d.rows().next().unwrap().name.clone();
    press(&mut h, &name);
    press(&mut h, "Add to Project");
    assert!(h.state().asset_manager.is_none());
    let picked = h.state().select_title_block.as_ref().unwrap().picked.clone().unwrap();
    assert!(matches!(&picked, crate::select_title_block::Pick::TitleBlock(c) if c.starts_with(&format!("{name}: "))), "{picked:?}");
    press(&mut h, "OK");
    assert!(h.state().session.model.families.contains_key(&name));
}

#[test]
fn placing_a_component_takes_the_family_added() {
    let dir = tempfile::tempdir().unwrap();
    let path = library(dir.path());
    let mut h = app("");
    let ctx = h.ctx.clone();
    h.state_mut().open_library(&ctx, Some("furniture"), Back::Component);
    h.state_mut().add_library_file(&ctx, path);
    settle(&mut h);
    press(&mut h, "Garden Bench");
    press(&mut h, "Add to Project");
    assert!(h.state().asset_manager.is_none());
    assert_eq!(h.state().component, Some(("Garden Bench".to_string(), "Long".to_string())));
}

#[test]
fn nothing_is_listed_or_drawn_again_while_nothing_changes() {
    let mut h = app("");
    open(&mut h);
    settle(&mut h);
    let first = h.state().asset_manager.as_ref().unwrap().items.as_ptr();
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(h.state().asset_manager.as_ref().unwrap().items.as_ptr(), first, "the list is kept between frames");
    assert!(h.state().asset_manager.as_ref().unwrap().settled());
}

#[test]
fn the_picked_entry_says_what_comes_in_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = library(dir.path());
    let mut h = app("");
    open(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().add_library_file(&ctx, path.clone());
    settle(&mut h);
    category(&mut h, "Furniture");
    settle(&mut h);
    press(&mut h, "Garden Bench");
    assert!(h.query_by_label("Also adds").is_some() && h.query_by_label("Teak").is_some());
    // With a Teak of the project's own that differs, that one is used, and it says so before anything is added.
    let mut h = app("material {\"name\": \"Teak\", \"color\": \"#000000\"}");
    open(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().add_library_file(&ctx, path);
    settle(&mut h);
    category(&mut h, "Furniture");
    settle(&mut h);
    press(&mut h, "Garden Bench");
    assert!(h.query_by_label("Also adds").is_none());
    assert!(h.query_by_label("Uses this project's Teak, which differs from the library's.").is_some());
}

#[test]
fn it_opens_again_on_the_source_shown_last() {
    let mut h = app("");
    open(&mut h);
    settle(&mut h);
    press(&mut h, "Close");
    press(&mut h, "Asset Manager");
    assert_eq!(h.state().asset_manager.as_ref().unwrap().source, Source::Own);
}
