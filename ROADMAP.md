# BIMCraft roadmap

BIMCraft is a clean-room building information modeler in pure Rust. It follows the workflow of the established BIM tools,
Revit among them, but it shares no content or text with any of them, and reads Revit's own files only under the fence in
principle 5. This roadmap is based on what the
code does today: what is missing, and the order that makes sense to build it in. What works now is in
[docs/status.md](docs/status.md), and the rules every change follows are in [CLAUDE.md](CLAUDE.md). Ideas not scheduled yet, from
other BIM tools and users' wishes, are discussed in [Discussions](https://github.com/IPedrax/BIMCraft/discussions/categories/ideas).

This revision (30 December 2026) was checked against the code on `main`, the open pull requests and the open `enhancement`
issues. What is done is ~~crossed out~~. Work in flight is named beside the item it advances (`in review: #N`) and collected in
[section 7](#7-open-pull-requests); community requests are collected in [section 8](#8-open-enhancement-issues) with the
release or area they touch; tools asked for on 30 December, not in a release yet, are in
[Wanted next, by area](#wanted-next-by-area). Nothing is counted as done until it is merged.

Sizes are rough effort for one developer working with agents: **S** a few days, **M** one to two weeks, **L** a month,
**XL** several months. There are no calendar dates. A release ships when its exit criteria are met.

---

## 1. Where it stands

[docs/status.md](docs/status.md) lists what the engine, the desktop, the CLI and the MCP server do. What shapes the plan:

- **Done lately, so not repeated below:** families (revolves and voids, doors and windows as hosted families, the Family
  Editor, adaptive families), textures by material or from a picture, Paint, favorites kept for every project, model and
  detail groups, copy and paste, project templates, Co-Work, the AI assistant (Claude, OpenAI, Gemini and OpenRouter),
  plugins and PyAddins, title block families on sheets (stages 1 and 2), families carrying their own line styles, line
  patterns, fill patterns and filled-region types, IEC 60617 symbol sets with circuit labels, leads and offsets,
  OpenStreetMap import that sets the place and keeps its credit, room areas by building code, the View house (the original
  navigation gizmo, replacing the ViewCube), project browser quick-open, central-folder worksharing through MCP for
  agents, and packages for Windows, Linux (AppImage, Flatpak, deb, rpm, Arch, tarball, riscv64) and macOS. Auto-update
  from GitHub releases is done for the Windows installer's copy, an AppImage and the macOS app.
- **Done since 17 December 2026:** ~~several projects and families open at once in tabs, a Starting View, arrays, cut and join
  geometry, nested families by Family Type, face paint, family subcategories, the family's own styles, line and fill tools,
  title block families' labels and sheet types, curtain wall panel openings, brick and turned curtain wall patterns, a
  central model with borrowing in desktop Co-Work, parallel and axonometric views on sheets, viewport types and titles, views
  edited on their sheet, letter spacing, a live 3D view during edits, routing (R-1 to R-9), irrigation (I-1 to I-4), planting,
  drafting views, Type Elevations, material priorities, dormer cuts, sloped ceilings, revision systems, Model by Code, the
  family library and the Archicad-style workspace~~.
- **In review (section 7):** the schedule series (#1300 to #1306), a wall's, floor's and ceiling's make-up by phase (#1198,
  #1222, #1223), door and window families with a parametric opening of their own (#1288, #1289, #1292, #1294), Edit Railing
  drawn across the top (#1297), reference sections (#1307) and marks that link to their sheet in a PDF (#1308).
- **The file** is a `.bimc` project (compact JSON, or zipped with Compressed save) with a `format` version (61 now): an older file, `.bimcraft` and `.json` ones too, is migrated
  on open, and a newer one is refused, saying so. A field this version doesn't know (a newer one's, in the same format) is
  left out and named, and the rest opens; commands still refuse a key they don't know.
- **Ids and GUIDs**, as Revit's ElementId and UniqueId: every element, every library entry (types, materials, families,
  parameters, filters, templates, phases, design options) and every part (layers, a family's forms and symbols) has a
  six-digit id and a GUID that never changes. What points at an element, an entry or a part holds its GUID in a file;
  an element's GUID is its IFC GlobalId. Insert from File brings elements of another project in, giving new ids where
  they're taken and new GUIDs to copies; Manage > Inquiry finds anything by id, GUID or GlobalId.
- **Validation** is incremental: each model keeps a journal of what a command changed, and `check` looks again at what
  it touched and what read it (an edit of a million elements went from 21.5 s to 0.27 s; [spatial core](docs/spatial-core-plan.md)).
  Derived results and views are only partly incremental yet.
- **CI** runs on every pull request: fmt, clippy and the tests on Windows, Linux and macOS, an IfcOpenShell job, and
  shellcheck and actionlint.
- **3D** is parallel or in perspective (a lens and an eye height, on the processor and the card), with Fly mode to move
  through it, hidden line, wireframe, silhouettes and ambient shadows, the View house and Orient to View, and a fallback
  to the processor when the graphics device is lost, and a 3D view's light is the viewer's, a fixed direction or the sun for a
  date and time, which casts shadows, on the card as in the processor's picture. ~~Top and bottom views at exactly ±90° (#887),
  parallel and axonometric views on sheets (#883), a 3D view that stays live while an edit's scene is made (#905), family curves
  refined at view scale (#898) and a still camera during idle flight or a stationary orbit drag (#900)~~ are in.
- **Agents** reach the engine through the CLI and an MCP server over stdio, and `mcp --connect` attaches one to the
  running desktop, to work on the project the window has open. A central folder can be edited through MCP and its
  borrow/lease/publish log kept in step (#842), and the catalog is found by search, `schema` and `capabilities` (#859).

---

## 2. How the order was chosen

1. **Foundations before breadth.** Stable ids, a versioned file format and performance headroom get more expensive with
   every feature built on top. Worksharing depends on all three, so they come first even though nobody sees them.
2. **A complete single-user architectural workflow before new disciplines.** Someone should be able to take a small
   building from concept to a printed set (curtain walls, detailing, area plans, revisions) before structure or MEP begins.
3. **Agents are first-class.** Every release adds to the API in step with the UI, because the command architecture makes
   that cheap and it is what sets BIMCraft apart.
4. **The rules stay.** Everything is a command, validation lives in `Model::check`, the core has no UI, tests come first
   and nothing panics. A feature lands as commands with tests, then as a tool.
5. **Clean room.** File formats come from public specifications (IFC, DXF, gbXML, BCF, glTF), and a format with no public
   specification (Revit's `.rvt` and `.rfa`) may be read only under the fence in [docs/rvt-provenance.md](docs/rvt-provenance.md).
   Content is original or openly licensed, a library's licence must suit MIT or Apache (the one exception is the
   Apache-2.0-only Revit reader, `crates/rvt`, which holds ported code; acadrust, the DWG reader, is MPL-2.0, whose copyleft
   covers only its own files, used unmodified), and Revit's name only describes the workflow.

---

## 3. Releases

### 0.5: Foundations

The goal is to make the file, the ids and the build trustworthy enough to build on for years.

| Item | Size | Notes |
|---|---|---|
| ~~File-format version and migrations~~ | M | Done: a `format` field, migrations on `open` (no format, 1 and 2 open as 3), a clear message for a newer file, and unknown fields left out of an open and listed (`left_out`, `lenient.rs`) while commands stay strict |
| ~~Globally unique ids (GUIDs) beside the display id~~ | M | Done: every element, library entry and part, with Insert from File, Select by ID and IDs of Selection (PRs #17, #19 and #21). Prerequisite for linking, merging and worksharing |
| ~~CI on every pull request: fmt, clippy and tests on Windows, Linux and macOS~~ | S | Done: the three checks on all three, an IfcOpenShell job (the sample and `ci/ifc-coverage.txt`, EXPRESS rules and every shape) and shellcheck and actionlint |
| ~~Autosave, crash recovery, recent files and a start page~~ | S to M | Done: background snapshots, adjacent project backups, temporary copies for untitled work, and Recover / Discard / Postpone on open ([design](docs/autosave.md)); File > Open Recent; a start page with New, Open, the recent files as tiles with pictures, and the update status |
| ~~Benchmark project and performance baseline~~ | M | Done: an original 20-storey, 9,521-element tower and the million-element reference tower, release-mode core/UI probes and local private IFC measurements ([details](docs/performance.md)); the probe times a range of commands, each with its plan drawn again, its undo and the plan after it, and a section and an elevation after an edit ([performance](docs/performance.md#edits-on-a-big-model-plans-sections-and-elevations-from-the-draw-before-2026-12-06)); the window bench times drafting on a storey of the 100-storey tower and over linked IFC models, frame by frame. Timings are recorded and reported, not a CI gate that blocks: shared runners are too noisy, and a timing target set while foundational features are still arriving would move with each of them. What CI holds instead is that cached and incremental results equal the full computation (the oracles), and that no kind of element escapes them |
| ~~Incremental validation and caching~~ | L | Done ([spatial core](docs/spatial-core-plan.md)): each model's change journal, `check` of only the touched elements plus what read them, wall joins by plan tile and rooms a level at a time, persistent element storage shared by copies, the derived-result cache (the lookup; links' views, looks, family pieces and snap candidates kept by state and brought up to date by an edit), views from fragments (a plan drawn near its view, and after an edit drawn again where the edit reached with the triangles that stayed kept on the card; a section's and an elevation's work and picture from the ones before: 2.9 s -> 0.65 s at 100 storeys), columns by height and parallel queries. [Measured](docs/performance.md#edits-on-a-big-model-plans-sections-and-elevations-from-the-draw-before-2026-12-06). Chunked files and lazy loading move to 1.0, and a plan after an edit under 16 ms at a million elements (19 to 28 ms now) to the GPU renderer's work in 1.0 (below) |
| ~~Transactions: `script {atomic: true}` and grouped undo steps~~ | S | Done: `Session::transaction` runs commands all or nothing as one undo step (model, path, phase, option and history put back on failure); MCP's `script` takes `atomic` |

**Exit criteria**: green CI on three operating systems; a 0.4 file opens in 0.5 and is migrated; the benchmark model
edits at under 100 ms a command on a mid-range laptop.
(The edit criterion is met: on the annotated reference tower, 1.2 million elements, an ordinary edit takes 1 to 7 ms,
[performance](docs/performance.md#edits-that-looked-at-every-element-again-2026-11-27).)

### 0.6: Modeling productivity

The goal is the editing tools a working architect reaches for every hour.

| Item | Size | Notes |
|---|---|---|
| ~~Arrays, linear and radial, optionally kept as a group~~: done (`array`, AR, and `edit_array`: linear, radial, matrix, along a path and elevated, each kept as an array of groups, [arrays](docs/areas/arrays.md)) | M | Done with #777: every view, Group and Associate, and the Increment, Distribute, Distribute −1 and Spread methods |
| ~~Groups (model groups) with group types, edit group, and exclude a member~~: done (`create_group`, `model_group`, `detail_group`, `edit_group`, `exclude_member`, group types, [groups](docs/areas/groups.md)) | L | |
| ~~Pin and unpin~~: done (`pin` and `unpin`, PN and UP, keep elements where they are, and the commands that place, draw or delete them refuse them, `modify`'s placing fields included); ~~a selection filter~~ (`selection.rs`) and ~~match type properties~~ (`match_properties`, MA): done | S | |
| ~~Locked and equal dimension constraints~~: done (`constraints.rs`: padlocks and EQ on aligned and linear dimensions, kept after every command); ~~dimensions bound to parameters (labels)~~: done in the Family Editor | M | |
| ~~Copy to the clipboard, and paste aligned to the same place, to selected levels or to the current view~~: done (`copy_to_clipboard`, `cut_to_clipboard`, `paste`, [copy and paste](docs/areas/copy-paste.md)) | M | |
| ~~Join and cut geometry~~: done (`join_geometry`, `switch_join_order`, `cut_geometry`, and cut and join between forms in the Family Editor); ~~Disallow and Allow Join of walls and runs~~; ~~overlaps cleaned up in plan, section and 3D by material~~ ([material priorities](docs/areas/material-priorities.md)) | M | Done: #860, #861 and #1228 to #1234 |
| ~~Wall openings~~ cut by an outline: done as a command (`opening`); ~~wall profile editing (an elevation sketch)~~: done (an outline with holes, still holding its doors and windows, and slanted walls); left: the Wall Opening tool on the desktop, a rectangle drawn on a wall | S | ~~A door or window fills a curtain wall panel~~ (#847) |
| ~~[Wall sweeps](docs/areas/levels-walls-roofs.md) from profile families on straight and curved walls~~: done, with mitred corners, stops at openings, angled returns, vertical sweeps, end offsets, schedules, Wall: Sweep and Modify \| Wall Sweeps. In IFC each is an `IfcCovering` MOLDING of its wall. ~~Reveals~~ cut a profile into the face as a groove (Wall: Reveal), a recess in IFC. Left: sweeps on slanted walls, and sweeps and reveals that belong to a wall type | M | |
| ~~Roof fascias, gutters, downspouts and soffits from profile families~~: fascias along a roof's level eaves and up its gables done ([levels, walls and roofs](docs/areas/levels-walls-roofs.md)): hung under the deck from the roof's edge, mitred wherever the same fascia's origins meet, on one roof or two, and with three end cuts and level returns, the desktop's Roof: Fascia in a 3D view, and IFC (each an `IfcCovering` of its roof); gutters of a gutter type hung on the roof's or a fascia's edge picked, mitred only with the same gutter, Roofs > Gutters and their schedule, and Roof: Gutter, with end caps, half-round and K-style starters, and downspouts back to the wall (Roof: Downspout); roof soffits as Revit's, a sketched element of its own with Pick Roof Edges and Pick Walls, its lines locked to them, a layered type, a height offset and a slope arrow; left: fascias on extruded and shaped roofs, a rake mitred with an eave, and gutters and downspouts in IFC | M | |
| Guided snapping on every axis in the 3D view, as ArchiCAD's: tracking guides along x, y and z from the points the cursor has rested on, smart axes that line up with the element under the cursor (a wall's run, a slab's edge), and their crossings; today the 3D view's Move, Copy, Rotate and Mirror snap as the level's plan snaps, and on a side's plane to corners, edges, levels and 10 mm | M | ~~Magnetic guides and length detents for a wall end dragged in 3D~~ (#817); the rest is left |
| ~~Room separation lines~~; ~~room bounding on and off per wall~~ and per column | S | Done: room separation lines (`room_separator`, an `IfcVirtualElement` in IFC); walls' and columns' `room_bounding` turns off |
| **Curtain walls**: ~~a grid pattern with panel and mullion types, an editor for it, fit and justification, butt and mitre joins, one part's own type, a wall in a panel's place, panels and mullions shown, hidden and painted apart in a view, corner mullions, a wall's own grids, added or moved by hand, Tab through its parts and grids, Fit Evenly, restarting the row pattern at the levels a wall crosses, segments of a grid taken off to merge panels, curved walls (faceted) and slanted ones, Revit import of curtain walls, a door or a window in a panel's place, a Typical Panel and panel walls (#847), brick and stepped patterns by an offset for each row or column, and the whole pattern turned, 45° making diamonds~~. Left: more patterns (triangles, hexagons, random widths, a sequence of panel types) with ready-made ones to pick from; staggered and turned patterns on curved walls and with grids of their own; sizing by clear glass; embedding in a basic wall; curtain systems on faces; mitred profiled mullions (mullions shaped by a profile family are in, with butt joins); silicone joints between panels; saved patterns; IFC import of curtain walls | XL | |

Not scheduled yet: stacked walls as a type and in-place elements. ~~Floor and roof shape editing by sub-element~~ is done
(`edit_shape`, `add_point`, `add_split_line`, `reset_shape`).

**Exit criteria**: a typical office facade (a curtain wall, groups of repeated bays, an array of columns) can be modeled
in the desktop and by an agent.

### 0.7: Documentation set

The goal is a printable, coordinated drawing set.

| Item | Size | Notes |
|---|---|---|
| ~~Duplicate view (with or without detailing) and dependent views~~: done for plans (`duplicate_view`, DP); ~~section and elevation duplication with or without detailing~~: done (`duplicate_view`, Project Browser > right-click a section or an elevation > Duplicate or Duplicate with Detailing), with independent settings and annotations that can be copied with their references. Left: dependent sections and elevations, and duplication of sheets (~~3D views and schedules~~: done) | M | |
| ~~Detail lines, filled regions, masking regions, line styles~~: done (line patterns and styles, detail lines a line a click or as a polyline, the shared sketch solver, fill patterns, filled region types, filled and masking regions); left: the rows below | M | |
| ~~Line draw tools for detail lines, sketches and walls~~: done (rectangle, inscribed and circumscribed polygon, circle, start-end-radius, centre-ends, tangent end and fillet arcs, spline by control points and through points, ellipse and partial ellipse, polyline, Pick Lines, Sides, Radius and Offset; Join into Polyline and Explode Polyline; splines and ellipses in a form's sketch in the Family Editor too); Fillet Arc and Pick Lines for walls too; ~~Pick Faces~~ for walls on a mass's faces done too | M | |
| ~~A line style for each of a region's boundary lines, or invisible~~: done | S | |
| ~~Split, Trim/Extend to Corner, Trim/Extend Single and Multiple Elements and Offset for detail lines and sketch lines~~: done (Split takes splines, a spline through points within 0.05 mm; grips on a detail line's handles; snaps to their ends, centres, quadrants, tangents and nearest points; Align, to another line or a wall; on the desktop a sketch's Trim, Offset, Split, Fillet, Join, Vertex and Convert Spline are the window's, not commands) | M | |
| ~~Draw tools, from trying them~~: done (typed numbers for shapes with Tab, Show Centre, Fillet and Offset previews, picks lit, Trim/Extend to Corner on the selection, double click and right-click Finish Drawing, the Offset bugs in sketches, icons) | S | |
| ~~Fill patterns~~: `.pat` import and export, an editor for patterns of many line families, and model patterns aligned, rotated and locked to a line on regions, floors, ceilings and toposolids, and drawn on walls and roofs in sections and elevations, where a wall's is aligned, rotated and locked too, to a roof's slope as well: done, as are roofs' own, a slope at a time, one set of courses in plans and elevations, and curved walls'; left: walls both curved and slanted; a `.pat` file is read up to 2,000 patterns and the reply names 100 of those left out | M | Open requests: #796 (origin and rotation of textures and fill patterns), #795 (curved walls map textures distorted) |
| ~~Detail annotation~~: done (insulation along any curve; Linework in plans; Detail Groups, placed, turned, mirrored and ungrouped; repeating details along a line; ~~Edit Group in place, model groups, group types~~, [groups](docs/areas/groups.md)); ~~detail groups placed in sections, elevations and on sheets~~; left: in ceiling plans | M | ~~Hiding whole detail and model groups in a view~~ (#877) |
| Better than Revit: line patterns and fill patterns made from lines drawn on a plan, as Archicad and pyRevit's pattern maker do: ~~fill patterns~~ done (Fill Patterns > New Pattern > Custom, `make_fill_pattern`), and ~~line patterns~~ as a command (`make_line_pattern`); left: Line Patterns' screen for it | M | |
| ~~Drafting views~~, detail components (2D families), legends | L | ~~Drafting views~~: done (`drafting_view`, `replace_view`, reference callouts; [drafting views](docs/areas/views-and-graphics.md#drafting-views-and-replace-view)). A Type Elevation draws a door's or a window's front elevation in a drafting view, and a Graphic Schedule lists their types with theirs ([graphic schedule](docs/areas/schedules.md#graphic-schedule), #807 and #819): done. ~~Detail components~~: a `detail_item` family category placed with `detail_component`, ~~line-based ones and their draw order~~ too ([detail items](docs/areas/detail-items.md)); left: their constraints, Scale, repeating, schedules, tags and nesting, and legend entries that draw each type as it appears in a plan (line and symbol entries), which issue #807 details |
| ~~Annotation types: tag types (text types and dimension types too)~~: done (`tag_type`: what a tag says, its parts, shape, leader and family, a kind's default) | M | Done: ~~#894~~ (tags in sections and elevations that follow what they name) and ~~#873~~ (a tag's orientation: horizontal, vertical or along what it names) |
| ~~Area plans, area sets (gross, rentable)~~ and colour-fill legends by parameter | L | Done: area lines, areas, types, plans and the Area Summary, by command and in the desktop app ([area plans](docs/areas/area-plans.md)); the legends are to come |
| Plan regions (a local view range), and depth cueing in sections, elevations and 3D views (what is further off drawn fainter) | M | |
| A format for revisions' dates, and a revision table in the ready-made title block ([revisions](docs/areas/revisions.md)). ~~Revision systems and a sheet list's Revision Register~~ are done. The list, its numbering sequences (by project or by sheet), Revisions on Sheet, clouds, their schedule and tags as families, and both tables are done | S | |
| ~~Title blocks are families~~: a title block family placed on a sheet by its sheet type, its paper its type's, its labels the sheet's built-in parameters, the project's information and the project parameters for Sheets and Title Blocks, no built-in title block ([plan](docs/titleblock-families-plan.md), stages 1 to 3 and its sheet types, with text and label boxes with grips and region types, #852), ~~and a basic one to load~~; left: pictures, nested annotations and CAD in them (stages 4 to 6), labels that wrap or shrink a long value to their width (the old built-in title box fitted the project name, sheet name and number to their cells; a label doesn't yet), and view titles under viewports as types | M | |
| ~~Viewports as windows onto their views: a view edited on its sheet, viewport types~~ (done), and Object Styles' annotation categories, subcategories, colours and patterns. Paper space, Line Weights and Object Styles (each model category's pens, cut and seen) are in: every view has a scale (named in feet and inches as architects and engineers do), lines are pens 1 to 16 whose widths the project's Line Weights give by scale, and 0 a hairline at any scale | M | ~~An editable `{Parameter}` template for a viewport's title~~ (#890), ~~its format, place and visibility by viewport type~~ (#979); issue #808 asks for the same and is still open |
| ~~Print dialog: sheets to PDF or a printer, sizes, ranges, colour or monochrome~~: done in File > Export… (Ctrl+P), with print sets and the Publisher ([export](docs/areas/export.md)) | S | Done: the export preview shows pictures, a sheet's 3D views included, folder paths in the status box are links, and a PDF sheet may have the projected edges of its sections and elevations as vector lines (`pdf.vector_projected_edges`) |
| The rest of Revit's view control bar: Show/Hide Crop Region and Crop View buttons on the bar (both are in Properties and on the View tab), Sun Path (~~shadows~~ are done: Graphic Display Options), Temporary View Properties, a visual style for plans and sections (scale, detail level, visual style, Temporary Hide/Isolate and Reveal Hidden Elements are done, and view templates control the first three; ~~a detail level for the 3D view~~ is done; Crop View is on the View tab) | M | ~~Parallel and axonometric 3D views on sheets~~ (#883) and ~~letter spacing in text types~~ (#884). Issue #679 asks for Graphic Display Options in a plan view |
| ~~Keynotes~~ from a user-supplied keynote table (no bundled third-party data): on types, materials and places, in tags and in a legend (of the whole project or of one sheet), and shared through a linked file, edited and synced back, done ([classification](docs/areas/classification.md#keynotes)) | S | |

**Exit criteria**: a small house's permit set (plans, reflected ceiling plans, sections, elevations, details, schedules,
an area plan and the revision history) prints from BIMCraft alone.

### 0.8: Families and content, the rest

The Family Editor is done: a family document for every family with its own views, reference planes and lines, sketch mode,
the constraint solver, nested families and visibility settings (see [docs/areas/families.md](docs/areas/families.md)). What is
left is mostly content. ~~The series of pull requests that deepened the Family Editor~~ is merged: model lines in project views
(#774), nested families chosen by a Family Type parameter (#854), face paint (#857), Cut and Join Geometry (#860, #861), family
subcategories (#790, #816), the family's own styles and line and fill tools (#843, #844), regions on the shared sketch code
(#856) and the drawing and view refinements (#878 to #882, #885, #898).

| Item | Size | Notes |
|---|---|---|
| ~~Family editor sketch mode~~: done (sketches drawn on screen, extrusions, blends, revolves, sweeps and swept blends and their voids; reference planes and lines drawn in the family's views; a work plane per form; Pick Lines with Lock); left: 3D sweep paths and constraints on a sweep's profile | XL | ~~#843, #844, #852, #856, #879 to #882, #885 and #898~~ merged |
| ~~2D sketch constraint solver~~: done (dimensions labelled with parameters, EQ, Align and padlocks, angular dimensions, pivots) | L | |
| ~~Hosted families on floors, ceilings and faces~~: Place on Face (T16) done, on the sides of walls and the tops and bottoms of floors, ceilings and roofs; their voids cut the host (T16b) | L | |
| ~~Nested and shared families, a Family Type parameter choosing a nested type, shared nested instances as project elements, arrays of nested instances~~: done; ~~type catalogs (`.txt`)~~ by the `type_catalog` command; left: their window | M | |
| Curtain wall detail: detail items nested in a mullion's profile, so a curtain wall can show more detail in its drawings than its model has. Mullions take a profile family now; what's left is the profile's symbolic lines and nested detail items drawn where a view cuts them | M | |
| ~~Shared parameters file (Manage > Shared Parameters)~~: done (`shared_parameters` command: Revit's tab-separated layout read and written, parameters loaded into families by GUID and exported from them, Manage > Shared Parameters on the desktop, and project parameters from the file, scheduled and kept apart by GUID) | S | |
| ~~Visibility per view direction and detail level for a family's forms and symbols~~: done | M | |
| ~~Sections that cut family forms~~: done for doors, windows, casework, generic models, equipment, racks and pipe fittings and accessories (poché in the form's own shape, holes left open); furniture and fixtures are shown beyond the cut, as in Revit; left: a form's material's cut pattern in place of poché | S | ~~Straight wall faces free of seams around arched openings~~ (#878), ~~openings in the shape the family cuts~~ (issue #810) |
| A starter content library: original, openly licensed (CC0 or CC-BY) doors, windows, furniture, casework, fixtures and profiles: ~~a first library~~ is in, 400 families in 27 folders, looked through as pictures in Insert > Insert Family ([family library](docs/areas/family-library.md)); it goes on growing | L (ongoing) | |
| A curated GitHub repository of openly licensed families, browsed, previewed and loaded from inside BIMCraft (search, categories, thumbnails, versions). Clean-room content only, checked before it's accepted; the download goes through the same rules as the updater (capped, digest-checked, never run) | M | |
| Material roughness for the 3D view (~~textures~~ are done; materials' surface and cut patterns as the project's fill patterns: done) | M | Open requests: ~~#795~~ (textures rolled round cylinders, cones and spheres by themselves: done), ~~#796~~ (origin, rotation and scale of a face's texture and fill pattern together, Align Material: done), #787 and #788 (a material's "Seamless" option to show or hide joint lines between coplanar or tangential surfaces). ~~#896~~ (density, mass per m² and grade) is done |

**Exit criteria**: a user draws a parametric window in the family editor, places it, flexes its types, and it schedules
and exports to IFC correctly. Met: `crates/ui-egui/src/tests/family_exit.rs` does it through the desktop UI, and
`ci/family-window.txt` does it in CI's IFC job.

### 0.9: Interoperability

The goal is that BIMCraft fits into a mixed-software office.

| Item | Size | Notes |
|---|---|---|
| ~~DXF import (as a link or underlay in a view) and DXF export of views and sheets~~ | L | Import done: `import_cad`, `cad_layers`, `reload_cad` and `cad_query`, Insert > Import CAD and Link CAD, Visibility/Graphics' Imported Categories ([docs/areas/cad-import.md](docs/areas/cad-import.md)). Export done: DXF of any view or sheet, and DWG through the same writer (experimental) ([export](docs/areas/export.md)); ~~images and PDFs placed in plans~~ are done (`image`, Insert > Image and Insert > PDF); exploding an import into detail lines is still to come. DWG comes in through acadrust (MPL-2.0, unmodified; section 6). Use the public DXF reference. ~~Leaders (LEADER and MULTILEADER)~~ come in (#895). Open request: #519 (native CJK font rendering for imported DWG/DXF text) |
| DWG and DXF export setups as Revit's (Modify DWG/DXF Export Setup) | L | Today a view or sheet goes out as one model-space drawing: a layer a category, true colours with their nearest index, pens as lineweights, dashes as linetypes, and every fill a solid HATCH with a pattern's lines exploded into lines. To come, as named setups kept in the project and picked in File > Export: **layers** by category and subcategory, cut and projection apart, from an editable table or a standard (AIA, ISO 13567, BS 1192), and overrides by view filter; **colours** by layer, by index or true colour; **linetypes** from the line patterns, with LTSCALE and paper-space scaling; **lineweights** from the pens by a table; **hatches** as real HATCH patterns from the fill patterns (a `.pat` written alongside), not exploded lines, and solid fills only where the view fills; **text** as TEXT and MTEXT in a chosen font rather than strokes; **units** and **coordinates** (internal, Project Base Point, survey, shared); **solids** of a 3D view as polymeshes or ACIS; **sheets** in paper space with each view in a viewport, or as external references; the **version** (2000 to 2018); rooms and areas as closed polylines; and the setup's report of what was mapped. A DWG that AutoCAD and BricsCAD open without an audit fix is the test |
| ~~Print and export: File > Export… (Ctrl+P)~~ | M | Done: every format, a page preview, extents (all of a view or a region drawn in it), colour, greyscale or black and white for drawings of every format, a paper of its own size, printing to a system printer (CUPS; Windows through the PDF reader's PrintTo, untested), and PDF settings: PDF/A-1b, 2b, 2u, 3b and 4 checked by krilla as written, version, vector or raster pages, cut marks on tiled pages, title and author; a list of pages typed; print sets (Revit's View/Sheet Sets) made in their window or from views picked in the Project Browser; the Publisher (File > Export > Publisher…): publishing sets saved in the project, folders of print sets each written as a format, file names from parameters, sets passed between projects as XML ([export](docs/areas/export.md)). Left: in the Publisher, a tree of nested folders, a set sent to a printer and a page preview in an entry's settings; print setups saved in the project, a print preview of several sheets, PDF layers by category, and PDF/A-3 with the IFC attached. ~~The preview's pictures (#888), clickable folder paths (#889), vector projected edges for sections and elevations on PDF sheets (#767)~~ are in |
| ~~Revit `.rvt` reader~~, in three parts, all done: the container, metadata and element inventory (`bimcraft-cli info`); the elements into the model (levels, walls, floors, ceilings, doors, windows, columns, rooms and roofs, through `run`, `convert` and the MCP `open`); File > Open in the desktop (a thread of its own, a report of what was left out) | L | Read only under the fence in [docs/rvt-provenance.md](docs/rvt-provenance.md); `crates/rvt`, Apache-2.0 only. IFC stays the way out. ~~Curtain walls~~ come in with their panels and mullions (curved ones are left out). Left in the import: sloped floors and roofs by footprint, roofs by extrusion that are not a straight-line profile, a column's section shape, stairs and railings, groups, door swings, the join lists, and names for the categories `info` prints as bare ids (no table of Autodesk's `BuiltInCategory` values to check against a file was found). The desktop cannot cancel an import in flight. Open proposals: #800 (rebuild a native Revit model from the `export_crosscheck` skeleton through a Dynamo/pyRevit script; the maintainers found it interesting if it stays a modest PR), #452 (import `.rfa` families and `.rte` templates with their parameters — read-only under the fence, never bundled) |
| ~~Linked models: other `.bimcraft` and IFC files as references, positioned shared or origin to origin~~ | L | Done: `link` and `reload`, Manage > Link Model, a Linked Models group in the Project Browser; positioned origin to origin, base point to base point or by shared coordinates (PR #284). Links in sections' cut poché by category, a link's own view overrides, hiding or unloading one in a view, and nested links are still to come (issue #36) |
| ~~North arrow annotation~~ | S | A plan symbol points to the active location's true north in either orientation and on sheets (`north_arrow`, [coordinates](docs/areas/coordinates.md#orientation-plans-turned-to-true-north)) |
| Map: the Coordinates window shows OpenStreetMap tiles in WGS84 with the building's footprint at its place, and a click there sets latitude and longitude | M | Left from PR #284 ([plan](docs/coordinates-plan.md) stage 8). Needs a rule change, since only `crates/update` reaches the network: a `crates/map` under the same rules for hostile input, OSM's tile usage policy (a User-Agent naming BIMCraft, visible attribution, no bulk prefetching, a cache that honours the headers), off with one setting, never reached by tests. The tile server (OSM's or a configurable URL) is the owner's to decide. An offline Natural Earth world map stands in today. OpenStreetMap import with the credit kept and the place set in the first import merged (#825); the tile window remains stage 8 |
| ~~Sun: `sun` computes geometric solar azimuth and altitude for a date, time and the project's place or explicit coordinates, using NOAA's public formulas; a 3D view lit by that sun (`graphic_display_options`' `light`), with cast shadows~~ | M | Done. The Sun Path and shadow studies are under [Wanted next](#wanted-next-by-area) |
| IFC export completeness: the rest of `Pset_*Common` (`LoadBearing` and a phased project's `Status` are written), `Qto_*BaseQuantities` of the rest (~~spaces, walls, slabs, roofs, doors, windows, beams, columns, footings, members, coverings, stair flights and pipes~~ have theirs; in review: #1182, for ducts, cable carriers and cables), space boundaries, ~~classification references~~ (done: `IfcClassificationReference`s from the Classification Manager, read back too), ~~an IFC4x3 option~~ (done: IFC4.3 ADD2, and IFC2x3) | L | Keep validating with IfcOpenShell |
| ~~glTF 2.0 and OBJ export (for visualisation and the web)~~ | M | Done, with STL, through the export engine ([export](docs/areas/export.md)) |
| U3D export, and 3D PDF (a PDF page holding the model as U3D) | L | The last format the export engine lists as planned. No Rust library writes U3D, so an encoder of our own from the public standard (ECMA-363); 3D PDF then embeds it through the PDF writer |
| gbXML export (rooms and spaces, surfaces, openings) for energy tools | M | |
| ~~BCF 2.1 and 3.0 issues with viewpoints~~ | M | Read issues and open their cameras, select components and apply host visibility. Export 3D views with snapshots or clashes with a viewpoint per pair. Left: issue editing and advanced viewpoint display |
| CSV import of parameters' values: ~~instances'~~ done, types' left | S | Instance values import through `parameter_values_import` ([parameters](docs/areas/parameters.md)). Type values remain open |
| ~~Clash detection between categories (solid intersection), reported as BCF~~ | M | Check tessellated closed solids in the host or a one-level federation. Left: live checks and view-pair filters |
| ~~Point clouds: PTS, XYZ, PLY, LAS and E57 import, shown in 3D, plans and sections, with snaps to their points~~ | L | Done ([point clouds](docs/areas/point-clouds.md)). Public specifications only (ASPRS LAS 1.2 to 1.4, ASTM E2807). A cloud is project data placed by an element, capped and thinned on import, its origin moved so survey coordinates fit. LAZ needs a LASzip port and ReCap's RCP/RCS are closed, so neither comes in. IFC4 has no point cloud in common use, so export leaves them out and says so. Issue #756 asks for point-cloud-to-native-BIM conversion (not scheduled) |

**Exit criteria**: a project round-trips through IFC with another tool with no loss of supported elements; a consultant's
DXF and IFC link in and coordinate.

### 1.0: Production-ready for one user

The goal is that someone could run a real small project on it.

| Item | Size | Notes |
|---|---|---|
| GPU renderer (wgpu) for 3D: the 3D view draws on the card by default, the processor its fallback, with surfaces seen through, ~~hidden line and wireframe~~, ~~silhouettes~~, ~~ambient shadows, point clouds~~, ~~shadows and sun~~, ~~sheets on the card~~ (#1270) and ~~walkthroughs~~ (Fly mode); ~~a section's and an elevation's picture, pan and zoom~~ ([measured](docs/performance.md#the-measure-tool-on-a-big-3d-view-and-a-sections-pan-and-zoom-on-the-card-2026-12-06)); still to come, from 0.5's caching: a plan after an edit under 16 ms at a million elements, a section's picture after an edit on the card (its mesh brought up to date), sheets and PDF from fragments, occluders by BVH | L | Done since: ~~the 3D view stays live while an edit's scene is made (#905), the fallback to the processor when the device is lost (#899), family curves refined at view scale (#898), a still camera when idle (#900), top and bottom views at ±90° (#887)~~ |
| True geometry-based vector hidden lines for sections and elevations on sheets and in PDF ([section views plan](docs/section-views-plan.md), target 9; #643). ~~Vector projected edges~~ (#767), which traces what is seen, is the option until then | L | |
| ~~A navigation gizmo~~ (done: the 3D view's axis triad, `triad.rs`, and the View house with Orient to View, #791), steering (~~orbit around the selection~~: done, an orbit turns about what is selected while that is in the picture); tiled windows (views already float in windows of their own, and palettes dock and float). Not Revit's ViewCube, which is Autodesk's trademark and design: an original one in the manner of Blender's open-source navigation gizmo (axis balls to click to look along an axis, drag to orbit), drawn in code | M | ~~A 3D mouse on Linux through spacenavd~~ (#1181, issue #492) |
| ~~Project templates~~ (done: `.bimt` files, offered by New Project and the start page); ~~shortcuts: export a set to a file, single keys~~ (done: Keyboard Shortcuts exports a set and a Markdown list, and sequences are typed plainly without Ctrl) | S | ~~An Archicad-style workspace and shortcuts~~, ~~Russian~~ (#865) |
| ~~Project Parameters window, UI/UX pass~~: done (#690 joined as "clearer window, Dictionaries in two parts, import as a comparison": tabs, footer actions that follow the tab, staged changes with Apply) | M | |
| ~~Any number of projects and families open at once, in any order~~: done, each project its own session with its own tabs, undo and autosave | L | Done: #886; ~~Starting View~~ (#902); ~~Type Properties no longer folds up~~ (#867) |
| ~~Loading families: always on the Insert tab, and a `.bimf` dropped onto a project loads into it~~: done (Insert > Insert Family, Load from File…; [family library](docs/areas/family-library.md)) | S | Under Wayland the window library hands no dropped files over |
| Accessibility: keyboard reach for every dialog and screen-reader labels (egui's AccessKit) | M | |
| Chunked files and lazy loading: a large project opened a level at a time, links as partitions ([spatial core](docs/spatial-core-plan.md), piece 9; moved from 0.5, as opening a million elements already takes seconds, not minutes) | L | |
| A file-format stability promise, with 1.x files opening in every later 1.x | S | |
| Signed installers on all three operating systems (macOS signing is wired up and waits for a Developer ID) | M | Open request: #576 (digitally signed Windows installer) |
| A documentation site: user guide, command reference generated from `catalog()`, API guide | M | |
| ~~Move interface and project translations into separate `.po` catalogs with English fallback~~ | S | |
| More interface and project languages, through community translation of the `.po` catalogs ([workflow](docs/areas/translations.md)): the desktop speaks English, Brazilian Portuguese, Spanish, Czech, French, German, Dutch, Italian, Polish, Vietnamese, Russian, Ukrainian, Turkish, Swedish and Chinese (simplified and traditional) so far | S each | In review: #1284 (more Traditional Chinese). ~~Turkish, Polish, Russian and Ukrainian project catalogs~~ are in |

**Exit criteria**: performance budgets met on a 50k-element model; no data-loss bugs open; the release passes a scripted
end-to-end project (model, document, print, IFC) on all three operating systems.

### Wanted next, by area

Tools asked for on 30 December 2026 and checked against the code: each is missing, or only partly there, and then the notes say
what is in. None is in a release yet: an order is chosen when one is taken up. Sizes are first guesses. A number that a
standard sets (a travel distance, a U-value limit, a protection level's sphere) is a building code's rule in `data/codes/`, never
in the code ([building codes](docs/areas/building-codes.md)).

Asked for too, and not repeated here because this roadmap has them already: plan regions and depth cueing (0.7), PDF layers by
category (0.9), more curtain wall patterns (0.6), the audit trail (1.x, step 2) and the analytical model (2.x, Structure).

**Views and visibility**

| Item | Size | Notes |
|---|---|---|
| Section box from the selection, elements of linked models included | S | The Family Editor has it (Selection Box). In a project `section_box` takes corners or fits the whole model, and a linked model's elements can't be selected yet |
| Linked views: a view of a linked model shown here as that model draws it, with its own graphics, tags and dimensions | M | A link's views, sheets and annotation stay out today. Goes with a link's own view overrides (0.9, linked models) |
| Quick filter: hold a key and a chosen view filter is laid over the view until it is let go, fire ratings lit by value, say | S | View filters exist, and Fire Rating is a parameter every project has; nothing in the view or the project changes |
| Exploded 3D view: storeys, categories or chosen elements moved apart, with lines back to where they belong | M | The view's alone: the model never moves. On sheets and in the exports as well |
| Sloped cut plane: a plan or a section cut by a plane at any angle, along a roof's slope or a ramp | L | Plans cut level and sections cut plumb today |
| Reveal Hidden Elements says why: hidden by its category, a filter, the view range, the crop, a phase, a design option, a template or by hand, with a button that undoes that one | M | ~~Reveal Hidden Elements~~ is in; it doesn't give the reason |
| Constraints anyone can see: a view mode that shows every lock, equality, alignment and attachment, and a list of them to go to or let go | M | ~~Padlocks and EQ~~ show on the dimension that is selected |

**Modeling and drafting**

| Item | Size | Notes |
|---|---|---|
| Pick up and inject settings, as Archicad's pipette and syringe: ~~take everything an element is set to and give it to others~~ (`pick_up_settings` and `inject_settings`, [settings alone](docs/areas/copy-paste.md#settings-alone)) or to the next one drawn, by a click in the window, choosing which settings go | M | ~~Match Properties~~ (MA) gives the type alone; the commands take the settings to give, so a front end can leave some out |
| Drawing by a reference, as Archicad's relative construction: parallel, perpendicular, at an offset or along the bisector of a picked edge, and an edge's points at halves, thirds, a percentage or a distance | M | ~~Perpendicular snaps and guides along and square to a marked edge~~ are in; divisions, bisectors and a mode that holds are not |
| Saved selection sets: a selection named, kept in the project, called back, added to and used by filters, schedules and clash checks | S | ~~Filter on a selection~~ is in |
| Plot boundary by coordinates in one step: a table of survey coordinates typed or pasted, one corner made the origin and the project's coordinates acquired from it | S | `property_line` takes points in millimetres of the project, and `specify_coordinates` is a step of its own |
| Macro recorder: what is done in the window recorded as a script to run again, edit or give parameters | M | Every action is a command already, so a recording is a list of them; it is saved as a script or a PyAddin |
| Casework and kitchen generator: a kitchen's outline and its fixed points drawn, base, wall and tall units, worktop, plinth and fillers laid out from the families in the project | L | The family library has kitchen families; the layout stays editable and is worked out again when the outline changes |
| Learning in the app: a tool's tip that opens, after a moment, into a picture or a short clip of it at work | M | ~~Tips with a name and a sentence~~ are in. The pictures and clips are our own, and weigh on the packages' size |

**Documentation**

| Item | Size | Notes |
|---|---|---|
| Quick tags: any parameter of an element written into a text note, kept up to date | M | ~~Tag types with parts~~ and `{Parameter}` in families and viewport titles are in; a text note's words are fixed |
| Tag All in the views selected | S | ~~Tag All~~ works in the open view |
| Revision clouds by element: a cloud round an element in every view, or every sheet, where it appears, following it | M | Clouds are drawn a view at a time today |
| Sheet binders: sheets gathered in named, ordered sets with a cover, an index and numbering of their own, issued and published as one | M | ~~Print sets, the Publisher and the browser's folders~~ are in; a binder ties them together |
| A sheet under another as an underlay, to place views alike from sheet to sheet | S | ~~Views under views~~ (`underlay`) are in; sheets are left |
| FF&E schedule ready made: furniture, fixtures and equipment by room, with a picture of each type drawn from its family | S | ~~Pictures in a schedule's cells~~ are in, loaded by hand for each type |
| Interior elevations: a click in a room makes the elevation of each of its walls, cropped to the room and named after it, following it as it changes | M | ~~An elevation of any wall or edge~~ is in, one at a time |

**Model quality and working together**

| Item | Size | Notes |
|---|---|---|
| Warnings that say how to fix them: one window that lists them all, goes to each, explains it and offers the fix as a button | M | The core lists warnings for agents (`inspect`), and the desktop shows only some, one tool at a time |
| Model health dashboard: warnings, unplaced and unenclosed rooms, unused types, heavy families and imports, file size and slow views, and how they change over time | M | Needs the warnings window; rooms' warnings must get cheaper on big models first |
| Co-Work comments: messages pinned to an element or a point in a view, kept in the model file, answered in a chat-style window, resolved and exchanged as BCF | M | Co-Work shares pointers, selections and the AI chat; BCF issues are read, not written by hand |
| Linked models by version: a consultant's file that changed says so, what was added, changed and removed is lit in the views and listed, and an older version can be compared or put back | L | ~~Reload~~ is in and says nothing of what changed. Elements are matched by GUID; schedules can already be compared so (`schedule_compare`) |

**Codes, safety and analysis**

| Item | Size | Notes |
|---|---|---|
| Building code check of the whole building: areas, heights, fire compartments and ratings, fixture counts, accessibility, parking, daylight and ventilation, in one report with each finding's rule and source | XL | ~~Stairs, ramps, doors, rooms, railings and guards~~ (`code_check`, `guard_check`) and ~~property lines~~ (`site_check`) are in. What each step reads is in the [plan](docs/building-code-plan.md) |
| Egress: exits, escape paths and travel distances worked out from the rooms and doors, occupant loads and exit widths checked, drawn on an egress plan | L | The codes hold egress sections as reference only; needs a path through the rooms as a model query |
| Sun Path and shadow study: the sun's path drawn round the model, shadows by the hour of chosen days as a set of views or an animation | M | ~~The sun's position and cast shadows in a 3D view~~ are in; plans, sections and elevations cast none |
| Solar exposure: hours of sun and energy received on faces, ground and windows, coloured with a legend | M | On the shadow maps and `sun`; needs weather data for energy |
| Daylight on plans: daylight factor and spatial daylight autonomy (sDA) as a grid over the rooms, with a pass or fail for each | L | sDA needs a climate file (EPW) and a light simulation; ~~the window to floor ratio~~ is checked already |
| Energy model exported and run: zones, constructions and openings to an open engine, the results read back | L | The export is 0.9's gbXML row; running it (EnergyPlus, say, installed by the user) and showing the results are new |
| U-values and condensation: a wall's, floor's or roof's U-value from its layers, and the risk of condensation inside it, month by month (ISO 6946, ISO 13788) | M | Materials carry density but no conductivity or vapour resistance yet; limits by climate zone come from the codes |
| Wind and views: a first estimate of wind round the building, wind pressure on its faces, and what is seen from a point or a window | XL | Views first: they need only the scene. A wind flow simulation is a separate tool's work, exported to rather than written here |
| Acoustic insulation estimated from the layers: a weighted sound reduction index from mass and build-up, compared with what the rooms on each side need | M | ~~Acoustic Rating~~ is a type's parameter, typed by hand. An estimate, and it says so |
| Carbon and green building dashboard: embodied carbon by material, element and storey from environmental product declarations (EPD), and the points of a chosen rating system | L | On the material takeoff's quantities. EPD data comes from a file or an open database, its licence and source kept; a download needs the network rule in CLAUDE.md extended |
| Lightning protection by the rolling sphere: the volume protected at the chosen level, shown in 3D, plans and sections, and what sticks out of it | M | ~~Air terminals, down conductors and earthing~~ are in; the sphere's radius by protection level is planned as code data (section E12 of the [plan](docs/building-code-plan.md)) |

**Structure, construction and services**

| Item | Size | Notes |
|---|---|---|
| Steel connections: base plates, shear tabs, end plates, clip angles, seats, splices and gussets, with bolts and welds, placed at a joint and following it, scheduled and in IFC | L | Issue #893, with the copes and cuts of #891 and the braces of #901 |
| Automatic roof structure: purlins, trusses, collar ties, ceiling joists and rafter ties in wood or steel, laid out from the roof and what bears it | L | ~~Common, hip and valley rafters, ridge boards, trimmers and headers~~ are worked out today, and ~~one wood truss, placed by hand, that takes its shape from the roof~~ ([trusses](docs/areas/structure-and-mep.md#trusses)), and ~~truss families~~, whose webs are drawn in the Family Editor ([truss families](docs/areas/families.md#truss-families)), and ~~trusses laid across a roof at a spacing~~, with one callout; next, gable-end trusses and the jacks of a hip's end |
| Reinforcement of any element by rules: walls, stairs, ramps, roofs and slabs on the ground, with bars at openings and laps between hosts | L | ~~Beams, columns, footings, strip footings and floors~~ (`reinforce`) are in |
| Masonry coursing: walls, openings and piers checked against the block's module and mortar joint, the nearest fitting sizes offered, courses drawn and blocks counted | M | The module is the wall type's; nothing of it is in |
| Precast panels: walls and floors split by the largest panel's size and weight, joints and openings respected, connections, lifting points, marks and panel drawings added | L | Shares its parts with the steel connections |
| Ducts and heating and cooling pipes sized by themselves, from the airflow or load at each terminal, by friction or velocity | L | ~~Cold water, drains, vents, storm drains, hydrants and irrigation~~ are sized on the model; ducts have no flow yet |

**Presentation**

| Item | Size | Notes |
|---|---|---|
| Rendering: a live link to a rendering tool, the open-source Blender first, that follows the model, its materials and its cameras; or a renderer of our own with presets that look good as they are | XL | ~~glTF, OBJ and STL~~ go out by hand, and a Datasmith prototype is in review (#358). Material roughness (0.8) comes first; the link stays on this machine |

---

## 4. API, MCP and automation track

This runs alongside the releases, roughly one item per release, because agent use is BIMCraft's distinguishing strength.

| Item | Size | Target |
|---|---|---|
| **JSON Schema for every command's params** (generated from typed param structs), exposed in `list_commands` and as MCP `inputSchema`s | L | 0.5 to 0.6. RFC merged (#782); ~~headings first, details on request~~ (#853); ~~a `schema` command, `capabilities`, search and evals~~ (#859). Left: params as typed structs, and a schema for each as an MCP `inputSchema` |
| Structured errors: a code, a field path and a suggestion, not only text | M | 0.6 — RFC merged (#782), not implemented yet; a field `modify` doesn't know already names the nearest one |
| ~~**MCP attached to the running desktop**~~: done through the window's control port and `mcp --connect`; `desktop_context` gives agents the selection and the active view (the camera not yet), and `desktop_show` lets them move the view and select, where the user allows it | L | 0.6 |
| MCP resources (the model summary, element JSON, rendered views by URI) and prompts (for example "model a house from this brief") | M | 0.6 — not started |
| MCP streamable HTTP transport and multiple sessions | M | 0.7 — not started |
| Richer queries: ~~by parameter value, room, host and 3D bounding box~~ (done through `query_elements`). Relations bounded by and joined to remain | M | 0.7 |
| Change notifications: which elements a command touched (also needed for incremental validation and worksharing): ~~the engine's~~ done (each model's change journal, and `script`'s `dry_run` lists what it would make, change and remove); left: notifications sent over MCP | M | 0.5 (engine) and 0.7 (MCP). The central folder's borrow/lease/publish log is reachable through MCP (#842, merged) |
| Python bindings (PyO3) of `Session`, for scripting and notebooks | M | 0.8 — RFC #782 adds a generic PyAddin example; the bindings are not started |
| A stable API version, a deprecation policy and semver on the command set | S | 1.0 — not started |

---

## 5. After 1.0

### 1.x: Collaboration and worksharing

The command architecture is a strong basis: every change is already a JSON command that can be replayed. Build it in
stages, each useful on its own.

1. ~~**Links**~~ (done in 0.9): coordinate by reference, with no simultaneous editing.
   ~~**Co-Work**~~ (built after 0.11): live co-editing on one person's window, Google-editor style. The host's window holds the
   model, guests on the LAN or at an address join with a code, see each other's pointers, cameras and selections, undo their own
   edits, and share the host's AI chat. There is no server, no offline work and no element ownership, so it doesn't replace
   step 3 ([Co-Work](docs/areas/cowork.md)).
   **Co-Work that scales** (started after Co-Work; the slices are in [COWORK-PLAN.md](COWORK-PLAN.md), "Next"): small edits
   stay live, heavy content moves in the background, and project-wide changes take a short sync. Done: a copy that can't keep
   step ends its session and says why, presence sends only each person's latest, a settings change sends only what changed,
   heavy settings (pictures, PDFs, scans, drawings, families) go by the entry that changed and big messages in the background
   between the live ones, what someone is editing is theirs for the moment (leases), a guest's edit shows at once and is put
   right by the host's answer, a dialog that changes the whole project takes it for a moment while the others' edits wait,
   and a guest that lost the line comes back from the last delta it had. Still to do:
   - **Content by hash, with placeholders** (M): a heavy entry named by the hash of its content, so a window that hasn't it yet
     shows a placeholder with how much has come and later deltas never wait behind it; a guest's import read on its own machine.
   - **Borrowing** (M): a level or a workset someone works on alone, even offline, published as one batch. ~~Elements
     borrowed as they are edited, and central models in a shared folder, in desktop Co-Work~~ are done (#864, below).
   - **A relay**, after these: a session needs no forwarded port and the host's upload is one stream; it changes the transport, not
     the lanes.
2. **History and diff** (M): a project keeps its command log with authors and times; compare two versions by element
   GUID; restore a version. This is useful alone and is the foundation for the next step. It is the **audit trail** too: in a
   Co-Work or central project, who changed what and when, for the project, an element or a sheet, kept in the file after the
   session ends, filtered and exported. Today a session's undo steps say who made them (`Step::by`) and a central folder's log
   names its writers, but nobody can read either as a history.
3. **Central model with element ownership** (XL): `bimcraft-server` (Rust, self-hostable) holds the central model.
   Clients keep a local copy, borrow the elements they edit (ownership per element, worksets as groupings for
   visibility and loading), and synchronise by sending command logs that the server replays and validates with
   `Model::check`. Conflicts are prevented by ownership rather than merged, which is the conventional and predictable
   BIM model. This has started early in a folder-based form, from discussion #705: the central folder log
   (borrow/lease/publish, with writer identities and recovery) is merged for agents through MCP (#842, worksharing step 2,
   3/3), and so is ~~a central folder made or opened in desktop Co-Work, which borrows the existing elements a first edit
   touches and rolls the whole edit back when another writer holds one~~ (#864, steps 3a–3b). The self-hostable server and
   workset-level borrowing remain.

Real-time co-editing and a browser viewer (a WASM build of the core) are possible after that, with ownership still
governing edits. The prerequisites are scheduled above: GUIDs, change notifications, the versioned format and
incremental validation (0.5), and links (0.9). Two experiments are open: #406 (a three.js web viewer that opens the `.glb`
a save can write with `viewer: true`) and #116 (the egui window built for WebAssembly).

### 2.x: Disciplines

| Discipline | First slice | Size | Notes |
|---|---|---|---|
| **Structure** | First slice done: beams, structural columns, isolated and wall footings, structural floors, with types, schedules, IFC and the Structure tab ([design](docs/disciplines.md)); wood framing of walls, studs, plates and headers worked out from the wall, of flat floors, joists, rims, trimmers, headers and bridging worked out from the floor and what bears it, and of roofs by footprint, rafters, eave and ridge boards, trimmers, headers and bridging, spliced over what bears them, with a cut list and IFC ([wood framing](docs/areas/structure-and-mep.md#wood-framing)). ~~Hip and valley rafters~~ are framed too. ~~A wood truss under a roof~~ is placed by hand ([trusses](docs/areas/structure-and-mep.md#trusses)). Left: trusses laid out at a spacing, wood framing of ceiling joists and collar ties, and of sloped floors, braces (a sloped run, `IfcMember`), joins and framing types, slab foundations, beam systems, an analytical model exported to open formats | L | ~~One concrete check that reads any code's limits~~ (#848), ~~signed start and end extensions of beams~~ (#892), ~~materials with density and grade~~ (#896). Open requests: #901 (vertical and diagonal bracing, non-horizontal members), #891 (steel beam copes and cuts), #893 (basic steel connections). More under [Wanted next](#wanted-next-by-area): steel connections, an automatic roof structure, reinforcement of any element, masonry and precast |
| **Site** | First slice done: toposolids from a sketch, points (hull or concave outline), a points file or a drawing's contours, elevation points and split lines through the floor shape editor (Add Point, Add or Remove Point), Simplify Surface, Edit Boundary, Contour Display by type with Label Contours, Smooth Shading, sub-divisions with their own type and offset, 3D, schedules and IFC; property lines with bearings; all on the desktop's Site tab (Model Site, Modify Site, Context). Left: the [Site tab's next steps](#site-tab-next-steps) below | L | ~~#454 (a terrain surface from survey points, contours and breaklines) and the Site tab built on it~~ are in. Open requests, not scheduled: #757 (scan-to-BIM from scanned drawings), #756 (point cloud to native BIM) — both suggested as scripts or plugins rather than core |
| **Massing** | Extruded and lofted masses (including blends between outlines with different corner counts and a lean for a sloped mass), mass floors you can run again, gross floor area, Show Mass, and walls, floors and roofs by face that follow the mass on Update to Face are in. Left: revolved masses, curtain systems by face, and elements that follow the mass by themselves | M | |
| **MEP** | First slice done: the Plumbing, Electrical, SPDA (lightning protection) and Data tabs, designed with Structure's in [docs/disciplines.md](docs/disciplines.md): pipes, conduits, cable trays, wires, conductors and cabling as runs in systems (`IfcSystem`), fixtures, fittings, boards, devices, terminals, outlets and racks as family categories with starter families of their own drawing, schedules, IFC out and back. Electrical devices carry connectors (voltage, poles, load and power factor for each type). A family says which fixture or fitting it is (`kind`), which IFC writes as its predefined type and reads back. Done since: ~~pipe connectors and the pipe network~~ (`network`), ~~sizing~~ (cold water, reservation, sanitary drains and vents, storm drains, hydrants, conduit fill, circuits by NBR 5410), ~~circuits and panel schedules~~ (`circuit`, `panel`, `panel_schedule`, on sheets) and the electrical settings. ~~Drains drawn at a slope, drainage fittings by direction, and the plumbing sizing commands on a system of the model, applying their sizes~~ (routing R-7). ~~Pipes, ducts, trays and conduits in plan by detail level (one line or two), rise and drop marks, breaks where one passes under another, fitting schedules by carrier with cut lengths, and IFC ports joined pairwise, read back as a fitting's runs~~ (routing R-5). ~~Drawing pipes, ducts, trays and conduits with their fittings shown before the click, Size, Slope and Inherit on the Options Bar, connector snaps, a fitting's + and − grips, Show Disconnects, Connect Into, Cap Open Ends, Reapply Type, Change Slope and the Routing Preferences dialog~~ (routing R-6). ~~Auto-routing: `route` round obstacles (A*, walls crossed at a cost, an elevation band or the ceiling void, drains at the code's slope) and Generate Layout (network, perimeter, intersections, and a tree round obstacles), with its panel; Connect Into goes round obstacles~~ (routing R-8). ~~Ducts, trays and conduits: taps on a main left whole, transitions at the code's side angle, rectangular elbows falling back to a square throat with vanes, a duct or tray turned on its side (`roll`), tray bends by their plane, conduits landing on a tray joined through it, conduit bends at the code's radius or bent in the run~~ (routing R-9; the routing plan's R-1 to R-9 are done). ~~Runs drawn in every view (sections, elevations, 3D on the active work plane), risers from a changed offset, a type's system and its colour, insulation, bodies by detail level (hollow, a ladder tray, a line), standard fittings for every type and the HVAC tab~~. ~~Visibility/Graphics by fixture category~~. Left: ducts' and heating pipes' sizing, air terminals with their airflow, and what [Wanted next](#wanted-next-by-area) lists | XL+ | Next discipline requested: #444 (an HVAC / air-conditioning module with its own tab, equipment, ducts and terminals; a maintainer marked it on the roadmap and asked for a contributor). Open requests: ~~#603 (pipes joined with rounded connectors at edges in 3D)~~ (fittings placed at joints by the routing solver) |

Structure and site come before MEP: they are smaller, they reuse the existing solids and hosting, and architects need
them sooner.

#### Site tab next steps

The Toposolid as Revit 2024–2026 has it, what users of it complain of, and the tools a site plugin adds, recorded on 17
December 2026 after the first Site tab slice. "Not scheduled" throughout: an order is chosen when one is taken up.

**The toposolid, the rest of Revit's**

- ~~**Split Element**: a toposolid cut by a sketched line into two, each keeping its points.~~ (S-1: `split_toposolid`,
  a line across or a closed loop; a toposolid may have holes.)
- ~~**Graded Region**: the existing toposolid copied as demolished in its phase, the copy the proposed ground; Cut, Fill and
  Net Cut/Fill worked out exactly, surface against surface, never from the type, and in schedules.~~
  (S-2: `graded_region`, `cut_fill`, and Cut, Fill and Net Cut/Fill in schedules and Properties.)
- ~~**Excavate**: a floor, roof or other toposolid cutting it, removable later, and after it has been sub-divided.~~
  (S-1: `excavate`; a component cuts by its box.)
- ~~**Every view**: drawn in every plan, section and elevation, with its type's cut pattern; today only its own level's
  plan.~~ (S-3: sections cut it layer by layer, other levels' plans cut it at their cut plane, elevations show its
  silhouette.)
- ~~**Hosting**: site and parking components, planting and railings on it (and on its sub-divisions); a slab edge as a curb;
  walls attaching their base to it.~~
  (S-4: components, walls' bases and railings stand on it and follow it; a slab edge as a curb is S-8.)
- ~~**Picking and annotation**: snaps to its points, picking by its fill, tags, spot elevations and spot slopes on it, paint,
  and a Visibility/Graphics surface-pattern override.~~
  (S-4.)
- ~~**Fast edits**: re-triangulating only what an edit touches, with a preview while dragging, so a survey of thousands of
  points edits as quickly as a small one.~~ (S-5: under 50 ms for one point of 18,769.)
- ~~**IFC import**: a `.BASESLAB.` slab comes in as a toposolid, not a floor.~~ (S-6: and terrain goes out as
  `IfcGeographicElement` `.TERRAIN.`.)

**Complaints to stay clear of** (from the Autodesk forums and support articles)

- ~~A pattern distorting on a sloped or shape-edited top, and a section's cut pattern~~: the plan's is laid in one frame
  (#908), and a section's in the view's (S-3).
- A sub-division or a split refused because a point lies on its line.
- ~~Cut and fill drifting when the boundary or the type changes.~~ (S-2: worked out between the two tops alone.)
- ~~Contours between whole numbers: contours at exact multiples from a chosen datum (the base point or the survey
  point).~~ (S-1: a toposolid type's `contour_datum`.)
- A point below the base: allowed already; ~~a flat bottom through a variable layer~~ (S-0: a toposolid type's Variable
  layer keeps its bottom level under its lowest point; S-2: `flat_bottom`, a level bottom at a height of its own).
- ~~Imports with spikes and holes: #454 reports noise; filtering outliers is left.~~ (S-1: `toposolid_import`'s
  `outliers`.)
- Planting lost on sub-divisions, or when a toposolid is made again.

**New tools**

- ~~**LandXML**: surfaces, breaklines and contours in; toposolids and floors out (the schema is public).~~ (S-6:
  `landxml_import`, `landxml_export`, and toposurfaces, terrain kept as it came.)
- **Matching surfaces**: ~~a floor draped on the toposolid, Floor to Toposolid~~ (S-7: `floor_from_toposolid`,
  `shape_by_topography`; a pad joined to the ground is that and `excavate`); ~~a path~~ (S-8, then the `hardscape`
  category: paving that follows the ground, with curbs as elements of their own).
- ~~**Interpolation**: the height at any picked point, its slope and its aspect (#916: `ground_at`); a point's
  height between two or three known ones, a grade between two points, and picking it in the desktop~~ (S-7:
  `interpolate_point`, `grade`, Site > Surface Tools).
- ~~**Irrigation**~~ (I-1: the Irrigation Pipe, Irrigation Sprinkler and Irrigation Valve categories, pipes that follow the
  ground at a depth, drip lines; I-2: spray, rotor, impact, bubbler and drip heads with radius, arc and flow, on the ground or
  a floor, their coverage and symbols; I-3: pumps and taps, zone and master valves, valve boxes, zones and what each pipe
  carries, their checks, sizing by velocity and colours; I-4: the sprinkler, valve and zone schedules, run times from the plants'
  water need, Irrigation Check; [irrigation](docs/areas/irrigation.md)). No Revit plugin does it natively.
- **Plants** (S-9a: the library itself, `plants.rs`, 4,739 plants from open sources, read on demand; S-9b: the planting
  category, a type's plant and its parameters, the project's plant databases with search, import and export, and Manage >
  Plant Database; S-9c: the generic families and their plan symbols, growth with age, planting areas, the planting
  schedule and the Plant List, Site > Planting; then ages, IFC and a season for planting areas, lighter shapes by detail level, New Plant and Duplicate; then a 3D view's plants as none, simple or low poly; left: outline, a flat picture turned to the camera, and high poly):
  a planting category with a database (botanical and common name, mature height and spread, growth rate, water
  need, hardiness zone, native, evergreen, sun, bloom season); a generic stylised 2D symbol and 3D shape by habit (round,
  cone, column, shrub, groundcover) sized by age; a plant schedule, planting areas with a mix and a density scatter, and a
  line scatter for hedges.
- **Analysis**: ~~areas by bands of elevation and slope, mean slope and height~~ (#916: `terrain_analysis`); ~~the
  bands coloured in plans with a legend, aspect, and a cut and fill heat map between the existing and the proposed
  ground~~ (S-7: a view's `surface_analysis`); left: the colours in 3D, and a schedule of the bands.
- **Ground from elsewhere**: ~~a LAS point cloud's ground points (class 2, `cloud.rs` reads them); open elevation data
  through geofetch~~ (S-12: `toposurface_from_cloud`, `fetch_elevation`; Create Toposolid makes ground of either); left:
  aerial imagery as its texture.
- ~~**Stormwater**: flow arrows and catchments, runoff coefficients by surface material, feeding `storm_size`.~~ (S-10:
  `flow`, `catchments`, `drainage_check`, a view's `flow`; left: the arrows in 3D, and walls and kerbs turning the water.)
- ~~**Property line checks**: setbacks, buildable area, site coverage and floor area ratio, from `data/codes/`.~~ (S-13:
  `site_check`, a property line's limits, its buildable area in plans and volume in 3D; left: height planes that slope from
  a boundary, and towns' zoning as amendments.)
- ~~**Paths and roads**: an alignment draped on the ground with a cross-slope, curbs and curb ramps.~~ (S-8: `path`,
  `curb`; a path is a sub-division with a centreline, and a curb stops where another path meets it.)
- **Terracing and retaining walls**: ~~walls whose tops follow the ground or step with it, their bottoms following it,
  stepped or straight, with a railing along each level run~~ (#916: `retaining_wall`); ~~terraces~~ (S-8: `terrace`, and a sub-division's
  level top); left: walls that follow the ground when it changes, and an unfolded elevation of a wall chain for its
  drawings.
- **Scatter**: ~~components scattered over an area by a density or on a grid, a mix by weight, on the ground, in a model
  group; rows along a line~~ (#916: `scatter`, `hedge`); and Site > Hedge in the desktop, a hedge an element of its own whose
  line and values change afterwards; left: a
  component's scale.
- **Numbering**: ~~elements numbered in a row into a parameter, by ids or along a line~~ (#916: `number`).
- **Ground from flat contours**: ~~contour lines imported flat, their pieces joined and their heights worked out from how they
  lie and from the heights written in the drawing~~ (`flat_contours`, Site > Flat Contours); left: contours drawn in the project
  with detail lines, and a ground from the edges of the elements round it.

---

## 6. Risks and decisions

- **Software 3D rendering** won't scale. A GPU renderer (wgpu) is the largest single technical bet. It started in 0.7 behind the
  existing `Scene` abstraction and is now the 3D view's default where a card is available, with the processor as its reference
  and its fallback; see [performance](docs/performance.md).
- **Whole-model rebuilds** after every command were simple and safe, but they set the ceiling on model size. The
  incremental check (0.5) keeps the "validate in one place" rule: still one `check`, just scoped; derived results and
  views are the part still to make incremental.
- **DWG.** Read through acadrust (pure Rust, MPL-2.0, its DWG code ported from ACadSharp, MIT, after the Open Design
  Alliance's published specification), used unmodified as a separate library behind the apps' `dwg` feature (`crates/dwg`):
  MPL-2.0's copyleft covers its own files only, so it suits MIT or Apache. Its decoder can't be interrupted, so the apps run it
  in a child process; a file that brings it down takes only the child. DWG is written through the same library from the
  DXF the export makes, marked experimental until its files are proven in the programs that read them.
- **The family editor's sketch mode** is as big as a small CAD program. Keep text, JSON and form-defined families working
  throughout, so agents and power users never wait on it.
- **egui** suits a thin UI, but dense dialogs (schedules, V/G, the family editor) push it. Keep the core UI-free so a
  second front end (web or WASM, say) stays possible.
- **Worksharing arrives in two shapes.** The central model is being built first as an immutable folder log that any client
  can replay and validate, with per-element leases and borrowing (merged for agents through MCP, #842, and for the
  desktop, #864), and a browser viewer beside it (#406) or the whole window in WASM (#116). The self-hostable server in
  step 3 is still the long-term shape; the folder log shares its log, ownership and recovery rules so the transport can
  change without changing the model.
- **The catalog is the API.** Agents discover commands through `catalog()` and `list_commands`, so discoverability (schema,
  capabilities, search) is treated as a feature of its own (#859), as the family/curtain-wall work showed when an
  agent reported a feature missing that the model already had.

---

## 7. Open pull requests

Open against `main` on 30 December 2026: 54 pull requests (14 marked draft). Ready ones are waiting on review; a draft is a prototype,
a stacked branch or work still being tested. Nothing here is counted as done in the sections above. ~~The 66 open on 17
December~~ are merged, on their own or inside a combined pull request (#1199, #1202, #1236, #1279, #1296), but for those still
listed here and a few that were closed without being merged.

### Schedules

- **#1300** Schedules: fields of rooms, hosts and the project, text formulas, shares, a column's own unit.
- **#1301** Schedules: filters of several values, blank lines, row numbers, chosen elements.
- **#1302** Schedules: lists of views, annotation symbols and materials.
- **#1303** Schedules: phases, design options, linked elements, a schedule within another.
- **#1304** Schedules: styles for single rows, columns and cells.
- **#1305** Schedules: headings down the left or right side.
- **#1306** Schedules: title, headings and width of its own on each sheet.
- **#1293** Schedules: a Modify tab of their own.
- **#1311** Schedule Properties: four tabs, the columns in one list with their formatting beside it.

### Phasing

- **#1198** feat: wall composition by project phase.
- **#1222** feat: beam and column finish layers by project phase.
- **#1223** feat: ceiling composition by project phase.
- **#1224** feat: section markers by project phase.
- **#1225 (draft)** feat: split and merge rooms by project phase.

### Families and components

- **#1288** Constrain door and window families to host wall faces.
- **#1289** Give new door and window families a parametric wall opening.
- **#1290** Pick a new host for a work plane-based component.
- **#1294** Let nested voids cut their direct host family.
- **#1291** Refine component curves after the 3D camera settles.
- **#528 (draft)** Families: opt-in SolidCraft source bridge and reproducible showcase.

### Drawing, sheets and annotation

- **#1307** Reference sections: a section mark that opens another section.
- **#1308** PDF: a section's, an elevation's or a callout's mark goes to its sheet.
- **#1309** Text types: an opaque background.
- **#1325 (draft)** Text notes: several leaders, each with its own elbow.
- **#1324 (draft)** Drafting views: lines keep the same width at every scale, as dimensions do.
- **#1323 (draft)** Dimensions: diagonal ticks line up where two dimensions meet.
- **#1321 (draft)** Dimensions: the text offset holds below the line too.
- **#1322 (draft)** Title blocks: reload a family after one of its instance parameters is removed.
- **#1317 (draft)** A selected wall's dimensions can open on location lines.
- **#1316 (draft)** Fix: lines and picture stay together in a wide window.
- **#1315 (draft)** Fix: a sheet shows a hidden door's opening and a demolished one's infill.

### Modeling, stairs and railings

- **#1278** Railings: more than one post in a type, each standing where you tick it.
- **#1297** Edit Railing: the railing drawn across the top, its parts listed by kind, a click on a part picks it.
- **#1318 (draft)** Stairs: Extend Below Base, down to the slab under a finish.
- **#1292** Measure daylight through shaped wall openings.

### Interoperability and inserting

- **#1182 (draft)** IFC export: give each pipe, duct, cable carrier and cable its own base quantities.
- **#1295** IFC import: a pipe, duct or cable swept round a bent line comes in as a run for each of its straights.
- **#1313** Fix: four commands refused for no good reason (copy, insert, revisions, parameters).
- **#1312** Fix: an insert that leaves a project unopenable, and locked dimensions that move the wrong wall.
- **#1314** Fix: roofs and floor plans of a map building that was turned or moved.
- **#1319 (draft)** Insert from File: a drafting view comes in with its drawing.
- **#1320 (draft)** Insert from File: a drafting selection brings only the definitions it uses.

### Desktop, collaboration, assistant, plugins and packages

- **#1328** Keep the selection in place during Mac trackpad orbits.
- **#1269** Type Properties: drag a layer by its grip, with room for long material names.
- **#1103** The file fence sees paths at every depth, and a guest's import takes only its own keys.
- **#875** Assistant: a local agent over ACP — BIMCraft's own tools, its work shown as it comes, and a Stop that cancels.
- **#850** Assistant: a LiteLLM provider, with the proxy's own list of chat models.
- **#802** Plugins: ABI 5.
- **#770** Core features and the first model/IO crates.
- **#1281** Build portable Windows ARM64 packages automatically.
- **#1284** Translation  > Traditional Chinese > 2026_1229_01.

### Web and experimental

- **#406** Web viewer: the model in a browser, from a .glb that save writes with viewer: true.
- **#116** BIMCraft in a browser: the window built for WebAssembly.
- **#358** Prototype Datasmith export and Unreal reimport for a synthetic wall and window.

---

## 8. Open `enhancement` issues

The 21 open issues labelled `enhancement ☝️` on 30 December 2026, grouped by the roadmap area they touch. "Not scheduled" means
recorded, not promised. ~~Closed since 17 December: #472, #492, #579, #603, #680, #773, #779, #809, #819, #831, #873, #892, #894, #895
and #896~~; #758 to #761 were taken back by their author in favour of plugins.

### Modeling, families and materials

- ~~**#795** Curved walls distort their textures~~: done.
- ~~**#796** Origin and rotation of textures and fill patterns~~: done, a face at a time (Align Material).
- **#787** A material's "Seamless" option, hiding the joint lines between coplanar faces of one material: 0.8's materials row; not scheduled.
- **#788** The same for the lines between tangent curved surfaces: not scheduled.
- **#975** Ramps of free geometry with a length that can be typed, for as-built models: not scheduled.

### Documentation, annotation and sheets

- **#808** Viewport titles that move, in the project's font, and can be hidden: ~~done by viewport types and a title template~~ (#890, #979); open until its author confirms.
- **#807** Legends usable on drawings: ~~a Type Elevation draws one door or window in a drafting view~~; line and symbol entries are left, 0.7's detail components row.
- **#762** Sheet layout and typography in the manner of InDesign (align, distribute, guides, grids): not scheduled.
- **#679** Graphic Display Options in a plan view: 0.7's view control bar row.
- **#755** Door and window schedules with elevations and sections, made automatically: ~~graphic schedules~~ are in; the sections are left.

### Interoperability

- **#519** The drawing's own TrueType font for Chinese, Japanese and Korean text in an imported DWG or DXF: 0.9's DXF row; not scheduled.
- **#800** A native Revit model rebuilt from the cross-check skeleton by a Dynamo or pyRevit script: 0.9's Revit row.
- **#452** Revit families (`.rfa`) and templates (`.rte`) with their parameters, read-only under the fence in [docs/rvt-provenance.md](docs/rvt-provenance.md), never bundled: not scheduled.
- **#756** A point cloud turned into native elements: suggested as a script or a plugin; not scheduled.
- **#757** The same from scanned drawings: suggested as a script or a plugin; not scheduled.

### Desktop, codes and API

- **#1146** Connected agents steering the window's view: ~~`desktop_show` opens a view, moves it and selects, where the user allows it~~; open until its author confirms.
- **#549** Building codes, the model, layers, checks and settings: ~~the engine and five disciplines~~ are in; the rest is the whole-building check under [Wanted next](#wanted-next-by-area).

### 2.x disciplines

- **#901** Vertical and diagonal bracing: 2.x Structure.
- **#891** Steel beam copes and cuts: 2.x Structure.
- **#893** Basic steel connections: [Wanted next](#wanted-next-by-area).
- **#444** An HVAC module: ~~its tab, ducts, fittings and routing~~ are in, and so are ~~hangers, and capacity and airflow as
  family parameters~~ ([HVAC](docs/areas/hvac.md)); equipment, terminals with an airflow and sizing are left, 2.x MEP.
