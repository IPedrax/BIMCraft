# BIMCraft: instructions for agents

BIMCraft is a clean-room, pure-Rust BIM application following the Revit workflow, modeled on
[storytold/cadcraft](https://github.com/storytold/cadcraft) (the AutoCAD one). Milestone 1, the headless engine with the CLI
and MCP server, and milestone 2, the egui desktop app, are done. What works: [docs/status.md](docs/status.md); what's missing: [ROADMAP.md](ROADMAP.md).

## Rules

- **Never crash.** No `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` or `unreachable!` outside tests (the workspace
  lints deny them), and no `unsafe`. Parameters, files and MCP input are hostile: check that numbers are finite and in range,
  and cap sizes (`MAX_POINTS`, `MAX_TEXT`, `MAX_COORD`); a whole file read is held to the memory the machine has free
  (`memory.rs`), since running out of it is a crash nothing catches. `Session::execute` runs every command under
  `catch_unwind` and restores the model on any failure; `hostile_params_never_panic_or_break_the_model` sweeps every command.
- **Everything is a command** (`ALL` in `crates/core/src/commands.rs`): an id after Revit's tool name, a Revit-style shortcut,
  a params doc written for agents, and a JSON `run`. The CLI, scripts and MCP all go through `Session::execute`, so new
  behaviour is a new command or parameter, with a test.
- **Every element has an id and a GUID** (`ids.rs`), as Revit's ElementId and UniqueId: the id (six digits from 100000) is for
  people and may change when an element comes in from another file; the GUID never changes, and anything that points at an
  element holds it. Library entries (`library.rs`: types, materials, families, phases, …; ids down from 999999) and parts
  (`HasPart`) have both too. Everything new follows this standard: what to register where is in
  [crates/core/CLAUDE.md](crates/core/CLAUDE.md#ids-and-guids).
- **A file is read kindly, a command strictly.** The model's types keep `deny_unknown_fields`, so a misspelled key in a
  command's params is an error. `Model::read` leaves out of a file what this version doesn't know (`lenient.rs`) and `open`
  lists it as `left_out`; a file of a newer `format` is refused. A change an older version would misread bumps `FORMAT` and
  adds a step to `Model::migrate`.
- **Validate in one place.** Commands build elements; `Model::check` validates the whole model after each command and the
  engine rolls back when it fails. New rules go there, with an error that says what to fix.
- **Documentation is English.** Docs under `docs/`, `README.md` and elsewhere are English; Russian only where asked.
- **No code values in code.** A standard's, utility's or practice's number is a building code's rule in `data/codes/`,
  with its source; Rust holds the method, physics and caps ([building codes](docs/areas/building-codes.md)).
- **Clean-room.** Never copy Autodesk content: no families (`.rfa`), templates, icons, help text, or anything from inside
  `.rvt` files; a reader may read a user's file, it never bundles or extracts assets for the project. Formats come from
  public specifications (IFC4 is ISO 16739). A format with no public specification (Revit's `.rvt` and `.rfa`) may be read
  only under the fence in [docs/rvt-provenance.md](docs/rvt-provenance.md): the code is `crates/rvt`, Apache-2.0 only
  because it holds code ported from rvt-rs, `bimcraft-core` never depends on it, and every module and format finding
  there names its source. Assets are original or openly licensed; the lettering of drawings is drawn in code (`font.rs`), the exceptions being
  IBM Plex under the OFL, the interface's font and one text types letter notes in (`assets/fonts`, read by `text.rs`;
  `NOTICE` and each OFL.txt go in every package), and PDFium's Foxit fonts (BSD-3, `NOTICE`) for a placed PDF's text (hayro), and SCOWL's word lists (`NOTICE`), which Check Spelling reads; a text type may also name a font the user's system has, read where it is and never bundled or copied into a project.
- **The core has no UI.** `bimcraft-core` must not depend on a UI toolkit, so front ends stay swappable.
- **The UI is thin.** `crates/ui-egui` reads `session.model` and changes it only through `Session::execute`, never by editing
  the model. Logic any front end needs (what a plan shows, what's under the cursor) belongs in the core: the canvas draws
  `render::draw` and picks with `Drawing::pick`. UI behaviour is tested with egui_kittest: clicks at model points
  (`BimApp::screen`), buttons by label, keys (`crates/ui-egui/src/tests.rs`).
- **Only the desktop app reaches the network, and only for these.** [`crates/update`](crates/update/CLAUDE.md): GitHub's
  releases, checked at start unless the user turned it off; and, through [the plugin sandbox](crates/plugin/CLAUDE.md), the
  HTTPS feed and archive of a plugin the user allowed to update, at start and when asked. [`crates/assistant`](crates/assistant/CLAUDE.md):
  the AI provider the user chose, once they have given a key and sent a message; what it reads of the open project goes with
  it. [`crates/cowork`](crates/cowork/CLAUDE.md): the host or guests the user chose, by a code or an address, never a server;
  discovery stays on the LAN. [`crates/geofetch`](crates/geofetch/CLAUDE.md): OpenStreetMap's buildings, map and elevation tiles and a plant's picture when
  asked for, never by a plugin or a Co-Work guest. Only the updater, the assistant and geofetch use `ureq`. The core, the CLI
  and the MCP server depend on none of the four (they link the updater through the sandbox, with no network), and a test reads
  every manifest. The 3D mouse on Linux reads spacenavd's Unix socket, which is this
  machine's own. What comes from the network is hostile, and no test reaches it.
- **Test first.** Write the failing test, watch it fail, then write the code. Drawings and IFC are tested through their output:
  pixels of the PNG, entity references in the STEP file.
- **Keep the agent docs layered.** This file stays short: the rules, the checks, the conventions and a map of the modules. A
  feature's detail lives in `docs/areas/<area>.md` or the nearest crate's `CLAUDE.md`, never here.

## Before you finish

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```


## Looking at the result

After a change, look at what it makes, as the area says. How to do it for each kind of result is in
[docs/areas/looking-at-results.md](docs/areas/looking-at-results.md): the desktop in its three
looks (a screenshot, without a display), drawings, the 3D view, schedules, sheets as PDF, IFC out and in. For Revit files see
[docs/areas/revit-import.md](docs/areas/revit-import.md); for the packages, [docs/areas/packaging.md](docs/areas/packaging.md).

## Conventions

Millimetres; x east, y north, z up. A project's units (`Model::units`, `units.rs`) change only what's shown and typed:
drawings, schedules and the desktop format lengths with `Units::length` and areas with `Units::area`, and read typed
lengths with `Units::parse`; files, JSON and every command stay in millimetres. A project's language (`Model::language`,
`language.rs`) is what its drawings print and what new names come in: the core passes the English word through
`Language::word`. The desktop's words go through `lang::t`, `lang::tf` and `lang::tc`. After changing words the app
shows, run `cargo i18n update` (markers and catalogs: [translations](docs/areas/translations.md)). The core's messages stay English, because agents read them.
The selection and the right-click menu are the model's, every view's alike ([the desktop](docs/areas/desktop.md#the-selection-and-the-right-click-menu)).

## Module map

One line per module: what it owns. Its write-up is in `docs/areas/`.

`crates/core` (`bimcraft-core`; its own notes: [crates/core/CLAUDE.md](crates/core/CLAUDE.md)):

- `commands.rs`: every command (`ALL`): what the CLI, scripts and MCP run; `catalog/` (its search), `schema.rs`, `capabilities.rs` ([agents](docs/areas/agent-catalog.md)). `engine.rs`: `Session`, which runs them (rollback, undo). `bridge.rs`: the control port's protocol, which the window and `mcp --connect` share. `cowork.rs`: what Co-Work needs of the engine ([Co-Work](docs/areas/cowork.md)).
- `central.rs`, `central/borrowing.rs` ([worksharing](docs/worksharing-agents.md)).
- `model.rs`: the model: elements, types, `Model::check` and the queries on it. `ids.rs`: element ids and GUIDs. `library.rs`: types, materials and families as entries with ids and GUIDs. `names.rs`: what names them; `used_by.rs`: who, in a refusal.
- `rehost.rs`: [opening and component rehosting](docs/areas/families.md). `ceilings.rs`: [slopes](docs/areas/levels-walls-roofs.md#sloped-ceilings). `dormer_cut.rs`: [dormer cuts](docs/areas/levels-walls-roofs.md#dormer-cuts).
- `model/roof_join.rs` follows roof joins and clips each roof to its host's remaining slopes.
- `doors.rs`: generated sectional and roller doors ([families](docs/areas/families.md)).
- `walls.rs` (`walls/index.rs`): wall axes, faces, mitred caps, outlines; `walls/compound.rs`: compound walls' cores at square corners; `walls/slant.rs`, `walls/profile.rs`: slanted, profiled walls; `walls/{sweeps,sweep_ends}.rs`, `walls/sweeps/reveals.rs`, `fascia.rs`, `fascia/starters.rs`, `gutter.rs`, `downspout.rs`, `soffit.rs`: sweeps, reveals, eaves. `skeleton.rs`: the straight skeleton (roofs by footprint). `stairs.rs`, `ramps.rs`, `railings.rs`: stairs, ramps, railings. `codes.rs` (`codes/`): [building codes](docs/areas/building-codes.md), five disciplines, the data in `data/codes/`. `areas.rs`: [area plans](docs/areas/area-plans.md). `steel.rs`, `quantities.rs`: steel list, cut plan, member quantities ([quantities](docs/areas/quantities.md)). `takeoff.rs`: material takeoffs ([quantities](docs/areas/quantities.md#material-takeoff)). `rebar.rs`: bars: lengths, weights, tubes. `reinforce.rs`: bars by rules for a host. `rebar_detail.rs`: a member's sets of bars and its detail drawing ([rebar detail](docs/areas/rebar-detail.md)). `runs.rs`: beams, pipes, conduits and the other straight runs. `member_axis.rs`, `member_shape.rs`: slanted columns, curved beams, end cuts. `glue.rs`: a strip footing glued to the wall over it. `profiles.rs`, `steel_library.rs`: steel sections and the standard sizes; `segments.rs`: columns' and beams' kinds, segments, finishes ([structure and MEP](docs/areas/structure-and-mep.md#columns-and-beams-types-three-kinds-and-segments)). `geom.rs`: plan geometry. `align.rs`: pickable alignment edges and the motion between lines. `alignment.rs`: smart snapping's guides. `standards.rs` (`standards/ua.rs`): technical standards (NBR–JIS, UA) and the types and title block they own ([views and graphics](docs/areas/views-and-graphics.md)). `snap.rs`: where a picked point lands. `sketch.rs`: sketches solved into outlines and holes (floors, ceilings, roofs, shafts). `curves.rs`: lines' shapes, split and joined. `chain.rs`: Tab's tangent chains. `draw.rs` (`draw/crossing.rs`): the Draw panel's shapes, Trim/Extend. Areas: [levels, walls and roofs](docs/areas/levels-walls-roofs.md), [structure and MEP](docs/areas/structure-and-mep.md). `triangulation.rs`: constrained Delaunay triangulation, exact on a 0.01 mm grid ([shape editing](docs/shape-editing.md)). `overlay.rs`: regions cut.
- `memory.rs`: what reading a file may take of memory, a budget from what's free, checked as the reader goes;
  whether the machine swaps (`SwapWatch`). `progress.rs`: a long command's progress and Cancel. `bimc.rs`: a project's zip.
- `scope_box.rs`: [scope boxes](docs/areas/scope-boxes.md), and the grids, levels and views following them. `annotation_crop.rs`: annotation crops.
- `revisions.rs`, `revisions/systems.rs`: [revisions](docs/areas/revisions.md) and their systems; `schedule/register.rs`: a sheet list's Revision Register.
- `site.rs`: property boundaries ([property boundaries](docs/areas/property-boundaries.md)); toposolids:
  `model.rs`, `site/*.rs` ([site](docs/areas/site.md), [planting](docs/areas/planting.md), [LandXML](docs/areas/landxml.md)).
- `background_grid.rs`: view-owned canvas lattices, rotated drawing and grid snapping. `drawing_plane.rs`: a section's or an elevation's drawing plane, its points and the references dimensions measure there ([the desktop](docs/areas/desktop.md)).
- `handles.rs`: the handles a selected wall or column has in a 3D view: where they stand, the command a drag makes, how it would stand meanwhile ([the desktop](docs/areas/desktop.md)).
- `workplane.rs`: what the 3D view draws on: its work plane (a level, a reference plane, a surface or three points, at any angle) and the face under the cursor. `triad.rs`: the 3D view's axis triad, its picks and turns. `transfer.rs`: an element's settings handed to another ([copy and paste](docs/areas/copy-paste.md#settings-alone)). `hosting.rs`: hosted components, reference planes ([families](docs/areas/families.md#where-the-code-lives)).
- `render.rs`: plans (a display list to SVG and PNG, and picking); `render/regions.rs`: region compositing; `render/surfaces.rs`: elevation patterns; `render/hidden.rs`: projected edges under a cut; `render/under_roofs.rs`: parts of lines under slabs and roofs; `render/lit.rs`: what shows of a line, to light it; `render/dimensions.rs`: dimensions, as their types say. `dims.rs`: dimension types and the Dimension tool. `dims3d.rs`: dimensions in 3D views. `placing.rs`: temporary dimensions. `constraints.rs`: locked and equal dimensions, kept. `view3d.rs`, `view3d/*.rs`: the 3D scene, its software rasterizer and picking ([modules](docs/areas/views-and-graphics.md#the-3d-scenes-modules)). `gltf.rs`: the scene as glTF (.glb). `sheet.rs` (`sheet/kept.rs`: placed views' frames, kept), `pdf.rs`, `pdf_in.rs`: sheets and sheet types, their PDF, placed PDFs. `family/title_block.rs`: title block families, what labels letter. `font.rs`: our own lettering. `text.rs`: text types, their fonts (the system's, IBM Plex and our lettering), a note's formatting runs and its layout; `text/system.rs`: the system's fonts, listed; `text/thai.rs`: Thai's marks placed; `text/paragraphs.rs`: a note's lists and indents; `text/{flow,paste,find,spell}.rs`: notes carried on in others; Word's paste; Find/Replace; spelling. Area: [views and graphics](docs/areas/views-and-graphics.md).
- `graphics.rs`: Visibility/Graphics, view filters and templates (`Look`). `pen.rs`: line weights as pens and the project's Line Weights, widths on paper (paper space and model space: [views and graphics](docs/areas/views-and-graphics.md)). `styles.rs`: Object Styles, each model category's pens cut and seen. `lines.rs`: line patterns, line styles and detail lines; `lines/make.rs`: made from lines. `fills.rs`: fill patterns, filled region types and filled regions; `draw_order.rs`: draw order; `fills/make.rs`: a pattern made of lines drawn; `fills/{lock,side}.rs`: laid patterns; `pat.rs`: PAT files. `groups.rs`, `groups/`: model groups and detail groups, their members kept to their types after each command, Edit Group, and repeating details ([groups](docs/areas/groups.md)). `array.rs`: [arrays](docs/areas/arrays.md). `schedule.rs`, `ready_made.rs`, `key_tables.rs`: schedules ([schedules](docs/areas/schedules.md)); `table.rs`: tables, legends and note blocks on sheets and views; `xlsx.rs`: a one-sheet workbook. `selection.rs`: Filter on a selection, by category or parameter. `scale.rs`: Scale (RE). `phasing.rs`: phases and design options ([phasing](docs/areas/phasing.md)). `massing.rs`: what an element made from a mass remembers ([masses](docs/areas/massing.md)).
- `export/`: the export engine, which `export` and `save` go through: each format behind one trait (`export/formats/`), pages laid out (`page.rs`) and linked (`links.rs`), file names from templates (`naming.rs`) ([export](docs/areas/export.md)). `printset.rs`, `publish.rs`, `ods.rs`, `ifc/v2x3.rs`: print and publishing sets, OpenDocument, IFC2x3. `browser.rs`: [browser organization](docs/areas/desktop.md#the-project-browsers-organization). `starting_view.rs`: Starting View.
- `geo.rs`, `geo/places.rs`, `map.rs`, `osm.rs`, `osm/indoor.rs`, `shell.rs`: OpenStreetMap's buildings, their insides and shells ([geofetch](docs/areas/geofetch.md), [OSM](docs/areas/osm-import.md)).
- `link.rs`: linked models, other projects' built elements drawn in, never edited; `link/manage.rs`: Manage Links; `elevation.rs`: elevations looking at a picked edge; `elevation_types.rs`, `level_heads.rs`: spot/level labels; `headings.rs`: section/elevation types and headings; `underlay.rs`: view underlay; `view_range.rs`: a plan's view range and zones; `orient.rs`: Orient to View ([views and graphics](docs/areas/views-and-graphics.md)).
- `dxf.rs`: DXF drawings read from the public reference. `cad.rs`: the drawings a project holds, and how an import colours, pens and dashes them ([CAD import](docs/areas/cad-import.md)). `mesh_in.rs`: OBJ and glTF read as families ([families](docs/areas/families.md#imported-3d-models)).
- `family.rs`, `family/*.rs`, `csg.rs`, `fixtures.rs`, `favorites.rs`, `shared_parameters.rs`: families, their checks, solids cut from solids, starter fixtures, favorites, shared parameters ([modules](docs/areas/families.md#where-the-code-lives); [annotation](docs/areas/annotation-families.md); [detail items](docs/areas/detail-items.md); [code](docs/areas/model-by-code.md)). `texture.rs`, `paint.rs`: textures and paint.
- `curtain.rs`, `curtain/surface.rs`: curtain walls, curved and slanted faces ([curtain walls](docs/areas/curtain-walls.md)).
- `parameters.rs`, `parameters/table.rs`: project parameters' kinds, scopes and types' values, `.bimparams` dictionaries, and parameter tables read and written (CSV, .xlsx) ([parameters](docs/areas/parameters.md)). `project_info.rs`: the project's information (Revit's Project Information), which title blocks and IFC read. `classification.rs`: classification tables and the AI step's brief ([classification](docs/areas/classification.md)).
- `adaptive/`: adaptive families ([each module](docs/areas/adaptive-families.md)).
- `assets.rs`, `bima.rs`: the Asset Manager, `.bima` files ([assets](docs/areas/assets.md)). `family_library.rs`: [the family library](docs/areas/family-library.md). `family_parts.rs`: a family's planes and faces dimensions measure to ([views and graphics](docs/areas/views-and-graphics.md)).
- `files.rs`: BIMCraft's file extensions: `.bimc` projects, `.bimb` backups, `.bimt` templates, `.bimf` families, older ones still read ([packaging](docs/areas/packaging.md)).
- `ifc.rs`, `import.rs`, `step.rs`: IFC export, import, the STEP files they use ([grid exchange](docs/areas/ifc-exchange.md)); `import/shapes.rs`: turned and swept solids and advanced B-reps ([IFC import](docs/areas/ifc-import.md)); `ifc/classes.rs`: IFC4's element classes, which a generic family from IFC exports as ([families](docs/areas/families.md)). `ifc/coverings.rs`: wall sweeps; `ifc/members.rs`: stacked members. `lenient.rs`: what a file holds that this version doesn't know, left out. `survey.rs`: `ifc_survey`, an IFC file counted without its names ([IFC import](docs/areas/ifc-import.md#what-a-file-holds-ifc_survey)). `cloud.rs`, `cloud/`: point clouds read (PTS, XYZ, PLY, LAS, LAZ, E57) and indexed for zoom ([point clouds](docs/areas/point-clouds.md)). `starters.rs`: [starter library](docs/areas/starter-library.md). `insert.rs`, `inquiry.rs`: Insert from File, Select by ID and IDs of Selection. `relevel.rs`: Change Base Level. `clipboard.rs`: Copy, Cut and Paste ([copy and paste](docs/areas/copy-paste.md)). `autosave.rs`: background snapshots. `units.rs`, `language.rs`: units and a project's language. `sample.rs`, `sample/`: the sample house and the benchmark towers. `component_geometry.rs`: family geometry reused in an operation.
- The spatial core ([plan](docs/spatial-core-plan.md); each module in [crates/core/CLAUDE.md](crates/core/CLAUDE.md)): `derived.rs`, `rooms.rs`, `shared.rs`, `bounds.rs`, `family/bounds.rs`, `ids/revisions.rs`, `view3d/update.rs`, `view3d/fragments.rs`, `oracle_tests.rs`, `crosscheck.rs`.
- `symbol_set.rs`: symbol sets, plan symbols `symbol_set` loads on demand (IEC 60617's, `data/iec-60617-symbols.json`; [families](docs/areas/families.md)).
- `materials.rs`, `ral.rs`, `standard_colors.rs`: [materials](docs/areas/materials.md). `priority.rs`: [material priorities](docs/areas/material-priorities.md). `material_use.rs`: what a selection is made of.
- `parts.rs`: [elements' parts](docs/areas/parts.md).
- The sizing and checking commands, each by its standard, a module each, listed in [structure and MEP](docs/areas/structure-and-mep.md#sizing-and-checking-commands); their rules are the project's building codes' MEP](docs/areas/structure-and-mep.md#sizing-and-checking-commands).
- `water.rs`, `reservoir.rs`: `water_size`, cold water by NBR 5626, and `reservoir_size`, its reservation. `plumbing.rs`: the fixtures library, a section of the plumbing code, which they and `drain_size` read.
- `routing/`: pipes', ducts', trays' and conduits' segments, sizes, preferences, ports, fitting contract, built-in fittings and solver ([routing](docs/areas/routing.md)). `network.rs`: one carrier's network, never stored. `irrigation/`: [irrigation](docs/areas/irrigation.md). `hangers.rs`, `ifc/hvac.rs`: [hangers, capacity and airflow](docs/areas/hvac.md).
- `panel_schedule.rs`, `sheet/panel.rs`: panel schedules, drawn on sheets.
- `electrical.rs`: the electrical settings: voltages, distribution systems, wire types, panels and circuits (the `voltage`, `distribution_system`, `wire_type`, `panel` and `circuit` commands; also rules of the electrical code; [structure and MEP](docs/areas/structure-and-mep.md)).
- `framing.rs`, `framing/*.rs`: wood framing worked out, never stored; `truss.rs`, `truss/*.rs`: [trusses](docs/areas/structure-and-mep.md#trusses); `timber.rs`: `timber_framing`, read and never built ([structure and MEP](docs/areas/structure-and-mep.md#wood-framing)).
- `coordinates.rs`: the Project Base Point, the Survey Point and the project's locations, and the transform to shared coordinates ([coordinates](docs/areas/coordinates.md)).
- `tests.rs`, `mep_tests.rs`, `structure_tests.rs`, `eberick_tests.rs`, `reinforce_tests.rs`, `autosave_tests.rs`: the engine driven through commands.

Plugins: [notes](crates/plugin/CLAUDE.md), [sdk](crates/plugin-sdk/CLAUDE.md), [area](docs/areas/plugins.md), one `unsafe`.

PyAddins, the user's scripts: [notes](crates/pyaddins/CLAUDE.md), [area](docs/areas/pyaddins.md); no project code.

`crates/ui-egui` (`bimcraft-ui-egui`, a thin shell over the core; notes: [crates/ui-egui/CLAUDE.md](crates/ui-egui/CLAUDE.md); areas: [the desktop](docs/areas/desktop.md), [shortcuts](docs/areas/shortcuts.md), [drawing an icon](docs/areas/icons.md)):

- Its module map, a line for each file, is in [crates/ui-egui/CLAUDE.md](crates/ui-egui/CLAUDE.md): a new module of the window adds its line there.

`crates/i18n` (`bimcraft-i18n`; [notes](crates/i18n/CLAUDE.md)): embedded lookup, build-time PO compilation and the
`cargo i18n` extraction, merge and validation tools. Area: [translations](docs/areas/translations.md).

`crates/geofetch`: [notes](crates/geofetch/CLAUDE.md), [area](docs/areas/geofetch.md).

`crates/update` (the updater; notes and its module map: [crates/update/CLAUDE.md](crates/update/CLAUDE.md); area: [updates](docs/areas/updates.md)).

`crates/assistant` (`bimcraft-assistant`, the AI chat, which the core never depends on; notes: [crates/assistant/CLAUDE.md](crates/assistant/CLAUDE.md); area: [the assistant](docs/areas/assistant.md)); its module map is in its notes.

`crates/cowork` (`bimcraft-cowork`, Co-Work's transport, which the core never depends on; notes: [crates/cowork/CLAUDE.md](crates/cowork/CLAUDE.md); area: [Co-Work](docs/areas/cowork.md)); its module map is in its notes.

`crates/dwg` (`bimcraft-dwg`, the DWG bridge, which the core never depends on; notes: [crates/dwg/CLAUDE.md](crates/dwg/CLAUDE.md); area: [CAD import](docs/areas/cad-import.md)): a DWG as the DXF the core reads, through acadrust (MPL-2.0, unmodified), in a child process of the app.

`crates/rvt` (the Revit file reader, Apache-2.0 only; notes: [crates/rvt/CLAUDE.md](crates/rvt/CLAUDE.md); area: [Revit files](docs/areas/revit-import.md)); its modules are in its notes.

`crates/ui-rune` (Rune, not shipped yet): [notes](crates/ui-rune/CLAUDE.md), [area](docs/areas/rune-ui.md), [tools](docs/areas/rune-ui-tools.md), [dialogs](docs/areas/rune-ui-dialogs.md), [properties](docs/areas/rune-ui-properties.md), [views](docs/areas/rune-ui-views.md), [families](docs/areas/rune-family-editor.md).

`apps/bimcraft` (the desktop: `main.rs`, `startup.rs`: the log and graphics fallback) and `apps/bimcraft-cli` (`main.rs`; `mcp.rs` the MCP server; `pyaddins.rs` PyAddins; `window.rs`: `mcp --connect`; `revit.rs`); notes: [apps/CLAUDE.md](apps/CLAUDE.md). More: `packaging/` (installers: [packaging](docs/areas/packaging.md)), `docs/` (design notes), `.github/workflows/` (CI on every pull request, the release).

## Keep the agent docs layered

This file holds the rules, checks, conventions and map, and stays under 3,000 words (the `agent_docs` test in `crates/core` fails past that). A feature's detail goes in `docs/areas/<area>.md`, or in the crate's `CLAUDE.md` when it concerns the whole crate, and the map names it. A feature adds its paragraph there, never here; a module adds a line to the map; an area's write-up moves with its code. Move text, never delete what is still true.
