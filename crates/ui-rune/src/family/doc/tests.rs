//! A family document with no window: opened three ways, edited through the `family` command, undone, saved, loaded into a project.

use super::*;
use crate::family::category::CATEGORIES;
use crate::family::select::{How, Picked};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rune-family-doc-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

fn blank(category: Category) -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, category, "Family1").unwrap_or_else(|e| panic!("a blank {category:?} family: {e}"))
}

fn rename(doc: &mut FamilyDoc, to: &str) {
    doc.edit(json!({"rename": to})).expect("a rename");
}

#[test]
fn every_category_starts_a_blank_family_that_builds() {
    for category in CATEGORIES {
        let doc = blank(category);
        let family = doc.family().expect("the family");
        assert_eq!(family.category, category);
        assert!(!family.forms.is_empty() && !family.types.is_empty());
        assert!(!doc.unsaved(), "a family just made has nothing unsaved");
        assert_eq!(doc.name(), "Family1");
        assert!(doc.original.is_none() && doc.path.is_none());
    }
    // A window has its Sill besides the three datum planes every family has: a plane on Ref. Level, and the dimension that locks it there.
    let window = blank(Category::Window);
    let family = window.family().expect("the family");
    let furniture = blank(Category::Furniture);
    let datums = furniture.family().map_or(0, |f| f.planes.len());
    assert_eq!((family.planes.len(), family.dimensions.len()), (datums + 1, 1));
    assert_eq!(window.model().families.len(), 1, "the draft holds the one family, not the starter library");
}

#[test]
fn an_edit_is_one_step_and_undo_and_redo_walk_it() {
    let mut doc = blank(Category::Furniture);
    assert!(!doc.undo(), "nothing to undo in a document just opened: the family itself is not a step");
    rename(&mut doc, "Table");
    assert_eq!(doc.name(), "Table");
    assert!(doc.unsaved());
    assert!(doc.undo());
    assert_eq!(doc.name(), "Family1");
    assert!(!doc.unsaved(), "back to what it was opened as");
    assert!(doc.redo());
    assert_eq!(doc.name(), "Table");
    assert!(doc.edit(json!(5)).is_err(), "a change is an object");
}

#[test]
fn delete_takes_the_selected_forms_as_one_step_and_undo_brings_them_back() {
    let mut doc = blank(Category::Door);
    assert_eq!(doc.family().map(|f| f.forms.len()), Some(3));
    assert!(doc.family().is_some_and(|f| f.forms.iter().all(|x| !x.guid.is_nil())), "the load gave each form its GUID");
    assert_eq!(doc.delete_selection(), Ok(false), "nothing selected, nothing deleted");
    doc.selection.apply(&[Picked::Form(0)], How::Replace);
    assert_eq!(doc.delete_selection(), Ok(true));
    assert_eq!(doc.family().map(|f| f.forms.len()), Some(2));
    assert!(doc.selection.is_empty(), "what went is no longer selected");
    assert!(doc.unsaved());
    assert!(doc.undo());
    assert_eq!(doc.family().map(|f| f.forms.len()), Some(3));
}

#[test]
fn a_selection_drops_what_an_undo_took_away() {
    let mut doc = blank(Category::Door);
    let guid = doc.family().map(|f| f.forms[0].guid).expect("a form");
    doc.edit(json!({"delete_form": [guid]})).expect("a form deleted");
    doc.undo();
    doc.selection.apply(&[Picked::Form(2)], How::Replace);
    doc.redo();
    assert!(doc.selection.is_empty(), "the redo deleted the form again");
}

#[test]
fn save_writes_the_file_and_open_reads_it_back() {
    let dir = folder("save");
    let path = dir.join("Table.bimf");
    let mut doc = blank(Category::Furniture);
    rename(&mut doc, "Table");
    assert!(doc.unsaved());
    doc.save_to(&path).expect("saved");
    assert!(!doc.unsaved() && doc.path.as_deref() == Some(path.as_path()));
    let base = Session::new();
    let again = FamilyDoc::from_file(DocId(2), &base.model, &path).expect("opened");
    assert_eq!(again.name(), "Table");
    assert_eq!(again.family().map(|f| f.forms.len()), doc.family().map(|f| f.forms.len()));
    assert!(again.original.is_none() && again.path.as_deref() == Some(path.as_path()) && !again.unsaved());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_is_not_a_family_says_so_and_opens_nothing() {
    let dir = folder("notfamily");
    let path = dir.join("nothing.bimf");
    std::fs::write(&path, "this is not a family").expect("a file");
    let base = Session::new();
    assert!(FamilyDoc::from_file(DocId(1), &base.model, &path).is_err());
    assert!(FamilyDoc::from_file(DocId(1), &base.model, &dir.join("missing.bimf")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_family_of_the_project_opens_as_a_draft_and_its_load_params_reach_the_project() {
    let doc = blank(Category::Furniture);
    let mut project = Session::new();
    project.execute("family", &doc.load_params(None).expect("params")).expect("a new family loads");
    assert!(project.model.families.contains_key("Family1"));
    let opened = FamilyDoc::from_project(DocId(2), &project.model, "Family1").expect("Edit Family");
    assert!(opened.original.as_deref() == Some("Family1") && !opened.unsaved());
    assert_eq!(opened.family().map(|f| f.forms.len()), doc.family().map(|f| f.forms.len()));
    assert!(FamilyDoc::from_project(DocId(3), &project.model, "Nope").is_err());
    // Loading it again, with the answer to "Family Already Exists", is the same command with `overwrite`.
    let params = opened.load_params(Some(Overwrite::Version)).expect("params");
    assert_eq!(params["overwrite"], json!("version"));
    assert!(project.execute("family", &params).is_ok());
    let all = opened.load_params(Some(Overwrite::VersionAndValues)).expect("params");
    assert_eq!(all["overwrite"], json!("version_and_values"));
    assert!(opened.load_params(None).is_ok_and(|p| p.get("overwrite").is_none()));
}

#[test]
fn add_to_favorites_writes_the_file_it_is_given_and_counts_as_saved() {
    let dir = folder("favorites");
    let file = dir.join("favorites.json");
    let mut doc = blank(Category::Furniture);
    rename(&mut doc, "Table");
    doc.add_to_favorites(Some(&file)).expect("kept in the Favorites");
    assert!(file.is_file() && !doc.unsaved());
    let _ = std::fs::remove_dir_all(&dir);
}
