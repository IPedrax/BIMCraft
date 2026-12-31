//! Field schemas by element category and by command: what `modify` and the non-obvious commands accept, with kinds,
//! constraints, concrete examples and the version they appeared in. The wall table is held to the `Wall` struct by a test.

use serde_json::{Value, json};

use crate::engine;

#[derive(Clone, Copy, Debug)]
pub struct FieldSchema {
    pub name: &'static str,
    pub kind: &'static str,
    pub writable: bool,
    pub constraint: &'static str,
    /// A JSON value, written out as text so the table stays `const`.
    pub example: Option<&'static str>,
    pub since: &'static str,
}

fn example_value(text: Option<&str>) -> Value {
    text.and_then(|s| serde_json::from_str::<Value>(s).ok()).unwrap_or(Value::Null)
}

impl FieldSchema {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "name": self.name,
            "kind": self.kind,
            "writable": self.writable,
            "constraint": self.constraint,
            "since": self.since,
        });
        if let Some(e) = self.example {
            v["example"] = example_value(Some(e));
        }
        v
    }
}

pub struct CategorySchema {
    pub name: &'static str,
    pub fields: &'static [FieldSchema],
    pub commands: &'static [&'static str],
}

pub static WALL_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        name: "profile",
        kind: "rings",
        writable: true,
        constraint: "outline + holes, [along, up] mm from its start and base; straight, upright, unattached (a curtain wall may be attached); the example is a triangular gable 8400 × 2941",
        example: Some("[[[0,0],[8400,0],[4200,2941]]]"),
        since: "1.0",
    },
    FieldSchema {
        name: "type",
        kind: "string",
        writable: true,
        constraint: "a wall type's name in the project; for a curtain wall its type has a curtain pattern",
        example: Some("\"Interior - 100mm\""),
        since: "1.0",
    },
    FieldSchema {
        name: "level",
        kind: "id",
        writable: true,
        constraint: "base level, by name, id or GUID",
        example: Some("\"Level 1\""),
        since: "1.0",
    },
    FieldSchema {
        name: "start",
        kind: "point",
        writable: true,
        constraint: "[x, y] mm, start of its location line",
        example: Some("[0,0]"),
        since: "1.0",
    },
    FieldSchema {
        name: "end",
        kind: "point",
        writable: true,
        constraint: "[x, y] mm, end of its location line; its profile runs from 0 to this length",
        example: Some("[8400,0]"),
        since: "1.0",
    },
    FieldSchema {
        name: "top_level",
        kind: "id|null",
        writable: true,
        constraint: "a level its top follows; null leaves an unconnected wall `height` tall",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "height",
        kind: "length",
        writable: true,
        constraint: "above 0; used when `top_level` is null, ignored with `top_level`",
        example: Some("2941"),
        since: "1.0",
    },
    FieldSchema {
        name: "base_offset",
        kind: "length",
        writable: true,
        constraint: "its base above its level, mm",
        example: Some("0"),
        since: "1.0",
    },
    FieldSchema {
        name: "top_offset",
        kind: "length",
        writable: true,
        constraint: "added to `top_level` (negative, below it); 0 with no `top_level`",
        example: Some("0"),
        since: "1.0",
    },
    FieldSchema {
        name: "arc",
        kind: "degrees",
        writable: true,
        constraint: "turn from start to end, counter-clockwise; 0 required with a profile",
        example: Some("0"),
        since: "1.0",
    },
    FieldSchema {
        name: "location",
        kind: "enum",
        writable: true,
        constraint: "centre|core-centre|exterior-finish|interior-finish|exterior-core|interior-core",
        example: Some("\"centre\""),
        since: "1.0",
    },
    FieldSchema {
        name: "attach_top",
        kind: "id|null",
        writable: true,
        constraint: "a roof or floor its top follows from below; null clears; an ordinary wall with a profile must be unattached, a curtain wall may be attached",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "attach_base",
        kind: "id|null",
        writable: true,
        constraint: "a roof or floor its base stands on; null clears",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "structural",
        kind: "boolean",
        writable: true,
        constraint: "whether this wall carries load, false by default",
        example: Some("true"),
        since: "1.0",
    },
    FieldSchema {
        name: "room_bounding",
        kind: "boolean",
        writable: true,
        constraint: "whether rooms are bounded by it",
        example: Some("true"),
        since: "1.0",
    },
    FieldSchema {
        name: "room_area",
        kind: "enum|null",
        writable: true,
        constraint: "centre or finish when the project measures rooms by wall; null follows the project's default; ignored while the project measures rooms uniformly",
        example: Some("\"finish\""),
        since: "1.0",
    },
    FieldSchema {
        name: "join",
        kind: "boolean",
        writable: true,
        constraint: "whether its ends join neighbours",
        example: Some("true"),
        since: "1.0",
    },
    FieldSchema {
        name: "slant",
        kind: "degrees",
        writable: true,
        constraint: "-60 to 60 from upright; 0 required with a profile",
        example: Some("0"),
        since: "1.0",
    },
    FieldSchema {
        name: "curtain",
        kind: "object|null",
        writable: true,
        constraint: "curtain wall edits: grids, parts, removed segments, panels; null clears",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "panel_of",
        kind: "object|null",
        writable: true,
        constraint: "the curtain wall cell a panel wall stands in; null clears",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "framing_edits",
        kind: "array",
        writable: true,
        constraint: "hand edits to a framed wall's members; [] clears",
        example: Some("[]"),
        since: "1.0",
    },
    FieldSchema {
        name: "params",
        kind: "map",
        writable: true,
        constraint: "the element's values of project parameters by name",
        example: Some("{}"),
        since: "1.0",
    },
    FieldSchema {
        name: "imported",
        kind: "object|null",
        writable: true,
        constraint: "shape imported from another program; null clears",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "surface_patterns",
        kind: "object|null",
        writable: true,
        constraint: "where the surface pattern on each of its sides starts, how far it is turned and what it is locked to; null clears",
        example: Some("null"),
        since: "1.0",
    },
    FieldSchema {
        name: "sweeps",
        kind: "array",
        writable: true,
        constraint: "its sweeps: profile families carried along its faces (the `wall_sweep` command makes them); [] clears",
        example: Some("[]"),
        since: "1.0",
    },
    FieldSchema {
        name: "reveals",
        kind: "array",
        writable: true,
        constraint: "its reveals: grooves profile families cut along its faces (the `wall_reveal` command makes them); [] clears",
        example: Some("[]"),
        since: "1.0",
    },
    FieldSchema {
        name: "compositions",
        kind: "array",
        writable: true,
        constraint: "its composition snapshots by project phase (the `wall_composition` command makes them); [] clears",
        example: Some("[]"),
        since: "1.0",
    },
    FieldSchema {
        name: "void_cuts",
        kind: "array",
        writable: true,
        constraint: "the components whose voids cut it, by GUID (`cut_geometry` and `uncut_geometry` change them); [] clears",
        example: Some("[]"),
        since: "1.0",
    },
    FieldSchema {
        name: "joined_by",
        kind: "array",
        writable: true,
        constraint: "the walls, floors, roofs and ceilings that cut it, by GUID (`join_geometry` and `unjoin_geometry` change them); [] clears",
        example: Some("[]"),
        since: "1.0",
    },
];

pub static WALL: CategorySchema = CategorySchema {
    name: "wall",
    fields: WALL_FIELDS,
    commands: &["wall", "edit_profile", "modify", "opening", "door", "window", "schema"],
};

pub static GLAZING: CategorySchema = CategorySchema {
    name: "glazing",
    fields: WALL_FIELDS,
    commands: &[
        "glazing",
        "wall",
        "edit_profile",
        "modify",
        "curtain_part",
        "curtain_grid",
        "curtain_segment",
        "curtain_panel_wall",
        "type",
    ],
};

pub static CATEGORIES: &[&CategorySchema] = &[&WALL, &GLAZING];

pub fn category(name: &str) -> Option<&'static CategorySchema> {
    CATEGORIES.iter().copied().find(|c| c.name.eq_ignore_ascii_case(name.trim()))
}

pub fn category_names() -> Vec<&'static str> {
    CATEGORIES.iter().map(|c| c.name).collect()
}

pub fn category_json(name: &str) -> Option<Value> {
    let c = category(name)?;
    Some(json!({
        "category": c.name,
        "fields": c.fields.iter().map(FieldSchema::to_json).collect::<Vec<_>>(),
        "commands": c.commands,
    }))
}

pub struct CommandSchema {
    pub id: &'static str,
    pub parameters: &'static [FieldSchema],
    pub constraint: &'static str,
    pub example: &'static str,
}

pub static COMMAND_SCHEMAS: &[CommandSchema] = &[
    CommandSchema {
        id: "edit_profile",
        parameters: &[
            FieldSchema {
                name: "id",
                kind: "id",
                writable: true,
                constraint: "the wall, by id or GUID",
                example: Some("100006"),
                since: "1.0",
            },
            FieldSchema {
                name: "profile",
                kind: "rings",
                writable: true,
                constraint: "outline + holes of [along, up] mm from its start and base; the first loop is the outline, the rest are holes",
                example: Some("[[[0,0],[8400,0],[4200,2941]]]"),
                since: "1.0",
            },
            FieldSchema {
                name: "sketch",
                kind: "lines",
                writable: true,
                constraint: "lines solved into one outline and its holes, as floor's `sketch`",
                example: Some("[[[0,0],[8400,0]],[[8400,0],[4200,2941]],[[4200,2941],[0,0]]]"),
                since: "1.0",
            },
            FieldSchema {
                name: "reset",
                kind: "boolean",
                writable: true,
                constraint: "true brings the rectangle back",
                example: Some("true"),
                since: "1.0",
            },
        ],
        constraint: "the wall must be straight, upright, not in a curtain wall's cell, and unattached unless it is a curtain wall; give one of `profile`, `sketch` or `reset`",
        example: "{\"id\": 100006, \"profile\": [[[0,0],[8400,0],[4200,2941]]]}",
    },
    CommandSchema {
        id: "opening",
        parameters: &[
            FieldSchema {
                name: "id",
                kind: "id",
                writable: true,
                constraint: "the wall, by id or GUID",
                example: Some("100006"),
                since: "1.0",
            },
            FieldSchema {
                name: "profile",
                kind: "rings",
                writable: true,
                constraint: "outline + holes of [along, up] mm",
                example: Some("[[[0,0],[8000,0],[8000,4000],[0,4000]],[[2000,500],[6000,500],[4000,3000]]]"),
                since: "1.0",
            },
            FieldSchema {
                name: "sketch",
                kind: "lines",
                writable: true,
                constraint: "lines solved into one outline and its holes",
                example: None,
                since: "1.0",
            },
            FieldSchema {
                name: "reset",
                kind: "boolean",
                writable: true,
                constraint: "true removes the profile and its holes",
                example: Some("true"),
                since: "1.0",
            },
        ],
        constraint: "same geometry and limits as `edit_profile`; a hole is a loop inside the wall's outline",
        example: "{\"id\": 100006, \"profile\": [[[0,0],[8000,0],[8000,4000],[0,4000]],[[2000,500],[6000,500],[4000,3000]]]}",
    },
    CommandSchema {
        id: "glazing",
        parameters: &[
            FieldSchema {
                name: "points",
                kind: "points",
                writable: true,
                constraint: "[[x,y],…] location line points",
                example: Some("[[0,0],[8400,0]]"),
                since: "1.0",
            },
            FieldSchema {
                name: "height",
                kind: "length",
                writable: true,
                constraint: "height above the level when unconnected",
                example: Some("2941"),
                since: "1.0",
            },
            FieldSchema {
                name: "profile",
                kind: "rings",
                writable: true,
                constraint: "outline + holes of the curtain wall",
                example: Some("[[[0,0],[8400,0],[4200,2941]]]"),
                since: "1.0",
            },
            FieldSchema {
                name: "sketch",
                kind: "lines",
                writable: true,
                constraint: "lines solved into the curtain wall's profile",
                example: None,
                since: "1.0",
            },
        ],
        constraint: "the project needs a curtain wall type (a new project has Curtain Wall); other fields are `wall`'s",
        example: "{\"points\": [[0,0],[8400,0]], \"height\": 2941, \"profile\": [[[0,0],[8400,0],[4200,2941]]]}",
    },
    CommandSchema {
        id: "edit_shape",
        parameters: &[
            FieldSchema {
                name: "id",
                kind: "id",
                writable: true,
                constraint: "a floor or flat roof by footprint, by id or GUID",
                example: Some("100006"),
                since: "1.0",
            },
            FieldSchema {
                name: "points",
                kind: "array",
                writable: true,
                constraint: "[{at: [x,y], z, id?}, …] heights above the unshaped top",
                example: Some("[{\"at\":[4000,3000],\"z\":-30}]"),
                since: "1.0",
            },
            FieldSchema {
                name: "lines",
                kind: "array",
                writable: true,
                constraint: "[{a: [x,y], b: [x,y], id?}, …] split lines",
                example: Some("[]"),
                since: "1.0",
            },
        ],
        constraint: "a shaped floor has no slope arrow and a shaped roof no slope; drains and falls may shape it for you with `falls`",
        example: "{\"id\": 100006, \"points\": [{\"at\": [4000,3000], \"z\": -30}]}",
    },
];

pub fn command_schema(id: &str) -> Option<&'static CommandSchema> {
    COMMAND_SCHEMAS.iter().find(|c| c.id.eq_ignore_ascii_case(id.trim()))
}

pub fn command_schema_ids() -> Vec<&'static str> {
    COMMAND_SCHEMAS.iter().map(|c| c.id).collect()
}

pub fn command_json(id: &str) -> Option<Value> {
    let cmd = engine::find(id)?;
    let schema = command_schema(cmd.id);
    let mut v = json!({
        "command": cmd.id,
        "label": cmd.label,
        "menu": cmd.menu,
        "shortcut": cmd.shortcut(),
        "params": cmd.params,
        "keywords": cmd.keywords,
        "phrases": cmd.phrases,
        "see_also": cmd.see_also,
        "since": cmd.since,
    });
    if let Some(s) = schema {
        v["parameters"] = json!(s.parameters.iter().map(FieldSchema::to_json).collect::<Vec<_>>());
        v["constraint"] = json!(s.constraint);
        v["example"] = example_value(Some(s.example));
    } else {
        v["parameters"] = Value::Array(doc_parameters(cmd.params));
    }
    Some(v)
}

/// A command's parameters as the braces its doc opens with name them: `{id, at?: [x,y] | wall: id} …`. Each has its `name`,
/// whether it is `optional` (a `?`, or one of several that stand for each other) and what the doc says it is (`kind`).
pub fn doc_parameters(doc: &str) -> Vec<Value> {
    let Some(rest) = doc.trim_start().strip_prefix('{') else { return Vec::new() };
    // Its pieces between the commas and the bars of the outer braces, each with whether a bar stands beside it.
    let (mut depth, mut end, mut start) = (0usize, rest.len(), 0usize);
    let mut pieces: Vec<(usize, usize, bool)> = Vec::new();
    let mut bar = false;
    for (i, ch) in rest.char_indices() {
        match ch {
            '{' | '[' | '(' => depth += 1,
            '}' if depth == 0 => {
                end = i;
                break;
            }
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                pieces.push((start, i, bar));
                (start, bar) = (i + 1, false);
            }
            // A bar is between two parameters, or between two values of one: `{ids | all, side: left | right}`.
            '|' if depth == 0 && (!rest[start..i].contains(':') || names_one(&rest[i + 1..])) => {
                pieces.push((start, i, true));
                (start, bar) = (i + 1, true);
            }
            _ => {}
        }
    }
    pieces.push((start, end, bar));
    let mut out: Vec<Value> = Vec::new();
    for (a, b, either) in pieces {
        let piece = rest.get(a..b).unwrap_or_default().trim();
        let name = &piece[..name_length(piece)];
        if name.is_empty() || out.iter().any(|p| p["name"] == name) {
            continue;
        }
        let after = &piece[name.len()..];
        let optional = either || after.starts_with('?');
        let kind = after.split_once(':').map(|(_, k)| k.trim()).filter(|k| !k.is_empty());
        let mut p = json!({"name": name, "optional": optional});
        if let Some(kind) = kind {
            p["kind"] = json!(kind);
        }
        out.push(p);
    }
    out
}

/// How many bytes of `text`, from its start, are a parameter's name.
fn name_length(text: &str) -> usize {
    text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len())
}

/// Whether `text` opens with a parameter and its kind (`wall: id`), not with a value.
fn names_one(text: &str) -> bool {
    let text = text.trim_start();
    let n = name_length(text);
    n > 0 && text[n..].trim_start_matches('?').starts_with(':')
}

pub fn index_json() -> Value {
    json!({
        "categories": category_names(),
        "detailed": command_schema_ids(),
        "commands": engine::commands().iter().map(|c| c.id).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;

    fn wall_source_field_names() -> Vec<String> {
        let source = include_str!("model.rs");
        let start = source.find("pub struct Wall {").unwrap_or(0);
        let rest = &source[start..];
        let end = rest.find("\n}").map(|i| i + 2).unwrap_or(rest.len());
        let body = &rest[..end];
        let mut names = Vec::new();
        let mut rename: Option<String> = None;
        for line in body.lines() {
            let t = line.trim();
            if let Some(attr) = t.strip_prefix("#[serde(") {
                if let Some(pos) = attr.find("rename = \"") {
                    let tail = &attr[pos + 10..];
                    if let Some(q) = tail.find('"') {
                        rename = Some(tail[..q].to_string());
                    }
                }
                continue;
            }
            if let Some(field) = t.strip_prefix("pub ") {
                if let Some(colon) = field.find(':') {
                    let name = field[..colon].trim().to_string();
                    names.push(rename.take().unwrap_or(name));
                }
            } else if !t.starts_with("///") && !t.starts_with("//") {
                rename = None;
            }
        }
        names
    }

    /// Every command there is has a schema: a table written for it, or its parameters as its doc names them.
    #[test]
    fn every_command_has_a_schema_with_its_parameters() {
        let index = index_json();
        for c in engine::commands() {
            assert!(index["commands"].as_array().is_some_and(|a| a.contains(&json!(c.id))), "{}", c.id);
            let v = command_json(c.id).unwrap_or_else(|| panic!("`{}` has no schema", c.id));
            let doc = c.params.trim_start();
            if doc.starts_with('{') && !doc.starts_with("{}") {
                let named = v["parameters"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|p| p["name"].is_string()));
                assert!(named, "`{}`: no parameter read from {}", c.id, doc.chars().take(120).collect::<String>());
            }
        }
    }

    #[test]
    fn a_docs_braces_give_its_parameters() {
        let doc = "{at: [x,y] | wall: id, side?: left | right, box?: {w, d}, …fields} makes {a: 1} of it";
        assert_eq!(
            doc_parameters(doc),
            vec![
                json!({"name": "at", "optional": true, "kind": "[x,y]"}),
                json!({"name": "wall", "optional": true, "kind": "id"}),
                json!({"name": "side", "optional": true, "kind": "left | right"}),
                json!({"name": "box", "optional": true, "kind": "{w, d}"}),
            ]
        );
        let bars: Vec<Value> = doc_parameters("{id, profile | reset}").iter().map(|p| p["optional"].clone()).collect();
        assert_eq!(bars, [false, true, true]);
        assert!(doc_parameters("").is_empty() && doc_parameters("no parameters").is_empty() && doc_parameters("{unclosed").len() == 1);
    }

    #[test]
    fn schema_lists_every_writable_field_of_a_wall() {
        let schema: Vec<String> = WALL_FIELDS.iter().map(|f| f.name.to_string()).collect();
        let mut expected = wall_source_field_names();
        expected.retain(|n| !["colour"].contains(&n.as_str()));
        let mut missing: Vec<&String> = expected.iter().filter(|n| !schema.contains(n)).collect();
        let extra: Vec<&String> = schema.iter().filter(|n| !expected.contains(n)).collect();
        missing.sort();
        let extra: Vec<&String> = extra.into_iter().collect();
        assert!(missing.is_empty(), "schema misses Wall fields: {missing:?}");
        assert!(extra.is_empty(), "schema lists fields Wall does not have: {extra:?}");
        let profile = WALL_FIELDS.iter().find(|f| f.name == "profile").expect("profile field");
        assert!(profile.constraint.contains("unattached") && profile.example.is_some());
    }

    #[test]
    fn the_fields_a_schema_names_are_accepted_by_modify() {
        for cat in CATEGORIES {
            for field in cat.fields {
                let mut s = Session::new();
                let made =
                    s.execute("wall", &json!({"points": [[0, 0], [8400, 0]], "height": 2941})).unwrap_or_else(|e| panic!("wall: {e}"));
                let id = made["ids"][0].as_u64().unwrap_or(0);
                let mut p = serde_json::Map::new();
                p.insert("id".into(), json!(id));
                p.insert(field.name.into(), example_value(field.example));
                if let Err(e) = s.execute("modify", &Value::Object(p)) {
                    panic!("{} {}: {e}", cat.name, field.name);
                }
            }
        }
    }

    #[test]
    fn an_unknown_field_in_modify_points_at_the_schema() {
        let mut s = Session::new();
        let made = s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap_or_else(|e| panic!("{e}"));
        let id = made["ids"][0].as_u64().unwrap_or(0);
        let e = s.execute("modify", &json!({"id": id, "nonsense": 1})).err().unwrap_or_default();
        assert!(e.contains("unknown field"), "{e}");
        assert!(e.contains("schema {category: \"wall\"}"), "{e}");
        assert!(e.contains("edit_profile"), "{e}");
    }

    #[test]
    fn a_typo_suggests_the_nearest_field() {
        let mut s = Session::new();
        let made = s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap_or_else(|e| panic!("{e}"));
        let id = made["ids"][0].as_u64().unwrap_or(0);
        let e = s.execute("modify", &json!({"id": id, "profle": []})).err().unwrap_or_default();
        assert!(e.contains("did you mean `profile`"), "{e}");
    }
}
