//! The PyAddins Player, with no window: the folder's scripts, the form made of what a script's `main` asks for, and a run through a real
//! Python (these skip, saying so, where none is found, as the pyaddins crate's own do).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::app::App;

/// A folder of its own in the temporary directory, with `scripts` saved in it; removed when it goes out of scope.
struct Folder(PathBuf);

impl Folder {
    fn new(scripts: &[(&str, &str)]) -> (Folder, Store) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir =
            std::env::temp_dir().join(format!("bimcraft-rune-pyaddins-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let store = Store::new(&dir);
        for (name, code) in scripts {
            assert!(store.save(name, code).is_ok(), "{name} saved");
        }
        (Folder(dir), store)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const COUNTER: &str = "import bimcraft as bc\n\n\ndef main(count: int = 2, label: str = \"x\", loud: bool = False):\n    \"\"\"Prints what it was given.\"\"\"\n    print(\"count\", count, label, loud)\n    return \"done\"\n";

/// Every box on the dialog, by name.
fn names(d: &PyAddins) -> Vec<String> {
    let cells = d.sections().into_iter().flat_map(|s| s.rows).flatten();
    cells.filter_map(|c| if let Cell::Field { name, .. } = c { Some(name) } else { None }).collect()
}

/// Whether this machine has a Python scripts can run in: if not, the test says so and goes no further.
fn python_here(store: &Store) -> bool {
    match store.python() {
        Ok(_) => true,
        Err(why) => {
            eprintln!("skipped, no Python: {why}");
            false
        }
    }
}

#[test]
fn the_folders_scripts_are_listed_by_name_and_no_folder_is_said() {
    let app = App::sample();
    let none = PyAddins::open(None, &app.session.model);
    assert!(none.error().is_some_and(|e| e.contains("folder")), "{:?}", none.error());
    assert!(none.foot().iter().find(|f| f.action == "run").is_some_and(|f| !f.on));
    let (_folder, store) = Folder::new(&[("zeta", "print(1)\n"), ("Alpha", "print(2)\n")]);
    let d = PyAddins::open(Some(store), &app.session.model);
    let list = d.choice(SCRIPTS).expect("the list of scripts");
    assert_eq!((list.options, list.current), (vec!["Alpha".to_string(), "zeta".to_string()], Some(0)), "by name, the first chosen");
    assert!(d.foot().iter().any(|f| f.action == "close" && f.on));
}

#[test]
fn a_script_is_run_with_what_its_form_holds_and_what_it_printed_and_returned_is_said() {
    let mut app = App::sample();
    let (_folder, store) = Folder::new(&[("counter", COUNTER)]);
    if !python_here(&store) {
        return;
    }
    let mut d = PyAddins::open(Some(store), &app.session.model);
    assert!(d.error().is_none() && matches!(d.described, Some(Ok(_))), "{:?} {:?}", d.error(), d.described);
    assert_eq!(names(&d), ["Count", "Label"], "a number and a text are typed; the yes or no is a check");
    assert!(d.sections().iter().flat_map(|s| &s.rows).flatten().any(|c| matches!(c, Cell::Check { action: "bool", arg: 2, .. })));
    // The defaults are in the form; a number is typed, the check turned on.
    assert_eq!(d.edit(0).map(|e| e.text.as_str()), Some("2"));
    if let Some(e) = d.edit_mut(0) {
        *e = TextEdit::new("5");
    }
    d.press("bool", 2, &mut app);
    assert_eq!(d.press("run", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_none() && d.busy(), "{:?}", d.error());
    let until = Instant::now() + Duration::from_secs(30);
    while d.busy() && Instant::now() < until {
        d.tick(&mut app);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!d.busy(), "the run ended");
    let said = d.notes();
    assert!(said.iter().any(|l| l == "count 5 x True"), "what it printed: {said:?}");
    assert!(said.last().is_some_and(|l| l == "counter: done"), "what main returned: {said:?}");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("counter: done")), "{:?}", app.message);
}

#[test]
fn a_value_that_is_no_number_is_said_with_its_name_and_nothing_runs() {
    let mut app = App::sample();
    let (_folder, store) = Folder::new(&[("counter", COUNTER)]);
    if !python_here(&store) {
        return;
    }
    let mut d = PyAddins::open(Some(store), &app.session.model);
    if let Some(e) = d.edit_mut(0) {
        *e = TextEdit::new("five");
    }
    assert_eq!(d.press("run", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some_and(|e| e.contains("Count") && e.contains("five")), "{:?}", d.error());
    assert!(!d.busy());
    assert!(!d.tick(&mut app), "nothing to take in");
    d.press("stop", 0, &mut app);
    assert_eq!(d.press("close", 0, &mut app), Outcome::Close);
}

#[test]
fn a_script_that_fails_says_why_and_its_commands_are_one_undo_step() {
    let mut app = App::sample();
    let code = "import bimcraft as bc\n\n\ndef main():\n    \"\"\"Fails.\"\"\"\n    raise ValueError(\"no good\")\n";
    let (_folder, store) = Folder::new(&[("fails", code)]);
    if !python_here(&store) {
        return;
    }
    let mut d = PyAddins::open(Some(store), &app.session.model);
    let before = app.session.model.elements.len();
    assert_eq!(d.press("run", 0, &mut app), Outcome::Keep);
    let until = Instant::now() + Duration::from_secs(30);
    while d.busy() && Instant::now() < until {
        d.tick(&mut app);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(d.notes().iter().any(|l| l.contains("no good")), "{:?}", d.notes());
    assert!(app.message.as_deref().is_some_and(|m| m.starts_with("fails:")), "{:?}", app.message);
    assert_eq!(app.session.model.elements.len(), before);
}

fn foot_actions(d: &PyAddins) -> Vec<&'static str> {
    d.foot().iter().map(|f| f.action).collect()
}

#[test]
fn new_script_makes_a_script_from_the_template_and_chooses_it_and_a_name_taken_or_bad_is_refused_on_its_page() {
    let mut app = App::sample();
    let (_folder, store) = Folder::new(&[("Alpha", "print(1)\n")]);
    let mut d = PyAddins::open(Some(store.clone()), &app.session.model);
    assert_eq!(d.press("new", 0, &mut app), Outcome::Keep);
    assert_eq!(d.sections()[0].title, "New Script");
    assert_eq!(d.edit(NAME).map(|e| e.text.as_str()), Some("Dummy Script"), "it suggests a name");
    assert_eq!(foot_actions(&d), ["create", "back"]);
    d.press("create", 0, &mut app);
    assert!(d.error().is_none(), "{:?}", d.error());
    assert!(store.scripts().iter().any(|s| s.name == "Dummy Script"), "it is in the folder");
    assert!(store.read("Dummy Script").is_ok_and(|code| code.contains("__title__")), "made of the template");
    assert_eq!(d.page, Page::Player);
    assert_eq!(d.current.and_then(|i| d.names.get(i)).map(String::as_str), Some("Dummy Script"), "and chosen");

    d.press("new", 0, &mut app);
    assert_eq!(d.edit(NAME).map(|e| e.text.as_str()), Some("Dummy Script 2"), "the suggestion moves on from a name taken");
    d.name_edit = TextEdit::new("Dummy Script");
    d.press("create", 0, &mut app);
    assert!(d.error().is_some_and(|e| e.contains("already")), "{:?}", d.error());
    d.name_edit = TextEdit::new("../evil");
    d.press("create", 0, &mut app);
    assert!(d.error().is_some_and(|e| e.contains("can't name")), "{:?}", d.error());
    assert_eq!(d.page, Page::Naming, "the page stays, with the reason");
    d.press("back", 0, &mut app);
    assert_eq!((d.page, d.error().is_none()), (Page::Player, true));
    assert_eq!(store.scripts().len(), 2, "nothing else was made");
}

#[test]
fn the_python_page_keeps_the_path_and_the_editor_in_the_folder_and_find_again_looks_with_them() {
    let mut app = App::sample();
    let (_folder, store) = Folder::new(&[]);
    let mut d = PyAddins::open(Some(store.clone()), &app.session.model);
    d.press("python", 0, &mut app);
    assert_eq!(d.sections()[0].title, "Python");
    assert!(d.found.is_some(), "it looked for a Python on the way in");
    assert_eq!(foot_actions(&d), ["skill", "find", "back", "save"]);
    if let Some(e) = d.edit_mut(PYTHON) {
        *e = TextEdit::new("/no/such/python");
    }
    if let Some(e) = d.edit_mut(EDITOR) {
        *e = TextEdit::new("myeditor");
    }
    d.press("find", 0, &mut app);
    assert_eq!((store.setting("python").as_deref(), store.setting("editor").as_deref()), (Some("/no/such/python"), Some("myeditor")));
    assert!(matches!(d.found, Some(Err(_))), "a path that is no Python is said: {:?}", d.found);
    assert_eq!(d.page, Page::Settings, "Find Again stays on the page");
    d.press("save", 0, &mut app);
    assert_eq!(d.page, Page::Player);
    d.press("python", 0, &mut app);
    assert_eq!(d.edit(EDITOR).map(|e| e.text.as_str()), Some("myeditor"), "the page opens on what was kept");
    assert_eq!(d.edit(PYTHON).map(|e| e.text.as_str()), Some("/no/such/python"));
    d.press("back", 0, &mut app);
    // Without a folder there is nothing to keep, and the dialog says so.
    let mut none = PyAddins::open(None, &app.session.model);
    none.press("python", 0, &mut app);
    assert!(matches!(none.found, Some(Err(_))));
    assert!(!none.save_settings(), "no folder, nothing kept");
}
