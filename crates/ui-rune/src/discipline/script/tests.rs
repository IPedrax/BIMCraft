//! Run Script, with no window: a script tried and run through the session, and refused as the core refuses it.

use serde_json::json;

use super::*;
use crate::app::App;

fn type_in(d: &mut Script, text: &str) {
    if let Some(e) = d.edit_mut(0) {
        *e = TextEdit::new(text);
    }
}

#[test]
fn a_single_warning_is_said_and_none_is_not() {
    let said = |n: usize| tf("The project would then have {} warnings.", &[&n.to_string()]);
    let one = summary(&json!({"made": [], "changed": [], "removed": [], "warnings": ["a wall overlaps another"]}));
    assert!(one.contains(&said(1)), "{one}");
    let none = summary(&json!({"made": [], "changed": [], "removed": [], "warnings": []}));
    assert!(!none.contains(&said(0)), "{none}");
    let more = summary(&json!({"made": [1, 2], "changed": [3], "removed": [], "other_changes": true}));
    assert!(more.contains("make 2") && more.contains("change 1") && more.contains("settings or library"), "{more}");
}

#[test]
fn a_script_with_no_command_in_it_cannot_be_tried_or_run() {
    let mut d = Script::open();
    assert!(d.foot().iter().filter(|f| f.action != "close").all(|f| !f.on), "an empty script");
    type_in(&mut d, "# only a comment\n\n   ");
    assert!(d.foot().iter().filter(|f| f.action != "close").all(|f| !f.on));
    type_in(&mut d, "# a comment\nlevel {\"name\": \"Attic\", \"elevation\": 9000}");
    assert!(d.foot().iter().all(|f| f.on));
}

#[test]
fn try_changes_nothing_and_says_what_run_would_do_and_run_does_it_as_one_undo_step() {
    let mut app = App::sample();
    let levels = |app: &App| app.session.model.levels().len();
    let before = levels(&app);
    let mut d = Script::open();
    type_in(&mut d, "level {\"name\": \"Attic\", \"elevation\": 9000}\nlevel {\"name\": \"Loft\", \"elevation\": 12000}");
    assert_eq!(d.press("try", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_none(), "{:?}", d.error());
    assert_eq!(d.notes().len(), 1, "what it would do is said");
    assert_eq!(levels(&app), before, "Try changes nothing");
    type_in(&mut d, "level {\"name\": \"Attic\", \"elevation\": 9000}");
    assert!(d.notes().is_empty(), "what Try said is for the script it tried, not another");
    assert_eq!(d.press("run", 0, &mut app), Outcome::Close, "{:?}", d.error());
    assert_eq!(levels(&app), before + 1);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Ran 1 lines")), "{:?}", app.message);
    assert!(app.undo() && levels(&app) == before, "one undo step");
}

#[test]
fn a_script_the_core_refuses_changes_nothing_and_says_why_inside_the_dialog() {
    let mut app = App::sample();
    let before = (app.session.model.levels().len(), app.session.model.elements.len());
    let mut d = Script::open();
    type_in(&mut d, "level {\"name\": \"Attic\", \"elevation\": 9000}\nnot_a_command {}");
    assert_eq!(d.press("run", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some(), "the core's words");
    assert_eq!((app.session.model.levels().len(), app.session.model.elements.len()), before, "all or nothing");
    // A line that would touch a file is refused before anything runs.
    type_in(&mut d, "save {\"path\": \"/tmp/never.bimc\"}");
    assert_eq!(d.press("try", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some(), "{:?}", d.error());
    assert_eq!(d.press("close", 0, &mut app), Outcome::Close);
}
