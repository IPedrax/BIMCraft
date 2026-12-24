//! What a plugin's function answers with in `panel`: the values it gives its widgets, a block of text, a table, a badge
//! and an error line. It is untrusted input as the manifest is, so the window checks it before it draws any of it: a
//! broken answer is one line in the plugin log, and the panel keeps what it showed.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// The most rows a panel's table may have.
pub const MAX_ROWS: usize = 2000;
/// The most cells a row may have.
pub const MAX_CELLS: usize = 32;
/// The longest a cell's text may be; longer is cut.
pub const MAX_CELL_TEXT: usize = 1024;
/// The longest a panel's block of text may be; longer is cut.
pub const MAX_PANEL_TEXT: usize = 64 << 10;
/// The longest the panel's error line may be.
pub const MAX_ERROR_TEXT: usize = 4096;
/// The longest the panel's badge may be.
pub const MAX_BADGE_TEXT: usize = 64;
/// The longest a widget's value may be as text.
pub const MAX_VALUE_TEXT: usize = 4096;
/// The most widget values an answer may set.
pub const MAX_VALUES: usize = 512;
/// The most rows a panel's list may have.
pub const MAX_LIST_ROWS: usize = 2000;
/// The most fields a list row may declare.
pub const MAX_ROW_FIELDS: usize = 32;
/// The most actions a list row may declare.
pub const MAX_ROW_ACTIONS: usize = 4;
/// The longest a row's title may be, characters.
pub const MAX_ROW_TITLE: usize = 200;
/// The longest a row's subtitle may be, characters.
pub const MAX_ROW_SUBTITLE: usize = 400;
/// The longest a row's preview may be, bytes: a PNG as a `data:image/png;base64,…` URI or a short file name.
pub const MAX_ROW_PREVIEW: usize = 128 << 10;
/// The longest a dialog's title may be, characters; at least one is required.
pub const MAX_DIALOG_TITLE: usize = 200;
/// The longest a dialog's message may be, characters.
pub const MAX_DIALOG_MESSAGE: usize = 4096;
/// The longest a dialog's empty text may be, characters.
pub const MAX_DIALOG_EMPTY: usize = 400;
/// The longest a dialog link's URL may be, characters.
pub const MAX_LINK_URL: usize = 2048;
/// The longest a dialog link's label may be, characters after trimming.
pub const MAX_LINK_LABEL: usize = 120;

/// What a panel shows of an answer: only what the plugin sent changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelAnswer {
    /// Values of widgets, by their id. An id the panel hasn't is ignored, with one line in the log.
    pub values: BTreeMap<String, Value>,
    /// The text a `text_panel`, or the panel's read-only `text` widgets, show.
    pub text: Option<String>,
    /// The table a `table` widget shows.
    pub table: Option<PanelTable>,
    /// The rows a `list` widget shows: the host draws them and their forms.
    pub list: Option<PanelList>,
    /// A count or a state a plugin sends for its panel. The window keeps the field for compatibility and never shows it:
    /// a panel's name is its plugin's and its own, with no state the plugin can put there.
    pub badge: Option<String>,
    /// A line in red at the foot of the panel. It takes nothing back.
    pub error: Option<String>,
}

/// A table of a panel's answer: its rows, each a list of cells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelTable {
    pub rows: Vec<Vec<Value>>,
}

/// A list of a panel's answer: the rows a `list` widget shows. Unlike a table, a row is interactive: it opens into a
/// form and calls an action of the plugin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelList {
    pub rows: Vec<ListRow>,
}

/// One row of a panel's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRow {
    /// The row's stable id: what an action gets as its `row` parameter, 1 to 64 characters.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// One of [`crate::manifest::ICONS`]; an unknown name leaves the row without one.
    pub icon: Option<String>,
    /// A short state the row shows beside its title.
    pub badge: Option<String>,
    /// A small picture the row shows before its title: a PNG as a `data:image/png;base64,…` URI (up to 128 KiB), or a
    /// short file name the host shows as text; the host decodes it and falls back to the icon.
    pub preview: Option<String>,
    /// A larger picture shown in the expanded dialog row: a PNG as `data:image/png;base64,…` up to 128 KiB and
    /// 256×256 px. Dialog rows alone use it; the small `preview` beside the title is kept as it was.
    pub preview_large: Option<String>,
    /// Whether this row represents an asset used in the project, for the dialog's local "Used only" filter.
    /// Dialog rows alone use it; `false` hides the row while that filter is on.
    pub used: Option<bool>,
    /// The schema of the row's form, each a field with an `id` and a `type`.
    pub fields: Vec<Value>,
    /// What the row offers to call.
    pub actions: Vec<ListAction>,
}

/// A button of a list row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListAction {
    pub label: String,
    /// The function of this plugin the action calls, with `{"row": "<id>", ...the row's fields}`.
    pub function: String,
    pub icon: Option<String>,
}

/// The visual tone of a dialog: the window shows a matching accent and icon or label, not only colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogTone {
    #[default]
    Info,
    Warning,
    Error,
    Success,
}

impl DialogTone {
    /// The stable name a plugin sends and the answer keeps.
    pub fn as_str(self) -> &'static str {
        match self {
            DialogTone::Info => "info",
            DialogTone::Warning => "warning",
            DialogTone::Error => "error",
            DialogTone::Success => "success",
        }
    }
}

/// The main button of a dialog that opens an `http` or `https` URL in the system's browser when the user clicks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogLink {
    pub url: String,
    /// The button's label, trimmed; none shows the URL itself.
    pub label: Option<String>,
}

/// A modal list a plugin's function asked the window to show: its title and message, its tone, an optional link
/// button, an optional local search and the rows whose actions call functions of the same plugin. Untrusted input,
/// checked like [`PanelAnswer`] before the window draws any of it.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogAnswer {
    pub title: String,
    pub message: String,
    /// The tone the window shows beside the title or message; `info` by default and for an old plugin without it.
    pub tone: DialogTone,
    /// The optional main button that opens a checked `http(s)` URL; never opened without a user's click.
    pub link: Option<DialogLink>,
    /// Whether the window shows a local search field (on when not given).
    pub search: bool,
    /// The text shown when the list is empty or the filter matches nothing; empty means the host's own wording.
    pub empty: String,
    pub rows: Vec<ListRow>,
    /// Whether the window shows a local "Used only" filter checkbox beside the search field, and its initial state.
    /// The checkbox filters rows locally without calling the plugin or replacing the open dialog.
    pub used_only_filter: Option<bool>,
    /// Functions whose action keeps this dialog open while it runs (at most 32 names).
    pub keep_open_actions: BTreeSet<String>,
    /// The row to keep expanded when a new dialog replaces the open one: its unsaved form values and the search
    /// text are carried over, so a Preview button can redraw the dialog without resetting what the user typed.
    pub focus_row: Option<String>,
}

impl Default for DialogAnswer {
    fn default() -> Self {
        DialogAnswer {
            title: String::new(),
            message: String::new(),
            tone: DialogTone::Info,
            link: None,
            search: true,
            empty: String::new(),
            rows: Vec::new(),
            used_only_filter: None,
            keep_open_actions: BTreeSet::new(),
            focus_row: None,
        }
    }
}

impl DialogAnswer {
    /// The answer a function's `dialog` holds, checked: an object, the keys it knows, the limits, unique row ids and
    /// rows checked by the same rules as a panel's list. Anything else is refused with a message that says why, which
    /// the window puts in the plugin log without opening a dialog.
    pub fn from_json(v: &Value) -> Result<DialogAnswer, String> {
        let Some(object) = v.as_object() else {
            return Err(format!("dialog must be an object, not {v}"));
        };
        for key in object.keys() {
            if !matches!(key.as_str(), "title" | "message" | "search" | "empty" | "rows" | "tone" | "link" | "filter" | "focus_row" | "keep_open_actions") {
                return Err(format!("dialog has the field `{key}`, which it hasn't"));
            }
        }
        let title = match object.get("title") {
            Some(Value::String(title)) if (1..=MAX_DIALOG_TITLE).contains(&title.chars().count()) => title.clone(),
            Some(Value::String(_)) => return Err(format!("dialog.title is 1 to {MAX_DIALOG_TITLE} characters")),
            Some(other) => return Err(format!("dialog.title must be a string, not {other}")),
            None => return Err("dialog.title is required".to_string()),
        };
        let message = match object.get("message") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(message)) if message.chars().count() <= MAX_DIALOG_MESSAGE => message.clone(),
            Some(Value::String(_)) => {
                return Err(format!("dialog.message is longer than {MAX_DIALOG_MESSAGE} characters"));
            }
            Some(other) => return Err(format!("dialog.message must be a string or null, not {other}")),
        };
        let search = match object.get("search") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(on)) => *on,
            Some(other) => return Err(format!("dialog.search must be true or false, not {other}")),
        };
        let empty = match object.get("empty") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(empty)) if empty.chars().count() <= MAX_DIALOG_EMPTY => empty.clone(),
            Some(Value::String(_)) => return Err(format!("dialog.empty is longer than {MAX_DIALOG_EMPTY} characters")),
            Some(other) => return Err(format!("dialog.empty must be a string or null, not {other}")),
        };
        let tone = match object.get("tone") {
            None | Some(Value::Null) => DialogTone::Info,
            Some(Value::String(name)) => match name.as_str() {
                "info" => DialogTone::Info,
                "warning" => DialogTone::Warning,
                "error" => DialogTone::Error,
                "success" => DialogTone::Success,
                other => return Err(format!("dialog.tone must be info, warning, error or success, not `{other}`")),
            },
            Some(other) => return Err(format!("dialog.tone must be a string or null, not {other}")),
        };
        let link = match object.get("link") {
            None | Some(Value::Null) => None,
            Some(Value::Object(link)) => Some(link_from(link)?),
            Some(other) => return Err(format!("dialog.link must be an object or null, not {other}")),
        };
        let used_only_filter = match object.get("filter") {
            None | Some(Value::Null) => None,
            Some(Value::Object(filter)) => Some(filter_from(filter)?),
            Some(other) => return Err(format!("dialog.filter must be an object or null, not {other}")),
        };
        let keep_open_actions = match object.get("keep_open_actions") {
            None | Some(Value::Null) => BTreeSet::new(),
            Some(Value::Array(names)) => {
                if names.len() > 32 {
                    return Err("dialog.keep_open_actions has more than 32 functions".to_string());
                }
                names
                    .iter()
                    .map(|name| match name.as_str() {
                        Some(name) if (1..=64).contains(&name.chars().count()) => Ok(name.to_string()),
                        Some(_) => Err("dialog.keep_open_actions names a function of 1 to 64 characters".to_string()),
                        None => Err(format!("dialog.keep_open_actions must name strings, not {name}")),
                    })
                    .collect::<Result<BTreeSet<String>, String>>()?
            }
            Some(other) => return Err(format!("dialog.keep_open_actions must be an array or null, not {other}")),
        };
        let focus_row = match object.get("focus_row") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if (1..=64).contains(&id.chars().count()) => Some(id.clone()),
            Some(Value::String(_)) => return Err("dialog.focus_row is 1 to 64 characters".to_string()),
            Some(other) => return Err(format!("dialog.focus_row must be a string or null, not {other}")),
        };
        let Some(rows) = object.get("rows") else {
            return Err("dialog.rows is required".to_string());
        };
        let Some(rows) = rows.as_array() else {
            return Err(format!("dialog.rows must be an array, not {rows}"));
        };
        if rows.len() > MAX_LIST_ROWS {
            return Err(format!("dialog.rows has {} rows; the most is {MAX_LIST_ROWS}", rows.len()));
        }
        let mut parsed = Vec::with_capacity(rows.len());
        let mut ids = BTreeSet::new();
        for (i, row) in rows.iter().enumerate() {
            let row = row_from(row, &format!("dialog.rows[{i}]"), true)?;
            if !ids.insert(row.id.clone()) {
                return Err(format!("dialog.rows[{i}] repeats the id `{}`", row.id));
            }
            parsed.push(row);
        }
        let focus_row = focus_row.filter(|id| ids.contains(id));
        Ok(DialogAnswer {
            title,
            message,
            tone,
            link,
            search,
            empty,
            rows: parsed,
            used_only_filter,
            keep_open_actions,
            focus_row,
        })
    }
}

/// The local filters a dialog offers: today only `used_only`, a checkbox beside the search field.
fn filter_from(object: &Map<String, Value>) -> Result<bool, String> {
    for key in object.keys() {
        if key != "used_only" {
            return Err(format!("dialog.filter has the field `{key}`, which it hasn't"));
        }
    }
    match object.get("used_only") {
        Some(Value::Bool(on)) => Ok(*on),
        None => Err("dialog.filter needs `used_only`: true or false".to_string()),
        Some(other) => Err(format!("dialog.filter.used_only must be true or false, not {other}")),
    }
}

fn link_from(object: &Map<String, Value>) -> Result<DialogLink, String> {
    for key in object.keys() {
        if !matches!(key.as_str(), "url" | "label") {
            return Err(format!("dialog.link has the field `{key}`, which it hasn't"));
        }
    }
    let Some(url) = object.get("url") else {
        return Err("dialog.link.url is required".to_string());
    };
    let Some(url) = url.as_str() else {
        return Err(format!("dialog.link.url must be a string, not {url}"));
    };
    if !valid_link_url(url) {
        return Err(format!(
            "dialog.link.url must be an http:// or https:// address up to {MAX_LINK_URL} characters, with a host and no spaces or control characters"
        ));
    }
    let label = match object.get("label") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => {
            if raw.chars().any(char::is_control) {
                return Err("dialog.link.label must have no control characters".to_string());
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_LINK_LABEL {
                return Err(format!("dialog.link.label is 1 to {MAX_LINK_LABEL} characters"));
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(other) => return Err(format!("dialog.link.label must be a string or null, not {other}")),
    };
    Ok(DialogLink { url: url.to_string(), label })
}

/// Whether `url` is an absolute `http://` or `https://` address with a host, up to [`MAX_LINK_URL`] characters, no
/// whitespace or control characters and no other scheme.
fn valid_link_url(url: &str) -> bool {
    let count = url.chars().count();
    if !(1..=MAX_LINK_URL).contains(&count) || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else { return false };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
}

impl PanelAnswer {
    /// The answer a function's `panel` holds, checked: an object, the fields it knows, within the limits. Anything
    /// else is refused with a message that says why, which the window puts in the plugin log.
    pub fn from_json(v: &Value) -> Result<PanelAnswer, String> {
        let Some(object) = v.as_object() else {
            return Err(format!("panel must be an object, not {v}"));
        };
        for key in object.keys() {
            if !matches!(key.as_str(), "values" | "text" | "table" | "list" | "badge" | "error") {
                return Err(format!("panel has the field `{key}`, which it hasn't"));
            }
        }
        let mut answer = PanelAnswer::default();
        if let Some(values) = object.get("values") {
            answer.values = values_from(values)?;
        }
        if let Some(text) = object.get("text") {
            let Value::String(text) = text else {
                return Err(format!("panel.text must be a string, not {text}"));
            };
            answer.text = Some(cut(text, MAX_PANEL_TEXT));
        }
        if let Some(table) = object.get("table") {
            answer.table = Some(table_from(table)?);
        }
        if let Some(list) = object.get("list") {
            answer.list = Some(list_from(list)?);
        }
        if let Some(badge) = object.get("badge") {
            match badge {
                Value::Null => {}
                Value::String(badge) => answer.badge = Some(cut(badge, MAX_BADGE_TEXT)),
                other => return Err(format!("panel.badge must be a string or null, not {other}")),
            }
        }
        if let Some(error) = object.get("error") {
            match error {
                Value::Null => {}
                Value::String(error) => answer.error = Some(cut(error, MAX_ERROR_TEXT)),
                other => return Err(format!("panel.error must be a string or null, not {other}")),
            }
        }
        Ok(answer)
    }
}

fn values_from(v: &Value) -> Result<BTreeMap<String, Value>, String> {
    let Some(values) = v.as_object() else {
        return Err(format!("panel.values must be an object, not {v}"));
    };
    if values.len() > MAX_VALUES {
        return Err(format!("panel.values has {} entries; the most is {MAX_VALUES}", values.len()));
    }
    let mut out = BTreeMap::new();
    for (id, value) in values {
        if id.is_empty() || id.chars().count() > 64 {
            return Err(format!("panel.values names a widget `{id}`, which isn't a widget id"));
        }
        out.insert(id.clone(), check_value(value, &format!("panel.values.{id}"))?);
    }
    Ok(out)
}

fn table_from(v: &Value) -> Result<PanelTable, String> {
    let Some(table) = v.as_object() else {
        return Err(format!("panel.table must be an object with `rows`, not {v}"));
    };
    for key in table.keys() {
        if key != "rows" {
            return Err(format!("panel.table has the field `{key}`, which it hasn't"));
        }
    }
    let Some(rows) = table.get("rows") else {
        return Err("panel.table.rows is required".to_string());
    };
    let Some(rows) = rows.as_array() else {
        return Err(format!("panel.table.rows must be an array, not {rows}"));
    };
    if rows.len() > MAX_ROWS {
        return Err(format!("panel.table.rows has {} rows; the most is {MAX_ROWS}", rows.len()));
    }
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let Some(cells) = row.as_array() else {
            return Err(format!("panel.table.rows[{i}] must be an array, not {row}"));
        };
        if cells.len() > MAX_CELLS {
            return Err(format!("panel.table.rows[{i}] has {} cells; the most is {MAX_CELLS}", cells.len()));
        }
        let mut line = Vec::with_capacity(cells.len());
        for (j, cell) in cells.iter().enumerate() {
            line.push(match cell {
                Value::String(s) => Value::String(cut(s, MAX_CELL_TEXT)),
                Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => cell.clone(),
                Value::Bool(_) | Value::Null => cell.clone(),
                other => {
                    return Err(format!("panel.table.rows[{i}][{j}] must be a string, a number, true, false or null, not {other}"));
                }
            });
        }
        out.push(line);
    }
    Ok(PanelTable { rows: out })
}

fn list_from(v: &Value) -> Result<PanelList, String> {
    let Some(list) = v.as_object() else {
        return Err(format!("panel.list must be an object with `rows`, not {v}"));
    };
    for key in list.keys() {
        if key != "rows" {
            return Err(format!("panel.list has the field `{key}`, which it hasn't"));
        }
    }
    let Some(rows) = list.get("rows") else {
        return Err("panel.list.rows is required".to_string());
    };
    let Some(rows) = rows.as_array() else {
        return Err(format!("panel.list.rows must be an array, not {rows}"));
    };
    if rows.len() > MAX_LIST_ROWS {
        return Err(format!("panel.list.rows has {} rows; the most is {MAX_LIST_ROWS}", rows.len()));
    }
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        out.push(row_from(row, &format!("panel.list.rows[{i}]"), false)?);
    }
    Ok(PanelList { rows: out })
}

fn row_from(v: &Value, at: &str, dialog_row: bool) -> Result<ListRow, String> {
    let Some(row) = v.as_object() else {
        return Err(format!("{at} must be an object, not {v}"));
    };
    for key in row.keys() {
        if !matches!(key.as_str(), "id" | "title" | "subtitle" | "icon" | "badge" | "preview" | "fields" | "actions")
            && !(dialog_row && matches!(key.as_str(), "preview_large" | "used"))
        {
            return Err(format!("{at} has the field `{key}`, which a row hasn't"));
        }
    }
    let id = match row.get("id") {
        Some(Value::String(id)) if (1..=64).contains(&id.chars().count()) => id.clone(),
        Some(Value::String(_)) => return Err(format!("{at}: its `id` is 1 to 64 characters")),
        Some(other) => return Err(format!("{at}: its `id` must be a string, not {other}")),
        None => return Err(format!("{at} has no `id`")),
    };
    let title = match row.get("title") {
        Some(Value::String(title)) => cut(title, MAX_ROW_TITLE),
        Some(other) => return Err(format!("{at}: its `title` must be a string, not {other}")),
        None => return Err(format!("{at} has no `title`")),
    };
    let subtitle = match row.get("subtitle") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(subtitle)) => cut(subtitle, MAX_ROW_SUBTITLE),
        Some(other) => return Err(format!("{at}: its `subtitle` must be a string, not {other}")),
    };
    let icon = optional_string(row.get("icon")).map_err(|e| format!("{at}: {e}"))?.map(|s| cut(&s, 32));
    let badge = optional_string(row.get("badge")).map_err(|e| format!("{at}: {e}"))?.map(|s| cut(&s, MAX_BADGE_TEXT));
    let preview = match row.get("preview") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.len() <= MAX_ROW_PREVIEW => Some(s.clone()),
        Some(Value::String(_)) => {
            return Err(format!("{at}: its `preview` is longer than {MAX_ROW_PREVIEW} bytes"));
        }
        Some(other) => return Err(format!("{at}: its `preview` must be a string, not {other}")),
    };
    let preview_large = if dialog_row {
        match row.get("preview_large") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.len() <= MAX_ROW_PREVIEW => Some(s.clone()),
            Some(Value::String(_)) => {
                return Err(format!("{at}: its `preview_large` is longer than {MAX_ROW_PREVIEW} bytes"));
            }
            Some(other) => return Err(format!("{at}: its `preview_large` must be a string, not {other}")),
        }
    } else {
        None
    };
    let used = if dialog_row {
        match row.get("used") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(on)) => Some(*on),
            Some(other) => return Err(format!("{at}: its `used` must be true or false, not {other}")),
        }
    } else {
        None
    };
    let fields = match row.get("fields") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => {
            if list.len() > MAX_ROW_FIELDS {
                return Err(format!("{at} has {} fields; the most is {MAX_ROW_FIELDS}", list.len()));
            }
            for (j, field) in list.iter().enumerate() {
                if !field.is_object() {
                    return Err(format!("{at}.fields[{j}] must be an object, not {field}"));
                }
            }
            list.clone()
        }
        Some(other) => return Err(format!("{at}: its `fields` must be an array, not {other}")),
    };
    let actions = match row.get("actions") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => {
            if list.len() > MAX_ROW_ACTIONS {
                return Err(format!("{at} has {} actions; the most is {MAX_ROW_ACTIONS}", list.len()));
            }
            list.iter().enumerate().map(|(j, action)| action_from(action, at, j)).collect::<Result<Vec<_>, _>>()?
        }
        Some(other) => return Err(format!("{at}: its `actions` must be an array, not {other}")),
    };
    Ok(ListRow { id, title, subtitle, icon, badge, preview, preview_large, used, fields, actions })
}

fn action_from(v: &Value, row: &str, index: usize) -> Result<ListAction, String> {
    let at = format!("{row}.actions[{index}]");
    let Some(action) = v.as_object() else {
        return Err(format!("{at} must be an object, not {v}"));
    };
    for key in action.keys() {
        if !matches!(key.as_str(), "label" | "function" | "icon") {
            return Err(format!("{at} has the field `{key}`, which an action hasn't"));
        }
    }
    let label = match action.get("label") {
        Some(Value::String(label)) => cut(label, MAX_TEXT_128),
        Some(other) => return Err(format!("{at}: its `label` must be a string, not {other}")),
        None => return Err(format!("{at} has no `label`")),
    };
    let function = match action.get("function") {
        Some(Value::String(function)) if (1..=64).contains(&function.chars().count()) => function.clone(),
        Some(Value::String(_)) => return Err(format!("{at}: its `function` is 1 to 64 characters")),
        Some(other) => return Err(format!("{at}: its `function` must be a string, not {other}")),
        None => return Err(format!("{at} has no `function`")),
    };
    let icon = optional_string(action.get("icon")).map_err(|e| format!("{at}: {e}"))?.map(|s| cut(&s, 32));
    Ok(ListAction { label, function, icon })
}

/// The most a button's label may be, characters.
const MAX_TEXT_128: usize = 128;

fn optional_string(v: Option<&Value>) -> Result<Option<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(format!("must be a string, not {other}")),
    }
}

/// A cell or a value: a string (cut), a number, a bool or null.
fn check_value(v: &Value, what: &str) -> Result<Value, String> {
    match v {
        Value::String(s) => {
            if s.chars().count() > MAX_VALUE_TEXT {
                return Err(format!("{what} is longer than {MAX_VALUE_TEXT} characters"));
            }
            Ok(Value::String(s.clone()))
        }
        Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => Ok(v.clone()),
        Value::Bool(_) | Value::Null => Ok(v.clone()),
        other => Err(format!("{what} must be a string, a number, true, false or null, not {other}")),
    }
}

/// `text` cut to `limit` characters, at a character boundary.
fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect()
}

/// The values of an answer as a call's parameters: the object the window gives the plugin.
pub fn params(values: &BTreeMap<String, Value>) -> Map<String, Value> {
    values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_panel_answer_is_read_as_the_specification_says() {
        let answer = PanelAnswer::from_json(&json!({
            "values": {"level": "Level 1", "min_area": 12.5, "outer": true},
            "text": "3 rooms, 42.5 m²",
            "table": {"rows": [["Level 1", "42.5"], ["Level 2", 18.0]]},
            "badge": "5",
            "error": null
        }))
        .unwrap();
        assert_eq!(answer.values["level"], json!("Level 1"));
        assert_eq!(answer.text.as_deref(), Some("3 rooms, 42.5 m²"));
        assert_eq!(answer.table.unwrap().rows.len(), 2);
        assert_eq!(answer.badge.as_deref(), Some("5"));
        assert_eq!(answer.error, None, "null is no error line");
    }

    #[test]
    fn the_answer_of_a_panel_is_checked_before_the_window_sees_it() {
        for broken in [
            json!(7),
            json!("text"),
            json!([]),
            json!({"values": []}),
            json!({"values": {"x": {"nested": 1}}}),
            json!({"values": {"": 1}}),
            json!({"text": 7}),
            json!({"table": []}),
            json!({"table": {"rows": {}}}),
            json!({"table": {"rows": [7]}}),
            json!({"table": {"rows": [[1]], "more": 1}}),
            json!({"badge": 5}),
            json!({"error": []}),
            json!({"unknown": 1}),
        ] {
            assert!(PanelAnswer::from_json(&broken).is_err(), "{broken} was taken");
        }
        // Every field is optional, and an empty object is an answer that changes nothing.
        assert_eq!(PanelAnswer::from_json(&json!({})).unwrap(), PanelAnswer::default());
    }

    #[test]
    fn a_list_is_read_with_rows_fields_and_actions() {
        let answer = PanelAnswer::from_json(&json!({"list": {"rows": [
            {"id": "01", "title": "01. Project report", "subtitle": "none", "icon": "report",
             "fields": [], "actions": [{"label": "Run", "function": "run_script", "icon": "play"}]},
            {"id": "02", "title": "02. Rooms on a level", "subtitle": "level, min area", "icon": "script",
             "preview": "data:image/png;base64,AAAA",
             "fields": [
                 {"id": "level", "type": "string", "title": "Level", "x-bimcraft": {"kind": "level"}},
                 {"id": "min_area", "type": "number", "title": "Min area", "unit": "area", "default": 0}
             ],
             "actions": [{"label": "Run", "function": "run_script", "icon": "play"}]}
        ]}}))
        .unwrap();
        let list = answer.list.unwrap();
        assert_eq!(list.rows.len(), 2);
        assert_eq!(list.rows[1].fields.len(), 2);
        assert_eq!(list.rows[0].actions[0].function, "run_script");
        assert_eq!(list.rows[1].icon.as_deref(), Some("script"));
        assert_eq!(list.rows[1].preview.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(list.rows[0].preview, None);
    }

    #[test]
    fn a_list_is_held_to_its_limits_and_a_broken_row_is_refused() {
        for broken in [
            json!({"list": []}),
            json!({"list": {"rows": {}}}),
            json!({"list": {"rows": [7]}}),
            json!({"list": {"rows": [{"title": "no id"}]}}),
            json!({"list": {"rows": [{"id": "a", "title": "t", "more": 1}]}}),
            json!({"list": {"rows": [{"id": "a", "title": "t", "actions": [{"label": "Run"}]}]}}),
            json!({"list": {"rows": [{"id": "a", "title": "t", "actions": [{"label": "Run", "function": "f", "x": 1}]}]}}),
        ] {
            assert!(PanelAnswer::from_json(&broken).is_err(), "{broken} was taken");
        }
        let many = json!({"list": {"rows": (0..=MAX_LIST_ROWS).map(|i| json!({"id": i.to_string(), "title": "t"})).collect::<Vec<_>>()}});
        assert!(PanelAnswer::from_json(&many).is_err());
        let actions = json!({"list": {"rows": [{"id": "a", "title": "t", "actions": (0..=MAX_ROW_ACTIONS)
            .map(|_| json!({"label": "Run", "function": "f"})).collect::<Vec<_>>()}]}});
        assert!(PanelAnswer::from_json(&actions).is_err());
        let preview = "A".repeat(MAX_ROW_PREVIEW + 1);
        let long = json!({"list": {"rows": [{"id": "a", "title": "t", "preview": preview}]}});
        assert!(PanelAnswer::from_json(&long).is_err());
        let not_string = json!({"list": {"rows": [{"id": "a", "title": "t", "preview": 7}]}});
        assert!(PanelAnswer::from_json(&not_string).is_err());
    }

    #[test]
    fn a_table_is_held_to_its_limits_and_a_long_cell_is_cut() {
        let long = "x".repeat(MAX_CELL_TEXT + 100);
        let answer = PanelAnswer::from_json(&json!({"table": {"rows": [[long]]}, "text": "y".repeat(MAX_PANEL_TEXT + 1)})).unwrap();
        assert_eq!(answer.table.unwrap().rows[0][0].as_str().unwrap().chars().count(), MAX_CELL_TEXT);
        assert_eq!(answer.text.unwrap().chars().count(), MAX_PANEL_TEXT);
        let many = json!({"table": {"rows": vec![vec![1]; MAX_ROWS + 1]}});
        assert!(PanelAnswer::from_json(&many).is_err());
        let wide = json!({"table": {"rows": [vec![1; MAX_CELLS + 1]]}});
        assert!(PanelAnswer::from_json(&wide).is_err());
    }

    #[test]
    fn a_dialog_is_read_with_its_rows_and_defaults() {
        let answer = DialogAnswer::from_json(&json!({
            "title": "Choose component",
            "message": "Library: /path/to/08_components_by_area",
            "rows": [
                {"id": "roof_tile_clay", "title": "Roof Tile Clay", "subtitle": "300 x 200 mm | generic | roof_tile_clay.bimf",
                 "icon": "script", "badge": null, "preview": "data:image/png;base64,AAAA",
                 "fields": [{"id": "note", "type": "string", "title": "Note"}],
                 "actions": [{"label": "Place", "function": "pick_component"}]},
                {"id": "__back__", "title": "Back to scripts", "subtitle": "Cancel choosing a component",
                 "icon": "refresh", "fields": [], "actions": [{"label": "Back", "function": "cancel_picker"}]}
            ]
        }))
        .unwrap();
        assert_eq!(answer.title, "Choose component");
        assert!(answer.search, "a dialog without `search` shows it");
        assert_eq!(answer.tone, DialogTone::Info, "a dialog without `tone` is neutral");
        assert_eq!(answer.link, None, "a dialog without `link` has no link button");
        assert!(answer.empty.is_empty());
        assert_eq!(answer.rows.len(), 2);
        assert_eq!(answer.rows[0].preview.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(answer.rows[0].actions[0].function, "pick_component");
        assert_eq!(answer.rows[1].icon.as_deref(), Some("refresh"));

        let answer = DialogAnswer::from_json(&json!({
            "title": "Pick", "message": null, "search": false, "empty": "Nothing here", "rows": []
        }))
        .unwrap();
        assert!(!answer.search);
        assert!(answer.message.is_empty());
        assert_eq!(answer.empty, "Nothing here");
        assert!(answer.rows.is_empty());
        assert!(DialogAnswer::default().search);
    }

    #[test]
    fn a_dialog_is_held_to_its_limits_and_unique_ids() {
        let long_title = "t".repeat(MAX_DIALOG_TITLE + 1);
        let long_message = "m".repeat(MAX_DIALOG_MESSAGE + 1);
        let long_empty = "e".repeat(MAX_DIALOG_EMPTY + 1);
        let long_preview = "p".repeat(MAX_ROW_PREVIEW + 1);
        let many_rows = (0..=MAX_LIST_ROWS).map(|i| json!({"id": i.to_string(), "title": "t"})).collect::<Vec<_>>();
        for broken in [
            json!(7),
            json!([]),
            json!({}),
            json!({"rows": []}),
            json!({"title": "", "rows": []}),
            json!({"title": 7, "rows": []}),
            json!({"title": long_title, "rows": []}),
            json!({"title": "t", "extra": 1, "rows": []}),
            json!({"title": "t", "message": 7, "rows": []}),
            json!({"title": "t", "message": long_message, "rows": []}),
            json!({"title": "t", "search": "yes", "rows": []}),
            json!({"title": "t", "empty": 7, "rows": []}),
            json!({"title": "t", "empty": long_empty, "rows": []}),
            json!({"title": "t", "tone": "critical", "rows": []}),
            json!({"title": "t", "tone": 7, "rows": []}),
            json!({"title": "t", "tone": true, "rows": []}),
            json!({"title": "t", "link": "https://example.org", "rows": []}),
            json!({"title": "t", "link": 7, "rows": []}),
            json!({"title": "t", "link": {"url": 7}, "rows": []}),
            json!({"title": "t", "link": {"url": ""}, "rows": []}),
            json!({"title": "t", "link": {"url": "javascript:alert(1)"}, "rows": []}),
            json!({"title": "t", "link": {"url": "data:text/html,hi"}, "rows": []}),
            json!({"title": "t", "link": {"url": "file:///etc/passwd"}, "rows": []}),
            json!({"title": "t", "link": {"url": "ftp://example.org"}, "rows": []}),
            json!({"title": "t", "link": {"url": "/relative"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://?query"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org/a b"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org/a\nb"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org", "label": 7}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org", "label": "bad\nlabel"}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org", "extra": 1}, "rows": []}),
            json!({"title": "t", "link": {"url": format!("https://example.org/{}", "a".repeat(MAX_LINK_URL))}, "rows": []}),
            json!({"title": "t", "link": {"url": "https://example.org", "label": "l".repeat(MAX_LINK_LABEL + 1)}, "rows": []}),
            json!({"title": "t"}),
            json!({"title": "t", "rows": {}}),
            json!({"title": "t", "rows": many_rows}),
            json!({"title": "t", "rows": [{"id": "a", "title": "One"}, {"id": "a", "title": "Two"}]}),
            json!({"title": "t", "rows": [{"id": "a", "title": "One", "preview": long_preview}]}),
            json!({"title": "t", "rows": [{"id": "a", "title": "One", "more": 1}]}),
            json!({"title": "t", "rows": [{"id": "a", "title": "One", "actions": [{"label": "Run"}]}]}),
        ] {
            assert!(DialogAnswer::from_json(&broken).is_err(), "{broken} was taken");
        }
    }

    #[test]
    fn dialog_tones_and_links_are_read_with_their_defaults_and_limits() {
        for (name, tone) in
            [("info", DialogTone::Info), ("warning", DialogTone::Warning), ("error", DialogTone::Error), ("success", DialogTone::Success)]
        {
            let answer = DialogAnswer::from_json(&json!({"title": "t", "rows": [], "tone": name})).unwrap();
            assert_eq!(answer.tone, tone);
            assert_eq!(answer.tone.as_str(), name);
        }
        let answer = DialogAnswer::from_json(&json!({
            "title": "Free monthly runs used up",
            "message": "Upgrade to Pro",
            "tone": "warning",
            "search": false,
            "rows": [],
            "link": {"url": "https://bimcraft-scripts.pages.dev/pricing", "label": "  Buy Pro  "}
        }))
        .unwrap();
        assert_eq!(answer.tone, DialogTone::Warning);
        assert_eq!(
            answer.link,
            Some(DialogLink { url: "https://bimcraft-scripts.pages.dev/pricing".into(), label: Some("Buy Pro".into()) })
        );
        assert!(answer.rows.is_empty());

        // `null` is the default tone and no link; a URL without a label (or with an empty one) shows the URL itself.
        let answer = DialogAnswer::from_json(&json!({"title": "t", "rows": [], "tone": null, "link": null})).unwrap();
        assert_eq!(answer.tone, DialogTone::Info);
        assert_eq!(answer.link, None);
        let answer = DialogAnswer::from_json(&json!({"title": "t", "rows": [], "link": {"url": "HTTP://example.org"}})).unwrap();
        assert_eq!(answer.link, Some(DialogLink { url: "HTTP://example.org".into(), label: None }));
        let answer =
            DialogAnswer::from_json(&json!({"title": "t", "rows": [], "link": {"url": "https://example.org", "label": "   "}})).unwrap();
        assert_eq!(answer.link.unwrap().label, None);
        let label = format!("  {}  ", "l".repeat(MAX_LINK_LABEL));
        let answer =
            DialogAnswer::from_json(&json!({"title": "t", "rows": [], "link": {"url": "https://example.org", "label": label}})).unwrap();
        assert_eq!(answer.link.unwrap().label.unwrap().chars().count(), MAX_LINK_LABEL);
    }

    #[test]
    fn dialog_preview_large_and_focus_row_are_checked() {
        let answer = DialogAnswer::from_json(&json!({
            "title": "Materials",
            "focus_row": "brick",
            "rows": [{"id": "brick", "title": "Brick", "preview": "data:image/png;base64,iVBOR",
                      "preview_large": "data:image/png;base64,iVBOR"}]
        }))
        .unwrap();
        assert_eq!(answer.focus_row.as_deref(), Some("brick"));
        assert_eq!(answer.rows[0].preview_large.as_deref(), Some("data:image/png;base64,iVBOR"));

        // A focus row that isn't in the answer is ignored, and a panel list row can't declare `preview_large`.
        let answer = DialogAnswer::from_json(&json!({"title": "t", "focus_row": "gone", "rows": [{"id": "a", "title": "A"}]})).unwrap();
        assert_eq!(answer.focus_row, None);
        let list = PanelAnswer::from_json(&json!({"list": {"rows": [{"id": "a", "title": "A", "preview_large": "x"}]}})).unwrap();
        assert_eq!(list.list.unwrap().rows[0].preview_large, None);

        let long = "x".repeat(MAX_ROW_PREVIEW + 1);
        for broken in [
            json!({"title": "t", "focus_row": 7, "rows": []}),
            json!({"title": "t", "focus_row": "a".repeat(65), "rows": []}),
            json!({"title": "t", "rows": [{"id": "a", "title": "A", "preview_large": long}]}),
            json!({"title": "t", "rows": [{"id": "a", "title": "A", "preview_large": 7}]}),
        ] {
            assert!(DialogAnswer::from_json(&broken).is_err(), "{broken} was taken");
        }
    }
}
