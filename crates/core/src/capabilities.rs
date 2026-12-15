//! The capability index: questions a person or an agent asks in words, the commands that answer them and the docs that
//! explain them. `capabilities` returns these rows; `docs/capabilities.md` is checked against them by a test.

use serde_json::{Value, json};

pub struct Capability {
    pub topic: &'static str,
    pub question: &'static str,
    pub commands: &'static [&'static str],
    pub docs: &'static [&'static str],
}

pub static ALL: &[Capability] = &[
    Capability {
        topic: "profile",
        question: "How do I cut a non-rectangular hole or shape a wall, such as a triangular gable with a glazed fronton?",
        commands: &["edit_profile", "opening", "glazing", "modify"],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "glazing",
        question: "How do I glaze a triangular gable or another arbitrary outline with a curtain wall?",
        commands: &["glazing", "edit_profile", "wall", "curtain_part", "curtain_grid", "curtain_segment", "curtain_panel_wall", "type"],
        docs: &["docs/areas/curtain-walls.md", "docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "opening",
        question: "How do I cut a triangular or other non-rectangular opening in a wall, floor or roof?",
        commands: &["opening", "edit_profile", "shaft", "door", "window", "edit_boundary"],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "shape-editing",
        question: "How do I slope a flat floor or roof to drains, add points or split lines, or reset its shape?",
        commands: &["edit_shape", "add_point", "add_split_line", "reset_shape", "falls"],
        docs: &["docs/shape-editing.md", "docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "curtain-walls",
        question: "How do I edit curtain wall panels, mullions, grids and segments?",
        commands: &["curtain_part", "curtain_grid", "curtain_segment", "curtain_parts", "curtain_panel_wall", "glazing"],
        docs: &["docs/areas/curtain-walls.md"],
    },
    Capability {
        topic: "adaptive-families",
        question: "How do I place and move adaptive components by their points?",
        commands: &["adaptive_capture", "adaptive_place", "adaptive_move", "adaptive_evaluate", "family"],
        docs: &["docs/areas/adaptive-families.md"],
    },
];

fn row_json(c: &Capability) -> Value {
    json!({"topic": c.topic, "question": c.question, "commands": c.commands, "docs": c.docs})
}

/// The rows as JSON, optionally filtered by topic.
pub fn rows_json(topic: Option<&str>) -> Value {
    let picked: Vec<Value> = ALL.iter().filter(|c| topic.is_none_or(|t| c.topic.eq_ignore_ascii_case(t.trim()))).map(row_json).collect();
    Value::Array(picked)
}

pub fn topics() -> Vec<&'static str> {
    ALL.iter().map(|c| c.topic).collect()
}

/// The human-readable index kept at `docs/capabilities.md`; a test compares the file with this text.
pub fn markdown() -> String {
    let mut out = String::from("# Capabilities\n\n");
    out.push_str("The capability index answers \"what can BIMCraft do?\" for questions asked in task words. `capabilities` returns\n");
    out.push_str("the same rows as JSON, and the catalog search (`list_commands`) finds the commands by their keywords, phrases\n");
    out.push_str("and `see_also` links.\n\n");
    for c in ALL {
        out.push_str(&format!("## {}\n\n{}\n\n", c.topic, c.question));
        out.push_str(&format!("- Commands: {}\n", c.commands.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")));
        out.push_str(&format!("- Docs: {}\n\n", c.docs.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")));
    }
    out.push_str("## Anchor scenario (ТЗ-082): a glazed triangular gable\n\n");
    out.push_str(
        "1. `list_commands {\"filter\": \"треугольный фронтон\"}` or `{\"filter\": \"glazing\"}` finds `edit_profile` and `glazing`.\n",
    );
    out.push_str(
        "2. `schema {\"category\": \"glazing\"}` lists the curtain wall's fields, including `profile` with the triangular example.\n",
    );
    out.push_str("3. `glazing {\"points\": [[0,0],[8400,0]], \"height\": 2941, \"profile\": [[[0,0],[8400,0],[4200,2941]]]}` makes the\n");
    out.push_str("   glazed gable directly; `edit_profile` sets the same profile on an existing plain or curtain wall, and\n");
    out.push_str("   `opening` cuts a triangular hole with a second loop in the same `profile`.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn repo() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap_or(Path::new("."))
    }

    #[test]
    fn the_capability_index_names_only_commands_that_exist() {
        for row in ALL {
            for id in row.commands {
                assert!(crate::engine::find(id).is_some(), "capability `{}` names unknown command `{id}`", row.topic);
            }
            for doc in row.docs {
                assert!(repo().join(doc).is_file(), "capability `{}` names missing doc `{doc}`", row.topic);
            }
        }
    }

    #[test]
    fn the_profile_capability_row_answers_the_gable_question() {
        let row = ALL.iter().find(|c| c.topic == "profile").expect("profile capability");
        assert!(row.question.to_lowercase().contains("gable") || row.question.contains("фронтон"), "{}", row.question);
        assert!(row.commands.contains(&"edit_profile") && row.commands.contains(&"opening"), "{:?}", row.commands);
    }

    #[test]
    fn the_capability_doc_matches_the_index() {
        let path = repo().join("docs/capabilities.md");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let text = text.replace("\r\n", "\n");
        assert_eq!(text, markdown(), "docs/capabilities.md is out of date with capabilities.rs");
    }
}
