//! Host logic for the MCP script tools (`plugin_script_list` and `plugin_script_run`): the catalog of a loaded
//! plugin's list panels as `panel.list.rows`, validation of a row's action and field values, the batch loop over
//! `next`, the joined report and the undo-step names a run is merged under.
//!
//! The plugin's panels and functions are the ones ABI 3/4 already declares; nothing here knows a particular plugin.
//! A catalog call only reads: callers run it through [`Session::reading`] so a panel function that changes the model
//! is refused and taken back.

use serde_json::{Map, Value, json};

use bimcraft_core::engine::Session;

use crate::{ICONS, Level, ListAction, ListRow, PanelAnswer, Plugins, Widget, command_id};

/// Why a catalog-only call may not change the project, when the caller has no stricter wording of its own.
pub const CATALOG_READ_ONLY: &str = "listing plugin scripts only reads the project";

/// The format of a plugin's `report`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Markdown,
}

impl ReportFormat {
    /// The format a report object names; `None` when it names one this version doesn't know.
    pub fn named(name: &str) -> Option<ReportFormat> {
        match name {
            "text" => Some(ReportFormat::Text),
            "markdown" => Some(ReportFormat::Markdown),
            _ => None,
        }
    }

    /// Its name in a report object.
    pub fn name(self) -> &'static str {
        match self {
            ReportFormat::Text => "text",
            ReportFormat::Markdown => "markdown",
        }
    }
}

/// What a plugin answer's `report` holds: a string is plain text, an object carries `text` and an optional `format`
/// (`text` or `markdown`). Anything else is refused with one line that says why; the call itself doesn't fail.
pub fn report_parts(report: &Value) -> Result<(String, ReportFormat), String> {
    match report {
        Value::String(text) => Ok((text.clone(), ReportFormat::Text)),
        Value::Object(fields) => {
            let Some(text) = fields.get("text").and_then(Value::as_str) else {
                return Err("report.text must be a string".to_string());
            };
            let format = match fields.get("format") {
                None => ReportFormat::Text,
                Some(Value::String(name)) => ReportFormat::named(name)
                    .ok_or_else(|| format!("report.format `{name}` isn't known: only `text` and `markdown` are"))?,
                Some(other) => return Err(format!("report.format must be a string, not {other}")),
            };
            Ok((text.to_string(), format))
        }
        other => Err(format!("report must be a string or an object with `text`, not {other}")),
    }
}

/// The reports of a run's batches, joined the way the panel joins them: an empty line between parts, and Markdown
/// when at least one part is Markdown. A part the host can't read is a warning in the plugin log, never an error.
#[derive(Clone, Debug, Default)]
pub struct Reports {
    text: String,
    markdown: bool,
}

impl Reports {
    /// Adds `answer`'s `report`, when it has one; a broken report is logged under `plugin`.
    pub fn push(&mut self, answer: &Value, plugin: &str, plugins: &Plugins) {
        if let Some(report) = answer.get("report") {
            self.push_report(report, plugin, plugins);
        }
    }

    /// Adds one `report` value, logging a broken one under `plugin`.
    pub fn push_report(&mut self, report: &Value, plugin: &str, plugins: &Plugins) {
        match report_parts(report) {
            Ok((text, format)) => {
                if !self.text.is_empty() {
                    self.text.push_str("\n\n");
                }
                self.text.push_str(&text);
                self.markdown |= format == ReportFormat::Markdown;
            }
            Err(why) => plugins.note(plugin, Level::Warning, why),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The tool's `report`: the joined text and its format, or `null` when no batch reported anything.
    pub fn json(&self) -> Value {
        if self.text.is_empty() {
            Value::Null
        } else {
            let format = if self.markdown { "markdown" } else { "text" };
            json!({"text": self.text, "format": format})
        }
    }
}

/// Adding a batch's `report` to `reports`, as [`Reports::push`] does.
pub fn collect_report(reports: &mut Reports, answer: &Value, plugin: &str, plugins: &Plugins) {
    reports.push(answer, plugin, plugins);
}

/// A row of a list panel, described for an MCP agent.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptEntry {
    pub plugin: String,
    pub panel: String,
    pub row: ListRow,
}

impl ScriptEntry {
    /// Its JSON in `plugin_script_list`: the row's title, subtitle and icon when they are there, its fields and its
    /// actions.
    pub fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("plugin".into(), json!(self.plugin));
        out.insert("panel".into(), json!(self.panel));
        out.insert("row".into(), json!(self.row.id));
        out.insert("title".into(), json!(self.row.title));
        if !self.row.subtitle.is_empty() {
            out.insert("subtitle".into(), json!(self.row.subtitle));
        }
        if let Some(icon) = &self.row.icon {
            out.insert("icon".into(), json!(icon));
        }
        out.insert("fields".into(), json!(self.row.fields));
        let actions: Vec<Value> = self
            .row
            .actions
            .iter()
            .map(|action| {
                let mut a = Map::new();
                a.insert("label".into(), json!(action.label));
                a.insert("function".into(), json!(action.function));
                if let Some(icon) = &action.icon {
                    a.insert("icon".into(), json!(icon));
                }
                Value::Object(a)
            })
            .collect();
        out.insert("actions".into(), Value::Array(actions));
        Value::Object(out)
    }
}

/// One plugin or panel whose catalog couldn't be read; it never fails the list of the others.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptIssue {
    pub plugin: String,
    pub panel: String,
    pub error: String,
}

impl ScriptIssue {
    pub fn json(&self) -> Value {
        json!({"plugin": self.plugin, "panel": self.panel, "error": self.error})
    }
}

/// The answer of `plugin_script_list`: the rows of the list panels, and each catalog error.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptCatalog {
    pub scripts: Vec<ScriptEntry>,
    pub errors: Vec<ScriptIssue>,
}

impl ScriptCatalog {
    pub fn json(&self) -> Value {
        json!({
            "scripts": self.scripts.iter().map(ScriptEntry::json).collect::<Vec<_>>(),
            "errors": self.errors.iter().map(ScriptIssue::json).collect::<Vec<_>>(),
        })
    }
}

/// Whether a widget, or a widget inside its row or group, is a list.
fn has_list(widget: &Widget) -> bool {
    matches!(widget, Widget::List { .. }) || widget.children().iter().any(has_list)
}

/// A loaded plugin by its id.
fn loaded<'a>(plugins: &'a Plugins, id: &str) -> Option<&'a crate::Plugin> {
    plugins.plugins.iter().find(|p| p.manifest.id == id && p.status.is_loaded())
}

/// Reads the scripts of the loaded plugins' list panels by calling each panel's `on_open` (when it has one) or
/// `refresh` with no parameters, as the window does when it shows the panel. `plugin` and `panel` filter the rows;
/// an unknown plugin, a plugin that isn't loaded, or a `panel` that names no list panel is an error. A panel's own
/// call error is a [`ScriptIssue`] and doesn't fail the other panels.
///
/// `call` runs `plugin:<id>:<function>` on the session; the caller wraps this in [`Session::reading`] (see
/// [`list_scripts`]).
pub fn list_scripts_with(
    plugins: &Plugins,
    plugin: Option<&str>,
    panel: Option<&str>,
    call: &mut dyn FnMut(&str, &Value) -> Result<Value, String>,
) -> Result<ScriptCatalog, String> {
    if let Some(name) = plugin {
        match plugins.plugins.iter().find(|p| p.manifest.id == name) {
            None => return Err(format!("there is no plugin `{name}` in the plugins folder")),
            Some(p) if !p.status.is_loaded() => {
                let why = match &p.status {
                    crate::Status::Disabled => "is disabled".to_string(),
                    crate::Status::Failed(e) => format!("failed to load: {e}"),
                    crate::Status::Loaded => "isn't loaded".to_string(),
                };
                return Err(format!("plugin `{name}` {why}"));
            }
            Some(_) => {}
        }
    }
    let mut catalog = ScriptCatalog::default();
    let mut found_panel = false;
    let empty = json!({});
    for palette in plugins.panels() {
        if plugin.is_some_and(|name| palette.plugin != name) {
            continue;
        }
        if panel.is_some_and(|id| palette.id != id) {
            continue;
        }
        if !palette.widgets.iter().any(has_list) {
            continue;
        }
        found_panel = true;
        let Some(loaded) = loaded(plugins, &palette.plugin) else { continue };
        let Some(function) = palette.on_open.as_deref().or(palette.refresh.as_deref()) else { continue };
        if !loaded.manifest.functions.iter().any(|f| f.id == function) {
            catalog.errors.push(ScriptIssue {
                plugin: palette.plugin.clone(),
                panel: palette.id.clone(),
                error: format!("the panel calls `{function}`, which this plugin hasn't"),
            });
            continue;
        }
        let command = command_id(&palette.plugin, function);
        let answer = match call(&command, &empty) {
            Ok(value) => value,
            Err(error) => {
                catalog.errors.push(ScriptIssue { plugin: palette.plugin.clone(), panel: palette.id.clone(), error });
                continue;
            }
        };
        let Some(panel_value) = answer.get("panel").filter(|value| !value.is_null()) else { continue };
        let parsed = match PanelAnswer::from_json(panel_value) {
            Ok(answer) => answer,
            Err(why) => {
                catalog.errors.push(ScriptIssue {
                    plugin: palette.plugin.clone(),
                    panel: palette.id.clone(),
                    error: format!("the panel's answer: {why}"),
                });
                continue;
            }
        };
        let Some(list) = parsed.list else { continue };
        let functions: Vec<&str> = loaded.manifest.functions.iter().map(|f| f.id.as_str()).collect();
        for mut row in list.rows {
            if let Some(icon) = &row.icon
                && !ICONS.contains(&icon.as_str())
            {
                plugins.note(
                    &palette.plugin,
                    Level::Warning,
                    format!("the row `{}` names the icon `{icon}`, which the host hasn't", row.id),
                );
                row.icon = None;
            }
            for action in &mut row.actions {
                if let Some(icon) = &action.icon
                    && !ICONS.contains(&icon.as_str())
                {
                    action.icon = None;
                }
            }
            row.actions.retain(|action| {
                let known = functions.contains(&action.function.as_str());
                if !known {
                    plugins.note(
                        &palette.plugin,
                        Level::Warning,
                        format!("the row `{}` calls `{}`, which this plugin hasn't", row.id, action.function),
                    );
                }
                known
            });
            catalog.scripts.push(ScriptEntry { plugin: palette.plugin.clone(), panel: palette.id.clone(), row });
        }
    }
    if let Some(name) = panel
        && !found_panel
    {
        let available: Vec<String> = plugins
            .panels()
            .into_iter()
            .filter(|p| plugin.is_none_or(|want| p.plugin == want) && p.widgets.iter().any(has_list))
            .map(|p| format!("{}:{}", p.plugin, p.id))
            .collect();
        return Err(if available.is_empty() {
            format!("there is no list panel `{name}`")
        } else {
            format!("there is no list panel `{name}`; list panels: {}", available.join(", "))
        });
    }
    Ok(catalog)
}

/// [`list_scripts_with`] on `session` in a read-only transaction, so the catalog never changes the project or its
/// history, whatever a panel's function tries.
pub fn list_scripts(plugins: &Plugins, session: &mut Session, plugin: Option<&str>, panel: Option<&str>) -> Result<ScriptCatalog, String> {
    session.reading(CATALOG_READ_ONLY, |s| list_scripts_with(plugins, plugin, panel, &mut |command, params| s.execute(command, params)))
}

/// The action and values of a run, checked against a row of the catalog: the command to call, its parameters and
/// the undo step each batch makes.
#[derive(Clone, Debug)]
pub struct ScriptRunPlan {
    pub plugin: String,
    pub panel: String,
    pub row: ListRow,
    pub action: ListAction,
    /// The provided values only: a missing optional field isn't filled in, so the plugin applies its own default.
    pub values: Map<String, Value>,
    pub command: String,
    /// The step label the registered command makes (`<plugin name>: <function label>`).
    pub step: String,
}

/// Where a run is, for error messages.
#[derive(Clone, Copy, Debug)]
pub struct RunContext<'a> {
    pub plugin: &'a str,
    pub panel: &'a str,
    pub row: &'a str,
    pub action: &'a str,
}

impl ScriptRunPlan {
    /// The first batch's parameters: the row's id and the provided field values (the id wins, as the panel does).
    pub fn initial_params(&self) -> Map<String, Value> {
        let mut params = self.values.clone();
        params.insert("row".into(), json!(self.row.id));
        params
    }

    pub fn context(&self) -> RunContext<'_> {
        RunContext { plugin: &self.plugin, panel: &self.panel, row: &self.row.id, action: &self.action.function }
    }
}

/// The step label a finished run is renamed to, as the window's panel job names it.
pub fn all_batches_label(step: &str) -> String {
    format!("{step} (all batches)")
}

/// Where a run request names its script, for an error before the row and action are resolved.
pub fn run_place(plugin: &str, panel: Option<&str>, row: &str, action: Option<&str>) -> String {
    let action = action.unwrap_or("(default)");
    match panel {
        Some(panel) => format!("plugin `{plugin}`, panel `{panel}`, row `{row}`, action `{action}`"),
        None => format!("plugin `{plugin}`, row `{row}`, action `{action}`"),
    }
}

/// The offered rows of the catalog (or all when a panel filter finds none), capped for an error message.
fn offered_rows(catalog: &ScriptCatalog, panel: Option<&str>) -> Vec<String> {
    let mut rows: Vec<String> =
        catalog.scripts.iter().filter(|e| panel.is_none_or(|p| e.panel == p)).map(|e| format!("{}:{}", e.panel, e.row.id)).collect();
    if rows.is_empty() {
        rows = catalog.scripts.iter().map(|e| format!("{}:{}", e.panel, e.row.id)).collect();
    }
    rows.sort();
    rows.dedup();
    if rows.len() > 20 {
        rows.truncate(20);
        rows.push("...".into());
    }
    rows
}

/// The row and plugin a run names, when more than one panel can match.
pub fn resolve_entry<'a>(catalog: &'a ScriptCatalog, plugin: &str, panel: Option<&str>, row: &str) -> Result<&'a ScriptEntry, String> {
    let matches: Vec<&ScriptEntry> =
        catalog.scripts.iter().filter(|e| e.plugin == plugin && e.row.id == row && panel.is_none_or(|p| e.panel == p)).collect();
    match matches.as_slice() {
        [one] => Ok(one),
        [] => {
            let rows = offered_rows(catalog, panel);
            let scope = match panel {
                Some(p) => format!("panel `{p}` of plugin `{plugin}`"),
                None => format!("plugin `{plugin}`"),
            };
            let mut message = format!("{scope} has no row `{row}`");
            if !rows.is_empty() {
                message.push_str(&format!("; rows: {}", rows.join(", ")));
            }
            if !catalog.errors.is_empty() {
                let errors: Vec<String> = catalog.errors.iter().map(|e| format!("{}: {}", e.panel, e.error)).collect();
                message.push_str(&format!("; catalog errors: {}", errors.join("; ")));
            }
            Err(message)
        }
        many => {
            let mut panels: Vec<String> = many.iter().map(|e| e.panel.clone()).collect();
            panels.sort();
            panels.dedup();
            if panels.len() == 1 {
                Err(format!("row `{row}` appears more than once in panel `{}` of plugin `{plugin}`", panels[0]))
            } else {
                let names: Vec<String> = panels.iter().map(|p| format!("`{p}`")).collect();
                Err(format!("row `{row}` of plugin `{plugin}` is in more than one panel ({}); pass `panel`", names.join(", ")))
            }
        }
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

fn action_names(row: &ListRow) -> String {
    if row.actions.is_empty() {
        "none".to_string()
    } else {
        row.actions.iter().map(|a| format!("`{}` ({})", a.function, a.label)).collect::<Vec<_>>().join(", ")
    }
}

fn field_ids(row: &ListRow) -> Vec<String> {
    row.fields.iter().filter_map(|field| field.get("id").and_then(Value::as_str)).map(str::to_string).collect()
}

fn type_name(ty: &str) -> &'static str {
    match ty {
        "boolean" => "a boolean",
        "integer" => "an integer",
        "number" => "a number",
        "string" => "a string",
        "array" => "an array",
        "object" => "an object",
        _ => "that type",
    }
}

fn matches_type(ty: &str, value: &Value) -> bool {
    match ty {
        "boolean" => value.is_boolean(),
        "integer" => match value {
            Value::Number(n) => n.as_i64().is_some() || n.as_f64().is_some_and(|f| f.is_finite() && f.fract() == 0.0),
            _ => false,
        },
        "number" => value.as_f64().is_some_and(f64::is_finite),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    }
}

/// Checks `values` against the row's `fields`: only declared ids, each with the schema's `type`, `enum`, `minimum`,
/// `maximum` and `required`. Values are not converted: the plugin gets them as given in internal units, and an
/// absent optional field is left out rather than filled with its default.
pub fn validate_values(row: &ListRow, values: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let fields: Vec<(String, &Value)> =
        row.fields.iter().filter_map(|field| field.get("id").and_then(Value::as_str).map(|id| (id.to_string(), field))).collect();
    let known: Vec<&str> = fields.iter().map(|(id, _)| id.as_str()).collect();
    for key in values.keys() {
        if !known.contains(&key.as_str()) {
            let list = if known.is_empty() { "none".to_string() } else { known.join(", ") };
            return Err(format!("`values` has `{key}`, which the row has no field for; its fields: {list}"));
        }
    }
    let mut out = Map::new();
    for (id, field) in &fields {
        let Some(value) = values.get(id) else {
            if field.get("required").and_then(Value::as_bool) == Some(true) {
                return Err(format!("field `{id}` is required"));
            }
            continue;
        };
        if let Some(ty) = field.get("type").and_then(Value::as_str) {
            if !matches!(ty, "boolean" | "integer" | "number" | "string" | "array" | "object") {
                return Err(format!("field `{id}` has type `{ty}`, which the host can't check"));
            }
            if !matches_type(ty, value) {
                return Err(format!("`{id}` must be {}, not {value}", type_name(ty)));
            }
        }
        if let Some(options) = field.get("enum").and_then(Value::as_array)
            && !options.iter().any(|option| same_value(option, value))
        {
            let list = options.iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
            return Err(format!("`{id}` must be one of {list}, not {value}"));
        }
        if let Some(number) = value.as_f64() {
            if let Some(min) = field.get("minimum").and_then(Value::as_f64)
                && number < min
            {
                return Err(format!("`{id}` must be at least {min}, not {number}"));
            }
            if let Some(max) = field.get("maximum").and_then(Value::as_f64)
                && number > max
            {
                return Err(format!("`{id}` must be at most {max}, not {number}"));
            }
        }
        out.insert(id.clone(), value.clone());
    }
    Ok(out)
}

/// Checks a run request against the fresh catalog and the loaded plugin's manifest: which action runs (the first
/// one when none is named), that its function is the plugin's, and the field values. Errors name the plugin, panel
/// (when known), row and action and list what is available.
pub fn prepare_run(
    plugins: &Plugins,
    catalog: &ScriptCatalog,
    plugin: &str,
    panel: Option<&str>,
    row: &str,
    action: Option<&str>,
    values: Option<&Value>,
) -> Result<ScriptRunPlan, String> {
    let entry = match resolve_entry(catalog, plugin, panel, row) {
        Ok(entry) => entry,
        Err(why) => return Err(format!("{}: {why}", run_place(plugin, panel, row, action))),
    };
    let place = |action_name: &str| format!("plugin `{plugin}`, panel `{}`, row `{row}`, action `{action_name}`", entry.panel);
    let Some(loaded) = loaded(plugins, plugin) else {
        return Err(format!("{}: plugin `{plugin}` isn't loaded", place(action.unwrap_or("(default)"))));
    };
    let chosen = match action {
        Some(name) => entry
            .row
            .actions
            .iter()
            .find(|a| a.function == name)
            .ok_or_else(|| format!("{}: row `{row}` has no action `{name}`; actions: {}", place(name), action_names(&entry.row)))?,
        None => entry.row.actions.first().ok_or_else(|| format!("{}: row `{row}` has no actions", place("(default)")))?,
    };
    let place = place(&chosen.function);
    let Some(function) = loaded.manifest.functions.iter().find(|f| f.id == chosen.function) else {
        return Err(format!("{place}: plugin `{plugin}` hasn't `{}`", chosen.function));
    };
    let values = match values {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(values)) => values.clone(),
        Some(other) => return Err(format!("{place}: `values` must be an object, not {other}")),
    };
    let checked = validate_values(&entry.row, &values).map_err(|why| {
        let ids = field_ids(&entry.row);
        let fields = if ids.is_empty() { "none".to_string() } else { ids.join(", ") };
        format!("{place}: {why} (fields: {fields})")
    })?;
    Ok(ScriptRunPlan {
        plugin: plugin.to_string(),
        panel: entry.panel.clone(),
        row: entry.row.clone(),
        action: chosen.clone(),
        values: checked,
        command: command_id(plugin, &chosen.function),
        step: format!("{}: {}", loaded.manifest.name, function.label),
    })
}

/// What an MCP error says was kept when a batch failed or the run stopped.
fn accepted_phrase(accepted: usize) -> String {
    match accepted {
        0 => "no earlier batch was accepted".to_string(),
        1 => "1 earlier batch stays accepted in the project and its undo history".to_string(),
        n => format!("{n} earlier batches stay accepted in the project and its undo history"),
    }
}

/// The error of a batch that failed: the run's place, the 1-based batch number, the plugin or host error, and how
/// many earlier batches stay accepted.
pub fn run_failure(ctx: RunContext<'_>, batch: usize, accepted: usize, error: &str) -> String {
    format!(
        "plugin `{}`, panel `{}`, row `{}`, action `{}`: batch {batch} failed: {error}; {}",
        ctx.plugin,
        ctx.panel,
        ctx.row,
        ctx.action,
        accepted_phrase(accepted)
    )
}

/// The error of a run stopped between batches (Cancel, the hang guard, or a dropped connection): the batch that
/// completed last and how many stay accepted.
pub fn run_cancelled(ctx: RunContext<'_>, batch: usize, accepted: usize, why: &str) -> String {
    format!(
        "plugin `{}`, panel `{}`, row `{}`, action `{}`: stopped after batch {batch}: {why}; {}",
        ctx.plugin,
        ctx.panel,
        ctx.row,
        ctx.action,
        accepted_phrase(accepted)
    )
}

/// Runs a script on `session`, continuing its `next` batches until the last: each batch is one wasm call in its
/// own transaction, named the command's step; the accepted ones are merged into one undo step `(all batches)` on
/// success, or stay as one step named the same when a later batch fails or is cancelled. Returns the tool's answer.
pub fn run_script(
    plugins: &Plugins,
    session: &mut Session,
    plugin: &str,
    panel: Option<&str>,
    row: &str,
    action: Option<&str>,
    values: Option<&Value>,
) -> Result<Value, String> {
    let catalog =
        list_scripts(plugins, session, Some(plugin), None).map_err(|why| format!("{}: {why}", run_place(plugin, panel, row, action)))?;
    let plan = prepare_run(plugins, &catalog, plugin, panel, row, action, values)?;
    execute_plan(plugins, session, &plan)
}

fn execute_plan(plugins: &Plugins, session: &mut Session, plan: &ScriptRunPlan) -> Result<Value, String> {
    let context = plan.context();
    let mut params = plan.initial_params();
    let mut reports = Reports::default();
    let mut batch = 0usize;
    loop {
        batch += 1;
        let answer = match session.execute(&plan.command, &Value::Object(params.clone())) {
            Ok(value) => value,
            Err(error) => return Err(run_failure(context, batch, batch - 1, &error)),
        };
        collect_report(&mut reports, &answer, &plan.plugin, plugins);
        session.merge_steps(&plan.step, &plan.step);
        match answer.get("next").and_then(Value::as_object).cloned() {
            Some(next) => {
                if let Some(progress) = &session.progress
                    && progress.cancelled()
                {
                    let why = progress.why();
                    session.merge_steps(&plan.step, &all_batches_label(&plan.step));
                    return Err(run_cancelled(context, batch, batch, &why));
                }
                params.extend(next);
            }
            None => {
                session.merge_steps(&plan.step, &all_batches_label(&plan.step));
                break;
            }
        }
    }
    Ok(json!({
        "plugin": plan.plugin,
        "panel": plan.panel,
        "row": plan.row.id,
        "action": plan.action.function,
        "batches": batch,
        "report": reports.json(),
    }))
}
