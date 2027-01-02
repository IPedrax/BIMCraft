//! Selection History: the selections there were, listed with their time, and selected again.

use super::*;

fn pick(h: &mut Harness<BimApp>, ids: &[Id]) {
    h.state_mut().selection = ids.to_vec();
    h.run();
}

/// What the window lists, top first.
fn listed(h: &Harness<BimApp>) -> Vec<String> {
    let all = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.ends_with(" elements") || l == "1 element"));
    let mut rows: Vec<(f32, String)> = all.map(|n| (n.rect().top(), n.accesskit_node().label().unwrap_or_default())).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

fn open(h: &mut Harness<BimApp>) {
    from_list(h, "Settings", "Selection History");
}

#[test]
fn a_selection_made_before_is_listed_and_selected_again() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    open(&mut h);
    assert_eq!(listed(&h), Vec::<String>::new());
    press(&mut h, "Close");
    let walls = ids(&h, "wall");
    // Three picked one after another are one selection.
    for n in 1..=3 {
        pick(&mut h, &walls[..n]);
    }
    pick(&mut h, &[]);
    pick(&mut h, &walls[3..4]);
    pick(&mut h, &walls[..2]);
    pick(&mut h, &walls[3..4]);
    pick(&mut h, &[]);
    press(&mut h, "Manage");
    open(&mut h);
    assert_eq!(listed(&h), ["1 element", "2 elements", "3 elements"], "the newest first, each once");
    press(&mut h, "3 elements");
    let mut now = h.state().selection.clone();
    now.sort();
    let mut three = walls[..3].to_vec();
    three.sort();
    assert_eq!(now, three);
    assert!(!h.state().selection_history, "it closes");
    // One deleted since isn't counted, and an undo brings it back.
    h.state_mut().run("delete", json!({"ids": [walls[3]]})).unwrap();
    pick(&mut h, &[]);
    press(&mut h, "Manage");
    open(&mut h);
    assert_eq!(listed(&h), ["3 elements", "2 elements"]);
    press(&mut h, "Close");
    h.state_mut().run("undo", json!({}));
    h.run();
    open(&mut h);
    assert_eq!(listed(&h), ["3 elements", "1 element", "2 elements"]);
}

#[test]
fn settings_say_how_many_selections_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{"selections_kept": 2}"#).unwrap();
    let mut h = app(BOX);
    assert_eq!(h.state().selections_kept, 20);
    h.state_mut().use_settings(file.clone());
    let walls = ids(&h, "wall");
    for w in &walls[..4] {
        pick(&mut h, &[*w]);
    }
    press(&mut h, "Manage");
    open(&mut h);
    assert_eq!(listed(&h).len(), 2);
    press(&mut h, "Close");
    h.state_mut().settings_page = Some(crate::settings::Page::Function);
    h.run();
    assert!(h.query_by_label("Selections kept in Selection History").is_some());
    for (kept, read) in [("0", 1), ("100000", 200), ("\"x\"", 20)] {
        std::fs::write(&file, format!(r#"{{"selections_kept": {kept}}}"#)).unwrap();
        let mut again = app(BOX);
        again.state_mut().use_settings(file.clone());
        assert_eq!(again.state().selections_kept, read, "{kept}");
    }
}
