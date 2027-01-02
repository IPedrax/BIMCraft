//! A plugin's manifest: what it is, which host ABI it speaks, what it may do, and the functions and panels it brings.
//! It is untrusted input, so it is read strictly: unknown fields, unknown permissions and bad names are
//! refused, and every text has a limit.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{self, Deserializer};
use serde_json::Value;

/// The newest host ABI this build speaks. A plugin for another one is refused at load.
pub const ABI: u32 = 6;
/// The host ABIs this build speaks: a plugin of ABI 1 keeps working, ABI 2 may declare panels, ABI 3 adds search, lists,
/// icons, settings and the read-only scripts folder, ABI 4 lets the plugin describe its UI, functions and metadata from
/// code (`describe`), leaving `plugin.json` to the few fields the host needs before it runs the module, ABI 5 gives
/// a plugin the hosts it may reach (`net`), a storage of its own and a stable instance id, and ABI 6 adds file reads
/// and writes inside the plugin's own data folder.
pub const SUPPORTED: &[u32] = &[1, 2, 3, 4, 5, 6];
/// The most a manifest may be, bytes.
pub const MAX_MANIFEST: u64 = 1 << 20;
/// The most a module may be, bytes (the protocol line of the bridge has the same limit).
pub const MAX_MODULE: u64 = 16 << 20;
/// The most functions one plugin may declare.
pub const MAX_FUNCTIONS: usize = 256;
/// The most panels one plugin may declare.
pub const MAX_PANELS: usize = 64;
/// The most widgets one panel may declare, nested ones included.
pub const MAX_WIDGETS: usize = 512;
/// The deepest a widget may nest a row or a group in.
pub const MAX_WIDGET_DEPTH: usize = 8;
/// The longest id, name or version.
pub const MAX_TEXT: usize = 200;
/// The permissions the ABI knows. Anything else fails the load. `net` is ABI 5's alone; a plugin's storage is not a
/// permission: it is its own sandbox, like its Settings window, and any ABI 5 plugin has one.
pub const PERMISSIONS: &[&str] = &["files", "update", "net"];

/// The most hosts one plugin may declare.
pub const MAX_NET_HOSTS: usize = 4;
/// The methods `net` allows.
pub const NET_METHODS: [&str; 2] = ["GET", "POST"];
/// The icons a manifest may name: the host's own set, drawn for the ribbon, a palette's title and a list's rows. There are
/// no pictures from a plugin: an unknown name is refused at load, or dropped from a row with one line in the log.
pub const ICONS: &[&str] = &["code", "script", "settings", "play", "refresh", "folder", "report", "list", "table", "document", "search"];
/// The most fields one list row or one settings window may declare.
pub const MAX_FIELDS: usize = 32;
/// The most buttons a Settings window may declare: they run the plugin's functions, not hold values.
pub const MAX_SETTINGS_BUTTONS: usize = 8;
/// The kinds a plugin may attach a one-line hint to in `describe`'s `error_hints`.
pub const ERROR_HINT_KINDS: &[&str] = &["fuel", "timeout", "reply", "memory", "trap", "module", "host"];
/// The longest one `error_hints` line, characters.
pub const MAX_ERROR_HINT: usize = 240;
/// The default script folder limits.
pub const MAX_SCRIPT_FILES: usize = 200;
pub const MAX_SCRIPT_BYTES: u64 = 262_144;

/// A plugin's manifest, as its `plugin.json` holds it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Stable id: lower-case Latin letters, digits, `-`, `_` and `.`.
    pub id: String,
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The host ABI the module was built for: 1, 2, 3, 4, 5 or 6.
    pub abi: u32,
    /// The module file, relative to the manifest's folder.
    #[serde(default = "default_module")]
    pub module: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    /// What the plugin asks for beyond changing the model: `files` and `update`.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Where its updates are announced, and the key that signs them. It is present exactly when the manifest asks
    /// for the `update` permission.
    #[serde(default)]
    pub update: Option<UpdateFeed>,
    /// The hosts a plugin of ABI 5 may reach and the methods it uses. It is present exactly when the manifest asks
    /// for the `net` permission.
    #[serde(default)]
    pub net: Option<Net>,
    /// The stable icon of the plugin's tab and rail: one of [`ICONS`], `code` when it names none.
    #[serde(default)]
    pub icon: Option<String>,
    /// The palettes the plugin declares: ABI 2 and later.
    #[serde(default)]
    pub panels: Vec<Panel>,
    /// The plugin's Settings window: ABI 3 alone. The host draws it and keeps its values in the folder's state.
    #[serde(default)]
    pub settings: Option<Settings>,
    /// The functions the plugin exposes. An ABI 4 manifest leaves this out: they come from the plugin's `describe`.
    #[serde(default)]
    pub functions: Vec<Function>,
    /// One-line hints the host adds to its own sandbox error messages, by failure kind (`fuel`, `memory`, …).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub error_hints: std::collections::BTreeMap<String, String>,
}

/// What an ABI 4 plugin answers from `describe`: the metadata, Settings window, panels and functions its minimal
/// `plugin.json` leaves out. The host checks it by the manifest's rules and merges it into the manifest.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Described {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// The Settings window, or `null` when the plugin has none. The key is required even when it is null: a plain
    /// `Option` would take a missing key for `null`, and a plugin that forgot it would lose its Settings without a word.
    #[serde(deserialize_with = "required_settings")]
    pub settings: Option<Settings>,
    pub panels: Vec<Panel>,
    pub functions: Vec<Function>,
    /// Optional hints for the host's own sandbox errors, e.g. `{"fuel": "Raise Call fuel budget, M in Settings"}`.
    #[serde(default)]
    pub error_hints: std::collections::BTreeMap<String, String>,
}

/// Parses `settings`, present or `null`: with [`Described::settings`] not defaulted, a missing key is an error naming it.
fn required_settings<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Settings>, D::Error> {
    Option::<Settings>::deserialize(deserializer)
}

impl Described {
    /// Puts the described fields into `manifest`; `Manifest::check` then validates them as the manifest's own.
    pub fn apply_to(self, manifest: &mut Manifest) {
        manifest.description = self.description;
        manifest.author = self.author;
        manifest.license = self.license;
        manifest.link = self.link;
        manifest.icon = self.icon;
        manifest.settings = self.settings;
        manifest.panels = self.panels;
        manifest.functions = self.functions;
        manifest.error_hints = self.error_hints;
    }
}

/// A plugin's Settings window: its title, the fields the host draws, and the script folder it may read.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// The fields, each a schema with an `id`, as a list row's: the host draws a form from them.
    #[serde(default)]
    pub fields: Vec<Value>,
    /// The script folder and what may be read there: ABI 3's debug scripts.
    #[serde(default)]
    pub scripts: Option<Scripts>,
}

/// What a plugin's settings say about its script folder.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scripts {
    /// The extensions it may read, without the dot.
    #[serde(default = "default_extensions")]
    pub extensions: Vec<String>,
    /// The catalog's file name, `scripts.json`.
    #[serde(default = "default_catalog")]
    pub catalog: String,
    /// The most files `scripts_list` names.
    #[serde(default = "default_script_files")]
    pub max_files: usize,
    /// The most bytes one file may be.
    #[serde(default = "default_script_bytes")]
    pub max_bytes: u64,
}

fn default_extensions() -> Vec<String> {
    vec!["py".to_string()]
}

fn default_catalog() -> String {
    "scripts.json".to_string()
}

fn default_script_files() -> usize {
    MAX_SCRIPT_FILES
}

fn default_script_bytes() -> u64 {
    MAX_SCRIPT_BYTES
}

/// The channel a plugin is updated through: the URL of its feed, and the publisher's Ed25519 key.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UpdateFeed {
    /// The https address of the JSON feed. Empty is allowed for a local build, and then no channel is declared.
    #[serde(default)]
    pub feed: String,
    /// `ed25519:BASE64` of the 32-byte publisher key. None: the feed isn't signed, which the user must allow.
    #[serde(default)]
    pub public_key: Option<String>,
}

/// The hosts a plugin of ABI 5 may reach, and the methods it uses on them. Only those hosts, only HTTPS, and only the
/// methods named here: a plugin's request can't go anywhere else.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Net {
    /// One to [`MAX_NET_HOSTS`] plain lower-case DNS names, as the user is shown them when they decide.
    pub hosts: Vec<String>,
    /// `GET`, `POST` or both; empty means GET alone.
    #[serde(default)]
    pub methods: Vec<String>,
}

impl Net {
    /// Whether it is sound: one to four plain DNS names, each once, and methods that are GET or POST, each once.
    pub fn check(&self) -> Result<(), String> {
        if self.hosts.is_empty() {
            return Err("the `net` block names no host: a plugin reaches 1 to 4 hosts".to_string());
        }
        if self.hosts.len() > MAX_NET_HOSTS {
            return Err(format!("the `net` block names {} hosts; a plugin may reach {MAX_NET_HOSTS}", self.hosts.len()));
        }
        let mut seen: Vec<&String> = Vec::new();
        for host in &self.hosts {
            check_net_host(host)?;
            if seen.contains(&host) {
                return Err(format!("the host `{host}` is named twice"));
            }
            seen.push(host);
        }
        let mut methods: Vec<&String> = Vec::new();
        for method in &self.methods {
            if !NET_METHODS.contains(&method.as_str()) {
                return Err(format!("the method `{method}` isn't one a plugin may use: GET or POST"));
            }
            if methods.contains(&method) {
                return Err(format!("the method `{method}` is declared twice"));
            }
            methods.push(method);
        }
        Ok(())
    }

    /// Whether the plugin declared `method`: no methods at all means GET alone.
    pub fn allows(&self, method: &str) -> bool {
        if self.methods.is_empty() { method == "GET" } else { self.methods.iter().any(|m| m == method) }
    }

    /// The methods it declared, as the user is shown them: GET alone when it named none.
    pub fn method_names(&self) -> Vec<String> {
        if self.methods.is_empty() { vec!["GET".to_string()] } else { self.methods.clone() }
    }
}

/// Whether `host` is a plain DNS name in lower case: dot-separated labels of letters, digits and hyphens, no scheme,
/// port, path, login, wildcard or underscore, no empty label, and no IP address. What the user is shown and allows.
fn check_net_host(host: &str) -> Result<(), String> {
    let bad = || format!("the host `{host}` isn't a plain lower-case DNS name (no scheme, port, path, login or wildcard)");
    if host.is_empty() || host.len() > 253 || !host.is_ascii() {
        return Err(bad());
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Err(format!("the host `{host}` is an IP address, not a name"));
    }
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-') {
            return Err(bad());
        }
        if !label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(bad());
        }
    }
    Ok(())
}

fn default_module() -> String {
    "plugin.wasm".to_string()
}

/// One function a plugin exposes.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Function {
    /// Stable id within the plugin.
    pub id: String,
    /// The name a person reads, on the ribbon and in the catalog.
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// The JSON parameters, documented for agents, as a command's are. The window draws a form from them.
    #[serde(default)]
    pub params: Value,
    /// The ribbon tab the plugin declares. None: the common Plugins section.
    #[serde(default)]
    pub tab: Option<String>,
    /// The panel of that tab. None: the plugin's own name.
    #[serde(default)]
    pub panel: Option<String>,
    /// Smaller comes first on the ribbon.
    #[serde(default)]
    pub order: Option<i64>,
    /// Where the function is offered: on the ribbon, in a panel's button, both (the default), or as a modal dialog.
    #[serde(default)]
    pub ui: FunctionUi,
    /// The button's icon: one of [`ICONS`]. None: `code`.
    #[serde(default)]
    pub icon: Option<String>,
}

/// Where a function is offered.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FunctionUi {
    /// A button on the ribbon, as every function of ABI 1.
    Ribbon,
    /// A button in a panel, and on the ribbon too (the default).
    #[default]
    Both,
    /// A panel's button or a function only a panel calls: no ribbon button.
    Panel,
    /// A function whose answer the host draws as a modal dialog: no ribbon button; it is called from a dialog
    /// action, a panel button or the Settings window.
    Dialog,
}

impl FunctionUi {
    /// Whether the function has a button on the ribbon.
    pub fn on_ribbon(self) -> bool {
        matches!(self, FunctionUi::Ribbon | FunctionUi::Both)
    }
}

/// A panel a plugin declares: a palette the window docks and draws, its fields and buttons its widgets.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    /// Stable id within the plugin: `[a-z0-9_.-]`, 1 to 64 characters.
    pub id: String,
    /// The palette's title. The plugin's data: not translated.
    pub title: String,
    /// The palette's icon, in its title: one of [`ICONS`]. None: `code`.
    #[serde(default)]
    pub icon: Option<String>,
    /// Smaller comes first in the registry.
    #[serde(default)]
    pub order: Option<i64>,
    /// Where the palette docks when it first opens: right by default.
    #[serde(default)]
    pub dock: Dock,
    /// The function called once, when the palette is first shown.
    #[serde(default)]
    pub on_open: Option<String>,
    /// The function called by Refresh and after each of the panel's buttons.
    #[serde(default)]
    pub refresh: Option<String>,
    /// The fields, buttons and views of the panel, top to bottom.
    #[serde(default)]
    pub widgets: Vec<Widget>,
}

/// The side a plugin's palette docks on when it first opens.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Dock {
    Left,
    #[default]
    Right,
    Bottom,
    /// A window of its own, over the views.
    Float,
}

/// The unit a widget's value is typed and shown in. The call always gets millimetres, square millimetres, cubic
/// millimetres or degrees, as commands do; the window shows the project's units.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Length,
    Area,
    Volume,
    Angle,
    #[default]
    None,
}

impl Unit {
    /// Its name in a message or an error.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Length => "length",
            Unit::Area => "area",
            Unit::Volume => "volume",
            Unit::Angle => "angle",
            Unit::None => "none",
        }
    }
}

/// How a table's column aligns its cells.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// One entry of a select's list: the value the call gets, and the text a person reads.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: Value,
    pub label: String,
}

/// A table's column: the key by which the plugin's answer names the cells, its heading, its width and its alignment.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub align: Align,
}

/// A button's condition: enabled while the widget `widget` holds `equals`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EnabledWhen {
    pub widget: String,
    pub equals: Value,
}

/// A widget of a panel. The window draws it; the plugin never does.
#[derive(Clone, Debug, PartialEq)]
pub enum Widget {
    /// A line of text.
    Label { text: String },
    /// Widgets side by side.
    Row { widgets: Vec<Widget> },
    /// A titled group, which may fold away.
    Group { title: String, widgets: Vec<Widget>, collapsed: bool },
    /// A line of text the user types.
    Text { id: String, label: String, readonly: bool, multiline: bool, unit: Unit },
    /// A number the user types, in the project's units.
    Number { id: String, label: String, unit: Unit, min: Option<f64>, max: Option<f64>, decimals: Option<u8> },
    /// A box to tick.
    Checkbox { id: String, label: String },
    /// One of a list of choices.
    Select { id: String, label: String, options: Vec<Choice> },
    /// A level of the project, by name.
    Level { id: String, label: String },
    /// A name from the project's library, of the kind `kind` (as `type:wall`).
    Library { id: String, label: String, kind: String },
    /// What is selected, read only: it is not sent with a call.
    Selection { id: String, label: String },
    /// A button that calls a function of this plugin.
    Button { id: String, label: String, function: String, icon: Option<String>, enabled_when: Option<EnabledWhen> },
    /// A field that filters the panel's lists and top-level groups as the user types: the host does it, never the plugin.
    Search { id: String, placeholder: String },
    /// A list the plugin's answer fills: rows that open into a form and call an action of this plugin.
    List { id: String, height: Option<f32>, empty: String },
    /// A table the plugin's answer fills.
    Table { id: String, columns: Vec<Column> },
    /// A block of text the plugin's answer fills, `height` points tall.
    TextPanel { id: String, height: Option<f32> },
    /// A line across the panel.
    Separator,
}

/// The widget types a manifest may name, for messages.
const WIDGET_TYPES: &[&str] = &[
    "label",
    "row",
    "group",
    "text",
    "number",
    "checkbox",
    "select",
    "level",
    "library",
    "selection",
    "button",
    "search",
    "list",
    "table",
    "text_panel",
    "separator",
];

impl Widget {
    /// The id its value is kept and sent by: none for a label, a row, a group or a separator.
    pub fn id(&self) -> Option<&str> {
        match self {
            Widget::Text { id, .. }
            | Widget::Number { id, .. }
            | Widget::Checkbox { id, .. }
            | Widget::Select { id, .. }
            | Widget::Level { id, .. }
            | Widget::Library { id, .. }
            | Widget::Selection { id, .. }
            | Widget::Button { id, .. }
            | Widget::Search { id, .. }
            | Widget::List { id, .. }
            | Widget::Table { id, .. }
            | Widget::TextPanel { id, .. } => Some(id),
            Widget::Label { .. } | Widget::Row { .. } | Widget::Group { .. } | Widget::Separator => None,
        }
    }

    /// The widgets it holds, top to bottom: itself alone for all but a row and a group.
    pub fn children(&self) -> &[Widget] {
        match self {
            Widget::Row { widgets } | Widget::Group { widgets, .. } => widgets,
            _ => &[],
        }
    }

    /// Reads one widget, and those it holds, from its JSON. Strict: an unknown type, an unknown field or a wrong one
    /// is refused with a message that names the widget.
    pub fn from_value(v: &Value) -> Result<Widget, String> {
        let Some(object) = v.as_object() else {
            return Err(format!("a widget must be an object, not {v}"));
        };
        let kind = match object.get("type") {
            Some(Value::String(kind)) => kind.as_str(),
            Some(other) => return Err(format!("a widget's `type` must be a string, not {other}")),
            None => return Err("a widget has no `type`".to_string()),
        };
        let name = object.get("id").and_then(Value::as_str).unwrap_or(kind);
        let at = format!("the widget `{name}`");
        let widget = match kind {
            "label" => {
                only(&at, object, &["type", "text"])?;
                Widget::Label { text: text(&at, v, "text")? }
            }
            "row" => {
                only(&at, object, &["type", "widgets"])?;
                Widget::Row { widgets: children(&at, v)? }
            }
            "group" => {
                only(&at, object, &["type", "title", "widgets", "collapsed"])?;
                Widget::Group { title: text(&at, v, "title")?, widgets: children(&at, v)?, collapsed: flag(&at, v, "collapsed")? }
            }
            "text" => {
                only(&at, object, &["type", "id", "label", "readonly", "multiline", "unit"])?;
                Widget::Text {
                    id: identifier(&at, v, "id")?,
                    label: text(&at, v, "label")?,
                    readonly: flag(&at, v, "readonly")?,
                    multiline: flag(&at, v, "multiline")?,
                    unit: unit(&at, v)?,
                }
            }
            "number" => {
                only(&at, object, &["type", "id", "label", "unit", "min", "max", "decimals"])?;
                let decimals = match object.get("decimals") {
                    None | Some(Value::Null) => None,
                    Some(n) => Some(n.as_u64().filter(|d| *d <= 6).ok_or_else(|| format!("{at}: `decimals` is 0 to 6, not {n}"))? as u8),
                };
                Widget::Number {
                    id: identifier(&at, v, "id")?,
                    label: text(&at, v, "label")?,
                    unit: unit(&at, v)?,
                    min: number(&at, v, "min")?,
                    max: number(&at, v, "max")?,
                    decimals,
                }
            }
            "checkbox" => {
                only(&at, object, &["type", "id", "label"])?;
                Widget::Checkbox { id: identifier(&at, v, "id")?, label: text(&at, v, "label")? }
            }
            "select" => {
                only(&at, object, &["type", "id", "label", "options"])?;
                let options = match object.get("options") {
                    Some(Value::Array(list)) if !list.is_empty() => list
                        .iter()
                        .map(|o| {
                            serde_json::from_value::<Choice>(o.clone()).map_err(|e| format!("{at}: a choice isn't `{{value, label}}`: {e}"))
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    Some(Value::Array(_)) => return Err(format!("{at}: `options` is empty")),
                    Some(other) => return Err(format!("{at}: `options` must be an array, not {other}")),
                    None => return Err(format!("{at}: `options` is required")),
                };
                Widget::Select { id: identifier(&at, v, "id")?, label: text(&at, v, "label")?, options }
            }
            "level" => {
                only(&at, object, &["type", "id", "label"])?;
                Widget::Level { id: identifier(&at, v, "id")?, label: text(&at, v, "label")? }
            }
            "library" => {
                only(&at, object, &["type", "id", "label", "kind"])?;
                Widget::Library { id: identifier(&at, v, "id")?, label: text(&at, v, "label")?, kind: text(&at, v, "kind")? }
            }
            "selection" => {
                only(&at, object, &["type", "id", "label"])?;
                Widget::Selection { id: identifier(&at, v, "id")?, label: text(&at, v, "label")? }
            }
            "button" => {
                only(&at, object, &["type", "id", "label", "function", "icon", "enabled_when"])?;
                let enabled_when = match object.get("enabled_when") {
                    None | Some(Value::Null) => None,
                    Some(w) => Some(serde_json::from_value::<EnabledWhen>(w.clone()).map_err(|e| format!("{at}: `enabled_when`: {e}"))?),
                };
                Widget::Button {
                    id: identifier(&at, v, "id")?,
                    label: text(&at, v, "label")?,
                    function: identifier(&at, v, "function")?,
                    icon: icon(&at, v)?,
                    enabled_when,
                }
            }
            "search" => {
                only(&at, object, &["type", "id", "placeholder"])?;
                Widget::Search { id: identifier(&at, v, "id")?, placeholder: optional_text(&at, v, "placeholder")?.unwrap_or_default() }
            }
            "list" => {
                only(&at, object, &["type", "id", "height", "empty"])?;
                let height = match object.get("height") {
                    None | Some(Value::Null) => None,
                    Some(n) => Some(
                        n.as_f64()
                            .filter(|h| h.is_finite() && *h > 0.0 && *h <= 4000.0)
                            .ok_or_else(|| format!("{at}: `height` is 1 to 4000, not {n}"))? as f32,
                    ),
                };
                Widget::List { id: identifier(&at, v, "id")?, height, empty: optional_text(&at, v, "empty")?.unwrap_or_default() }
            }
            "table" => {
                only(&at, object, &["type", "id", "columns"])?;
                let columns = match object.get("columns") {
                    Some(Value::Array(list)) if !list.is_empty() => list
                        .iter()
                        .map(|c| {
                            serde_json::from_value::<Column>(c.clone())
                                .map_err(|e| format!("{at}: a column isn't `{{key, label, width, align}}`: {e}"))
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    Some(Value::Array(_)) => return Err(format!("{at}: `columns` is empty")),
                    Some(other) => return Err(format!("{at}: `columns` must be an array, not {other}")),
                    None => return Err(format!("{at}: `columns` is required")),
                };
                Widget::Table { id: identifier(&at, v, "id")?, columns }
            }
            "text_panel" => {
                only(&at, object, &["type", "id", "height"])?;
                let height = match object.get("height") {
                    None | Some(Value::Null) => None,
                    Some(n) => Some(
                        n.as_f64()
                            .filter(|h| h.is_finite() && *h > 0.0 && *h <= 4000.0)
                            .ok_or_else(|| format!("{at}: `height` is 1 to 4000, not {n}"))? as f32,
                    ),
                };
                Widget::TextPanel { id: identifier(&at, v, "id")?, height }
            }
            "separator" => {
                only(&at, object, &["type"])?;
                Widget::Separator
            }
            other => {
                return Err(format!(
                    "{at} has the type `{other}`, which isn't known: use {}",
                    WIDGET_TYPES.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>().join(", ")
                ));
            }
        };
        Ok(widget)
    }
}

/// Reads a widget from its JSON, the widget reading itself.
impl<'de> Deserialize<'de> for Widget {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Widget, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Widget::from_value(&value).map_err(de::Error::custom)
    }
}

fn only(at: &str, object: &serde_json::Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "{at} has the field `{key}`, which a `{}` hasn't",
                object.get("type").and_then(Value::as_str).unwrap_or("widget")
            ));
        }
    }
    Ok(())
}

fn text(at: &str, v: &Value, key: &str) -> Result<String, String> {
    match v.get(key) {
        Some(Value::String(s)) => {
            let count = s.chars().count();
            if count > MAX_TEXT {
                return Err(format!("{at}: `{key}` is {count} characters; it may be {MAX_TEXT}"));
            }
            Ok(s.clone())
        }
        Some(other) => Err(format!("{at}: `{key}` must be a string, not {other}")),
        None => Err(format!("{at}: `{key}` is required")),
    }
}

fn identifier(at: &str, v: &Value, key: &str) -> Result<String, String> {
    let id = text(at, v, key)?;
    check_id(&format!("{at}: its `{key}`"), &id)?;
    Ok(id)
}

fn optional_text(at: &str, v: &Value, key: &str) -> Result<Option<String>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => text(at, v, key).map(Some),
    }
}

/// An icon from [`ICONS`]; an unknown name is refused here, since a manifest is read strictly and the message can list
/// what exists. A list row's icon is the plugin's answer, checked with one log line instead.
fn icon(at: &str, v: &Value) -> Result<Option<String>, String> {
    let Some(name) = optional_text(at, v, "icon")? else { return Ok(None) };
    if !ICONS.contains(&name.as_str()) {
        return Err(format!(
            "{at}: the icon `{name}` isn't one of {}",
            ICONS.iter().map(|i| format!("`{i}`")).collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(Some(name))
}

fn flag(at: &str, v: &Value, key: &str) -> Result<bool, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(format!("{at}: `{key}` must be true or false, not {other}")),
    }
}

fn number(at: &str, v: &Value, key: &str) -> Result<Option<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| format!("{at}: `{key}` isn't a number")),
        Some(other) => Err(format!("{at}: `{key}` must be a number, not {other}")),
    }
}

fn unit(at: &str, v: &Value) -> Result<Unit, String> {
    match v.get("unit") {
        None | Some(Value::Null) => Ok(Unit::None),
        Some(unit) => serde_json::from_value::<Unit>(unit.clone())
            .map_err(|_| format!("{at}: `unit` is `length`, `area`, `volume`, `angle` or `none`, not {unit}")),
    }
}

fn children(at: &str, v: &Value) -> Result<Vec<Widget>, String> {
    match v.get("widgets") {
        Some(Value::Array(list)) => list.iter().map(Widget::from_value).collect(),
        Some(other) => Err(format!("{at}: `widgets` must be an array, not {other}")),
        None => Err(format!("{at}: `widgets` is required")),
    }
}

impl Manifest {
    /// The manifest at `path`, checked: its folder is the base of the module's path.
    pub fn read(path: &Path) -> Result<Manifest, String> {
        let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
        if !path.is_file() {
            return Err(format!("{}: not a manifest file", path.display()));
        }
        if size > MAX_MANIFEST {
            return Err(format!("{} is too large ({size} bytes; a manifest is up to {MAX_MANIFEST})", path.display()));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("{} isn't a plugin manifest: {e}", path.display()))?;
        check_declared_keys(&value).map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest: Manifest = serde_json::from_value(value).map_err(|e| format!("{} isn't a plugin manifest: {e}", path.display()))?;
        manifest.check().map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(manifest)
    }

    /// The manifest held in `text`, checked, as if it were the one at `path`.
    pub fn parse(text: &str, path: &Path) -> Result<Manifest, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("{} isn't a plugin manifest: {e}", path.display()))?;
        check_declared_keys(&value).map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest: Manifest = serde_json::from_value(value).map_err(|e| format!("{} isn't a plugin manifest: {e}", path.display()))?;
        manifest.check().map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(manifest)
    }

    /// Whether it is sound: names are names, the ABI is one this build speaks, the permissions are known, no function
    /// is declared twice, and each panel is made of widgets that name this plugin's own functions and unique ids.
    pub fn check(&self) -> Result<(), String> {
        check_id("a plugin id", &self.id)?;
        check_version(&self.version)?;
        check_text("the plugin's name", &self.name)?;
        for (field, value) in [
            ("description", Some(self.description.as_str())),
            ("author", Some(self.author.as_str())),
            ("license", self.license.as_deref()),
            ("link", self.link.as_deref()),
        ] {
            if let Some(value) = value {
                check_text(field, value)?;
            }
        }
        for (kind, hint) in &self.error_hints {
            if !ERROR_HINT_KINDS.contains(&kind.as_str()) {
                return Err(format!("an `error_hints` key `{kind}` isn't a sandbox failure kind"));
            }
            if hint.trim().is_empty() || hint.chars().count() > MAX_ERROR_HINT {
                return Err(format!("an `error_hints` line for `{kind}` is 1 to {MAX_ERROR_HINT} characters"));
            }
            if hint.chars().any(|c| c.is_control() || c == '\n' || c == '\r') {
                return Err(format!("an `error_hints` line for `{kind}` is one line without control characters"));
            }
        }
        if !SUPPORTED.contains(&self.abi) {
            return Err(format!("host ABI {}, this BIMCraft speaks ABI {}: rebuild the plugin for it", self.abi, spoken()));
        }
        check_icon("the plugin's icon", self.icon.as_deref())?;
        if self.abi < 3 {
            for (what, present) in [("an `icon`", self.icon.is_some()), ("a `settings` block", self.settings.is_some())] {
                if present {
                    return Err(format!(
                        "a plugin of ABI {} can't declare {what}: make it `abi: 3` and build it for the newer host",
                        self.abi
                    ));
                }
            }
        }
        check_relative("the module", &self.module)?;
        if self.functions.len() > MAX_FUNCTIONS {
            return Err(format!("it declares {} functions; a plugin may declare {MAX_FUNCTIONS}", self.functions.len()));
        }
        for p in &self.permissions {
            if !PERMISSIONS.contains(&p.as_str()) {
                return Err(format!(
                    "unknown permission `{p}`: the host ABI {} knows {}",
                    spoken(),
                    PERMISSIONS.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ")
                ));
            }
        }
        let asks_update = self.asks_for("update");
        match (&self.update, asks_update) {
            (Some(update), true) => update.check()?,
            (None, true) => {
                return Err("it asks for the `update` permission but has no `update` block: the feed is where updates are read from".into());
            }
            (Some(_), false) => {
                return Err("it has an `update` block but doesn't ask for the `update` permission".into());
            }
            (None, false) => {}
        }
        // `net` is ABI 5's: the permission list is shared, so a manifest of an older ABI is refused by its version, not
        // with "unknown permission", and the message says what to do about it.
        let asks_net = self.asks_for("net");
        if self.abi < 5 && (asks_net || self.net.is_some()) {
            return Err(format!("a plugin of ABI {} can't ask for `net`: make it `abi: 5` and build it for the newer host", self.abi));
        }
        match (&self.net, asks_net) {
            (Some(net), true) => net.check()?,
            (None, true) => {
                return Err("it asks for the `net` permission but has no `net` block: the hosts it may reach are there".into());
            }
            (Some(_), false) => {
                return Err("it has a `net` block but doesn't ask for the `net` permission".into());
            }
            (None, false) => {}
        }
        let mut seen = Vec::new();
        for f in &self.functions {
            check_id("a function id", &f.id)?;
            check_text("a function's label", &f.label)?;
            check_text("a function's description", &f.description)?;
            check_icon("a function's icon", f.icon.as_deref())?;
            if self.abi < 3 && f.icon.is_some() {
                return Err(format!("the function `{}` of a plugin of ABI {} has an `icon`: make it `abi: 3`", f.id, self.abi));
            }
            for (field, value) in [("tab", f.tab.as_deref()), ("panel", f.panel.as_deref())] {
                if let Some(value) = value {
                    check_text(&format!("a function's {field}"), value)?;
                }
            }
            if seen.iter().any(|id| id == &f.id) {
                return Err(format!("two functions are named `{}`", f.id));
            }
            seen.push(f.id.clone());
        }
        if !self.panels.is_empty() && self.abi < 2 {
            return Err(format!("a plugin of ABI {} can't declare panels: make it `abi: 2` and build it for the newer host", self.abi));
        }
        if self.panels.len() > MAX_PANELS {
            return Err(format!("it declares {} panels; a plugin may declare {MAX_PANELS}", self.panels.len()));
        }
        let mut named = Vec::new();
        for panel in &self.panels {
            check_id("a panel id", &panel.id)?;
            check_text("a panel's title", &panel.title)?;
            check_icon("a panel's icon", panel.icon.as_deref())?;
            if self.abi < 3 && panel.icon.is_some() {
                return Err(format!("the panel `{}` of a plugin of ABI {} has an `icon`: make it `abi: 3`", panel.id, self.abi));
            }
            if named.iter().any(|id| id == &panel.id) {
                return Err(format!("two panels are named `{}`", panel.id));
            }
            named.push(panel.id.clone());
            for (what, function) in [("on_open", &panel.on_open), ("refresh", &panel.refresh)] {
                if let Some(function) = function
                    && !self.functions.iter().any(|f| &f.id == function)
                {
                    return Err(format!("the panel `{}` names the function `{function}` in `{what}`, which this plugin hasn't", panel.id));
                }
            }
            panel.check_widgets(self)?;
        }
        if let Some(settings) = &self.settings {
            settings.check(&self.functions)?;
        }
        Ok(())
    }

    /// The module the manifest names, beside the manifest at `path`.
    pub fn module_path(&self, manifest: &Path) -> PathBuf {
        match manifest.parent() {
            Some(folder) => folder.join(&self.module),
            None => PathBuf::from(&self.module),
        }
    }

    /// Whether the manifest asks for `permission`. It is a request, not a grant: the user gives one in
    /// Manage > Plugins, and it is kept in the folder's state file.
    pub fn asks_for(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }

    /// Whether the manifest asks to reach files outside the model.
    pub fn asks_for_files(&self) -> bool {
        self.asks_for("files")
    }

    /// Whether the manifest asks to update itself from its channel.
    pub fn asks_for_update(&self) -> bool {
        self.asks_for("update")
    }

    /// Whether the manifest asks to reach its declared hosts: only a user's grant lets a request through.
    pub fn asks_net(&self) -> bool {
        self.asks_for("net")
    }

    /// The channel the plugin would update through, when it declares one: an empty feed is no channel.
    pub fn update_feed(&self) -> Option<&UpdateFeed> {
        self.update.as_ref().filter(|u| !u.feed.trim().is_empty())
    }

    /// Whether the plugin declared no ribbon tab: its functions go in the common Plugins section.
    pub fn tab_name(&self, f: &Function) -> Option<String> {
        f.tab.clone().filter(|t| !t.trim().is_empty())
    }

    pub fn panel_name(&self, f: &Function) -> String {
        f.panel.clone().filter(|p| !p.trim().is_empty()).unwrap_or_else(|| self.name.clone())
    }
}

impl UpdateFeed {
    /// Whether the channel is sound: an https address without a login, a fragment or a space, and an Ed25519 key of
    /// the right length when one is given. An empty feed is allowed only for a local build.
    pub fn check(&self) -> Result<(), String> {
        check_text("the update feed", &self.feed)?;
        if !self.feed.trim().is_empty() {
            check_https_url("the update feed", &self.feed)?;
        }
        if let Some(key) = &self.public_key {
            check_text("the update public key", key)?;
            check_public_key(key)?;
        }
        Ok(())
    }

    /// The key with the `ed25519:` prefix, or an empty string when the feed isn't signed.
    pub fn key(&self) -> &str {
        self.public_key.as_deref().unwrap_or_default()
    }
}

/// A URL the update channel may be read from: https, a host, no login and no fragment.
pub(crate) fn check_https_url(what: &str, url: &str) -> Result<(), String> {
    if url.chars().any(char::is_whitespace) || url.chars().any(char::is_control) {
        return Err(format!("{what} `{url}` has a space or a control character"));
    }
    if !url.starts_with("https://") {
        return Err(format!("{what} `{url}` isn't https: an update is only read over HTTPS"));
    }
    let rest = &url["https://".len()..];
    if rest.contains('#') {
        return Err(format!("{what} `{url}` has a fragment"));
    }
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(format!("{what} `{url}` has no host"));
    }
    if authority.contains('@') {
        return Err(format!("{what} `{url}` has a login in it"));
    }
    Ok(())
}

/// The ABIs this build speaks, as a sentence: `1 and 2`.
/// The keys a manifest may carry: ABI 4 leaves the UI, functions and metadata to `describe`, so its `plugin.json` has
/// only what the host needs to find and run the module. An older plugin must still name its `functions`. Checked on the
/// JSON before it is read, so a key present but empty is still a key.
fn check_declared_keys(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else { return Ok(()) };
    let abi = object.get("abi").and_then(Value::as_u64);
    if matches!(abi, Some(4..=6)) {
        for key in object.keys() {
            let allowed = matches!(key.as_str(), "id" | "version" | "name" | "abi" | "module" | "permissions" | "update")
                || (matches!(abi, Some(5..=6)) && key == "net");
            if !allowed {
                return Err(format!(
                    "a plugin of ABI {} can't declare `{key}` in plugin.json: move it to its `describe` answer",
                    abi.unwrap_or_default()
                ));
            }
        }
    } else if abi.is_some_and(|abi| abi <= 3) && !object.contains_key("functions") {
        return Err("a plugin of ABI 1, 2 or 3 must declare `functions`; an ABI 4 plugin describes them instead".to_string());
    }
    Ok(())
}

pub(crate) fn spoken() -> String {
    match SUPPORTED {
        [one] => format!("{one}"),
        [rest @ .., last] => format!("{} and {last}", rest.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
        [] => "none".to_string(),
    }
}

impl Settings {
    /// Whether the window is sound: a title, at most [`MAX_FIELDS`] fields each with an id and a type, at most
    /// [`MAX_SETTINGS_BUTTONS`] buttons that run functions this plugin declares, and a script folder whose names are plain
    /// and whose limits are finite. A field keeps a value; a button of `type: button` runs a function and is never saved.
    pub fn check(&self, functions: &[Function]) -> Result<(), String> {
        check_text("the settings' title", &self.title)?;
        check_text("the settings' description", &self.description)?;
        if self.fields.len() > MAX_FIELDS {
            return Err(format!("the settings declare {} fields; the most is {MAX_FIELDS}", self.fields.len()));
        }
        let mut seen: Vec<String> = Vec::new();
        let mut buttons = 0usize;
        for field in &self.fields {
            let Some(object) = field.as_object() else { return Err("a settings field must be an object".to_string()) };
            let id = match object.get("id") {
                Some(Value::String(id)) => id.clone(),
                Some(other) => return Err(format!("a settings field's `id` must be a string, not {other}")),
                None => return Err("a settings field has no `id`".to_string()),
            };
            check_id("a settings field's id", &id)?;
            if seen.contains(&id) {
                return Err(format!("two settings fields are named `{id}`"));
            }
            seen.push(id.clone());
            match object.get("type").and_then(Value::as_str) {
                Some("boolean" | "integer" | "number" | "string") => {}
                Some("button") => {
                    buttons += 1;
                    if buttons > MAX_SETTINGS_BUTTONS {
                        return Err(format!("the settings declare more than {MAX_SETTINGS_BUTTONS} buttons"));
                    }
                    check_settings_button(&id, object, functions)?;
                    // A button holds no value: `enum`, `default` and the rest are refused above, and there is nothing
                    // more to check on it.
                    continue;
                }
                Some(other) => return Err(format!("the settings field `{id}` has the type `{other}`, which the host doesn't draw")),
                None => return Err(format!("the settings field `{id}` has no `type`")),
            }
            if let Some(enumeration) = object.get("enum")
                && !enumeration.is_array()
            {
                return Err(format!("the settings field `{id}`: `enum` must be an array"));
            }
        }
        if let Some(scripts) = &self.scripts {
            scripts.check()?;
        }
        Ok(())
    }
}

/// A Settings button: the five keys it may carry, a label, and the function of this plugin it runs. It keeps no value, so
/// `default`, `enum`, `minimum`, `maximum`, `required` and `visible_when` are refused by name.
fn check_settings_button(id: &str, button: &serde_json::Map<String, Value>, functions: &[Function]) -> Result<(), String> {
    for key in button.keys() {
        if !matches!(key.as_str(), "type" | "id" | "label" | "function" | "icon") {
            return Err(format!("the settings button `{id}` has `{key}`, which a button hasn't"));
        }
    }
    let Some(label) = button.get("label").and_then(Value::as_str) else {
        return Err(format!("the settings button `{id}` needs a `label`"));
    };
    check_text("a settings button's label", label)?;
    let Some(function) = button.get("function").and_then(Value::as_str) else {
        return Err(format!("the settings button `{id}` needs a `function`: the function it runs"));
    };
    if !functions.iter().any(|f| f.id == function) {
        return Err(format!("the settings button `{id}` runs `{function}`, which this plugin hasn't"));
    }
    match button.get("icon") {
        Some(Value::String(icon)) => check_icon("a settings button's icon", Some(icon))?,
        Some(other) => return Err(format!("the settings button `{id}`: `icon` must be a string, not {other}")),
        None => {}
    }
    Ok(())
}

impl Scripts {
    /// Whether the script folder's rules are sound: one or more extensions of letters and digits, a plain catalog name,
    /// and limits within the host's.
    pub fn check(&self) -> Result<(), String> {
        if self.extensions.is_empty() || self.extensions.len() > 16 {
            return Err("the script extensions are 1 to 16 entries".to_string());
        }
        for extension in &self.extensions {
            if extension.is_empty() || extension.len() > 8 || !extension.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(format!("the script extension `{extension}` isn't a few letters or digits"));
            }
        }
        let catalog = Path::new(&self.catalog);
        if self.catalog.is_empty() || catalog.is_absolute() || catalog.components().count() != 1 || self.catalog.contains(['/', '\\']) {
            return Err(format!("the scripts' catalog `{}` isn't a file name of the folder", self.catalog));
        }
        if self.max_files == 0 || self.max_files > 2000 {
            return Err(format!("the scripts' `max_files` is 1 to 2000, not {}", self.max_files));
        }
        if self.max_bytes == 0 || self.max_bytes > (4 << 20) {
            return Err(format!("the scripts' `max_bytes` is 1 to 4194304, not {}", self.max_bytes));
        }
        Ok(())
    }
}

impl Panel {
    /// Whether its widgets are sound: within the limits, each id once, each button and condition naming what exists.
    fn check_widgets(&self, manifest: &Manifest) -> Result<(), String> {
        let mut widgets = 0;
        let mut ids: Vec<String> = Vec::new();
        self.walk(1, &mut |widget, depth| {
            widgets += 1;
            if depth > MAX_WIDGET_DEPTH {
                return Err(format!("the panel `{}` nests its widgets {depth} deep; the most is {MAX_WIDGET_DEPTH}", self.id));
            }
            if let Some(id) = widget.id() {
                if ids.iter().any(|q| q == id) {
                    return Err(format!("two widgets of the panel `{}` are named `{id}`", self.id));
                }
                ids.push(id.to_string());
            }
            if let Widget::Button { function, id, .. } = widget
                && !manifest.functions.iter().any(|f| &f.id == function)
            {
                return Err(format!(
                    "the button `{id}` of the panel `{}` calls the function `{function}`, which this plugin hasn't",
                    self.id
                ));
            }
            if manifest.abi < 3 {
                let newer = match widget {
                    Widget::Search { id, .. } => Some(format!("the search field `{id}`")),
                    Widget::List { id, .. } => Some(format!("the list `{id}`")),
                    Widget::Button { id, icon: Some(_), .. } => Some(format!("the icon of the button `{id}`")),
                    _ => None,
                };
                if let Some(what) = newer {
                    return Err(format!(
                        "the panel `{}` has {what}, which a plugin of ABI {} can't declare: make it `abi: 3`",
                        self.id, manifest.abi
                    ));
                }
            }
            if widgets > MAX_WIDGETS {
                return Err(format!("the panel `{}` has more than {MAX_WIDGETS} widgets", self.id));
            }
            Ok(())
        })?;
        // A condition may name a widget declared after it.
        self.walk(1, &mut |widget, _| {
            if let Widget::Button { id, enabled_when: Some(when), .. } = widget
                && !ids.iter().any(|q| q == &when.widget)
            {
                return Err(format!(
                    "the button `{id}` of the panel `{}` waits on the widget `{}`, which the panel hasn't",
                    self.id, when.widget
                ));
            }
            Ok(())
        })
    }

    fn walk(&self, depth: usize, f: &mut impl FnMut(&Widget, usize) -> Result<(), String>) -> Result<(), String> {
        for widget in &self.widgets {
            walk(widget, depth, f)?;
        }
        Ok(())
    }
}

fn walk(widget: &Widget, depth: usize, f: &mut impl FnMut(&Widget, usize) -> Result<(), String>) -> Result<(), String> {
    f(widget, depth)?;
    for child in widget.children() {
        walk(child, depth + 1, f)?;
    }
    Ok(())
}

/// An Ed25519 public key as `ed25519:BASE64`, of exactly 32 bytes.
pub(crate) fn check_public_key(key: &str) -> Result<(), String> {
    let bytes = decode_prefixed(key, "ed25519:")?;
    if bytes.len() != 32 {
        return Err(format!("the update public key is {} bytes; an Ed25519 key is 32", bytes.len()));
    }
    Ok(())
}

/// The bytes of a `prefix:BASE64` field.
pub(crate) fn decode_prefixed(field: &str, prefix: &str) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let body = field
        .strip_prefix(prefix)
        .ok_or_else(|| format!("`{}` doesn't start with `{prefix}`", field.chars().take(24).collect::<String>()))?;
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|e| format!("`{}` isn't base64: {e}", field.chars().take(24).collect::<String>()))
}

fn check_text(what: &str, text: &str) -> Result<(), String> {
    let count = text.chars().count();
    if count > MAX_TEXT {
        return Err(format!("{what} is {count} characters; it may be {MAX_TEXT}"));
    }
    Ok(())
}

/// An icon a manifest names, or none: it must be one of [`ICONS`].
fn check_icon(what: &str, icon: Option<&str>) -> Result<(), String> {
    let Some(icon) = icon else { return Ok(()) };
    if icon.is_empty() {
        return Ok(());
    }
    if !ICONS.contains(&icon) {
        return Err(format!("{what} `{icon}` isn't one of {}", ICONS.iter().map(|i| format!("`{i}`")).collect::<Vec<_>>().join(", ")));
    }
    Ok(())
}

fn check_version(version: &str) -> Result<(), String> {
    check_text("the version", version)?;
    if version.is_empty() {
        return Err("the version is empty".to_string());
    }
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || ".+-_".contains(c)) {
        return Err(format!("the version `{version}`: use letters, digits, `.`, `+`, `-` and `_`"));
    }
    Ok(())
}

fn check_id(what: &str, id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 {
        return Err(format!("{what} is 1 to 64 characters, not {id:?}"));
    }
    let good = id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'));
    if !good || id.starts_with('.') || id.starts_with('-') {
        return Err(format!("{what} `{id}`: use lower-case Latin letters, digits, `-`, `_` and `.`"));
    }
    Ok(())
}

/// A module's path: relative, inside the plugin's folder, without `..`.
fn check_relative(what: &str, path: &str) -> Result<(), String> {
    check_text(what, path)?;
    let p = Path::new(path);
    if p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(format!("{what} `{path}`: it must be a relative path inside the plugin's folder"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;

    use super::*;

    fn sample() -> serde_json::Value {
        serde_json::json!({
            "id": "areas",
            "version": "1.0.0",
            "name": "Areas",
            "abi": 1,
            "functions": [{"id": "summary", "label": "Area Summary"}]
        })
    }

    /// An ABI 4 manifest with the fields `describe` fills.
    fn described() -> serde_json::Value {
        let mut v = sample();
        v["abi"] = serde_json::json!(4);
        v["settings"] = serde_json::Value::Null;
        v["panels"] = serde_json::json!([]);
        v
    }

    fn check(v: serde_json::Value) -> Result<Manifest, String> {
        let m: Manifest = serde_json::from_value(v).map_err(|e| e.to_string())?;
        m.check().map(|()| m)
    }

    /// The panel of the specification's example.
    fn panel_manifest() -> serde_json::Value {
        serde_json::json!({
            "id": "rooms",
            "version": "0.2.0",
            "name": "Rooms",
            "abi": 2,
            "panels": [{
                "id": "areas",
                "title": "Area Summary",
                "order": 10,
                "dock": "right",
                "on_open": "summary",
                "refresh": "summary",
                "widgets": [
                    {"type": "label", "text": "Totals by level"},
                    {"type": "level", "id": "level", "label": "Level"},
                    {"type": "number", "id": "min_area", "label": "Min area", "unit": "area", "min": 0},
                    {"type": "checkbox", "id": "outer", "label": "Outer walls only"},
                    {"type": "select", "id": "mode", "label": "Mode",
                     "options": [{"value": "sum", "label": "Sum"}, {"value": "list", "label": "List"}]},
                    {"type": "library", "id": "wall_type", "label": "Wall type", "kind": "type:wall"},
                    {"type": "selection", "id": "ids", "label": "Elements"},
                    {"type": "button", "id": "run", "label": "Summarise", "function": "summary"},
                    {"type": "table", "id": "rows", "columns": [
                        {"key": "level", "label": "Level", "width": 120},
                        {"key": "area", "label": "Area", "width": 90, "align": "right"}
                    ]},
                    {"type": "text", "id": "note", "label": "Note", "readonly": true}
                ]
            }],
            "functions": [{"id": "summary", "label": "Area Summary", "tab": "Areas", "panel": "Rooms", "order": 1,
                           "params": {"type": "object", "properties": {}, "required": []}}]
        })
    }

    #[test]
    fn error_hints_are_validated_by_their_kind_and_one_line_text() {
        let mut v = described();
        v["error_hints"] = serde_json::json!({"fuel": "Raise Call fuel budget, M in Settings"});
        let m = check(v).unwrap();
        assert_eq!(m.error_hints["fuel"], "Raise Call fuel budget, M in Settings");
        let d: Described = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(d.error_hints["fuel"], "Raise Call fuel budget, M in Settings");

        let mut v = described();
        v["error_hints"] = serde_json::json!({"unknown": "do something"});
        assert!(check(v).unwrap_err().contains("isn't a sandbox failure kind"));

        let mut v = described();
        v["error_hints"] = serde_json::json!({"fuel": "line one\nline two"});
        assert!(check(v).unwrap_err().contains("one line"));

        let mut v = described();
        v["error_hints"] = serde_json::json!({"memory": "x".repeat(MAX_ERROR_HINT + 1)});
        assert!(check(v).unwrap_err().contains("characters"));
    }

    #[test]
    fn a_manifest_is_read_strictly() {
        assert!(check(sample()).is_ok());
        // An unknown field is refused, as an unknown command parameter is.
        let mut v = sample();
        v["extra"] = serde_json::json!(1);
        assert!(check(v).is_err());
        // A wrong ABI says which ones this app speaks.
        let mut v = sample();
        v["abi"] = serde_json::json!(7);
        assert!(check(v).unwrap_err().contains("ABI 1, 2, 3, 4, 5 and 6"));
        // An unknown permission is refused; `net` is known, and refused on an older ABI by its version.
        let mut v = sample();
        v["permissions"] = serde_json::json!(["admin"]);
        assert!(check(v).unwrap_err().contains("unknown permission"));
        let mut v = sample();
        v["permissions"] = serde_json::json!(["net"]);
        assert!(check(v).unwrap_err().contains("can't ask for `net`"));
        // Ids are lower-case Latin.
        let mut v = sample();
        v["id"] = serde_json::json!("Areas!");
        assert!(check(v).is_err());
        // A module may not leave the plugin's folder.
        let mut v = sample();
        v["module"] = serde_json::json!("../evil.wasm");
        assert!(check(v).unwrap_err().contains("relative"));
    }

    #[test]
    fn the_update_permission_and_its_channel_come_together() {
        let key = format!("ed25519:{}", base64::engine::general_purpose::STANDARD.encode([7u8; 32]));
        let mut v = sample();
        v["permissions"] = serde_json::json!(["update"]);
        assert!(check(v.clone()).unwrap_err().contains("no `update` block"));
        v["update"] = serde_json::json!({"feed": "https://example.org/latest.json", "public_key": key});
        assert!(check(v.clone()).is_ok());
        // The block without the permission is refused too.
        let mut v2 = sample();
        v2["update"] = serde_json::json!({"feed": "https://example.org/latest.json"});
        assert!(check(v2).unwrap_err().contains("doesn't ask"));
        // Only https, no login, no fragment.
        for feed in ["http://example.org/latest.json", "https://user:pw@example.org/latest.json", "https://example.org/latest.json#x"] {
            let mut v3 = sample();
            v3["permissions"] = serde_json::json!(["update"]);
            v3["update"] = serde_json::json!({"feed": feed});
            assert!(check(v3).is_err(), "{feed}");
        }
        // A key is Ed25519: 32 bytes in base64.
        for bad in ["ed25519:AAAA", "rsa:AAAA", "not-a-key"] {
            let mut v4 = sample();
            v4["permissions"] = serde_json::json!(["update"]);
            v4["update"] = serde_json::json!({"feed": "https://example.org/latest.json", "public_key": bad});
            assert!(check(v4).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_empty_feed_is_no_channel_and_a_local_build_may_say_so() {
        let mut v = sample();
        v["permissions"] = serde_json::json!(["update"]);
        v["update"] = serde_json::json!({"feed": ""});
        let m = check(v).unwrap();
        assert!(m.asks_for_update());
        assert!(m.update_feed().is_none());
    }

    #[test]
    fn functions_are_named_once() {
        let mut v = sample();
        v["functions"] = serde_json::json!([
            {"id": "summary", "label": "One"},
            {"id": "summary", "label": "Two"}
        ]);
        assert!(check(v).unwrap_err().contains("two functions"));
    }

    #[test]
    fn a_function_without_a_tab_goes_in_the_plugins_section() {
        let m = check(sample()).unwrap();
        let f = &m.functions[0];
        assert_eq!(m.tab_name(f), None);
        assert_eq!(m.panel_name(f), "Areas");
    }

    #[test]
    fn a_plugin_of_abi_one_cannot_declare_panels() {
        let mut v = panel_manifest();
        v["abi"] = serde_json::json!(1);
        let why = check(v).unwrap_err();
        assert!(why.contains("can't declare panels"), "{why}");
    }

    #[test]
    fn a_manifest_of_abi_two_without_panels_loads_as_before() {
        let mut v = sample();
        v["abi"] = serde_json::json!(2);
        let m = check(v).unwrap();
        assert!(m.panels.is_empty());
        assert_eq!(m.functions[0].ui, FunctionUi::Both);
    }

    #[test]
    fn a_function_with_ui_dialog_loads_without_a_ribbon_button() {
        let mut v = sample();
        v["abi"] = serde_json::json!(5);
        v["functions"][0]["ui"] = serde_json::json!("dialog");
        let m = check(v).unwrap();
        assert_eq!(m.functions[0].ui, FunctionUi::Dialog);
        assert_eq!(serde_json::from_value::<FunctionUi>(serde_json::json!("dialog")).unwrap(), FunctionUi::Dialog);
        assert!(!m.functions[0].ui.on_ribbon());
        assert!(FunctionUi::Ribbon.on_ribbon());
        assert!(FunctionUi::Both.on_ribbon());
        assert!(!FunctionUi::Panel.on_ribbon());
    }

    #[test]
    fn a_panel_naming_an_unknown_function_is_refused() {
        let mut v = panel_manifest();
        v["panels"][0]["widgets"][7]["function"] = serde_json::json!("elsewhere");
        let why = check(v).unwrap_err();
        assert!(why.contains("elsewhere") && why.contains("hasn't"), "{why}");
        let mut v = panel_manifest();
        v["panels"][0]["refresh"] = serde_json::json!("elsewhere");
        assert!(check(v).unwrap_err().contains("refresh"));
    }

    #[test]
    fn an_unknown_widget_type_is_refused_and_names_the_widget() {
        let mut v = panel_manifest();
        v["panels"][0]["widgets"][1] = serde_json::json!({"type": "chart", "id": "level", "label": "Level"});
        let why = check(v).unwrap_err();
        assert!(why.contains("chart") && why.contains("level"), "{why}");
        // An unknown field of a widget is refused too.
        let mut v = panel_manifest();
        v["panels"][0]["widgets"][1]["extra"] = serde_json::json!(1);
        assert!(check(v).unwrap_err().contains("extra"));
    }

    #[test]
    fn two_widgets_with_one_id_are_refused() {
        let mut v = panel_manifest();
        v["panels"][0]["widgets"][2]["id"] = serde_json::json!("level");
        assert!(check(v).unwrap_err().contains("two widgets"));
    }

    #[test]
    fn the_panel_of_the_specification_reads() {
        let m = check(panel_manifest()).unwrap();
        let p = &m.panels[0];
        assert_eq!((p.id.as_str(), p.title.as_str(), p.dock), ("areas", "Area Summary", Dock::Right));
        assert_eq!(p.refresh.as_deref(), Some("summary"));
        assert_eq!(p.widgets.len(), 10);
        assert_eq!(m.functions[0].ui, FunctionUi::Both);
    }

    #[test]
    fn a_widget_nested_too_deep_or_one_too_many_is_refused() {
        let mut deep = serde_json::json!({"type": "label", "text": "x"});
        for _ in 0..MAX_WIDGET_DEPTH {
            deep = serde_json::json!({"type": "row", "widgets": [deep]});
        }
        let mut v = panel_manifest();
        v["panels"][0]["widgets"] = serde_json::json!([deep]);
        assert!(check(v).unwrap_err().contains("nests"));
        let many = Value::Array((0..=MAX_WIDGETS).map(|_| serde_json::json!({"type": "separator"})).collect());
        let mut v = panel_manifest();
        v["panels"][0]["widgets"] = many;
        assert!(check(v).unwrap_err().contains("more than"));
    }

    /// The panel and settings of the specification's ABI 3 example.
    fn abi3_manifest() -> Value {
        serde_json::json!({
            "id": "bimcraft-scripts",
            "version": "0.8.0",
            "abi": 3,
            "name": "BIMCraft Scripts",
            "icon": "script",
            "permissions": ["files"],
            "panels": [{
                "id": "scripts",
                "title": "Scripts",
                "icon": "script",
                "dock": "right",
                "on_open": "panel_catalog",
                "refresh": "panel_catalog",
                "widgets": [
                    {"type": "search", "id": "search", "placeholder": "Search scripts"},
                    {"type": "list", "id": "scripts", "height": 420, "empty": "No scripts"}
                ]
            }],
            "settings": {
                "title": "Scripts",
                "description": "Where the debug scripts are and which set the panel lists.",
                "fields": [
                    {"id": "folder", "type": "string", "title": "Scripts folder",
                     "x-bimcraft": {"kind": "path", "folder": true}},
                    {"id": "mode", "type": "string", "title": "Scripts",
                     "enum": ["debug", "embedded"], "default": "embedded"}
                ],
                "scripts": {"extensions": ["py"], "catalog": "scripts.json",
                            "max_files": 200, "max_bytes": 262144}
            },
            "functions": [
                {"id": "panel_catalog", "label": "Scripts", "ui": "panel"},
                {"id": "run_script", "label": "Run Script", "ui": "panel",
                 "params": {"type": "object", "properties": {"row": {"type": "string"}}}},
                {"id": "check_script", "label": "Check Script", "ui": "panel",
                 "params": {"type": "object", "properties": {"row": {"type": "string"}}}}
            ]
        })
    }

    #[test]
    fn a_manifest_of_abi_three_reads_search_a_list_icons_and_settings() {
        let m = check(abi3_manifest()).unwrap();
        assert_eq!(m.icon.as_deref(), Some("script"));
        assert_eq!(m.panels[0].icon.as_deref(), Some("script"));
        assert!(matches!(m.panels[0].widgets[0], Widget::Search { .. }));
        assert!(matches!(m.panels[0].widgets[1], Widget::List { .. }));
        let settings = m.settings.as_ref().unwrap();
        assert_eq!(settings.fields.len(), 2);
        assert_eq!(settings.scripts.as_ref().unwrap().max_files, 200);
    }

    #[test]
    fn the_abi_three_fields_and_widgets_are_refused_at_abi_two() {
        for change in [
            |v: &mut Value| v["icon"] = serde_json::json!("script"),
            |v: &mut Value| v["panels"][0]["icon"] = serde_json::json!("script"),
            |v: &mut Value| {
                v["panels"][0]["widgets"] = serde_json::json!([{"type": "search", "id": "search"}]);
            },
            |v: &mut Value| {
                v["panels"][0]["widgets"] = serde_json::json!([{"type": "list", "id": "scripts"}]);
            },
            |v: &mut Value| {
                // A settings block with no new fields is still ABI 3's alone.
                v["settings"] = serde_json::json!({"title": "Scripts", "fields": []});
            },
            |v: &mut Value| v["functions"][0]["icon"] = serde_json::json!("script"),
        ] {
            let mut v = abi3_manifest();
            v["abi"] = serde_json::json!(2);
            change(&mut v);
            assert!(check(v.clone()).is_err(), "{v}");
        }
        // The ABI 2 manifest with the new fields out of the way reads as before.
        let mut v = abi3_manifest();
        v["abi"] = serde_json::json!(2);
        v.as_object_mut().unwrap().remove("settings");
        v.as_object_mut().unwrap().remove("icon");
        v["panels"][0].as_object_mut().unwrap().remove("icon");
        v["panels"][0]["widgets"] = serde_json::json!([{"type": "label", "text": "x"}]);
        v["functions"][0].as_object_mut().unwrap().remove("icon");
        assert!(check(v).is_ok());
    }

    #[test]
    fn an_unknown_icon_is_refused_and_names_the_set() {
        let mut v = abi3_manifest();
        v["icon"] = serde_json::json!("sparkles");
        let why = check(v).unwrap_err();
        assert!(why.contains("sparkles") && why.contains("`search`"), "{why}");
        let mut v = abi3_manifest();
        v["panels"][0]["widgets"] = serde_json::json!([
            {"type": "button", "id": "run", "label": "Run", "function": "run_script", "icon": "sparkles"}
        ]);
        assert!(check(v).unwrap_err().contains("sparkles"));
    }

    #[test]
    fn a_settings_window_and_its_script_limits_are_checked() {
        let mut v = abi3_manifest();
        v["settings"]["fields"] = serde_json::json!([
            {"id": "folder", "type": "string"},
            {"id": "folder", "type": "string"}
        ]);
        assert!(check(v).unwrap_err().contains("two settings fields"));
        let mut v = abi3_manifest();
        v["settings"]["scripts"]["max_files"] = serde_json::json!(0);
        assert!(check(v).unwrap_err().contains("max_files"));
        let mut v = abi3_manifest();
        v["settings"]["scripts"]["catalog"] = serde_json::json!("../scripts.json");
        assert!(check(v).unwrap_err().contains("catalog"));
    }

    #[test]
    fn an_abi_four_manifest_is_minimal_and_described() {
        let path = Path::new("plugin.json");
        let text = r#"{"id":"areas","version":"1.0.0","name":"Areas","abi":4,"module":"plugin.wasm"}"#;
        let m = Manifest::parse(text, path).unwrap();
        assert!(m.functions.is_empty() && m.panels.is_empty() && m.settings.is_none());
        // Every described key is refused in plugin.json.
        for key in ["description", "author", "license", "link", "icon", "settings", "panels", "functions"] {
            let mut v: Value = serde_json::from_str(text).unwrap();
            v[key] = match key {
                "panels" | "functions" => serde_json::json!([]),
                "settings" => serde_json::json!({"title": "x", "fields": []}),
                _ => serde_json::json!("x"),
            };
            let why = Manifest::parse(&v.to_string(), path).unwrap_err();
            assert!(why.contains("describe"), "{key}: {why}");
        }
        // The answer fills the manifest and is checked by the same rules.
        let described: Described = serde_json::from_value(serde_json::json!({
            "description": "Areas",
            "author": "BIMCraft",
            "license": "MIT",
            "link": "https://example.org",
            "icon": "code",
            "settings": null,
            "panels": [{"id": "areas", "title": "Areas"}],
            "functions": [{"id": "summary", "label": "Summary"}]
        }))
        .unwrap();
        let mut m = Manifest::parse(text, path).unwrap();
        described.apply_to(&mut m);
        m.check().unwrap();
        assert_eq!(m.functions[0].id, "summary");
        // The answer must carry its required keys.
        let why = serde_json::from_value::<Described>(serde_json::json!({"panels": [], "functions": []})).unwrap_err();
        assert!(why.to_string().contains("settings"), "{why}");
        // An older plugin still names its functions.
        let why = Manifest::parse(r#"{"id":"a","version":"1.0.0","name":"A","abi":3}"#, path).unwrap_err();
        assert!(why.contains("must declare `functions`"), "{why}");
    }

    /// An ABI 5 manifest that asks for `net`: the block, and no functions, as an ABI 4 manifest has none.
    fn abi5_net(hosts: &[&str], methods: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "id": "billing",
            "version": "1.0.0",
            "name": "Billing",
            "abi": 5,
            "module": "plugin.wasm",
            "permissions": ["net"],
            "net": {"hosts": hosts, "methods": methods}
        })
    }

    #[test]
    fn a_plugin_of_abi_five_may_reach_the_hosts_it_names_and_older_ones_may_not() {
        // ABI 5 loads with one host and POST; no methods at all means GET.
        let m = check(abi5_net(&["api.billing.example.org"], &["POST"])).unwrap();
        let net = m.net.as_ref().unwrap();
        assert!(m.asks_net() && net.allows("POST") && !net.allows("GET"));
        let m = check(abi5_net(&["api.billing.example.org"], &[])).unwrap();
        let net = m.net.as_ref().unwrap();
        assert!(net.allows("GET") && !net.allows("POST"));
        assert_eq!(net.method_names(), ["GET"]);
        // The block and the permission go together.
        let mut v = abi5_net(&["api.billing.example.org"], &[]);
        v.as_object_mut().unwrap().remove("net");
        let why = check(v).unwrap_err();
        assert!(why.contains("asks for the `net` permission but has no `net` block"), "{why}");
        let mut v = abi5_net(&["api.billing.example.org"], &[]);
        v.as_object_mut().unwrap().remove("permissions");
        let why = check(v).unwrap_err();
        assert!(why.contains("doesn't ask for the `net` permission"), "{why}");
        // An older ABI is refused by its version, with the block or without it, and the message says what to do.
        let mut v = abi5_net(&["api.billing.example.org"], &[]);
        v["abi"] = serde_json::json!(4);
        let why = check(v).unwrap_err();
        assert!(why.contains("ABI 4") && why.contains("`net`") && why.contains("abi: 5"), "{why}");
        let mut v = abi5_net(&["api.billing.example.org"], &[]);
        v["abi"] = serde_json::json!(4);
        v.as_object_mut().unwrap().remove("net");
        let why = check(v).unwrap_err();
        assert!(why.contains("can't ask for `net`"), "{why}");
        // The newest ABI this build speaks is 6; a newer one is refused at load.
        let mut v = abi5_net(&["api.billing.example.org"], &[]);
        v["abi"] = serde_json::json!(7);
        let why = check(v).unwrap_err();
        assert!(why.contains("host ABI 7"), "{why}");
    }

    #[test]
    fn a_host_is_a_plain_lower_case_name_and_a_method_is_get_or_post() {
        for bad in [
            "",
            "API.example.org",
            "https://example.org",
            "example.org:8443",
            "example.org/x",
            "user@example.org",
            "*.example.org",
            "exa_mple.org",
            "127.0.0.1",
            "example..org",
            ".example.org",
            "-example.org",
            "example.org.",
        ] {
            assert!(check(abi5_net(&[bad], &[])).is_err(), "`{bad}` was taken as a host");
        }
        assert!(check(abi5_net(&[], &[])).is_err(), "no host at all is no `net`");
        assert!(check(abi5_net(&["a.example.org"; 5], &[])).is_err(), "five hosts are too many");
        assert!(check(abi5_net(&["a.example.org", "a.example.org"], &[])).is_err(), "a host twice");
        for methods in [vec!["PUT"], vec!["get"], vec!["GET", "GET"], vec![""]] {
            assert!(check(abi5_net(&["a.example.org"], &methods)).is_err(), "{methods:?} was taken as methods");
        }
        assert!(check(abi5_net(&["a.example.org", "b.example.org"], &["GET", "POST"])).is_ok());
    }

    #[test]
    fn a_plugin_of_abi_five_keeps_only_the_manifest_keys_and_may_declare_net() {
        let path = Path::new("plugin.json");
        let text = r#"{"id":"billing","version":"1.0.0","name":"Billing","abi":5,"module":"plugin.wasm",
            "permissions":["net"],"net":{"hosts":["api.billing.example.org"],"methods":["POST"]}}"#;
        assert!(Manifest::parse(text, path).is_ok());
        // A described key in `plugin.json` is still refused, as it is for ABI 4.
        let with_description = text.replace("\"module\"", "\"description\":\"x\",\"module\"");
        let why = Manifest::parse(&with_description, path).unwrap_err();
        assert!(why.contains("can't declare `description`"), "{why}");
        // A manifest of ABI 4 may not declare `net` in its file at all.
        let older = text.replace("\"abi\":5", "\"abi\":4");
        let why = Manifest::parse(&older, path).unwrap_err();
        assert!(why.contains("`net`"), "{why}");
    }

    /// A settings window of an ABI 3 plugin with `fields`.
    fn settings_with(fields: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "id": "billing",
            "version": "1.0.0",
            "name": "Billing",
            "abi": 3,
            "functions": [{"id": "license", "label": "Licence…"}],
            "settings": {"title": "Billing", "fields": fields}
        })
    }

    #[test]
    fn a_settings_button_names_a_function_of_this_plugin_and_keeps_no_value() {
        // The button the billing plugin declares: a label, and the function it runs.
        assert!(
            check(settings_with(serde_json::json!([{"type": "button", "id": "license", "label": "Licence…", "function": "license"}])))
                .is_ok()
        );
        assert!(
            check(settings_with(
                serde_json::json!([{"type": "button", "id": "license", "label": "Licence…", "function": "license", "icon": "document"}])
            ))
            .is_ok()
        );
        // It must name a function, and one this plugin declares.
        let why = check(settings_with(serde_json::json!([{"type": "button", "id": "license", "label": "Licence…"}]))).unwrap_err();
        assert!(why.contains("needs a `function`"), "{why}");
        let why =
            check(settings_with(serde_json::json!([{"type": "button", "id": "license", "label": "Licence…", "function": "billing"}])))
                .unwrap_err();
        assert!(why.contains("which this plugin hasn't"), "{why}");
        // It holds no value: the value keys are refused by name.
        let why = check(settings_with(
            serde_json::json!([{"type": "button", "id": "license", "label": "Licence…", "function": "license", "default": "x"}]),
        ))
        .unwrap_err();
        assert!(why.contains("which a button hasn't"), "{why}");
        // The id is part of the settings' own uniqueness, buttons and fields alike.
        let why = check(settings_with(serde_json::json!([
            {"id": "license", "type": "string", "title": "Key"},
            {"type": "button", "id": "license", "label": "Licence…", "function": "license"}
        ])))
        .unwrap_err();
        assert!(why.contains("two settings fields are named `license`"), "{why}");
        // At most eight buttons; ordinary fields are unchanged beside them.
        let many: Vec<serde_json::Value> =
            (0..9).map(|i| serde_json::json!({"type": "button", "id": format!("b{i}"), "label": "Run", "function": "license"})).collect();
        let why = check(settings_with(serde_json::Value::Array(many))).unwrap_err();
        assert!(why.contains("more than 8 buttons"), "{why}");
        assert!(
            check(settings_with(serde_json::json!([
                {"id": "note", "type": "string", "title": "Note"},
                {"type": "button", "id": "license", "label": "Licence…", "function": "license"}
            ])))
            .is_ok()
        );
    }
}
