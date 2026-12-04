//! Every name a window shows of a command or of one of the desktop's own actions reaches the translators: the Undo list names a step by
//! its command's label, and a shortcut names its action by the label the core's table gives it, so each must be a message of the
//! interface's template, with no context, for `lang::t` to find its translation. This was a test of the egui crate; the commands and
//! the table are the core's, so it is the core's, and it holds whichever front end is in the tree.

// A test target of its own: the workspace's lints allow these in `#[cfg(test)]` modules, as in `crates/plugin/tests`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::path::Path;

use bimcraft_core::engine;
use bimcraft_core::shortcuts::{self, Target};

/// The messages of `pot` that have no context, as `lang::t` looks them up.
fn messages(pot: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut context = false;
    for line in pot.lines() {
        if line.starts_with("msgctxt ") {
            context = true;
        } else if let Some(id) = line.strip_prefix("msgid \"").and_then(|l| l.strip_suffix('"')) {
            if !context {
                out.insert(id.replace("\\\"", "\""));
            }
            context = false;
        }
    }
    out
}

fn template() -> HashSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../translations/ui/bimcraft-ui.pot");
    messages(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

#[test]
fn the_template_is_read_by_message_and_context() {
    let pot = "msgid \"\"\nmsgstr \"\"\n\nmsgid \"Wall\"\nmsgstr \"\"\n\nmsgctxt \"verb\"\nmsgid \"Open\"\nmsgstr \"\"\n\nmsgid \"Say \\\"hi\\\"\"\nmsgstr \"\"\n";
    let found = messages(pot);
    assert!(found.contains("Wall") && found.contains("Say \"hi\""));
    assert!(!found.contains("Open"), "a message with a context is not the one `t` asks for");
}

#[test]
fn every_command_and_desktop_action_name_is_in_the_template() {
    let template = template();
    assert!(template.len() > 1000, "the template was read: {}", template.len());
    let commands: Vec<&str> = engine::commands().iter().map(|c| c.label).filter(|l| !template.contains(*l)).collect();
    assert!(commands.is_empty(), "commands whose label no translator sees: {commands:?}");
    let actions: Vec<&str> = shortcuts::table()
        .iter()
        .filter_map(|(_, target)| match target {
            Target::Desktop(label) if !template.contains(*label) => Some(*label),
            _ => None,
        })
        .collect();
    assert!(actions.is_empty(), "the desktop's actions whose name no translator sees: {actions:?}");
}
