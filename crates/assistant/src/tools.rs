//! The tools the model is offered: the MCP server's reading and editing ones, run on the window's session through the same
//! [`bridge::run`] that answers an agent connected to the window, so they follow its rules (a project is never replaced, and a
//! window that lets agents only read lets the assistant only read). On top of that: no command that reads or writes a file (a
//! model steered by a note inside the project must not be able to write the user's disk), no picture (the model has no use for
//! a PNG's bytes), and every answer is capped at [`MAX_RESULT`].

use bimcraft_core::bridge::{self, Access, Request};
use bimcraft_core::engine::{Session, find, touches_files};
use serde_json::{Value, json};

use crate::{Call, MAX_RESULT, MAX_TODO_TEXT, MAX_TODOS, clip};

/// The tool that writes the checklist the user watches. It changes no part of the project: the chat keeps what it says.
pub const TODO: &str = "todo_write";

/// A search of the commands that finds more than this gives their headings; the one whose id was asked for stays whole.
const MAX_WHOLE: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    InProgress,
    Completed,
}

/// One step of the model's checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub content: String,
    pub status: Status,
}

/// The checklist a `todo_write` call writes, whole (each call replaces the list). `Err` is what the model is told.
pub fn todos(args: &Value) -> Result<Vec<Todo>, String> {
    let list = args.get("todos").and_then(Value::as_array).ok_or("`todo_write` needs `todos`, an array of {content, status}")?;
    if list.len() > MAX_TODOS {
        return Err(format!("a checklist has at most {MAX_TODOS} items: keep the steps that matter"));
    }
    list.iter()
        .map(|item| {
            let content =
                item["content"].as_str().map(str::trim).filter(|c| !c.is_empty()).ok_or("each item needs a `content`, some text")?;
            let status = match item["status"].as_str() {
                Some("pending") => Status::Pending,
                Some("in_progress") => Status::InProgress,
                Some("completed") => Status::Completed,
                _ => return Err("each item's `status` is pending, in_progress or completed".to_string()),
            };
            Ok(Todo { content: clip(content, MAX_TODO_TEXT), status })
        })
        .collect()
}

pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// JSON Schema of its arguments: plain types only, so all three providers take it.
    pub schema: Value,
}

pub fn all() -> Vec<Tool> {
    vec![
        Tool {
            name: "execute",
            about: "Run a BIMCraft command with JSON params, e.g. wall {points: [[0,0],[5000,0]]}, door {at: [2500, 0]}, room {point: [x, y], name}, \
                    modify {id, ...fields}, delete {ids}. list_commands shows every command with its parameters. A command that fails changes nothing.",
            schema: json!({"type": "object", "properties": {
                "command": {"type": "string", "description": "a command id such as wall, or its shortcut"},
                "params": {"type": "object", "description": "the command's parameters, as JSON"},
            }, "required": ["command"]}),
        },
        Tool {
            name: "list_commands",
            about: "The commands with their id, label, shortcut and parameters. Pass a filter (part of an id, label, menu, shortcut, keyword or task phrase, in English or Russian): the whole list is long.",
            schema: json!({"type": "object", "properties": {"filter": {"type": "string", "description": "part of an id, label, menu, shortcut, keyword or phrase"}}}),
        },
        Tool {
            name: "inspect_model",
            about: "The project at a glance: levels, element counts, types, warnings and undo history.",
            schema: json!({"type": "object", "properties": {}}),
        },
        Tool {
            name: "query_elements",
            about: "Elements with their six-digit id and their guid, their fields and derived values (wall length and height, room area, door position). \
                    Filter by category, level, a field of the category's schedule, the element they are hosted in, or the room a component stands in; page with limit and offset.",
            schema: json!({"type": "object", "properties": {
                "category": {"type": "string", "description": "such as wall, door, window, room, floor"},
                "level": {"type": "string", "description": "a level's name"},
                "field": {"type": "string", "description": "a field the category's schedule has: Type, Mark, a project parameter"},
                "value": {"type": ["string", "number", "boolean"], "description": "the value the field holds: text, a number (mm, m² for an area), true or false; \"\" for text with none"},
                "host": {"type": ["string", "number"], "description": "an element's id or GUID: the doors, windows, components, bars or railings hosted in it"},
                "room": {"type": ["string", "number"], "description": "a room's id or GUID: the components that stand in it"},
                "limit": {"type": "integer", "description": "at most this many (50 by default, 200 at most)"},
                "offset": {"type": "integer", "description": "skip this many"},
            }}),
        },
        Tool {
            name: TODO,
            about: "Show the user your checklist for a request of three or more steps: the whole list each time, with exactly one item in_progress. \
                    Call it again as each step finishes. It changes nothing in the project.",
            schema: json!({"type": "object", "properties": {
                "todos": {"type": "array", "description": "every step, in order", "items": {"type": "object", "properties": {
                    "content": {"type": "string", "description": "the step, short and imperative"},
                    "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
                }, "required": ["content", "status"]}},
            }, "required": ["todos"]}),
        },
    ]
}

/// A tool's result as text for the model: compact JSON, cut at [`MAX_RESULT`] bytes, saying what was left out.
pub fn to_text(v: &Value) -> String {
    let text = v.to_string();
    if text.len() <= MAX_RESULT {
        return text;
    }
    let mut cut = MAX_RESULT;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}… [{} more bytes left out: ask for less, with a filter, a category or a limit]", &text[..cut], text.len() - cut)
}

fn exec(session: &mut Session, command: &str, params: Value, access: Access) -> Result<Value, String> {
    bridge::run(session, &Request::Execute { command: command.into(), params, read_only: false }, access)
}

/// Runs a call on the session. `Err` is what the model is told went wrong.
pub fn run(session: &mut Session, call: &Call, access: Access) -> Result<Value, String> {
    let args = match &call.args {
        Value::Object(_) => call.args.clone(),
        Value::Null => json!({}),
        _ => return Err(format!("the arguments of `{}` must be a JSON object", call.name)),
    };
    match call.name.as_str() {
        "execute" => {
            let command = args["command"].as_str().ok_or("`execute` needs a `command`, a string")?;
            let params = match args.get("params") {
                None | Some(Value::Null) => json!({}),
                Some(p @ Value::Object(_)) => p.clone(),
                // Gemini declares the free-form object as text.
                Some(Value::String(s)) => serde_json::from_str(s).ok().filter(Value::is_object).ok_or("`params` is a JSON object")?,
                Some(_) => return Err("`params` is a JSON object".into()),
            };
            if let Some(c) = find(command) {
                if c.id == "render" {
                    return Err("the assistant cannot look at pictures: query_elements and inspect_model say what is there".into());
                }
                if touches_files(c, &params).is_some() {
                    return Err(format!(
                        "`{}` with those params reads or writes a file, which the assistant never does: the user opens, saves and exports from the File menu",
                        c.id
                    ));
                }
            }
            exec(session, command, params, access)
        }
        "list_commands" => {
            let filter = args["filter"].as_str().unwrap_or_default();
            let all = bridge::run(session, &Request::Catalog, access)?;
            let found = bimcraft_core::catalog::filter_catalog(&all, filter, false, false);
            let rows = found.as_array().map(Vec::as_slice).unwrap_or_default();
            Ok(bimcraft_core::catalog::listed(rows, filter, MAX_WHOLE, &["id", "label", "aliases", "menu", "plugin"])
                .map_or(found.clone(), Value::Array))
        }
        "inspect_model" => exec(session, "inspect", json!({}), access),
        "query_elements" => {
            let mut params = serde_json::Map::new();
            for key in ["category", "level", "field", "value", "host", "room", "offset"] {
                if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
                    params.insert(key.into(), v.clone());
                }
            }
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, 200);
            params.insert("limit".into(), json!(limit));
            exec(session, "elements", Value::Object(params), access)
        }
        TODO => todos(&args).map(|_| json!("checklist shown")),
        other => Err(format!("unknown tool `{}`: execute, list_commands, inspect_model, query_elements or todo_write", clip(other, 40))),
    }
}
