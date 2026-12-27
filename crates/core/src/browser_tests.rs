//! The Project Browser's organization driven through its commands: schemes, folders and what each tree shows.

use serde_json::{Value, json};

use crate::browser::{Item, Mode, Node, Tree, organize};
use crate::engine::Session;
use crate::model::Model;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn err(s: &mut Session, cmd: &str, p: Value) -> String {
    s.execute(cmd, &p).err().unwrap_or_else(|| panic!("{cmd} {p} was accepted"))
}

/// A tree as text: each group `[label]` with what is in it indented, each row its name.
fn outline(m: &Model, tree: Tree) -> Vec<String> {
    fn walk(nodes: &[Node], depth: usize, out: &mut Vec<String>) {
        for n in nodes {
            match n {
                Node::Group(g) => {
                    let label = crate::browser::filled(&g.label, g.of.as_deref());
                    out.push(format!("{}[{label}]", "  ".repeat(depth)));
                    walk(&g.kids, depth + 1, out);
                }
                Node::Row(r) => out.push(format!("{}{}", "  ".repeat(depth), r.name)),
            }
        }
    }
    let mut out = Vec::new();
    walk(&organize(m, tree), 0, &mut out);
    out
}

/// The two levels a project starts with, a section, a sheet with Level 1 on it.
fn project() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}));
    run(&mut s, "section", json!({"start": [4000, -2000], "end": [4000, 2000]}));
    let sheet = run(&mut s, "sheet", json!({"number": "A101", "name": "Plans"}));
    run(&mut s, "place", json!({"sheet": sheet["id"], "view": "Level 1"}));
    s
}

#[test]
fn by_default_views_and_schedules_are_grouped_by_type_and_sheets_are_one_list() {
    let s = project();
    let views = outline(&s.model, Tree::Views);
    assert_eq!(
        views[..7],
        ["[Floor Plans]", "  Level 1", "  Level 2", "[Ceiling Plans]", "  Level 1", "  Level 2", "[3D Views]"],
        "{views:#?}"
    );
    assert!(views.iter().any(|l| l == "[Sections (Building Section)]"), "{views:#?}");
    assert_eq!(outline(&s.model, Tree::Sheets), ["A101 - Plans"]);
    assert_eq!(outline(&s.model, Tree::Schedules)[0], "Room Schedule", "the schedules every project has, ungrouped");
}

#[test]
fn area_plans_are_grouped_by_their_set_after_the_ceiling_plans_and_have_no_ceiling_plan() {
    let mut s = project();
    run(&mut s, "area_plan", json!({"level": "Level 1", "set": "Rentable"}));
    run(&mut s, "area_plan", json!({"level": "Level 2", "set": "Gross Building"}));
    run(&mut s, "area_plan", json!({"level": "Level 1", "set": "Gross Building", "name": "Gross 1"}));
    let views = outline(&s.model, Tree::Views);
    assert_eq!(
        views[..12],
        [
            "[Floor Plans]",
            "  Level 1",
            "  Level 2",
            "[Ceiling Plans]",
            "  Level 1",
            "  Level 2",
            "[Area Plans (Gross Building)]",
            "  Gross 1",
            "  Level 2 Area Plan",
            "[Area Plans (Rentable)]",
            "  Level 1 Area Plan (Rentable)",
            "[3D Views]"
        ],
        "{views:#?}"
    );
}

#[test]
fn graphical_column_schedules_are_listed_with_the_schedules() {
    let mut s = project();
    run(&mut s, "column", json!({"at": [0, 0]}));
    run(&mut s, "column_schedule", json!({"name": "Columns"}));
    let list = outline(&s.model, Tree::Schedules);
    let at = list.iter().position(|l| l == "[Graphical Column Schedules]").unwrap_or_else(|| panic!("{list:#?}"));
    assert_eq!(list[at + 1], "  Columns");
}

#[test]
fn sheets_group_by_their_title_blocks_paper_and_by_a_field_of_the_sheet_list() {
    let mut s = project();
    let sheet = s.model.sheets()[0];
    run(&mut s, "modify", json!({"id": sheet, "approved_by": "Office"}));
    run(&mut s, "browser_scheme", json!({"name": "Paper", "tree": "sheets", "by": ["size", {"field": "Approved By"}]}));
    run(&mut s, "browser_organization", json!({"sheets": "Paper"}));
    let paper = crate::sheet::paper_size_name(s.model.sheet_paper(s.model.sheets()[0]).unwrap());
    assert_eq!(outline(&s.model, Tree::Sheets), [format!("[{paper}]"), "  [Office]".into(), "    A101 - Plans".into()]);
}

#[test]
fn a_scheme_groups_a_tree_by_its_fields_and_falls_back_to_the_default_when_deleted() {
    let mut s = project();
    run(&mut s, "browser_scheme", json!({"name": "By sheet", "tree": "views", "by": ["sheet", "type"]}));
    run(&mut s, "browser_organization", json!({"views": "By sheet"}));
    let views = outline(&s.model, Tree::Views);
    // The sheet's group, by type in it; the rows on no sheet have no sheet's group, so they are grouped by type alone.
    assert_eq!(views[..3], ["[A101 - Plans]", "  [Floor Plans]", "    Level 1"], "{views:#?}");
    let plans = views.iter().position(|l| l == "[Floor Plans]").unwrap_or_else(|| panic!("{views:#?}"));
    assert_eq!(views[plans + 1], "  Level 2", "Level 2 is on no sheet: {views:#?}");
    // A sheet's number's first letter.
    run(&mut s, "sheet", json!({"number": "S201", "name": "Structure"}));
    run(&mut s, "browser_scheme", json!({"name": "Discipline", "tree": "sheets", "by": [{"by": "number", "chars": 1}]}));
    run(&mut s, "browser_organization", json!({"sheets": "Discipline"}));
    assert_eq!(outline(&s.model, Tree::Sheets), ["[A]", "  A101 - Plans", "[S]", "  S201 - Structure"]);
    assert!(err(&mut s, "browser_organization", json!({"views": "Discipline"})).contains("organizes sheets"));
    // A scheme renamed stays in force; deleted, the tree is grouped by its default.
    run(&mut s, "browser_scheme", json!({"name": "Discipline", "rename": "By letter"}));
    assert_eq!(s.model.browser.sheets.scheme.as_deref(), Some("By letter"));
    run(&mut s, "browser_scheme", json!({"name": "By letter", "delete": true}));
    assert_eq!(outline(&s.model, Tree::Sheets), ["A101 - Plans", "S201 - Structure"]);
    assert!(err(&mut s, "browser_scheme", json!({"name": "Bad", "tree": "sheets", "by": ["level"]})).contains("can't group by"));
}

#[test]
fn turned_to_folders_the_grouping_becomes_folders_and_new_views_land_at_the_top() {
    let mut s = project();
    run(&mut s, "browser_organization", json!({"mode": "folders"}));
    assert_eq!(s.model.browser.mode, Mode::Folders);
    let views = outline(&s.model, Tree::Views);
    assert_eq!(views[..3], ["[Floor Plans]", "  Level 1", "  Level 2"], "{views:#?}");
    // Each folder has an id and a GUID of its own.
    let f = &s.model.browser.views.folders[0];
    assert!(f.id > 0 && !f.guid.is_nil(), "{f:?}");
    let level1 = s.model.levels()[0].0;
    assert!(f.items.contains(&Item::View(s.model.guid(level1))));
    // A new section lands at the top of the tree, after the folders.
    run(&mut s, "section", json!({"start": [0, -2000], "end": [0, 2000], "name": "Cross"}));
    assert_eq!(outline(&s.model, Tree::Views).last().map(String::as_str), Some("Cross"));
    // Renaming the level's own plan (a view of its own now) keeps it in its folder.
    run(&mut s, "rename", json!({"level": level1, "plan": "floor", "rename": "Ground"}));
    assert_eq!(outline(&s.model, Tree::Views)[1], "  Ground");
}

#[test]
fn folders_are_made_nested_moved_renamed_and_deleted() {
    let mut s = project();
    assert!(err(&mut s, "browser_folder", json!({"tree": "views", "name": "Working"})).contains("organized by parameters"));
    run(&mut s, "browser_organization", json!({"mode": "folders"}));
    run(&mut s, "browser_folder", json!({"tree": "views", "name": "Working"}));
    run(&mut s, "browser_folder", json!({"tree": "views", "name": "Mine", "in": "Working"}));
    assert!(err(&mut s, "browser_folder", json!({"tree": "views", "name": "Mine", "in": "Working"})).contains("already"));
    assert!(err(&mut s, "browser_folder", json!({"tree": "views", "name": "a/b"})).contains("no `/`"));
    // {3D} and Level 2's ceiling plan into the nested one.
    let level2 = s.model.levels()[1].0;
    run(&mut s, "browser_move", json!({"views": ["{3D}", {"ceiling": level2}], "to": "Working/Mine", "tree": "views"}));
    let views = outline(&s.model, Tree::Views);
    let at = views.iter().position(|l| l == "  [Mine]").unwrap_or_else(|| panic!("{views:#?}"));
    assert_eq!(views[at + 1..at + 3], ["    Level 2", "    {3D}"], "{views:#?}");
    // A sheet doesn't go into a folder of the views.
    assert!(err(&mut s, "browser_move", json!({"views": ["A101"], "to": "Working", "tree": "views"})).contains("sheets"));
    // A folder never goes into itself.
    assert!(err(&mut s, "browser_move", json!({"folders": ["Working"], "to": "Working/Mine", "tree": "views"})).contains("itself"));
    // Moved to the top, a folder takes what is in it along.
    run(&mut s, "browser_move", json!({"folders": ["Working/Mine"], "to": null, "tree": "views"}));
    assert!(s.model.browser.find_path(Tree::Views, &["Mine"]).is_some());
    let mine = s.model.browser.views.folders.iter().find(|f| f.name == "Mine").map(|f| f.guid).unwrap_or_default();
    run(&mut s, "browser_folder", json!({"folder": mine, "rename": "Ours"}));
    // Deleted, its rows go up to the top of the tree.
    run(&mut s, "browser_folder", json!({"folder": "Ours", "tree": "views", "delete": true}));
    assert_eq!(outline(&s.model, Tree::Views).last().map(String::as_str), Some("{3D}"));
    // Undo brings the folder back, by its GUID.
    s.execute("undo", &json!({})).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.model.browser.find(mine).is_some());
}

#[test]
fn back_to_parameters_the_folders_go_and_every_tree_is_its_default_again() {
    let mut s = project();
    run(&mut s, "browser_scheme", json!({"name": "Plain", "tree": "views", "by": []}));
    run(&mut s, "browser_organization", json!({"views": "Plain"}));
    run(&mut s, "browser_organization", json!({"mode": "folders"}));
    assert!(s.model.browser.views.folders.is_empty(), "a scheme with no groups makes no folders");
    run(&mut s, "browser_folder", json!({"tree": "sheets", "name": "Issued"}));
    let reply = run(&mut s, "browser_organization", json!({"mode": "parameters"}));
    assert_eq!(reply["reset"], json!(true));
    assert_eq!(s.model.browser, crate::browser::Organization::default());
    assert_eq!(outline(&s.model, Tree::Views)[0], "[Floor Plans]");
}

#[test]
fn a_view_deleted_leaves_its_folder_and_the_organization_survives_a_save() {
    let mut s = project();
    run(&mut s, "browser_organization", json!({"mode": "folders"}));
    let section = s.model.rare("section")[0];
    run(&mut s, "delete", json!({"ids": [section]}));
    assert!(!s.model.browser_dangles());
    let text = s.model.to_json().unwrap_or_default();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.browser, s.model.browser);
}

#[test]
fn a_sheet_lists_what_is_placed_on_it() {
    let s = project();
    let sheet = s.model.sheets()[0];
    let level1 = s.model.levels()[0].0;
    assert_eq!(crate::browser::placed(&s.model, sheet), [level1]);
    let rows = crate::browser::rows(&s.model, Tree::Views);
    let on: Vec<&str> = rows.iter().filter(|r| crate::browser::on_sheet(&s.model, r)).map(|r| r.name.as_str()).collect();
    assert_eq!(on, ["Level 1"], "only the floor plan is on a sheet, not Level 1's ceiling plan");
}
