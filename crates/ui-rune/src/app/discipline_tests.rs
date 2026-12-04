//! The discipline dialogs through the app, with no window: opening, the boxes typed in, a press, and the dialog closing.

use bimcraft_core::model::Element;

use crate::app::App;
use crate::discipline::{Cell, Kind};

/// The place of the box named `name` on the open dialog.
fn edit_named(app: &App, name: &str) -> usize {
    let open = app.dialogs.discipline.as_ref().expect("a dialog open");
    let mut cells = open.dialog.sections().into_iter().flat_map(|s| s.rows).flatten();
    cells
        .find_map(|c| if let Cell::Field { edit, name: n, .. } = c { (n == name).then_some(edit) } else { None })
        .expect("a box with that name")
}

#[test]
fn a_dialog_that_cannot_open_says_why_in_the_status_bar_and_one_that_opens_is_a_dialog_open() {
    let mut app = App::sample();
    assert!(!app.open_discipline(Kind::Reinforce), "nothing selected to reinforce");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Select")) && !app.dialogs.any(), "{:?}", app.message);
    assert!(app.open_discipline(Kind::Materials));
    assert!(app.dialogs.any() && app.dialogs.discipline.is_some());
    assert!(!app.discipline_press("close", 0), "Close closes it");
    assert!(app.dialogs.discipline.is_none() && !app.dialogs.any());
}

#[test]
fn what_is_typed_in_a_box_is_read_by_the_dialog_and_a_press_runs_the_command() {
    let mut app = App::sample();
    let level = app.level.expect("a level");
    let made = app.session.execute("beam", &serde_json::json!({"points": [[-30000.0, -30000.0], [-26000.0, -30000.0]], "level": level}));
    assert!(made.is_ok(), "{made:?}");
    let beam = app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Beam(_))).map(|(id, _)| *id).max().expect("a beam");
    app.select(vec![beam]);
    assert!(app.open_discipline(Kind::Reinforce), "{:?}", app.message);
    for (name, text) in [
        ("Bottom bars: Count", "2"),
        ("Bottom bars: Diameter", "16"),
        ("Top bars: Count", "2"),
        ("Top bars: Diameter", "12.5"),
        ("Stirrups: Diameter", "8"),
        ("Stirrups: Spacing", "200"),
        ("Cover", "25"),
    ] {
        let i = edit_named(&app, name);
        app.dialogs.discipline_edit(i).text = text.to_string();
    }
    let rebars = |app: &App| app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Rebar(_))).count();
    assert_eq!(rebars(&app), 0);
    assert!(
        !app.discipline_press("ok", 0),
        "OK closes it once the bars are made: {:?}",
        app.dialogs.discipline.as_ref().and_then(|o| o.dialog.error().map(String::from))
    );
    assert!(rebars(&app) > 0 && app.dialogs.discipline.is_none());
    assert!(app.undo(), "the bars are one undo step");
    assert_eq!(rebars(&app), 0);
}

#[test]
fn find_lists_the_dialogs_and_a_row_opens_one() {
    let hits = crate::finder::find("steel list", &[]);
    assert!(hits.iter().any(|h| h.found == crate::finder::Found::Discipline(Kind::SteelList)), "{hits:?}");
    let mut app = App::sample();
    app.toggle_find();
    app.dialogs.find_edit().text = "cut plan".to_string();
    app.pick_found(0);
    assert!(
        app.dialogs.find.is_none() && app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.tab() == 2),
        "Find closed and the Cut Plan is open"
    );
}

/// A dialog that opens the generic form of `wall` when it is ticked, pressed or chosen from, as one that hands over to a command does.
struct Opener(bool);

impl crate::discipline::Discipline for Opener {
    fn title(&self) -> String {
        "Opener".to_string()
    }

    fn sections(&self) -> Vec<crate::discipline::Section> {
        Vec::new()
    }

    fn edit(&self, _i: usize) -> Option<&rune::TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut rune::TextEdit> {
        None
    }

    fn tick(&mut self, host: &mut dyn crate::discipline::Host) -> bool {
        host.open_form("wall");
        true
    }

    fn choose(&mut self, _pick: usize, _option: usize, host: &mut dyn crate::discipline::Host) {
        host.open_form("wall");
    }

    fn press(&mut self, _action: &str, _arg: usize, host: &mut dyn crate::discipline::Host) -> crate::discipline::Outcome {
        host.open_form("wall");
        // Whether it says to keep or close, the form it opened is the one that stays.
        if self.0 { crate::discipline::Outcome::Keep } else { crate::discipline::Outcome::Close }
    }

    fn foot(&self) -> Vec<crate::discipline::Foot> {
        Vec::new()
    }
}

#[test]
fn a_dialog_that_opens_another_while_it_works_does_not_come_back_over_it() {
    let put = |app: &mut App, keep: bool| {
        app.dialogs.clear();
        app.dialogs.discipline = Some(super::Open { dialog: Box::new(Opener(keep)), open: None });
    };
    let only_the_form = |app: &App| app.dialogs.form.is_some() && app.dialogs.discipline.is_none();

    let mut app = App::sample();
    put(&mut app, true);
    assert!(app.discipline_tick());
    assert!(only_the_form(&app), "a tick that opened a form leaves the form");

    put(&mut app, true);
    app.discipline_choose(0, 0);
    assert!(only_the_form(&app), "a choice that opened one too");

    put(&mut app, true);
    assert!(!app.discipline_press("go", 0), "a press that kept the dialog and opened a form: the dialog is not open");
    assert!(only_the_form(&app));

    put(&mut app, true);
    // `saved` answers Keep by default and opens nothing: the dialog is back.
    assert!(app.discipline_saved("go", std::path::PathBuf::new()));
    assert!(app.dialogs.discipline.is_some() && app.dialogs.form.is_none());
}

/// A dialog whose press replaces the project with a new one, as a command of its own may, and keeps itself open.
struct Replacer;

impl crate::discipline::Discipline for Replacer {
    fn title(&self) -> String {
        "Replacer".to_string()
    }

    fn sections(&self) -> Vec<crate::discipline::Section> {
        Vec::new()
    }

    fn edit(&self, _i: usize) -> Option<&rune::TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut rune::TextEdit> {
        None
    }

    fn press(&mut self, _action: &str, _arg: usize, host: &mut dyn crate::discipline::Host) -> crate::discipline::Outcome {
        let _ = host.execute("new", &serde_json::json!({}));
        crate::discipline::Outcome::Keep
    }

    fn foot(&self) -> Vec<crate::discipline::Foot> {
        Vec::new()
    }
}

fn beam(app: &mut App) -> u64 {
    let level = app.level.expect("a level");
    let made = app.session.execute("beam", &serde_json::json!({"points": [[-30000.0, -30000.0], [-26000.0, -30000.0]], "level": level}));
    assert!(made.is_ok(), "{made:?}");
    app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Beam(_))).map(|(id, _)| *id).max().expect("a beam")
}

#[test]
fn a_dialog_does_not_outlive_the_project_it_was_opened_on() {
    // Ids begin again at the same number in every project, so a dialog left open would act on another project's element.
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-stale-{}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let file = dir.join("house.bimc");
    assert!(App::sample().save_as(file.clone()));
    let mut app = App::sample();
    let id = beam(&mut app);
    app.select(vec![id]);
    assert!(app.open_discipline(Kind::Reinforce), "{:?}", app.message);
    assert!(app.open_path(file), "{:?}", app.message);
    assert!(app.dialogs.discipline.is_none(), "Open closed the dialog about the old project's beam");

    // A dialog whose own command replaces the project is not put back over the new one either.
    app.dialogs.discipline = Some(super::Open { dialog: Box::new(Replacer), open: None });
    assert!(!app.discipline_press("go", 0), "it asked to be kept, and the project it was about is gone");
    assert!(app.dialogs.discipline.is_none());
    // And the next dialog opened is kept as one is.
    assert!(app.open_discipline(Kind::Materials));
    app.discipline_press("calculate", 0);
    assert!(app.dialogs.discipline.is_some(), "the stale mark of the last project does not drop a dialog opened after it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dialog_over_elements_that_something_else_changed_says_why_and_changes_nothing() {
    // What the Assistant's tools and a plugin do on the session while a dialog is open: the beam it arms goes away under it.
    let mut app = App::sample();
    let id = beam(&mut app);
    app.select(vec![id]);
    assert!(app.open_discipline(Kind::Reinforce), "{:?}", app.message);
    let gone = app.session.execute("delete", &serde_json::json!({"ids": [id]}));
    assert!(gone.is_ok(), "{gone:?}");
    let (elements, steps) = (app.session.model.elements.len(), app.session.history().len());
    assert!(app.discipline_press("ok", 0), "a refusal keeps the dialog open");
    let said = app.dialogs.discipline.as_ref().and_then(|o| o.dialog.error().map(str::to_string));
    assert!(said.is_some(), "the core's words are in the dialog");
    assert_eq!((app.session.model.elements.len(), app.session.history().len()), (elements, steps), "nothing was made or recorded");
}
