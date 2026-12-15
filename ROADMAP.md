# BIMCraft roadmap

BIMCraft is a clean-room building information modeler in pure Rust. It follows the workflow of the established BIM tools,
Revit among them, but it shares no content or text with any of them, and reads Revit's own files only under the fence in
principle 5. This roadmap is based on what the
code does today: what is missing, and the order that makes sense to build it in. What works now is in
[docs/status.md](docs/status.md), and the rules every change follows are in [CLAUDE.md](CLAUDE.md). Ideas not scheduled yet, from
other BIM tools and users' wishes, are discussed in [Discussions](https://github.com/IPedrax/BIMCraft/discussions/categories/ideas).

Sizes are rough effort for one developer working with agents: **S** a few days, **M** one to two weeks, **L** a month,
**XL** several months. There are no calendar dates. A release ships when its exit criteria are met.

---

## 1. Where it stands

[docs/status.md](docs/status.md) lists what the engine, the desktop, the CLI and the MCP server do. What shapes the plan:

- **Done lately, so not repeated below:** families (revolves and voids, doors and windows as hosted families, the Family
  Editor, adaptive families), textures by material or from a picture, Paint, favorites kept for every project, model and
  detail groups, copy and paste, project templates, Co-Work, the AI assistant, plugins and PyAddins, and packages for Windows,
  Linux (AppImage, Flatpak, deb, rpm, Arch, tarball, riscv64) and macOS. Auto-update from GitHub releases is done for the Windows installer's copy, an AppImage and the macOS app.
- **The file** is a `.bimc` project (compact JSON, or zipped with Compressed save) with a `format` version (21 now): an
  older file, `.bimcraft` and `.json` ones too, is migrated on open, and a newer one is refused, saying so. A field this
  version doesn't know (a newer one's, in the same format) is left out and named, and the rest opens; commands still refuse
  a key they don't know.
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
  through it, hidden line, wireframe, silhouettes and ambient shadows, but no sun or cast shadows yet.
- **Agents** reach the engine through the CLI and an MCP server over stdio, and `mcp --connect` attaches one to the
  running desktop, to work on the project the window has open.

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

| Item | Size |
|---|---|
| ~~Arrays, linear and radial, optionally kept as a group~~: done (`array`, AR, and `edit_array`: linear, radial, matrix, along a path and elevated, each kept as an array of groups, [arrays](docs/areas/arrays.md)) | M |
| ~~Groups (model groups) with group types, edit group, and exclude a member~~: done (`create_group`, `model_group`, `detail_group`, `edit_group`, `exclude_member`, group types, [groups](docs/areas/groups.md)) | L |
| ~~Pin and unpin~~: done (`pin` and `unpin`, PN and UP, keep elements where they are, and the commands that place, draw or delete them refuse them, `modify`'s placing fields included); ~~a selection filter~~ (`selection.rs`) and ~~match type properties~~ (`match_properties`, MA): done | S |
| ~~Locked and equal dimension constraints~~: done (`constraints.rs`: padlocks and EQ on aligned and linear dimensions, kept after every command); ~~dimensions bound to parameters (labels)~~: done in the Family Editor | M |
| ~~Copy to the clipboard, and paste aligned to the same place, to selected levels or to the current view~~: done (`copy_to_clipboard`, `cut_to_clipboard`, `paste`, [copy and paste](docs/areas/copy-paste.md)) | M |
| Join and cut geometry (wall to floor, column to wall cleanups in plan and section); Disallow and Allow Join of walls and runs are done | M |
| Wall openings (rectangular cuts) and ~~wall profile editing (an elevation sketch)~~: Edit Profile done (an outline with holes, still holding its doors and windows, and slanted walls); left: the Wall Opening tool | M |
| Wall sweeps and reveals as profiles along a wall | M |
| Guided snapping on every axis in the 3D view, as ArchiCAD's: tracking guides along x, y and z from the points the cursor has rested on, smart axes that line up with the element under the cursor (a wall's run, a slab's edge), and their crossings; today the 3D view's Move, Copy, Rotate and Mirror snap as the level's plan snaps, and on a side's plane to corners, edges, levels and 10 mm | M |
| ~~Room separation lines~~; ~~room bounding on and off per wall~~ and per column | S | Done: room separation lines (`room_separator`, an `IfcVirtualElement` in IFC); walls' and columns' `room_bounding` turns off |
| **Curtain walls**: ~~a grid pattern with panel and mullion types, an editor for it, fit and justification, butt and mitre joins, one part's own type, a wall in a panel's place, panels and mullions shown, hidden and painted apart in a view, corner mullions, a wall's own grids, added or moved by hand, Tab through its parts and grids, Fit Evenly, restarting the row pattern at the levels a wall crosses, segments of a grid taken off to merge panels, curved walls (faceted) and slanted ones, Revit import of curtain walls~~. Left: rotated, diagonal and brick patterns; sizing by clear glass; embedding in a basic wall; curtain systems on faces; custom mullion profiles; Curtain Panel door families; silicone joints between panels; saved patterns; IFC import of curtain walls | XL |

Not scheduled yet: stacked walls as a type and in-place elements. ~~Floor and roof shape editing by sub-element~~ is done
(`edit_shape`, `add_point`, `add_split_line`, `reset_shape`).

**Exit criteria**: a typical office facade (a curtain wall, groups of repeated bays, an array of columns) can be modeled
in the desktop and by an agent.

### 0.7: Documentation set

The goal is a printable, coordinated drawing set.

| Item | Size |
|---|---|
| Duplicate view (with or without detailing) and dependent views: done for plans (`duplicate_view`, DP); ~~plain section and elevation duplication~~: done (`duplicate_view`, Project Browser > right-click a section or an elevation > Duplicate), with the same cut or direction, crop, scale, graphics and underlay, independently editable and without copying annotations. Left: section and elevation duplication with detailing, dependent sections and elevations, and duplication of 3D views, schedules and sheets | M |
| Detail lines, filled regions, masking regions, line styles: done (line patterns and styles, detail lines a line a click or as a polyline, the shared sketch solver, fill patterns, filled region types, filled and masking regions); left: the rows below | M |
| Line draw tools for detail lines, sketches and walls: done (rectangle, inscribed and circumscribed polygon, circle, start-end-radius, centre-ends, tangent end and fillet arcs, spline by control points and through points, ellipse and partial ellipse, polyline, Pick Lines, Sides, Radius and Offset; Join into Polyline and Explode Polyline); Fillet Arc and Pick Lines for walls too; ~~Pick Faces~~ for walls on a mass's faces done too | M |
| A line style for each of a region's boundary lines, or invisible: done | S |
| Split, Trim/Extend to Corner, Trim/Extend Single and Multiple Elements and Offset for detail lines and sketch lines: done (Split takes splines, a spline through points within 0.05 mm; grips on a detail line's handles; snaps to their ends, centres, quadrants, tangents and nearest points; Align, to another line or a wall; on the desktop a sketch's Trim, Offset, Split, Fillet, Join, Vertex and Convert Spline are the window's, not commands) | M |
| Draw tools, from trying them: done (typed numbers for shapes with Tab, Show Centre, Fillet and Offset previews, picks lit, Trim/Extend to Corner on the selection, double click and right-click Finish Drawing, the Offset bugs in sketches, icons) | S |
| Fill patterns: `.pat` import and export, an editor for patterns of many line families, and model patterns aligned and rotated on regions and floors (Align, Pattern Angle): done; left: aligning them on walls' faces in sections and elevations; a `.pat` file is read up to 2,000 patterns and the reply names 100 of those left out | M |
| Detail annotation: done (insulation along any curve; Linework in plans; Detail Groups, placed, turned, mirrored and ungrouped; repeating details along a line; ~~Edit Group in place, model groups, group types~~, [groups](docs/areas/groups.md)); left: groups placed outside plans | M |
| Better than Revit: line patterns and fill patterns made from lines drawn on a plan, as Archicad and pyRevit's pattern maker do: fill patterns done (Fill Patterns > New Pattern > Custom, `make_fill_pattern`), and line patterns as a command (`make_line_pattern`); left: Line Patterns' screen for it | M |
| Drafting views, detail components (2D families), legends | L |
| Annotation types: tag styles (text types and dimension types are done); room tags with fields and tag families that look like Revit's (`tag` names any element with a field of its schedule, drawn as plain text, a door's in a box and a window's in a hexagon) | M |
| Area plans, area schemes (gross, rentable) and colour-fill legends by parameter | L |
| Plan regions (a local view range) and depth cueing in elevations | M |
| Revisions and a revision schedule on title blocks, after the title block families ([plan](docs/titleblock-families-plan.md)): Revit's Sheet Issues/Revisions (each revision's sequence, date, description, issued to and by, numbering by sheet or project, shown or hidden), revisions on sheets (a sheet's own and those of the clouds on it and its views), the Current Revision a title block's label reads, and a revision schedule nested in a title block family, listing the sheet's revisions as rows that grow upwards. Revision clouds are done, as a detail line drawn as scallops, with its revision as a label that `elements` lists; nothing else reads it yet | M |
| Title blocks are families: a title block family placed on a sheet by its sheet type, its paper its type's, its labels the sheet's built-in parameters, the project's information and the project parameters for Sheets and Title Blocks, no built-in title block ([plan](docs/titleblock-families-plan.md), stages 1 to 3); left: a basic title block family to load, ready-made, pictures, nested annotations and CAD in them (stages 4 to 6), labels that wrap or shrink a long value to their width (the old built-in title box fitted the project name, sheet name and number to their cells; a label doesn't yet), and view titles under viewports as types | M |
| Viewports as windows onto their views (activate one to work through it, crop it, viewport types), and Object Styles' annotation categories, subcategories, colours and patterns. Paper space, Line Weights and Object Styles (each model category's pens, cut and seen) are in: every view has a scale (named in feet and inches as architects and engineers do), lines are pens 1 to 16 whose widths the project's Line Weights give by scale, and 0 a hairline at any scale | M |
| ~~Print dialog: sheets to PDF or a printer, sizes, ranges, colour or monochrome~~: done in File > Export… (Ctrl+P), with print sets and the Publisher ([export](docs/areas/export.md)) | S |
| The rest of Revit's view control bar: Show/Hide Crop Region and Crop View buttons, Sun Path and Shadows, Temporary View Properties, a visual style for plans and sections (scale, detail level, visual style, Temporary Hide/Isolate and Reveal Hidden Elements are done, and view templates control the first three; ~~a detail level for the 3D view~~ is done; Crop View is on the View tab) | M |
| Keynotes from a user-supplied keynote table (no bundled third-party data) | M |

**Exit criteria**: a small house's permit set (plans, reflected ceiling plans, sections, elevations, details, schedules,
an area plan and the revision history) prints from BIMCraft alone.

### 0.8: Families and content, the rest

The Family Editor is done: a family document for every family with its own views, reference planes and lines, sketch mode,
the constraint solver, nested families and visibility settings (see [docs/areas/families.md](docs/areas/families.md)). What is
left is mostly content.

| Item | Size |
|---|---|
| Family editor sketch mode: done (sketches drawn on screen, extrusions, blends, revolves, sweeps and swept blends and their voids; reference planes and lines drawn in the family's views; a work plane per form; Pick Lines with Lock); left: 3D sweep paths and constraints on a sweep's profile | XL |
| ~~2D sketch constraint solver~~: done (dimensions labelled with parameters, EQ, Align and padlocks, angular dimensions, pivots) | L |
| ~~Hosted families on floors, ceilings and faces~~: Place on Face (T16) done, on the sides of walls and the tops and bottoms of floors, ceilings and roofs; their voids cut the host (T16b) | L |
| Nested and shared families: done; left: type catalogs (CSV), arrays of nested instances, a Family Type parameter choosing a nested type | M |
| Curtain wall detail, once the family editor is done: detail items nested in a mullion's profile, so a curtain wall can show more detail in its drawings than its model has | M |
| ~~Shared parameters file (Manage > Shared Parameters)~~: done (`shared_parameters` command: Revit's tab-separated layout read and written, parameters loaded into families by GUID and exported from them, Manage > Shared Parameters on the desktop, and project parameters from the file, scheduled and kept apart by GUID) | S |
| ~~Visibility per view direction and detail level for a family's forms and symbols~~: done | M |
| Sections that cut family forms: done for doors, windows, casework, generic models, equipment, racks and pipe fittings and accessories (poché in the form's own shape, holes left open); furniture and fixtures are shown beyond the cut, as in Revit; left: a form's material's cut pattern in place of poché | S |
| A starter content library: original, openly licensed (CC0 or CC-BY) doors, windows, furniture, casework, fixtures and profiles (32 families ship today: furniture, casework, doors, windows, and the Plumbing, Electrical, SPDA and Data tabs' fixtures) | L (ongoing) |
| A curated GitHub repository of openly licensed families, browsed, previewed and loaded from inside BIMCraft (search, categories, thumbnails, versions). Clean-room content only, checked before it's accepted; the download goes through the same rules as the updater (capped, digest-checked, never run) | M |
| Material roughness for the 3D view (textures are done; materials' surface and cut patterns as the project's fill patterns: done) | M |

**Exit criteria**: a user draws a parametric window in the family editor, places it, flexes its types, and it schedules
and exports to IFC correctly. Met: `crates/ui-egui/src/tests/family_exit.rs` does it through the desktop UI, and
`ci/family-window.txt` does it in CI's IFC job.

### 0.9: Interoperability

The goal is that BIMCraft fits into a mixed-software office.

| Item | Size | Notes |
|---|---|---|
| ~~DXF import (as a link or underlay in a view) and DXF export of views and sheets~~ | L | Import done: `import_cad`, `cad_layers`, `reload_cad` and `cad_query`, Insert > Import CAD and Link CAD, Visibility/Graphics' Imported Categories ([docs/areas/cad-import.md](docs/areas/cad-import.md)). Export done: DXF of any view or sheet, and DWG through the same writer (experimental) ([export](docs/areas/export.md)); ~~images and PDFs placed in plans~~ are done (`image`, Insert > Image and Insert > PDF); exploding an import into detail lines is still to come. DWG comes in through acadrust (MPL-2.0, unmodified; section 6). Use the public DXF reference |
| DWG and DXF export setups as Revit's (Modify DWG/DXF Export Setup) | L | Today a view or sheet goes out as one model-space drawing: a layer a category, true colours with their nearest index, pens as lineweights, dashes as linetypes, and every fill a solid HATCH with a pattern's lines exploded into lines. To come, as named setups kept in the project and picked in File > Export: **layers** by category and subcategory, cut and projection apart, from an editable table or a standard (AIA, ISO 13567, BS 1192), and overrides by view filter; **colours** by layer, by index or true colour; **linetypes** from the line patterns, with LTSCALE and paper-space scaling; **lineweights** from the pens by a table; **hatches** as real HATCH patterns from the fill patterns (a `.pat` written alongside), not exploded lines, and solid fills only where the view fills; **text** as TEXT and MTEXT in a chosen font rather than strokes; **units** and **coordinates** (internal, Project Base Point, survey, shared); **solids** of a 3D view as polymeshes or ACIS; **sheets** in paper space with each view in a viewport, or as external references; the **version** (2000 to 2018); rooms and areas as closed polylines; and the setup's report of what was mapped. A DWG that AutoCAD and BricsCAD open without an audit fix is the test |
| Print and export: File > Export… (Ctrl+P) | M | Done: every format, a page preview, extents (all of a view or a region drawn in it), colour, greyscale or black and white for drawings of every format, a paper of its own size, printing to a system printer (CUPS; Windows through the PDF reader's PrintTo, untested), and PDF settings: PDF/A-1b, 2b, 2u, 3b and 4 checked by krilla as written, version, vector or raster pages, cut marks on tiled pages, title and author; a list of pages typed; print sets (Revit's View/Sheet Sets) made in their window or from views picked in the Project Browser; the Publisher (File > Export > Publisher…): publishing sets saved in the project, folders of print sets each written as a format, file names from parameters, sets passed between projects as XML ([export](docs/areas/export.md)). Left: in the Publisher, a tree of nested folders, a set sent to a printer and a page preview in an entry's settings; print setups saved in the project, a print preview of several sheets, PDF layers by category, and PDF/A-3 with the IFC attached |
| Revit `.rvt` reader, in three parts, all done: the container, metadata and element inventory (`bimcraft-cli info`); the elements into the model (levels, walls, floors, ceilings, doors, windows, columns, rooms and roofs, through `run`, `convert` and the MCP `open`); File > Open in the desktop (a thread of its own, a report of what was left out) | L | Read only under the fence in [docs/rvt-provenance.md](docs/rvt-provenance.md); `crates/rvt`, Apache-2.0 only. IFC stays the way out. ~~Curtain walls~~ come in with their panels and mullions (curved ones are left out). Left in the import: sloped floors and roofs by footprint, roofs by extrusion that are not a straight-line profile, a column's section shape, stairs and railings, groups, door swings, the join lists, and names for the categories `info` prints as bare ids (no table of Autodesk's `BuiltInCategory` values to check against a file was found). The desktop cannot cancel an import in flight |
| ~~Linked models: other `.bimcraft` and IFC files as references, positioned shared or origin to origin~~ | L | Done: `link` and `reload`, Manage > Link Model, a Linked Models group in the Project Browser; positioned origin to origin, base point to base point or by shared coordinates (PR #284). Links in sections' cut poché by category, a link's own view overrides, hiding or unloading one in a view, and nested links are still to come (issue #36) |
| ~~North arrow annotation~~ | S | A plan symbol points to the active location's true north in either orientation and on sheets (`north_arrow`, [coordinates](docs/areas/coordinates.md#orientation-plans-turned-to-true-north)) |
| Map: the Coordinates window shows OpenStreetMap tiles in WGS84 with the building's footprint at its place, and a click there sets latitude and longitude | M | Left from PR #284 ([plan](docs/coordinates-plan.md) stage 8). Needs a rule change, since only `crates/update` reaches the network: a `crates/map` under the same rules for hostile input, OSM's tile usage policy (a User-Agent naming BIMCraft, visible attribution, no bulk prefetching, a cache that honours the headers), off with one setting, never reached by tests. The tile server (OSM's or a configurable URL) is the owner's to decide. An offline Natural Earth world map stands in today |
| Sun: `sun` computes geometric solar azimuth and altitude for a date, time and the project's place or explicit coordinates, using NOAA's public formulas | M | The command is available offline. Sun Path and 3D shadows remain |
| IFC export completeness: the rest of `Pset_*Common` (`LoadBearing` and a phased project's `Status` are written), `Qto_*BaseQuantities` of the rest (spaces, walls, slabs, doors, windows, beams and columns have theirs), space boundaries, ~~classification references~~ (done: `IfcClassificationReference`s from the Classification Manager, read back too), ~~an IFC4x3 option~~ (done: IFC4.3 ADD2, and IFC2x3) | L | Keep validating with IfcOpenShell |
| ~~glTF 2.0 and OBJ export (for visualisation and the web)~~ | M | Done, with STL, through the export engine ([export](docs/areas/export.md)) |
| U3D export, and 3D PDF (a PDF page holding the model as U3D) | L | The last format the export engine lists as planned. No Rust library writes U3D, so an encoder of our own from the public standard (ECMA-363); 3D PDF then embeds it through the PDF writer |
| gbXML export (rooms and spaces, surfaces, openings) for energy tools | M | |
| BCF 2.1 and 3.0 issues with viewpoints | M | Read issues and open their cameras, select components and apply host visibility. Export 3D views with snapshots or clashes with a viewpoint per pair. Left: issue editing and advanced viewpoint display |
| CSV import of parameters' values (their definitions import and export today: `parameter_import`, [parameters](docs/areas/parameters.md)) | S | |
| Clash detection between categories (solid intersection), reported as BCF | M | Check tessellated closed solids in the host or a one-level federation. Left: live checks and view-pair filters |
| ~~Point clouds: PTS, XYZ, PLY, LAS and E57 import, shown in 3D, plans and sections, with snaps to their points~~ | L | Done ([point clouds](docs/areas/point-clouds.md)). Public specifications only (ASPRS LAS 1.2 to 1.4, ASTM E2807). A cloud is project data placed by an element, capped and thinned on import, its origin moved so survey coordinates fit. LAZ needs a LASzip port and ReCap's RCP/RCS are closed, so neither comes in. IFC4 has no point cloud in common use, so export leaves them out and says so |

**Exit criteria**: a project round-trips through IFC with another tool with no loss of supported elements; a consultant's
DXF and IFC link in and coordinate.

### 1.0: Production-ready for one user

The goal is that someone could run a real small project on it.

| Item | Size |
|---|---|
| GPU renderer (wgpu) for 3D: the 3D view draws on the card by default, the processor its fallback, with surfaces seen through, ~~hidden line and wireframe~~, ~~silhouettes~~, ambient shadows, point clouds and ~~walkthroughs~~ (Fly mode); ~~a section's and an elevation's picture, pan and zoom~~ ([measured](docs/performance.md#the-measure-tool-on-a-big-3d-view-and-a-sections-pan-and-zoom-on-the-card-2026-12-06)); still to come: sheets on the card, and shadows and sun; and from 0.5's caching: a plan after an edit under 16 ms at a million elements, a section's picture after an edit on the card (its mesh brought up to date), sheets and PDF from fragments, occluders by BVH | L |
| ~~A navigation gizmo~~ (done: the 3D view's axis triad, `triad.rs`), steering and orbit around the selection; tiled windows (views already float in windows of their own, and palettes dock and float). Not Revit's ViewCube, which is Autodesk's trademark and design: an original one in the manner of Blender's open-source navigation gizmo (axis balls to click to look along an axis, drag to orbit), drawn in code | M |
| ~~Project templates~~ (done: `.bimt` files, offered by New Project and the start page); shortcuts: export a set to a file, single keys | S |
| Project Parameters window, UI/UX pass: tabs that keep one layout and size, columns that resize, sort and filter, a footer and actions that follow the tab (Parameters' Apply and counts show on tabs they don't concern), the In This Project table and the dictionary dropdown as one thing, changes not lost on Close without asking, and checks shared clearly across tabs | M |
| Any number of projects and families open at once, in any order: today the window holds one project (`BimApp::session`), so opening another closes every family document first (`guard` in `crates/ui-egui/src/lib.rs`, `pending_after_documents`), even one opened before it. Each project its own session with its own tabs, undo and autosave; a family document loads into the project the user picks (Load into Project asks when several are open) | L |
| Loading families, after the title block families and the row above: Load Family on the Insert tab, always there (today it is only on Modify \| Place while a component is placed, `sketch.rs`); and a `.bimf` dragged from the system's file window onto a project's view loads it into that project (Family Already Exists asking where it has it), where today a dropped family opens as a family document (`lib.rs`, the dropped files) | S |
| Accessibility: keyboard reach for every dialog and screen-reader labels (egui's AccessKit) | M |
| Chunked files and lazy loading: a large project opened a level at a time, links as partitions ([spatial core](docs/spatial-core-plan.md), piece 9; moved from 0.5, as opening a million elements already takes seconds, not minutes) | L |
| A file-format stability promise, with 1.x files opening in every later 1.x | S |
| Signed installers on all three operating systems (macOS signing is wired up and waits for a Developer ID) | M |
| A documentation site: user guide, command reference generated from `catalog()`, API guide | M |
| ~~Move interface and project translations into separate `.po` catalogs with English fallback~~ | S |
| More interface and project languages, through community translation of the `.po` catalogs ([workflow](docs/areas/translations.md)): the desktop speaks English, Brazilian Portuguese, Spanish, Czech, French, German, Dutch, Italian, Polish, Vietnamese, Turkish and Chinese so far | S each |

**Exit criteria**: performance budgets met on a 50k-element model; no data-loss bugs open; the release passes a scripted
end-to-end project (model, document, print, IFC) on all three operating systems.

---

## 4. API, MCP and automation track

This runs alongside the releases, roughly one item per release, because agent use is BIMCraft's distinguishing strength.

| Item | Size | Target |
|---|---|---|
| **JSON Schema for every command's params** (generated from typed param structs), exposed in `list_commands` and as MCP `inputSchema`s | L | 0.5 to 0.6 |
| Structured errors: a code, a field path and a suggestion, not only text | M | 0.6 |
| ~~**MCP attached to the running desktop**~~: done through the window's control port and `mcp --connect`; `desktop_context` gives agents the selection and the active view (the camera not yet) | L | 0.6 |
| MCP resources (the model summary, element JSON, rendered views by URI) and prompts (for example "model a house from this brief") | M | 0.6 |
| MCP streamable HTTP transport and multiple sessions | M | 0.7 |
| Richer queries: by parameter value, room, host and 3D bounding box (done through `query_elements`). Relations bounded by and joined to remain | M | 0.7 |
| Change notifications: which elements a command touched (also needed for incremental validation and worksharing): ~~the engine's~~ done (each model's change journal, and `script`'s `dry_run` lists what it would make, change and remove); left: notifications sent over MCP | M | 0.5 (engine) and 0.7 (MCP) |
| Python bindings (PyO3) of `Session`, for scripting and notebooks | M | 0.8 |
| A stable API version, a deprecation policy and semver on the command set | S | 1.0 |

---

## 5. After 1.0

### 1.x: Collaboration and worksharing

The command architecture is a strong basis: every change is already a JSON command that can be replayed. Build it in
stages, each useful on its own.

1. **Links** (done in 0.9): coordinate by reference, with no simultaneous editing.
   **Co-Work** (built after 0.11): live co-editing on one person's window, Google-editor style. The host's window holds the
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
   - **Borrowing** (M): a level or a workset someone works on alone, even offline, published as one batch.
   - **A relay**, after these: a session needs no forwarded port and the host's upload is one stream; it changes the transport, not
     the lanes.
2. **History and diff** (M): a project keeps its command log with authors and times; compare two versions by element
   GUID; restore a version. This is useful alone and is the foundation for the next step.
3. **Central model with element ownership** (XL): `bimcraft-server` (Rust, self-hostable) holds the central model.
   Clients keep a local copy, borrow the elements they edit (ownership per element, worksets as groupings for
   visibility and loading), and synchronise by sending command logs that the server replays and validates with
   `Model::check`. Conflicts are prevented by ownership rather than merged, which is the conventional and predictable
   BIM model.

Real-time co-editing and a browser viewer (a WASM build of the core) are possible after that, with ownership still
governing edits. The prerequisites are scheduled above: GUIDs, change notifications, the versioned format and
incremental validation (0.5), and links (0.9).

### 2.x: Disciplines

| Discipline | First slice | Size |
|---|---|---|
| **Structure** | First slice done: beams, structural columns, isolated and wall footings, structural floors, with types, schedules, IFC and the Structure tab ([design](docs/disciplines.md)); wood framing of walls, studs, plates and headers worked out from the wall, of flat floors, joists, rims, trimmers, headers and bridging worked out from the floor and what bears it, and of roofs by footprint, rafters, eave and ridge boards, trimmers, headers and bridging, spliced over what bears them, with a cut list and IFC ([wood framing](docs/areas/structure-and-mep.md#wood-framing)). Left: wood framing of hips and valleys (warned of now), trusses, ceiling joists and collar ties, and of sloped floors, braces (a sloped run, `IfcMember`), joins and framing types, slab foundations, beam systems, an analytical model exported to open formats | L |
| **Site** | First slice partly done: toposolids from a boundary and survey points (Create from Sketch), elevation points and split lines through the floor shape editor, contours, 3D, schedules and IFC; property lines with bearings are in (`property_line`, sketched with Massing > Property Line). ~~A toposolid type with compound layers~~ is done. Left: Create from Import (CSV points, 3D DXF contours, LandXML), contour display by type, pads, sub-divide, graded region and excavation, cut and fill quantities, and the desktop's Toposolid tool | L |
| **Massing** | Extruded and lofted masses (a top outline, or a lean for a sloped one), mass floors you can run again, gross floor area, Show Mass, and walls, floors and roofs by face that follow the mass on Update to Face are in. Left: blends between outlines of different corner counts, revolved masses, curtain systems by face, and elements that follow the mass by themselves | M |
| **MEP** | First slice done: the Plumbing, Electrical, SPDA (lightning protection) and Data tabs, designed with Structure's in [docs/disciplines.md](docs/disciplines.md): pipes, conduits, cable trays, wires, conductors and cabling as runs in systems (`IfcSystem`), fixtures, fittings, boards, devices, terminals, outlets and racks as family categories with starter families of their own drawing, schedules, IFC out and back. Electrical devices carry connectors (voltage, poles, load and power factor for each type). A family says which fixture or fitting it is (`kind`), which IFC writes as its predefined type and reads back. Done since: ~~pipe connectors and the pipe network~~ (`network`), ~~sizing~~ (cold water, reservation, sanitary drains and vents, storm drains, hydrants, conduit fill, circuits by NBR 5410), ~~circuits and panel schedules~~ (`circuit`, `panel`, `panel_schedule`, on sheets) and the electrical settings. Left: auto-routing, Visibility/Graphics by fixture category | XL+ |

Structure and site come before MEP: they are smaller, they reuse the existing solids and hosting, and architects need
them sooner.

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
