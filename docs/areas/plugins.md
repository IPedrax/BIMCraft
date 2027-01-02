# BIMCraft plugins: folder, manifest, host ABI 1–5, panels, search/lists, settings and the SDK

A plugin is a third-party extension that runs in a WebAssembly sandbox and reaches the application only through
commands (`Session::execute`). The core knows nothing about WASM: the session has a dynamic registry of external
commands (`engine::ExternalCommand`, `Session::register`), and everything else — reading the folder, checking the
manifest, the interpreter and the limits — lives in a separate crate, `crates/plugin` (`bimcraft-plugin`). The guest
SDK is `crates/plugin-sdk` (`bimcraft-plugin-sdk`).

## Where plugins live

- `BIMCRAFT_PLUGINS` — the plugins folder. An empty value turns plugins off entirely.
- Otherwise, a `plugins` subfolder beside `favorites.json` in the user's configuration folder:
  Linux `$XDG_CONFIG_HOME/bimcraft/plugins` or `~/.config/bimcraft/plugins`, Windows
  `%APPDATA%\BIMCraft\plugins`, macOS `~/Library/Application Support/BIMCraft/plugins`.
- A missing folder is normal: there are no plugins and the application behaves as before.
- A plugin is a folder with `plugin.json` and a module (by default `plugin.wasm`), or a single `*.json` manifest at
  the root of the plugins folder; the module path in it is relative to the manifest's folder.
- One broken plugin doesn't stop the others: it is skipped and the reason goes to the log and to Manage > Plugins.
  Disabled plugins and the permissions granted to them are kept in `state.json` in the plugins folder (`disabled`
  and `permissions`); their commands are not registered and their ribbon tab goes away on the next read of the
  folder. The older `disabled.json` (`{"disabled": [...]}`) is still read when there is no `state.json` yet; the
  first write creates `state.json`, and the old name is not deleted.

## Manifest

The file is read strictly (`deny_unknown_fields`): an extra key, an unknown permission, another ABI version or a bad
name is a load failure that says what is wrong. The manifest may be up to 1 MB, the module up to 16 MB, and a plugin
may have up to 256 functions.

```json
{
  "id": "rooms",
  "version": "0.1.0",
  "name": "Rooms",
  "description": "What the plugin is, for a person.",
  "abi": 1,
  "module": "rooms.wasm",
  "author": "BIMCraft",
  "license": "MIT OR Apache-2.0",
  "link": "https://example.org/rooms",
  "permissions": [],
  "functions": [
    {
      "id": "summary",
      "label": "Area Summary",
      "description": "What the function does, for agents.",
      "params": {"type": "object", "properties": {}},
      "tab": "Areas",
      "panel": "Rooms",
      "order": 1
    }
  ]
}
```

- `id` — up to 64 characters of lowercase ASCII letters, digits, `-`, `_`, `.`; `version` — ASCII letters, digits,
  `.`, `+`, `-`, `_`.
- `abi` — `1`, `2`, `3`, `4` or `5`. An ABI 1 plugin runs without rebuilding; ABI 2 may declare panels (`panels`); ABI 3
  adds `search`, `list`, `icon`, `settings` and reading the scripts folder. ABI 4 leaves `functions`, `panels`,
  `settings`, `icon` and the metadata to the plugin's `describe()` answer; its `plugin.json` may carry only `id`,
  `version`, `name`, `abi`, `module`, `permissions` and `update`. ABI 5 adds the `net` permission and block, the
  plugin's storage and its installation's id (see "ABI 5" below); its `plugin.json` also carries `net`. Any other
  version is refused with a message naming the ABIs this build knows. An ABI 1 plugin with `panels` is refused: "a
  plugin of ABI 1 can't declare panels"; ABI 3 fields on an ABI 1/2 plugin are refused, an ABI 4 manifest with a
  described key in `plugin.json` says to move it to `describe`, and a manifest of ABI 1–4 that names `net` is refused by
  its version.
- `module` — a relative path inside the plugin's folder, without `..` or absolute paths.
- `permissions` — `files`, `update` and, for ABI 5, `net` (see below). An unknown permission is refused. This is a
  **request**, not a right: the user grants it in Manage > Plugins. A plugin's storage is not a permission: every ABI 5
  plugin has one.
- `functions[].params` — the JSON schema of the parameters, like a command's parameter documentation; its text goes
  into the agent catalog, and the window draws a form from it (see "Parameter form").
- `functions[].ui` — `ribbon`, `panel` or `both` (the default): a ribbon button, only in the plugin's panel, or
  both. The panel's service functions (`on_open`, `refresh`) need no ribbon.
- `tab`, `panel`, `label`, `order` — the ribbon declaration: the tab belongs to the plugin and the application draws
  it. Without `tab` a function goes into the common "Plugins" section; without `panel`, into the panel named after
  the plugin. A plugin's labels are its data and are not translated.
- A plugin's ribbon panels appear in Edit Tools and in the preset editor's "Panels" section alongside the built-in
  ones; a panel's key is `tab:plugin:<tab name>/<panel>`. A panel's check box (in Edit Tools) and its entries in
  presets remain when the plugin is turned off or removed: turn it back on and the state returns. An empty set of
  panels for a plugin that declares none is normal.
- A plugin's command in the session is named `plugin:<plugin id>:<function id>`, for example
  `plugin:rooms:summary`. A static command with the same id or alias is not overridden: the plugin registration is
  rejected.

## Host ABI versions 1–6

A module is ordinary WASM with linear memory and required exports:

| Export | Signature | Purpose |
|---|---|---|
| `memory` | memory | input JSON and answers |
| `bimcraft_alloc` | `(i32 len) -> i32 ptr` | a block of exactly `len` bytes for the host |
| `bimcraft_free` | `(i32 ptr, i32 len)` | optional: give the block back |
| `bimcraft_run` | `(i32 name_ptr, i32 name_len, i32 params_ptr, i32 params_len) -> i64` | call a function |

The `bimcraft_run` answer is packed: the high 32 bits are a pointer and the low 32 are the length of the JSON answer.

The host provides seventeen functions; anything else is refused when the module is loaded (imports of WASI, files, time
or random numbers fail with "the module imports ..."). A module of ABI 1 or 2 may import the first five, one of ABI 3 or
4 the first eight, and one of ABI 5 all thirteen:

| Import | Signature | Purpose |
|---|---|---|
| `bimcraft.execute` | `(i32 ptr, i32 len) -> i64` | run a command |
| `bimcraft.log` | `(i32 level, i32 ptr, i32 len)` | the log: 0 info, 1 warning, 2 error |
| `bimcraft.info` | `() -> i64` | host information and the call's budget |
| `bimcraft.update_check` | `() -> i64` | check the update feed (needs the `update` permission) |
| `bimcraft.update_apply` | `() -> i64` | install the version found (needs the `update` permission) |
| `bimcraft.settings` | `() -> i64` | the values of the plugin's Settings window (ABI 3) |
| `bimcraft.scripts_list` | `() -> i64` | the files of the chosen scripts folder (ABI 3, the `files` permission) |
| `bimcraft.scripts_read` | `(i32 ptr, i32 len) -> i64` | the text of one file in the scripts folder (ABI 3, the `files` permission) |
| `bimcraft.http` | `(i32 ptr, i32 len) -> i64` | an HTTPS request to a host the manifest declares (ABI 5, the `net` permission) |
| `bimcraft.storage_get` | `(i32 key_ptr, i32 key_len) -> i64` | a value of the plugin's own storage (ABI 5) |
| `bimcraft.storage_set` | `(i32 k_ptr, i32 k_len, i32 v_ptr, i32 v_len) -> i64` | writes one, within its quota (ABI 5) |
| `bimcraft.storage_remove` | `(i32 key_ptr, i32 key_len) -> i64` | takes one out (ABI 5) |
| `bimcraft.instance_id` | `() -> i64` | the installation's stable id (ABI 5) |

`execute` takes `{"command": "level", "params": {...}}` and returns the envelope
`{"ok": true, "result": ...}` or `{"ok": false, "error": "..."}`. The command runs through the same
`Session::execute`: rollback on error, a whole-model check and a refusal on panic come for free. A plugin may call
BIMCraft commands, but not the commands of other plugins.

`info` returns `{"app":"bimcraft","version":"…","abi":5,"units":"mm","project":"…",
"selection":[100123,100124],"selection_guids":["6f5e7e2a-1d3b-4c0a-9a55-0f3e5d7c8b91","a1b2c3d4-e5f6-4789-8abc-def012345678"],
"markdown_reports":true,"plugin_dialogs":true,"dialog_links":true,"dialog_tones":true,"progress_batches":true,
"elements_options":{"count_only":true,"only":true,"categories":true},"box_hits":true,"room_dimension_plan":true,
"door_dimension_plan":true,"building_dimension_plan":true,"building_dimension_axes":true,"luxcore_render":true,
"host_id":"64f1c0de9a7b4e2d8c3f5a6b7d8e9f00","host_binding":true,"trusted_clock":true,"plugin_failures":true,
"limits":{"profile":"default","fuel":500000000,"commands":5000,"batch_seconds":1800},
"now":{"unix":1765454531,"text":"2026-12-11 14:02:11","monotonic_ms":184500}}`. The `limits` field is an
extension that does not change the ABI: older plugins ignore it, and an ABI 3, 4 or 5 plugin sets its `steps`/`commands`
from it. `markdown_reports` is also an extension: when it is present, a function may answer with a report
`{"report": {"text": "...", "format": "markdown"}}` and the window shows it formatted. An older host without that
field understands only a string `report`, so a plugin may keep plain text for it. `plugin_dialogs` is another
extension: when it is `true`, a function may answer with a `dialog` modal list (see "Dialog answers" below).
`dialog_links` and `dialog_tones` are set with it when the host draws the dialog's checked link button and its tone
accent; an older host leaves them out, so a plugin checks each and sends `link`/`tone` only when the flag is present. A plugin
checks it and keeps its panel list fallback on an older host that leaves the field out. `progress_batches` is an
extension for the `@batch <n>` service line (see "Background calls, progress and batches" below): a script checks it
and prints `@batch` only when the host shows it. `selection` and
`selection_guids` are the window's selection when the plugin call started: element ids and their GUIDs in the same
order, with duplicates removed (keeping the first), and an element missing from the model left out of both arrays.
They are `[]` without a selection, without a session (`describe`, CLI, MCP) and on an older host that leaves the keys
out; a plugin reads `host_info().get("selection", [])` and keeps its manual/view fallback when the key is absent.
The `selection` list can be passed to commands that take `[id | GUID, …]`, such as `component_boundary`:
`selection = host_info().get("selection", []); execute("component_boundary", {"selection": selection})` (Rust:
`host_info()?.get("selection").cloned().unwrap_or_default()`). `selection_guids` is the stable form to keep across
saves. The snapshot is fixed for the whole call, including every `next` batch of one panel run, even if the user
changes the selection meanwhile; a new call takes the then-current selection. The panel `selection` widget and a form
field with `x-bimcraft: {"kind": "selection"}` stay read-only displays and are still not sent in `params`: plugins get
the selection from `host_info()`. `now` is a further extension: the guest has no clock, so a plugin that times its
run reads the host's trusted clock here: `unix` is the effective time in seconds since 1970 (integer, never
decreasing), `text` is the same moment in local time as the tables write it, and `monotonic_ms` is the process's
monotonic milliseconds (also never decreasing, independent of the system clock). Translating the system clock back
does not reduce `unix`; translating it forward makes the time follow forward, and a restart continues from the saved
high-water mark. `elements_options` names the optional `elements` parameters this host accepts — `count_only`, `only` and `categories` —
and `box_hits`, `room_dimension_plan`, `door_dimension_plan` and `building_dimension_plan` are `true` when it runs those
native query commands (see "Compact queries, box hits and room dimension plans", "Door position dimensions" and "Building
dimensions" below). `building_dimension_axes` is `true` when the host accepts `axes` in `building_dimension_plan` (the
`axes` chain group and `grids_skipped`) and replans automatic building chains when grids change. `host_id` is the
installation's stable 32-hex id (see "ABI 5" below), `host_binding` is `true` when it is stable between restarts
(saved in `host.json` or derived from the system's installation id), `trusted_clock` is `true` when the clock's
high-water mark can be kept in `clock.json`, and `plugin_failures` is `true` when the host records sandbox failures
under the reserved `host.errors` storage key. `luxcore_render` is `true` when the host runs the LuxCoreRender
commands (`luxcore_render_info`, `luxcore_materials`, `luxcore_render`, `luxcore_render_status` and
`luxcore_render_cancel`, see "LuxCoreRender: hybrid render commands" below); a plugin checks it before calling them, and an older host leaves it
out. `material_preview` is `true` when the host offers the fast in-memory `luxcore_material_preview` swatch. They are
extensions of ABI 5 with no new imports; an older host leaves them out, so a plugin checks each and keeps its earlier calls.

A handler error in the SDK arrives as `{"bimcraftError": "..."}`: the host turns it into a call error, and the
transaction rolls back everything that changed.

## Sandbox and limits

| What | Value |
|---|---|
| Guest memory | 64 MB (growing past it is a call error) |
| Tables in the guest | 16,384 across all tables together (`table.grow` past it is a call error) |
| Tables, instances, memories | 4, 8 and 1 per module instance |
| Fuel per call (batch) | 500,000,000 |
| Batch emergency limit | 30 minutes (a hang guard, not a work limit) |
| Commands per call (batch) | 5000 |
| Answer size | 16 MB (the same as the bridge's line) |
| Module | 16 MB |
| Manifest | 1 MB |

### One budget and the batch guard

Every plugin has the same budget: **500 million wasmi fuel and 5000 commands per call**. There is no profile
switch, and the `limits` setting is no longer written to `state.json`; an old file with it is read and the value is
ignored. `host_info().limits` returns
`{"profile":"default","fuel":500000000,"commands":5000,"batch_seconds":1800}`; it also gives `fuel_used` and
`fuel_left` in raw instructions, so a script can report its own spend before it runs out. Fuel is the only mechanism that
really stops guest code; a host command spends no fuel and may take as long as it needs (import, export, save), so
there is no wall-clock limit on ordinary work.

A plugin's Settings window may declare a `fuel_budget` field (a whole number of millions of fuel, from 500 to 10000).
Saved in `state.json` for that plugin alone, it takes effect on its next call without restarting or re-registering
commands: `host_info().limits` then reports `fuel` = `fuel_budget * 1000000` and `profile: "settings"`, while
`commands` stays 5000 and the batch guard stays 30 minutes. `describe` always uses its own 50 M / 0 commands budget.
A value above 10000 is clamped to it with a warning in the log; text, negative, zero or fractional values are refused
by Settings with an English error that stays in the window. When a call runs out of fuel, the error, the log trail
and the ABI 5 failure journal report the fuel used and its share of the budget, the number of commands, the profile,
the last step and its cost, and — when the script reported `@progress <done>/<total>` — an approximate fuel estimate
to finish (`ceil(used * total / done)` M, approximate, based on reported progress).

Separately there is a **batch emergency guard of 30 minutes**. It does not limit normal work, but a hung batch
doesn't hold the worker and the model forever. The check runs before every host function, after every command and
after the call returns. The error names the reason and the last step:
`the batch took more than 30 min and was stopped before ` + the command. The current batch is rolled back; earlier
committed ones remain; the panel shows the error. The Cancel button sets the reason `cancelled` and takes effect on
the next host call. A long command that doesn't check `Session::progress` isn't interrupted at once: the host learns
about the overrun when it returns and then rolls the batch back (files already written remain — the core's rule).

Between clean calls of the same plugin version the host reuses the guest's wasmi `Store` (replacing all of its
call state — budget, fuel, permissions, selection, progress, trace and byte counts — before each call), so a guest
can cache decoded bytecode in its own memory across `@next` batches instead of paying the decode cost again. Any
trap, out-of-fuel, timeout, memory or reply failure drops the store, and a new plugin version gets a new `Store`.

A trap, running out of fuel, exceeding memory, bad JSON or an answer in the wrong shape is a call error and a log
line, not an application crash. The module runs without system functions: the guest has no files, network, clock or
random numbers, because the host doesn't export them.

### Background calls, progress and batches

The Scripts panel's buttons start a call **on a worker thread**: the window keeps drawing, the model is worked on by
the worker session, and the view and camera stay available. One call — one batch — one transaction; on success it is
accepted into the main session as **one** undo step. The batches of one run are merged into one Undo History entry
named like `BIMCraft Scripts: Run Script`; cancelling or failing the current batch doesn't roll back the earlier
ones.

A script reports progress with a service log line (the ABI doesn't change):

```
@progress <done>/<total>[ <stage>]
```

A valid line updates the `Arc<Progress>` and goes neither to the log nor to the plugin's report; an invalid one is an
ordinary line. The fraction comes only from `done/total` and is **not reset at batch boundaries**: if the first
batch ended at `30/100`, the second continues at 31%. "The last value wins". When a script reports no progress, the
panel shows "Running…" and the elapsed time. `next` in the answer (`{"next": {"cursor": …}}`) carries the cursor of
the next batch; the panel starts the next batch itself, one per frame. Cancel stops the automatic run.

A script working in portions inside one call can set the number shown in the progress row's `batch N` label with a
second service line:

```
@batch <n>
```

`<n>` is a positive whole number (`u64`), with surrounding spaces allowed and no text after it. A valid line updates
the run's `Progress` and goes neither to the plugin log nor to the report; an invalid one (`@batch`, `@batch 0`,
`@batch x`, `@batch 2 extra`) is an ordinary log line. A valid `@batch` in a call without progress (a synchronous
call outside a panel) is swallowed and changes nothing. `@batch` only changes the label under the ProgressBar: it
does not start a call, transaction, undo step or batch of `next`, and it spends no fuel. The host reports
`"progress_batches": true` in `bimcraft.info`; a script checks `host_info().get("progress_batches", false)` and
prints `@batch` only when it is true (an older host leaves the field out and the label stays the host batch):

```python
if host_info().get("progress_batches", False):
    log(f"@batch {batch_no}")
```

When a real `@next` batch starts, the previous `@batch` number is cleared and the label falls back to the host's
batch number until the new call prints `@batch` again. A run without `@next` keeps the last reported number; a run
without `@batch` keeps the host batch number as before.

Each batch is a new wasm instance, so the 64 MiB of memory and the 16 MiB answer are per batch, not for the whole
run; that is what lets a script work for hours. The cursor lives in the window's memory: restarting the application
does not continue the work. Reports: Markdown windows open when the run finishes; the merged report for all batches
is in the panel.

### Where exactly a call failed

wasmi has no stack trace, and a trap or running out of fuel doesn't say on which guest line it happened: the message
would just be "all fuel consumed by WebAssembly". So each call remembers the plugin's last steps — every command
with its parameters, every log line and `info` — together with the fuel left at that step:

- a **call error** (in the status line, in the CLI/MCP answer) gets a tail like
  `; it stopped at ` + the command in backticks, when the sandbox stopped the call (fuel, a trap, memory, real time)
  and not the plugin itself;
- the **log** gets a line like
  `the call ran 24 command(s) and used 19.9 of 20.0 M fuel; the last steps, and the fuel left when each ran: ` + the
  steps with their remaining fuel, comma-separated.

It shows where the fuel went. Parsing an answer costs about 0.7 thousand fuel per byte, so 20 million is about 25 KB
of answers per call: a full `inspect` of a house with its library (about 19 KB: types, families, materials, wire
types) uses almost the whole budget. That is why `inspect {"brief": true}` returns levels, counts, warnings, history
and the library's size (`library`) without its contents — a quarter of a kilobyte instead of nineteen — and that is
enough for a summary that doesn't need the types themselves. The rule is simple: a command that answers with a large
JSON limits the plugin more than the 16 MB answer limit suggests.

## Permissions

By default a plugin reads the model (read commands) and changes it through commands; it never touches the disk. The
`files` permission is granted **by the user** in Manage > Plugins and kept in the plugins folder's `state.json`
(`"permissions": {"<id>": ["files"]}`). The manifest only asks for it; without the request it cannot be granted, and
a plugin appearing in the folder grants nothing — nor does its first run.

For a plugin that asks, the window shows a "File access" row, the plugin's own description (why it needs files) and
"Allow file access" / "Revoke file access" buttons; the state of the permission is shown beside them ("Allowed" /
"Not allowed"). Revoking takes effect at once: the next calls of file commands are refused.

Which command touches the disk is said by a **core label**, not by a list in the plugin: every command in
`crates/core/src/commands.rs` has a `files` field — `Read`, `Write`, `None`, or `Conditional` for one that takes a
path only with some parameters (`render` with `path`, `family` with `path`/`save`, `material` with `texture.path`,
`favorite` with any action except `list`, `luxcore_render` always as `Write`). The decision on the parameters is made by
`engine::touches_files`. In the
agent catalog such commands gain a `"files": "read"|"write"|"conditional"` field, and the guard test
`a_command_that_takes_a_path_is_marked_as_touching_files` fails when a command gains a `path`, `save` or
`texture.path` parameter without the label.

Without the permission such a command is refused by the host **before** `Session::execute`, with a log line; the
check uses the real command id, so an alias (`WA`, `SV`…) doesn't bypass it. This also closes the commands that
previously slipped through: `schedule`, `export_crosscheck`, `export_fill_patterns`, `import_fill_patterns`,
`compare_crosscheck`. In version 2 the same permission grows to cover host functions for reading and writing data;
consent for particular folders will be granted by the user separately.

## Undo and the log

- One plugin function call is one transaction. A successful call that changed the model gives **one** history step
  labelled `<Plugin name>: <function label>`; a read gives none.
- An error in the middle of a call (a trap, a command error, `bimcraftError`) rolls back the model, the history, the
  phase and the session's path; no new steps remain.
- The log is shown in Manage > Plugins and printed to stderr of the CLI and the MCP server.

## Panel framing: `framing_system` and `framing_members`

The "Panel Framing" plugin (TZ-033.2) builds the framing itself and gives the core ready-made elements.
`framing_system` creates or changes a `FramingSystem` (a wall, floor, roof or path) and keeps the `rule` — a record of
what was asked for — but recomputes nothing. `framing_members` takes up to 5000 specifications per call, finds a
member by `key` in the system (or in a manual group of the same host), updates it while keeping its id and GUID, or
creates a new one; `prune: true` (only with `system`) removes the system's members whose keys are not in the list. The
whole call is one transaction and one undo step; an error in any specification rolls the package back.

```json
{"id": 1, "key": "stud/0", "role": "stud",
 "start": [100, 200, 0], "end": [100, 200, 2390],
 "width": 38, "depth": 89, "plies": 1,
 "width_axis": [0, 1, 0], "depth_axis": [1, 0, 0],
 "material": "Timber", "density": 500}
```

For example: `framing_system` {kind: "wall", host: <wall>, name: "Panel P-01", rule: {spacing: 406.4}} and then
`framing_members` {system: <id>, members: [ … ]}; after materialising, the plugin may remove the wall's computed
framing with the `unframe` command so it isn't drawn twice. `elements {category: "structuralframing", system: …}` and
`schedule {category: "structuralframing"}` read what came out; `delete` of the system or of its host deletes the
members too and reports `removed_members`/`removed_systems`.

## Components by area

A plugin that lays 2D components over an area (roof tiles, bricks, floor finishes) uses four commands:

- `component_boundary` — `{selection?: [id | GUID, …], view?: name | id | GUID, include_partial?: false}` returns the
  planar boundary in mm of the selection's rooms, floors, ceilings, shafts, roofs, masses, toposolids, walls, columns,
  property lines, filled regions and detail lines, or, without `selection`, of `view`: a plan's crop (the model's plan
  extents when uncropped), a detail's region, a section's or elevation's crop and extents, or a 3D view's section box
  (the model's plan extents when none). Closed lines and sketches become faces; an open line is a polyline with zero
  area. With a plan or detail `view` cropped, a selected region wholly inside is kept, a partly inside one only with
  `include_partial: true`, and others are left out. The answer is `{boundary, holes, area_mm2, units: "mm", regions}`,
  the largest region first, with each region's `{boundary, holes, area_mm2}` in `regions`. Contours are polygonal now;
  curves are flattened as their commands draw them.
- `component_grid` — `{boundary, holes?, component_width, component_height, spacing_x, spacing_y, rotation_deg?: 0,
  alignment?: center | start | end, offset?: [x, y]}` lays a grid of rectangles over `boundary` less `holes`. The grid
  turns `rotation_deg` about the boundary's axis-aligned box centre; `alignment` puts the first row and column at the
  box centre, its low (`start`) or high (`end`) side along each axis; `offset` shifts the grid in its own axes. A
  rectangle wholly inside the area is full; one overlapping only part of it has `partial: true`; one outside is left
  out. Returns `{positions: [{center, rotation, partial, bounds}], full_count, partial_count}`, where `bounds` is the
  axis-aligned box of the turned component; at most 100000 positions.
- `component_place` — `{family, type?, positions, view?, level?, offset?, params?, mirrored?: false}` places a component
  at each position (`center` and `rotation` or `angle`; grid fields are ignored) in one undo step, one transaction.
  `family` is a loaded family's name or a `.bimf` file (a name ending in `.bimf` or with a path separator), which is
  loaded into the project by the call (a family whose name is already loaded stays as it is). A file read needs the
  `files` permission; placing a loaded family's name does not. A door's or a window's (hosted) family is refused, as
  `door` or `window` places those. `level` (name, id or GUID) or the plan level `view` shows sets the level, else the
  lowest; `offset` defaults to the family's Default Elevation, or 0 for a work plane-based or adaptive family; `params`
  sets each component's instance parameters. At most 5000 positions; returns `{ids, count, family, type}`.
- `component_library_list` — `{folder, include_preview?: false}` scans `folder` for `.bimf` files (up to 1000), reading
  files under the `files` permission, and returns `{components: [{id, name, category, width_mm, height_mm, preview,
  file}], skipped, count}`. `id` is the file stem; `width_mm` and `height_mm` are the plan envelope of its first type
  (Standard when it has one), falling back to its Width and Height parameters and then zero. With
  `include_preview: true`, `preview` is a PNG of at most 128 by 128 pixels as `data:image/png;base64,…`, rendered in a
  scratch session that touches no project (null when the family can't be drawn or after the first 200 previews). A
  `.bimf` that isn't a family is listed in `skipped` with its error instead of failing the scan.

A list row may carry a `preview` (a string of at most 128 KiB): when it starts with `data:image/png;base64,`, the window
decodes it (a PNG up to 128 by 128 pixels) and draws it 24 points square beside the title, caching the texture by its
contents; a name without that prefix is drawn as small text beside the row's icon, and a missing or damaged picture
falls back to the icon.

## Room outlines and dimension markers

`elements {category: "room"}` gives an enclosed room its boundary: `outline` (the outer ring as `[x, y]` points in mm, in
order, the last edge closing back to the first), `holes` (its islands, each a closed ring; `[]` when none) and
`segments` (one `{from, to, length}` per edge of `outline`, `length` in mm rounded to 0.01, the last edge from the last
point to the first). An unclosed room (`enclosed: false`) has none of the three keys. The optional `room_area` parameter
(`centre`, `finish` or `wall`, as Room Area names them) chooses the measurement for that call only: `finish` puts the
outline on the walls' finish faces, `centre` on their centre lines, and `wall` follows each wall's own setting;
without it the project's Room Area setting is used, and `area_m2`, `perimeter_m` and `volume_m3` follow the same choice.
The model and its setting are not changed.

```rust
let rooms = execute("elements", &json!({"category": "room", "level": level_id, "room_area": "finish", "limit": 500}))?;
for room in rooms["elements"].as_array().into_iter().flatten() {
    if room.get("outline").is_none() { continue; } // not enclosed
    for segment in room["segments"].as_array().into_iter().flatten() {
        let _: (Value, Value, Value) = (segment["from"].clone(), segment["to"].clone(), segment["length"].clone());
    }
}
```

`dimension` takes an optional `marker` text: trimmed, at most 64 characters, `null` or empty clears it, and it is
stored with the dimension but never drawn or measured. The command returns `"marker"` (the saved text or `null`) when
making and when editing a dimension, and `elements {category: "dimension"}` returns it when it is set. With `id`, a
`marker` text replaces it, `null` or `""` clears it and leaving it out keeps it while other fields change; `copy`
carries the marker to the copy. A script finds and replaces only its own dimensions this way:

```rust
let marked = execute("elements", &json!({"category": "dimension", "level": level_id, "limit": 500, "offset": 0}))?;
let mine: Vec<u64> = marked["elements"].as_array().into_iter().flatten()
    .filter(|d| d["marker"] == "bimcraft-scripts:09")
    .filter_map(|d| d["id"].as_u64())
    .collect();
execute("dimension", &json!({"refs": [ref_a, ref_b], "at": [x, y], "marker": "bimcraft-scripts:09"}))?;
```

Earlier hosts ignore `room_area` and omit the new room keys and `marker`; an older build of format 22 opening and
saving such a file lists `marker` as left out and loses it, while the project itself opens without error.

## Compact queries, box hits and room dimension plans

The host advertises these optional query abilities in `host_info()`: `elements_options` holds `count_only`, `only` and
`categories` when `elements` accepts each, and `box_hits` and `room_dimension_plan` are `true` when those commands
exist. An older host leaves them out or `false`, so a plugin checks the flag and keeps its previous calls (for
example, script 09's separate `elements` requests for each annotation category).

`elements` without the new parameters gives its old reply unchanged. Three optional parameters cut the work:

- `count_only: true` replies only `{"count": N}` — with `bounds`, also `without_3d_bounds` — without building the
  page; `limit` and `offset` do not affect it. It can't be combined with `only`.
- `only: ["id", "at", "level"]` keeps those top-level keys in each element (1 to 32 unique names, at most 64
  characters), dropping keys the element doesn't have; `id` is always kept.
- `categories: ["text", "tag", "dimension", "spot", "annotation"]` lists 1 to 32 categories (not together with
  `category`) in model order, with `level`, `field`/`value`, `host`, `room`, `bounds`, `limit` and `offset` still
  applied.

`box_hits {boxes: [[[min x, y, z], [max x, y, z]], …], ids?: true|false, limit?: 1…16}` checks 1 to 256 3D boxes in
one pass over the elements with 3D bounds, edges included, and answers `hits` in the boxes' order: each entry has
`index`, `count`, `hit` and, with `ids: true`, up to `limit` element ids in model order; `without_3d_bounds` counts
the elements with no 3D bounds. Every box's minimum is at most its maximum on every axis. A box's `count` equals
`elements {bounds, count_only: true}` for that box.

`room_dimension_plan {room, room_area?: centre|finish|wall}` plans the two internal dimensions script 09 places in
one room (`length` along its longest edge, `width` across it), measured at `finish` by default. It changes nothing,
starts no Undo step and needs no permission. `placements` always has two entries, each with `axis`, `ok`, `reason`,
`heuristic` (`""`, `overlap` or `inside`), `refs`, `at` and `values`:

- `refs` are references `dimension` accepts (a pair, usually two wall faces), so a script creates the dimension
  with its own type, prefix, suffix and `marker` without searching points itself; `at` is the centre of the
  dimension line, or `null` when none was placed.
- `values` are the lengths in mm the planned dimension reads.
- `reason` is empty on success; refusals are `not enclosed`, `degenerate outline`, `no parallel opposite edges`,
  `room too narrow`, `no free place inside room` and `no reference could be attached`.

Candidate lines follow script 09's fractions (`0.5, 0.35, 0.65, 0.25, 0.75, 0.15, 0.85` for a rectangular outline,
`0.5, 0.35, 0.65` otherwise). A candidate's text zone (60% of the room's length, at least 400 mm and no more than its
length, 300 mm wide) and the line's 100 mm thin box stay clear of annotation anchors within 200 mm, the other planned
dimension, and 3D solids in the room's height (+100 to +2300 mm above its level). Annotations and solids are read
from the current model when called, so dimensions made earlier count as annotations.

```rust
let plan = execute("room_dimension_plan", &json!({"room": room_id, "room_area": "finish"}))?;
for placement in plan["placements"].as_array().into_iter().flatten() {
    if placement["ok"] != true { continue; }
    execute("dimension", &json!({
        "level": level_id,
        "refs": placement["refs"],
        "at": placement["at"],
        "type": "Diagonal - 2.5mm Arial",
        "marker": "bimcraft-scripts:09",
    }))?;
}
```

## Door position dimensions

A wall type carries a `function`: its Wall Function, one of `exterior`, `interior`, `foundation`, `retaining`, `soffit`,
`core_shaft` or `generic` (the default, omitted in JSON). `type {category: "wall", name, function}` sets it (left out,
an existing type keeps it; refused for other categories); `elements` gives every wall a `function` field from its type
(`generic` when the type is missing or generic), and `type`/library replies show it on a wall type. Built-in
`Exterior - 300mm` and `Timber Frame Exterior - 235mm` are `exterior`, `Interior - 100mm` is `interior`, and the generic
and timber frame wall types are `generic`. `host_info().door_dimension_plan` is `true` when the host has this field,
the `door_dimension_plan` command and automatic dimension rules.

`door_dimension_plan {door: id or GUID, internal_only?: true|false}` plans one door's position dimension to the nearest
adjacent wall without changing the model (read-only, no Undo step). A door is internal when its host wall type's
`function` is `interior`, not internal for `exterior`, `foundation`, `retaining`, `soffit` or `core_shaft`, and for a
`generic` type (or missing type) internal when rooms lie on both sides of the host wall at the door's middle. With
`internal_only` true (the default) a non-internal door answers `ok: false, reason: "not internal door"`; false plans
any door and still reports `internal`.

The planner keeps walls on the host wall's level other than the host wall, and takes faces `start`, `end`, `left` and
`right` whose lines are parallel to the door's jambs (within 0.01) and lie outside the opening along the host wall at
least 1 mm away. The nearest candidate whose references resolve and give exactly that distance is chosen (ties by wall
id, then face order `start`, `end`, `left`, `right`). The reply has `door`, `level` and `wall` (the host wall) as GUIDs,
`internal`, `ok`, `reason`, `heuristic`, `side` and `jamb` (`start` or `end`), `refs` (the door jamb and wall face
references `dimension` accepts), `at` (the line's point in mm) and `values` (the distance in mm, to a hundredth).
Refusals are `not internal door`, `no host wall`, `no adjacent wall`, `no reference could be attached` and
`degenerate door`; a refusal has empty `refs`/`values` and `at: null`.

The dimension line is placed at offsets `[600, 900, 1200, 400, 1500, 1800, 300, 2100, 2400]` mm from either face of the
host wall, `left` then `right` of the wall for each offset. Its text zone (60% of the distance, at least 400 mm and at
most the distance, 300 mm wide) and its thin 100 mm line box stay clear of annotation anchors on the level within
200 mm and of 3D solids in the door's height (+100 to +2300 mm above its level). The first free place gives
`heuristic: ""`; when all overlap it gives `heuristic: "overlap"` and still plans.

A dimension may carry an automatic rule, `auto: {"kind": "door_position", "door": id or GUID}`. The references and `at`
can come straight from the plan, while the script keeps its own `marker`, type, prefix and suffix:

```rust
let plan = execute("door_dimension_plan", &json!({"door": door_id, "internal_only": true}))?;
if plan["ok"] == true {
    execute("dimension", &json!({
        "refs": plan["refs"],
        "at": plan["at"],
        "kind": "aligned",
        "marker": "bimcraft-scripts:10",
        "auto": {"kind": "door_position", "door": door_id},
    }))?;
}
```

- `auto` accepts only an aligned dimension with two parallel references: one jamb (`start` or `end`) of that door and
  one face (`start`, `end`, `left` or `right`) of a wall that isn't the door's host wall, on the door's level; one
  automatic dimension per door. Unknown `kind`, extra keys, another door/element or non-parallel lines are refused.
- `dimension` replies `auto` (the object or `null`) and `elements {category: "dimension"}` shows it only when set. An
  edit without `auto` keeps it, `null` clears it (refs and `at` stay as they were) and an object replaces it. `copy`,
  `copy_to_clipboard`/`paste` and group copies drop `auto` (a copy is an ordinary associative dimension; `marker` is
  carried as before).
- After every undoable command (not a project replacement, `undo` or `redo`) the host replans automatic dimensions in
  the same undo step when the door, its host wall or any wall on the door's level changed in the previous or current
  model. Annotation, furniture or other-level changes don't trigger it; a script's repeat run always replans. The
  planner updates only `refs` and `at`, keeping the id, level, view, type, prefix/suffix, marker and other fields;
  locked or equal dimensions are not moved; if the plan refuses, the old references stay as they are and the user's
  command still succeeds. Reopening a project keeps automatic dimensions as saved without immediately replanning.

## Building dimensions

`host_info().building_dimension_plan` is `true` when the host has wall layer-boundary references
(`face: {"layer": k}`), the `building_dimension_plan` command and `auto: {"kind": "building_chain", …}` with its
automatic replanning. `host_info().building_dimension_axes` is `true` when `building_dimension_plan` also accepts
`axes` (the `axes` chain group and `grids_skipped`) and automatic building chains follow grid changes.

`building_dimension_plan {level: id or GUID, layers?: true|false, openings?: true|false, offsets?: true|false, overall?: true|false, axes?: true|false}`
plans a level's building dimension chains without changing the model (read-only, no Undo step, no permission; the same
JSON for the same model). It classifies every wall of the level (`Element::Wall` with that `level`, in id order) by its
wall type's Wall Function: `exterior` and `generic` walls with a room on exactly one side are exterior; `interior`,
`foundation`, `retaining`, `soffit`, `core_shaft` and generic walls with rooms on both sides or none are internal. The
reply gives `exterior_walls` and `internal_walls` as GUIDs. For an exterior wall, `outer` is the side with no room:
`left` or `right` of the wall's start-to-end direction (`left` when rooms are on both sides or neither). Curtain walls
and panels, curved walls and walls with zero length or thickness are listed in `skipped` (`curtain wall`, `curved wall`,
`degenerate wall`) and get no chains.

The reply has `level` (GUID), `bounds` (`[min x, min y, max x, max y]` of the exterior faces' ends, or `[]` on an
empty level), `center` (`[x, y]`, or `null`), `junctions` (wall line ends meeting another wall's end or line, within
1 mm, rounded and sorted), `exterior_walls`, `internal_walls`, `chains`, `skipped` (`{wall, reason}`) and
`grids_skipped` (`{grid, reason}`, sorted by grid GUID; `[]` when `axes` is off or nothing was skipped).

Each chain is one future `dimension`: `key` (stable across replanning), `group` (`layers`, `thickness`, `openings`,
`offsets`, `axes` or `overall`), `wall` (GUID or `null`), `order` (inside out), `kind` (`aligned` or `linear`), `orient`
(`horizontal` or `vertical` for linear, else `null`), `ok`, `reason`, `heuristic` (`""` or `overlap`), `refs` (references
`dimension` accepts), `at` (`[x, y]` or `null`) and `values` (mm, from a trial `Dimension`). Groups (each included by
default, except `axes`):

- `layers` and `thickness`: for each exterior straight wall with a compound type (two or more layers), the wall's layer
  boundaries `Layer(0)…Layer(n)` (`face: {"layer": k}`, 0 the exterior/left face, `n` the interior/right face of an
  `n`-layer wall, 1 for a wall without layers) and their layer thicknesses, and `Layer(0)` to `Layer(n)` for the total
  thickness.
- `openings`: for each exterior straight wall with hosted doors or windows, the wall's start and end and each opening's
  jambs (`start`, `end`) in order along the wall, stations closer than 0.01 mm merged.
- `offsets`: for parallel exterior facade lines (`Layer(outer)`) on different offsets at least 1 mm apart whose segments
  overlap at least 1 mm along the facade, the distance between adjacent offsets (`offset:<GUID A>:<GUID B>`, GUIDs
  lexicographically ordered), one chain per pair.
- `overall`: `overall:horizontal` across the building's leftmost and rightmost exterior face ends below it and
  `overall:vertical` across its lowest and highest ends to the right; their distance from the building is at least
  600 mm beyond the outermost chain already placed on that side.
- `axes` (only with `axes: true`, independent of the other groups; chains sorted after `offsets` and before `overall`):
  the project's grids whose line crosses the level's bounds rectangle (expanded by 0.01 mm), grouped by parallel
  direction (within 0.01) and formed of axes sorted by offset along the group's normal (the normal pointing east or
  north, so offsets grow left to right and bottom to top). Lines within 0.01 mm of one another are one line keeping the
  smallest GUID, the others listed in `grids_skipped` as `duplicate grid`; a grid with `start`/`end` less than 1 mm
  apart or a non-finite direction is listed as `degenerate grid`; grids whose line misses the building aren't listed,
  and a group left with fewer than two axes makes no chains and isn't listed. With kept axes `G0 … G(k-1)` in offset
  order, `axis:<GUID Gi>:<GUID G(i+1)>` chains give each adjacent pair's distance, and for three or more axes
  `axis:overall:<GUID G0>:<GUID G(k-1)>` gives the outer pair (no separate overall chain for two axes). Each chain is
  `aligned`, `orient: null`, refs `{"id": "<GUID>", "face": "centre"}` to the grid lines. All chains of one direction
  group stand on one shared dimension line outside the building: candidate stations `umin - d`, then `umax + d` for `d`
  in 1000, 1400, 1800, 2200, 2600, 3000 mm beyond the projections of the building's corners onto the group's direction,
  checked as one cumulative zone with every segment's text. Anticipating the same rules as the other groups, the first
  free station gives `heuristic: ""` and the least overlapping one `heuristic: "overlap"` with `ok: true`; a group with
  no finite candidate gets `ok: false`, `reason: "no place for axis chain"`; trial values that don't match get
  `ok: false`, `reason: "axis values do not match"`. Without `axes: true` the plan is the 078.14 plan plus
  `grids_skipped: []`.

Candidate lines avoid annotation anchors (texts, tags, dimensions, spots and annotations on the level) within 200 mm and
3D solids in the building's height (+100 to +2300 mm above its level), and avoid each other; the first free candidate
gives `heuristic: ""`, the least overlapping one when all are busy gives `heuristic: "overlap"` and still `ok: true`. A
chain that cannot be built has `ok: false`, a reason (`no reference could be attached`, `no openings`), empty
`refs`/`values` and `at: null`. Values and points are rounded to 0.01 mm.

```rust
let plan = execute("building_dimension_plan", &json!({"level": level_id}))?;
for chain in plan["chains"].as_array().into_iter().flatten() {
    if chain["ok"] != true { continue; }
    execute("dimension", &json!({
        "level": level_id,
        "refs": chain["refs"],
        "at": chain["at"],
        "kind": chain["kind"],
        "orient": chain["orient"],
        "marker": "bimcraft-scripts:11",
        "auto": {"kind": "building_chain", "level": level_id, "key": chain["key"]},
    }))?;
}
```

A dimension's `refs` may hold a wall's layer boundary `{"id": "<GUID>", "face": {"layer": k}}` (only a straight wall;
`k` from 0 to the number of layers, `n` being the interior/right face of an `n`-layer wall, 1 without layers); it
follows the wall's layers as the wall moves or its type changes. `auto` also accepts
`{"kind": "building_chain", "level": id or GUID, "key": "wall:<GUID>:layers"}`: the dimension must be on that level
(and aligned, or linear with `orient`), have at least two resolvable references, and one automatic dimension may track
each `(level, key)` pair; extra keys and other kinds are refused. A dimension's `auto` is returned by `dimension` and
shown by `elements {category: "dimension"}` only when set; an edit without `auto` keeps it, `null` clears it and an
object replaces it; copies (`copy`, clipboard, groups) drop it.

After every undoable command (not a project replacement, `undo` or `redo`), the host replans automatic building chains on
levels whose walls, doors, windows or rooms changed (or whose level changed, or any level when a type or setting change
can alter geometry), and on every level with automatic chains when any project grid was added, changed or removed, in the
same undo step and without failing the command. The plan is replanned with all groups including `axes`, so axis chains
follow grid changes too. Each chain updates only `refs`, `at`, `kind`
and `orient` from the plan, keeping the dimension's id, level, view, type, prefix, suffix, marker and other fields;
locked or equal dimensions are not moved; a chain gone or refused leaves the dimension as it was (keys added or removed by
a grid change are not created or deleted automatically: rerun the script to rebuild its set); changes to
annotations, furniture or other levels don't trigger replanning. Reopening a project keeps automatic dimensions as saved.
Files with `{"layer": k}` or `building_chain` are format 22; earlier builds of 22 may refuse them (`unknown
variant`/`unknown field`), while older files open unchanged.

## LuxCoreRender: hybrid render commands

The host can build a LuxCoreRender scene from the current model's 3D view and run an external `luxcoreconsole` in a
background job, writing a PNG. The plugin passes only parameters; it never passes the executable path, arguments or
environment variables. The six commands are advertised by `host_info().luxcore_render`:

| Command | Files permission | Purpose |
|---|---|---|
| `luxcore_render_info {}` | none | availability, version, engines, OpenCL devices and defaults; a missing LuxCore is a normal `available: false` answer |
| `luxcore_materials {}` | none | a read-only list of the project's materials with `name`, `id`, `guid`, `uses`, `used_by`, `color`, `transparency` and `texture`, for per-material render overrides |
| `luxcore_material_preview {name?, color?, transparency?, glass_preset?, glass_ior?, glass_roughness?, use_texture?, width?, height?}` | none | draw a fast software swatch of one material as a PNG data URI without running `luxcoreconsole` or touching the model |
| `luxcore_render {view?, path?, width?, height?, engine?, render_mode?, materials?, samples?, denoise?, exposure?, lighting?, hdri_path?, hdri_rotation?, sun_date?, sun_time?, interior_fill?, interior_intensity?, background?, background_color?, glass_preset?, glass_ior?, glass_roughness?, open?, timeout_s?}` | `Write` | validate, build the scene snapshot and start the job; answers `{job, state: "queued", output: {path, width, height}}` |
| `luxcore_render_status {job}` | none | `{job, state, phase, progress, samples_done, samples_total, elapsed_ms, output, warnings, error}` |
| `luxcore_render_cancel {job}` | none | cancel a queued/running job idempotently; answers `{job, state}` |

Defaults are 1920×1080, `PATHCPU`, `render_mode: "custom"`, 128 samples, denoise on, exposure 0 EV, `sun_sky`, 3600 s
timeout and interior intensity 10 W/m². `render_mode` is `fast` (24 samples, short path depth 6/2/3/4, variance
clamping 10, adaptive Sobol sampling strength 0.9, BOX filter 0.5), `balanced` (64 samples, depth 6/3/4/6, adaptive
0.5), `quality` (128 samples, default path depth and filter) or `custom` (exact `samples` and `denoise`, default path
settings); presets enable the denoiser when LuxCore provides it. Adaptive modes add the film's `NOISE` output so
Sobol can stop converged pixels early. `materials` is an object of at most 256 material names to render-only
overrides (`color` `#rrggbb`, `transparency` 0–100, `glass_preset` `auto|matte|clear|frosted`, `glass_ior` 1–3,
`glass_roughness` 0–1, `use_texture` boolean), validated against the material library and applied only to the
scene snapshot: the model, its Undo history, the active view, camera and selection stay untouched.

`luxcore_material_preview` uses the same override keys and ranges (plus `width`/`height` 32–256, default 128×128) to
draw a shaded sphere on a neutral gradient in memory with `tiny_skia`: `color` is linearised as in the LuxCore scene,
`transparency`/`glass_preset` choose matte, mix, glass or roughglass shading, `glass_ior` and `glass_roughness` shape
the highlight, and `use_texture: false` hides the material's texture (a procedural pattern or the average colour of
its picture; a picture that can't be decoded gives a warning and the base colour). It answers
`{"image": "data:image/png;base64,…", "width": <w>, "height": <h>, "warnings": [...]}` with a PNG of at most 128 KiB
(retried at 96×96, else `preview_too_large`), caches up to 64 swatches per session by their effective parameters,
never writes files, starts `luxcoreconsole` or changes the model; `host_info().material_preview` advertises it.

`view` is a 3D view's name or GUID (empty or `{3D}` is the default 3D view); plans, sections and
sheets answer `unsupported_view`. `path` defaults to `<project-or-temp>-luxcore.png` and must end in `.png`. Image
sizes are 64–8192, samples 1–100000, exposure −5…5, `hdri_rotation` 0…360, `interior_intensity` 0…100, timeout 1–86400.
`lighting: "hdri"` requires a readable `.hdr`/`.exr` at `hdri_path` or fails with `hdri_missing` before a process runs.
`sun_date` and `sun_time` are `YYYY-MM-DD` and `HH:MM[:SS]`; the host uses the project's WGS84 position, or the
settings' default coordinates (55.75° N, 37.62° E) when it has none. `background` is `scene` (default: the lighting
background), `view` (the selected 3D view's fill and ground, painted into `background.png`; a view with no background
falls back to `scene` with a warning), `solid` (one colour `background_color`, `#rrggbb`, default `#78a6d6`) or
`transparent` (an RGBA PNG with alpha 0 where nothing is drawn). `view`/`solid` use LuxCore's `BACKGROUND_IMG` plugin
and the film's alpha channel; `transparent` writes `RGBA_IMAGEPIPELINE`. Glass material overrides: `glass_preset` is
`auto` (the transparency mapping below), `clear` (smooth `glass`) or `frosted` (`roughglass` with `glass_roughness`,
0–1, default 0.15); `glass_ior` (1–3, default 1.5) sets the glass IOR for every transparent material.

The scene uses the same visibility, phases, design options and section box as the 3D view, in metres with Z up (no
axis swap or mirror), with the section box clipping geometry. Materials keep their sRGB colours (linearised for
LuxCore), transparency (opaque matte, mix diffuse/glass below 50%, glass or rough glass from 50% to 100%, IOR 1.5
unless `glass_ior` changes it; `glass_preset` can force smooth `glass` or `roughglass` with `glass_roughness`),
and textures: project pictures become `imagemap` textures with generated box/triplanar UVs honouring tile size,
angle and offset; brick/block/boards/roof kinds map to procedural `brick` and tile to `checkerboard2d`; kinds without
a close equivalent fall back to the base colour once per material with a warning. Point clouds are skipped with
`point clouds are not rendered`. The camera follows the 3D view's perspective or parallel projection; perspective
keeps the horizontal field of view and parallel uses the same frame scale. `interior_fill: true` adds one ceiling
emissive quad per closed room at ceiling height minus 100 mm, with power `room area (m²) × interior_intensity` W;
rooms without a closed outline are skipped with a warning, and no closed rooms yields `no closed rooms for interior
fill`.

A second `luxcore_render` while a job is queued/running fails with `render_busy` naming the active job. Unknown or
expired job ids answer `job_unknown` (terminal jobs are kept at least 10 minutes). Errors from `luxcore_render` begin
with their code (`bad_param`, `unsupported_view`, `unsupported_format`, `luxcore_missing`, `luxcore_version`,
`luxcore_start_failed`, `luxcore_failed`, `opencl_unavailable`, `render_busy`, `scene_empty`, `scene_too_large`,
`no_camera`, `hdri_missing`, `write_failed`, `timeout`, `internal`); a job's `error` is `{code, message}` with the same
codes. The render changes no model, history, selection, active view or camera. `luxcore_render` writes through the
same write policy as other file commands; a successful job installs its PNG atomically and removes its temporary
folder (unless Settings > Rendering keeps temp files). `open: true` shows the result in the desktop's native viewer;
headless hosts ignore it. The host resolves the console from Settings > Rendering (which also has Test, keep temp
files, threads, the triangle limit and default sun coordinates) or, for headless hosts, `BIMCRAFT_LUXCORE_CONSOLE`,
then PATH and standard installation folders. The scene is deterministic for the same model, view, parameters and
LuxCore version.

## CLI, MCP and agents

Plugins are read at the start of `bimcraft-cli run`, `bimcraft-cli mcp` (the server's own session) and the desktop
(on a separate thread, without holding up the first frame). Plugin commands appear in the `list_commands` catalog
with a `"plugin"` field:

```sh
# run a plugin function from the plugins folder
BIMCRAFT_PLUGINS="$PWD/plugins" cargo run -q -p bimcraft-cli -- run --cmd 'plugin:rooms:summary'
```

The MCP `execute` tool takes the same command. In `mcp --connect` mode the window's catalog is requested over
the bridge (`{"op": "catalog"}`), so an agent also sees the open window's plugins. In a session that is allowed only
to read (`mcp --read-only` or the window's setting for agents), plugin commands follow the same mode: reads answer,
changes are refused and rolled back.

### MCP script tools

A plugin's list panels (the panels of ABI 3/4 whose widgets include a `list`) are also reachable through two MCP
tools, without the agent knowing the panel's functions or its `next` batches:

- `plugin_script_list` (`{"plugin"?, "panel"?}`) reads every loaded plugin's list panels, calling each panel's
  `on_open` (or `refresh` when it has none) with `{}` and taking its `panel.list.rows`, as the window shows them.
  It answers `{"scripts": [{plugin, panel, row, title, subtitle?, icon?, fields, actions}], "errors": [{plugin,
  panel, error}]}`: `row` is the row's id, `fields` the row's schema as the plugin sent it (with `type`, `enum`,
  `default`, `unit`, `minimum`, `maximum`, `required` and `x-bimcraft` kinds), and `actions` its functions (the first
  is the row's default action; unknown icons and actions naming functions the plugin hasn't are dropped with a log
  line, as in the panel). `plugin` and `panel` filter; an unknown or disabled plugin, or a `panel` that names no list
  panel, is an error. The catalog only reads: the call runs in a read-only transaction, changes nothing in the model
  or undo history, and an error of one panel goes to `errors` without failing the others. A panel without `on_open`
  or `refresh`, or that isn't a list panel, adds no rows.
- `plugin_script_run` (`{"plugin", "row", "panel"?, "action"?, "values"?}`) runs the row's action: `panel` is needed
  when the row id is ambiguous across panels; `action` is the action's `function` from the list (the first when
  omitted); `values` is an object keyed by the row's field ids, in internal units (mm, mm², mm³, degrees), checked
  against each field's `type`, `enum`, `minimum`, `maximum` and `required`. Missing optional fields are not filled in,
  so the plugin applies its own defaults. The call is `plugin:<plugin>:<function>` with `{"row": id, ...values}`,
  exactly as the row's button calls it. When the answer has a `next` object, the host copies all its keys to the top
  level of the next call's parameters (`preserving row`, the original values and the plugin's own `__run` and other
  keys), runs the next batch on a fresh wasm call with the same limits, and repeats until an answer has no `next`:
  every batch sees the project the previous one accepted. Each batch's `report` is joined like the panel's (parts
  separated by a blank line; Markdown when any part is Markdown; an unknown format or unreadable report is one
  warning in the plugin log, not an error). A successful run answers `{plugin, panel, row, action, batches,
  report}` with `report` as `{"text", "format"}` (`"text"` or `"markdown"`) or `null` when no batch reported. Every
  batch is its own transaction named the command's step (`<plugin name>: <function label>`); the run's accepted
  batches are merged into one undo step named `<step> (all batches)`. A failing batch, Cancel or a dropped connection
  stops before the next batch, keeps the batches already accepted (as one undo step), and an error names the plugin,
  panel, row, action, the 1-based batch that failed and the original error; validation errors list the available
  rows, actions or fields and never call the plugin.
- **Window (`mcp --connect`).** The two tools go over the bridge as `{"op": "plugin_script_list", "plugin"?,
  "panel"?}` and `{"op": "plugin_script_run", "plugin", "row", "panel"?, "action"?, "values"?}`. The catalog runs on
  the window's session in the frame, in a read-only transaction, and answers at once. The run is checked against the
  fresh catalog and then its batches run on a worker thread, one session at a time, with the window's selection
  snapshot (see `host_info().selection`), the window's phase/option/demolish, the plugin functions registered, and
  the `read_only` reason when the agent asked to only read or the window lets agents only read. The window keeps
  drawing; the status bar shows the running script's progress (`@progress` stage and counts, batch number) and
  Cancel, which stops the batches still to come (`Progress::cancel`). The bridge reply waits until the last batch or
  the failure with no ten-minute cap, while the per-batch 30-minute hang guard still applies; if the connection drops,
  the remaining batches stop and the accepted ones stay. Only one plugin script runs at a time in a project (from a
  panel or from MCP): a second `plugin_script_run` is refused as busy. While a script runs in the window, other MCP
  `execute`/`script` requests only read (a change is refused as read-only until the run ends), and `lifecycle`
  requests (`save`, `new`, `open`) are refused; the same read-only refusal applies to commands from the window's own
  interface. In a headless server the two tools run on the server's own session, and on a central folder replica
  they answer an explicit error (there are no plugins there).

## The plugins window and the ribbon

Manage > Plugins: the folder path, the loaded plugins (name, version, author, number of functions), their status
(loaded / disabled / error with the reason), Enable/Disable buttons, a scrolling log, and Refresh, which re-reads the
folder without a restart. The window's rows go through the interface catalogs; the plugins' own rows are their data
and are not translated.

Plugin functions are also found through Find (Ctrl+K), alongside the ribbon and the Tools palette: the row is
`"<function label> · <plugin name>"`, Enter runs it as the tab's button does, and an answer with a `report` field opens
in the same dialog.

Each plugin declares its tab in the manifest; plugin tabs come after BIMCraft's static tabs, in the order the plugins
were read, and functions without a tab are collected in the common "Plugins" section. A first-version button runs the
function without parameters. When `params` has properties, the button opens a form (see "Parameter form"); a
required field left empty is an error at the field, not in the status line. A disabled plugin removes its commands,
tab and palettes on the next read of the folder.

A function answer with a `report` field opens in a dialog titled with the button's label. That is how a plugin shows a
person a result — a model report, a list of what was found, and so on; the plugin itself cannot draw an interface.
Without `report`, as before, the button shows nothing: in the CLI and MCP the command's answer is visible anyway.
For a panel list row the host also saves the last report it opened as
`<Documents>/BIMCraft/Reports/<plugin>/<row>.md` (`XDG_DOCUMENTS_DIR` or `~/Documents` on Linux, `~/Documents` on
macOS and Windows; `BIMCRAFT_REPORTS_DIR` overrides it, with a fallback beside `settings.json` when Documents isn't
writable) and shows a **Last report** button in the expanded row to reopen it in the same Markdown viewer.

`report` is a string or an object:

```json
{"report": {"text": "# Report\n\n…", "format": "markdown"}}
```

- A string is plain text: one line per line in a monospaced font, as in the versions before Markdown.
- An object carries `text` (a string) and an optional `format`: `text` (the default) or `markdown`.
- The mode is enabled only explicitly: text with `#`, `*` and `|` without `"format": "markdown"` stays text.
- An unknown `format`, a non-string `text` or an empty object means the window doesn't open and the plugin log gets
  one line; the function call itself doesn't fail.
- A report may be up to 256 KiB. A longer text is cut at a character boundary, and the window shows a warning at the
  top.
- `Save` opens the system's save dialog and writes the same source text (UTF-8 without BOM, no added
  closing newline, including the 256 KiB cut) to a file: `.md` for Markdown and `.txt` for text. The suggested
  name comes from the report's title (forbidden characters replaced with `-`, spaces and dots at the edges
  trimmed, length limited to 80 characters, empty result `report`; a path without an extension or with an
  alien extension gets the format's). Cancelling the system dialog does nothing. Success writes
  `Written to <path>` in the status bar and leaves the dialog open; a write error shows inside the dialog
  (`Couldn't save the report: <reason>`) and clears on the next try or success. Saving a report is an action
  of the window: the project, Undo and Recent aren't touched.
- `Copy` puts the source text in the clipboard (for Markdown, the source Markdown), not what is drawn, so it can be
  pasted into an editor.
- `Close`, Escape and the × in the corner close the window; the report is not editable.

The window itself renders Markdown (the plugin still returns only text; the ABI doesn't change). A subset of GFM is
supported: headings 1–6, paragraphs, `**bold**`, `*italic*`, `~~strikethrough~~`, `` `code` ``, fenced code blocks,
bullet and numbered lists nested by indentation, tables with column alignment (`:---`, `:---:`, `---:`), `>` quotes
and horizontal rules. In a table cell `\|` is a literal pipe, and an unescaped pipe separates columns; missing cells
are empty and extra ones are dropped. A column's width follows its widest cell: text in a cell doesn't wrap onto
another line, and the table grows. A wide table and long code lines scroll horizontally, while the whole window keeps
vertical scrolling.

Links `[text](https://…)` show the address on hover and open only on an explicit click; the `http` and `https`
schemes are allowed, while `javascript:`, `data:`, `file:`, `ftp:` and relative paths stay text. An address longer
than 2048 characters is not activated. HTML, `<script>`, `<img>` and `![]()` are not executed and are shown as text.
An unclosed code block is the only parse error: the window shows the source text and one warning line.

The script language's built-in `markdown(text)` enables that format for the call's report; the rules for mixing it
with `print` are in `bimcraft-plugin-vm-python/docs/spec-language-v1.md`. Ordinary `print`, `warn` and `error` remain
the plugin log.

## Parameter form

When a function has a non-empty `params.properties`, clicking its button (in the ribbon, the Tools palette and Find)
opens a small dialog with fields; `Run` runs the function with the entered values, `Cancel` does nothing. An empty
`params` runs in one click, as before.

A subset of JSON Schema is supported:

| In the schema | Widget |
|---|---|
| `"type": "boolean"` | check box |
| `"type": "integer"` | number field, integer |
| `"type": "number"` | number field |
| `"type": "string"` | text field |
| `"enum": [...]` (with `type: string` or `integer`) | drop-down list |
| `"default"` | initial value |
| `"minimum"`, `"maximum"` | number field bounds |
| `"title"` | field label |
| `"description"` | hover hint |
| `"required": [...]` | required fields |

BIMCraft extensions live in the `x-bimcraft` namespace so they don't clash with the standard:

```json
{
  "type": "object",
  "properties": {
    "level": {"type": "string", "x-bimcraft": {"kind": "level"}},
    "view":  {"type": "string", "x-bimcraft": {"kind": "view3d"}},
    "width": {"type": "number", "x-bimcraft": {"kind": "length"}},
    "wall":  {"type": "string", "x-bimcraft": {"kind": "library:type:wall"}},
    "ids":   {"type": "array",  "x-bimcraft": {"kind": "selection"}},
    "path":  {"type": "string", "x-bimcraft": {"kind": "path"}}
  },
  "required": ["level"]
}
```

- `level` — a drop-down list of the project's levels.
- `view3d` — a drop-down list of the project's 3D views by name; a view list names the existing `View3D` elements only.
  A form's `default` is accepted only when it is `{3D}` or one of those names, and a form carried across a project
  switch resets to `{3D}` or the first view, so a view from another project can never be sent to a command.
- `length` — input in the project's units; the call gets a number in mm (as with PyAddins).
- `library:<kind>` — a list of library names of the requested kind.
- `selection` — the current selection, read-only; not sent.
- `path` — a path; when `path` (or `file`) is required, the window first asks for it with the system dialog, as
  before, and only with the `files` permission.

A text field may ask to be filled from the selection each time its command is opened, with `prefill` in its `x-bimcraft`:
`selected_element_id` puts in the id of the one element selected, `selected_framing_key` the key of the framing member picked in
it. With nothing selected, or several elements, the field is emptied. It stays an ordinary field to edit, so a plugin checks what
it is sent; the CLI and the MCP server fill in nothing.

A schema the host doesn't understand (`type: object` inside a property, `array` without an extension, `oneOf`,
`$ref` and the like) **doesn't break the plugin**: such a field is shown as a text field saying "Unsupported field:
…", and if the field is required the call is refused with a clear error. The form's values live in the window's
memory and are not written to `settings.json`.

## Panels (ABI 2)

An ABI 2 plugin declares a docking panel — a palette the host draws, like an add-in's dockable pane in Revit. The
plugin still draws no interface and gets no new imports: it declares a tree of widgets, the host draws it, and the
panel's buttons call the plugin's functions through the ordinary transaction.

```json
{
  "id": "rooms",
  "version": "0.2.0",
  "name": "Rooms",
  "abi": 2,
  "module": "rooms.wasm",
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
      {"type": "text", "id": "note", "readonly": true}
    ]
  }],
  "functions": [
    {"id": "summary", "label": "Area Summary", "tab": "Areas", "panel": "Rooms", "order": 1,
     "params": {"type": "object", "properties": {}, "required": []}}
  ]
}
```

- `panels[].id` — up to 64 characters of lowercase ASCII letters, digits, `-`, `_`, `.`; unique within the plugin.
  The palette's name in settings and presets is `plugin:<plugin id>:<panel id>`.
- `title` — up to 200 characters, the plugin's data, not translated. In the palette's title, its tab and the
  switches (Settings > User Interface, the Palettes menu, the preset editor) the window shows
  `Plugin: <plugin name>: <title>` (the `Plugin:` prefix is translated; the name and `title` are the plugin's data);
  the same `title` is shown in Manage > Plugins' panel list.
- `dock` — `left`, `right`, `bottom` or `float`; the default is `right`.
- `on_open` — a function called once when the panel is first shown; `refresh` — by the Refresh button and after every
  press of a panel button. Both are optional and must be functions of this same plugin.
- `widgets` — up to 512 widgets, with `row`/`group` nesting up to 8. A button (`button.function`) must name a function
  of this same plugin, or the plugin doesn't load, with a clear reason.
- Levels, the library, the selection and length come from the project as in the parameter form; `selection`, `table`
  and `text_panel` are read-only and are not sent.
- Widget values are the call's `params`: `{id: value}`; lengths go in mm, areas in mm², volumes in mm³, angles in
  degrees. A button's `enabled_when` is a simple condition `{"widget": "mode", "equals": "list"}`.

Widgets:

| `type` | Required fields | Optional | Purpose |
|---|---|---|---|
| `label` | `text` | — | a line of text |
| `row` | `widgets` | — | a horizontal group |
| `group` | `widgets`, `title` | `collapsed` | a collapsible group |
| `text` | `id`, `label` | `readonly`, `multiline`, `unit` | string input |
| `number` | `id`, `label` | `unit`, `min`, `max`, `decimals` | a number |
| `checkbox` | `id`, `label` | — | a boolean |
| `select` | `id`, `label`, `options` | — | a choice from `{value,label}` |
| `level` | `id`, `label` | — | a project level |
| `library` | `id`, `label`, `kind` | — | a library name |
| `selection` | `id`, `label` | — | the current selection, read-only |
| `button` | `id`, `label`, `function` | `icon`, `enabled_when` | calls a function |
| `search` | `id` | `placeholder` | a local filter for lists and groups (ABI 3) |
| `list` | `id` | `height`, `empty` | rows from an answer, with forms and actions (ABI 3) |
| `table` | `id`, `columns` | — | a table from an answer |
| `text_panel` | `id` | `height` | multi-line text from an answer |
| `separator` | — | — | a line |

When a panel is called: the first show — `on_open`; a panel button — its `function` with the panel's parameters;
Refresh — `refresh`; a widget change and every frame — **no call at all** (values accumulate locally); closing —
nothing, the values stay in the window's memory. Buttons start the call on a worker thread, so the window keeps
drawing; the panel shows `@progress` progress, "Running…" and Cancel instead of blocking frames. The progress row is
pinned under the panel's scrolling content: one bar from the first frame of a run (with "Running…" until the first
`@progress`), its value never goes back, and it stays across batch boundaries, so a long list never pushes it out of
view and the list above does not move when progress arrives.

The palette joins the existing docking system: it can be dragged by its title, put on any side, floated and closed;
its position and open state are kept in `settings.json` and in presets and survive a restart, like the built-in
palettes. Plugin palettes appear in the interface settings and in the preset editor; "Reset to Standard View" closes
them. A disabled plugin's palette is kept in the layout by name and comes back when the plugin is enabled again.

## ABI 3 panels: search, list, icons, settings

ABI 3 doesn't change ABI 1/2: old manifests are read as before, and `search`, `list`, `icon`, `settings` and reading
the scripts folder are available only with `"abi": 3`.

### Search

```json
{"type": "search", "id": "search", "placeholder": "Search scripts"}
```

The host draws the field. While the user types, **the host locally** filters the rows of every `list` in this panel
and the top-level group headings by `title`/`subtitle`, case-insensitively; the plugin is not called. The cross on
the right clears the text and the filter; Esc in the panel does the same. An expanded row hidden by the filter is
closed, but its values stay in the window's memory. When nothing matches, "No script matches" is shown; the other
widgets stay in place. The search never reaches a call, is not written to `settings.json` and doesn't affect undo.

### List

```json
{"type": "list", "id": "scripts", "height": 420, "empty": "No scripts"}
```

A function's answer fills the list:

```json
{"panel": {"list": {"rows": [
  {"id": "01", "title": "01. Project report", "subtitle": "none", "icon": "report",
   "fields": [], "actions": [{"label": "Run", "function": "run_script", "icon": "play"}]},
  {"id": "02", "title": "02. Rooms on a level", "subtitle": "level, min area", "icon": "script",
   "fields": [
     {"id": "level", "type": "string", "title": "Level", "x-bimcraft": {"kind": "level"}},
     {"id": "min_area", "type": "number", "title": "Min area", "unit": "area", "default": 0}
   ],
   "actions": [{"label": "Run", "function": "run_script", "icon": "play"}]}
]}}}
```

- A row: `id` (1–64), `title`, `subtitle?`, `icon?`, `fields?`, `actions?`, `badge?`, `preview?`. Limits: 2000 rows; 32
  fields; 4 actions; `title` 200 and `subtitle` 400 characters; `preview` 128 KiB. `preview` is a PNG as a
  `data:image/png;base64,…` URI (at most 128 by 128 pixels, drawn 24 points square before the title and cached) or a
  short file name drawn as text beside the icon; a missing or damaged picture falls back to the icon.
- `fields` — the same subset of the schema as `params` (`boolean`, `integer`, `number`, `string`, `enum`, `level`,
  `library`, `selection`, `length`, `area`, `volume`, `angle`, `path`) with `default`, `minimum`, `maximum`, `title`,
  `description`, `required`. The host draws a form when the row is expanded; the values live in the window's memory.
  `fields` may differ from one answer to the next (a plugin may declare them in the script it just re-read): a row whose
  array changed gets a new form, the values of the fields whose `id` is still there are carried over, and a new field
  starts at its `default`. A row whose array is the same keeps its form and the values typed into it.
- An action calls a function of **this** plugin with `{"row": "<id>", ...the field values}`; one call is one undo
  step. A foreign function is dropped with one line in the log. During the call the panel shows "Running…" and
  disables the buttons; an error or a limit works as with any function.
- The row's first action (`actions[0]`; for Scripts, Run) is drawn **in the row itself, on the right**, without
  expanding; the others (`actions[1..]`; for Scripts, Check in debug) are in the expanded part, under the fields. The
  order of actions therefore decides what is available straight away; the answer schema doesn't change.
- An action's `icon` is optional: without it (or with an unknown name) the button is drawn **without an icon**, words
  only. Scripts' actions carry no icons.
- Rows are refreshed by `on_open`, the Refresh button and after an action; typing and expanding don't call the
  plugin. Each of those reads the rows' `fields` afresh, so a field added to or removed from a row appears or goes
  without reopening the panel, and the values typed into the fields that remain are kept.
- `list` is interactive; `table` remains read-only.

### Icons

`icon` is a name from the host's set: `code`, `script`, `settings`, `play`, `refresh`, `folder`, `report`, `list`,
`table`, `document`, `search`. The field exists on `Function`, `Panel`, `Widget::Button`, on a list's row and action,
and on `Manifest` (the tab/rail). By default: functions and panels use `code`, rows and actions have no icon. An
unknown name in a static manifest is a load failure listing the allowed ones; in a list row it is a log line and a row
without an icon. The Settings button is always drawn with the `Icon::Settings` gear. Static icons are only this
whitelist, with the theme's colours and sizes; a list row's small `preview` picture is the only arbitrary image a
plugin may put in a panel.

### Plugin settings

```json
"settings": {
  "title": "Scripts",
  "description": "Where the debug scripts are and which set the panel lists.",
  "fields": [
    {"id": "mode", "type": "string", "title": "Scripts",
     "enum": ["debug", "embedded"], "default": "embedded"},
    {"id": "folder", "type": "string", "title": "Scripts folder",
     "x-bimcraft": {"kind": "path", "folder": true},
     "visible_when": {"field": "mode", "equals": "debug"}}
  ],
  "scripts": {"extensions": ["py"], "catalog": "scripts.json", "max_files": 200, "max_bytes": 262144}
}
```

The host draws the window from `fields` (the same fields as the parameter form); a `path` with `folder: true` opens
the system's folder picker, and `enum` is a drop-down list. The fields follow the `fields` array's order, not the
alphabetical order of ids. `visible_when: {"field": "mode", "equals": "debug"}` shows a field only while another
field has that value: a hidden field is neither drawn nor checked (an empty or unavailable folder doesn't stop
`embedded` from being saved), but its saved value stays in `state.json` and returns when the field is shown again. A
condition naming an unknown field leaves the field visible and writes one line to the plugin log. `visible_when`
affects `settings.fields` only, not a function's `params` and not a `list` row's fields.
A field may also be a **button** — `{"type": "button", "id": "license", "label": "Licence…", "function": "license"}`
— which runs one of the plugin's functions instead of holding a value. Its only keys are `type`, `id`, `label`,
`function` and an optional `icon` from the host's set; `default`, `enum`, `minimum`, `maximum`, `required` and
`visible_when` are refused, and `function` must name a function this plugin declares (in its manifest or its `describe`
answer), otherwise the plugin fails to load with that reason. A button takes part in the ids' uniqueness and a window
has at most 8 of them. The buttons are drawn above the fields; pressing one first saves the values the form holds (as
Save does, with the same path check) and then runs the function through the ordinary plugin call, so its report opens
in its own window. A button is never a value: nothing about it is written to `state.json`.
The plugin's `link` from `describe` (or the manifest, ABI ≤ 3) is drawn in the window's header, between the
description and the buttons, as a link that opens the address in the browser; only an `http`/`https` address is
clickable, anything else stays plain text. It is not a field and is never sent or saved.
The values are the user's and live in `state.json` under
`"plugin_settings": {"<id>": {"folder": "…", "mode": "debug"}}`; the project and `settings.json` are untouched.
With `settings` present, the host adds one **Settings** button with a gear to the plugin's ribbon (no plugin function
is needed for it) and the same button in Manage > Plugins. A plugin whose functions are all declared `ui: "panel"` or `ui: "dialog"`
still gets a ribbon tab — with the manifest's name and icon — so the Settings button is visible; if the plugin is
already present in another tab, a second one is not created. The window: Save/Cancel, a path check (exists, is a
folder, can be read) and the warning "Debug scripts run as code; the folder is read-only.".
A plugin reads the values through `bimcraft.settings()` — an object or `{}`; the values are never written to the log.
Saving the Settings window only writes `state.json`: a plugin's commands read the settings and the scripts folder when
they are called, so palettes are not rebuilt and an open panel doesn't flicker; new values are seen by the next call
without a restart and without re-registering the commands.

### Debug scripts folder

An ABI 3 guest with the `files` permission and a chosen folder gets two imports — read-only, that folder only:

- `bimcraft.scripts_list()` → `{"files":[{"name":"01_project_report.py","size":1234}]}`;
- `bimcraft.scripts_read(name)` → the file's text.

Only `*.py` and `scripts.json` from `settings.folder` are allowed, one level deep, without `..`, absolute paths or
symlinks; `max_files`/`max_bytes` come from `scripts`. An error is a `PermissionError` and a log line. Without the
`files` permission or the folder, the imports answer `PermissionError`. Other folders are unavailable, and the
language's file builtins remain forbidden. An optional `scripts.json` describes the catalog:

```json
{"scripts": [
  {"file": "01_project_report.py", "title": "Project report", "presets": []},
  {"file": "02_rooms_on_a_level.py", "title": "Rooms on a level",
   "presets": [{"id": "level", "type": "string", "x-bimcraft": {"kind": "level"}},
               {"id": "min_area", "type": "number", "unit": "area", "default": 0}]}
]}
```

Switching `mode` and changing the folder take effect on the next `on_open`/Refresh — no rebuild of the release is
needed. Debug scripts are compiled at runtime; they need the ordinary budget of 500 million fuel (plus the 30-minute
batch emergency guard).

## ABI 4: the plugin describes itself

An ABI 4 `plugin.json` is minimal: `id`, `version`, `name`, `abi`, `module`, and `permissions`/`update` when it asks
for them. `description`, `author`, `license`, `link`, `icon`, `settings`, `panels` and `functions` are refused there;
they come from the plugin.

Before any command is registered, the host calls `bimcraft_run("describe", {})` once. The call has **no session**: a
model command, a file, the update channel and the scripts folder are unavailable, while `info` and `log` work. Its
budget is small — 50 M fuel and **0 commands** — with the usual memory and reply limits.

The answer is an object:

```json
{
  "description": "…", "author": "…", "license": "…", "link": "…",
  "icon": "script",
  "settings": {"title": "…", "description": "…", "fields": [ … ], "scripts": { … }},
  "panels": [ … ],
  "functions": [ … ],
  "error_hints": {"fuel": "Raise \"Call fuel budget, M\" in Settings, or reduce the work per call"}
}
```

`settings` (which may be `null`), `panels` and `functions` are required keys; the four metadata fields, `icon` and
`error_hints` are optional. An unknown key is refused. `error_hints` maps stable sandbox failure kinds (`fuel`,
`timeout`, `reply`, `memory`, `trap`, `module`, `host`) to short one-line English hints (at most 240 characters, no
Markdown or control characters): when the host stops a call with that kind, its popup error appends `; hint: <text>`
after the usual error report, so a plugin can say what to do even when the guest was halted and could not answer. The host validates the answer by the same rules as a manifest — `Settings::check`,
each panel and widget, each function and its parameters, icons from the host's set, unique ids and the limits — and
merges it into the manifest. A missing answer, bad JSON or any failed check leaves the plugin failed with that reason
and no panel or commands; the window shows it as a broken plugin. The call changes no model, makes no undo step and
writes no file.

ABI 1–3 are unchanged: they have no `describe`, and their full manifest is read as before. An ABI 4 plugin on an older
host is refused with the old host's "host ABI 4" message.

## ABI 5: network, storage, the installation's id and host failures

An ABI 5 `plugin.json` is an ABI 4 one plus `net` when it asks for it: `id`, `version`, `name`, `abi`, `module`,
`permissions`, `update` and `net`. The plugin still describes its interface from `describe`, and `describe` knows nothing
of `net`: the hosts come from the manifest, which the user reads before allowing them.

A plugin reaches the network only through hosts it declares, and only while a person allows it:

```json
{
  "permissions": ["net"],
  "net": {"hosts": ["api.billing.example.org"], "methods": ["POST"]}
}
```

- `hosts` — one to four plain lower-case DNS names (letters, digits, `-`, `.`), with no scheme, port, path, login,
  wildcard, underscore or IP address; each label 1–63 characters, the whole at most 253.
- `methods` — `GET`, `POST` or both, each once; an empty list means `GET`.
- The block and the permission are declared together, as `update` and its feed are. A manifest of ABI 1–4 that names
  `net` is refused by its version: "a plugin of ABI 4 can't ask for `net`: make it `abi: 5` and build it for the newer
  host".

Five imports are ABI 5's alone. Each answers ordinary JSON in the guest's memory, with no envelope: a refusal is
`{"error":{"code":"…","message":"…"}}` and doesn't fail the call, while bad JSON or a limit of the sandbox is the call's
error, as everywhere.

`http` takes `{"method":"POST","url":"https://…","headers":{"content-type":"application/json"},"body":"…"}` and answers
`{"status":200,"headers":{"content-type":"…"},"body":"…"}`. The host checks, in order: the user's grant (`net_denied`),
the method (`net_method`), the URL (`net_host`: HTTPS only, no login, no fragment, the default port at most, and a host
exactly one of the manifest's), the headers (`net_header`: only `content-type`, `accept` and `authorization`; `host`,
`cookie`, `user-agent`, `content-length` and `connection` are the host's), the body (`net_body`: at most 64 KiB, POST
only), and the budgets (`net_budget`: 3 requests a call and 60 an hour per plugin). A request takes at most 15 seconds
(`net_timeout`) and its answer is at most 256 KiB (`net_size`); a TLS failure is `net_tls`. A `3xx` is not followed — the
plugin sees the status and decides — and a `4xx`/`5xx` is an ordinary answer. Where the window has no network (the CLI,
the MCP server, Flatpak, `BIMCRAFT_NO_UPDATE_CHECK`), the answer is `net_unavailable` and no request goes out. The log gets
one line a request — method, host, path without its query, status, bytes and milliseconds — and never the body, the
`authorization` header or the query.

A plugin's storage is not a permission: every ABI 5 plugin has one, in `<plugins>/.data/<id>/storage.json`, a folder beside
the plugins that reading the folder skips and removes when the plugin is gone. A key is `[a-z0-9._-]{1,64}`, a value up to
8 KiB of UTF-8, the whole at most 64 KiB and 256 keys (`storage_key`, `storage_value`, `storage_full`). A write replaces
the file whole — a temporary file beside it, then a rename — and a file that doesn't parse is read as an empty storage with
one line in the log. A missing key answers `{"value":null}`, and removing one that isn't there `{"ok":true}`. Manage >
Plugins shows "Plugin data: N KiB" and "Clear plugin data", which deletes the storage and the installation's id, never the
plugin.

`instance_id` is 128 bits from the system's random source, 32 lower-case hex characters, made on the first ask and kept in
`.data/<id>/instance`: stable across calls and restarts, containing nothing of the machine, and new after the data is
cleared. A folder that can't be written falls back to one id for the session, with a warning in the log.

`host_id` is the BIMCraft installation's id, not the plugin's: 32 lower-case hex characters, kept in
`<config>/host.json` (`{"v":1,"host_id":"…","source":"os-hash|random"}`) beside `favorites.json` and `update.json`,
never in a plugin's data folder. It does not change when a plugin's data is cleared, the plugin is removed or updated,
another plugin is installed or `BIMCRAFT_PLUGINS` points elsewhere. When the system gives a stable installation id
(Linux `/etc/machine-id` or `/var/lib/dbus/machine-id`, Windows `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid`,
macOS `IOPlatformUUID`), the id is the first 16 bytes of SHA-256 over `"bimcraft-host-id-v1\0"` and that normalized
id; otherwise it is 128 random bits from the system's random source. The raw system id is never sent to a plugin or
logged. A valid `host.json` wins so the id does not depend on the system id being available on a later version. If the
configuration folder can't be written and there is no system id, the host uses a random id for the session and
`host_binding` is `false`, with one warning in the log; a system-derived id or a cached one is bound across restarts.

The host's trusted clock backs `info.now`: `<config>/clock.json` keeps `{"v":1,"high_water_unix_ms":…}` (also
`boot_id` and `uptime_s` when the platform offers them, as Linux's `/proc/sys/kernel/random/boot_id` and `/proc/uptime`
do). The effective time is the greatest of the system clock, the process's monotonic clock and the saved high-water
mark; moving the system clock back leaves time advancing monotonically from the mark, moving it forward follows it,
and a restart in the same OS boot adds the uptime that passed while the app was closed. The mark is written
atomically at most every 30 seconds while it grows and on a normal exit. `trusted_clock` is `true` when the mark can
be written; a read-only configuration sets it to `false` with one warning, while time still does not go back within
the process.

The storage key `host.errors` is reserved for the host. When an ABI 5 plugin's call stops inside the sandbox — out of
fuel, a trap, the call's memory or table limit, the 30-minute batch guard, a module that fails to start or an export
with the wrong signature, a reply that isn't JSON, is malformed or too large, or another host failure — the host adds
one record to that key: `{"id":"hf_…","at":<unix seconds>,"function":"…","kind":"fuel|trap|memory|timeout|module|reply|host","message":"…"}`.
The message is a short fixed English summary (for example `all fuel consumed`, `wasm trap`, `batch exceeded 30 min`,
`reply is not JSON`, `module has no exported memory`); raw errors, command parameters, project or level names, paths
and `it stopped at` steps never enter the journal. The plugin's own `bimcraftError` and the user's cancellation are
not recorded, and ABI 1–4 plugins have no journal. The value is a JSON string
`{"dropped":0,"items":[…]}` with at most 32 records and 8 KiB; when it overflows the oldest records are removed and
`dropped` grows. Writes merge with `storage.json` atomically, keep the other keys and the 64 KiB quota, and a storage
that is read-only or full only gets one warning and never changes the call's error. A plugin reads and clears the key
with its ordinary `storage_get("host.errors")` and `storage_remove("host.errors")`; the host only adds records.

The user grants `net` in Manage > Plugins, where the hosts are listed with "Allow network access"/"Revoke network
access": the plugin can reach those hosts and no others while it is allowed, and revoking takes effect on the next call. A
host a new version adds is a new permission, so the update waits for the user, as a new `files` does. Some plugins use
the network to verify their licence at least once a day; without the permission or a connection they stop working, but
the decision to stop is the plugin's, not the host's.

## ABI 6: text files in the plugin's own data folder

An ABI 6 plugin with the `files` permission granted by the user gains four host imports for UTF-8 text files inside its
own data folder (`<plugins>/.data/<id>/`), never the debug scripts' read-only folder or the rest of the disk:

| Import | Request | Answer |
|---|---|---|
| `bimcraft.file_read` | `{"path": "out.ded"}` | `{"ok": true, "text": "..."}` |
| `bimcraft.file_write` | `{"path": "out.ded", "text": "..."}` | `{"ok": true}` |
| `bimcraft.file_list` | `{"path": ""}` (or a subfolder) | `{"ok": true, "entries": [{"name", "dir", "size"}]}` |
| `bimcraft.file_exists` | `{"path": "out.ded"}` | `{"ok": true, "exists": true}` |

Paths are relative to the plugin's data folder: absolute paths, `..`, symlinks and escapes are refused with
`permission_denied`. `host_info().data_dir` gives the exact absolute path of that folder (native separators, no trailing
separator) whenever ABI 6 and `files` are active; otherwise the key is `null`. A script can print the real location of
the file it wrote instead of guessing the plugins folder. One file is at most 8 MiB and one call moves at most 32 MiB (`file_too_large`); the host never
creates subfolders for a plugin (`parent_missing`), and existing files may be overwritten when the plugin names them
explicitly. A dry run never writes files. `host_info().file_io` is `true` when the host speaks ABI 6 and the user
granted `files`, so a plugin can check it before calling. ABI 1–5 modules cannot import these functions.

## Dialog answers: a modal list from a function (`plugin_dialogs`)

A function's answer may carry a top-level `dialog` object (or `null`, the same as leaving it out): a modal window
with a title, an optional message and a list of rows whose actions call functions of the same plugin. It works from
every call path — a ribbon button, Find, a Settings button, a panel function, a background batch or a dialog action
itself — alongside any `panel`/`report`/`next`/`refresh` the same answer carries. The host says it draws dialogs with
`"plugin_dialogs": true` in `bimcraft.info` (see above); an older host leaves the field out, so a plugin checks it and
keeps using its panel list fallback. The field and `dialog` are extensions of ABI 5: no new import, manifest key or
publish step is needed. A function declared `"ui": "dialog"` in its manifest or `describe` answer has no ribbon button
(the four `ui` values are `ribbon`, `both`, `panel` and `dialog`); it is called from a dialog action, a panel button
or the Settings window.

```json
{"dialog": {
  "title": "Choose component",
  "message": "Library: /path/to/08_components_by_area",
  "tone": "info",
  "search": true,
  "empty": "No components in the library folder",
  "rows": [
    {"id": "roof_tile_clay", "title": "Roof Tile Clay", "subtitle": "300 x 200 mm | generic | roof_tile_clay.bimf",
     "icon": "script", "badge": null, "preview": "data:image/png;base64,iVBORw0KGgo…",
     "fields": [], "actions": [{"label": "Place", "function": "pick_component"}]},
    {"id": "__back__", "title": "Back to scripts", "subtitle": "Cancel choosing a component", "icon": "refresh",
     "fields": [], "actions": [{"label": "Back", "function": "cancel_picker"}]}
  ]
}}
```

- `title` is required, 1–200 characters; `message` is optional, at most 4096 characters; `search` is optional
  (default `true`; the search field is shown when there is more than one row); `empty` is optional, at most 400
  characters (the localized "No items" when absent or empty); `rows` is required, 0 to 2000 rows. A row has the same
  shape and limits as a panel `list` row (`id` 1–64 characters, `title`, `subtitle?`, `icon?`, `badge?`, `preview?`,
  `fields?`, `actions?` up to 4, plus dialog-only `preview_large?`), and its `id` is unique within the dialog. An unknown key, wrong type, over-limit
  value, duplicate `id` or row outside the panel's limits refuses the whole dialog with one line in the plugin log;
  the other keys of the answer are still handled.
- `tone` is optional and one of `info` (the default and the neutral look), `warning`, `error` or `success`; `null` is
  the default. The window shows a warning/error/success tone with its own accent, symbol and label (not only colour);
  an unknown name or another type refuses the dialog. `link` is optional (`null` or absent is no link): an object with
  exactly `url` (required) and `label` (optional). `url` is an absolute `http://` or `https://` address of 1–2048
  characters with a host and no spaces or control characters; `javascript:`, `data:`, `file:`, `ftp:`, relative paths
  and other schemes refuse the dialog. `label` is trimmed, 1–120 characters with no control characters (an empty one
  is no label: the button shows the URL). An extra key or bad value refuses the whole dialog with one line in the
  log. The link is a main button beside Close; only the user's click opens it in the system browser and closes the
  window (the plugin isn't called). Showing the dialog, `Close`, Escape and the corner's × never open it.
- For a notice, `rows` may be empty and `search` false: the window then shows the title, message, tone, Close and the
  link button, with no search field and no "No items"/`empty` line. A non-empty list whose filter matches nothing
  still shows `empty`/"No items" as before. Older plugins without `tone`/`link` keep the same window; an older host
  without `dialog_tones`/`dialog_links` in `host_info` must not be sent the new fields.
- `icon` names the host's icon set; an unknown name replaces it with the default icon and logs a line. An action's
  `function` must be a function of the same plugin: an unknown function is dropped with one line in the log, and a
  row whose actions were all dropped stays without buttons. `preview` is a PNG as `data:image/png;base64,…` (at most
  128 KiB and 128 by 128 pixels, drawn 24 points square and cached like a panel list row), or a short file name drawn
  as small text beside the icon; a broken picture falls back to the icon.
- `preview_large` is a dialog row's optional larger picture under its form: a PNG as `data:image/png;base64,…` of at
  most 128 KiB and 256 by 256 pixels, drawn in a 96×64 point box with a **Preview** caption. It leaves the 24 point
  `preview` beside the title unchanged. A broken or over-limit URI logs one line in the plugin log and leaves that row
  without the picture; the rest of the dialog still opens. Panel `list` rows do not accept `preview_large`.
- `filter` is an optional dialog-level object `{"used_only": true|false}` (or `null`): when present, the header shows
  a local **Used only** checkbox beside the search field. Rows carrying `"used": false` (a dialog-only boolean, absent
  by default) are hidden while it is checked. Toggling the checkbox filters the rows in the same open dialog without
  calling the plugin, replacing the dialog or losing expanded rows, unsaved form values, search text or scroll position.
  Panel `list` rows do not accept `used`.
- `keep_open_actions` is an optional dialog-level array of at most 32 function names of this plugin: when one of
  those buttons is pressed, the window stays open while the function runs (through the panel's background path or
  directly), and a `dialog` answer from that call replaces it in place with `focus_row` preserving the expanded row.
  Other actions close the window while they run, as before.
- `focus_row` is an optional dialog-level row id (1–64 characters) for redrawing an open dialog from the same plugin:
  that row stays expanded, the search text is kept when the new dialog also has `search: true`, and the row's unsaved
  field values are carried into the new form's defaults when the new field schema doesn't set a different `default`
  explicitly. An id that isn't one of the new dialog's rows is ignored; older dialogs without `focus_row` still close
  all rows on replacement.
- The window is a modal 680 points wide with its title, message, local search, scrolling rows and Close (× and
  Escape close it). Typing filters the rows by `title`/`subtitle` locally without calling the plugin; Escape first
  clears a non-empty search. A row shows its preview or icon, title, subtitle, badge and first action on the line;
  clicking the title expands it for its `fields` form and remaining actions. A field the form refuses keeps the
  window open, expands the row and shows the message under the form.
- An action closes the dialog and calls `plugin:<this plugin>:<function>` with `{"row": "<row id>", ...the row's form
  values}`. One call is one transaction and one undo step. When the dialog came from a panel call (including a
  background row action or `run_script` batch), the host remembers that panel and runs the action through the panel's
  background path: `@progress`, Cancel, `next` batches, refresh and the source panel's update stay; the action still
  runs when the panel is closed. A dialog opened from the ribbon, Find, Settings or another dialog's action runs
  through the ordinary function path. The action's answer follows the same rules and may open a new dialog, a report
  or update the panel.
- One dialog is active at a time: a new `dialog` answer replaces the open one. Closing with ×, Escape or Close calls
  nothing. If the plugin is unloaded or switched off while the dialog is open, the window closes without a call and
  one line is written to the plugin log; a new or opened project drops it with the report.

## The panel answer schema

A function's answer is the ordinary envelope `{"ok": true, "result": {...}}`; `result` may carry `report` (a dialog
opens), `panel` and/or `dialog` (the modal list described above):

```json
{"panel": {
  "values": {"level": "Level 1"},
  "text": "3 rooms, 42.5 m²",
  "table": {"rows": [["Level 1", "42.5"], ["Level 2", "18.0"]]},
  "list": {"rows": [{"id": "01", "title": "01. Project report", "icon": "report"}]},
  "badge": "5",
  "error": null
}}
```

- Every field is optional: only what is sent is updated.
- `values` — widget values by `id`; an unknown `id` is ignored with one log line.
- `table.rows` — up to 2000 rows, up to 32 cells per row; a cell is a string, number, `true`/`false` or `null`; a
  string longer than 1024 characters is cut.
- `list.rows` — the rows of a `list` widget (ABI 3): up to 2000 rows, 32 fields and 4 actions each, and an optional
  `preview` up to 128 KiB (a small PNG data URI or file name); details above.
- `dialog` — an optional `{title, message?, tone?, link?, search?, empty?, rows}` modal described in "Dialog answers";
  `null` or absent changes no dialog, and a broken value is one line in the plugin log while the other keys still apply.
- `error` — a red line at the bottom of the panel; it doesn't roll back what was already done.
- `badge` is accepted for compatibility but is **not shown**: a plugin cannot put its own number or state into the
  panel's name.
- A bad answer (not an object, an unknown type, exceeding a limit) is one line in the plugin log and in the status
  line; the panel keeps its last good content, and the call itself counts as successful.

## Panel boundaries

A plugin doesn't call `ui.*` and doesn't draw an arbitrary interface; there are no HTML/webview or JS panels, no
network and no loading panels from the internet, no calling another plugin's functions from a panel, no "after every
model command" reactivity (that is a future ABI), no icons of its own beyond a list row's small `preview` picture (a
panel has the common `Icon::Code`), and a
panel's values are not stored in the project file. Links in labels and text are not made clickable; widget values are
not written to the log.

## Building a plugin (the SDK)

A plugin is a separate `cdylib` with its own `[workspace]`, so it doesn't join the BIMCraft workspace. In the plugin's
folder it is built and placed beside `plugin.json`:

```sh
rustup target add wasm32-unknown-unknown
cargo build --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/<crate name>.wasm plugin.wasm
```

The crate:

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
bimcraft-plugin-sdk = { path = "path/to/cloned/BIMCraft/crates/plugin-sdk" }
serde_json = "1"
```

```rust
use bimcraft_plugin_sdk::{Value, execute, info_log};

fn summary(_: &Value) -> Result<Value, String> {
    let rooms = execute("elements", &serde_json::json!({"category": "room"}))?;
    info_log("counted the rooms");
    Ok(serde_json::json!({"rooms": rooms["count"]}))
}

bimcraft_plugin_sdk::export! { "summary" => summary }
```

`export!` declares the functions and exports `bimcraft_run`, `bimcraft_alloc` and `bimcraft_free`. In
`crates/plugin-sdk` is the workspace's only `unsafe`: reading linear-memory pointers at the guest ABI boundary; the
host, the core and the interface have no `unsafe`.

There is no public sample plugin in the repository: all an author needs is the manifest above, `export!` and the code
that calls commands. The SDK build is checked in CI on the test fixture `crates/plugin/tests/sample-plugin` (it reads
the rooms' areas, writes a note with one command and returns an error on a project without rooms); its module is not
stored in the repository, and the test `crates/plugin/tests/sample.rs` runs the built one. Without the build the
tests are skipped with the build command; in CI a skip counts as a failure.

### Example: a wall elevation with a depth band

The "Wall Elevations" plugin (TZ-029.2) puts an elevation 2 m from a wall and wants to see only that wall and a small
margin behind it. The core offers no way to cut the model by depth other than a view's `near`/`depth`, and `elements`
returns `curtain_wall` on each wall so the plugin can skip a curtain wall (`include_curtain: false`):

```rust
use bimcraft_plugin_sdk::{Value, execute};
use serde_json::json;

fn wall_elevations(_: &Value) -> Result<Value, String> {
    let walls = execute("elements", &json!({"category": "wall", "limit": 40}))?;
    let mut made = Vec::new();
    for wall in walls["elements"].as_array().into_iter().flatten() {
        if wall["curtain_wall"] == json!(true) {
            continue;
        }
        let view = execute("elevation", &json!({
            "on": wall["id"],
            "at": [0, 0],          // a point beside the wall, on its side
            "near": 0,             // from the view's line: the default
            "depth": 2150,         // and 150 mm behind the wall
            "name": format!("{} - elevation", wall["type"].as_str().unwrap_or("Wall"))
        }))?;
        made.push(view["id"].clone());
    }
    Ok(json!({"views": made}))
}
```

`near` is optional: its absence and `null` mean 0, the view's line. `depth` is the band's far boundary, and `null` or
absence means there is none. `crop` cuts the view along the line and by height and doesn't change the band.

## Measurements

On the development machine (Linux x86-64, release):

- the `bimcraft-cli` release binary is 33,121,456 bytes; 1,177,673 bytes (≈1.15 MB) of it are the symbols of
  `wasmi`/`wasmparser` — that is the interpreter's cost.
- a plugin module is about 80 KB (built with `opt-level = "s"`, `lto`, `strip`).
- starting `bimcraft-cli commands` over 200 runs: 1.37 s without plugins and 1.91 s with one 82 KB plugin, that is
  about 2.7 ms to read, check and compile one plugin (with the file cache warm).

The interpreter is `wasmi` 2.0.5 (MIT OR Apache-2.0), pure Rust; the dependency pulls in no C or system libraries, so
it builds on every target, including riscv64 and Flatpak. The host keeps no global state: plugins affect neither the
model nor the speed of commands when there are none.

## Plugin updates

A plugin can check for and install its own updates without getting the network or files: the host touches the network
and the disk. (An ABI 5 plugin may also reach its own declared hosts, by the `net` permission above; the update channel
never hands it a URL, a file or a socket.) The network exists only in the BIMCraft window (`Plugins::load_online`): the CLI and the MCP server read
the plugins folder without it, and there both functions answer with the error
`only the desktop app reaches the network`. With `BIMCRAFT_NO_UPDATE_CHECK` set, and in Flatpak, the window has no
network either. The `update` permission is granted **only by a person** in Manage > Plugins, is off by default, and
turns on automatic installation of new versions along with it (one "Enable automatic updates" switch; "Automatic
updates: on/off" is shown beside it). A warning beside the plugin says that it will be able to replace its own code
without further questions.

A manifest declares a feed exactly when it asks for the permission:

```json
{
  "permissions": ["update"],
  "update": {
    "feed": "https://example.org/demo/latest.json",
    "public_key": "ed25519:BASE64_32_BYTES"
  }
}
```

- `feed` — `https` only, without a login or a fragment; an empty string is allowed for a local build and means "no
  feed".
- `public_key` — the publisher's Ed25519 key, 32 bytes in base64. The key is pinned on the first install (TOFU) in
  `state.json` beside the permission; a key change stops the automatic path and asks the user again.
- A permission without an `update` block, a block without the permission, an `http` address and a key of the wrong
  length are manifest load failures. Older BIMCraft builds reject the unknown `update` permission: that is
  deliberate, because a self-updating plugin must not load where updates are not checked.

### The feed

```json
{
  "schema": 1,
  "plugin": {"id": "demo", "abi": 1},
  "version": "0.3.0",
  "released": "2026-11-18",
  "notes": "What changed, short.",
  "module": {
    "url": "https://example.org/demo/demo-0.3.0.zip",
    "sha256": "64 hex digits",
    "size": 762000
  },
  "signature": "ed25519:BASE64"
}
```

The signature is computed over the canonical JSON form of every field except `signature`, in the example's order
(`schema`, `plugin.id`, `plugin.abi`, `version`, `released`, `notes`, `module.url`, `module.sha256`, `module.size`,
then the optional `public_key`), with ordinary JSON string escaping. The key is the installed manifest's
`update.public_key` or the one pinned in `state.json`; a rotation is announced by a `public_key` field in the feed and
still needs consent. An unsigned feed is installed only with the "Allow unsigned plugin updates" setting (off by
default) and with a question on every install.

The checks run in order, and any refusal leaves the previous version in place:

1. the `update` permission is granted;
2. the feed is at most 64 KiB, the JSON is valid, and `schema` = 1;
3. the signature is valid and the key matches the pinned one (or is the announced rotation);
4. `plugin.id` and `plugin.abi` are the installed plugin's and the host's;
5. the version differs; a downgrade is only a rollback;
6. the archive is at most 32 MiB, and its size and SHA-256 match the feed;
7. the ZIP is unpacked into a temporary folder: `plugin.json` at the root, the module path inside the folder, with no
   absolute paths, `..`, symbolic links or files the manifest doesn't declare;
8. the archive's manifest passes the ordinary check, and its `id`, ABI and version match, with the same feed;
9. new permissions (such as `files`) or a new key stop the automatic path and ask.

### Host functions and the window

Two imports were added to the sandbox; a module that doesn't declare them is unchanged:

| Import | Signature | Purpose |
|---|---|---|
| `bimcraft.update_check` | `() -> i64` | check the feed and return `current`, `available`, `released`, `size`, `notes`, `host`, `key` |
| `bimcraft.update_apply` | `() -> i64` | install the available version after consent |

The answer is the same envelope as `execute`'s: `{"ok": true, "result": …}` or `{"ok": false, "error": "…"}`. Without
the permission both functions answer `the plugin is not allowed to update itself`. The URL comes only from the
installed manifest — a plugin cannot pass its own address. The check is cached for an hour in a session, the manual
button is allowed at most once a minute, and at BIMCraft's start the feeds are visited once; there is no timer. When
automatic updates are on for a plugin ("Automatic updates: on"), start not only checks the feed but installs the new
version itself — without pressing "Check for update" and "Update now". The "Update now" button is enabled only after
an explicit "Check for update", so it installs exactly what the user has just checked. In the confirmation the window
shows every reason for the question (a key or feed change, new permissions, an unsigned feed, a downgrade), and
"Install" installs only the archive shown: if the feed offers something else by then, the install is refused. A
signature that matches only the key from the feed itself (there is no key in the manifest and nothing is pinned) does
not count as a signature: such a feed goes as unsigned.
The automatic path at start is still stopped by a key change, new permissions (such as `files`), an unsigned feed and
the "Ask before every plugin update" setting: then the install waits for a decision in the window.

An install is atomic: the archive is unpacked into `.update-<id>-…` inside the plugins folder, the current folder is
renamed to `<id>.backup-<date>-<time>`, and the new one takes its place. A failure puts the old folder back; no more
than one update runs at a time (the `.update.lock` file). The service folders `.update-*` and `<id>.backup-*` are
skipped when the plugins folder is read: a backup holds the same `plugin.json` but is not a second plugin with the
same `id`. `state.json` is not rewritten by the `id` key, so the disabled state and permissions survive an update. Up
to 3 backups are kept (a setting); the window has "Check for update", "Update now" and "Roll back", and a version
history. After an install the running app reads the folder again and loads the new module, so the new version runs on
the next call without a restart; its commands and palettes are registered anew. If it didn't load, the reason is in
the log, and the backup stays.

`state.json` gains `update` (the pinned key and `update_confirmed`), `updates` (up to 50 records of `id`, `from`,
`to`, `at`, `sha256`, `host`, `by`) and `settings` (ask before every install, unsigned feeds, local addresses, the
number of backups).

## Version 1 to 6 boundaries

A plugin declares a ribbon and palettes, but doesn't draw its own interface; there is no loading of plugins from the
internet and no marketplace (updates go only through the feed declared in the manifest); there are no reactive
plugins ("after a command" events) until change notifications appear in the ROADMAP; there is no plugin data storage
in the project file. ABI 1/2 gain no new imports or fields. ABI 3 adds panel `search`/`list`, icons from the host's set,
the Settings window and reading the chosen scripts folder. ABI 4 adds `describe`: the plugin supplies its metadata,
Settings, panels and functions from code, while `plugin.json` keeps only what the host needs to find and run the module;
the answer is read once, without a session, and checked by the manifest's rules. ABI 5 adds the `net` permission — HTTPS
to the declared hosts, with the user's grant, an allowlist, sizes, time and budgets — a sandboxed storage of its own and
a stable installation id; ABI 6 adds UTF-8 file reads and writes inside the plugin's own data folder under the `files`
permission (`host_info().file_io`). There is no WebSocket, SSE, upload, arbitrary host, redirect to another host, plain
HTTP, non-standard port, background request or access to arbitrary files, the project, `state.json` or another plugin's data. None of
them gives arbitrary UI, HTML/webview, windows of its own, arbitrary static icons, a clock, random numbers or "unlimited"
limits. A function's `dialog` answer and `host_info().plugin_dialogs`, `dialog_links` and `dialog_tones` are optional
extensions of ABI 5 with no new imports: a plugin checks the flags and falls back to its panel list or a plain dialog
on an older host. `host_info().elements_options`, `box_hits`, `room_dimension_plan`, `door_dimension_plan`,
`building_dimension_plan`, `building_dimension_axes`, `luxcore_render`, `host_id`, `host_binding`, `trusted_clock`, `plugin_failures`
and `now.monotonic_ms` are extensions of the same kind: a plugin checks them and keeps its earlier calls when they are
absent. There is one budget: 500 million fuel and 5000 commands per batch; the batch emergency guard is 30 minutes.
