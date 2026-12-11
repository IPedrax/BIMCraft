//! The Start dialog's state and handlers with no window: the lists it opens on, New and the sample house through the engine, a file
//! opened or saved put first in the recent files, and a refusal kept for the dialog.

use super::*;
use crate::clip::Mode;
use bimcraft_core::geom::P2;
use bimcraft_core::model::Element;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rune-start-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

/// What is built in the project: its elements but the levels, which a new project has.
fn built(app: &App) -> usize {
    app.session.model.elements.iter().filter(|(_, e)| !matches!(e, bimcraft_core::model::Element::Level(_))).count()
}

#[test]
fn start_new_empties_the_project_and_the_sample_house_brings_it_back() {
    let mut app = App::sample();
    assert!(built(&app) > 0);
    app.open_start();
    assert!(app.dialogs.start.is_some() && app.dialogs.any());
    assert!(app.start_new(), "{:?}", app.dialogs.start.as_ref().map(|d| &d.error));
    assert_eq!((built(&app), app.dialogs.start.is_none()), (0, true), "a new project has nothing built and the dialog closes");
    app.open_start();
    assert!(app.start_sample());
    assert!(built(&app) > 0 && app.dialogs.start.is_none());
}

#[test]
fn a_file_saved_or_opened_is_put_first_in_the_recent_files_beside_the_settings() {
    let dir = folder("recent");
    let mut app = App::sample();
    app.prefs.path = Some(dir.join("settings.json"));
    let (a, b) = (dir.join("a.bimc"), dir.join("b.bimc"));
    assert!(app.save_as(a.clone()), "{:?}", app.message);
    assert!(app.save_as(b.clone()), "{:?}", app.message);
    app.open_start();
    let shown = app.dialogs.start.as_ref().map(|d| d.recent.clone()).unwrap_or_default();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[0].ends_with("b.bimc") && shown[1].ends_with("a.bimc"), "newest first: {shown:?}");
    // Opening the older one from the dialog puts it first again.
    assert!(app.start_open(&a), "{:?}", app.dialogs.start.as_ref().map(|d| &d.error));
    app.open_start();
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.recent.first().is_some_and(|p| p.ends_with("a.bimc"))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_will_not_open_is_said_in_the_dialog_and_the_project_stays() {
    let mut app = App::sample();
    let before = built(&app);
    app.open_start();
    assert!(!app.start_open(Path::new("/no/such/project.bimc")));
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.error.is_some()), "the dialog stays open with the reason");
    assert_eq!(built(&app), before);
}

#[test]
fn the_templates_the_settings_folder_keeps_are_listed() {
    let dir = folder("templates");
    let mut app = App::sample();
    app.prefs.path = Some(dir.join("settings.json"));
    recent::write(&recent::templates_file(&dir.join("settings.json")), &[PathBuf::from("/t/one.bimt")]).expect("a list");
    app.open_start();
    assert_eq!(app.dialogs.start.as_ref().map(|d| d.templates.clone()), Some(vec![PathBuf::from("/t/one.bimt")]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_template_is_added_to_the_list_and_taken_out_again_and_the_file_it_names_stays() {
    let dir = folder("add");
    let mut app = App::sample();
    app.prefs.path = Some(dir.join("settings.json"));
    let file = dir.join("house.bimt");
    std::fs::write(&file, "{}").expect("a file");
    app.open_start();
    assert!(app.start_add_template(&file), "{:?}", app.dialogs.start.as_ref().map(|d| &d.error));
    assert_eq!(app.dialogs.start.as_ref().map(|d| d.templates.len()), Some(1));
    // The list is the file's, so another start of the dialog reads it.
    app.open_start();
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.templates.first().is_some_and(|p| p.ends_with("house.bimt"))));
    assert!(!app.start_add_template(&dir.join("missing.bimt")), "a file that is not there is refused in the dialog");
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.error.is_some() && d.templates.len() == 1));
    assert!(app.start_remove_template(0));
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.templates.is_empty() && d.error.is_none()));
    assert!(file.is_file(), "taking a template out of the list leaves its file");
    assert!(app.start_remove_template(7), "an entry that is not there changes nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_paste_waiting_and_a_length_typed_do_not_outlive_the_project_they_were_begun_in() {
    let dir = folder("pending");
    let file = dir.join("house.bimc");
    assert!(App::sample().save_as(file.clone()));
    for name in ["the sample house", "New", "a recent file", "the topbar's Open"] {
        let mut app = App::sample();
        let wall = app.session.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).expect("a wall");
        app.select(vec![wall]);
        assert!(app.copy_selection(false));
        app.pasted_text(None, Mode::Manual);
        app.set_tool("wall");
        app.picked.push(P2(1.0, 1.0));
        assert!(app.type_text("40") && app.pasting.is_some(), "{name}: something is pending");
        let replaced = match name {
            "the sample house" => app.start_sample(),
            "New" => app.start_new(),
            "a recent file" => app.start_open(&file),
            _ => app.open_path(file.clone()),
        };
        assert!(replaced, "{name}: {:?}", app.message);
        assert!(app.pasting.is_none(), "{name}: the copy waiting for its click was the old project's");
        assert!(app.typed.is_empty(), "{name}: so were the digits");
        assert!(app.picked.is_empty() && app.selection.is_empty(), "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
