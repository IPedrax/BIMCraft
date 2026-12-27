//! The two Run Script actions: `RS` opens Manage > Macros > Run Script, and PyAddins keeps its own action without `RS`.

use super::*;
use crate::shortcuts::{
    ActionKind, Category, Config, Profile, Shortcuts, canonical_action, parse_binding, parse_shortcuts, publish, registry, resolve_action,
    tip_with_shortcuts,
};

#[test]
fn the_two_run_script_actions_have_distinct_ids_labels_and_hints() {
    publish(&Shortcuts::defaults(Profile::BimCraft));
    let manage = registry().get("ui.manage.run_script").expect("Manage > Macros > Run Script is an action");
    assert_eq!(manage.label, "Run Script");
    assert_eq!(manage.category, Category::Manage);
    assert_eq!(manage.kind, ActionKind::Dialog);
    let pyaddin = registry().get("ui.pyaddins.run_script").expect("PyAddins' run is an action");
    assert_eq!(pyaddin.label, "Run PyAddin Script");
    assert_eq!(pyaddin.category, Category::Other);
    assert_eq!(pyaddin.kind, ActionKind::Immediate);
    assert_eq!(registry().by_label("Run Script").map(|a| a.id.to_string()), Some("ui.manage.run_script".to_string()));
    assert_eq!(registry().by_label("Run PyAddin Script").map(|a| a.id.to_string()), Some("ui.pyaddins.run_script".to_string()));
    assert_eq!(registry().actions().iter().filter(|a| a.label == "Run Script").count(), 1);
    let set = Shortcuts::defaults(Profile::BimCraft);
    assert_eq!(set.hints("ui.manage.run_script", 2), ["RS"]);
    assert!(set.hints("ui.pyaddins.run_script", 2).is_empty(), "PyAddins starts with no shortcut");
    assert!(tip_with_shortcuts("Run Script", "tip").ends_with("(RS)"));
    assert!(!tip_with_shortcuts("Run PyAddin Script", "tip").contains("RS"));
}

#[test]
fn execute_action_opens_macros_or_runs_pyaddins_by_id() {
    let mut h = app(BOX);
    let ctx = h.ctx.clone();
    h.state_mut().pyaddins.open = Some("Row".into());
    assert!(h.state_mut().execute_action(&ctx, "ui.manage.run_script"));
    assert!(h.state().run_script.is_some());
    assert!(!h.state().pyaddins.run_open, "the Macros action does not run a PyAddin");
    h.state_mut().run_script = None;
    assert!(h.state_mut().execute_action(&ctx, "ui.pyaddins.run_script"));
    assert!(h.state().pyaddins.run_open);
    assert!(h.state().run_script.is_none(), "the PyAddins action does not open Macros");
}

#[test]
fn execute_shortcut_action_runs_the_legacy_names_by_their_new_meaning() {
    let mut h = app(BOX);
    h.state_mut().pyaddins.open = Some("Row".into());
    h.state_mut().pyaddins.run_open = false;
    assert!(h.state_mut().execute_shortcut_action("Run Script"));
    assert!(h.state().run_script.is_some());
    assert!(!h.state().pyaddins.run_open);
    h.state_mut().run_script = None;
    assert!(h.state_mut().execute_shortcut_action("Run PyAddin Script"));
    assert!(h.state().pyaddins.run_open);
}

#[test]
fn rs_opens_macros_and_never_runs_the_pyaddin_open_in_the_player() {
    let mut h = app(BOX);
    h.state_mut().pyaddins.open = Some("Row".into());
    h.state_mut().pyaddins.run_open = false;
    shortcut(&mut h, "RS");
    assert!(h.state().run_script.is_some(), "RS opens Manage > Macros > Run Script");
    assert!(!h.state().pyaddins.run_open, "RS does not ask PyAddins to run");
    assert!(h.state().pyaddins.running.is_none());
}

#[test]
fn the_macros_button_tooltip_shows_rs() {
    let mut h = app(BOX);
    h.set_size(vec2(2200.0, 900.0));
    press(&mut h, "Manage");
    let at = h.get_by_label("Run Script").rect().center();
    h.hover_at(at);
    for _ in 0..30 {
        h.step();
    }
    let text = painted_text(&h);
    // The tip's name is its first line; what it does, with the shortcut, is the line under it.
    assert!(text.iter().any(|t| t.starts_with("Commands") && t.contains("(RS)")), "{text:?}");
}

#[test]
fn old_legacy_run_script_ids_and_names_move_to_the_macros_action() {
    let base = Config::defaults(Profile::BimCraft);
    let version_two = json!({
        "version": 2,
        "profile": "custom",
        "bindings": [
            {"action": "legacy.run_script", "keys": ["RS"]},
            {"action": "legacy.run_pyaddin_script", "keys": ["ZL"]},
            {"action": "legacy.foo", "keys": ["QQ"]}
        ]
    });
    let config = Config::from_json(&version_two, &base);
    assert!(config.bindings.iter().any(|(action, keys)| action == "ui.manage.run_script" && keys == &["RS"]));
    assert!(config.bindings.iter().any(|(action, keys)| action == "ui.pyaddins.run_script" && keys == &["ZL"]));
    let set = Shortcuts::from_config(&config);
    let manage = resolve_action("ui.manage.run_script").unwrap();
    let pyaddin = resolve_action("ui.pyaddins.run_script").unwrap();
    assert!(set.bindings(&manage).contains(&parse_binding("RS").unwrap()));
    assert!(set.bindings(&pyaddin).contains(&parse_binding("ZL").unwrap()));
    assert_eq!(canonical_action("legacy.run_script"), "ui.manage.run_script");
    assert_eq!(canonical_action("legacy.run_pyaddin_script"), "ui.pyaddins.run_script");
    assert_eq!(canonical_action("cmd.move"), "cmd.move");

    let old = parse_shortcuts(r#"{"RS": "Run Script"}"#);
    assert_eq!(old.bindings.len(), 1);
    assert_eq!(old.bindings[0].0.to_string(), "ui.manage.run_script");
    let old_py = parse_shortcuts(r#"{"ZL": "Run PyAddin Script"}"#);
    assert_eq!(old_py.bindings[0].0.to_string(), "ui.pyaddins.run_script");
}
