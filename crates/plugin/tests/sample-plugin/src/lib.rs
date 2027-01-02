//! A plugin built with the guest SDK, for the host's tests: the rooms' areas, read with a command and written back
//! into the project with another. It is the end-to-end check of the SDK — `export!`, `bimcraft_alloc`/`bimcraft_free`,
//! `bimcraft_run` and reading the call's pointers out of linear memory — not a user-facing example: the repository
//! has none, and `docs/areas/plugins.md` is what an author builds from.

use bimcraft_plugin_sdk::{Value, execute, info_log};
use serde_json::json;

/// How many rooms there are and how much floor they have, m².
fn areas(params: &Value) -> Result<Value, String> {
    let mut query = json!({"category": "room", "limit": 5000});
    if let Some(level) = params.get("level").filter(|v| !v.is_null()) {
        query["level"] = level.clone();
    }
    let rooms = execute("elements", &query)?;
    let list = rooms["elements"].as_array().cloned().unwrap_or_default();
    let total: f64 = list.iter().filter_map(|r| r["area_m2"].as_f64()).sum();
    let total = if total == 0.0 { 0.0 } else { (total * 100.0).round() / 100.0 };
    Ok(json!({
        "rooms": rooms["count"].as_u64().unwrap_or(list.len() as u64),
        "total_area_m2": total,
    }))
}

/// `summary`: read only, so it makes no undo step.
fn summary(params: &Value) -> Result<Value, String> {
    let report = areas(params)?;
    info_log(&format!("{} room(s), {} m²", report["rooms"], report["total_area_m2"]));
    Ok(report)
}

/// `write_note`: one command, so the whole call is one undo step.
fn write_note(params: &Value) -> Result<Value, String> {
    let report = areas(params)?;
    let rooms = report["rooms"].as_u64().unwrap_or(0);
    if rooms == 0 {
        return Err("there are no rooms to sum: draw walls round a room first".to_string());
    }
    let at = params.get("at").cloned().unwrap_or_else(|| json!([0, 0]));
    let text = format!("Rooms: {rooms} · {} m²", report["total_area_m2"]);
    let note = execute("text", &json!({"at": at, "text": text}))?;
    info_log(&format!("wrote the area note at {}", note["id"]));
    Ok(json!({"note": note["id"], "rooms": rooms, "total_area_m2": report["total_area_m2"]}))
}

/// `panel_catalog`: the rows of a list panel for the MCP script tools: one single-batch row with fields,
/// one multi-batch row, one that fails in its second batch and one read-only check row.
fn panel_catalog(_: &Value) -> Result<Value, String> {
    Ok(json!({
        "panel": {"list": {"rows": [
            {"id": "one", "title": "One level", "subtitle": "makes a level", "icon": "script",
             "fields": [
                 {"id": "elevation", "type": "number", "title": "Elevation", "minimum": 0, "maximum": 100000, "required": true},
                 {"id": "name", "type": "string", "title": "Name", "default": "From plugin"},
                 {"id": "style", "type": "string", "title": "Style", "enum": ["plain", "bold"], "default": "plain"}
             ],
             "actions": [
                 {"label": "Run", "function": "run_script", "icon": "play"},
                 {"label": "Check", "function": "check_script"}
             ]},
            {"id": "multi", "title": "Several levels", "subtitle": "one batch per level", "icon": "script",
             "fields": [{"id": "batches", "type": "integer", "title": "Batches", "minimum": 1, "maximum": 4, "required": true}],
             "actions": [{"label": "Run", "function": "run_script"}]},
            {"id": "broken", "title": "Fails in the second batch", "icon": "script", "fields": [],
             "actions": [{"label": "Run", "function": "run_script"}]},
            {"id": "read", "title": "Count levels", "icon": "report", "fields": [],
             "actions": [{"label": "Count", "function": "check_script", "icon": "play"}]}
        ]}}
    }))
}

/// `run_script`: the list row's action. `one` makes one level and reports in the chosen style; `multi` runs
/// `batches` batches with `next` (each with `__run` and `__step`); `broken` changes a level in its first batch and
/// fails in its second.
fn run_script(params: &Value) -> Result<Value, String> {
    let row = params.get("row").and_then(Value::as_str).unwrap_or("");
    match row {
        "one" => {
            let elevation = params.get("elevation").and_then(Value::as_f64).ok_or("`elevation` is required")?;
            let name = params.get("name").and_then(Value::as_str).unwrap_or("From plugin");
            let style = params.get("style").and_then(Value::as_str).unwrap_or("plain");
            let made = execute("level", &json!({"elevation": elevation, "name": name}))?;
            let text = if style == "bold" {
                format!("**made {name}** at {}", made["id"])
            } else {
                format!("made {name} at {}", made["id"])
            };
            Ok(json!({"report": {"text": text, "format": "markdown"}, "made": made["id"]}))
        }
        "multi" => {
            let total = params.get("batches").and_then(Value::as_u64).unwrap_or(1).min(4);
            let step = params.get("__step").and_then(Value::as_u64).unwrap_or(0);
            if !params.get("__run").is_some_and(|v| v == &Value::Bool(true)) && step > 0 {
                return Err("a following batch needs `__run`".to_string());
            }
            execute("level", &json!({"elevation": 4100 + step * 100, "name": format!("Batch {}", step + 1)}))?;
            if step + 1 < total {
                let report = if step == 0 { json!(format!("part {}", step + 1)) } else { json!({"text": format!("part {}", step + 1), "format": "text"}) };
                Ok(json!({"report": report, "next": {"__run": true, "__step": step + 1}}))
            } else {
                Ok(json!({"report": {"text": format!("all {} parts", total), "format": "markdown"}}))
            }
        }
        "broken" => {
            let step = params.get("__step").and_then(Value::as_u64).unwrap_or(0);
            if step == 0 {
                execute("level", &json!({"elevation": 6500, "name": "First batch"}))?;
                Ok(json!({"report": "first batch done", "next": {"__step": 1}}))
            } else {
                execute("level", &json!({"elevation": 6600, "name": "Should roll back"}))?;
                Err("the second batch failed after a change".to_string())
            }
        }
        "read" => check_script(params),
        other => Err(format!("unknown row `{other}`")),
    }
}

/// `check_script`: reads the number of levels and reports it, never changing the project.
fn check_script(_: &Value) -> Result<Value, String> {
    let levels = execute("elements", &json!({"category": "level"}))?;
    Ok(json!({"report": format!("{} level(s)", levels["count"].as_u64().unwrap_or(0))}))
}

bimcraft_plugin_sdk::export! {
    "summary" => summary,
    "write_note" => write_note,
    "fail" => fail,
    "open_file" => open_file,
    "panel_summary" => panel_summary,
    "panel_catalog" => panel_catalog,
    "run_script" => run_script,
    "check_script" => check_script,
}

/// `panel_summary`: the palette's button and its refresh. The answer's `panel` fills the palette's table, text and
/// badge; the values it sends back are those of the widgets the call got.
fn panel_summary(params: &Value) -> Result<Value, String> {
    let report = areas(params)?;
    let rooms = report["rooms"].as_u64().unwrap_or(0);
    let area = report["total_area_m2"].clone();
    let level = params.get("level").cloned().unwrap_or(Value::Null);
    Ok(json!({
        "panel": {
            "values": {"level": level},
            "text": format!("{rooms} room(s), {area} m²"),
            "table": {"rows": [["Rooms", rooms], ["Area, m²", area]]},
            "badge": rooms.to_string(),
            "error": null
        }
    }))
}

/// `open_file`: opens the project at `path` in place of this one, which is what a plugin does with the `files`
/// permission. The window asks for the file when its manifest makes `path` required.
fn open_file(params: &Value) -> Result<Value, String> {
    let path = params.get("path").and_then(Value::as_str).filter(|p| !p.is_empty()).ok_or("`path` is required")?;
    let reply = execute("open", &json!({"path": path}))?;
    Ok(json!({"report": format!("OPENED {path}"), "open": reply}))
}

/// `fail`: changes the model, then fails, which is how a call's transaction is tested: nothing may stay.
fn fail(_: &Value) -> Result<Value, String> {
    execute("level", &json!({"elevation": 1200, "name": "Half done"}))?;
    Err("the plugin changed the project and then failed".to_string())
}