# SPEC-048. Run Script macros: `save`, `open` and `new` with files

Status: **implemented**, PR [#721](https://github.com/IPedrax/BIMCraft/pull/721) (branch `tz-048`)
Date: 2026-11-29; updated 2026-12-04
Project: BIMCraft 048 (Rust; `crates/ui-egui/src/script.rs`, `crates/ui-egui/src/tests.rs`,
`crates/core/src/engine.rs`, `crates/core/src/macro_files_tests.rs`)
Source (2026-11-29): after the work on SPEC-035, the user needed to look at and save a project from
**Manage → Macros → Run Script**, but Try (dry-run) refused `save`, `open` and `new`, and
`open`/`new` did not take a file at all.
Related: SPEC-046 (MCP `save`/`new`/`open`), SPEC-047 (`RS` at Macros), `Session::dirty`,
`script_dry_run`, `script_atomic`, `File > Open`.
Task type: file commands in the window's macros. The model, `.bimc`, `FORMAT`, IFC and the MCP
tools do not change; the shared core functions are reused.

> **In short.** Allow three commands in **Manage → Macros → Run Script**:
> `save {"path": …}`, `open {"path": …}` and `new {"path": …}`. Before replacing the project,
> `open`/`new` **save the current project to its own file** (option 2 of SPEC-046). A file command
> divides the script into parts: each part is one undo step, the file command itself is not an
> undo step. **Try** writes and opens nothing: it checks paths and the first parts, and after an
> `open`/`new` it says honestly that the rest was not tried.

> **State on 2026-12-04.** Implemented in PR [#721](https://github.com/IPedrax/BIMCraft/pull/721)
> (branch `tz-048`, fork `dronov-dmitry/BIMCraft`). The branch is based on the head of PR
> [#719](https://github.com/IPedrax/BIMCraft/pull/719) (SPEC-046), so until #719 is merged its
> commits also appear in #721's diff. Local checks are in §13.3; the new tests are written but
> were not run locally under the project's rule — CI on PR #721 runs them (in progress at the time
> of this update). The actual decisions, differences from the plan and the manual test plan are
> in §13.

## 0. Working rules

1. The working note is Russian; code, comments and error strings are English; window strings go
   through `msg!`/`t()`/`tf()`.
2. Tests only on request; CI separately. `check`, `build`, `clippy` (without `--all-targets`),
   `fmt --check` and `i18n check` are allowed.
3. Commits are atomic: (a) core `save_at`/`new_at`/`open_at` and `dirty`; (b) the script plan and
   its parts; (c) the Run Script UI; (d) tests; (e) documentation and i18n. In practice,
   `save_at`, `new_at`, `open_at` and `dirty` came from SPEC-046 (PR #719) unchanged; #721 has
   four commits — the plan and its core tests, the UI, documentation and i18n, and a separate fix
   that checks the plan only up to the first `open`/`new`. Tests go with the layer they check.
4. No new dependencies; no `unsafe`.
5. `FORMAT` does not change.
6. The source of truth is **Manage → Macros → Run Script** (`script.rs`). PyAddins do not take
   part in this spec.

## 1. Before this change

The state before the implementation (historical part of the spec).

`Run Script`:

```rust
let dry = self.session.script_dry_run(text)?;
let lines = self.exec_script(text)?.len();
```

- `script_dry_run` refused any line that named a file (`path`/`save`) or replaced the project
  (`new`, `open`, `recover`, …): `engine.rs`, `dry_run_refuses`.
- `exec_script` was `Session::script_atomic`: the whole script was one undo step; an `open`/`new`
  inside it would clear the history and make "all or nothing" impossible.
- `new` did not take a file: it made a project without a path; `save` had to be a separate
  command.
- `open` did not save the current project: it replaced it even when there were unsaved changes.
- The documentation said plainly that Run Script does not touch files
  (`docs/areas/desktop.md:116–119`); the test
  `run_script_tries_a_script_then_runs_it_as_one_undo_step_and_never_touches_a_file`
  checked that `save` was refused.

## 2. Goals

1. `save {"path": …}` in a macro: save the current project (or an export) and go on.
2. `open {"path": …}` in a macro: auto-save the current project by option 2, then open the file.
3. `new {"path": …}` in a macro: auto-save the current one, create an empty project, write it to
   the file.
4. `Try` writes nothing, opens nothing and replaces no project; it checks what can be checked.
5. `Run` does the script in parts; each part is one undo step; file operations are not undone.
6. An error in a part before a file command does not run that file command.
7. An error after `open`/`new` does not bring the old project back: the new one is already open,
   and this is said.
8. Read-only, a Co-Work guest and the MCP dry run keep their refusals.

## 3. Non-goals

- Do not change PyAddins or Python.
- Do not change MCP `execute`/`script`: `open`/`new` through generic MCP are still refused
  (SPEC-046 adds only separate tools).
- Do not make an automatic backup of the file (only saving to the same path).
- Do not change `File > Open`/`File > New`; they already ask about unsaved changes.
- Do not add a file watcher, shared editing or path sandboxing.

## 4. Syntax

### 4.1. `save`

```text
save {"path": "/home/u/house.bimc"}
save {}                             # to the current Session::path
save {"path": "/home/u/house.pdf"}  # an export: the project does not become clean
```

- `path` is the path; without it, `Session::path`; if neither is there, an error.
- Project extensions (`.bimc`, `.bimcraft`, `.json`) update `path` and `dirty`;
  `.bimt`, `.ifc`, `.glb`, `.pdf`, `.png`, `.svg` are a copy/export, and `path` and `dirty` do not
  change.
- `save` is a fix point: the lines before it run as one undo step, the file is written, and the
  lines after it start a new part.

### 4.2. `open`

```text
open {"path": "/home/u/other.bimc"}
open {"path": "/home/u/other.bimc", "discard_current": true}
```

- `.bimc`/`.bimcraft`, `.bimt`, `.ifc`, `.rvt` — as `open` in the core.
- When the current project changed (`Session::dirty()`):
  - `Session::path` is there — save the current project **to it** (not to the `path` being
    opened!);
  - `Session::path` is not there — an error until `discard_current: true` is given.
- When the auto-save fails, the open is not done and the current project stays.
- `discard_current: true` skips the auto-save; the old file is not deleted.
- After a successful open: `Session::path` is the new file (except `.bimt`: a template opens as a
  new project without a path), `dirty == false`, the history is empty.

### 4.3. `new`

```text
new {"path": "/home/u/new.bimc", "name": "New House"}
new {"path": "/home/u/new.bimc", "overwrite": true}
new {"name": "Scratch"}         # without a file: as before; save it later with `save`
```

- `path` (alias `file`) — when given, the new project is written there at once; `overwrite: false`
  by default, so an existing file is not replaced.
- The extension is only `.bimc`/`.bimcraft`/`.json`; `.bimt` is forbidden for `new`.
- The current project is auto-saved as for `open`.
- Writing the new file is atomic; `reset` happens only after a successful write. On an error the
  current project and its history do not change.
- Without `path` — the old behaviour: an empty project without a file, `path == None`,
  `dirty == false`; then `save {"path": …}`.

### 4.4. Relative paths

- When the current project has a file, a relative path is relative to its folder.
- Otherwise it is relative to the window process's working directory.
- The reply/status shows the path as absolute.

## 5. Parts and undo

A file command (`save`, `open`, `new`) is a **barrier**.

```text
wall {...}                 # part 1
wall {...}
save {"path": "a.bimc"}    # barrier: part 1 is fixed, the file is written
wall {...}                 # part 2
open {"path": "b.bimc"}    # barrier: is part 2 saved to a.bimc? no — to Session::path
wall {...}                 # part 3, already in b.bimc
```

Rules:

- Each part is a regular `Session::script_atomic`: a dry run, then one undo step, `Script`.
- The history is not cleared between parts, except by `open`/`new` (they call `Session::reset`
  and clear undo/redo).
- `save` does not clear the history; the parts before and after it are different undo steps, so
  the file on disk matches the fixed state.
- `open`/`new` are not undone: the file has already been read/written, the history is replaced.
- References `@name`, `$last`, `$-2` **do not cross a barrier**: a name's scope is one part. A line
  after `open`/`new` cannot refer to an id from the old project; the same after `save`, so the
  rule is one rule.
- The lines after `open`/`new` run on the new project.

The status after Run:

```text
Ran 5 lines in 3 parts: saved /home/u/a.bimc; opened /home/u/b.bimc.
```

For a script without file commands, the old message:

```text
Ran 2 lines as one undo step.
```

## 6. Try (dry run)

`Try` must have no side effects.

### 6.1. `save` in Try

- Check the path: the parent folder exists, the path is not a folder, the extension is allowed.
- Write nothing; say `Would save to <abs path>`.
- Go on checking the following parts on the current project, because `save` does not change the
  model.
- If `path` is not given and there is no `Session::path`, an error.

### 6.2. `open`/`new` in Try

- Check the path:
  - `open`: the file exists and can be read;
  - `new`: the extension, the parent folder, `overwrite`;
  - the auto-save of the current project: `dirty` and `Session::path`; without a path, an error
    until `discard_current`.
- Do not read or replace the project.
- Say what will happen next:

```text
Would open /home/u/b.bimc (the current project would be saved to /home/u/a.bimc).
Lines after it run on the opened project and are not tried here.
```

- The lines after `open`/`new` in Try **are not run**: their model is not open yet. This is more
  honest than pretending they were checked.
- An error in a part before `open`/`new` is a normal Try error; the file is not touched.

### 6.3. Where this lives

`Session::script_dry_run` was not changed: it is used by MCP and must keep refusing files and
replacing the project. A separate plan was added for the window:

```rust
pub struct ScriptPlan {
    pub steps: Vec<PlanStep>,   // parts and file steps in the order they run
    pub untried: usize,         // commands after the first open/new that Try did not try
}

pub enum PlanStep {
    Part(ScriptPart),           // the lines between barriers
    File(FileCheck),            // save/open/new with checked parameters
}

pub struct ScriptPart {
    pub text: String,           // the part's lines; line numbers are the script's
    pub lines: usize,           // how many commands it runs
    pub changes: bool,          // whether it can change the project (for the dirty check after it)
}

pub struct FileCheck {
    pub line: usize,
    pub step: FileStep,
    pub saved_current: Option<PathBuf>, // where open/new would save the current project
}

pub enum FileStep {
    Save { path: PathBuf },
    Open { path: PathBuf, discard_current: bool },
    New { path: Option<PathBuf>, name: Option<String>, overwrite: bool, discard_current: bool,
          language: Option<Language> },
}

pub struct ScriptReport {
    pub lines: usize, pub parts: usize,
    pub saved: Vec<PathBuf>, pub opened: Vec<PathBuf>, pub made: Vec<PathBuf>,
    pub recent: Vec<PathBuf>, pub replaced: bool, pub dry: Value,
}

pub enum ScriptMode { Try, Run }
```

`Session::script_plan(text, allow_files: bool)`:

- reads the lines with `script_line`, cuts them into parts at `save`/`open`/`new`;
- with `allow_files = false` (MCP), a file or a project replacement is an error, as in
  `script_dry_run`;
- for the window (`true`), builds the plan and checks paths **only up to and including the first
  `open`/`new`**: an error in a later file command must not cancel the open before it;
- tracks the "planned" path and dirty state: a part that changes the project makes it dirty, a
  `save` of a project format makes it clean and sets the path, `open`/`new` make it clean and new;
- a `save` without `path` takes the path from this planned `Session::path`;
- relative paths are resolved from the project's folder, else from cwd, and enter the plan as
  absolute;
- runs no commands. Bad JSON in an ordinary line does not fail the plan: execution names the
  error.

`Session::script_run_plan(plan, mode: Try|Run)`:

- `Try`: a cumulative dry run of the parts up to the first `open`/`new` (parts are not rolled
  back between themselves; the whole run is rolled back at the end); `save` is checked but not
  written; the first `open`/`new` is checked and the rest is not run;
- `Run`: for each part, `script_dry_run` on the current project, then `script_atomic`; then the
  file command (`save_at`/`open_at`/`new_at`, and `new` without a file — `auto_save_current` +
  `reset`);
- an error returns the line number and the command; when parts or file commands already ran
  before it, the error gets `before the error: …` (for example, `opened /path/b.bimc`);
- `ScriptReport` gives the status its line/part counts and the `saved`/`opened`/`made` paths, and
  the window its `replaced` and `recent`.

The core functions `save_at`, `new_at`, `open_at`, `auto_save_current` and `Session::dirty` come
from SPEC-046 (PR #719) and are not duplicated.

## 7. Run Script UI

`crates/ui-egui/src/script.rs`:

- `run_script_text` no longer calls `script_dry_run`/`exec_script` directly. For an ordinary
  window it calls `Session::script_plan(text, true)` + `script_run_plan(_, ScriptMode::Run)`,
  writes `report.recent` into recent, and sets the status through `run_said`.
- A Co-Work guest stays on the old path (`script_dry_run` locally, `exec_script` on the host):
  a guest's file commands are still refused.
- Try: for the window — `script_plan` + `ScriptMode::Try`, then `try_said`, which adds to the
  `summary` line "Would save/open/create …" and "The current project would be saved to …", and
  when `plan.untried > 0` — "Lines after it run on the opened project and are not tried here.".
- Run: `run_said` lists the files (`saved …; opened …; created …`) and the line/part counts;
  without files — the old "Ran N lines as one undo step." with the summary.
- The dialog's hint:

  ```text
  Try checks paths and the parts up to open/new and changes nothing.
  Run does it in parts: one undo step for each part before a file command.
  open and new save the current project to its own file first, when it changed.
  ```

- "Try" and "Run" stay; `Close`/Esc do not change.
- An error in the dialog: the line number, the command and the reason; for `open`/`new` — which
  file and which part already ran (through the core's `before the error: …`).
- After Run with `open`/`new` the dialog closes, and the window does what File > Open / File >
  New do: `retire_autosave` → `reopened` → `autosave_document`, keeping the status.
- When a script has only file commands, it has no modelling parts (`parts == 0`); the status still
  lists the files.

## 8. Limits and safety

- `Session::read_only` (an agent) — file commands in Run Script refuse with the usual read-only
  text; the user's GUI is not read-only.
- Co-Work guest: `Session::no_files` already refuses files; a guest's script with
  `save`/`open`/`new` refuses, as before. A host's script works.
- MCP `script`/`script_dry_run` gets no file rights: `allow_files = false`.
- `open`/`new` do not go around `bridge::REFUSED`; this is the user's window, not MCP.
- Auto-save only when `dirty()`; a clean session does not rewrite the file.
- A read/write error is a script error; the project is not replaced.
- Paths are not sandboxed: the user writes the macro themselves.

## 9. Test plan

**Where it lives:** `crates/core/src/macro_files_tests.rs` (the `save` barrier, Try, `open`
auto-save, `new`, `overwrite`, `.bimt`, errors before/after a barrier, references, read-only, a
guest, `new {}` after `save`) and `crates/ui-egui/src/tests.rs` (Run Script: Try writes nothing,
Run writes, a failing part is undone). Under the project's rule the tests were not run locally;
CI on PR #721 runs them.

### 9.1. `save`

1. `wall` + `save {"path": file}` → the file exists, `dirty == false`, `Session::path == file`.
2. Try of the same → no file, the project and the history did not change.
3. `save {}` with `Session::path` → writes there.
4. `save {}` without a path → an error, the project did not change.
5. `save` to `.pdf`/`.ifc` → the file exists, `dirty` does not change, `path` does not change.
6. `save` in the middle: the part before is an undo step and the file holds it; the part after is
   a separate undo step.
7. A write error (a read-only folder) → an error, the project and the history are as they were.
8. After `save`, `undo` returns the project to the state before the part; the file on disk stays.

### 9.2. `open`

1. A is saved and changed; `open B` → A is saved with the changes, B is open,
   `dirty == false`, `Session::path == B`.
2. A is clean; `open B` → A is not rewritten.
3. A new project is changed and has no path; `open B` → an error, A is open, B is untouched.
4. The same with `discard_current: true` → B is open.
5. A is saved; `open` of a missing file → an error, A stays.
6. A is saved; `open` of a broken file → an error, A stays.
7. `open` after `wall` in the same part: the part before the open is fixed, A is saved, B is
   open.
8. A line after `open` with an `@name` from the part before the open → the error
   "references don't cross a file barrier".
9. `open` of a `.bimt` → A is saved, the template opens, `path == None`, `dirty == false`.
10. Try `open` → B is not open, A did not change; the message says the rest was not tried.

### 9.3. `new`

1. `new {"path": file}` → the file is created, `path == file`, `dirty == false`.
2. A is changed → A is saved, then the file is created.
3. An existing file without `overwrite` → an error, the file is not changed.
4. `overwrite: true` → the file is replaced.
5. `new` without `path` → an empty project without a path; a following `save` writes it.
6. `new` into a folder that does not exist → an error, A is untouched.
7. Try `new` → the file is not created.
8. `new` with `.bimt` → an error.

### 9.4. Parts and errors

1. `wall; wall; save; wall` → 2 undo steps, the file holds 2 walls, then the third wall after
   the save.
2. `wall; open B; wall` → part 1 in A, B is open, part 3 in B; undo after the open clears only B.
3. `wall; open B; badline` → B is open, the part before `badline` ran, the error names the line.
4. `wall; save; badline` → the file is saved, the error comes after the save, undo returns only
   the part after it.
5. `open` without an auto-save path → an error before the open.
6. Try with an error in a part before the open → an error, the file is untouched.
7. Try with `open` and an error after it → the error after the open is **not** shown (it was not
   checked); the message explains this.

### 9.5. Limits

1. `Session::read_only` + `save`/`open`/`new` → a refusal.
2. Co-Work guest + a file command → a refusal; the host works.
3. MCP `script` with `save`/`open`/`new` → still a refusal (SPEC-046 does not change it).
4. `File > Open`/`File > New` do not change.

### 9.6. Regression

1. A script without file commands — one dry run and one undo step, as before.
2. The old test
   `run_script_tries_a_script_then_runs_it_as_one_undo_step_and_never_touches_a_file` is
   rewritten as `run_script_tries_then_runs_in_parts_and_writes_only_when_run`: `save` is now
   allowed, and the test checks that Try writes nothing and Run writes the file.
3. `RS`/SPEC-047: Run Script opens and file commands do not break the dialog.
4. `cargo check`, `clippy`, `fmt`, `i18n`.

## 10. Acceptance criteria

- [x] `save`, `open` and `new` with `path` work in Run Script.
- [x] `open`/`new` auto-save the changed current project to its own file.
- [x] A new project that was never saved is not replaced without `discard_current`.
- [x] Try writes and opens nothing; it says honestly that nothing after open/new was tried.
- [x] Run does the parts; each is one undo step; file operations are not undone.
- [x] An error before a file command does not run it; an error after open/new leaves the new
      project.
- [x] `save` marks the project clean only for project formats.
- [x] The read-only/guest/MCP refusals stay.
- [x] Tests §9, i18n, documentation.

## 11. Risks and questions

| Risk | Solution |
|---|---|
| A script is no longer "all or nothing" when it has files | The parts are atomic; this is explicit in the hint and the status |
| `save` in the middle leaves a file behind an error after it | `save` is a barrier; the file matches the fixed part |
| `open`/`new` lose the undo history | That is a project replacement; the description and the status say so |
| Try does not check the lines after open/new | An honest message; otherwise a temporary project and a full run would be needed |
| Relative paths | From the project's folder, else from cwd; the status shows the absolute path |
| `new` overwrites a file | `overwrite: false` by default |
| MCP accidentally gets files | `allow_files = false` for MCP; a test |
| A Co-Work guest writes to the host's disk | `no_files` stays; a test |

Open questions:

1. Does the dialog need a separate list of "parts" and a "Run next part" button? Not in this
   spec: Run does everything and the status lists the parts.
2. Does `save` need a mode without a barrier (so the file does not fix a part)? No: otherwise the
   file and undo disagree.
3. Does a macro need `new` without `path`? Yes, it stays for the `new` → commands → `save`
   scenario.

## 12. Definition of Done

- [x] Core `Session::dirty`/`save_at`/`new_at`/`open_at` (from SPEC-046 or here).
- [x] `script_plan`/`script_run_plan` with `allow_files`; MCP without files.
- [x] `new` takes `path`/`file`, `overwrite`, `discard_current`; `open` takes
      `discard_current`.
- [x] `Run Script` uses the plan; Try is safe; the status is by parts.
- [x] Tests §9, the updated old test, i18n.
- [x] `docs/areas/desktop.md` (Run Script) and `docs/areas/cowork.md` (guest/files).
- [x] `cargo fmt --check`, `cargo clippy` (without `--all-targets`), `cargo check`,
      `cargo i18n check`; tests on request/in CI.

## 13. Implementation (2026-12-04)

Branch: `tz-048`, fork `dronov-dmitry/BIMCraft`; PR:
[IPedrax/BIMCraft#721](https://github.com/IPedrax/BIMCraft/pull/721). The base is the head of PR
[#719](https://github.com/IPedrax/BIMCraft/pull/719) (`0171a75`, SPEC-046), so until #719 is
merged its commits also appear in #721's diff.

Commits:

| Commit | What |
|---|---|
| `69bf3e5` | core: `save`, `open` and `new` cut the script into parts; the plan, Try/Run, tests |
| `dd46027` | ui: Run Script through the plan, the hint and the status, the window refreshed after `open`/`new` |
| `b6b75a6` | docs: Run Script and Co-Work, i18n |
| `9ebdb38` | core: the plan checks paths only up to the first `open`/`new` |
| `e2e40e1` | tests: compare the file lists without cloning (clippy 1.100) |
| `5d94fe8` | docs: SPEC-048 |
| `6fccb31` | tests: fix the macro file expectations |
| `006b637` | docs: SPEC-048 after the rebase |
| `9099a2a` | i18n: refresh the catalogs for the rebased sources |
| `7ad59ce` | core: a project is saved after the command that opened it |
| `26a38f9` | i18n: refresh after the open/new fix |
| `40d53e3` | ui: open with `discard_current` after Don't Save |

### 13.1. Files

- `crates/core/src/engine.rs` — `FileStep`, `ScriptPart`, `FileCheck`, `PlanStep`, `ScriptPlan`,
  `ScriptMode`, `ScriptReport`; `Session::script_plan`, `try_script_plan`, `run_script_plan`,
  `file_step`, `check_file_step`, `run_file_step`, `done_before`; `dry_diff` and `merge_dry`;
  `file_key` includes `file`; `transaction` restores `saved`.
- `crates/core/src/macro_files_tests.rs` — the tests of §9.
- `crates/ui-egui/src/script.rs` — Try/Run through the plan, `try_said`/`run_said`, the hint,
  `reopened` after a project replacement.
- `crates/ui-egui/src/tests.rs` — the updated Run Script test.
- `docs/areas/desktop.md`, `docs/areas/cowork.md`, `crates/ui-egui/CLAUDE.md`, `translations/*`.

### 13.2. Differences from the plan

1. **Stacked PR.** `save_at`/`new_at`/`open_at`/`dirty` are not duplicated: they come from
   SPEC-046 (PR #719), and the 048 branch is based on its head. After #719 is merged, #721's diff
   will be only 048.
2. **The plan checks paths only up to and including the first `open`/`new`.** Otherwise an error
   in a later file command would cancel the `open` before it, contrary to §5. Errors after
   `open`/`new` are named by execution, already on the new project.
3. **Bad JSON in an ordinary line does not fail the plan.** The plan reads params only to check
   references; execution of that line names the error, and the parts before it already ran. The
   params of file commands, on the other hand, are parsed in the plan — otherwise the path would
   be unknown.
4. **`new` without `path` in a macro auto-saves the current project**, like `open`/`new` with a
   file; a changed project without a path needs `discard_current`. The `new` command without
   `file` outside Run Script keeps the old behaviour.
5. **`save` in a macro takes `path`.** `compress` and `ifc_origin` are not part of §4.1 and are
   not passed through `FileStep::Save`; if needed, that is a separate change.
6. **`open` in a macro does not pass `as_template`.** `.bimt` is recognised by its extension and
   opens as a template; an explicit `as_template` for a project file is not supported.
7. **A Co-Work guest** stays on the old path: `script_dry_run` locally and `exec_script` on the
   host, where `no_files` refuses file commands. A host's script goes through the plan and
   works.
8. **Try is cumulative:** the parts before the first `open`/`new` run in one dry run and are
   rolled back together, not one by one, so a later part sees the changes of the earlier ones.
9. **File commands are not undone.** Undo after `save` returns the model to the state at the
   `save`, but the file on disk stays; after `open`/`new` the history starts again.
10. **`open`/`new` mark the project saved after the post-processing.** `perform` calls
    `model_mut` after a command (`resolve`, a sync), which copies the model away from the
    baseline `open_at`/`new_at` set; so `mark_saved` for `open`/`new` runs at the end of a
    successful `perform`.
11. **The window's Don't Save passes `discard_current`.** The window asks about unsaved changes
    itself; after Don't Save the next open must replace them, not auto-save them over the
    project's own file.

### 13.3. Checks

These passed locally during the implementation:

```text
cargo fmt --all -- --check
cargo check --workspace
cargo check -p bimcraft-core --tests
cargo check -p bimcraft-ui-egui --tests
cargo clippy --workspace -- -D warnings
cargo i18n check
```

After the branch was moved onto the fresh head of #719, formatting and the compilation of the
core and ui test targets were checked again; `clippy` and `i18n` were not run again. CI on PR
#721 runs the full set: on 2026-12-04 Linux, Windows, IFC and Scripts passed; the macOS job was
cancelled by the runner (no logs) and is being re-run.

The tests were **not run locally** under the project's rule; CI on PR #721 runs them.

### 13.4. Manual verification

1. **Try writes nothing.** On a saved project: `wall …` + `save {"path": "scratch.bimc"}` →
   Try: "Would save to …", no file; Run: the file exists, the status is
   `Ran 2 lines in 1 parts: saved …`.
2. **Barrier.** `wall; save {}; wall` → two `Script` steps; Undo removes only the second wall,
   and the file holds the first.
3. **`open` auto-save.** A is changed → `open {"path": "b.bimc"}`: A is written with the changes,
   B opens, `dirty == false`, the history is empty.
4. **A new, never-saved project.** File > New + a wall → `open B` (and `new B`) without
   `discard_current` → the error "never been saved"; with the flag it works.
5. **`new`.** `new {"path": "c.bimc"}` → A is saved, C is empty; repeating without `overwrite`
   → the error "exists"; with `overwrite: true` → replaced.
6. **Errors.** `wall; nope` → the part is rolled back; `wall; save; nope` → the file is written,
   the error comes after; `open B; nope` → B opens, the error says
   `before the error: opened …`.
7. **Try `open`.** `open B; wall …` → "Would open …" and "Lines after it run on the opened
   project and are not tried here."; B is not opened.
8. **A relative path.** With `/tmp/tz048/a.bimc` open: `save {"path": "near.bimc"}` creates
   `/tmp/tz048/near.bimc`, and the status shows the absolute path.

### 13.5. Optional work left

- An explicit `as_template` and the `save` options (`compress`, `ifc_origin`) in a macro.
- A separate list of parts and a "Run next part" button in the dialog — §11 decides not to.
- An automatic `.bak` before overwriting — a separate spec.
