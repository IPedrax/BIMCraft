# Architecture plan

The plan for BIMCraft as an open-source BIM authoring tool that follows the Revit workflow without sharing any of its
content: a clean-room, pure-Rust building information modeler, driven by people at the desktop and by agents through
the CLI and MCP. What the code does today is in the [README](../README.md); the order of the work is in the
[ROADMAP](../ROADMAP.md); the rules every change follows are in [CLAUDE.md](../CLAUDE.md). This document is the map of
the whole: the layers, the data model, the command architecture, and the constraints that shape every decision.

## 1. Vision and principles

Model a building the way the established BIM tools do — levels, walls, hosted doors and windows, floors, rooms,
columns, stairs, roofs that know about each other — then draw plans, sections, elevations and a 3D view from the one
model, lay them out on sheets, and exchange IFC. Every action is a command, so agents drive the engine exactly as the
UI does.

The principles, in the order they decide disputes:

1. **Never crash.** No panics on hostile input; every command is checked and rolled back on failure.
2. **Everything is a command.** New behaviour is a new command or parameter with a test, reached identically from the
   CLI, scripts, MCP and the desktop.
3. **The core has no UI.** `bimcraft-core` depends on no toolkit, so front ends stay swappable.
4. **The UI is thin.** It reads the model and changes it only through `Session::execute`.
5. **Validate in one place.** `Model::check` runs after each command; the engine rolls back when it fails.
6. **Clean room.** No Autodesk content, no assets extracted from `.rvt`/`.rfa`; public specifications only for
   formats (see [rvt-provenance.md](rvt-provenance.md)).
7. **Test first.** The failing test, then the code; outputs (pixels, STEP entities) are what is asserted.

## 2. Layers

```text
apps/bimcraft        the desktop app (egui); startup, logging, graphics fallback
apps/bimcraft-cli    the CLI, the MCP server (stdio), mcp --connect to a running desktop, PyAddins
crates/ui-egui       the thin egui shell over the core: ribbon, panels, canvas, context menus
crates/core          bimcraft-core: the model, the commands, the engine, rendering, export, IFC
crates/i18n          message lookup, PO compilation, cargo i18n extraction tools
crates/update        the updater (GitHub releases) — one of three crates allowed on the network
crates/assistant     the AI chat providers — the second; the core never depends on it
crates/cowork        Co-Work transport (LAN, host/guest by code) — the third
crates/plugin        WASM plugin sandbox, host ABI 1
crates/plugin-sdk    the SDK a plugin is built with
crates/pyaddins      the user's Python scripts
crates/dwg           the DWG bridge (DXF through acadrust, in a child process)
crates/rvt           the Revit file reader, Apache-2.0 only, fenced; the core never depends on it
```

Dependency direction is strict: the apps depend on the crates below them, never the reverse. Only the desktop app
reaches the network, and only through `update`, `assistant` and `cowork`; a test reads every manifest to keep it that
way. `crates/rvt` sits outside the core's dependency graph entirely.

## 3. The data model

- **Elements** live in `Model` (`crates/core/src/model.rs`): walls, floors, roofs, columns, stairs, runs (beams,
  pipes, conduits), rooms, hosted families, and the rest, each with geometry worked out from its parameters.
- **Ids and GUIDs** (`ids.rs`): every element, library entry (types, materials, families, phases, …) and part has a
  six-digit display id and an immutable GUID; anything that points at something holds the GUID. A GUID is also the
  element's IFC GlobalId. This is the foundation for linking, Insert from File, worksharing and agents referring to
  things reliably.
- **The library** (`library.rs`): types, materials, families, parameters, filters, view templates, phases and design
  options as entries with their own ids and GUIDs.
- **The file** (`files.rs`, `bimc.rs`): a `.bimc` project is compact JSON (or zipped), with a `format` version.
  Older files are migrated on open; newer ones are refused with a clear message; fields this version doesn't know
  are left out of an open and listed (`left_out`), while commands stay strict (`deny_unknown_fields`).
- **Conventions**: millimetres; x east, y north, z up. Project units and language change only what is shown, typed and
  printed; files, JSON and commands stay in millimetres and the core's messages stay English.

## 4. The command architecture

`ALL` in `crates/core/src/commands.rs` is the single catalogue: every command has an id after the established tool's
name, a shortcut, a params doc written for agents, and a JSON `run`. `Session::execute` (`engine.rs`) is the only way
anything changes the model — CLI, scripts, MCP, plugins and the desktop all go through it. The session wraps every
command in `catch_unwind`, validates with `Model::check`, and restores the model on failure; `script {atomic: true}`
runs a group all-or-nothing as one undo step. Undo/redo is a log of changes over structurally shared storage.

This is what makes agents first-class: the same command a click runs is a JSON call over MCP, with a params doc an
agent can read, and a test that sweeps hostile parameters (`hostile_params_never_panic_or_break_the_model`).

## 5. Geometry and rendering

- **Plan geometry** (`geom.rs`, `walls/`, `sketch.rs`, `curves.rs`, `triangulation.rs`): constrained Delaunay
  triangulation exact on a 0.01 mm grid; wall axes, faces, mitred caps and joins; sketches solved into outlines and
  holes.
- **Solids** (`csg.rs`, `family.rs`): CSG for voids via bounded, depth-limited BSP; families swept/turned into forms.
- **2D views** (`render.rs`, `font.rs`, `sheet.rs`, `pdf.rs`): plans, ceiling plans, sections and elevations as display
  lists drawn to SVG, PNG or a canvas, with our own stroke lettering; sheets lay views, schedules and notes out and
  export to PDF.
- **3D view** (`view3d.rs`): a software rasterizer with picking, plus a GPU path (`view3d/gpu.rs`); section boxes,
  work planes, the axis triad, drag handles.
- **Export** (`export/`): each format behind one trait — IFC4/IFC2x3, STEP, DXF, glTF/GLB, PDF, CSV/XLSX/ODS — with
  page layout, naming templates and tests.

## 6. Exchange and interoperability

- **IFC** (`ifc.rs`, `import.rs`, `ifc/`): IFC4 export and IFC2x3 by turning the IFC4 writer; import of every element
  measured from its geometry, including advanced B-reps; `ifc_survey` counts a file without its names.
- **CAD** (`dxf.rs`, `cad.rs`, `crates/dwg`): DXF from the public reference; DWG bridged to DXF in a child process.
- **Other**: STEP (`step.rs`), glTF/OBJ as families (`mesh_in.rs`), point clouds (PTS/XYZ/PLY/LAS/E57), PDF placement,
  and Revit files read only under the fence in [rvt-provenance.md](rvt-provenance.md).

## 7. Extensibility and collaboration

- **Plugins** (`crates/plugin`, `plugin-sdk`): WASM sandbox, host ABI 1, with limits, permissions and the command
  bridge; the core only keeps a registry of external commands.
- **PyAddins** (`crates/pyaddins`): the user's Python scripts with forms and runs, in a process of the user's Python.
- **Co-Work** (`cowork.rs`, `crates/cowork`): host/guest sessions on the LAN by join code; the host's model streams
  deltas to guests, a guest's command runs on the host, and each person undoes their own edits.
- **Assistant** (`crates/assistant`): the AI chat, provider chosen by the user, key given by the user; only what the
  user sends leaves the machine.

## 8. Performance and scale

The target is the benchmark of [performance.md](performance.md): a large tower edited at interactive speed on a
mid-range laptop. The direction is the [spatial core](spatial-core-plan.md): the model is the only truth, everything
derived from it (joins, rooms, geometry, plan fragments, quantities, checks) is a cached result that records what it
read, so an edit invalidates only what touched what changed. The full from-scratch computation stays as the test
oracle: random command sequences are compared against it, and any difference is a bug. Memory reads of a file are
budgeted against what the machine has free (`memory.rs`).

## 9. Safety and quality gates

- Workspace lints deny `unwrap`/`expect`/`panic!`/`todo!`/`unsafe` outside tests; parameters, files and MCP input are
  treated as hostile (finite, in range, capped).
- Every pull request runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` on Windows, Linux and macOS, plus an IfcOpenShell job and shell/action linting.
- The `agent_docs` test keeps the agent documentation layered and under its word budget.
