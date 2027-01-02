//! The bridge (issue 41): how an agent works on the project a window has open. The window, started with `--control PORT`,
//! listens on a local port; `bimcraft-cli mcp --connect` is the MCP server of a headless session, and with a port it runs
//! its tools on the window's session instead. One JSON request a line, one JSON reply a line:
//!
//! - `{"token": T, "op": "hello"}` asks which app is there, what project it has open and whether agents may only read it;
//! - `{"token": T, "op": "execute", "command": "wall", "params": {...}}` runs a command, as `Session::execute` does;
//! - `{"token": T, "op": "script", "text": "...", "atomic": false}` runs a script (`Session::script`, or all or nothing);
//!   with `"dry_run": true` it is tried and taken back, and the reply says what it would do (`Session::script_dry_run`);
//! - `{"token": T, "op": "lifecycle", "action": "save|new|open", "file": "/home/u/house.bimc"}` saves, creates or opens a
//!   project file: the one narrow door through which an agent may replace the project, with the current one auto-saved first;
//! - `{"token": T, "op": "catalog"}` is the command catalog, with the window's plugin commands (`Session::catalog`);
//! - `{"token": T, "op": "context"}` reads the desktop selection and active view, answered by the window in its frame;
//! - `{"token": T, "op": "show", "view": "Level 1", "ids": [100005]}` moves what the window shows ([`Show`]): it opens a view, goes to
//!   elements or to a place and selects, where the user lets agents do so ([`LET_SHOW`]). It is answered as `context` is.
//! - `{"token": T, "op": "close", "views": ["Level 2", "A101"]}` closes the tabs and windows of these views, or with `"inactive": true`
//!   every one but the view on screen ([`Close`]), under the same leave. The reply is the context, with `open_views` beside it.
//!
//! `execute` and `script` may say `"read_only": true`: the agent's side asks to only read (`bimcraft-cli mcp --connect
//! --read-only`). The reply is `{"ok": value}` or `{"error": text}`. The token is made when the window starts and kept in a file
//! only the user can read ([`Entry`]), so another user's process on the machine, or a web page that tries the port, is turned
//! away. An agent never replaces the window's project ([`REFUSED`]), and while the user lets agents only read it
//! ([`Access::Read`]) the session runs its requests read-only ([`Session::reading`]): what would change the project is refused,
//! however it is asked. This is the engine's side: the parts that need a thread or a window are in the apps.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::engine::{REPLACES, Session, find};
use crate::favorites;
use crate::geom::P2;
use crate::inquiry::MAX_NAMES;
use crate::model::MAX_COORD;
use crate::view3d::P3;

/// The longest request line read: a script of a whole building is a few megabytes.
pub const MAX_LINE: usize = 16 << 20;

/// What a window's agent may not do to its project: replace it. It is the user's, and the window starts another or opens one by
/// its own menus, which ask about unsaved changes first.
pub const REFUSED: &[&str] = REPLACES;

/// What the window lets its agents do to its project: change it, as the user does, or only read it (File > Settings > Agents,
/// Allow agents to edit this project).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Edit,
    Read,
}

/// What a refusal says lets the window's agents edit, when the window lets them only read.
pub const LET_EDIT: &str = "the user lets agents edit it in the window, with File > Settings > Agents > Allow agents to edit this project";

/// What a refusal says when the agent's own side asked to only read.
pub const ASKED: &str =
    "this agent's connection asked to only read it (bimcraft-cli mcp --connect --read-only): connect without --read-only to edit";

/// What a refusal says lets the window's agents move what it shows: off until the user ticks it, as the view is theirs.
pub const LET_SHOW: &str = "the user does not let agents move what the window shows: they do in the window, with File > Settings > Agents > Let agents move my view";

/// The file the window leaves its port and token in, in the folder of the user's favorites.
pub const FILE: &str = "bridge.json";

/// A headless session has neither a desktop selection nor an active view.
pub const NO_CONTEXT: &str = "desktop context requires a connected window: start bimcraft --control 0 and use bimcraft-cli mcp --connect";

/// A request, read.
#[derive(Debug, PartialEq)]
pub enum Request {
    Hello,
    /// The current desktop selection and active view; only a window can answer this.
    Context,
    /// Move what the window shows; only a window can do this. It changes no model, so it may be asked by who may only read.
    Show(Show),
    /// Close views the window has open; only a window can do this, and it changes no model either.
    Close(Close),
    /// `read_only`: the agent's side asks to only read, whatever the window lets.
    Execute {
        command: String,
        params: Value,
        read_only: bool,
    },
    /// `dry_run`: tried and taken back ([`Session::script_dry_run`]), what it would do said and nothing of it kept.
    Script {
        text: String,
        atomic: bool,
        dry_run: bool,
        read_only: bool,
    },
    /// The command catalog, with the session's plugin commands.
    Catalog,
    /// Save the current project to a file, or create or open one, the way the MCP tools `save`, `new` and `open` do. `file` is
    /// absolute in a window; `new` and `open` require it, `save` without one writes the session's own file.
    Lifecycle {
        action: Lifecycle,
        file: Option<PathBuf>,
        name: Option<String>,
        overwrite: bool,
        discard_current: bool,
        /// `save`: write a project compressed (`compress` in the MCP tool).
        compress: bool,
        read_only: bool,
    },
}

/// What an agent asks the window to show: a view, a place in it and a selection, each only if it is said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Show {
    /// The view to open: its name (a sheet's number too), its id or its GUID. None: the view on screen.
    pub view: Option<Value>,
    /// The ceiling plan of the level or plan view `view` names, rather than its floor plan.
    pub ceiling: bool,
    /// The elements to select, and to go to unless `place` says where: ids, GUIDs or IFC GlobalIds. An empty list clears the selection.
    pub ids: Option<Vec<String>>,
    /// `select: false`: go to `ids` and leave the selection as it is.
    pub keep_selection: bool,
    pub place: Option<Place>,
    /// Room round what is gone to, mm.
    pub margin: f64,
}

/// Where in a view to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// All of the view, as Zoom to Fit.
    Fit,
    /// A rectangle in the view's own axes, mm: a plan's x and y, a section's distance along its line and height, a sheet's paper.
    Rect([P2; 2]),
    /// A box of the model, mm, for a 3D view.
    Box([P3; 2]),
}

/// The views an agent asks the window to close: their tabs and windows, never the views themselves.
#[derive(Clone, Debug, PartialEq)]
pub enum Close {
    /// These, each by its name (a sheet's number too), its id or its GUID.
    Views(Vec<Value>),
    /// Every view but the one on screen.
    Inactive,
}

impl Close {
    /// What a `close` request may say, for a side that checks before it asks.
    pub const KEYS: [&str; 2] = ["views", "inactive"];

    fn read(o: &Map<String, Value>) -> Result<Close, String> {
        only(o, "close", &Close::KEYS)?;
        let views = match o.get("views") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) if a.len() > MAX_NAMES => return Err(format!("`views` names at most {MAX_NAMES} views")),
            Some(Value::Array(a)) if !a.is_empty() && a.iter().all(names_a_view) => Some(a.clone()),
            Some(_) => return Err("`views` is a list of views' names, ids or GUIDs".into()),
        };
        match (views, flag(o, "inactive", false)?) {
            (Some(views), false) => Ok(Close::Views(views)),
            (None, true) => Ok(Close::Inactive),
            (Some(_), true) => Err("`views` closes these views and `inactive` all but the one on screen: ask for one".into()),
            (None, false) => Err("`close` needs the `views` to close, or `inactive`".into()),
        }
    }
}

/// Refuses what `op` does not take.
fn only(o: &Map<String, Value>, op: &str, keys: &[&str]) -> Result<(), String> {
    match o.keys().find(|k| !keys.contains(&k.as_str()) && !["token", "op", "read_only"].contains(&k.as_str())) {
        Some(key) => Err(format!("`{op}` has no `{key}`; it takes {}", keys.join(", "))),
        None => Ok(()),
    }
}

/// A true or false `key`, `or` where it is not said.
fn flag(o: &Map<String, Value>, key: &str, or: bool) -> Result<bool, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(or),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}` is true or false")),
    }
}

/// Whether `v` can name a view: a name or a GUID, or an id.
fn names_a_view(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty()) || v.is_u64()
}

impl Show {
    /// What a `show` request may say, for a side that checks before it asks.
    pub const KEYS: [&str; 7] = ["view", "ceiling", "ids", "select", "extent", "fit", "margin"];

    fn read(o: &Map<String, Value>) -> Result<Show, String> {
        only(o, "show", &Show::KEYS)?;
        let view = match o.get("view") {
            None | Some(Value::Null) => None,
            Some(v) if names_a_view(v) => Some(v.clone()),
            Some(_) => return Err("`view` is a view's name, id or GUID".into()),
        };
        let ids = match o.get("ids") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) if a.len() > MAX_NAMES => return Err(format!("`ids` names at most {MAX_NAMES} elements")),
            Some(Value::Array(a)) => Some(
                a.iter()
                    .map(|v| match v {
                        Value::String(s) if !s.trim().is_empty() => Ok(s.clone()),
                        Value::Number(n) if n.is_u64() => Ok(n.to_string()),
                        _ => Err(format!("`ids` is a list of ids, GUIDs or IFC GlobalIds, not {v}")),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Some(_) => return Err("`ids` is a list of ids, GUIDs or IFC GlobalIds".into()),
        };
        let place = match (o.get("extent").filter(|v| !v.is_null()), flag(o, "fit", false)?) {
            (Some(_), true) => return Err("`extent` goes to a place and `fit` to all of the view: ask for one".into()),
            (Some(v), false) => Some(Place::read(v)?),
            (None, true) => Some(Place::Fit),
            (None, false) => None,
        };
        let margin = match o.get("margin") {
            None | Some(Value::Null) => 0.0,
            Some(v) => v.as_f64().filter(|x| (0.0..=MAX_COORD).contains(x)).ok_or("`margin` is a length in mm, 0 or more")?,
        };
        let show = Show { view, ceiling: flag(o, "ceiling", false)?, ids, keep_selection: !flag(o, "select", true)?, place, margin };
        if show.view.is_none() && show.ids.is_none() && show.place.is_none() {
            return Err("`show` needs a `view`, `ids`, an `extent` or `fit`".into());
        }
        if show.ceiling && show.view.is_none() {
            return Err("`ceiling` needs the `view` it is of: a level or a plan view".into());
        }
        Ok(show)
    }
}

impl Place {
    /// `extent`: two opposite corners, in any order, both of two numbers or both of three.
    fn read(v: &Value) -> Result<Place, String> {
        let numbers =
            |v: &Value| -> Option<Vec<f64>> { v.as_array()?.iter().map(|x| x.as_f64().filter(|x| x.abs() <= MAX_COORD)).collect() };
        let corners = v.as_array().and_then(|a| a.iter().map(numbers).collect::<Option<Vec<_>>>()).unwrap_or_default();
        match corners.iter().map(Vec::as_slice).collect::<Vec<_>>()[..] {
            [&[ax, ay], &[bx, by]] => Ok(Place::Rect([P2(ax.min(bx), ay.min(by)), P2(ax.max(bx), ay.max(by))])),
            [&[ax, ay, az], &[bx, by, bz]] => Ok(Place::Box([[ax.min(bx), ay.min(by), az.min(bz)], [ax.max(bx), ay.max(by), az.max(bz)]])),
            _ => Err("`extent` is two corners in mm: [[x, y], [x, y]], or [[x, y, z], [x, y, z]] in a 3D view".into()),
        }
    }
}

/// The three file actions of [`Request::Lifecycle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Save,
    New,
    Open,
}

/// Why a request line was not taken.
#[derive(Debug, PartialEq)]
pub enum Error {
    /// The token is missing or wrong: the connection is dropped.
    Token,
    /// The line is no request: what is wrong with it.
    Request(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Token => f.write_str("the token is missing or wrong: the window's bridge file has it"),
            Error::Request(why) => f.write_str(why),
        }
    }
}

/// Whether two tokens are the same, in a time that does not say how much of one was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Reads a request line, for a window whose token is `token`.
pub fn parse(line: &str, token: &str) -> Result<Request, Error> {
    let bad = |why: &str| Error::Request(why.to_string());
    let request: Value = serde_json::from_str(line).map_err(|e| Error::Request(format!("not JSON: {e}")))?;
    let Some(o) = request.as_object() else { return Err(bad("a request is an object")) };
    if !o.get("token").and_then(Value::as_str).is_some_and(|t| same(t, token)) {
        return Err(Error::Token);
    }
    let read_only = match o.get("read_only") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("`read_only` is true or false")),
    };
    match o.get("op").and_then(Value::as_str) {
        Some("hello") => Ok(Request::Hello),
        Some("context") => Ok(Request::Context),
        Some("show") => Show::read(o).map(Request::Show).map_err(Error::Request),
        Some("close") => Close::read(o).map(Request::Close).map_err(Error::Request),
        Some("execute") => {
            let command = o.get("command").and_then(Value::as_str).ok_or_else(|| bad("`execute` needs a `command`, a string"))?;
            let params = match o.get("params") {
                None | Some(Value::Null) => json!({}),
                Some(p @ Value::Object(_)) => p.clone(),
                Some(_) => return Err(bad("`params` is an object")),
            };
            Ok(Request::Execute { command: command.to_string(), params, read_only })
        }
        Some("catalog") => Ok(Request::Catalog),
        Some("script") => {
            let text = o.get("text").and_then(Value::as_str).ok_or_else(|| bad("`script` needs `text`, a string"))?;
            let atomic = match o.get("atomic") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(bad("`atomic` is true or false")),
            };
            let dry_run = match o.get("dry_run") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(bad("`dry_run` is true or false")),
            };
            Ok(Request::Script { text: text.to_string(), atomic, dry_run, read_only })
        }
        Some("lifecycle") => {
            let action = match o.get("action").and_then(Value::as_str) {
                Some("save") => Lifecycle::Save,
                Some("new") => Lifecycle::New,
                Some("open") => Lifecycle::Open,
                Some(other) => return Err(bad(&format!("unknown lifecycle action `{other}`: save, new or open"))),
                None => return Err(bad("`lifecycle` needs an `action`, save, new or open")),
            };
            let file = match o.get("file") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if s.is_empty() => return Err(bad("`file` is a path, not empty")),
                Some(Value::String(s)) => {
                    let path = PathBuf::from(s);
                    if !path.is_absolute() {
                        return Err(bad("`file` is an absolute path"));
                    }
                    Some(path)
                }
                Some(_) => return Err(bad("`file` is a path")),
            };
            if matches!(action, Lifecycle::New | Lifecycle::Open) && file.is_none() {
                return Err(bad("`new` and `open` need a `file`, a path"));
            }
            let name = match o.get("name") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if s.chars().count() <= 1024 => Some(s.clone()),
                Some(_) => return Err(bad("`name` is text of at most 1024 characters")),
            };
            let flag = |key: &str| match o.get(key) {
                None | Some(Value::Null) => Ok(false),
                Some(Value::Bool(b)) => Ok(*b),
                Some(_) => Err(bad(&format!("`{key}` is true or false"))),
            };
            let (overwrite, discard_current, compress) = (flag("overwrite")?, flag("discard_current")?, flag("compress")?);
            Ok(Request::Lifecycle { action, file, name, overwrite, discard_current, compress, read_only })
        }
        Some(other) => Err(Error::Request(format!("unknown op `{other}`: hello, execute, script, lifecycle, catalog, context or show"))),
        None => Err(bad("a request has an `op`")),
    }
}

/// Refuses a command that would replace the project, by whatever name (an id or a shortcut, in any case).
fn refuse(command: &str) -> Result<(), String> {
    match find(command) {
        Some(c) if REFUSED.contains(&c.id) => Err(format!(
            "`{}` would replace the project the window has open, which is the user's: an agent never starts, opens or recovers \
             a project in a window; the user does, with File > New and File > Open",
            c.id
        )),
        _ => Ok(()),
    }
}

/// Runs a request on `session`, as `access` lets the window's agents: read-only ([`Session::reading`]) when the window lets
/// them only read or the request asks to. A script is read through before it runs, so a line that would replace the project
/// stops it before any line has.
pub fn run(session: &mut Session, request: &Request, access: Access) -> Result<Value, String> {
    let how = match (access, request) {
        (Access::Read, _) => Some(LET_EDIT),
        (
            _,
            Request::Execute { read_only: true, .. } | Request::Script { read_only: true, .. } | Request::Lifecycle { read_only: true, .. },
        ) => Some(ASKED),
        _ => None,
    };
    match how {
        Some(how) => session.reading(how, |s| answer(s, request, access)),
        None => answer(session, request, access),
    }
}

fn answer(session: &mut Session, request: &Request, access: Access) -> Result<Value, String> {
    match request {
        Request::Context | Request::Show(_) | Request::Close(_) => Err(NO_CONTEXT.into()),
        Request::Hello => Ok(json!({
            "app": "bimcraft",
            "version": env!("CARGO_PKG_VERSION"),
            "project": session.model.name,
            "read_only": access == Access::Read,
        })),
        Request::Execute { command, params, .. } => {
            refuse(command)?;
            session.execute(command, params)
        }
        Request::Catalog => Ok(session.catalog()),
        Request::Lifecycle { action, file, name, overwrite, discard_current, compress, .. } => match action {
            Lifecycle::Save => crate::commands::save_at(session, file.as_deref(), &json!({"compress": compress})),
            Lifecycle::New => {
                let Some(file) = file else { return Err("new: `file` is required".into()) };
                if let Some(how) = session.read_only {
                    return Err(format!("`new` would replace the project, {}: {how}", crate::engine::READ_ONLY));
                }
                crate::commands::new_at(session, file, name.as_deref(), *overwrite, *discard_current, None)
            }
            Lifecycle::Open => {
                let Some(file) = file else { return Err("open: `file` is required".into()) };
                if let Some(how) = session.read_only {
                    return Err(format!("`open` would replace the project, {}: {how}", crate::engine::READ_ONLY));
                }
                crate::commands::open_at(session, file, *discard_current, &json!({}))
            }
        },
        Request::Script { text, atomic, dry_run, .. } => {
            for (n, line) in text.lines().enumerate() {
                if let Ok(Some(line)) = crate::engine::script_line(line) {
                    refuse(line.command).map_err(|e| format!("line {}: {e}", n + 1))?;
                }
            }
            if *dry_run {
                return session.script_dry_run(text);
            }
            let results = if *atomic { session.script_atomic(text) } else { session.script(text) }?;
            Ok(json!(results))
        }
    }
}

/// The reply line for a result.
pub fn reply(result: Result<Value, String>) -> String {
    match result {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    }
    .to_string()
}

/// A window's way in, as the file keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub port: u16,
    pub token: String,
}

/// Where the file is: beside the user's favorites.
pub fn entry_path() -> Option<PathBuf> {
    favorites::default_path().map(|p| p.with_file_name(FILE))
}

/// Writes the file for the window listening on `entry.port`, readable by the user alone where the system has such a thing.
pub fn write_entry(path: &Path, entry: &Entry) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(json!({"port": entry.port, "token": entry.token}).to_string().as_bytes())
}

/// Reads the file, if it is there and says a port and a token.
pub fn read_entry(path: &Path) -> Option<Entry> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_string(&mut text).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Entry { port: u16::try_from(v["port"].as_u64()?).ok()?, token: v["token"].as_str().filter(|t| !t.is_empty())?.to_string() })
}

/// Removes the file, when it is still the one `entry` wrote: another window's is not this one's to remove.
pub fn remove_entry(path: &Path, entry: &Entry) {
    if read_entry(path).as_ref() == Some(entry) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "0123-token";

    fn walls(s: &Session) -> usize {
        s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Wall(_))).count()
    }

    fn line(v: Value) -> String {
        v.to_string()
    }

    fn execute(command: &str, params: Value) -> Request {
        Request::Execute { command: command.into(), params, read_only: false }
    }

    /// A wall along y.
    fn wall(y: i32) -> Request {
        execute("wall", json!({"points": [[0, y], [4000, y]]}))
    }

    #[test]
    fn a_request_is_read_with_its_token_and_what_is_wrong_with_one_is_said() {
        assert_eq!(parse(&line(json!({"token": T, "op": "hello"})), T), Ok(Request::Hello));
        assert_eq!(
            parse(&line(json!({"token": T, "op": "execute", "command": "wall", "params": {"points": [[0, 0], [1000, 0]]}})), T),
            Ok(execute("wall", json!({"points": [[0, 0], [1000, 0]]})))
        );
        assert_eq!(
            parse(&line(json!({"token": T, "op": "execute", "command": "undo"})), T),
            Ok(execute("undo", json!({}))),
            "no params is none"
        );
        assert_eq!(
            parse(&line(json!({"token": T, "op": "script", "text": "inspect", "atomic": true})), T),
            Ok(Request::Script { text: "inspect".into(), atomic: true, dry_run: false, read_only: false })
        );
        // The token first: a request without it, or with another, says nothing else.
        for request in [
            json!({"op": "hello"}),
            json!({"token": "x", "op": "hello"}),
            json!({"token": 5, "op": "hello"}),
            json!({"token": "", "op": "bogus"}),
        ] {
            assert_eq!(parse(&line(request.clone()), T), Err(Error::Token), "{request}");
        }
        let bad = |request: Value| match parse(&line(request.clone()), T) {
            Err(Error::Request(why)) => why,
            other => panic!("{request}: {other:?}"),
        };
        assert!(bad(json!({"token": T})).contains("`op`"));
        assert!(bad(json!({"token": T, "op": "format"})).contains("unknown op `format`"));
        assert!(bad(json!({"token": T, "op": "execute"})).contains("`command`"));
        assert!(bad(json!({"token": T, "op": "execute", "command": 7})).contains("`command`"));
        assert!(bad(json!({"token": T, "op": "execute", "command": "wall", "params": [1]})).contains("`params`"));
        assert!(bad(json!({"token": T, "op": "script"})).contains("`text`"));
        assert!(bad(json!({"token": T, "op": "script", "text": "x", "atomic": "yes"})).contains("`atomic`"));
        assert!(matches!(parse("[1, 2]", T), Err(Error::Request(why)) if why.contains("object")));
        assert!(matches!(parse("{not json", T), Err(Error::Request(why)) if why.starts_with("not JSON")));
        assert!(matches!(parse("", T), Err(Error::Request(_))));
    }

    #[test]
    fn context_requires_the_token_and_a_desktop_rather_than_inventing_session_state() {
        assert_eq!(parse(&line(json!({"token": T, "op": "context"})), T), Ok(Request::Context));
        assert_eq!(parse(&line(json!({"op": "context"})), T), Err(Error::Token));
        let mut session = Session::new();
        let kept = std::sync::Arc::clone(&session.model);
        for access in [Access::Edit, Access::Read] {
            assert_eq!(run(&mut session, &Request::Context, access), Err(NO_CONTEXT.into()));
        }
        assert!(std::sync::Arc::ptr_eq(&kept, &session.model));
        assert!(session.history().is_empty());
    }

    #[test]
    fn a_show_request_says_what_to_open_where_to_go_and_what_to_select_and_what_is_wrong_with_it() {
        let show = |mut body: Value| {
            body["op"] = json!("show");
            body["token"] = json!(T);
            parse(&line(body), T)
        };
        let read = |body: Value| match show(body) {
            Ok(Request::Show(s)) => s,
            other => panic!("{other:?}"),
        };
        let s = read(json!({"view": "Level 1", "ceiling": true, "read_only": true}));
        assert_eq!(s, Show { view: Some(json!("Level 1")), ceiling: true, ..Show::default() });
        let s = read(json!({"ids": [100005, "2O2Fr$t4X7Zf8NOew3FNr2"], "select": false, "margin": 500}));
        assert_eq!(s.ids, Some(vec!["100005".to_string(), "2O2Fr$t4X7Zf8NOew3FNr2".to_string()]));
        assert!(s.keep_selection && s.margin == 500.0);
        assert_eq!(read(json!({"ids": []})).ids, Some(Vec::new()), "an empty list clears the selection");
        assert_eq!(read(json!({"fit": true})).place, Some(Place::Fit));
        // The corners in any order.
        assert_eq!(read(json!({"extent": [[5, 1], [2, 4]]})).place, Some(Place::Rect([P2(2.0, 1.0), P2(5.0, 4.0)])));
        assert_eq!(read(json!({"extent": [[0, 0, 9], [1, 1, 3]]})).place, Some(Place::Box([[0.0, 0.0, 3.0], [1.0, 1.0, 9.0]])));
        for (body, word) in [
            (json!({}), "needs a `view`"),
            (json!({"zoom": 2}), "no `zoom`"),
            (json!({"view": ["Level 1"]}), "`view`"),
            (json!({"view": ""}), "`view`"),
            (json!({"ids": 100005}), "`ids`"),
            (json!({"ids": [-1]}), "`ids`"),
            (json!({"ids": [], "select": "no"}), "`select`"),
            (json!({"ceiling": true, "fit": true}), "`ceiling`"),
            (json!({"extent": [[0, 0], [1, 1]], "fit": true}), "`fit`"),
            (json!({"extent": [[0, 0], [1, 1, 1]]}), "`extent`"),
            (json!({"extent": [[0, 0]]}), "`extent`"),
            (json!({"extent": [[0, 0], [1e300, 1]]}), "`extent`"),
            (json!({"fit": true, "margin": -1}), "`margin`"),
        ] {
            assert!(matches!(show(body.clone()), Err(Error::Request(why)) if why.contains(word)), "{body}");
        }
        assert_eq!(parse(&line(json!({"op": "show", "fit": true})), T), Err(Error::Token));
        // Without a window there is nothing to move, and nothing changes.
        let mut session = Session::new();
        let kept = std::sync::Arc::clone(&session.model);
        assert_eq!(run(&mut session, &Request::Show(Show::default()), Access::Edit), Err(NO_CONTEXT.into()));
        assert!(std::sync::Arc::ptr_eq(&kept, &session.model) && session.history().is_empty());
    }

    #[test]
    fn a_close_request_names_views_or_asks_for_all_but_the_one_on_screen() {
        let close = |mut body: Value| {
            body["op"] = json!("close");
            body["token"] = json!(T);
            parse(&line(body), T)
        };
        let views = vec![json!("Level 1"), json!(100005)];
        assert_eq!(close(json!({"views": views, "read_only": true})), Ok(Request::Close(Close::Views(views))));
        assert_eq!(close(json!({"inactive": true})), Ok(Request::Close(Close::Inactive)));
        for (body, word) in [
            (json!({}), "needs the `views`"),
            (json!({"inactive": false}), "needs the `views`"),
            (json!({"views": ["Level 1"], "inactive": true}), "ask for one"),
            (json!({"views": []}), "`views` is a list"),
            (json!({"views": "Level 1"}), "`views` is a list"),
            (json!({"views": ["Level 1", ""]}), "`views` is a list"),
            (json!({"views": [-1]}), "`views` is a list"),
            (json!({"views": vec![100005; MAX_NAMES + 1]}), "at most"),
            (json!({"inactive": "yes"}), "`inactive`"),
            (json!({"view": "Level 1"}), "no `view`"),
        ] {
            assert!(matches!(close(body.clone()), Err(Error::Request(why)) if why.contains(word)), "{word}");
        }
        assert_eq!(parse(&line(json!({"op": "close", "inactive": true})), T), Err(Error::Token));
        let mut session = Session::new();
        let kept = std::sync::Arc::clone(&session.model);
        assert_eq!(run(&mut session, &Request::Close(Close::Inactive), Access::Edit), Err(NO_CONTEXT.into()));
        assert!(std::sync::Arc::ptr_eq(&kept, &session.model) && session.history().is_empty());
    }

    #[test]
    fn tokens_are_the_same_only_when_every_byte_is() {
        assert!(same("abc", "abc") && same("", ""));
        assert!(!same("abc", "abd") && !same("abc", "ab") && !same("ab", "abc") && !same("abc", "ABC"));
    }

    #[test]
    fn a_request_runs_on_the_session_as_a_command_does_and_the_reply_says_how_it_went() {
        let mut s = Session::new();
        let ok: Value = serde_json::from_str(&reply(run(&mut s, &wall(0), Access::Edit))).unwrap();
        assert!(ok["ok"]["id"].is_u64() || ok["ok"].is_object(), "{ok}");
        assert_eq!(walls(&s), 1, "the wall is in the session");
        // A command that fails is an error reply, and the model stays.
        let door = execute("door", json!({"at": [99000, 99000]}));
        let err: Value = serde_json::from_str(&reply(run(&mut s, &door, Access::Edit))).unwrap();
        assert!(err["error"].as_str().is_some_and(|e| e.contains("no wall")), "{err}");
        assert_eq!(walls(&s), 1);
        // hello says what is there.
        let hello = run(&mut s, &Request::Hello, Access::Edit).unwrap();
        assert_eq!((hello["app"].as_str(), hello["project"].as_str()), (Some("bimcraft"), Some(s.model.name.as_str())));
        // catalog is the engine's list, and the window's plugin commands with it.
        let catalog = run(&mut s, &Request::Catalog, Access::Edit).unwrap();
        assert!(catalog.as_array().is_some_and(|list| list.iter().any(|c| c["id"] == json!("wall"))));
        // undo is a step like the others.
        run(&mut s, &execute("undo", json!({})), Access::Edit).unwrap();
        assert_eq!(walls(&s), 0);
    }

    #[test]
    fn what_would_replace_the_project_is_refused_by_any_name_and_a_script_is_read_before_it_runs() {
        let mut s = Session::new();
        run(&mut s, &wall(0), Access::Edit).unwrap();
        let kept = std::sync::Arc::clone(&s.model);
        for name in REFUSED {
            assert!(find(name).is_some_and(|c| c.id == *name), "`{name}` is a command id");
            for spelled in [name.to_string(), name.to_uppercase()] {
                let e = run(&mut s, &execute(&spelled, json!({})), Access::Edit).unwrap_err();
                assert!(e.contains("would replace the project"), "{name}: {e}");
            }
        }
        // By a shortcut: whatever an alias of a refused command is.
        for c in REFUSED.iter().filter_map(|n| find(n)) {
            for alias in c.aliases {
                let e = run(&mut s, &execute(alias, json!({})), Access::Edit).unwrap_err();
                assert!(e.contains("would replace the project"), "{alias}: {e}");
            }
        }
        // A script with one such line runs none of its lines, and says which.
        let text = "wall {\"points\": [[0, 5000], [4000, 5000]]}\n# a comment\nnew {}\n";
        for atomic in [false, true] {
            let e =
                run(&mut s, &Request::Script { text: text.into(), atomic, dry_run: false, read_only: false }, Access::Edit).unwrap_err();
            assert!(e.starts_with("line 3: ") && e.contains("`new`"), "{e}");
        }
        assert!(std::sync::Arc::ptr_eq(&kept, &s.model), "nothing ran");
        // The rest of a script runs, and the reply is each line's.
        let ok = run(
            &mut s,
            &Request::Script {
                text: "wall {\"points\": [[0, 5000], [4000, 5000]]}\ninspect".into(),
                atomic: true,
                dry_run: false,
                read_only: false,
            },
            Access::Edit,
        )
        .unwrap();
        assert_eq!(ok.as_array().map(Vec::len), Some(2));
        assert_eq!(walls(&s), 2);
    }

    #[test]
    fn a_window_that_lets_agents_only_read_refuses_their_edits_says_why_and_still_answers_what_reads() {
        let mut s = Session::new();
        run(&mut s, &wall(0), Access::Edit).unwrap();
        let kept = std::sync::Arc::clone(&s.model);
        // The hello says so, and an edit, an undo, a script holding one, by any name, are refused and name the Settings box.
        assert_eq!(run(&mut s, &Request::Hello, Access::Read).unwrap()["read_only"], true);
        assert_eq!(run(&mut s, &Request::Hello, Access::Edit).unwrap()["read_only"], false);
        let script = |text: &str, atomic| Request::Script { text: text.into(), atomic, dry_run: false, read_only: false };
        for request in [
            wall(5000),
            execute("WA", json!({"points": [[0, 5000], [4000, 5000]]})),
            execute("undo", json!({})),
            script("inspect\nwall {\"points\": [[0, 5000], [4000, 5000]]}", false),
            script("inspect\nwall {\"points\": [[0, 5000], [4000, 5000]]}", true),
        ] {
            let e = run(&mut s, &request, Access::Read).unwrap_err();
            assert!(e.contains("read-only for agents") && e.contains("File > Settings > Agents"), "{request:?}: {e}");
        }
        assert!(std::sync::Arc::ptr_eq(&kept, &s.model), "nothing changed");
        assert_eq!(s.history(), ["Wall"], "nor the history");
        assert_eq!(s.read_only, None, "the window's own commands stay the user's");
        // What reads answers.
        assert_eq!(run(&mut s, &execute("inspect", json!({})), Access::Read).unwrap()["counts"]["wall"], 1);
        assert!(run(&mut s, &script("inspect\nschedule {\"category\": \"walls\"}", true), Access::Read).is_ok());
        // Replacing the project is refused whatever the window lets, and says what the user does instead.
        for access in [Access::Edit, Access::Read] {
            let e = run(&mut s, &execute("open", json!({"path": "/nowhere.bimcraft"})), access).unwrap_err();
            assert!(e.contains("would replace the project") && e.contains("File > Open"), "{e}");
        }
        // Let edit, the same agent's edit goes through.
        run(&mut s, &wall(5000), Access::Edit).unwrap();
        assert_eq!(walls(&s), 2);
    }

    #[test]
    fn an_agent_may_ask_to_only_read_a_window_that_lets_it_edit() {
        let mut s = Session::new();
        let asked = |text: &str| parse(&line(json!({"token": T, "op": "execute", "command": text, "read_only": true})), T).unwrap();
        assert_eq!(asked("wall"), Request::Execute { command: "wall".into(), params: json!({}), read_only: true });
        assert!(
            matches!(parse(&line(json!({"token": T, "op": "execute", "command": "x", "read_only": "yes"})), T), Err(Error::Request(why)) if why.contains("`read_only`"))
        );
        let script = parse(&line(json!({"token": T, "op": "script", "text": "inspect", "read_only": true})), T).unwrap();
        assert_eq!(script, Request::Script { text: "inspect".into(), atomic: false, dry_run: false, read_only: true });
        let ask = Request::Execute { command: "wall".into(), params: json!({"points": [[0, 0], [4000, 0]]}), read_only: true };
        let e = run(&mut s, &ask, Access::Edit).unwrap_err();
        assert!(e.contains("read-only for agents") && e.contains("--read-only"), "it says the agent's side asked: {e}");
        assert_eq!(walls(&s), 0);
        assert!(run(&mut s, &script, Access::Edit).is_ok());
    }

    #[test]
    fn a_dry_run_says_what_a_script_would_do_even_where_agents_only_read_and_keeps_nothing() {
        let mut s = Session::new();
        let text = "wall {\"points\": [[0, 5000], [4000, 5000]]}";
        let request = parse(&line(json!({"token": T, "op": "script", "text": text, "dry_run": true})), T).unwrap();
        assert_eq!(request, Request::Script { text: text.into(), atomic: false, dry_run: true, read_only: false });
        assert!(
            matches!(parse(&line(json!({"token": T, "op": "script", "text": "x", "dry_run": 1})), T), Err(Error::Request(why)) if why.contains("`dry_run`"))
        );
        for access in [Access::Edit, Access::Read] {
            let r = run(&mut s, &request, access).unwrap();
            assert_eq!(r["made"][0]["category"], "wall", "{r}");
            assert_eq!(walls(&s), 0, "nothing of it stays");
            assert!(s.history().is_empty());
        }
        // A line that would replace the project stops it as it stops any script.
        let replace = Request::Script { text: "new".into(), atomic: false, dry_run: true, read_only: false };
        assert!(run(&mut s, &replace, Access::Edit).unwrap_err().contains("replace the project"));
    }

    #[test]
    fn lifecycle_saves_creates_and_opens_a_file_with_the_current_project_saved_first() {
        let dir = std::env::temp_dir().join(format!("bimcraft-bridge-lifecycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.bimc");
        let b = dir.join("b.bimc");
        let lifecycle = |action, file: &std::path::Path, discard_current| Request::Lifecycle {
            action,
            file: Some(file.to_path_buf()),
            name: None,
            overwrite: false,
            discard_current,
            compress: false,
            read_only: false,
        };
        // The request is read, and a window's path must be absolute.
        assert_eq!(
            parse(&json!({"token": T, "op": "lifecycle", "action": "new", "file": a}).to_string(), T),
            Ok(lifecycle(Lifecycle::New, &a, false))
        );
        assert!(matches!(
            parse(&json!({"token": T, "op": "lifecycle", "action": "open", "file": "house.bimc"}).to_string(), T),
            Err(Error::Request(why)) if why.contains("absolute")
        ));
        assert!(matches!(
            parse(&json!({"token": T, "op": "lifecycle", "action": "fly", "file": a}).to_string(), T),
            Err(Error::Request(why)) if why.contains("unknown lifecycle action")
        ));
        let mut s = Session::new();
        run(&mut s, &wall(0), Access::Edit).unwrap();
        let reply = run(&mut s, &lifecycle(Lifecycle::Save, &a, false), Access::Edit).unwrap();
        assert_eq!((reply["saved"].as_bool(), s.dirty()), (Some(true), false), "{reply}");
        run(&mut s, &wall(3000), Access::Edit).unwrap();
        let reply = run(&mut s, &lifecycle(Lifecycle::New, &b, false), Access::Edit).unwrap();
        assert_eq!(reply["saved_current"], json!(a), "{reply}");
        assert!(b.exists() && std::fs::read_dir(&dir).unwrap().count() == 2);
        run(&mut s, &wall(6000), Access::Edit).unwrap();
        let reply = run(&mut s, &lifecycle(Lifecycle::Open, &a, false), Access::Edit).unwrap();
        assert_eq!(reply["saved_current"], json!(b), "{reply}");
        assert!(s.path.as_deref() == Some(a.as_path()) && !s.dirty());
        // A window that lets agents only read replaces nothing, and its save over the project's own file is refused.
        let kept = std::sync::Arc::clone(&s.model);
        for request in [lifecycle(Lifecycle::New, &b, true), lifecycle(Lifecycle::Open, &a, true)] {
            let e = run(&mut s, &request, Access::Read).unwrap_err();
            assert!(e.contains("read-only for agents") && e.contains("File > Settings > Agents"), "{e}");
        }
        let e = run(&mut s, &lifecycle(Lifecycle::Save, &a, false), Access::Read).unwrap_err();
        assert!(e.contains("write over the project's own file") && e.contains("read-only for agents"), "{e}");
        assert!(std::sync::Arc::ptr_eq(&kept, &s.model));
        // A copy is not the project's file: a read-only agent may write it and the session keeps its own.
        run(&mut s, &lifecycle(Lifecycle::Save, &dir.join("copy.bimc"), false), Access::Read).unwrap();
        assert!(s.path.as_deref() == Some(a.as_path()) && std::sync::Arc::ptr_eq(&kept, &s.model));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_keeps_a_port_and_a_token_for_the_user_alone_and_is_removed_only_by_its_own_window() {
        let dir = std::env::temp_dir().join(format!("bimcraft-bridge-{}", std::process::id()));
        let path = dir.join("nested").join(FILE);
        let entry = Entry { port: 40123, token: "abc".into() };
        assert_eq!(read_entry(&path), None, "no file");
        write_entry(&path, &entry).unwrap();
        assert_eq!(read_entry(&path), Some(entry.clone()));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        // Another window has written it since: this one leaves it.
        let other = Entry { port: 40124, token: "def".into() };
        write_entry(&path, &other).unwrap();
        remove_entry(&path, &entry);
        assert_eq!(read_entry(&path), Some(other.clone()));
        remove_entry(&path, &other);
        assert_eq!(read_entry(&path), None);
        // What is not a file of ours reads as none.
        for text in ["", "{", "[]", r#"{"port": 70000, "token": "x"}"#, r#"{"port": 5, "token": ""}"#, r#"{"port": "5", "token": "x"}"#] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(read_entry(&path), None, "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
