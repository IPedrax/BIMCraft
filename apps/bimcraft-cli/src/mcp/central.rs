use std::path::Path;

use bimcraft_core::central::folder::{Folder, Kind};
use bimcraft_core::central::{Changeset, Replica};
use bimcraft_core::engine::{self, Session};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{FORMAT, MAX_POINTS};
use serde_json::{Value, json};

use super::{Backend, INVALID_PARAMS, only_keys, text, text_arg, tool_error};

pub(super) const ACTIVE: &str = "the session is on a central folder";

pub(super) struct FolderSession {
    folder: Folder,
    replica: Replica,
    pub(super) read_only: bool,
}

impl FolderSession {
    pub(super) fn execute(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        if self.read_only {
            return Err(format!("cannot execute commands while {ACTIVE} and the server is read-only"));
        }
        if engine::find(command).is_some_and(|c| c.id == "undo") {
            if !params
                .as_object()
                .is_some_and(|p| p.keys().all(|key| key == "count") && p.get("count").is_none_or(|v| v.is_null() || v.as_u64() == Some(1)))
            {
                return Err(format!("undo takes one pending line at a time because {ACTIVE}"));
            }
            self.replica.undo_pending().map_err(|why| format!("undo: {why} ({ACTIVE})"))?;
            return Ok(json!({"pending_lines": self.pending_lines()}));
        }
        self.replica.run(command, params).map_err(|why| format!("{why} ({ACTIVE})"))
    }

    pub(super) fn script(&mut self, script: &str, dry_run: bool) -> Result<Value, String> {
        if dry_run {
            let mut session = Session::new();
            session.adopt(self.replica.model().clone());
            session.make_in(self.replica.made_in());
            // The held map already excludes our writer. A second writer may
            // use the same author name, which must not bypass a foreign hold.
            session.author = None;
            session.held = self
                .folder
                .leases()
                .iter()
                .filter(|(_, lease)| lease.writer != self.folder.writer())
                .map(|(&guid, lease)| (guid, lease.author.clone()))
                .collect();
            return session.script_dry_run(script).map_err(|why| format!("{why} ({ACTIVE})"));
        }
        if self.read_only {
            return Err(format!("cannot run a script while {ACTIVE} and the server is read-only"));
        }
        self.replica.script(script).map(Value::from).map_err(|why| format!("{why} ({ACTIVE})"))
    }

    pub(super) fn pending_lines(&self) -> usize {
        self.replica.replies().len()
    }

    fn status(&mut self) -> Result<Value, String> {
        self.folder.refresh()?;
        let lost_leases = self.folder.take_breaks();
        Ok(json!({
            "version": self.replica.version(),
            "head_version": self.folder.version(),
            "pending_lines": self.pending_lines(),
            "leases": self.folder.leases(),
            "lost_leases": lost_leases,
        }))
    }

    fn push(&mut self) -> Result<Value, String> {
        let result = self.replica.push_to(&mut self.folder)?;
        let lost_leases = self.folder.take_breaks();
        Ok(match result {
            Ok(accepted) => json!({"accepted": accepted, "lost_leases": lost_leases}),
            Err(rejected) => json!({"rejected": rejected, "lost_leases": lost_leases}),
        })
    }

    fn pull(&mut self) -> Result<Value, String> {
        let changes = self.replica.pull_from(&mut self.folder)?;
        Ok(self.summarize(&changes))
    }

    fn discard(&mut self) -> Result<Value, String> {
        self.folder.refresh()?;
        self.replica.discard(self.folder.central());
        Ok(json!({"version": self.replica.version(), "lost_leases": self.folder.take_breaks()}))
    }

    fn changes(&mut self, since: u64, filter: Option<Kind>) -> Result<Value, String> {
        let changes = self.folder.changes(since, filter)?;
        Ok(self.summarize(&changes))
    }

    fn summarize(&mut self, changes: &[Changeset]) -> Value {
        let entries: Vec<Value> = changes
            .iter()
            .map(|change| {
                json!({
                    "version": change.version,
                    "kind": change.kind,
                    "author": change.author,
                    "touched": change.touched,
                    "settings": change.settings,
                    "ownership": change.ownership,
                })
            })
            .collect();
        json!({
            "version": self.replica.version(),
            "head_version": self.folder.version(),
            "changes": entries,
            "lost_leases": self.folder.take_breaks(),
        })
    }

    fn ownership(&mut self, lease: bool, guids: &[Guid]) -> Result<Value, String> {
        let author = &self.replica.author;
        let version = if lease { self.folder.lease(author, guids)? } else { self.folder.release(author, guids)? };
        let lost_leases = self.folder.take_breaks();
        Ok(json!({"version": version, "leases": self.folder.leases(), "lost_leases": lost_leases}))
    }
}

fn join(backend: &mut Backend, path: &Path, author: &str, create: bool, from: Option<&str>) -> Result<Value, String> {
    match backend {
        Backend::Own(session) if session.dirty() => {
            return Err("the current project has unsaved changes. Save it before joining a central folder".into());
        }
        Backend::Replica(current) if current.pending_lines() != 0 => {
            return Err("the current central folder has pending work. Use central_push or central_discard before switching folders".into());
        }
        Backend::Window(_) => return Err("central folder tools require a headless MCP server. Start it without --connect".into()),
        _ => {}
    }
    let folder = if create {
        // Open the project itself without following any embedded machine paths.
        let seed = match from {
            Some(from) => engine::read_project(Path::new(from), None)?,
            None => Session::new().model,
        };
        match std::fs::create_dir(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("cannot create the central folder: {e}")),
        }
        Folder::create_at(path, (*seed).clone())?
    } else {
        Folder::open_at(path)?
    };
    let replica = Replica::join_folder(&folder, author)?;
    let reply = json!({
        "version": replica.version(),
        "format": FORMAT,
        "app": env!("CARGO_PKG_VERSION"),
        "writer": folder.writer(),
    });
    *backend = Backend::Replica(FolderSession { folder, replica, read_only: false });
    Ok(reply)
}

fn joined(backend: &mut Backend) -> Result<&mut FolderSession, String> {
    match backend {
        Backend::Replica(central) => Ok(central),
        Backend::Own(_) => Err("no central folder is open. Use central_open or central_create first".into()),
        Backend::Window(_) => Err("central folder tools require a headless MCP server. Start it without --connect".into()),
    }
}

type ParamError = (i64, String);

fn path_arg(name: &str, args: &Value, key: &str) -> Result<Option<String>, ParamError> {
    let path = text_arg(name, args, key)?;
    if path.as_ref().is_some_and(|s| s.trim().is_empty() || s.contains('\0')) {
        return Err((INVALID_PARAMS, format!("`{name}`: `{key}` must be a nonempty path")));
    }
    Ok(path)
}

fn guids_arg(name: &str, args: &Value) -> Result<Vec<Guid>, ParamError> {
    let error = || (INVALID_PARAMS, format!("`{name}`: `guids` must be an array of up to {MAX_POINTS} element GUIDs"));
    let values = match args.get("guids") {
        None => return Ok(Vec::new()),
        Some(value) => value.as_array().filter(|a| a.len() <= MAX_POINTS).ok_or_else(error)?,
    };
    values.iter().map(|value| value.as_str().and_then(Guid::parse).filter(|guid| guid.pending().is_none()).ok_or_else(error)).collect()
}

pub(super) fn call(name: &str, args: &Value, backend: &mut Backend, read_only: Option<&str>) -> Result<Value, ParamError> {
    if let Some(how) = read_only
        && !matches!(name, "central_status" | "central_changes")
    {
        return Ok(tool_error(&format!("`{name}` is unavailable in read-only mode: {how}")));
    }
    let result = match name {
        "central_create" | "central_open" => {
            let create = name == "central_create";
            let keys: &[&str] = if create { &["folder", "author", "from"] } else { &["folder", "author"] };
            only_keys(name, args, keys)?;
            let folder = path_arg(name, args, "folder")?.ok_or_else(|| (INVALID_PARAMS, format!("`{name}` needs `folder`")))?;
            let author = text_arg(name, args, "author")?.ok_or_else(|| (INVALID_PARAMS, format!("`{name}` needs `author`")))?;
            let author = author.trim();
            if author.is_empty() || author.chars().any(char::is_control) {
                return Err((INVALID_PARAMS, format!("`{name}`: `author` must be a nonempty name on one line")));
            }
            let from = path_arg(name, args, "from")?;
            join(backend, Path::new(&folder), author, create, from.as_deref())
        }
        "central_changes" => {
            only_keys(name, args, &["since", "kind"])?;
            let since = args["since"].as_u64().ok_or((INVALID_PARAMS, "`since` must be a nonnegative version".into()))?;
            let kind = match args.get("kind") {
                None => None,
                Some(kind) => Some(
                    serde_json::from_value(kind.clone())
                        .map_err(|_| (INVALID_PARAMS, "`kind` must be commit, lease, release or break".into()))?,
                ),
            };
            joined(backend).and_then(|r| r.changes(since, kind))
        }
        "central_lease" | "central_release" => {
            only_keys(name, args, &["guids"])?;
            let guids = guids_arg(name, args)?;
            let lease = name == "central_lease";
            if lease && guids.is_empty() {
                return Err((INVALID_PARAMS, "`central_lease` needs at least one element GUID".into()));
            }
            joined(backend).and_then(|r| r.ownership(lease, &guids))
        }
        "central_status" | "central_push" | "central_pull" | "central_discard" => {
            only_keys(name, args, &[])?;
            joined(backend).and_then(|r| match name {
                "central_status" => r.status(),
                "central_push" => r.push(),
                "central_pull" => r.pull(),
                _ => r.discard(),
            })
        }
        _ => return Err((INVALID_PARAMS, format!("unknown tool `{name}`"))),
    };
    Ok(match result {
        Ok(value) => text(&value),
        Err(why) => tool_error(&why),
    })
}

pub(super) fn tools() -> Vec<Value> {
    vec![
        json!({"name": "central_create", "description": "Create a version-zero central project in an existing folder and join it. Use from to seed it with a saved project file. Save unsaved work before switching projects.",
            "inputSchema": {"type": "object", "properties": {"folder": {"type": "string"}, "author": {"type": "string"}, "from": {"type": "string"}}, "required": ["folder", "author"], "additionalProperties": false}}),
        json!({"name": "central_open", "description": "Join a central folder and return its version, model format, app version and writer. Save unsaved work or push or discard pending work before switching projects.",
            "inputSchema": {"type": "object", "properties": {"folder": {"type": "string"}, "author": {"type": "string"}}, "required": ["folder", "author"], "additionalProperties": false}}),
        json!({"name": "central_status", "description": "Report this copy's version, the latest visible central version, pending line count, leases and any leases lost since the previous report.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}, "annotations": {"readOnlyHint": true}}),
        json!({"name": "central_push", "description": "Submit all pending work as one batch. Returns accepted with the published result or rejected with the reason. A rejection keeps the pending work.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}}),
        json!({"name": "central_pull", "description": "Take in new central versions and replay pending work locally. Returns summaries of the new entries.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}}),
        json!({"name": "central_changes", "description": "Read central entries after since, optionally filtered by commit, lease, release or break. Entries show the version, author, GUIDs and settings involved.",
            "inputSchema": {"type": "object", "properties": {"since": {"type": "integer", "minimum": 0}, "kind": {"type": "string", "enum": ["commit", "lease", "release", "break"]}}, "required": ["since"], "additionalProperties": false}, "annotations": {"readOnlyHint": true}}),
        json!({"name": "central_discard", "description": "Drop all pending work and take the latest visible central version.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}}),
        json!({"name": "central_lease", "description": "Borrow elements by GUID for this writer. Release them when finished.",
            "inputSchema": {"type": "object", "properties": {"guids": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_POINTS}}, "required": ["guids"], "additionalProperties": false}}),
        json!({"name": "central_release", "description": "Give back leases held by this writer for the selected element GUIDs. Omit guids or pass an empty list to release all this writer's leases.",
            "inputSchema": {"type": "object", "properties": {"guids": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_POINTS}}, "additionalProperties": false}}),
    ]
}
