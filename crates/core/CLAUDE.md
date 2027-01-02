# bimcraft-core

The model, the commands, and everything that draws or exports it: plans, the 3D scene, sheets, schedules, IFC. It has no UI
toolkit (a rule in the root `CLAUDE.md`), so a front end is a thin shell over [`Session`](src/engine.rs). The map of the modules
is in the root `CLAUDE.md`; the write-ups by area are in `docs/areas/`, which this file points at by task.

## Where a change goes

- **A feature is a command** (a new one, or a parameter of one): an id after Revit's tool name, a Revit-style shortcut, a params doc
  written for agents, a JSON `run`, in `commands.rs` (`ALL`). Its test drives it through `Session::execute`, as the CLI, scripts
  and MCP do. A command that makes an element returns what it made; one that changes the project goes through `Session::model_mut`.
- **A rule on the model** is a check in `Model::check` (`model.rs`), with an error that says what to fix. The engine rolls back
  when it fails, so a command never needs its own undo. Several commands that are one action go in `Session::transaction`: all or
  nothing, and one undo step (`script_atomic` is a script in one; `script_dry_run` runs one and takes it back, and says what it
  would have made, changed and removed).
- **A new kind of element** is a variant of `Element` and its arms in the places that match on it (`category`, `params`,
  `level_of`, `element_json`, copy and delete, IFC, import, the schedules' `OWN` table): the compiler lists them.
- **A section's or an elevation's type** is in `headings.rs` (marks, heading, numbering and lettering); `render.rs` draws it,
  `commands.rs` edits it through `section_type`/`elevation_type`, and `model.rs` stores its map and checks it.
- **Scripts can reference results**: `@name = command {params}` names a line; later whole-string values `@name`, `$last`,
  `$-2` use an earlier result's `id`, or a path such as `@walls.ids.0` reads a field. `engine::script_line` reads the same
  syntax for execution and control-port preflight. Expand parameters before calling `execute`, keeping validation,
  plugin permissions and read-only checks there. `tests/script_references.rs` covers public session and bridge flows.
  Expansion charges 128 bytes per value plus UTF-8 string/key bytes against 16 MiB per line before cloning, and limits
  depth to 128, including external replies. Keep reference diagnostics bounded; never print an entire earlier reply.
- **References hold GUIDs**, never ids (`ids.rs`, the root rules); library entries are named in memory and held by GUID in a file. The detail is in *Ids and GUIDs* below.
- **A change to what a file holds** that an older version would misread (not just a field it can do without) bumps `FORMAT` and
  adds its step to `Model::migrate`. `Model::read` leaves out what this version doesn't know (`lenient.rs` walks a file as the
  types would read it); a new element category goes in `lenient::element` too (a test names any missing).
- **A session may only read** (`Session::read_only`: the agents a window lets only read, `mcp --read-only`). `execute` refuses there what
  replaces the project (`REPLACES`), undo and redo, and a command given the project's own file as `path` or `save`; whatever else
  changed the project, its history or the phase and option it makes things in is taken back and refused. So a new command needs
  nothing for it, but one that writes a file takes its path as `path` or `save` (`read_only_tests.rs` sweeps every command).

## Ids and GUIDs

As Revit's ElementId and UniqueId. The id, six digits from `FIRST_ID` (100000) up, is what people, agents and schedules use, and
may be given anew when an element comes in from another file (`insert`, `Elements::insert_as`); the GUID is made once and never
changes. A copy is a new element: a new id and a new GUID. IFC writes the GUID as the GlobalId and reads it back.

- **Elements.** Anything that points at an element holds its `Guid`, never its `Id`: a new element kind lists its references in
  `visit_refs!` (`Element::refs_mut`), and new code finds elements by either (`Key`, `Model::same`, `Model::guid`). A command
  takes an element by id or GUID: `Guid` reads a number as the id it names, `Model::resolve` swaps it for the GUID after the
  command, and `Model::check` refuses one left over.
- **The library** (`library.rs`): each type, material, picture, family, parameter, view filter and template, phase, phase
  filter, option set and option is an `Entry` of `Model::library`, its id counting down from `LAST_ID` (999999) in the same id
  space. Code names entries as it always has; a file holds their GUIDs (`Model::to_json`, `names_from_file`). A new name
  reference goes in *Names* below; a new kind of entry in `Kind` and `library_names` (and
  `copy_definition` for Insert from File); a new rename calls `Library::renamed`. `Model::sync_library` (after every command)
  gives new entries theirs. A family's types and parameters are entries (`family: name`), so a component's type and instance
  values are GUIDs in a file; inside a family, its parts name its parameters as its formulas do.
- **Names** (`names.rs`): one list of every name the model holds of a library entry, each with who holds it
  (`Model::names_mut`; `Model::entry_names_mut` for one entry's). Renames, deletes, Purge Unused, the Asset Manager, Insert from
  File and project files all read it, so a new tool needs no code in any of them. A type says what it names in its own
  `names_mut`, which takes it apart in full: a new field doesn't compile until it says there whether it is a name. An element's
  names go in `Element::names_mut`, a setting's in `Model::names_mut`. A name added to something files already hold is
  `Slot::by_name`, since an older version can't read a GUID there. Then give `tests/library_names.rs` a row.
- **Parts** hold their own `id` and `guid` (`Layer`, `Form`, `Symbol`; the `HasPart` trait, listed in `Library::parts` by
  `parts_now`). An edit that gives a list again keeps them by place (`keep_parts`), a type's layers by what they are (`keep_layers`), a family's forms, planes, reference lines and
  sketch lines by what they say (`keep_known_parts`), as paint and dimensions name them; the sync gives new ones (and a copy, which
  holds another's, its own; the one that held it before keeps it). A new kind of part implements `HasPart` and goes in
  `parts_now`, `sync_parts` and `forget_parts`.

## Read by task

| Task | Read |
|---|---|
| Levels, walls, floors, roofs, ceilings, shafts, stairs | [levels, walls and roofs](../../docs/areas/levels-walls-roofs.md) |
| Building codes, their rules and checks (fast and spatial) | [building codes](../../docs/areas/building-codes.md) |
| Plans, sections, 3D, visibility and graphics, templates, scale and detail | [views and graphics](../../docs/areas/views-and-graphics.md), [performance](../../docs/performance.md) |
| Tags in sections and elevations: where they point, and what Tag All leaves out there (`tag_sight.rs`) | [the desktop](../../docs/areas/desktop.md) |
| Schedules and project parameters | [schedules](../../docs/areas/schedules.md), [parameters](../../docs/areas/parameters.md) |
| Windows joined into one, and the fields that read them (`window_units.rs`) | [schedules](../../docs/areas/schedules.md) |
| The parameters every project has: Type Mark, Comments, Manufacturer, Fire Rating, … (`type_mark.rs`) | [parameters](../../docs/areas/parameters.md#the-parameters-every-project-has) |
| Formulas that know lengths, areas and volumes (`schedule/reckon.rs`), a project's own tables looked up by a pick (`key_tables.rs`) | [schedules](../../docs/areas/schedules.md) |
| Sizes written as window and door tags letter them, 3⁰5⁰ (`size_text.rs`) | [schedules](../../docs/areas/schedules.md) |
| Tag types: what tags say and how they draw (`tag_types.rs`); tags that lose what they name find another (`tag_hosts.rs`); clear spots for tags, and the check of them (`tag_spots.rs`); views that tag what is drawn in them (`tag_drawn.rs`); tags of a layer or a face, saying its material (`tag_parts.rs`); keynotes: their tags, what holds a number and what follows the list (`classification/keynotes/tags.rs`) | [the desktop](../../docs/areas/desktop.md) |
| What a view's duplicate takes along (`duplicate.rs`) | [views and graphics](../../docs/areas/views-and-graphics.md#duplicating-a-view) |
| Elements' graphic overrides copied to others (`commands/overrides.rs`) | [views and graphics](../../docs/areas/views-and-graphics.md#copying-graphic-overrides) |
| Phases and design options | [phasing](../../docs/areas/phasing.md) |
| Parts of walls, floors, roofs, ceilings and components, layer by layer: their solids, quantities and conflicts | [parts](../../docs/areas/parts.md) |
| Masses and what they make | [masses](../../docs/areas/massing.md) |
| Families, forms, materials, textures, paint, favorites | [families](../../docs/areas/families.md) |
| Beams, columns, footings, pipes, conduits, fixtures | [structure and MEP](../../docs/areas/structure-and-mep.md), [disciplines](../../docs/disciplines.md) |
| Concrete, formwork and steel of a member, bar marks, the steel list, the cut plan, material takeoffs | [quantities](../../docs/areas/quantities.md) |
| A reinforced member's detail drawing (beam, column, footing, floor): sets of bars, tags, sections | [rebar detail](../../docs/areas/rebar-detail.md) |
| IFC export or import | [looking at the result](../../docs/areas/looking-at-results.md): the IfcOpenShell checks; [grid exchange](../../docs/areas/ifc-exchange.md) |
| Coordinates: base and survey points, locations, shared coordinates | [coordinates](../../docs/areas/coordinates.md) |
| OpenStreetMap buildings, their shells, fetching buildings | [OSM import](../../docs/areas/osm-import.md), [geofetch](../../docs/areas/geofetch.md), [masses](../../docs/areas/massing.md#building-shell) |
| Autosave and recovery | [autosave](../../docs/autosave.md) |
| The site: toposolids, toposurfaces, paths, stormwater (`site/`; a top's pieces found by place: `site/pieces.rs`; what a drag of a shape point would change: `shape_change.rs`), heights for flat contours (`site/flat.rs`), what may be built on a property (`site/limits.rs`, on `overlay.rs`: regions cut and joined) | [the site](../../docs/areas/site.md), [LandXML](../../docs/areas/landxml.md) |
| Planting: the plant library (`plants.rs`, made by `tools/plants/`), the project's plant databases, search and files (`plants/database.rs`, `exchange.rs`, `commands.rs`), a planting type's plant and its parameters (`plants/params.rs`), the generic plant families and a plant's shown size (`plants/generic.rs`, `growth.rs`), their plan symbols (`plants/symbol.rs`), their low-poly shapes in 3D views (`plants/lowpoly.rs`; tests in `low_poly_tests.rs`), planting areas (`site/planting.rs`), hedges (`site/hedge.rs`), creepers (`site/creeper.rs`; tests in `creeper_tests.rs`) and the planting schedule's rows (`plants/schedule.rs`) | [planting](../../docs/areas/planting.md) |

## Testing

- Filter while you work: `cargo test -p bimcraft-core <part of a name>`. A module's own tests carry its path, so `schedule::`,
  `view3d::`, `phasing::`, `graphics::`, `render::`, `library::`, `walls::` and `snap::` each run one area; the engine tests in
  `tests.rs`, `mep_tests.rs` and `structure_tests.rs` are named for what they check (`cargo test -p bimcraft-core tags`). They drive the engine through commands, as a front end drives it.
- The quick tier is every test but one: `cargo test --workspace -- --skip hostile_params_never_panic_or_break_the_model`. The core's
  share runs in about 25 seconds, the whole workspace's in a couple of minutes once built.
- That one, `hostile_params_never_panic_or_break_the_model` (`tests.rs`), sweeps every command with every hostile input and takes about a
  minute on twelve cores; its cost grows with the commands and the payloads. Run it before you finish (`cargo test --workspace`); CI
  runs it on Linux only, with the two random-edit oracles of the 3D scene (`view3d::update::tests::random_edits_*`): they check the
  model's logic, and were two thirds of the core's test time on Windows. A new command gets payloads with its real keys and a
  target in the sweep's base project (the detailing commands' are `detail_tests::sweep_payloads`, which also makes the base's
  detail lines, regions, group and Linework).
- Drawings and IFC are tested through their output (pixels of the PNG, entity references in the STEP file), not through the
  structures that make them.

## A trap: `String + &String`

Model by Code's Rhai brings `smartstring`, whose `impl Add<SmartString> for String` leaves `a + &b` (two `String`s) without
the one impl it inferred before, in this crate and every crate that links it: write `a + &*b` or `a + b.as_str()`.

## Working in the big files

`commands.rs`, `model.rs`, `import.rs` and the two `tests.rs` files are thousands of lines: find what you need with a search
(`edit("name"`, `fn name`), read the part, and anchor a scripted edit on text that is unique in the file: a doc comment is often
repeated. A new area's tests go in their own file or module, not on the end of `tests.rs`.

## The spatial core

The core caches what it works out from the model and keeps the whole computation as the oracle of each cache
([the plan](../../docs/spatial-core-plan.md), [performance](../../docs/performance.md)). Its modules:

- `derived.rs`: what elements point at, both ways, the walls by plan tile and height, components and runs by height band, the
  kinds a project has few of, components by level and plan tile, and each level's room plan, each schedule's table, each
  dimension's snap anchors, each level's outlines round its walls (area lines), each level's tags of no view and what tags of
  a type say and where they stand kept for the elements' state (a command's copy makes them again); and large tops' planes and
  triangulations, which an edit changes only where it touches. The lookup is brought up to date by what changed (`Model::lookup`). Walls with reveals cut (`grooved`) are kept by
  what went into the cut, compared whole, and shared by a model's copies.
- `model/roof_join.rs` refuses cycles and paths longer than 32 joins before cutting. `derived/roofs.rs` keeps each roof's heights and
  slab pieces (`Model::roof_heights`, `Model::roof_prisms_kept`) until that roof, any host along the chain, a level they
  use or a type changes. The model's copies share them. A pass that draws every roof reads these, never `roof_prisms`.
- `derived/creepers.rs`: each creeper's leaves, kept until the creeper or its type's leaves change ([planting](../../docs/areas/planting.md#creepers)).
- `walls/index.rs`: the walls and runs by plan tile and height, kept with the model (`Model::wall_index`) and brought up to
  date from the one before by what a command changed (`Index::updated`); in tests held to the index made of every element.
- `routing/ports.rs`: the ports of pipes, ducts, trays and conduits (runs' ends and components' connectors) by millimetre
  cell, kept with the model (`Model::ports`, keyed by the elements, the types, the codes and the families) and brought up to date by what a command changed (`Ports::updated`); in
  tests held to the ports made of every element. `routing::ports::dirty` is the joints an edit touched: what routing solves
  after a command, never a scan of the model ([routing](../../docs/areas/routing.md)). `routing/graph.rs`: one carrier's
  network (nodes, edges through fittings, groups, open ends, warnings), worked out on request; `network.rs` answers with it.
- `hangers.rs`: what a hanger holds and what holds it: its rod, worked out after the commands that reach it
  (`unsettled_hangers`, in tests held to working all of them out); `commands/hanger.rs`: `hanger`. `ifc/hvac.rs`: hangers,
  capacities and airflows in IFC ([HVAC](../../docs/areas/hvac.md)).
- `irrigation/`: irrigation pipes, a run category of the routing carrier `Pipe`: `irrigation/follow.rs`, a run following the
  ground at a depth (`Run::follow`, its ends and 3D line worked out from the ground, the runs a ground edit moves, its
  checks and fold warnings); `irrigation/drip.rs`, drip lines (`RunType::drip`, the code's `drip_lines`, a run's flow);
  `irrigation/head.rs`, a sprinkler's throw, arc and flow, its `Sector` and its check; `irrigation/starters.rs`, the sprinkler
  families, a type for each of the code's `sprinkler_heads`; `irrigation/coverage.rs`, what heads water of a piece of ground;
  `irrigation/symbol.rs`, heads' and valves' plan symbols at a size on paper, throw and coverage; `irrigation/boxes.rs`, a valve
  box's valves (`Component::in_box`), the step after each command that keeps their number and places (`keep`), and what doesn't fit (`tight`); `irrigation/zones.rs`, sources, valves, zones and what each pipe carries, worked out and kept (`Model::irrigation`); `irrigation/stands.rs`, heads and
  sources joined to the pipe they stand over; `irrigation/check.rs`, each zone against its source, velocity and pressure;
  `irrigation/colours.rs`, a view's irrigation by zone, valve, size or flow; `irrigation/runtime.rs`, how long each zone
  waters and the zone schedule's rows; `irrigation/commands.rs`, `sprinkler`, `coverage`, `valve`, `irrigation_check`,
  `irrigation_schedule` and `irrigation_size`
  ([irrigation](../../docs/areas/irrigation.md)).
- `routing/offered.rs`: the connectors a placed component offers a run, what a view marks and draws from
  ([routing](../../docs/areas/routing.md#connectors-of-a-component)).
- `routing/contract.rs`: the fitting contract (`Family::routing`), which `Family::check` holds a fitting family to by working it
  out at two sizes and two angles. `routing/starters.rs`: the built-in fittings for the four carriers, which keep it
  ([routing](../../docs/areas/routing.md#the-fitting-contract)).
- `routing/solve.rs`: the solver: each joint classified, its fitting selected by the preference and placed (tilted where its
  frame isn't level), runs split at tees, what doesn't fit warned of; `solve::keep` after every undoable command (engine,
  after `groups::keep`) over the dirty joints and their runs' far ends, held in tests to `solve_all` (nothing more to do).
  `routing/fitting.rs`: `Component::fitting` (`FittingOf`: the run each connector joins, `auto`, `kept_type`) and the cut
  ends a run is drawn, scheduled and exported between (`fitting::cuts`, `drawn`, `cut_length`), found through the lookup's
  referrers ([routing](../../docs/areas/routing.md#the-solver)). `commands/fittings.rs`: `fittings`, `fitting`, `cap_open_ends`.
- `routing/tools.rs`: what a front end draws with: a draw tool's preview (its command run on a copy), a fitting's `+`/`−`
  grips, the open ends Show Disconnects marks, a type's sizes and what a start point inherits. `commands/connect.rs`:
  `connect`, Revit's Connect Into ([routing](../../docs/areas/routing.md#the-desktop-drawing-with-fittings)).
- `routing/system.rs`: the system a run is of, its type's, its colour, and a type's insulation
  ([routing](../../docs/areas/routing.md#systems-and-their-colours)). `routing/shape.rs`: what a run and a tray's fitting look
  like in 3D by detail level: hollow, solid, a ladder, a line; the insulation's shell. `routing/draw.rs`: drawing in any view:
  what a click lands on, the height it starts at, the riser a changed offset makes
  ([routing](../../docs/areas/routing.md#drawing-in-every-view)).
- Auto-routing ([routing](../../docs/areas/routing.md#auto-routing-route-and-generate-layout)): `routing/astar.rs` A* on a
  grid of cells round a route's ends, obstacles grown by the run's half size and clearance, walls crossed at a cost, bends
  counted; `routing/layout.rs` Generate Layout's network, perimeter and intersections solutions. `commands/route.rs`:
  `route` and `generate_layout` (with `avoid`, a tree grown by the search), and the way `connect` takes.
- The pipe layer ([routing](../../docs/areas/routing.md#the-pipe-layer-slope-drainage-fittings-and-sizing-on-the-model)):
  `routing/dwv.rs` the plumbing code's fittings by direction (`fittings_by_orientation`) and least slopes (`pipe_slopes`);
  `routing/slope.rs` a pipe's fall, the least-slope check and `slope`'s re-grading; `routing/sizing.rs` a system's pipes as a
  tree from its start, sized by `water_size`, `drain_size`, `vent_size` and `storm_size` given `system`, and `apply`.
- The duct, tray and conduit layers ([routing](../../docs/areas/routing.md#ducts-trays-and-conduits)): `routing/carriers.rs`
  the codes' duct fittings (elbow ratios, transition angle), tray bend radii and conduit bend radii, a run's roll, a conduit
  landing on a tray (`landing`) and a conduit bent in the run (`bends`).
  `commands/pipe_layer.rs`: `slope` and those commands' system mode.
- Drawing and exchange ([routing](../../docs/areas/routing.md#in-plan-one-line-or-two-rises-and-drops-crossings)):
  `routing/display.rs` single or double line by detail level, rise and drop (`leaves`), the project's `routing_settings`
  (`Model::routing_settings`) and where a lower run breaks (`split`, `band`, `crossing`), drawn by `render::routed_runs`;
  `routing/exchange.rs` the model's ports and which are joined, written by `ifc::ports` and read back into a fitting's `joins`
  by `import.rs`; `routing::fitting::described` a fitting's Part, Size, Angle, System and Carrier for schedules (by carrier:
  `pipefitting`…). `commands/routing_display.rs`: `routing_settings`.
- `family/host_faces.rs` resolves the interior and exterior wall faces for door and window constraints.
- `column_schedule.rs`: the graphical column schedule: columns by place, their locations by the grid lines, its choices; `sheet/columns.rs` draws it ([schedules](../../docs/areas/schedules.md#graphical-column-schedules)).
- `rooms.rs`: rooms' boundaries, each level's found once for the model, its plan kept with `derived`. `rooms/unplaced.rs`: rooms not placed yet, added, placed and taken off their plans ([schedules](../../docs/areas/schedules.md#rooms-not-placed-yet)). `rooms/finishes.rs`: how much of each finish a room takes ([schedules](../../docs/areas/schedules.md#room-finish-quantities)). `shared.rs`: copy-on-write
  geometry definitions and allocation identities.
- `family/suggest.rs` finds parameter and function completions at the caret and filters out circular references.
- `opening_areas.rs`: the minimum clear cross section of a hosted opening for room daylight checks.
  `opening_areas/wall_depth.rs` measures depth between the wall faces and `opening_areas/passages.rs` finds connected cutters.
- `ids/revisions.rs`: runtime revision columns. `bounds.rs`: byte-budgeted conservative primitive bounds. `family/bounds.rs`:
  conservative form envelopes without triangulation.
- `opening_heights.rs`: how high a door or a window placed in a section or an elevation stands, and the neighbours it lines up with ([the desktop](../../docs/areas/desktop.md#doors-windows-and-components-in-sections-and-elevations)).
- `view3d/sight.rs`: how a view sees a line of the model (`Sight`), for the tools that pick an edge: a section's cut to what it shows.
- `material_use.rs`: what elements are made of, for the Materials window's marks and `materials_used`.
- `walls/run_on.rs`: where each layer of a wall ends at a join by its material's priority, for what `view3d/weave.rs` draws.
- `view3d/mend.rs`: the flat faces of a solid many cuts went through, made again from their outlines.
- `view3d/weave.rs`: what overlaps cut by its materials' priorities, for every view that draws solids
  ([material priorities](../../docs/areas/material-priorities.md)).
- `view3d/update.rs`: a scene brought up to date by what an edit changed. `view3d/patch.rs`, `view3d/gpu/patch.rs`: an edit's patch over a scene and its card mesh, drawn and picked over them until the scene is made whole ([3D acceleration](../../docs/3d-acceleration-plan.md#an-edit-drawn-as-a-patch-2026-12-17)). `view3d/fragments.rs`: bounded primitive fragment reuse. `view3d/screen.rs`: what is near a pixel, for snapping in 3D (the Measure tool, a 3D dimension): a hierarchy over the scene's triangles, walked nearest first ([performance](../../docs/performance.md#the-measure-tool-on-a-big-3d-view-and-a-sections-pan-and-zoom-on-the-card-2026-12-06)).
- `view3d/refine.rs` chooses finer chord tolerances for visible family components when the 3D camera settles.
- `schedule/cells.rs`: `schedule_edit`, a schedule's cells written where their values are kept ([schedules](../../docs/areas/schedules.md#typing-in-the-grid)).
- `photos.rs`: pictures as parameters' values (`image`), the `picture` command, and the column of photos a schedule gets ([schedules](../../docs/areas/schedules.md#photos-in-cells)).
- `schedule/exchange.rs`: `schedule_export` and `schedule_import`, schedules to a spreadsheet and back by GUID ([schedules](../../docs/areas/schedules.md#to-a-spreadsheet-and-back)). `xlsx/book.rs`: workbooks of several sheets, with looks, drop-downs and locked cells, written and read.
- `classification/keynotes.rs`: the office's keynotes read as a classification table, and a keynote legend's rows ([classification](../../docs/areas/classification.md#keynotes)). `classification/keynote_links.rs`: a
  linked file's keynotes used here, edited, and synced back into it one by one ([linked keynotes](../../docs/areas/classification.md#a-linked-files-keynotes)).
- `schedule/check.rs`, `schedule/snapshot.rs`: what a schedule's cells are held to (`schedule_check`), and what changed since a snapshot or from another file (`schedule_snapshot`, `schedule_compare`) ([schedules](../../docs/areas/schedules.md#checks-and-what-changed-since-an-issue)).
- `schedule/groups.rs`: the headings and totals of a schedule's groups, bands between its rows; `sheet/split.rs`: a schedule's viewport split into blocks and carried on by another ([schedules](../../docs/areas/schedules.md#groups-their-headings-and-totals)).
- `schedule/belongs.rs`: fields a schedule reads from an element's rooms, host, level and project; `schedule/formula.rs`: text in formulas, over
  `reckon.rs`; `schedule/late.rs`: fields worked out from the row as shown, and minimum and maximum ([schedules](../../docs/areas/schedules.md#fields-from-elsewhere-text-and-shares)).
- `schedule/lists.rs`: schedules of views and of materials, whose rows are no built element of their own ([schedules](../../docs/areas/schedules.md#lists-of-views-symbols-and-materials)).
- `schedule/scope.rs`, `schedule/embed.rs`: a schedule of a phase, of design options, of linked models too; and one within another ([schedules](../../docs/areas/schedules.md#a-phase-design-options-links-and-a-schedule-within-another)).
- `schedule/overrides.rs`, `schedule/titles.rs`, `schedule/styles.rs`: the styles of single rows, columns and cells, lines under the title, and the styles schedules follow ([schedules](../../docs/areas/schedules.md#styles-of-rows-columns-and-cells)).
- `schedule/layout.rs`, `sheet/aside.rs`: a schedule's headings down a side of it ([schedules](../../docs/areas/schedules.md#headings-down-a-side)).
- `sheet/placing.rs`: a schedule shown another way on one sheet, and where its columns stand there ([schedules](../../docs/areas/schedules.md#shown-another-way-on-one-sheet)).
- `schedule/matching.rs`: how a schedule's filters join: all, any, and groups that join the other way.
- `schedule/rows.rs`: a schedule's rows kept between edits and across undo, shared by the model's copies: an edit makes again the
  rows it reaches and puts them back in their order. `schedule/depends.rs`: how far each field reads (`Reach`). A new field reads
  the whole model until it is listed there, which is slow and never wrong. `rows_tests.rs` edits at random and holds every
  category's kept table to `schedule::table`, as `rows::table` does in every test.
- `render/family_elevation.rs`: the family editor's elevation renderer and the scene geometry it supplies for picking.
- `oracle_tests.rs`: random edits checked against the full computation: of walls and what is in them (`edit`), of 2D (`edit_2d`) and
  of the other kinds (`edit_more`: 3D dimensions and cameras, shapes, roofs, schedules, bars, symbols).
  `crosscheck.rs`: a project described for Revit, and Revit's numbers compared with ours ([schedules](../../docs/areas/schedules.md)).

A new element kind or field reaches it in three places: its rules in `Model::check_element` (or the project rules round it), its
references in `visit_refs!` (the lookup follows them both ways), and anything a cache reads that the element's own change doesn't
say (a type, a level, a neighbour) as a dependency of that cache. A new part of an element (`HasPart`) goes in `library.rs`'s
`element_parts` too, so a command's library is synced by what it changed. An imported shape (`imported.rs`) is drawn only while
its key holds, which reads the element's type, what it points at and the doors and windows in it: a cache of 3D geometry
rebuilds an element when any of those changes, as it does for its layers and voids.
A new kind is also edited at random by one of the oracles, or named in `oracle_tests.rs`'s `NOT_EDITED_AT_RANDOM`:
`every_kind_of_element_is_edited_at_random_or_named_as_not` fails until one or the other is done.

**Nothing in a command's path looks at every element.** An edit of one element of a million costs milliseconds only while
the work after it follows what changed; one loop over `m.elements` in a command, a check or a helper they call makes every
edit as slow as the project is big (a footing's glue, the circuits' check and a move's run index each did, and each cost
an edit of 360,000 elements 20 to 90 ms). Ask the lookup instead (`Model::lookup`): what points at an element
(`referrers`), the walls near a point (`walls_near_at`), the kinds a project has few of (`rare`, and add a kind to
`derived::RARE` when it is one), components by level and tile (`components_near`), runs near a point
(`walls::RunsNear`); keep the loop over every element as the test's twin. `examples/performance.rs` times the edits on the
tower: compare two sizes, as below.

## Shared geometry definitions

`Model::types`, `materials` and `families` use `shared::Shared`: ordinary reads and mutable map/type access work through
`Deref`/`DerefMut`; assigning a newly constructed plain value uses `.into()`. Cloning a model shares these definitions.
A retained allocation identity detaches on mutable access, so a derived geometry key can detect library-only edits,
including edits made directly to a mutable model. `Shared` serializes transparently; it introduces no file-format field.
`Shared::identity()` supplies a weak token that retains no definition data; it also detaches when a unique strong
owner is mutated. `SectionWork` checks elements, these weak identities and language before reuse, without holding
an `Arc<Model>` or whole old library maps. Cached level/model extents also check CAD bulk and point-cloud bounds
using names and numeric metadata, retaining none of their entities/points. Authoritative model snapshots still
share definition ownership.

The cache regression target is `crates/core/tests/spatial_cache.rs`. It covers direct type/family edits, shared snapshot
isolation, undo/redo branches and serialization compatibility. Persistent geometry fragments and their byte-budgeted
eviction remain separate work; a correct reusable-work key alone does not complete spatial-plan piece 6.

## Runtime revisions and conservative bounds

`Elements::revision_snapshot` retains only copy-on-write stamp columns, with no old elements or model ownership.
Compare snapshots across skipped edits, undo and branches with `changed_since`; mutable access conservatively
revises an element, while mutable iterators revise only yielded items. These stamps never enter serialized files
or semantic equality. `tests/revision_metadata.rs` covers the contract. Deletion's indexed production path is
compared with its retained full-scan implementation in unit tests; avoid mutable sweeps for read-only filtering.
Clipboard copies use `Elements::retain_ids` to scan IDs without mutable element access. Fully selected chunks stay
shared. A partial chunk copies only selected elements. The public mutable `retain` still supports edits in its predicate.

`bounds::BoundsCache` offers lazy column/footing, straight-run and supported component bounds under a configurable
byte budget (16 MiB by default), including conservative tree-root/node charges. It checks the requested element,
its levels and used type dimensions without holding a model snapshot or old library data. Components also check
a weak family-map identity and their own adaptive frames; narrowing this to individual family definitions is pending.
An adaptive family has no envelope (`Family::conservative_bounds` is unknown): a component of one is boxed by what
its points make it build. `Family::conservative_bounds`
handles swept profiles and imported meshes without triangulation. Voids and revolved forms currently return unknown.
`Unknown` means a query must retain the object; only `Empty` means the id is absent. These conservative boxes must
not replace exact framing extrema. Hosted geometry, spatial discovery and renderer integration remain further work.
Tests compare bounds with fresh solid/family vertices, including mirrored and rotated instance placement.

`render::SectionCache` is an optional, bounded first fragment cache (128 MiB by default, which the tower's 1.56 GB of
fragments overflows until it thrashes; nothing uses it yet, for the reasons in `docs/spatial-core-review.md`). It retains isolated
column/footing and run geometry with exact framing extrema, and shares geometry with completed `SectionWork`.
Run appearance is applied from the current snapshot, including material ordinals used for texture ids. Eviction
releases cache ownership while an active work object remains valid. `stats()` distinguishes primitive hits/builds,
uncached preparation, and all elements visited; assembly still scans the model, and unsupported categories still
use the full path. Desktop adoption and the complete spatial dependency contract are pending. The output target
is `tests/primitive_fragments.rs`, with fresh pixels, picking, faces, coverage and overlays as the oracle.

`SectionWork::new_deferred[_cancellable]` is a separate opt-in core path: supported components begin with form
envelopes, and fitting/datum queries resolve only extrema that can affect an exact endpoint. Unsupported families
keep full preparation. `new` remains the full oracle. `preparation_stats()` counts deferred/resolved extrema,
independently of visible mesh generation. `tests/component_preparation.rs` compares exact framing, datum ends,
pixels, picking, face names and coverage, including tower views. Lazy fitting, datum and extent queries are cancellable
(`section_fit_cancellable`, `SectionOverlay::new_cancellable`): cancelled, a component's extrema are whole or unresolved
and the model's extent stays unset, so the same work goes on to the exact answer; the tests sweep the checkpoints. The
section worker uses this path. Round runs are deferred the same way (`deferred_runs`): a box now, the tube only when the
picture shows it or the line's plane crosses its box, which takes most of what the work holds (`docs/spatial-core-review.md`). The cells lie beside `placed` by place, since framing asks of every element and a
hash per element cost more than deferring saved.

A model that has not built its lookup answers `Model::levels` and similar by scanning every element, which would make
preparation quadratic (116 s against 2 s at 100 storeys), so every way of making a `SectionWork` builds it first. Other full
passes, such as `view3d::solids` for the 3D scene, don't yet: measure those through a `Session`.

When measuring preparation or a drawing, compare the cost per element at two sizes of the tower, not totals: the shafts per slab
and walls per tile were found that way, and neither showed in a total at 10 storeys.
