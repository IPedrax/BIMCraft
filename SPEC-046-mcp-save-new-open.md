# SPEC-046. MCP: separate `save(file)`, `new(file)` and `open(file)` with auto-save

Status: **implemented**, PR [#719](https://github.com/IPedrax/BIMCraft/pull/719) (branch `tz-046`)
Date: 2026-11-29; updated 2026-12-04
Project: BIMCraft 046 (Rust; `apps/bimcraft-cli/src/mcp.rs`, `crates/core/src/bridge.rs`,
`crates/core/src/engine.rs`, `crates/core/src/commands.rs`, `crates/ui-egui/src/control.rs`,
`crates/core/src/lifecycle_tests.rs`)
Source: discussion of 2026-11-29. The window's MCP had no `new`/`open`, and a generic
`execute {command:"open"}` replaced the project without saving. Separate, safe file-lifecycle
tools were needed.
Related: `bridge::REFUSED`, `engine::REPLACES`, `Session::read_only`, `Session::dirty`,
`BimApp::dirty`, `File > New`/`File > Open` in the window.
Task type: MCP tools and the project's lifecycle. The model, `.bimc`, `FORMAT`, the modelling
commands and IFC do not change.

> **In short.** Add three separate MCP tools: `save {file}`, `new {file}` and `open {file}`.
> Before replacing the project, `open` and `new` **save the current project to its own file** when
> it has unsaved changes. A new project that has never been saved is refused until
> `discard_current: true` is given. Generic `execute {command:"open"}` and script lines with
> `open`/`new` are still refused in a window: only the separate tools go through the bridge, and
> only they get the auto-save.

> **State on 2026-12-04.** Implemented in `BIMCraft-046` and pushed as PR #719.
> `check`, `clippy`, `fmt --check`, `i18n check` and a debug build pass; the new tests are written
> but were not run locally under the project's rule — CI on PR #719 runs them. The actual
> implementation, the differences from the original plan and the manual test results are in §15.

## 0. Working rules

1. The working note is Russian; code, comments, error strings and MCP descriptions are English;
   window strings go through `msg!`/`t()`.
2. Tests only on request; CI separately. `check`, `build`, `clippy` (without `--all-targets`),
   `fmt --check` and `i18n check` are allowed.
3. Commits are atomic. Five were made: (a) `Session::dirty` and the snapshot (and the window asks
   the session); (b) the core functions `save_at`/`new_at`/`open_at` (with their tests);
   (c) the bridge `Lifecycle` and the window's behaviour; (d) the MCP tools and their tests;
   (e) documentation and `i18n`. Tests go with the layer they check, not in a commit of their own.
4. No new dependencies; no `unsafe`.
5. `FORMAT` does not change: the files and the model are the same; only the session's lifecycle
   changes.
6. Backward compatibility: `new_model`, `open {path}` and `save {path}` keep working headless;
   `path` remains an alias of `file` in MCP.

## 1. The problem

### 1.1. What existed before this change

| Place | Behaviour |
|---|---|
| `apps/bimcraft-cli/src/mcp.rs`, `core_tools()` | `new_model {name?}`, `open {path}`, `save {path}` |
| `mcp.rs`, `call()` | `new_model`/`open` went through `Backend::own()`: the server's own session only |
| `Backend::own()` | for a window it returned "that would replace the project the window has open" |
| `bridge::REFUSED` | `new`, `open`, `recover`, `highrise`, `tower` could not be called through `execute`/`script` |
| `commands::open_file` | read a file and called `Session::reset`; it knew nothing of unsaved changes |
| `commands::save` | saved the project but did not mark the session saved |
| `BimApp::dirty` | compared `Arc<Model>` with `saved` in the window only; the core did not know |
| `File > Open` | the window itself asked about unsaved changes (`BimApp::pending`) |

The result: in a window an agent could not start or open a project, and allowing `open` through
`execute` would have replaced the current project without saving and without history.

### 1.2. Why simply allowing `open` is not enough

`Session::reset` clears undo/redo and changes `path`, the phase and the design option. Even when
the file on disk is saved, these are lost:

- the changes since the last `save`;
- the Undo/Redo history;
- the open views, the selection and the user's working context;
- the ability to tell "the user wanted to open" from "the agent mistyped a path".

A separate path with an explicit contract is needed, not the removal of `REFUSED`.

## 2. Goals

1. MCP tool `save {file?}` — save the current project to `file` (or to the current `Session::path`).
2. MCP tool `new {file, name?, overwrite?}` — create an empty project and save it to `file`.
3. MCP tool `open {file, discard_current?}` — open a project/IFC/RVT, **after auto-saving the
   current project** as in variant 2.
4. The same behaviour headless (`bimcraft-cli mcp`) and in a window (`mcp --connect`).
5. In a window the separate tools are allowed; generic `execute open` and a `script` with
   `open`/`new` are not.
6. Read-only and dry-run do not bypass auto-save and do not replace the project.
7. An auto-save or open failure must not leave the session half-replaced.

## 3. Non-goals

- No automatic backup/versioning of the file (only saving to the same path).
- No file watcher and no shared editing of one file.
- No change to the `.bimc` format or the model.
- No new core commands with the ids `open_file`/`new_file`; the MCP tools are a thin wrapper over
  the session's internal API.
- No change to `File > New`/`File > Open` in the window, apart from moving `dirty` onto the shared
  `Session::dirty`, which is part of this task.

## 4. Key decision: a "dirty" session

`Session` gains a snapshot of the last save:

```rust
pub struct Session {
    // …
    /// The model as it was last opened, created or saved to a project file; a new project starts
    /// with its empty model here. `None` when the model is not what any file holds (a recovered
    /// snapshot, `Session::mark_unsaved`), so `Session::dirty` stays true.
    saved: Option<Arc<Model>>,
}

impl Session {
    /// Whether the model changed since it was last opened, created or saved to a project file.
    pub fn dirty(&self) -> bool {
        self.saved.as_ref().is_none_or(|saved| !Arc::ptr_eq(saved, &self.model))
    }

    /// Takes the model as it stands as what a project file holds.
    pub fn mark_saved(&mut self) {
        self.saved = Some(Arc::clone(&self.model));
    }

    /// Takes the saved baseline away: a recovered snapshot is not what any file holds.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }
}
```

Rules:

- `Session::new()` — a clean empty project, `saved = Some(model)`, `path = None`.
- `Session::reset(model, path)` — a new baseline: `saved = Some(model.clone())`; `path` as given.
  After a successful `open` or `new` the baseline matches the model.
- `Session::model_mut()` already does `Arc::make_mut`; after the first edit `Arc::ptr_eq` is false
  and `dirty()` is true.
- `undo`/`redo` that return the same `Arc` that was saved make `dirty() == false` again.
- Saving a project (`.bimc`, `.bimcraft`, `.json`) calls `mark_saved()`.
- Saving to `.bimt`, `.ifc`, `.glb`, `.pdf`, `.png`, `.svg` is an export/copy, **not** a clean
  project, and does not change `path` (as already for `.bimt`).
- `BimApp::dirty` delegates to `self.session.dirty()`, so the window and MCP agree.
- `Session::mark_unsaved()` is used by autosave recovery: a recovered project stays dirty and Save
  asks where to put it.

The snapshot is only `Arc<Model>`, with no copy of the model: `Arc::clone` is cheap and
`Arc::ptr_eq` is O(1).

## 5. Core API

The internal functions live in `crates/core/src/commands.rs` and are used by both MCP and the
bridge:

```rust
pub(crate) fn save_at(s: &mut Session, file: Option<&Path>, p: &Value) -> Result<Value, String>;
pub(crate) fn new_at(
    s: &mut Session,
    file: &Path,
    name: Option<&str>,
    overwrite: bool,
    discard_current: bool,
    language: Option<Language>,
) -> Result<Value, String>;
pub(crate) fn open_at(s: &mut Session, file: &Path, discard_current: bool, p: &Value) -> Result<Value, String>;
```

They are not new commands in `ALL`; this is an internal API. The existing `new`, `open` and `save`
commands in `ALL` call them, so CLI scripts and MCP do not diverge.

### 5.1. `save_at`

Actual signature:

```rust
pub(crate) fn save_at(s: &mut Session, file: Option<&Path>, p: &Value) -> R;
```

`file == None` means "to the session's own `Session::path`"; `p` carries `compress?` and
`ifc_origin?`.

1. Determine the extension. For project formats (`.bimc`, `.bimcraft`, `.json`) write
   `Model::to_json` through `write_project` (usually `crate::autosave::atomic_write`; with
   `compress`, a zip holding one `project.json`).
2. For `.bimt` write the template and do not change `Session::path` or the saved baseline.
3. For export formats use the existing `save` (IFC/GLB/PDF/PNG/SVG) and do not change the baseline.
4. On a successful project write in an ordinary session: `s.path = Some(file)`,
   `s.mark_saved()`; the reply gets `"saved": true`.
5. **Read-only exception:** writing over the project's own file is refused with `READ_ONLY` and
   `how`; writing a copy to another file is allowed, but `path` and the baseline do not change
   (the session stays dirty relative to its own file). `Session::reading`/`Kept` also restores
   `saved` if the copy was written through a read-only request.
6. A write error is the command's error; the model and `path` do not change.

`save_at` does not auto-save: it is the user's or agent's explicit action.

### 5.2. `new_at`

Actual signature:

```rust
pub(crate) fn new_at(
    s: &mut Session,
    file: &Path,
    name: Option<&str>,
    overwrite: bool,
    discard_current: bool,
    language: Option<Language>,
) -> R;
```

Order:

1. Check the extension: only `.bimc`, `.bimcraft`, `.json`; `.bimt` is refused for `new`
   (a template is made with `save`).
2. If the file exists and `overwrite != true` — `new: <path> exists; pass overwrite: true`.
3. If the parent directory is missing — `new: <path>: No such file or directory` **before** the
   auto-save, so the current project is not saved for a file that cannot be created.
4. If `s.dirty()` and `discard_current != true` — auto-save the current project (see §6). If
   `s.path` is none — refuse with `the current project has never been saved; …`. On error, stop
   and change nothing.
5. Build `Model::new_in(name, language)`; `language` is the `new` command's argument, otherwise
   `s.model.language`; the name is `name`, otherwise the file stem, otherwise the localized
   `Project`.
6. Write the new project to `file` **atomically** (`crate::autosave::atomic_write`).
7. Only after a successful write: `s.reset(model, Some(file))`, `s.mark_saved()`.
8. Return `{path, name, saved_current}`.

If the write fails, the current session, its `path` and its history stay untouched. `reset` must
not happen before the write.

### 5.3. `open_at`

Actual signature:

```rust
pub(crate) fn open_at(s: &mut Session, file: &Path, discard_current: bool, p: &Value) -> R;
```

`p` passes `as_template?` and the other parameters of the existing `open`.

1. First the auto-save, when the project changed and `discard_current != true`:
   - `s.path` exists — save the current project to `s.path` (not to `file`!) through `save_at`;
   - `s.path` is none — error:
     `open: the current project has never been saved; save it first or pass discard_current: true`;
   - on a save error, stop and do not open `file`.
2. `discard_current: true` skips the auto-save; it is the only way to replace a changed new
   project that has no file.
3. Open `file` with the existing `open_file` (`.bimc`/`.bimcraft`, `.bimt` as a template, `.ifc`).
   `open_file` checks existence and readability itself: a missing or broken file is an error after
   the auto-save, and the current project stays open (this matches §11.2.5).
4. After a successful `reset`: `s.mark_saved()`, then `with_links` (as the `open` command does);
   the reply gets `saved_current: <path> | null`.
5. The core does not read `.rvt`: headless MCP calls `crate::revit::open` after the auto-save; in a
   window the window's importer (`BimApp::open_revit`) is used and the project is replaced when
   the import answers.
6. If the open fails after the auto-save, the current project is already saved; the error names
   the file and the reason.

`discard_current` does not save or delete the old file; it only allows the replacement.

### 5.4. The `open` and `new` commands in `ALL`

- `open` gained an optional `discard_current?: bool` (default `false`) and calls `open_at`. For
  `bimcraft-cli run FILE` there is no current session yet, so the behaviour does not change. For a
  script that has already changed something, `open` without `discard_current` now saves the
  current project first when it has a path, and otherwise refuses — a deliberate change.
- `new` gained optional `file?`, `path?`, `overwrite?`, `discard_current?`. Without `file` it
  behaves as before (a project with no file, English by default); with `file` it calls `new_at`
  and uses the session's language unless `language` is given.
- `new` is marked `Files::Conditional`, and `touches_files` counts the `file` key as a file
  operation: a plugin needs `files`, and a Co-Work guest never writes to the host's disk.

## 6. Auto-saving the current project

One function:

```rust
/// Save `s` to its own file when it changed, before a project-replacing action.
/// A project that has never been saved cannot be auto-saved: the caller decides whether to refuse.
fn auto_save_current(s: &mut Session, action: &str) -> Result<Option<PathBuf>, String> {
    if !s.dirty() {
        return Ok(None);
    }
    let Some(path) = s.path.clone() else {
        return Err(format!(
            "{action}: the current project has never been saved; save it first or pass discard_current: true"
        ));
    };
    save_at(s, Some(&path), &json!({})).map_err(|e| {
        let why = e.strip_prefix("save: ").unwrap_or(&e);
        let then = if action == "open" { "the project was not opened" } else { "the new project was not created" };
        format!("{action}: could not save {why}; {then}")
    })?;
    s.mark_saved();
    Ok(Some(path))
}
```

The public wrapper is `Session::auto_save_current(action)`; the window uses it for RVT.

Requirements (all met):

- save **to `s.path`**, not to the target `file`;
- do not save when `dirty() == false`;
- do not save when `path == None`: this is an explicit refusal, not "nowhere to save";
- a write error (no permission, disk, file busy) is the `open`/`new` error; the target file is not
  touched;
- a successful auto-save is returned in the reply as `saved_current`, so the agent and the user
  see where it went;
- auto-save is not an undo step: it is a file operation, not a model edit;
- `read_only` and `dry_run` never reach the auto-save: `new`/`open` are refused there, and
  `auto_save_current` writes only the project's own file, which read-only also refuses.

## 7. MCP tools

### 7.1. The list

In `core_tools()` (`apps/bimcraft-cli/src/mcp.rs`), added/renamed:

| Name | Arguments | Purpose |
|---|---|---|
| `save` | `file?`, `path?` (alias), `compress?` | save the current project to `file` or to its current path |
| `new` | `file`, `name?`, `overwrite?` | a new empty project, written to `file` at once |
| `open` | `file`, `path?` (alias), `discard_current?` | open a file, auto-saving the current project |

`new_model` stays for backward compatibility in headless mode (a project with no file); in a
window it is still unavailable. Its description says that `new` is the tool for a file.

`open`/`save` accept `path` as an alias of `file`, but the schema prefers `file`; when both are
given and differ — `INVALID_PARAMS`.

### 7.2. Schemas (MCP JSON Schema)

```json
{
  "name": "save",
  "description": "Save the current project to `file` (or to its own file when `file` is omitted). A project file (.bimc, .bimcraft, .json) makes the session clean and sets its file; .bimt and exports (.ifc, .glb, .pdf, .png, .svg) are copies and do not. In a window the path must be absolute.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "file": {"type": "string"},
      "path": {"type": "string", "description": "Deprecated alias of file"},
      "compress": {"type": "boolean"}
    },
    "additionalProperties": false
  }
}
```

```json
{
  "name": "new",
  "description": "Start an empty project (Level 1 at 0, Level 2 at 3000) and save it to `file`. Before replacing, the current project is saved to its own file when it has unsaved changes; a project that has never been saved is refused unless discard_current is true. Refuses to overwrite an existing file unless overwrite is true.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "file": {"type": "string"},
      "name": {"type": "string"},
      "overwrite": {"type": "boolean"},
      "discard_current": {"type": "boolean"}
    },
    "required": ["file"],
    "additionalProperties": false
  }
}
```

```json
{
  "name": "open",
  "description": "Open a .bimc/.bimcraft project, a .bimt template, an .ifc or a .rvt file. When the current project has unsaved changes it is saved to its own file first; if it has never been saved, the call is refused unless discard_current is true. If saving fails, the target is not opened. In a window the path must be absolute.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "file": {"type": "string"},
      "path": {"type": "string", "description": "Deprecated alias of file"},
      "discard_current": {"type": "boolean"}
    },
    "additionalProperties": false
  }
}
```

> **Actual:** `open` and `save` have no `"required": ["file"]`, because only `path` may be given
> (the alias). `Server::call` checks that `file` or `path` exists and that they match
> (`INVALID_PARAMS`). `new` keeps `"required": ["file"]`.

### 7.3. Handling in `Server::call`

- `save`, `new` and `open` go through `Backend::lifecycle(...)`, not `b.own()`.
- `Backend::Own(s)` builds a `Request::Lifecycle` and calls
  `bridge::run(s, &request, Access::Edit)` (the core functions are not duplicated in the MCP
  crate). A relative `file` is resolved from the current directory.
- `Backend::Window(w)` sends `w.ask({"op":"lifecycle", ...})`.
- `new_model` stays `b.own()` and is available headless only.
- `open` of `.rvt` headless: `s.auto_save_current("open")` (when needed), then
  `crate::revit::open`; `saved_current` is added to the reply. In a window the lifecycle request
  is intercepted by the window, which starts `BimApp::open_revit` after the auto-save
  (asynchronously).
- `save` in a window no longer goes through generic `execute` but through lifecycle: `file` is
  checked once and the reply is the same in both modes.

Argument checks (in `Server::call`):

- `file`/`path` — a non-empty string; both given and different — `INVALID_PARAMS`; in a window an
  absolute path, otherwise `INVALID_PARAMS`;
- `overwrite`, `discard_current`, `compress` — booleans only, otherwise `INVALID_PARAMS`;
- unknown keys — `additionalProperties: false` in the schema and `only_keys` in MCP;
- `new` without `file`, and `open` without `file`/`path` — `INVALID_PARAMS`.

## 8. The window's bridge

### 8.1. The new request

In `crates/core/src/bridge.rs`:

```rust
pub enum Request {
    // …
    Lifecycle {
        action: Lifecycle,
        file: Option<PathBuf>,
        name: Option<String>,
        overwrite: bool,
        discard_current: bool,
        /// `save`: write the project compressed (the MCP tool's `compress`).
        compress: bool,
        read_only: bool,
    },
}

pub enum Lifecycle { Save, New, Open }
```

JSON:

```json
{"op":"lifecycle","action":"open","file":"/home/u/house.bimc","discard_current":false,"compress":false,"read_only":false}
```

`parse` accepts `op: "lifecycle"`; `action` is `save|new|open`; `file` is an absolute path in a
window (`new`/`open` require it, `save` may omit it); `overwrite`, `discard_current` and
`compress` are booleans only; an unknown action or a non-absolute path is `Error::Request` and the
connection stays open. `read_only` works as for `execute`/`script`.

### 8.2. Permissions

Actual behaviour:

- `Access::Read` wraps lifecycle in `Session::reading(LET_EDIT, …)`.
- `Request::Lifecycle { read_only: true, .. }` (the agent asked for `--read-only`) wraps it the
  same way with `ASKED`.
- In read-only:
  - `new` and `open` are refused: `` `new`/`open` would replace the project, which is read-only
    for agents: … ``;
  - `save` over the project's own file is refused: `` `save` would write over the project's own
    file … ``;
  - `save` of a copy to **another** file is allowed, but `Session::path` and the baseline do not
    change.
- `Access::Edit` and `read_only: false` — allowed.
- `bridge::REFUSED` **does not change**: `execute {command:"open"}`, `execute {command:"new"}` and
  script lines with them are still refused. Only `Request::Lifecycle` calls
  `save_at`/`new_at`/`open_at` past `refuse`.
- `Request::Lifecycle` never enters `script`; it cannot be composed from script lines.

> Note. §8.2 originally said "refuse before any read or write". The test plan (§11.4.7) allows
> saving a copy in read-only, so the implementation does exactly that: no write to the project's
> own file and no change of the path.

### 8.3. Why this way

Generic `execute` is a universal channel; allowing `open`/`new` there would allow any command that
replaces the project, including `recover`, `highrise`, `tower`. A separate `Lifecycle` is a narrow
door: three actions, explicit arguments, auto-save and permission checks in one place. It keeps
the invariant "an agent does not replace the project with an arbitrary command".

### 8.4. The window

`crates/ui-egui/src/control.rs` (`BimApp::answer_agents`) handles lifecycle as follows:

1. `.rvt` is intercepted **before** `bridge::run`: permissions are checked,
   `Session::auto_save_current("open")` runs, then `BimApp::open_revit` starts the window's
   importer on its own thread. The reply is `{path, saved_current, opening: true}`; the project is
   replaced when the import answers (`install_revit` → `Session::reset`, `path = None`). A read
   error arrives later in the window's status.
2. All other lifecycle requests go through `bridge::run`.
3. After a successful `new` the window does `retire_autosave()` → `reopened()` →
   `autosave_document()`, as File > New.
4. After a successful `open` — `BimApp::opened(path, reply)`, as File > Open: views, selection,
   recent files and autosave are refreshed; a template does not go into recent files.
5. The window **does not** show a save dialog: the core has already auto-saved; if it failed, the
   reply is an error and the project stays.

The old generic `execute open` still refuses; the window shows the project the agent opened or
created on the next frame.

## 9. MCP instructions

In `initialize` for a window the old text:

> `new_model and open are not available; the user starts and opens projects in the window.`

was replaced with:

> `save, new and open are available. They work on files: open and new first save the current project to its own file when it has unsaved changes; a project that has never been saved is refused unless discard_current is true. Generic execute/script cannot replace the project.`

The headless instructions add the same auto-save rules without the window caveat (the sentence
`new and open work on files: …`).

The actual window text in `initialize`:

> `You are attached to the window the user has open: … save, new and open are available. They work on files: open and new first save the current project to its own file when it has unsaved changes; a project that has never been saved is refused unless discard_current is true. Generic execute/script cannot replace the project. …`

`desktop_context`, `execute`, `script`, `list_commands`, `inspect_model`, `query_elements`,
`schedule` and `render` do not change.

> **Small debt:** the `bridge::refuse` text for generic `execute open` still says "an agent never
> starts, opens or recovers a project in a window". The behaviour is right, but the wording
> should be updated so it does not contradict the new `new`/`open`.

## 10. Errors and replies

Errors are English text, as in the core:

| Situation | Reply |
|---|---|
| `open`/`new`, changed, `path` exists, write failed | `open: could not save <path>: <io error>; the project was not opened` (for `new`: `; the new project was not created`) |
| `open`/`new`, changed, `path` is none | `open: the current project has never been saved; save it first or pass discard_current: true` |
| `new`, file exists, no `overwrite` | `new: <path> exists; pass overwrite: true` |
| `new`, directory missing | `new: <path>: No such file or directory` (before the auto-save) |
| `open`, file missing | `open: <path>: No such file or directory` (after the auto-save, when one was needed) |
| `open`, file is not a project | the existing `is not a BIMCraft project: …` |
| read-only: `open`/`new` | `` `open`/`new` would replace the project, which is read-only for agents: <LET_EDIT/ASKED> `` |
| read-only: `save` over its own file | `` `save` would write over the project's own file, which is read-only for agents: … `` |
| read-only: `save` of a copy | success; the session's path does not change |
| generic `execute open` in a window | the existing `would replace the project…` |
| MCP: both `file` and `path`, and they differ | `INVALID_PARAMS` |
| MCP: `new` without `file`, `open` without `file`/`path` | `INVALID_PARAMS` |
| MCP: a relative path in a window | `INVALID_PARAMS` |
| MCP: unknown key or a non-boolean flag | `INVALID_PARAMS` |

Successful replies:

```json
// save
{"path":"/home/u/house.bimc","format":"bimcraft","compressed":false,"saved":true}

// new
{"path":"/home/u/new.bimc","name":"new","saved_current":"/home/u/house.bimc"}

// open
{"path":"/home/u/other.bimc","name":"Other","saved_current":"/home/u/house.bimc","left_out":[]}
```

`saved_current` is `null` when the current project was clean or there was none; a path appears only
when an auto-save actually happened.

## 11. Test plan

Tests go through `Session::execute` and MCP `tools/call`; the bridge through `bridge::run`.

**Where they live:** `crates/core/src/lifecycle_tests.rs` (dirty, `save`/`new`/`open` and
auto-save), `crates/core/src/bridge.rs` (`mod tests`), `apps/bimcraft-cli/src/mcp.rs`
(`mod tests`), `crates/ui-egui/src/tests/control.rs` (lifecycle in a window),
`crates/ui-egui/src/tests/cowork.rs` and `tests.rs` (moving to `Session::dirty`).
Under the project's rule they were not run locally; CI on PR #719 runs them.

### 11.1. `Session::dirty`

1. A new `Session` — `dirty() == false`.
2. `wall` — `dirty() == true`.
3. `save` to `.bimc` — `dirty() == false`; `undo` after the save — true again, `redo` — false.
4. `save` to `.pdf`/`.ifc` — `dirty()` does not change.
5. `save` to `.bimt` — `path` and `dirty` do not change.
6. `open` — `dirty() == false`; `path` is the opened file.

### 11.2. `open` with auto-save

1. Project A saved, changed, `open B` → A on disk has the changes, B is open,
   `saved_current == A`, `dirty() == false`.
2. Project A unchanged, `open B` → A is not rewritten, `saved_current == null`.
3. A changed new project, `path == None`, `open B` → error, A stays open, B is untouched.
4. The same with `discard_current: true` → B is open, the old project is lost by explicit
   permission.
5. A saved, `open` of a missing file → A stays, `saved_current == A` (the auto-save runs before
   the target is checked; that is how it is implemented).
6. A saved, `open` of a broken file → A stays, the error names the file.
7. A read-only disk, changed, `open B` → save error, B is not opened.
8. `open` of `.ifc`/`.rvt` with changes → A is auto-saved, then the import runs.
9. `open` of `.bimt` → A is saved, the template opens as a new project with `path == None`.

### 11.3. `new`

1. `new file` with no changes → the file is created, `path == file`, `dirty() == false`.
2. `new file` with A changed → A is saved, then the file is created, `saved_current == A`.
3. `new` of an existing file without `overwrite` → error, the file is not changed.
4. `new` of an existing file with `overwrite: true` → the file is replaced, A is saved.
5. `new` into a missing directory → error, A is untouched.
6. `new` of a new project with no `path` and with changes, without `discard_current` → error.
7. `new` does not `reset` before a successful write: on an error A's history is intact.

### 11.4. MCP

1. `tools/list` headless and in a window contains `save`, `new`, `open`.
2. `new {file}` in a window creates the file and changes the project; the reply matches headless.
3. `open {file}` in a window auto-saves the current project and opens the new one.
4. `save {file}` in a window writes the file; `save {path}` works as an alias.
5. `execute {command:"open"}` in a window is still `isError`.
6. `script "open {…}"` in a window is still refused before it runs.
7. `open`/`new` in read-only — refused; `save` over the own file — refused.
8. `new` without `file` — `INVALID_PARAMS`; `open` without `file` — `INVALID_PARAMS`.
9. A relative path in a window — refused with a request for an absolute one; headless resolves it
   from the cwd.

### 11.5. Bridge

1. `Request::Lifecycle{Save}` with `Access::Edit` — success.
2. `Lifecycle{New/Open}` with `Access::Read` — refused.
3. `Request::Execute{command:"open"}` — the existing refusal.
4. `Request::Script` with `open` — the existing refusal before the first line.
5. `Lifecycle{Open, read_only:true}` — refused.
6. An unknown `action`/`op` — a request error, the connection is not dropped.

### 11.6. Regression

- `bimcraft-cli run FILE --cmd '…' --save …` works as before.
- `bimcraft-cli mcp FILE` opens the file and offers `save` without `file`.
- `File > New`/`File > Open` in the window behave as before (the unsaved-changes dialog).
- `undo`/`redo`, `read_only`, `dry_run`, `recover`, `highrise`, `tower` are not affected.

## 12. Acceptance criteria

- [x] MCP has separate `save`, `new` and `open` with `file`, working headless and in a window.
- [x] `open` and `new` auto-save a changed current project to its own `Session::path`.
- [x] A new unsaved project is not replaced without `discard_current`; with the flag it is.
- [x] An auto-save error neither opens nor creates the target file.
- [x] `Session::dirty` accounts for `save`/`open`/`new`, undo/redo and export formats.
- [x] `bridge::REFUSED` for generic `execute`/`script` is preserved; lifecycle is a separate door.
- [x] Read-only refuses `new`/`open` and writing over the project's own file; a copy is allowed.
- [x] Replies carry `saved_current`, the path and a clear error.
- [x] The §11 tests are written; `check`, `clippy`, `fmt --check`, `i18n check` and a debug build
      passed locally. The tests run in CI on PR #719 (not run locally under the project's rule).
- [x] The MCP instructions and `docs/areas/desktop.md`/`docs/areas/export.md`, where the lifecycle
      is described, are updated.

## 13. Risks and questions

| Risk | Solution |
|---|---|
| Auto-save overwrites a file the user did not want changed | Save only when `dirty()`; `saved_current` in the reply; `discard_current` is explicit |
| A file on a read-only/network disk | Error before opening; the current project stays |
| Two agents at once | Both go through one `Session`/window; the bridge serializes requests; files are written atomically |
| Relative paths in a window | Require an absolute path; headless resolves from the cwd and returns an absolute path |
| `new` over an existing file | `overwrite: false` by default |
| Undo after an auto-save | Auto-save is not an undo step; the history stays and the baseline moves |
| "Saved" and "exported" get confused | `mark_saved` only for project formats; an export is a copy |
| `open` in a script changes behaviour | Documented: without `discard_current`, a changed project with a path is auto-saved; without a path it is refused |

Open questions:

1. ~~Is `new` without `file` needed?~~ **Resolved:** no. The MCP `new` requires `file`;
   `new_model` stays for a project with no file (headless only). The `new` command without
   `file` is kept for backward compatibility.
2. ~~Should `open` support `save_current: false`?~~ **Resolved:** no, one `discard_current`.
3. ~~Is an automatic `.bak` needed?~~ **Resolved:** no, a separate task if needed.

Decided during implementation:

4. `Request::Lifecycle` carries `compress`, so MCP `save` does not lose the option through a
   window.
5. `open`/`save` have no `"required": ["file"]` in the JSON Schema because of the `path` alias;
   `file`/`path` are checked in `Server::call`.
6. Saving a copy in read-only is allowed and does not change the session's path; `new`/`open` and
   writing over the project's own file are refused.
7. `Session::mark_unsaved()` was added for autosave recovery: a recovered project stays dirty and
   Save asks for a path.

## 14. Definition of Done

- [x] `Session::saved`/`dirty`/`mark_saved` (+ `mark_unsaved`) and every path that updates them.
- [x] `save_at`, `new_at`, `open_at` and the shared `auto_save_current` (+ the public wrapper).
- [x] `bridge::Request::Lifecycle` + `Lifecycle` and the permissions.
- [x] MCP `save`/`new`/`open`, the `path` aliases, schemas and instructions.
- [x] The window and headless behave alike; generic `execute`/`script` still do not replace the
      project.
- [x] The §11 tests, documentation, `i18n`.
- [x] `cargo fmt --check`, `cargo clippy` (without `--all-targets`), `cargo check`,
      `cargo i18n check`; tests in CI (not run locally under the project's rule). The debug build
      and the manual MCP test in a window are in §15.

## 15. Implementation and manual verification (2026-12-04)

Branch: `tz-046`, fork `dronov-dmitry/BIMCraft`; PR:
[IPedrax/BIMCraft#719](https://github.com/IPedrax/BIMCraft/pull/719).

Commits:

| Commit | What |
|---|---|
| `4374e10` | `core: a session knows whether its project is saved` |
| `b7ad687` | `core: save, new and open are file operations with auto-save` |
| `42ab9f2` | `bridge: a lifecycle request for save, new and open` |
| `393910e` | `mcp: save, new and open tools with auto-save` |
| `b4b54c2` | `docs: the MCP project lifecycle` |

### 15.1. Files

- `crates/core/src/engine.rs` — `saved`, `dirty`, `mark_saved`, `mark_unsaved`; the baseline in
  `new`/`reset`/`reset_shared`; `Kept` restores `saved`; `touches_files` knows `file`.
- `crates/core/src/commands.rs` — `save_at`, `new_at`, `open_at`, `auto_save_current`,
  `Session::auto_save_current`, the `new`/`open`/`save` command changes, `Files::Conditional` for
  `new`.
- `crates/core/src/bridge.rs` — `Request::Lifecycle`, `Lifecycle`, parsing and permissions, tests.
- `apps/bimcraft-cli/src/mcp.rs` — the `save`/`new`/`open` tools, `Backend::lifecycle`, argument
  checks, instructions, tests.
- `crates/ui-egui/src/lib.rs`, `autosave.rs` — the window asks `Session::dirty`; a recovered
  project stays dirty.
- `crates/ui-egui/src/control.rs` — lifecycle in the window, RVT through the window's importer,
  refreshing views/autosave after `new`/`open`; the test is in `tests/control.rs`.
- `crates/core/src/lifecycle_tests.rs` — the main lifecycle tests.
- `README.md`, `docs/areas/desktop.md`, `docs/areas/export.md`, `translations/*` — documentation
  and line references.

### 15.2. Differences from the original plan

1. **Order of `open`.** The auto-save runs before the target file is checked; so with a missing or
   broken file the current project is already saved, and `saved_current` in §11.2.5 makes sense.
   `open_file` reports the existence/read error.
2. **`new` and a missing directory.** The directory is checked before the auto-save, so the current
   project is not saved for a file that cannot be created anyway.
3. **Read-only.** Saving a copy to another file is allowed (without changing the path or the
   baseline); `new`/`open` and writing over the project's own file are refused. This follows the
   test plan (§11.4.7), although the original §8.2 refused every lifecycle request.
4. **`compress` in lifecycle.** Added to `Request::Lifecycle`; otherwise MCP `save` would lose
   `compress` through a window.
5. **`open`/`save` schemas.** No `"required": ["file"]`, because only `path` may be given;
   `Server::call` checks presence and equality.
6. **The `new` command.** Gained `file?`/`path?`/`overwrite?`/`discard_current?`; without `file`
   it behaves as before, with `file` it calls `new_at` and uses the session's language by default.
7. **`Session::mark_unsaved`.** Needed so a recovered snapshot is not considered saved.
8. **RVT in a window.** The reply is asynchronous: `{path, saved_current, opening: true}`; the
   project is replaced after the importer answers (`install_revit`).
9. **The window after lifecycle.** `new` → `retire_autosave`/`reopened`/`autosave_document`;
   `open` → `BimApp::opened(path, reply)`; generic `execute open` is still refused.

### 15.3. Local checks

These passed:

```text
cargo check --workspace
cargo clippy --workspace          # no warnings
cargo fmt --all -- --check
cargo i18n check
scripts/debug.sh --non-interactive # build + window with --control 0 --sample
```

Manual checks through `bimcraft-cli mcp` and `mcp --connect` (the new binary):

- `save {file}` → `saved: true`, the project's path;
- `new {file}` with A changed → `saved_current = A`, the new file is empty;
- `open {file}` with B changed → `saved_current = B`, A is open;
- `open` with no file on a project with no path → the `never been saved` refusal;
- `discard_current: true` replaces such a project;
- generic `execute open` → `would replace the project`;
- `save {path}` (the alias) → success;
- read-only: `save` over its own file, `open`, `new` → refused; `save` of a copy → success.

The tests were not run locally under the project's rule; CI on PR #719 runs them.

### 15.4. Optional follow-ups

- Update the `bridge::refuse` text for generic `execute open` (the behaviour is right, the wording
  is stale).
- An automatic `.bak` before overwriting — a separate task if needed.
