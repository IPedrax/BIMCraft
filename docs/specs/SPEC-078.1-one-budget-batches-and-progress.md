# SPEC-078.1. BIMCraft: one plugin budget, batches as the main mode, and a progress bar independent of batches

Date: 2026-12-11
Executor: a separate opencode session.
Language: code, comments and interface strings are English; documentation is Russian.

## 0. Where to work

One repository — the **BIMCraft host**:

| What | Path | Note |
|---|---|---|
| BIMCraft host | `/media/kat/Seagate5-2/00_Opensource/27_BIMCraft/BIMCraft-078` | the core, the host's plugin crate and the UI |

Changes in the `bimcraft-plugin-vm-python` plugin repository are in a separate specification,
`SPEC-078.2-plugin-one-budget-and-progress.md`; this specification does not touch it.

The BIMCraft project rules (`CLAUDE.md` at the root and in the crates) apply. Separately: **do not run `cargo build`
or tests** without a direct request from the user in the current task; `cargo check` and `cargo clippy` (without
`--all-targets`) are allowed. Run `scripts/debug.sh` only if it exists at the session root and the user has not asked
otherwise.

## 1. Goal

1. **One plugin execution profile.** No Standard/Extended switch: every call gets one budget for the guest's
   instructions — 500 M fuel and 5000 commands. There is no switch in the interface and no setting in `state.json`.
   There is no hard wall-clock limit: one host command may take as long as it needs, or long commands (export, import,
   opening) would be rolled back (see A6).
2. **The progress bar is separate state.** The bar shows the progress the script itself reports and is **not tied to
   batches**: batches (splitting the work into several calls) may or may not exist; the bar does not reset at their
   boundaries and is not computed from the batch index. The fraction comes only from the `done/total` the script sent.
3. **Batches are the main mode of long work.** The script splits the work into batches; each call is one batch,
   committed as its own undo step. The next batch continues from the cursor, and an error or cancellation does not roll
   back batches already committed. This lets a script work for hours if needed (see part C).

For the bar to be visible, a plugin call from the window must run **in the background**: today it is synchronous, the
UI thread is blocked for the whole call and not a single frame is drawn.

## 2. Current state (before this change)

Host, `crates/plugin/src/runtime.rs`:

- `FUEL = 20_000_000` (`:27`), `WALL = 5 s` (`:44`), `MAX_COMMANDS = 1000` (`:38`);
- `Limits::STANDARD` (`:59`), `Limits::EXTENDED` (`:62`), `Limits::named` (`:65`);
- `config.consume_fuel(true)` (`:225`), `store.set_fuel(budget.fuel)` (`:299`);
- the `wall` check after a call (`:312-313`) and in `execute` (`:495-501`); the `commands` check (`:503-509`);
- `host_info().limits` returns `profile/fuel/seconds/commands` (`:570-575`).

Host, `crates/plugin/src/lib.rs`:

- `LimitProfile { Standard, Extended }` (`:60`), `limits()/name()/named()` (`:68-91`), `LIMITS_ENV` (`:55`);
- `PluginSettings.limits` (a field in `state.json`), `limit_profile`/`set_limit_profile` (`:715-740`);
- reading `state.json` keeps only `Extended` (`:1226`).

UI, `crates/ui-egui/src/plugins.rs`:

- the Standard/Extended radio and the warning about Extended (`:1047-1064`);
- the panel call is synchronous: `plugin_panels.rs:154` → `self.run(...)` → `exec` (`ui-egui/src/lib.rs:2505`).

Core, `crates/core`:

- `progress::Progress` — `Mutex<&'static str>` + `AtomicU64 done/total` + `AtomicBool cancel`
  (`crates/core/src/progress.rs`);
- `Session::progress: Option<Arc<progress::Progress>>` (`engine.rs:231`); the precedent for background work with
  progress is `Session::read_scan_ahead` (`engine.rs:586-598`);
- undo history — `Vec<(Step, Arc<Model>)>` (`engine.rs:194`), a step is `transaction` (`engine.rs:1668-1701`);
- `Session::adopt`/`adopt_shared` replace the model **and clear the history** (`engine.rs:567-579`) — not enough for
  this task.

## 3. Part A. One profile with no wall-clock limit

### A1. Budget

In `runtime.rs`, keep one budget:

```rust
pub const DEFAULT_FUEL: u64 = 500_000_000;
pub const DEFAULT_COMMANDS: usize = 5_000;

impl Limits {
    pub const DEFAULT: Limits = Limits { fuel: DEFAULT_FUEL, commands: DEFAULT_COMMANDS, profile: "default" };
}
```

- **Remove the `wall` field from `Limits`** and both time checks: after a call (`runtime.rs:312-313`) and in
  `execute` (`:495-501`). The `WALL`/`DEFAULT_WALL` constant is removed.
- Fuel and the command counter stay. Fuel is not spent while a host command runs, so a long command inside a batch
  does not hit 30 s and does not roll the call back. `commands` counts per call, not across the whole script.
- Remove `STANDARD`, `EXTENDED`, `Limits::named`. Every place that used `STANDARD` moves to `DEFAULT`.
- The profile name in errors is `default`: `all fuel consumed by WebAssembly (default profile: 500 M fuel)`,
  `the call may run 5000 commands, and it has (default profile)`. Messages about `took more than … s` are gone.
- `host_info().limits` stays: `{"profile":"default","fuel":500000000,"commands":5000}`; the `seconds` field is
  removed (the plugin does not read it).
- The wasmi mechanics do not change: `consume_fuel(true)` + `set_fuel` stay. Fuel is the only mechanism that really
  interrupts guest code.
- `30 seconds` stops being a limit: it is only a **batch-size target** for the panel (show "the batch is taking longer
  than the target" and suggest splitting it finer), not a refusal condition.

### A2. Remove profiles from the state model

`crates/plugin/src/lib.rs`:

- remove `LimitProfile`, `LIMITS_ENV`, `limits()`/`name()`/`named()`;
- remove `PluginSettings.limits`, `limit_profile`, `set_limit_profile`;
- every call that passed `limits` passes `runtime::Limits::DEFAULT`;
- reading `state.json`: the old `"limits"` field is **ignored** (it may stay in the structure as unknown and is not
  written back; no migration is needed). Remove the filter line (`:1226`).

### A3. UI

`crates/ui-egui/src/plugins.rs`:

- remove the Standard/Extended radio and the warning "Extended lets a plugin use more CPU…" (`:1047-1064`);
- remove `profile` from `PluginView`/`ViewFacts` and everything that shows it;
- nothing about limits remains in Manage > Plugins.

### A4. Documentation

Update `docs/areas/plugins.md` and `crates/plugin/CLAUDE.md` (rewrite "The default budget is not weakened" for the one
budget and the batch hang guard). The root `CLAUDE.md` — only if it mentions profiles. The plugin's documentation
(`README.md`, `docs/install-local.md`) is in SPEC-078.2.

### A5. Tests

Do not run tests without a request, but bring the code into agreement:

- `crates/plugin/tests/plugins.rs:71,85` — the hang tests. **They must not** run on 500 M fuel: each would take
  seconds. Inside the test call `invoke_call` with its own small `Limits` (for example 50,000 fuel, 10 commands)
  through the same public path; the test itself must stay fast.
- `crates/plugin/tests/plugins.rs:566` — replace the expectation of `500_000_000` and `profile` with `default`.
- remove the tests in `crates/plugin/src/lib.rs` `:1277-1303` (profiles and `state.json`);
- remove tests that expected a wall-clock refusal (`took more than … s`), if any exist;
- run `grep -rn "LimitProfile\|EXTENDED\|STANDARD\|BIMCRAFT_PLUGIN_LIMITS"` across the repository and clean everything
  up.

### A6. Long host commands

- Any command a plugin calls through `execute` runs without a time limit: `open`, `import`, `export`, `save`, `ifc`,
  `publish`, point clouds and the like. Time spent there spends no fuel and is not checked.
- One command may run for minutes or hours; the call (batch) finishes when the command returns and is committed as
  usual.
- Cancellation during such a command works only if the command itself checks `Session::progress` (import, point
  clouds, export through the context, reads under the memory budget). Commands that do not are not interrupted —
  this is documented; a plugin is not given the power to "kill" a command.
- A command's error rolls back only the current batch; files already written stay (core behaviour, do not change).

### A7. Batch hang guard: 30 minutes

Separately from the fuel and command budget, a batch (one call) has an **emergency 30-minute limit**. It is not for
normal work; it keeps a hung script from holding the worker and the model forever:

- `runtime::MAX_BATCH = 30 min`; checked before every host function, after every command and after the call returns;
- a batch past the limit ends with the error
  `the batch took more than 30 min and was stopped before/after a command` (for a pure loop — the ordinary fuel
  exhaustion);
- the panel shows the error and the last step/command from the trace (`it stopped at …`); the current batch rolls
  back, earlier committed batches stay;
- the Cancel button sets the reason `cancelled`; a timeout differs from it in the text;
- `host_info().limits.batch_seconds` reports 1800;
- a long command that does not check `Session::progress` is not interrupted instantly: the host learns about the
  overrun when it returns and then rolls the current batch back. This limitation is recorded in the documentation.

## 4. Part B. A progress bar independent of batches

### B1. Semantics

- Progress is **separate state**, not part of the plugin's answer. It lives in the panel and in a shared
  `Arc<Progress>` for the whole call; the panel reads it every frame.
- The script sends **absolute** `done` and `total` values. The panel draws `done/total`. It does not compute progress
  from the batch number, the call count or time.
- Batches do not affect the bar: the end of a call does not reset `done/total`; the next batch continues from the same
  value. The bar resets only at the start of a new run (the Run button) and is hidden when the run ends.
- "The last value wins": events are not a queue; the panel shows the current value.
- If the script does not report progress, the bar shows an indeterminate state: "Running…" and elapsed time.

### B2. Progress channel (no ABI change)

The ABI stays 3. Progress is carried by a **service log line**:

```
@progress <done>/<total>[ <stage>]
```

- `done`, `total` are `u64`, `0 <= done <= total`, `total > 0`;
- `stage` is optional text up to 80 characters, with no control characters or newlines;
- the prefix is case-sensitive, exactly `@progress ` (with a space).

Rules:

- the host parses the line in the host function `log` (`runtime.rs`, `host_log`): a valid line updates `Progress` and
  **does not** reach the plugin log or the trace; an invalid one is an ordinary log line;
- `progress` is not a command and does not spend the `commands` budget;
- `check_script` does not run such lines (compilation); its behaviour is unchanged.

How the plugin keeps a service line out of the report is in SPEC-078.2.

Alternative (not in this specification): a new host function `progress(done,total,stage)` with the ABI raised to 4.
Rejected so as not to break delivery: the channel accepts ABI 1–3, and an ABI change requires reinstalling the plugin
by hand.

### B3. Host: progress and cancellation in a call

`crates/plugin/src/runtime.rs`:

- add `progress: Option<Arc<bimcraft_core::progress::Progress>>` to `Call` and `HostState`;
- `host_log` parses `@progress`;
- `host_execute`, `host_log`, `host_info` (and `host_scripts_*`) check `progress.cancelled()` before doing work and
  return `Err(progress::CANCELLED)` — the stopping point for the script;
- cancellation **does not** interrupt a purely computational loop: `wasmi 2.0.0` has no epoch interruption, so only
  fuel exhaustion stops such a loop (500 M instructions — tens of seconds). Record this in the documentation.

### B4. Core: accept a background call's result as one undo step

A session method is needed (name at the executor's choice) with this behaviour:

- input: the worker session (`Session`) in which the call has already run in one `transaction`;
- if the project was replaced in it (`new`/`open`, the `resets` counter changed) — the model, path, phase/option and
  history are taken as after the replacement (as in `transaction`), **without** an extra step;
- otherwise, if the model changed (`!Arc::ptr_eq`): exactly **one** step is added to the receiving session's history
  with `before = Arc<Model>` of the receiving session, `after = ` the worker's model, `redo` is cleared,
  `before.derived.forget()` is called; numbering and `by` are as for an ordinary step;
- if the model did not change — the history does not change;
- the receiving session's `saved` and `verified` agree with the result (if the worker saved a file, the receiving
  session must not consider the model unsaved);
- there is a test: a successful step is taken back by one Undo and repeated by one Redo; a failed/cancelled call does
  not touch the history.

Implement this as a `bimcraft-core` method (not in the UI), because history rules are core rules.

### B5. UI: background launch from the panel

`crates/ui-egui/src/plugin_panels.rs` (and `ui-egui/src/lib.rs` when needed):

1. Panel buttons (a row's Run, buttons with a `function`) start a worker instead of the synchronous `self.run(...)`:
   - captured on the UI thread: `Arc<Model>`, path, phase/option, permissions (`files`, `update`), plugin settings,
     `ScriptsAccess`, `Arc<Plugins>`/`Runtime`, the command `id`, the parameters;
   - worker: `Session::new()` + `reset_shared(model, path)`, `session.progress = Some(Arc<Progress>)`, the plugin
     call wrapped in `Session::transaction`, as the command registration does; send the result and the session back
     through `std::sync::mpsc`.
2. Every frame while there is no answer:
   - `try_recv`; when the channel is empty — `ProgressBar::new(fraction)` when `total > 0`, else "Running…" + elapsed;
   - the `stage` caption, when present;
   - the **Cancel** button calls `progress.cancel()`; after cancellation the call ends at the nearest host call;
   - `ctx.request_repaint_after(Duration::from_millis(100))`, so the window stays alive;
   - the panel's buttons and changing commands are disabled; camera navigation and panning stay allowed.
3. On completion:
   - success — accept the result with the B4 method, fill the panel as now (`finish_panel_call`), open the report;
   - error or cancellation — apply nothing, show the error/"Cancelled";
   - hide the bar; do not reuse `Progress` between calls.
4. One call at a time per panel. Closing the panel during a call — `cancel()` and discard the result. Exiting the
   app — `cancel()`, do not wait for the thread, do not apply the result.
5. These stay synchronous: `panel_catalog` (list refresh), the update functions (`update_check`/`update_apply`, they
   need network access), calls from the CLI/MCP. They get the same budget: 500 M fuel and 5000 commands, with no
   wall-clock limit.

## 5. Part C. Batches as the main mode: hours of work without rollbacks

### C1. Semantics

- **One call = one batch = one transaction.** A batch runs in `Session::transaction` and on success is committed as
  its own undo step. This is already the plugin call's behaviour; do not change it.
- **An error or cancellation does not roll back earlier batches.** Only the current one rolls back; everything
  committed before stays in the model and the history.
- **The script decides where a batch boundary is.** It processes a portion, returns the next portion's cursor and ends
  the call. The next call receives the cursor and continues.
- **A long command inside a batch does not roll it back.** Fuel is not spent on the command and there is no wall-clock
  limit (A6); the transaction commits after the command returns.
- **The bar and batches are independent** (part B): `done/total` are absolute and survive batch boundaries.

### C2. Cursor protocol (no ABI change)

A script's answer may carry the next step:

```json
{"report": {...}, "next": {"row": "07", "cursor": 1234}}
```

- The panel keeps `next` **outside** the report and outside `state.json` (panel state in the window's memory).
- The next call uses the same `row` and form fields plus the keys from `next` (for example `cursor`).
- The script decides what the cursor means (an element number, an offset, the id of the last processed one). The host
  does not interpret it.
- If there is no `next`, the work is done. If there is, the panel in "Run all" mode starts the next batch.
- How the plugin combines the form values and `next` is in SPEC-078.2.

### C3. Automatic batch run

- There is no separate **Run all batches** mode: when an answer carries `next`, the panel starts the next batch itself,
  one batch per frame (not in a loop inside a frame), so the window redraws and progress/cancel work.
- The user can stop it: Cancel sets the flag; between batches the panel sees it and does not start the next one.
- Stop on error: a batch fails — the automatic run turns off, the error is shown, committed batches stay.
- Counter: "batch 37, 1234 / 10000" in the caption; the bar's fraction comes only from `@progress`, the batch counter
  does not replace it.
- A batch running longer than 30 minutes is stopped by the A7 guard: the error names the reason and the last step; the
  automatic run turns off, earlier batches stay.

### C4. Memory, report and limits on long work

- Every batch is a new wasm instance, so the 64 MiB memory **resets on every batch**. This is what makes hours of work
  possible: nothing accumulates in the guest for the whole run.
- The 16 MiB reply is per batch, not for the whole run.
- The host collects the report for the whole run: the batches' texts are appended to the panel state (or to a file, if
  we decide so), not glued into one answer.
- 500 M fuel and 5000 commands are per batch. A script that fits a batch within these numbers may run any number of
  batches.

### C5. Undo on long work: one step, invisible per batch in the list

The window has **Undo History** (the arrow beside Undo) and every step gets a list entry. Therefore, by default,
batches **must not** appear there one by one:

- all batches of one run are committed with **the same** step name, for example
  `BIMCraft Scripts: Run Script (all batches)`;
- after every batch the host calls `Session::merge_steps(label, label)`: the top run of steps with that name collapses
  into one that goes back to the model before the first batch. Undo History always has one entry for the whole run;
- the step name **does not change** from batch to batch (otherwise `merge_steps` stops merging); progress is shown in
  the panel, not in the step name;
- `UNDO_LIMIT = 200` is not a problem in this mode: there is always one step. In "one step per batch" mode older
  steps fall out.

Consequences to write in the documentation:

- Undo after long work rolls back **all** the work in one step (the model changes at once). Redo brings it back the
  same way.
- If the user needs partial undo, that is a separate **One step per batch** mode: then every batch is its own Undo
  History entry, and on hundreds of batches older entries fall out by `UNDO_LIMIT`. It is off by default.
- Hiding steps from the list while keeping them in the undo chain is not allowed: Ctrl+Z would silently walk through
  invisible steps. Therefore either one visible step per run, or honestly visible steps per batch.

### C6. Limitations (honestly)

- One long host call inside a batch is not cancelled if the command does not check `Session::progress`; the Cancel
  button takes effect at the next host call or at the next batch. The 30-minute guard fires after such a command
  returns (A7).
- Crash-resume between application runs is not done in this specification: the cursor lives in the window's memory. If
  it must survive a restart — a separate task (the host writing the cursor to a file).
- Batches do not speed work up; they only let it last, commit in parts and not block the window.

## 6. What NOT to do

- Do not change the ABI, do not add host imports, do not touch the manifest's `abi`.
- Do not remove the memory (64 MiB), reply (16 MiB) or log-line (4096) limits — they protect the application from
  crashing, they are not a time budget.
- Do not leave a wall-clock limit: it is what rolled back batches with long commands. Fuel and `commands` stay.
- Do not run batches in a loop inside one frame — only one per frame, otherwise the window freezes again.
- Do not tie progress to the plugin's answer (`report`/`text` stay as they are).
- Do not try to "push" a frame from a host function: egui draws only between frames.

## 7. Order of work

1. Part A (profile, removing the wall-clock limit) — standalone.
2. B4 (core method) + test.
3. B3/B2 (progress and cancellation in the host) + tests for the marker and cancellation.
4. B5 (UI: worker, bar, Cancel).
5. Part C (cursor `next`, automatic run, the row's first action, report collection, undo per batches).
6. Host documentation: `docs/areas/plugins.md` — the one budget, background calls, progress, batches, the 30-minute
   guard, cancellation and crash-resume limitations.

## 8. Acceptance criteria

1. Manage > Plugins has no profile switch; `state.json` does not write the `limits` field; an old `state.json` with
   `"limits": {"bimcraft-scripts": "extended"}` loads without errors and ignores the value.
2. Every plugin call gets 500 M fuel and 5000 commands; there is no wall-clock limit except the 30-minute emergency
   batch guard; errors name the `default` profile.
3. The Scripts panel: pressing Run does not block the window — frames keep coming, "Running…" and the time are
   visible; on completion the report opens.
4. A script printing `@progress i/N` moves the bar during the run; `@progress` lines do not reach the report.
5. The bar is independent of batches: two calls in a row, the first ending at `30/100`, the second starting at
   `31/100` — the bar continues from 31%, not from zero. With no batches at all (one call) the bar works the same.
6. Cancel stops a script that calls `execute`/`log`/`info`; the current batch rolls back, earlier committed batches
   stay; the bar hides.
7. Undo History: after any number of batches — **one** entry per run, not one per batch. Undo rolls the whole work back
   in one step; Redo brings it back the same way. A cancelled or failed batch adds no step; earlier batches do not
   roll back.
8. A batch with one long command (for example `export`/`save` on a big project, longer than 30 s) **finishes
   successfully** and is committed, not rejected by a clock.
9. Automatic run: a script of 100 batches by `next` goes to the end without manual presses; the window answers; the
   caption shows the batch number, the bar shows `done/total`.
10. Hours of work are modelled by a test: hundreds of batches in a row, guest memory resets on each, the report is
    collected by the host, the history does not lose what was committed (older steps may fall out by `UNDO_LIMIT` —
    that is allowed).
11. A hung batch is stopped after 30 minutes with an error and the last step; the current batch rolls back, earlier
    ones stay; Cancel and a timeout differ in the text.
12. `cargo check` (and `cargo clippy` without `--all-targets`) pass in the host. Tests and `cargo build` only on a
    direct user request. The plugin is in SPEC-078.2.

## 9. Known limitations (to record in the documentation)

- Cancellation works only at host calls and between batches; a pure loop is stopped by fuel exhaustion, and a long
  host command without a `Session::progress` check is not interrupted at all.
- The 64 MiB memory and 16 MiB reply are per batch; long work lives because every batch is a new instance.
- While a batch runs, model editing is blocked (the model is in the worker session); viewing and the camera remain
  available.
- Progress between batches is kept only if the script sends absolute `done/total`; with relative numbers the bar will
  jump — a script error, not the panel's.
- The batch cursor lives in the window's memory: restarting the application does not continue interrupted work (a
  separate task).
- One undo step per run: Undo rolls all work back at once. "One step per batch" is a separate mode, off by default;
  in it, on hundreds of batches, older steps fall out by `UNDO_LIMIT` (200).

## 10. Host changes as implemented (code check)

Commit `469656a` on PR #802. This is what was actually done, including deviations from the original text.

### 10.1. Budget and `state.json`

- `crates/plugin/src/runtime.rs`: `DEFAULT_FUEL = 500_000_000`, `DEFAULT_COMMANDS = 5_000`,
  `Limits::DEFAULT { fuel, commands, profile: "default" }`. `FUEL`, `MAX_COMMANDS`, `WALL`, `Limits::STANDARD`,
  `Limits::EXTENDED` and `Limits::named` are gone; there is no wall-clock check.
- `host_info().limits` returns `{"profile":"default","fuel":500000000,"commands":5000,"batch_seconds":1800}`.
- `crates/plugin/src/lib.rs`: `LimitProfile`, `LIMITS_ENV`, `limit_profile` and `set_limit_profile` are gone; command
  registration passes `runtime::Limits::DEFAULT`. The old `"limits"` field in `state.json` is read as `Option<Value>`
  (`_limits`) and **is not written back**; an old file loads without an error and ignores the value.
- `crates/ui-egui/src/plugins.rs`: the profile switch, `profile` in `PluginView`/`ViewFacts` and the Extended warning
  are removed.

### 10.2. Batch hang guard

- `runtime::MAX_BATCH = 30 min`; `HostState.started`; checks in `host_execute` (before and after a command),
  `host_log`, `host_info`, `host_settings`, `host_scripts_list`, `host_scripts_read`, and after the call returns.
- Error: `the batch took more than 30 min and was stopped before/after a command`; the usual `it stopped at …` names
  the last command. The current batch rolls back, earlier ones stay. A user's Cancel has the reason `cancelled`; a
  timeout has its own text.
- The UI worker also calls `cancel_with` at the 30th minute; if a command does not check `Session::progress`, the host
  notices the overrun after it returns and rolls back only the current batch.

### 10.3. Progress and cancellation

- `crates/core/src/progress.rs`: `reported(done,total,stage)`, `counts()`, `label()`, `cancel_with(why)`, `why()`;
  `check()` returns the reason. `stage`/`done`/`total` stay for core commands.
- `crates/plugin/src/runtime.rs`: `Call.progress` and `HostState.progress`; `host_log` parses
  `@progress <done>/<total>[ <stage>]` (up to 80 characters, no control characters), updates `Progress` and keeps the
  line out of the log/trace; an invalid line is ordinary. `progress_line` has a unit test.
- `Plugins::register` passes `session.progress` into `Call`; `host_execute`/`host_log`/`host_info`/`host_settings`/
  `host_scripts_*` check cancellation and return the reason.
- Cancellation does not interrupt a pure computational loop: only fuel (500 M) stops it.

### 10.4. Core: accepting a background result

- `Session::accept_background(worker, label)` (`crates/core/src/engine.rs`): a replaced project (`resets > 0`) is
  taken whole with no new step; otherwise a changed model adds exactly one step with `before = self.model`,
  `after = worker.model`, `redo` cleared, `before.derived.forget()` called; `saved`/`verified`/`path` and
  phase/option follow the worker. An unchanged model leaves the history alone.
- Test `a_background_batch_is_one_undo_step_and_a_redo_brings_it_back`: one Undo/Redo; an empty batch adds no step.

### 10.5. UI: worker, bar, batches

- `crates/ui-egui/src/plugin_panels.rs`: `PanelJob` and `spawn_job`; the call runs on a `plugin-call` thread:
  `Session::new()` + `reset_shared`, `progress`, `plugins.register`, `session.execute`; the answer and the session come
  back through `mpsc`. One job at a time.
- `start_panel_call`, `run_panel_action` and `run_panel_row` start the worker; `poll_plugin_job` reads the answer every
  frame, accepts it through `accept_background`, merges the steps with `merge_steps`, and renames the final one to
  `<step> (all batches)`.
- The panel shows a `ProgressBar` from `done/total`, the stage, elapsed time, the batch number and `Cancel`. There is
  no separate Run all checkbox: when an answer carries `next`, the next batch starts by itself, one batch per frame;
  `next` keys are added to the next batch's parameters.
- The first action of a list row (`actions[0]`, Run for Scripts) is drawn **on the row itself, at the right**, not
  hidden under the disclosure; the others (`actions[1..]`, Check in debug) open with the row under the fields. A field
  that cannot be read opens the row with the error. The answer schema does not change.
- Batch reports are collected in `PanelJob.report` (Markdown if at least one was Markdown) and opened once at the
  end; intermediate report windows do not open.
- `panel_catalog` (on_open/Refresh) stays synchronous; action and row buttons are background.
- `Plugin`/`Plugins` derive `Clone`, so the worker can register commands from a snapshot of the plugins.

### 10.6. Tests and checks

- Limit tests updated (`small_limits` for hangs, `DEFAULT` in `info`, profile tests removed), plus
  `a_progress_line_is_read_and_held_to_its_numbers` and the `accept_background` test.
- `cargo check --workspace --tests`, `cargo fmt`, `cargo clippy -p bimcraft-plugin -p bimcraft-plugin-sdk
  -p bimcraft-core -- -D warnings` pass. `cargo clippy -p bimcraft-ui-egui` reports only the two pre-existing warnings
  in `crates/ui-egui/src/editor/modify.rs`.
- Tests and `cargo build` were not run, per the task rules; CI — PR #802.
- The plugin part (`budget()`/`@progress`/README/0.9.0) is in SPEC-078.2; the host does not contain it.
