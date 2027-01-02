# Performance baseline

The shareable fixture is an original procedural office tower: 48 × 36 m, 6 m structural bays,
20 storeys at 3.6 m, and 9,521 elements. It uses ordinary BIMCraft walls, windows, structural
columns, beams, floors, ceilings and furniture. Its source is
[`sample/highrise.rs`](../crates/core/src/sample/highrise.rs); it contains no customer geometry,
identifiers, names, locations or other project data. It is a load test, not construction documentation.
Generate another size with `highrise {"storeys": 40}` (1–80).

```sh
cargo run --release -p bimcraft -- --highrise
cargo run --release -p bimcraft-cli -- run --highrise --save dist/highrise.bimc
# Equivalently, use the small version-controlled script:
cargo run --release -p bimcraft-cli -- run --script samples/highrise.txt --save dist/highrise.bimc
```

## Repeatable measurements

Build first, then benchmark with the machine idle. Do not compare debug builds, cold dependency
builds, or measurements made while compiling or running the test suite. Record the machine,
build, resolution, thread count and fixture size. CPU rasterization scales with pixel count.

```sh
cargo build --release -p bimcraft-core --example performance
# Generates native/IFC files and plan/3D PNGs under ignored dist/.
target/release/examples/performance --repeat 9 --output dist/performance --report dist/performance.json
# Measures complete egui CPU frames after first paint; excludes GPU presentation.
cargo run --release -p bimcraft-ui-egui --example redraw
```

The core report separates fixture construction/import, complete model validation, a read command,
a validated 10 mm element move with undo between samples, native serialization, plan fitting,
plan regeneration, PNG encoding, scene construction and changing-camera frames. Frame and edit
samples include medians; the first frame warms the renderer. The UI probe also reports p95 and
maximum frame times, since medians alone can hide hover/highlight stalls. Full model validation and rollback
remain enabled. This is a baseline for these operations, not a claim that every command has the
same cost. The synthetic fixture's construction is not a measure of IFC import speed.

The egui probe forces idle and moving-pointer frames in plan and 3D. It measures the UI path,
including view lookup, picking and paint generation. An idle 3D frame reuses the existing image;
its time is not orbit rendering throughput. Core frame times exclude GPU upload/presentation,
interactive input latency and scene rebuild after an edit. Core frames use `Scene::render`'s
all-visible shaded default; the UI probe includes project/view graphics, so their costs differ.

## Private local fixtures

`/test_model/` is ignored in Git, including reports, exported models, images and derived files.
Keep all results from private inputs there. Do not move them into public sample or documentation
folders. Inspect source IFCs outside BIMCraft with IfcOpenShell. For local measurements:

```sh
target/release/examples/performance --input test_model/PRIVATE.ifc --repeat 9 --report test_model/results/private.json
```

Reports from private inputs can contain sensitive import error messages. Do not publish them.
The probe records the number of skip notices; inspect the full `open` command response locally
before interpreting a timing as successful import of the source building. Some IFC classes and
representations are unsupported, so a fast partial import is not a faithful full-project benchmark.
For example, a space-only coordination file may yield levels but no usable building geometry.

## Changes driven by the baseline

* Plans reuse their drawing while the immutable model snapshot, level, framing and plan/ceiling
  mode are unchanged. Selection, hover, tools and theme remain live overlays. Changes, undo,
  graphics overrides, zoom, resize and switching levels invalidate the cache. Each canvas keeps
  one drawing; it holds a weak model reference and cannot keep old project snapshots alive.
* Plan projection rejects walls outside the view's depth range before computing expensive joins.
* Scene and plan generation share a snapshot-local index of wall height bands and hosted
  openings. Candidate walls still go through the original exact overlap/join rules, in stable
  element order. Tall walls use a broad fallback, and bucket references are capped at one million
  to prevent unbounded expansion. This is a vertical index, not yet an XY spatial tree.
* Repeated component instances reuse local family geometry within an operation. Cache keys include
  family, type, mirroring and instance parameters. Heights are tested before placing off-floor
  geometry. No mutable model or global geometry cache is introduced.
* Large scenes build geometry in parallel from immutable inputs. Indexed chunk collection preserves
  element/triangle order and ownership exactly. Small scenes use the serial path.
* The software rasterizer projects once per triangle, bins triangles into 32-row bands and renders
  bands in parallel. Each job owns its depth, hit and lighting rows; triangle order within a band
  is stable. Opaque and transparent passes retain their original order. Final pixel shading is
  parallel too. Wireframe strokes, scan dots, ambient shadows, silhouettes, section paint and level
  marks use the same row bands; the per-triangle light, shade and corner-light passes run on the
  pool, each triangle writing only its slot. The pool now starts at 64 × 64 pixels and 32 triangles,
  so small windows and scenes are covered too. One persistent pool serves both geometry and
  rendering, with at most eight workers and one logical CPU left available when possible.
  Thread-creation failure falls back to serial work. No model mutations run concurrently.
* While the 3D camera moves, the processor draws `PictureScale::Half`: half the view's pixels on
  each axis, a quarter of the rasterization and shading work, stretched over the view with linear
  filtering. Once the camera rests, one full picture replaces it; the card path is unchanged and
  always draws full resolution. Picking during the move is approximate and is replaced with the
  full picture's when the view settles.
* An IFC railing with a nonpositive/unmeasurable height is skipped with a diagnostic before a bad
  type enters the library. It no longer invalidates the entire project import.
* A level's room plan and a schedule's table are kept with the model's derived answers, keyed by the
  elements' state: a repaint of one model asks the answer it already made, and a command's model makes
  it again. The full computation stays the oracle the kept answer is tested against, and a command's
  copy starts with none: the model it replaces lets them go when it goes into the undo history.
  A schedule's rows outlive both ([below](#a-schedule-after-an-edit-2026-12-23)).

Regression tests compare parallel geometry and raster depth, picking and smooth-light buffers
with the serial implementation. Existing rendering tests cover transparent materials, textures,
sections, visual styles and theme behavior. Cache tests check actual geometry after edits and undo,
level/framing changes, ceiling mode, mirroring and differing family instance values.

## Recorded baseline (2026-10-22)

Release build on a Ryzen 7 2700X (8 cores / 16 logical CPUs), eight rendering workers,
1280 × 720. Three alternating before/after runs were taken after all builds and tests finished;
each run includes nine changing-camera frames and nine edits. The table uses medians across
runs. [Raw runs, machine details and aggregate metrics](performance/baseline.json).

| Operation, 9,521 elements | Before | After |
|---|---:|---:|
| Plan regeneration, without UI cache | 344 ms | 6.7 ms |
| Fit and draw a plan | 612 ms | 13.7 ms |
| Build 3D scene | 1,002 ms | 312 ms |
| Changing-camera CPU frame | 328 ms | 137 ms |
| Validated edit | 96 ms | 94 ms |
| Full model check | 87 ms | 88 ms |

Plan regeneration improved about 51×, scene building 3.2×, and changing-camera rendering 2.4×.
Validation is unchanged; the small edit-time difference is not claimed as an optimization.
137 ms per changed frame is about 7 frames/s, so this is still far from the 60 Hz target.

The post-test UI probe at 1280 × 800 measured 2.0 ms idle plan frames (2.3 ms while moving the
pointer), and 1.4 ms idle 3D frames. However, 3D hover's p95 is 129 ms (maximum 139 ms) because
crossing into another element invalidates the tinted image. On the processor that stall remains; on the card a changed
tint is a 1.3 ms draw (see below), which is the retained GPU highlighting it needed.

An additional 80-storey probe (38,081 elements) measured approximately 27 ms plan regeneration,
376 ms edits, 380 ms changing-camera frames and 1.23 s scene construction. It ran during the
correctness sweep, so treat those numbers as a scaling diagnostic, not an idle-machine baseline.
This exposes the remaining cost of whole-model validation and processing every instance.

## The reference tower: the baseline of the next core (2026-10-31)

`tower` ([`sample/tower.rs`](../crates/core/src/sample/tower.rs)) is the original reference building of the next core
([plan](spatial-core-plan.md)): 100 storeys at 4 m on an 84 × 60 m plate, **10,017 elements a storey and 195 rooms that
bound**, 1,001,701 elements in all. It is built through the ordinary commands, then stacked.

```sh
cargo build --release -p bimcraft-core --example performance
target/release/examples/performance --fixture tower --storeys 1 --repeat 5 --output dist/tower1 --report dist/tower1.json
target/release/examples/performance --fixture tower --storeys 10 --repeat 3 --rooms 100 --skip ifc,inspect --report dist/tower10.json
target/release/examples/performance --fixture tower --storeys 100 --repeat 3 --rooms 3 --skip ifc,inspect,plan,scene --report dist/tower100.json
```

Release build, Ryzen 7 2700X, idle apart from the probe; one run each. [Raw reports](performance/tower-baseline.json).
A room's boundary is timed over a sample of rooms spread over the storeys; "every room" is that times the rooms.

| Operation | 1 storey (10,018) | 10 storeys (100,171) | 100 storeys (1,001,701) |
|---|---:|---:|---:|
| Build (one storey through commands, then stacked) | 68.8 s | 69.8 s | 90.8 s |
| Full model check | 215 ms | 2.07 s | 21.3 s |
| Validated edit (move a column 10 mm), median | 220 ms | 2.16 s | 21.5 s |
| One room's boundary | 48.5 ms | 1.63 s | 16.3 s |
| Every room's boundary (estimated) | 9.5 s | 53 min | 88 h |
| `inspect` (every room's boundary) | 9.3 s | skipped | skipped |
| Fit and draw the plan of Level 1 | 10.9 s | 322 s | skipped |
| Build the 3D scene | 605 ms | 8.1 s | skipped |
| Changing-camera CPU frame, 1280 × 720 | 270 ms | 2.17 s | skipped |
| Write the project | 29 ms | 283 ms | 3.36 s (366 MB) |
| Read it back | 96 ms | 905 ms | 10.3 s |
| IFC export | 54.7 s | skipped | skipped |
| Memory after load / peak | 1.3 / 1.5 GB | 1.4 / 5.0 GB | 2.2 / 4.4 GB |

What it says:

* **Every edit costs the whole project.** Check and edit grow with the element count: 21 s to move one column of a
  million-element project. The check is most of an edit.
* **Rooms grow faster than the project.** A room's boundary takes its level's bounding walls with their joins, and each
  wall's joins are found among every wall of the project, so one room is levels' walls × all walls: 34× from 1 to 10
  storeys. Every room of the tower would take days.
* **A plan is its rooms.** The plan of one storey is 10.9 s at one storey and 322 s at ten, nearly all of it the room tags'
  areas, each finding its boundary again (the 20-storey highrise has no rooms and draws in 6.7 ms).
* Building one storey through 400-odd commands takes 69 s, because each command checks the whole storey; stacking a
  hundred is 22 s more.
* Reading and writing are linear and fine; memory is 2.2 GB for a million elements.

### Piece 2: wall joins by plan tile, rooms a level at a time

A wall's joins are looked for among the walls reaching the same 6 m plan tile, and one look at the model
(`rooms::Rooms`) arranges each level's room-bounding lines once for all its rooms. Same machine, release, one run each:

| Operation | 1 storey, before | after | 10 storeys, before | after |
|---|---:|---:|---:|---:|
| Fit and draw the plan of Level 1 | 10.9 s | 274 ms | 322 s | 394 ms |
| Redraw it | 10.4 s | 68 ms | 326 s | 151 ms |
| `inspect` (every room's boundary) | 9.3 s | 7.8 ms | 53 min (estimated) | 163 ms |
| One room's boundary, alone | 48.5 ms | 5.7 ms | 1.63 s | 17.2 ms |
| IFC export | 54.7 s | 984 ms | skipped | skipped |
| Check, edit, scene, files | unchanged | | unchanged | |

The plan and the 3D picture of one storey are byte for byte the ones before. Every room at both measures, and every
wall's centre line, caps, outline, layers and prisms, are tested against the way they were found before.

### Pieces 3 to 5: change sets, the incremental check, shared storage

Each command's model knows which elements it added, changed or removed; the engine checks those, the walls they might
join and what points at them (the full check stays where a change reaches levels, views, sheets or settings, and in
tests, after every command, as the oracle). Elements are kept in chunks of 1,024 ids that copies share until they change
them, so the copy a command makes and the snapshot undo keeps cost a pointer a chunk. A storey's check also builds each
family, type and values' shape once instead of each component's.

The 100-storey tower (1,001,701 elements), release, one run each, edit the median of five:

| Operation | Baseline | Piece 2 and the shapes | Pieces 3–5 |
|---|---:|---:|---:|
| Validated edit (move a column 10 mm) | 21.5 s | 1.66 s | **272 ms** |
| Full model check | 21.3 s | 1.19 s | 1.27 s |
| Build the tower | 90.8 s | 10.9 s | 5.6 s |
| `inspect`, every room's boundary (19,500) | ~88 h (estimated) | 9.3 s | 10.1 s |
| Fit and draw the plan of one storey | didn't finish | 1.53 s | 1.68 s |
| One room's boundary, alone | 16.3 s | 128 ms | 140 ms |
| Memory after load / peak | 2.2 / 4.4 GB | 2.2 / 4.4 GB | **1.1 / 3.5 GB** |
| Write / read the project | 3.4 / 10.3 s | 3.2 / 10.1 s | 3.4 / 10.7 s |

At 100,171 elements (ten storeys) an edit went 156 → 29 ms. What is left of an edit at a million is the incremental
check's walk over every element to find what points at what changed: an index of references kept with the model
(piece 6) makes it what changed. A plan of one storey and `inspect` still go through every element of the project:
plans by level (piece 7).

### Piece 6: what elements point at, kept with each model

`derived::Lookup` keeps, with each model, what each element points at and what points at it, the walls by 6 m plan tile
and the dimensions, in chunks behind `Arc`s; a command's copy brings its model's lookup up to date by what it changed.
The edit path asks it, and the change set, instead of going through every element: the incremental check follows
references and finds the walls a changed wall might join in its tiles (overlapping in height); moving finds the walls to
stretch and the openings to slide there; keeping locked dimensions, resolving references and whether the library is in
step look at what changed.

The million-element tower, median of nine, each undone after it:

| Edit | Baseline | Pieces 3–5 | Piece 6, plan tiles | Piece 6, tiles by height | Undo |
|---|---:|---:|---:|---:|---:|
| Move a column 10 mm | 21.5 s | 272 ms | 1.7 ms | **1.65 ms** | 1.0 ms → **under 0.01 ms** |
| Move a corridor wall with 24 doors and the partitions joined to it | | | 23 ms | **8.3 ms** | 14 ms → **under 0.01 ms** |

With plan tiles alone, the wall's neighbours were the same wall of every storey above and below. Each tile now holds its
walls in bands of 1 m of height, by the heights their levels give them (a wall attached to a roof or floor is in every
band, and a level that changes makes the lookup again), so the check and Move ask for the walls near in plan and in
height: the check went from 10 ms to 1.4 ms. The bands sit behind `Arc`s within each tile, so a copy shares what an
edit didn't touch. Undo and redo go back to a model that passed the check and take it as it was: each step remembers
whether its model passed (a model opened and never checked is still checked when undo comes back to it).

### 2D in big numbers, and rooms by #181's rules

`tower {"annotation": true}` (`performance --annotation true`) details every storey's plan as a drawing set does: about
2,000 detail lines, text notes, filled regions and dimensions on its walls a storey, 1,200,101 elements in 100 storeys.
The 2D found what the model-only tower hid; each fix keeps its old way as a twin the tests hold it to:

- a point a dimension measures to was looked for among every wall, door and window: now among the walls near it in the
  lookup's tiles, at the plan's cut height; a wall's joins without an index ask the tiles at its own heights;
- `Model::levels`, behind every plan range, walked every element: now the lookup's levels;
- the library's parts (every sketch line of every region, floor and ceiling) were one map copied with each model and
  synced by walking every element, touching all of them: now chunks behind `Arc`s and a sync of what the command changed;
- a region kept the model's ink above it by clipping all of it, each line cut by every fill ring: now grids of the ink
  and of the fills;
- a plan's dozen passes went through every element: now through those that may show in it (`plan_elements`);
- rooms (#181: Room Bounding, columns that bound, frozen and redundant rooms) are found a level at a time, the level's
  faces through a grid of its lines rather than every line against every other.

The 1.2 million elements, release, median of nine:

| | Before | Now |
|---|---:|---:|
| Full check (on opening) | 52 s | 2.2 s |
| A new dimension by points on walls | 1.5 s at 120,000 elements; 120 ms | **10.5 ms** |
| A wall slid along itself with its doors and the dimensions on it | 253 ms | **10.0 ms** |
| Move a detail line / a text note | 4.4 ms | 4.6 / 4.5 ms |
| A new filled region (120,000 elements) | 215 ms | 11 ms |
| A storey's plan redrawn (52,000 primitives) | 2.8 s | 0.45 s |
| Every room's boundary (`inspect`, 19,500 rooms) | | 2.3 s |
| One room's boundary alone | 163 ms | 11.7 ms |

Building one annotated storey through commands went from 76 s to 4.4 s. A storey alone draws its plan in 136 ms; the
rest of the 450 ms is the one pass over the project's elements that picks the plan's and the passes that are still
linear: next, a cache of each element's heights in the lookup, so a plan asks for its band, and per-element fragments.

### A drawing set: 406 sheets, and plans that ask the lookup for their elements

`tower {"sheets": true}` (`performance --sheets true`) adds a drawing set: each storey's floor plan, ceiling plan (a
duplicate) and two enlarged halves (dependent views, cropped, at 1 : 50) on A0 sheets of their own, each with eight
general notes; and the project's sheets, made once: the cover with the 3D view, the four elevations, a section and the
room, door and window schedules. With `annotation`, 100 storeys are 1,204,473 elements, 406 sheets, 409 viewports and
300 plan views.

What the sheets found:

- a sheet, a viewport or a view was among the kinds whose edit checked the whole model: they are now checked as a
  drawing set (every sheet, viewport and view, with the levels' names), their kinds kept by the lookup;
- a sheet found its viewports and its notes, and `place` its sheet and view, by walking every element: now the
  sheet's referrers and the lookup's views and sheets;
- a plan found the elements that may show in it by asking each of the 1.2 million: now the lookup keeps components and
  runs by band of the heights their own values give, grouped by what the library adds (a family's geometry, a run
  type's depth), which the plan adds as it asks, so a library change needs no new lookup; doors come from the walls
  they're in, annotation from the plan's referrers, view-less tags from what is on its level, the rest from one small
  set of the kinds a plan looks for among all;
- a slab less its shafts walked every element for each piece: shafts are kept by the lookup;
- a plan's extent built each piece of furniture's whole geometry for its outline: now its outline, from the cache.

The 1.2 million elements, release, median of three (each edit with its undo):

| | Before | Now |
|---|---:|---:|
| A new sheet | 2,215 ms | **12 ms** |
| A viewport moved | 2,165 ms | **7.6 ms** |
| A new sheet and a schedule placed on it | 4,968 ms | 256 ms |
| A note on a sheet moved | 3.8 ms | 3.9 ms |
| A storey's plan fitted and drawn | 1,035 ms | **223 ms** |
| A storey's plan redrawn (52,000 primitives) | 453 ms | **174 ms** |
| A floor plan's sheet drawn | 1,233 ms | **227 ms** |
| An enlarged half's sheet drawn (1 : 50) | 617 ms | 183 ms |
| The door and window schedules' sheet (37,800 rows, 2.1 million primitives) | 1,373 ms | 1,226 ms |

A storey's plan is now nearly the size of the storey's: 155 ms redrawn alone, 174 ms in 100 storeys. What is left is
drawing it (walls' fills, regions, the floor below), which per-element fragments would keep from one draw to the next.
Not yet in reach: the elevations' sheet, drawn from the 3D scene, takes 14.8 s at 10 storeys (7.1 s of it building the
scene) and doesn't finish at 100, as the 3D view doesn't; and the schedules' sheet is as long as its rows.

### Edits that looked at every element again (2026-11-27)

Features added after piece 6 had put loops over every element back in the path of every command, so an edit of the
annotated tower cost 310 ms again, and placing the wall schedule on a sheet went quadratic. Each is now asked of the
lookup, its loop kept as the test's twin:

- a move found the strip footings glued to the walls it moved among every element, twice, even when it moved no wall
  (`glue::footings_of`): now the lookup's strip footings, which it keeps as a kind a project has few of;
- a move made the tile index of every wall and run to ask which runs a moved end was on: now `walls::RunsNear`, the same
  runs from the lookup's height bands, and only when a wall or a run moves; the doors and windows a moved wall carries come
  from what points at it;
- the check after every command looked at every element for the circuits: now the lookup's circuits;
- a wall's openings for its quantities (the wall schedule, IFC) were looked for among every element, wall by wall: now
  what points at the wall;
- a dimension's points looked at every component of the project and asked each column for its plan's range before how
  far it is: now the components the lookup keeps by level and plan tile, and the distance first; and the linked models
  drawn in came from every element: now the lookup's links, none asked when nothing is loaded.

Release, Apple M4 Pro, median of three, each edit undone after it:

| | 361,393 elements, before | after | 1,200,101 elements, before | after |
|---|---:|---:|---:|---:|
| Move a column 10 mm | 92 ms | 0.7 ms | 310 ms | 1.4 ms |
| Move a detail line / a text note | 92 / 92 ms | 0.5 / 0.4 ms | 310 / 311 ms | 1.0 / 0.9 ms |
| Slide a wall with its doors and the walls joined to it | 93 ms | 2.8 ms | 312 ms | 3.7 ms |
| A new dimension by points on walls | 84 ms | 1.9 ms | 328 ms | 6.8 ms |
| A viewport / a note on a sheet moved (with undo) | 90 / 88 ms | 0.9 / 0.4 ms | | 3.0 / 0.8 ms |
| A new sheet and the wall schedule placed on it (with undo) | 55,364 ms | 163 ms | not measured (quadratic) | 570 ms |

The plans, schedules, checks and files are the ones before: the full check still runs after every command in tests and
is held to the incremental one, and each lookup query is tested against the loop it replaced.

### Snapping near the pointer (2026-11-27)

A point being drawn is snapped at every move of the pointer (`snap::snap`, `snap::in_sketch`). It went through every
element of the project to find what is near, then made the tile index of every wall and run to outline the walls near:
164 ms a move on the annotated 100-storey tower, ten frames a second at best. It now asks the lookup for what may be near
(the walls at the plan's cut in the tiles near, their doors and windows, the level's components in the tiles near, what
points at the view and the level, and the kinds a plan finds among all of them), and outlines the walls through the
lookup's tiles and heights. What every dimension of the view snaps to and the level's tags of no view are kept with the
model for its elements' state (and, the anchors, its types and families), so moving the pointer over the same model asks
them once. In tests each snap is also made among every element and held to the same scene, and the kept anchors and tags
to those found again.

Release, Apple M4 Pro, 20 snaps near Level 1's walls:

| | 360,031 elements, before | after | 1,200,101 elements, before | after |
|---|---:|---:|---:|---:|
| A snap, median | 48 ms | 2.9 ms | 164 ms | 6.4 ms |
| The first snap after an edit | 67 ms | 27 ms | 229 ms | 77 ms |

### The walls' and runs' index brought up to date (2026-11-27)

`walls::Index` (the walls and runs by plan tile and height, and the doors and windows by wall) is what a run's joins ask of
its neighbours in a plan, and what the 3D scene brought up to date after an edit asks of the walls. It was made of every
element for each new model: the first plan drawn after an edit of the annotated tower made it again, and so did each edit
in the 3D view. It is now kept in chunks behind `Arc`s, and a command's model brings the one before up to date by what
changed (`Index::updated`): made again where a level or the types changed, and with the walls attached to what is over or
under them always put again. In tests every index brought up to date is held to the one made of every element.

Release, Apple M4 Pro, median of five:

| | 360,031 elements, before | after | 1,200,101 elements, before | after |
|---|---:|---:|---:|---:|
| Level 1's plan drawn after an edit | 129 ms | 112 ms | 198 ms | 134 ms |

The rest of that draw is the plan's own work (126 ms at 1.2 million with nothing changed): per-element fragments are next.

### Drafting on a tower's storey and over big links (2026-12-05)

Drawing in the window on a storey of the annotated 100-storey tower, or in a project with large IFC models linked, ran
at a few frames a second: the frame did work that the spatial core keeps elsewhere, again and on one core. Measured in the
window (`bimcraft --bench`, frame times) and with release probes, AMD Ryzen 7 2700X (8 cores), Linux, Level 50 of the
tower unless said:

| What the user waits for | Before | After |
|---|---:|---:|
| A frame of the wall tool hovering, after an edit | 66.7 ms | 16.7 ms |
| Placing a wall (its frame) | 180 ms | 16 ms |
| The first edit after opening the project | 1.16 s | 0.02 s |
| The first snap on a storey | 380 ms | 16 ms |
| Opening a section or an elevation (its frame) | 568 ms | 16.7 ms |
| Hover / orbit over four linked IFC models | 117 / 233 ms | 16.7 / 16.7 ms |
| The plan drawn after an edit, at the fit / zoomed in 16× / 128× | 133 ms | 96 / 40 / 36 ms |

What changed, each held in tests to the full computation it replaced:

- the linked models are read side by side when a project opens, and a view's model with its links is patched by an edit
  rather than made again (`link::Views`); a linked model's halftone and look are kept (`Derived::look`) and so are family
  pieces (`Derived::shape`);
- a drawing is picked from through a grid of its primitives' boxes (`render/pick.rs`), not by asking each of 70,000;
- what a view's snapping may reach far from the pointer is kept by 4 m box (`snap::Far`), shared by a model's copies and
  brought up to date by what an edit touched; the walls near the pointer come from the lookup's tiles;
- the curtain walls' layout check after an edit lays out only what the edit touched and its neighbours
  (`curtain::malformed_since`); a model opened on another session is taken as checked;
- the lookup and the walls' index are made once when several threads ask at once; a plan's cut outlines, the walls'
  joins and an elevation's footprint are made on every core;
- the window draws a plan near its view only (`render::draw_near`): the elements whose boxes in plan meet what it shows,
  grown by its own size each way and 3 m, and every one of no box (rooms, annotation), pixel for pixel the whole plan
  there (`a_plan_drawn_near_its_view_shows_what_the_whole_plan_shows_there`); a moved view shows the last drawing until
  the worker's next, as before;
- a room's region is found among its plan's faces by their boxes, kept with the plan (`geom::Faces`).

Left: a plan's rooms and annotation are still drawn whatever the view; after an edit the plan is drawn again whole near
the view (fragments by element, [the canvas plan](canvas-acceleration-plan.md) piece 6), and its triangles made again.
Since: both are done (below).

### Edits on a big model: plans, sections and elevations from the draw before (2026-12-06)

After an edit, a plan, a section and an elevation were drawn again whole, whatever the edit reached. Each is now drawn from
the draw before, again only where the edit reached (#737; [the canvas plan](canvas-acceleration-plan.md) pieces 6 and 7,
[the section plan](section-views-plan.md) piece 6, [the spatial core](spatial-core-plan.md) piece 7). Each is held in tests
to the whole draw: a plan primitive by primitive to the bit, with pixels for the house's edits; the window's kept triangles
pixel for pixel against egui's own; a section's and an elevation's picture and drawing pixel for pixel, after seeded random
edits of two towers (`random_edits_bring_a_section_up_to_date_as_the_whole_section_draws`).

The performance probe times a range of commands now (`measure_commands`, `--skip commands` to leave it out): each command
on the first storey of the annotated 100-storey tower (1.2 million elements), its plan drawn again from the one before
(`render::draw_near_kept`), its undo and the plan after that; and a section's and an elevation's after an edit, as the
desktop's worker makes them. Release, AMD Ryzen 7 2700X, the plan at fit (1280 × 720, about 64,000 primitives), medians of 3:

| Command | Command | Plan drawn again | Undo | Plan after the undo |
|---|---:|---:|---:|---:|
| New wall | 7.2 ms | 19.7 ms | 0.11 ms | 19.4 ms |
| Move a wall 10 mm | 9.2 ms | 21.8 ms | 0.09 ms | 21.3 ms |
| Copy a wall | 131 ms | 21.4 ms | 0.10 ms | 19.4 ms |
| Delete a wall | 88 ms | 18.6 ms | 0.10 ms | 19.5 ms |
| Move a door | 5.3 ms | 27.1 ms | 0.10 ms | 28.1 ms |
| New room | 40.7 ms | 22.7 ms | 0.11 ms | 19.4 ms |
| Rename a room | 5.6 ms | 20.0 ms | 0.11 ms | 19.9 ms |
| Move a column | 5.5 ms | 19.3 ms | 0.10 ms | 19.2 ms |
| Rotate a component | 5.6 ms | 19.9 ms | 0.10 ms | 19.6 ms |
| New text note | 5.4 ms | 21.6 ms | 0.10 ms | 18.5 ms |
| New detail line | 5.0 ms | 21.1 ms | 0.10 ms | 18.8 ms |
| New filled region | 5.3 ms | 86 ms (291 before) | 0.11 ms | 20.9 ms |

The whole plan near the view: 75 ms. A filled region drawn again had made the plan whole (a retry of the kept draw found
the region pass had taken the draw before's primitives); it copies them now, and a region finds the model's ink near it
only, each line the first time a region reaches it, not the visible ink of the whole plan (80 ms) first. Copying a
wall and deleting one cost the command itself: its joins and the rooms it bounds checked again.

| A section after an edit, 100 storeys (the same section and edit) | Before | After |
|---|---:|---:|
| The work brought up to date | 700 ms | 2.1 ms (the first, which makes its grid: 187 ms) |
| The drawing over the picture | 515 ms | 313 ms |
| The picture, from the one before | 1,300 ms | 650 ms |
| On the worker, the drawing beside the picture | 2.9 s | 0.65 s |

The probe's own section and elevation (the drawing set's, 1600 × 1000): the work brought up to date in 1.7 ms each (the
first 190 and 384 ms), the drawing over it 822 and 129 ms, the picture from the one before 886 and 643 ms, every one of
them from the one before. In the window an edit's frame on Level 50 went from about 200 ms to about 50 ms, of which the
kept triangles take 4 ms (70 ms when they were made again), and a section's drawing over its picture is kept on the card,
9 to 13 ms a frame less on the interface's thread.

Left, for later milestones: a plan after an edit in under 16 ms at a million elements (19 to 28 ms; the rest of the
whole-plan passes, the cut union and the merge, cost most of it); a section's raster after an edit (its pan and zoom are the
card's now, below); the sheets and PDF from fragments; occluders by BVH.

### The Measure tool on a big 3D view, and a section's pan and zoom on the card (2026-12-06)

A hover with the Measure tool (and any snap of a picked point in a 3D view: a 3D dimension's, a work plane's face) looked
for the corner and the edge near the pointer among every triangle within reach of it, through the whole depth of the model,
and checked each of the 16 nearest against every triangle for what hides it. On the 100-storey tower (99.5 million
triangles) a hover took seconds, and most hovers found nothing, the 16 nearest corners all behind the façade. Now
(`view3d/screen.rs`):

- the scene keeps a hierarchy of boxes over its triangles, in runs of one element, made once for every camera on its own
  thread when the 3D view's scene is made;
- a pick walks it nearest first along the line of sight and stops at what is in front (`Bvh::walk_nearest`);
- the candidates are the corners and sides of the triangles in front at a pixel near the pointer: that window is drawn
  nearest first, and a box behind what every pixel of its own picture shows is never looked in;
- a corner or an edge's point is seen where nothing covering its pixel is nearer: only the boxes that may come nearer are
  looked in, and the first that hides it ends the search;
- an edge's other triangles across a side are found by the side's own box, so the edges are those of the scene's whole
  list without making it (most of a minute on the tower).

A twin test holds the corner, the edge and the face found so to those found among every triangle
(`what_is_near_a_pixel_through_the_hierarchy_is_what_the_whole_scene_has_there`). Release, AMD Ryzen 7 2700X, the tower
fitted at 1600 × 1000, 40 hovers over it:

| | Before | After |
|---|---:|---:|
| A hover (corner and edge) | about 4 s | 16 ms median, 21 ms worst |
| The first hover after an orbit | 4.8 s | 8 ms |
| Hovers that snap | 29 of 80 | 73 of 80 |
| The hierarchy, once, beside the view | | 2.7 s |

A section's or an elevation's picture can be drawn on the card (#737): its scene, made once for a state of the model
through the section's fitted view, is turned about that view's target to look along the model's x axis, so its clip is a
box the card cuts each pixel to as it cuts a 3D view's section box, and the plane numbers are worked out before the turn,
so it adds no edge. The picture and each pixel's plane and element are read back (`Gpu::read_back`, `Image::from_card`),
and pick, select and tint as the processor's do. The card draws the processor's picture at every framing: at most 1 pixel
in 200 differs (2 of 153,600 at worst on the sample's views), and as many pick otherwise. The worker draws a state's first
picture on the processor, which after an edit is quicker there (the picture before brings it up to date), makes the card's
scene beside the view, and draws a pan, a zoom or a resize on the card. 100-storey tower, 1600 × 1000, RTX 2060:

| | Processor | Card |
|---|---:|---:|
| Section: a pan and a zoom | 1,564 ms | 111 ms |
| Elevation: a pan and a zoom | 909 ms | 85 ms |
| Section: after an edit | 679 ms | (the processor draws it) |
| The card's scene of a state, beside the view | | 1.9 s (section), 1.2 s (elevation) |

Left: a section's picture after an edit on the card (its mesh made again whole, 1.4 s, against the processor's 0.7 s, until
a mesh is brought up to date where an edit reached); the drawing over the picture is the card's already (commit 32).

### A schedule after an edit (2026-12-23)

An open schedule keeps its rows from one state of the model to the next, and an edit makes again only the rows it reaches
([how](areas/schedules.md#how-a-table-is-kept)). The table asked for again after a command, in ms: 100-storey tower, 1,001,701
elements, the standard schedules, release, Apple M4 Pro (12 cores), median of five, before and after run one after the other
with other builds on the machine:

| Schedule | Rows | First, before | First, after | After an edit of one, before | After an edit of one, after | After its undo, after | After a pipe is moved, before | After a pipe is moved, after |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Doors | 18,600 | 102.5 | 60.4 | 91.8 | 1.8 | 1.5 | 92.7 | 1.8 |
| Windows | 19,200 | 101.0 | 60.1 | 99.5 | 2.0 | 1.6 | 98.4 | 1.9 |
| Walls | 26,200 | 726.4 | 60.9 | 713.5 | 2.2 | 1.7 | 711.5 | 2.0 |
| Structural columns | 16,500 | 153.7 | 56.6 | 148.3 | 1.2 | 1.0 | 147.8 | 1.2 |

The first table is made on every core. A schedule with a field worked out from the whole model (a room's area, a member's
bars), and any schedule after a type, a level or a setting changed, is still made whole after an edit.
`cargo run --release -p bimcraft-core --example schedules -- 100` measures it.

### What a plan hides under what is higher (2027-01-02)

A plan asks of everything it draws whether something higher is over it ([how](areas/views-and-graphics.md)). In ms, release, Linux,
4 cores, with roofs and floors alone hiding (404de135) and with everything, the two run in turn three times: the middle median, and the
slowest of all.

| Plan | Whole, before | Whole, now | A chair moved | A table moved | A wall moved |
|---|---:|---:|---:|---:|---:|
| 4,320 pieces of furniture on boards, chairs under tables | 468 (694) | 114 (193) | 21.1 to 19.4 | 21.8 to 19.5 | 24.2 to 20.3 |
| As much furniture, nothing under anything | 59.1 (76) | 60.9 (66) | 15.4 to 15.9 | 15.0 to 15.4 | 18.2 to 18.4 |
| 360 pieces and 240 imported meshes of 20,000 triangles | 116 (134) | 40.7 (46) | 5.6 to 6.1 | 5.6 to 6.5 | 8.4 to 14.4 |
| One room | 0.86 (1.6) | 1.13 (1.7) | 0.8 to 1.3 | 0.8 to 1.5 | 0.8 to 1.4 |

Moving a wall among meshes takes the longest: finding where each line goes under an outline, which a mesh has many sides of.
`cargo run --release -p bimcraft-core --example plan_covers` measures it.

## 3D on the graphics card

`view3d::gpu::Mesh` keeps a view's shown triangles for the card (retained geometry, uploaded once for each model on a view worker), and
`crates/ui-egui/src/gpu.rs` draws them in passes (components and round runs as one shape placed for each copy: on the annotated 10-storey tower all
62,020 components and 16,970 runs come from 21 shapes, and a frame on an RTX 2060 is about 9 ms, against 55 ms with each copy's
triangles its own; [the plan](3d-acceleration-plan.md#piece-4-the-same-for-runs-2026-11-03); a frame leaves out what the view can't see, so from inside the
tower it is about 4 ms: [piece 5](3d-acceleration-plan.md#piece-5-draw-what-the-view-can-see-2026-11-03)): the opaque surfaces, those seen through (only when the view sees through any),
edges, ground and the blend, then the levels' lines. It was opt-in then
(File > Settings > Performance). Release build on Linux, an NVIDIA GeForce RTX 3060 over Vulkan, the 20-storey tower
(427,280 triangles, 1,281,840 vertices) at 1920 × 1080 with the camera turning 3° a frame, median of nine:

| Operation | Processor | Card |
|---|---:|---:|
| Changed-camera frame | 108.1 ms | 1.3 ms |
| First frame of a model (builds the mesh, 67 MB upload) | | 62.3 ms |
| Pick under the cursor, first (builds the hierarchy) | | 124 ms |
| Pick under the cursor, after | | 0.2 ms |
| Mesh built from the scene | | 60 ms |

A changed frame is 83 times faster, and a tint changed by hover or selection is another 1.3 ms draw, not a second rasterization.
`cargo test -p bimcraft-ui-egui --release gpu_speed -- --ignored --nocapture` repeats it. On the sample house at 640 × 480 the card's
picture differs from the processor's by more than six levels of a channel in 358 of 307,200 pixels (0.12%), all on the level lines,
which the card draws as quads and the processor as stamped pixels. Picking through the mesh agrees with the processor's picture at every
sampled pixel.

Then the card's own costs (2026-10-23, an NVIDIA GeForce RTX 2060 over Vulkan, Ryzen 7 2700X, same tower, 1920 × 1080, 3° a frame,
55 frames timed back to back after five). The first measure timed each card frame straight after a processor's picture, which on this
card is 24 ms: the card has gone idle and wakes for it, which a window turning the view doesn't make it do. Back to back it was 1.5 ms.

| Frame, median | Before | After |
|---|---:|---:|
| Nothing selected | 1.47 ms | 1.15 ms |
| Every wall selected (about 2,000 tints) | 2.87 ms | 1.12 ms |
| Of it, the processor's part (nothing selected / every wall) | 0.31 / 1.80 ms | 0.19 / 0.19 ms |
| Textured | 1.56 ms | 1.15 ms |
| Windows seen through (60%) | processor, 224 ms | 1.20 ms |

What changed: a vertex is 44 bytes, its two normals 16-bit fractions (52 before; 56 MB for the tower, not 67); the opaque pass writes
a pixel's plane and element (8 bytes, not 16), the depth is read from the depth target itself, which OpenGL couldn't but the card no
longer runs on; the tint is the picture's, applied once a pixel in the edge pass rather than at each surface drawn over it; the
owners' tints (looked up in a map, not searched for each owner) and the textures' lookups are written again only when they change,
and the buffers' bind group is kept. The p95 of the frames with nothing selected, 12 to 17 ms, is the card coming up to speed after
the mesh is built: the frames after are as quick as the median.

Surfaces seen through are a pass of their own after the opaque ones, into targets of their own: the nearest of them where it is nearer
than the opaque depth, as `Scene::picture`'s second raster finds it; the edge pass blends it over what is behind it by how much the
view lets show (a tinted one at least 35%). Edges and level lines stay the opaque surfaces', as the processor's do. The sample house
with its walls 60% see-through differs from the processor's picture in 255 pixels of 307,200, with a mass in it 192.

This was measured before the mesh cap was removed. The several-million-triangle measurement and current limits are in the
[3D acceleration plan](3d-acceleration-plan.md#piece-1-measured-2026-11-02). Integrated cards and macOS remain unmeasured here. On Windows (2026-11-15, Radeon RX 590, Ryzen, 12 threads) the core's numbers above
matched Linux's (plan redrawn 7.6 ms, the scene built in 260 ms, a changing-camera frame 132 ms); the window was slow only because the
driver's vsync held it to 32 frames a second or fewer, which the window now paces itself ([the desktop](areas/desktop.md), Frame pacing).

### After an edit (2026-11-28)

After an edit the 3D view's worker brings the scene up to date, then made the card's mesh and the pick hierarchy over every triangle on
one thread. Both are now made on the render threads (`Mesh::build_on`, `Bvh::over`), a run at a time, each run's result put in its
place, so the mesh and the hierarchy are, to the bit and node for node, what one thread makes
(`a_mesh_made_on_many_threads_is_the_one_made_on_one`, `a_hierarchy_made_on_many_threads_is_node_for_node_the_one_made_on_one`). A
hierarchy's node has its place worked out from how many items it holds, so its two halves are made apart. Annotated 10-storey tower
(7.66 million vertices, 64,900 copies), release, Apple M4 Pro, median of five:

| Step | Before | After |
|---|---:|---:|
| Card's mesh from the scene | 313 ms | 167 ms |
| Pick hierarchy | 354 ms | 84 ms |

The upload packs the vertices into the bytes the card reads on several threads too (`pack_vertices`, a run at a time into its own
place, so the bytes are those packed one after another): on the same tower through the real card (Metal, `tower_scene_and_upload_leave_the_requesting_thread_free`)
the upload went from 155 ms to 70 ms; frames and picks are unchanged.

## Verification

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
`cargo test --workspace` passed: 850 tests (471 core, 253 UI, 118 updater, 8 CLI).
Plan and 3D screenshots were inspected in both light and dark themes. The original and optimized
1280 × 720 plan/3D PNGs have identical SHA-256 hashes for the same tower and camera.

The generated IFC passed IfcOpenShell validation with EXPRESS rules (zero statements), and
representative geometry from every generated class was built. A 300 × 300 mm, 3.6 m column is
0.324 m³; a 6 m, 200 × 500 mm beam is 0.600 m³, matching the resulting meshes.
All four private inputs completed the final import/render probe; imported element counts were
unchanged by the indexing optimization. Their detailed reports and skip diagnostics stay local.

## Targets and next steps

The long-term interaction targets are 16.7 ms for a changed view (60 Hz) and under 100 ms for an
ordinary validated edit on a mid-range laptop. These are targets, not achieved guarantees. Idle
redraws and changed-camera rendering must be tracked separately. A stable dedicated runner is
needed before a relative timing regression gate can reliably block CI; shared-runner timings
should be recorded as artifacts first. Keep correctness tests mandatory regardless of timings.

The measured next priorities are:

1. Extend the vertical wall/host index with XY neighbour searches and shaft/slab intersections.
   Existing repeated scans remain costly; parallel execution does not remove quadratic work.
2. Cache derived geometry by element revision and dependency, including family instances and wall
   joins; invalidate only affected elements after commands.
3. Move scene construction and rendering off the UI thread, using immutable snapshots, bounded
   latest-request queues and cancellation of obsolete views. The current parallel renderer still
   waits for its workers on the calling thread.
4. Retained GPU geometry for orbit/pan/zoom is done for shaded, opaque views (above), with the processor as the
   reference and the fallback, and for surfaces seen through, hidden line and wireframe; what is left is followed in
   [the 3D plan](3d-acceleration-plan.md).
5. Profile IFC stages and reuse representation/placement decoding. Expand import coverage alongside
   speed work; never count skipped source geometry as a performance improvement.
6. Introduce dependency-aware validation while retaining a full-check oracle and command rollback.
   Keep command mutation ordered; parallelize independent read-only work rather than racing edits.
7. Opening, saving and checking a project of a million elements. Measured in the window itself (`bimcraft --bench`,
   [the desktop](areas/desktop.md#benchmarking-the-window)) on the annotated 100-storey tower, 2026-11-14: the open no longer
   holds the window (it reads on a thread, with a progress box and Cancel), a frame with nothing to do went from 0.9 s to
   17 ms, a zoom's frames from up to 0.9 s to 38 ms, the 3D view streams within a budget rather than run out of memory, and
   the file is 316 MB of compact JSON, or 44 MB with Compressed save (455 MB of pretty JSON before). What is still on one core, and the rest, in
   [large projects: opening, saving and checking](large-project-files-todo.md).

Numbers from a headless test measure the core's work alone. Measure what the user waits for in the window too: on the tower
the two differed by more than a factor of ten, because the window did work every frame (whole-model scans for dimensions,
the Properties palette and the browser, a run's joins scanning every element) that no headless path did.

No matched Revit benchmark was run. Outperforming it requires the same represented model,
operation, view quality, resolution, hardware, warm/cold state and correctness checks in both apps.

The CPU worker implementation uses [Rayon's indexed parallel iterators and disjoint slice chunks](https://docs.rs/rayon/latest/rayon/).
Rayon and rayon-core are MIT OR Apache-2.0 and require Rust 1.80, below the core's Rust 1.95 minimum.
