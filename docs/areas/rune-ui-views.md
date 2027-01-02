# The Rune UI: the views other than a level's plan

Stage 2's browser and stage 5 of [the Rune UI](rune-ui.md), done on `IPedrax-Test/Rune-GUI-views`: the Project Browser lists every
view the model has, and the window shows the one opened. The egui app (`browser.rs`, `section.rs`, `orbit.rs`, `paper.rs`) is the
reference for behaviour and is never edited. The progress folds into `rune-ui.md` when the branches are merged.

## 1. The browser's views (`views.rs`, `app/open.rs`, `ui/browser.rs`, `ui/canvas.rs`)

**State.** `App::view` is a `ViewKind`: `Plan(key)` (a level, a plan view or a callout of a plan: whatever `render::draw` takes),
`Ceiling(key)`, `Section(id)` (a section, an elevation or a callout of one), `View3D(Option<id>)` (none is the default `{3D}`, which a
project makes when it is first changed), `Sheet(id)`, `Schedule(category)` (the seven every project has, `schedule::VIEWS`),
`Table(id)` (another schedule, a panel schedule, a reinforcement detail) and `Nothing` (a project with no level). `views.rs` holds no
toolkit: `exists`, `keep`, `level_of`, `draw` and `fit` (the plan kinds), `name` and `title`, and `tree`, which makes the browser's
groups from `Model` in the order egui lists them: Floor Plans, Ceiling Plans, 3D Views, Elevations, Sections, Callouts, Schedules,
Panel Schedules, Reinforcement Details, Sheets. The first three and the seven schedules are always there; the others only when the
project has something in them. Egui nests callouts under the view they are a fragment of; here a callout is one row named
`Parent: Callout`. Each level's own plan comes first, then its plan views, as egui's.

**Opening.** `App::open_view(kind)` refuses a view the model lacks or the one already shown, and otherwise drops what belongs to a
view (the pointer, the box, Zoom In Region, the points a tool had picked, Previous Pan/Zoom's history), sets the plan's level when the
view is a plan, frames it and draws it. **The selection stays**: it is the model's, not a view's, as egui's `open_sheet` has it. The
browser's press on a level used to clear the selection and no longer does (`set_level` is `open_view(Plan(level))`). After every
command `settle` keeps the open view while the model has it, and falls back to the first level's plan when it went (a deleted plan
view); undo gives the row back to the browser, not the view to the screen.

**The browser.** One row a view, grouped, a press on a group's name folds it (`Views::toggle`, `expanded` for a screen reader), a press
on a row opens the view, the one on screen is lit. The list is one `memo` keyed by the view shown and `Views::rev`, which counts
the changes of the tree, the folds, the cursor and the title, so the pointer moving over the window builds nothing. The
keyboard cursor over the visible rows and Enter are in section 7. Rows are keyed `level-<id>`
(a level's floor plan, as before), `plan-`, `ceiling-`, `section-`, `view3d-`, `sheet-`, `schedule-<category>` and `table-<id>`.
The status bar says the view's title: a plan by its name (as before), every other kind by its kind and name (`Section: Section 1`).

**Canvas.** `ui/canvas.rs` picks the canvas of the view shown, one for each kind. Plans (and a project with no level) keep the plan
canvas exactly as it was (`ui/plan.rs` is untouched); the others are the sections below. The piece first shipped a card that only named
the kinds with no canvas yet, and each later piece replaced one: none is left.

**Not done in this piece, from egui's browser:** the tabs (All, Views, Schedules, Sheets, Families), the search with its wildcards,
the Families and Linked Models groups, the right-click menus (Duplicate, Delete, Show as Underlay, Create Print Set), a Ctrl or Shift
pick of several views, and the minimap. The right-click menu is the shared `context.rs` item and the Families tree belongs with the
Type Selector, so neither is in this session's area.

## 2. Sections and elevations (`section.rs`, `section/render.rs`, `worker.rs`, `app/section.rs`, `ui/section.rs`)

**On a thread of its own, not the interface's.** The core's picture of a section is a software render of everything the view sees,
behind a `SectionWork` of the whole model (what egui's `section_worker.rs` keeps): seconds on the tower, the very cost that file's
header gives for running it off the interface's thread. So `Cut::ask` hands the newest request to `worker::Latest`, a thread of its own
for the section on screen (started by the first ask, stopped when another kind of view is shown, by `Drop`): one request is made at a time,
a newer one cancels the job being made (the core's `*_cancellable` calls ask `cancelled` between chunks) and replaces any that wait, so
only the newest is answered, and a job that panics is an error and not a crash (`worker/tests.rs`). The window needs no handle on the
thread: `ui::poll` takes in the answer every frame (`App::poll_views`) and asks for a frame 16 ms on while `views_busy`. The renderer
(`section/render.rs`) is egui's, made for one picture a point to a pixel: it keeps the model's work, and the picture of the last view, so
a request that only changes what is selected tints the picture again (`Image::retint_section`) and draws the overlay, with no geometry.
Both copies, egui's and this, move to the core when egui adopts them (extraction 5 of `rune-ui.md`).

**The view.** `Cut` holds a `Camera` (the core's `View`: along the section's line, and up; `camera.rs` pans, zooms and zooms to a
region as it does for a plan), the last `Frame` (the picture, the drawing over it, the request it answers) and the picture as a `Pixels`.
A wheel notch or a pan moves the last picture at once through Rune's live offset and scale, as the plan does under `CameraMode::Live`
(`Cut::glide`; a section is always `Live`, since its exact picture takes a thread to make), and asks the thread for the exact one; picking maps the pointer back into the picture on screen (`drawn_at`). The first
request has no view and is fitted by the core (`section_fit_cancellable`); the camera takes the fit when the picture comes. The canvas
is the core's picture (one image, sized to the canvas, a pixel to a point) under the drawing as Rune shapes (`paint::base`, its ink as it
is on paper: the picture is on the core's paper, not on the dark plan), the selected and hovered elements lit over it (`paint::lit`), and
the box being dragged; the picture and the shapes are in one moved layer.

**Picking.** A click or a hover takes what the drawing has under it (a level, a grid, a note: `Drawing::pick`), else the element the
picture shows there (`Image::pick`, which knows each pixel's element); a box takes both (`Drawing::in_box`, `Image::in_box`): a window
left to right takes what it holds, a crossing right to left what it touches, as in a plan. The selection and the hovered element are
the model's, so a click in a section selects in the plan too (`App::section_release`). What is selected is tinted in the picture
through the request's tints (the plan's accent), which costs the thread a retint and no geometry. The wheel zooms about the pointer, the
middle button pans, Zoom In Region (armed from the top bar) zooms to a box, the zoom buttons and Zoom to Fit work on the section when it
is shown (`App::zoom_by` and `zoom_fit` hand over to `section_zoom_by` and `section_fit`).

**Elevations and callouts of sections** are `ViewKind::Section` too: the same request, `render::section_*` takes the id of any of them.

**Not in this piece, from egui's `section.rs`** (the hover tint is in since section 9): Tab through what lies under the pointer, the crop and callout grips, the
level grips, the vertical drawing tools (`section/tools.rs`: Dimension, Detail Line, Trim, Move in the drawing plane, which wait for
`rune-tools`' tool state machines), the underlay and the background grid, Co-Work's pointers, Previous Pan/Zoom, and a picture at the screen's
pixel ratio (the picture is a pixel to a point, so it is soft on a high-density screen; the core's picture takes a `ppp`, which a later
change can pass). The status bar shows no coordinates over a section.

## 3. Schedules and sheets (`sched.rs`, `app/schedule.rs`, `ui/schedule.rs`, `paper.rs`, `paper/render.rs`, `app/paper.rs`, `ui/sheet.rs`)

**Schedules.** `sched::make` turns the core's `schedule::Table` (`table_kept`, which the core keeps for the state of the model's elements)
into what a grid shows: each cell as text in the project's units and language (`schedule::shown_to`, headings through `schedule::heading`,
a yes or no through `t`), the elements each row lists (`Table::ids`), the totals, and a note instead of a grid when the core refuses
the schedule, it has no rows (`No rows yet: the room schedule is empty.`) or the view is a panel schedule or a reinforcement detail,
which keep the card that names them until their own slice. It is cut at 50,000 rows and says so. `App::grid` holds it with the
`rune_kit::TableState` (the keyboard cursor, the focus), made again after every command (`follow_view`, from `refresh`) only when the
model is another, and let go when another kind of view is shown. The canvas is `rune_kit::Table`: only the rows on screen are built,
a sticky header, the numeric columns right-aligned and monospaced, zebra rows, the totals in a line under it. **Rows and the
selection:** a row is lit while what it lists is selected (`App::row_lit`, in the table's row hook), and a click on it picks that
(`App::pick_row`, with `How::of(shift, cmd)`: Ctrl adds, Shift takes away), through the model's selection, so the plan and the
section have it selected too. Not in this piece, from egui's schedule (the row's right-click menu and sorting by a column header are in since section 9): grouped rows with frozen headings (the table is as the core grouped it), and editing a schedule (the Schedule Properties dialog is
`rune-dialogs`').

**Sheets.** `sheet::draw` is the core's drawing of the paper (the title block, each view at its scale, schedules, notes), which costs what
the views on it cost, so a sheet has a thread of its own as a section does (`paper::Paper`, the same plan as `section::Cut`:
`worker::Latest`, the old picture moved through the live offset and scale while the thread paints the next). The thread keeps the
drawing for the model and paints a raster of it for the camera (`render::raster`, tiny-skia on the CPU: the whole drawing scaled by
`view.scale / DENSITY`) as one image of the part of the paper the canvas shows, shown as one `Pixels` on the desk, so lettering and line
weights keep to the paper at every zoom and a wheel notch costs the thread a paint of the drawing and no geometry. The camera frames the
whole paper 24 points clear of the edges, as egui's (`paper::framed`). **Picking** is `Drawing::pick` and `in_box` on the sheet's
drawing, which a viewport owns for its view, so a click on a view of the sheet selects that viewport; the selected and the hovered ones
are lit by a frame round their box on the paper (`paper::owner_box`, taken to the canvas through the picture's view), since the raster
has no per-element colour. Zoom to Fit, the zoom buttons and Zoom In Region work on the sheet as on a section.

**Not in this piece, from egui's `paper.rs`** (dragging a view or a note is in since section 9, and so is the right-click menu): a double click that opens a view (the viewport's view and the 3D tab), the Text tool and Paste on the paper, a note's
editor, the export region's band and the Co-Work pointers. The picture is a point to a pixel, so it is soft on a
screen of high density.

## 4. The 3D view (`orbit.rs`, `orbit/render.rs`, `app/orbit.rs`, `ui/view3d.rs`)

**The processor's picture, on a thread of its own.** The core's `Scene` (every solid of the model found and cut to triangles: the
heavy step, as `Scene::new` is for a section's `SectionWork`) and its software picture (`Scene::render_in`) are made by `Orbit`'s thread
(`worker::Latest`, the plan of `Cut` and `Paper` once more): the first request has no camera and the thread fits the model
(`Scene::fit_in` and `fit_from`) from the default azimuth and elevation; an edit brings the scene it kept up to date
(`Scene::update_cancellable`, as egui's `orbit.rs` does) instead of making it again; a camera that moves or another selection paints the
scene it kept again and builds no geometry. The picture is one `Pixels` of the canvas's size, a pixel to a point, shown on the core's paper
colour; its pixels know which element each shows, so the picture is also what picks.

**Navigation, as egui's header says Revit has it.** The wheel zooms about the point under the pointer (`Camera::zoom`), the middle
button pans (`Camera::pan` from the camera at the press, so the drag does not drift), Shift with the middle button orbits, 0.4 degrees a
point, round the point of the surface under the pointer where the drag began (`Image::point`, else the target; `Camera::orbit_about`).
The primary button picks what the picture shows there (`Image::pick`) or drags out a box (`Image::in_box`: from the left what the picture
shows only inside it, from the right anything of it). The selected elements are tinted in the picture through the request's tints, so a
selection is another picture and no new geometry. Zoom to Fit and the zoom buttons work on it as on the other views (a fit keeps the side
the camera looks from). While the thread paints, a pan or a zoom moves the last picture through the live offset and scale; an orbit changes
the whole look of the picture, so the last one stays as it was until the new one comes, and the view says nothing in between (egui fades it
and says what it waits for).

**Not in this piece, from egui's `orbit.rs`** (perspective, a camera view's own camera, the hover tint, the section box and the wall and column handles are in since section 9): the ViewCube and navigation triad, fly mode, the 3D mouse, the level and window grips and the tools that work here, the
wireframe and shaded styles beyond what `Look` carries, a picture at the screen's pixel ratio, and what the model's own `{3D}` view stores.

**What a graphics-card path would need.** egui's `gpu.rs` and `gpu.wgsl` draw `view3d::gpu::Mesh` (the core's triangles for the card,
`Mesh::new(&scene, &look)`, with its own picking, `pick_cut`, and the section box) in a wgpu pass of the window's own device. Rune has
the seam for it: an app-supplied `Compositor` (`rune::compose`, attached with `App::compositor`) takes over frame encoding, so a pass
that draws the mesh into the rectangle of an element keyed `view3d` could run beside Rune's own instances, on the same device and
swap chain. What is missing here is the work, not a hook: the `Compositor` must be handed the mesh and camera from the app's state
(the state is `S`, which the compositor is generic over), the picking must move from `Image::pick` to `Mesh::pick_cut` (a pixel's
triangle comes from the card in egui, from the mesh on the CPU), and the CPU renderer (`RUNE_CPU_FIRST=only`, the path a machine with no
card takes) must still show the processor's picture, as egui's software fallback does, so both stay. The processor's picture here is the
one a machine with no card shows, and the one the measurements of `rune-ui.md` were made without a card for; the card path is a
speed-up for a machine that has one, not a need.

## 5. Export and print (`app/export.rs`, `ui/export.rs`)

**Through the existing command.** `export` is the core's export engine (`export_formats`: PDF, SVG, PNG, IFC, glb, CSV, XLSX and the rest, a
file or a folder of them, the page set up by its `page` and `pdf` parameters; [export](export.md)). The window runs it as every front end
does, `Session::execute("export", ...)`, and never writes a file itself. PDF of a sheet (`pdf.rs`) is `export {format: "pdf", view: <sheet>}`.
Print is that PDF: the window has no printer dialog of its own, as egui's File > Print also writes a PDF, and a print set is
`export {print_set: ...}`.

**The minimal path, for now.** Two buttons on the top bar, PDF and PNG, ask the system's dialog for a file (named after the view, with
what a file name cannot hold made `_` and the braces of `{3D}` left out: `A101 - Ground Floor.pdf`) and run the command for the view
shown with the file's path (`App::export_view`). `App::export_target` names the view as `export` takes it: the id of a plan, a section,
a sheet, a table or a named 3D view; the name of a schedule every project has and of the default 3D view; none for a ceiling plan (its
id is the level's, which the command would take for the floor plan) and for no view. A refusal (a format the view has none in, a
failure the command reports under `failed`) is said in the status bar and writes nothing, and so is a success (`Written to <path>`).
The form for the command's other parameters (page size, scale, colour, a region, PDF/A, several views to one file, a print set) is the
generic command form of `rune-dialogs`, which this branch's base does not have: **when it lands, the buttons become that form's
`export`**, and `export_target` and `export_file_name` are what the form fills `view` and `name` with. Not here: the Publisher and the
Print Sets window (their own dialogs), the page preview, an export on a thread of its own with a Cancel (egui's `export/` writes on one:
a sheet of the tower is long, and this one blocks the window while it writes), and Export Region's band on a plan or a sheet.

## Measuring the views

`ci/measure-all.sh` has a scenario for each view other than a plan on the sample house, twice over as the others are, on the CPU renderer
with no graphics card: `rune-cpu-view-section`, `-sheet`, `-schedule` and `-3d`. The window is started on the view
(`BIMCRAFT_RUNE_VIEW=section|elevation|sheet|schedule|ceiling|3d`, read by `lib.rs`'s `start`, `App::open_named`), and then the script
does what it does to a plan: idle, the pointer moving over it, a wheel notch, a pan step. The process's CPU time counts every thread, so the
figures include what the view's own thread makes of each notch: the picture of the section, the sheet's paint, the 3D view's render; the
interface's thread costs a state update and a live offset. Linux only: the Windows script (`measure-ui.ps1`) has none, so the views have not
been measured on WARP. The numbers go in `rune-ui.md`'s table when a run has them.

## 6. Revit shortcuts (`crates/core/src/shortcuts.rs`, `keys.rs`, `app/keys.rs`, `ui/mod.rs`)

**The table is the core's.** The two-letter shortcuts were the egui window's alone: the commands' own aliases (`WA` Wall, `CR` Section) are
in `commands::ALL`, and the desktop's other 70 (`ZF`, `3D`, `MD`, the snaps), 27 more the command catalog names, the MEP fixtures' 13 letters
and the 26 default chords (`Ctrl+Z`, `F3`) sat in egui's `lib.rs`, `shortcuts.rs` and `mep.rs`. `shortcuts.rs` in the core holds them as data
(`DESKTOP`, `EXTRA`, `FIXTURES`, `CHORDS`) and answers `target(code)` (a core command by id, or one of the desktop's own by its English
label), `begins(prefix)` and `chord(written)`. A code is claimed by the first of the commands' aliases (in the command table's order), the
codes the lists give a command's label, then the desktop's own. **A test reads the egui sources** (`include_str!`, so it costs nothing at
run time) and fails when a list differs from egui's, so neither front end can have a shortcut the other lacks: a shortcut is added to
egui's list and the core's in one change. `crates/ui-egui` is untouched. egui's own registry on top of the table (profiles, user bindings,
the Keyboard Shortcuts dialog, `settings.json`) is not here: the table is the BIMCraft profile's starting set, and the window has no way
to change a binding yet.

**The matcher.** `keys::Typed` is the typed letters and when the last came (the window's clock). A plain letter or digit, Shift allowed and
no other key held, that begins a shortcut waits two seconds for the next (`WAIT`); the second completes one and it runs, or it does not and
the first is dropped and the second waits in its place (`QWA` is `WA`); a letter that begins none is the window's. Escape drops what waits,
time drops it (`ui::poll`, which asks for a frame when it is due), and the status bar shows the letters waiting before its line. With a dialog
open the keys are the dialog's, so Find or a command's form takes `WA` as text. A chord is written the way the table writes it (`Ctrl+Shift+Z`,
`F3`, `Delete`: `keys::written`) and looked up the same.

**What a shortcut does** is done by the methods the buttons use (`app/keys.rs`): a command that is a tool of the palette puts it in hand
(typing it again leaves it there, as Find does), `undo`, `redo` and `delete` act at once, any other command opens the command's form
(`open_command`, the dialogs' generic form of the core's table); of the desktop's own, `3D` opens the 3D view, `MD` puts the tool down, `ZF` (and
`ZE`, `ZA`) is Zoom to Fit, `CS` Create Similar (the tool of the selected element's category) and `SA` Select All Instances (its category and
type). Any other says `<name>: not in this window yet` in the status bar and changes nothing, so a shortcut is never silent. They work in
every view: the plan, a section, a sheet, a schedule and the 3D view (Zoom to Fit hands over to the view shown, as the button does). Chords:
`F3` the 3D view, `F2` the plan, `Ctrl+0` Zoom to Fit, `Ctrl+R`, `Ctrl+M`, `Ctrl+T` and the rest of Modify's tools, `Ctrl+Z`, `Ctrl+Y`,
`Delete`, `Ctrl+K`, and the three that ask for a file, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+O` and `Ctrl+P` (PDF), which call the top bar's own
functions (`topbar::open`, `save`, `save_as`, `export::ask`). `Ctrl+N` (a new project needs the unsaved-changes guard) and the palette and
home chords wait.

**Tested:** the core table (the egui parity, two letters, one owner, every alias resolves, every chord names a command or a `ui.` action);
the matcher (`keys/tests.rs`: waiting, the second that makes nothing, the wait that ran out, a clock that is no number); the actions
(`app/keys/tests.rs`: tools, Zoom to Fit, the dialog's letters, every kind of view, and a test that walks **the whole table** and asserts that each entry does
what it names or says it cannot, and that every command's shortcut puts its tool in hand or opens its form); and the window
(`ui/keys_tests.rs`: typed through Rune's `Runtime`, the status bar, the timeout, the chords, `Ctrl+S` and `Ctrl+O` through the file dialogs).

**Not done:** the desktop's own that need what this window lacks (the snaps' one-shot overrides, the Hide and Isolate family, Thin Lines and the
visual styles, Properties and Project Browser toggles, Keyboard Shortcuts, Settings pages): each says so. Letters are read as typed, not as
the physical key (egui reads the key's place, so `WA` works on a Russian layout): on a layout whose letters are not Latin, a shortcut is
typed with the Latin ones, until Rune's key events say which key it was. A tool that takes a typed length (digits and a unit) has no
such typing here, so digits are only ever `3D`'s.

## 7. The Project Browser's leftovers (`views.rs`, `views/find.rs`, `app/browser.rs`, `ui/browser.rs`, `context.rs`)

**Tabs.** All, Views, Schedules, Sheets and Families, as egui's (its Legends tab has nothing to list and is left out). Each group knows its
tab (`Group::tab`); a tab keeps to its groups, All lists every one, and a tab that keeps to a single group shows its rows without the group's
name, as egui's does. Linked Models is listed under All only.

**Families and Linked Models.** The Families group lists every type of the project as a row `Wall: Exterior - 300mm`, by category and name,
from the same table Type Properties reads (`typeprops::all`); it starts folded, being the longest list. A press on a type opens its Type
Properties (the window has no Type Selector, which is what a press does in egui). Component families as such are not listed apart from
their types. Linked Models lists each link (`name`, or `name (not loaded)`); a press selects it. These rows are `Pick::Type` and
`Pick::Select`; a view's row is `Pick::Open`.

**Search.** The words typed, split at spaces, at most 64 characters of them; each must match a row's name or its group's name (a word the
group's name matches is spent, so `ceiling 2` finds Level 2's ceiling plan), with egui's wildcards, `*` for any run of characters and `?` for any
one, case aside (`views/find.rs`, a copy of egui's `spans`, tested the same). A search opens every group it finds something in and lists no
group with nothing in it. Not here: egui's marks on the letters that matched, and a search kept across projects.

**Picking views together.** A plain press opens the view and is the one picked; **Ctrl** toggles one without opening (the view on screen counts
as picked first), **Shift** picks the run from the last one picked to the one pressed in the order the browser lists them now (the tab and the search
apply, folds do not), Shift and Ctrl add the run (`Views::pick`). With more than one picked, the picked rows are lit instead of the view shown.
What is picked is let go of when the model no longer has the view.

**The keyboard cursor and Enter.** `Views::cursor` names the row under the keyboard cursor by its `Entry::key`, and
`Views::focus` says whether focus is in the browser; a plain click sets both (`App::browser_click`, `App::press_row`), so the
mouse and the keyboard share one selection. `Views::visible_rows` gives the rows the tab, the search and folded groups leave
on screen (a search opens every group it finds a row in, as the drawing does). ArrowUp/ArrowDown/Home/End move the cursor and
the single picked view over those rows without opening a view, focus the new row and scroll it into view; hidden rows are
skipped. Enter opens the cursor's row through the same `App::press_row(pick, kind, false, false)` action as a click, and the
keys are taken in `App::browser_key` (on each row and in `ui::on_key` before `finish_tool`) while no manual tool is in hand.
The search field, an open dialog or a rename keeps Enter. A group's header toggles its fold on Enter too.

**Sheets.** Every sheet row has a disclosure marker and starts folded; `Views::expanded` keeps which sheets are open and
`Views::toggle_sheet` flips one without opening a view. An open sheet lists its contents from `Model::on_sheet` in order: its
viewports (the view's own `ViewKind` and name, matching the row in its group), then what is drawn on it in 2D
(`browser::drawn_on`: its tables, then its notes, symbols, regions and detail lines; not its title block) with a short label. Nested rows are keyed
`sheet-<id>-viewport-<viewport id>` and `sheet-<id>-elem-<element id>`; a press on a view opens it, on a 2D element selects it.
A search matches nested rows and shows their sheet open, and an expanded sheet's views join `order` right after their sheet for
Ctrl and Shift picking. Rebuilding the tree after a deletion drops gone rows and cleans `expanded`; egui's browser lists the
same rows under each sheet, folded with the sheet's `+`. The keyboard cursor walks the nested rows on screen too.

**The right-click menu**, by `context::browser_items` and `App::act`, the plan's menu's own mechanism: the same `Action` type, `rune_kit`'s `Menu` at the
point the click came from, one open at a time with the plan's. Over a level's or a plan view's plan: Duplicate, Duplicate with Detailing, Duplicate as
Dependent (`duplicate_view`, the copy opens); Delete over a plan view, a callout, a 3D view other than `{3D}`, a schedule of the project's and a reinforcement
detail (`delete`); Create Print Set over a view (`print_set`, named `Print Set n`, of the views picked together when the click was over one of them, else of the one
clicked; a ceiling plan, which is no element, cannot be in one yet, and the item says so); over a type: Edit Type and Delete (`delete_type`, which the
project refuses while an element uses the type); over a linked model: Reload and Remove (`reload`, `delete`); and Expand All and Collapse All over anything.
Show as Underlay is in it since section 8. Not here, from egui's menu: Publisher (a dialog), Select All Instances over a type, the Delete over a
family's whole group, and the Create Print Set dialog that names the set (the name is made).

**Not done in this slice:** the minimap and the 3D card path, which the brief left out.

## 8. Clipboard, underlay, groups and the work plane (`clip.rs`, `app/clip.rs`, `ui/choose.rs`, `app/underlay.rs`, `app/groups.rs`, `app/workplane.rs`, `ui/workplane.rs`)

The editing and reference pieces around the canvas, each from egui's version (`clipboard.rs`, `underlay.rs`, `groups.rs`, `workplane.rs`), the core doing what it
does for egui (`clipboard`, `underlay`, `groups` and `workplane` modules, the commands). All are items of the plan's right-click menu (`context::items`), through `App::act`.

**Clipboard.** Ctrl+C and Ctrl+X (`copy_to_clipboard`, `cut_to_clipboard` over the selection, in the view shown) and Ctrl+V are read by `ui::on_key`: they are
not in the shortcuts' table, because egui has them as the system's copy, cut and paste events, and a field that has the focus takes them itself. The text a copy
makes is kept by the window (`clip_text`) and queued for the system clipboard (`clip_out`); a paste asks for the system's (`paste_asked`), and both go through `ui::clipboard_io`,
which has the `Tx` (called after a key and from every `poll`, so a menu item reaches it too). The system's text is used when it is BIMCraft's clipboard text,
else the window's own copy, as egui's `pasted_text` does. Paste (the menu's, Ctrl+V): by hand in a plan (the text waits in `pasting`; the next click in the plan puts the middle of the
copy at that point, `paste` mode `manual`; Esc, or opening another kind of view, gives it up), in a section, an elevation or a sheet where the elements were in their view
(`current_view`), elsewhere where they were (`same_place`). The menu also has Paste Aligned to Same Place, to Current View, and to Selected Levels or Selected Views, which open a list
of the levels, or of the views like the ones the elements were copied from (`clip::views_like`), to tick (`ui/choose.rs`, `clip::Choose`). What was pasted is selected and what the
core left out is said. Not here: the copy following the pointer as a preview (egui draws it), by hand in a section, a sheet or a 3D view (a 3D view asks "same place or by hand on
the work plane" in egui), Aligned to Picked Level, the Clipboard panel in the ribbon and the palette, and a family tab's clipboard.

**Underlay.** Show as Underlay and Remove Underlay in the browser's menu over a plan, put under the plan shown (`underlay` `{view, source}` or `source: null`; the engine
keeps it with the view). The plan is drawn with it: `App::redraw` also draws the underlay through the camera (`bimcraft_core::underlay::draw`, one more drawing of the source while
it is on, where egui uses a worker) and the plan canvas lays it under the plan's lines, or over them with `front`, as a layer of its own (`plan-underlay`). Plans only, as the plan shown and as the source: a section as the source would be a section picture drawn on the
window's thread at every redraw (egui's is a worker's), and the underlay of a section or an elevation is not drawn here. Not here: Properties' Underlay group and the Underlay Settings (colour, fills, annotation, front, Move and
Rotate by picks; the `underlay` command's form takes them all), and snapping to the underlay's lines.

**Groups.** Create Group (GP), Ungroup (UG), Edit Group (GE) and, while one is edited, Add, Remove, Finish and Cancel, and Exclude (EM) and Restore All Excluded (RA), in the plan's menu where
the selection allows them (`App::group_items`) and typed as the shortcuts, which act on the selection instead of opening a form of ids. A selection of both kinds asks to be of one;
a selection with some of one kind only makes a group of that kind. Add and Remove act on the selection (select what is to join or leave, then the item), where egui picks them with clicks
on the canvas. Not here: Place Model Group and Place Detail Group, Repeating Detail, the canvas's greyed look and the selection kept to the group in Edit Group, and the question a change
that would break a group asks (the engine's refusal is the status bar's).

**Work plane and reference planes.** The top bar names the 3D view's work plane (`Level : Level 1`, with the offset) while a 3D view is shown, and a press opens the Work Plane dialog:
Current Work Plane, Dissociate (a work plane on a reference plane left where it is), and a name (a level or a named reference plane, `workplane::choices`) with an offset in the project's
units, set by `work_plane`. The Reference Plane tool (RP) is in the Architecture palette: two clicks, `reference_plane {start, end, level}`. Not here: Show (the plane's grid in the 3D
picture), the three picks (a face, a line, three points, which need the 3D view's depth under the pointer), the components' Edit Work Plane, and egui's Snap References (`guide_refs.rs`, the
`Q` marks that lend a guide).

## 9. The 3D view, schedules, sheets and sections, round 4 (`orbit.rs`, `app/orbit.rs`, `app/orbit_box.rs`, `app/orbit_handles.rs`, `paint/boxframe.rs`, `sched.rs`, `app/paper.rs`, `section.rs`)

**3D view.** *Perspective:* the model's own (`View3D::lens`, set by the `perspective` command, so it is saved and undone with the project). The top bar's Projection button (shown
in a 3D view only) turns the view shown between Axonometric and Perspective; `Orbit::follow` reads the lens (and the view's own camera) from the model whenever it changes, keeps the eye
where it stood (`Camera::sized`), and the request carries the lens a first fit goes through. A fit through the lens (Zoom to Fit) keeps it. *A camera view's own camera:* a 3D view with a
`camera` (Revit's Camera tool) stands at it as soon as it is shown (`Camera::at`), and again when the model changes it; navigating moves this window's camera, and the view's own is written back once the camera has been
still (round 5, section 10). *The hover tint:* the element under the pointer is tinted (`section::HOVER`) in the picture beside the selection's tint, a picture asked for
only when the element under the pointer changes (`App::orbit_tint_hovered`), in a section's picture too. *The section box:* the top bar's Section Box button and BX turn it on and off
(`section_box`, fitted round the model the first time); it is drawn over the picture as a frame with a square on each face's middle (`paint::section_box_frame`, from the camera as it is
now), and a drag of a square moves that face along its axis (`Camera::along`, `move_box_face`: the frame follows the pointer, the cut and the project's box change when it is let go, one
`section_box`). Hidden in its view (`graphics` with `sectionbox` or the view's own id, or Hide Category for now), neither is drawn or taken and the cut stays
(`App::orbit_box_hidden`, over `Views::drawn`, the model the view was drawn from); Reveal Hidden Elements draws them. *Handles:* the wall or column selected alone has its handles (`handles::of`): a wall's two ends and its top and base, a column's place, top and base; a drag moves an end
over the plane of its height (to 10 mm), a top or base up or down its plumb line landing on a level within reach (`handles::settled`), the element drawn as it would stand
(`handles::preview`), and `handles::command` runs when it is let go (`move` or `modify`). Esc, or a cancelled press, lets a held grip go. Not here: Linked 3D View, the faces typed
in Properties, the snaps a plan lends a dragged end, the level and window grips (in a 3D view the core has no handles for them; sections and plans have them, section 13), the ViewCube. The cut while a face is dragged and fly mode are round 5's.

**Schedules.** Every column header sorts (`rune_kit::Table`'s sortable columns): the grid is made again as the core lists it and ordered by that column, numbers by their value and the
rest by their text without regard to case, the rows that tie in the core's order, the sort kept while the model changes and let go when another schedule is shown. A row keeps the id it
had as the core listed it, so a click picks what that row lists after the sort. This is the grid's order only: a schedule's own sorting (Schedule Properties) is the project's and is not
changed. A right click on a row opens the plan's menu of the selection (`menu_items`, without the zooms). The 3D, section and sheet views have that menu too.

**Sheets.** A press with no tool in hand on a view or a note takes it, selected; the drag shows its frame where it would be put down, and letting go runs one `move` by the paper between
the two points in millimetres, as egui's. A press that comes to a click picks, as before. Esc gives it up.

**Shortcuts.** WF, HL and SD set the 3D view's visual style (`visual_style`), EH and VH hide the selected elements, or their categories, in the view shown (`graphics`); in a view they do not
fit the status bar says so. The rest of the desktop's own codes still answer "not in this window yet" (Unhide Elements and Category, Override Graphics by Element, Graphic Display Options,
Thin Lines, the palettes' toggles, the snap overrides); the temporary hide and isolate and Fly Mode are round 5's.

**Not done in round 4:** the section's vertical drawing tools; round 5 has Move (section 10).

**Measurement plan for the two things left out on purpose** (the `Compositor` pass for the card path, and docking with `SplitView`): both put something around or beside the plan, and a wrapper
element round the plan doubled the wheel's cost on Linux's CPU renderer (see [the Rune UI](rune-ui.md)). So each is measured before it is built, with `bimcraft-rune --script` on the highrise and
no card, the way the plan's live camera was: (1) the baseline, 200 wheel notches over the plan and over a 3D view, the median and the 95th percentile of a frame, on Linux (lavapipe), Windows
(WARP) and macOS; (2) a spike that adds only the empty wrapper (`SplitView` with one pane, `Compositor` registered with a pass that draws nothing) and the same 200 notches; (3) the rule: a wrapper
that costs more than 10 percent over the baseline at the median, or doubles the 95th percentile, is not built until its cost is found (the plan's element is then drawn by the wrapper's own
child, as `plan-world` is, rather than inside it). Nothing of either is built here.

## 10. Round 5: temporary hide and isolate, fly mode, the camera kept, the live cut, Move in a section (`tempview.rs`, `app/tempview.rs`, `orbit/fly.rs`, `app/orbit_fly.rs`, `app/orbit_camera.rs`, `app/section.rs`, `ui/schedule/tests.rs`)

**A test file nothing declared.** `ui/schedule/tests.rs` (round 3's and 4's schedule tests: the grid, a click on a row, the row's menu, the header sort) was declared by no `mod`, so
none of them ever ran, though each round's report counted them. It is declared now (`#[cfg(test)] mod tests;` at the end of `ui/schedule.rs`), and the tests were read against Rune's real
test API and rewritten where they were wrong: the window waits out the 0.3 s fade-in before a press; a second press at the same place is told from a double press by a second between them; the
sort test presses the column header (the element of role `columnheader`) instead of calling `sort_grid`, twice for ascending then descending; two borrows of `rt` in one call were split. How the
rest was checked: a script resolves every `mod` declaration, `#[path]` ones included, from `lib.rs` and `main.rs` and lists the `.rs` files under `src` and `tests` that none reaches;
the only one was this file (`tests/layout.rs` is its own integration test and needs no `mod`). Nothing here has run on a machine: CI is the first compile, so these tests are the first to run.

**Temporary Hide/Isolate and Reveal Hidden Elements** (HH, HC, HI, IC, HR, RH; `tempview.rs` pure, `app/tempview.rs` its slice of `App`). What a view hides for now is the window's, one
setting for each view: not in the project, never saved, never undone. The view is drawn from a copy of the model whose graphics the core's own `graphics` command changed (`tempview::shadow`,
which is egui's `footer.rs` logic over `ViewKind`: a dependent plan hides what its parent does, Reveal draws what the view hides for good in magenta by `show` and an element override), made
once for each model and each setting (`Views::model`) and used by the plan's `redraw`, the section's `ask_section` and the 3D view's `ask_orbit` (`App::tempview_model`); the 3D thread's
scene is brought up to date from the copy, not built again. A setting the project's view template refuses ends it and the status bar says why. A view that hides, isolates or reveals has
Revit's cyan frame (`ui/canvas.rs`, the element `tempview-frame`). Not here: the control bar's menu and its Reveal button (the codes and the frame are the way in), Apply Hide/Isolate to View,
and the family editor's own temporary hide. The generic command form (Find, VV and VG, `graphics` is the command named Visibility/Graphics) is the dialog this window has for the view's graphics:
there is no tabbed Visibility/Graphics dialog yet, only that form, which VV and VG already opened.

**The cut while a face is dragged.** The request to the 3D thread carries the box the held grip has (`orbit::Request::section`, applied with the core's `Look::with_section_box`), so the
picture is cut to it at each move, the newest request replacing the older, and the project's box is set only when the grip is let go. Escape asks for the picture back.

**Fly mode** (FY, the top bar's Fly Mode; `orbit/fly.rs` pure, `app/orbit_fly.rs`). W, A, S and D fly where the view looks, Q rises and E falls, Shift flies four times as fast, the wheel sets the
speed, Escape, FY or the button leave it, as opening a dialog or leaving the 3D view does; a parallel view is turned to perspective first (`perspective`), since it has no eye. The camera is
the core's `Camera::flown`; the keys are held from their press to their release (`Held`; the release is the window root's `on_key_up`) and each frame of `ui::poll` flies for the time since the
last, at most 50 ms. **One difference from egui:** Rune cannot hold or hide the pointer, so the mouse looks round while the primary button is down (a drag, whose travel since the last move
turns the view about the eye) and not by moving; a pointer lock would need Rune to offer one.

**A camera view's camera written back** (`app/orbit_camera.rs`, the `camera` command). Once the camera of a 3D view that has its own camera has been still for half a second, and the eye or
target is further than 0.01 mm from what the model has, the eye, target and lens are written, one step to undo. Nothing is written while a middle press, a section-box grip, a handle or a flight
is moving it, so a flight is one step; the default `{3D}` and a parallel view have no camera to keep.

**Move in a section** (`section.rs` `Cut::point`, `app/section.rs` `section_tool_click`, a segment layer in `ui/section.rs`). With Move in hand and something selected, two clicks in a section or an
elevation pick points of the drawing plane (along its line, and up, to 10 mm; Escape gives the first back) and `move` runs with the section as its `view`, so the selection's annotations, its
openings in their host and its free components move in the drawing, as the core says. Dimension, Detail Line and Trim of egui's `section/tools.rs` are not here: Rune's palette has no Dimension or
Detail Line tool at all (the plan tools stop at the Modify group), and each would need a state machine of its own over `drawing_plane::references` and `pick`, taking points along and up in a view
where the plan tools take plan millimetres and a level.

**What the core would need for the level and window grips.** `handles.rs` has `of`, `command`, `preview` and `settled` for a wall and a column only. A level's grip would be a handle at the end of its line
whose drag changes its elevation (`modify` with `elevation`, or a `level` command if it has one) and lands on another level's height; a window's would be a handle at its middle that slides it along
its host (`move` with the wall's direction, which the command refuses off the host) and one at its sill that changes `sill`. Each is a new arm in the core's `handles.rs` with its preview and its
tests; none is made here, since the core is not this branch's to change.
## 11. Co-Work (`cowork.rs`, `app/cowork.rs`, `app/cowork/door.rs`, `ui/cowork.rs`, `paint/cowork.rs`)

Co-Work in the Rune window, after egui's `cowork.rs` and `cowork/door.rs` (the rules and the transport are [Co-Work](cowork.md) and `crates/cowork`; this window depends on it since the user ruled on
2026-11-30 that this crate may use the three network crates). The numbering skips 10, which the views branch's round 5 holds.

**The session.** `App::cowork` (`cowork::State`) holds the window's session (`Live::Host(Hosting)` or `Live::Guest(Joined)`), the dialog's boxes, and the channels of the threads a join, a knock and
the list of hosts run on, so closing the dialog drops none of it. The dialog (CW, Find's Co-Work, `App::cowork_open`) hosts this project (Start Co-Work: Guests may edit, Others may ask to join, the
code with Copy, this machine's address and port, each guest with Kick and Make Host, End Session) or joins one: a name, the code and an address typed, or a session of the list picked (the list is
asked of the LAN every 3 seconds while the dialog is open, `bimcraft_cowork::discover`, and only in the real window: `State::discover` is off until `lib.rs`'s `setup` turns it on, so no test
touches the network); Join, and Ask to Join, which knocks without the code (`cowork/door.rs`): both windows show six digits, the host's window asks Let In or Turn Away over whatever is open, and
a guest that is let in joins with the code it is told. Make Host hands the session to a guest, whose window hosts its copy and the others join there by themselves (`take_over`,
`move_to_new_host`). Leave and End Session end it; a guest's project stays, read-only (`cowork::GUEST`), to save as a file of its own. The title and the top bar say whose session it is
(`ui/cowork.rs::bar`), with a badge for each of the others in their colour, which a press follows (their view, their plan's pan and zoom, their 3D camera) until the user moves the view.

**The pump costs nothing at rest.** `ui::poll` calls `App::cowork_pump` once a frame; a window in no session returns at once. The session's threads call the waker Rune gives (`AppSpec::setup`,
`cowork::State::waker`), so a message wakes the window with no polling; the only timers asked are the 66 ms before the next presence may go out (while the window's own has changed), 0.1 s while what
the others changed is lit (1.5 s), and the Join list's. A model that came in (a guest's copy changed by the host's deltas, a host's by a guest's command) is `settle`d, so the views and panels are made again.

**One funnel.** `App::exec`, `exec_batch` and `exec_script` (`app/cowork.rs`) are the only way a command reaches the project: a guest's go to the host (`Joined::exec`), which runs them as the
guest's and sends back what they changed; what replaces the project (`engine::REPLACES`) is the window's own and takes a guest out of the session. Every former `self.session.execute` of the
window goes through them, and `app/cowork/tests.rs` reads the sources and fails on a stray one, as egui's `tests/cowork.rs` does. A host's project is changed by its guests through
`Hosting::pump`; a project opened, made new or loaded ends a host's session and a guest's too (`cowork_replaced`).

**Seeing each other.** `cowork_presence` is the view on screen, the pointer on a plan or a section (kept by the hover handlers only in a session), a plan's zoom, a 3D camera and the selection,
sent when it changed and at most every 66 ms. On a plan or a section the others' selections and what they just changed are outlined in their colours (`paint::lit`, layers inside the world the live
camera moves) and their pointers are arrows with their names. In a 3D view and a section's picture what they selected is tinted in their colour in the thread's picture (`Orbit::theirs`,
`Cut::theirs`, carried in the request's tints), where egui draws a box round each (`Scene::boxes` is the thread's), and each person in a 3D view has a dot where they look from, a dashed line to
what they look at and their name.

**The shared AI chat** (round 6; `cowork/ai.rs`, `app/cowork/ai.rs`, the panel in `ui/assistant.rs`, which draws with `ui/assistant/thread.rs` and `composer.rs`), as egui's `cowork/chat.rs`. The host's chat is everyone's: a guest's
message (`Joined::say`) arrives as `Happened::ChatSay` and runs in the host's window as the guest's (`Chat::send_shared`: its edits are the guest's, its undo step is `Assistant (Bo): ...`, and a guest who may only look has a turn
that only reads, `Access::Read` in `poll_assistant`), and the host sends the whole of it after each change (`Hosting::chat`, from `cowork_chat_pump` and again right after the turn is taken, `cowork_chat_flush`). A guest's panel shows that
(`Ai::shown`, read strictly) in place of a chat of its own, says whose key and model the turn is on, and has no New chat; its Send is `Joined::say` and its Stop `Joined::stop_chat`. The key rule is egui's, `bimcraft_cowork::live::payer`:
whoever has a key uses their own; one who has none is lent one, the host's while it lends (Guests without an AI key may use mine, in the host's dialog, on by default), else the first guest in join order who lends. A key never leaves its
machine: a turn on a guest's key asks that guest's window for each reply (`AiRequest`, answered by `ai_reply` from a thread, at most 30 a minute), and before it pays for someone else's message its owner is asked once a session (Lend your AI key?; the
Co-Work dialog keeps a standing Ask me first, Always or Never). The first message of a session is the agreement to where messages go (`State::agreed_in`). A handover carries the chat (`Chat::to_saved` into the message, `restore` in the new host's
window). **Not here either:** what the user keeps (`Prefs`: name, listen address and port, visible, guests may edit, knocks) is held for the run: the dialog sets the name, Guests may edit and Others may ask,
and a host listens on 0.0.0.0 and the session port and is visible on the network (egui's Settings > Co-Work sets those); Settings > Co-Work and `settings.json` keys wait for the settings dialog's page. Hand Over and Close (the question a host with guests in is asked when its window closes) needs a
hook on the window's close, which this window does not have. Joining is refused when the project has had edits since it came in (this window has no saved flag, so a step in the history is a change).
Pointers on sheets, the list of Undo and Redo as each person's, and lighting what a refused undo names are egui's and not here. A PyAddins script a guest plays runs on its read-only copy (`discipline::Host::poll_run`) and is refused, not sent to the host; the Assistant's tools (`app/assistant.rs`, `chat.stop` and `chat.poll(&mut self.session, ..)`) do the same, and the funnel's test cannot see either of them (it looks for `self.session.execute(`, `transaction(`, `script_atomic(` and `script(` only).

## 12. Round 6: the shared chat, the seams the merge left (`app/cowork/ai.rs`, `cowork/ai.rs`, `ui/assistant.rs`, `app/orbit_camera.rs`, `app.rs`)

**Joined:** the shared AI chat (section 11 says how). **The funnel:** egui's PyAddins and Assistant run by `bridge::run` and `Chat::poll` on the window's session too (`pyaddins.rs`, `assistant.rs` there), so a
host's pump relays what they changed and a guest's script is refused on its copy; Rune does the same, and `the_ways_around_the_funnel_are_the_two_the_hosts_pump_relays_and_no_other` and
`what_the_host_changes_on_its_session_by_those_ways_reaches_its_guests...` pin it. **The camera kept** is a step named Camera in the history; egui's model it changes counts as its dirty flag and is saved
with the project, and here the join guard counts the steps that are not named Camera (this window has no saved flag). **`open_path`** runs `open` through `exec` and not `run`, which settled before the
old project's state was forgotten. **With a dialog open,** shortcuts and Escape do not reach the plan or the 3D grips, which is what egui does (`keys_taken`: the window's shortcuts wait, Escape is the
dialog's); a test pins it, and nothing was changed.

**Not done in round 6:** the level and window grips, which round 7 built (section 13: egui's level grips set the level's extent, not its elevation, and its window grips are the plan's drag of the selection).
Still left from section 9 and 10 (section 13 says what round 7 did of it): Linked 3D View, the faces of
the section box typed in Properties, the snaps a plan lends a dragged end, the ViewCube, Dimension, Detail Line and Trim of a section's drawing tools (Rune's palette has neither of the first two), Unhide Elements and
Category, Override Graphics by Element, Graphic Display Options and Thin Lines, a pointer lock in Fly Mode, and the Compositor pass and docking, which wait for a measurement run.


## 13. Round 7: the level grips, the drag of the selection, the section and elevation grips (`app/section_levels.rs`, `paint/levelends.rs`, `dragmove.rs`, `app/dragmove.rs`, `viewgrips.rs`, `app/viewgrips.rs`, `paint/viewgrips.rs`)

**What egui's grips are.** Reading egui (`canvas.rs`) before building corrected the round 6 note: its **level grips** are two squares at the ends of the selected level's line in a section or an elevation, and a drag
sets the level's *extent* (`modify` with `extent`, from `Model::level_extent_along`), not its elevation. Its **window grips** are not grips: with Modify, a drag from an element moves the whole selection, and a lone
door or window slides to the middle of its stretch of wall when it comes within 10 points of it (`Model::centred`).

**Level grips** (`app/section_levels.rs`, `paint/levelends.rs`; the frame the section's thread makes carries `levels`, `SectionOverlay::levels`, so nothing is built on the interface's thread). A level selected alone, no tool in
hand, in a section shows a square at each end of its line at its height; a press within 8 points takes an end, the end follows the pointer along the line to 10 mm (the grips never come closer than 100 mm), the line as it
would stand shows while it is held, and the release runs one `modify` with the extent (a press that hardly moved sets nothing; Escape, or a cancelled press, lets go with the level as it was). The press is the grip's
before it is a click or a box (`ui/section.rs`).

**The drag of the selection** (`dragmove.rs` pure, `app/dragmove.rs`; `App::moving`). With nothing in hand, a press that lands on an element is the selection's drag once it goes past a click: the element is taken into the
selection when it was not in it (the selection it replaced is kept), the plan shows the selection's own lines where they would stand (the `plan-moved` layer, moved by what the drag comes to), and the release runs one `move`
(`ids`, `by` to 10 mm). A lone door or window slides to the middle of its stretch of wall near it; a dimension's line moves only square to itself; an elevation taken alone goes by its mark (`end: mark`). A press that never goes
past a click is a click, a drag that comes back to where it began is one too (the selection is put back for the click to pick from), and Escape gives it up with the selection as it was. A drag from empty floor is the box
it always was, and a tool in hand or Zoom In Region takes the press as before. The ghost is a pure translation: a wall joined to others slides its ends along them when `move` runs, so the result can differ from the ghost at the ends. Not here from egui's `dragged`: the Project Base Point and the Survey Point, which egui moves through `coordinates` when one is selected
(Rune's plan does not select them), and the ghost of an elevation turned round past the line it looks at (it shows moved, not turned).

**The grips of a section or an elevation in the plan** (`viewgrips.rs` pure, `app/viewgrips.rs`, `paint/viewgrips.rs`; `Tooling::view_grip`). Selected alone with no tool in hand, the view shows its extent as Revit does (the line
it starts at dashed, with a far clip the line it sees as far as and the sides, a round grip at each end of the line while it is cropped, a pair of arrows on the far clip) and a press takes a part: a grip within 9 points, or an
elevation's line anywhere along it and 18 points off its mark. The drag shows the view as the core's `elevation::dragged` leaves it, and the release runs `move` with `end` the part's name (`line`, `start`, `end`, `far`).
They share the wall grips' door (`App::grip_down`, `grip_move` and `grip_up` hand over when a view's part is held), so the plan's handlers did not change.

**Linked 3D View, found and not built.** In egui (`section_box.rs`, `footer.rs`) it is the 3D view floating over the plan's corner and cut, as Temporary Hide/Isolate is, by a `section_box` set on the *copy* of the model it draws
(the plan's level from its view range's bottom to its top, across what the plan shows), set when the hand rests. The copy is the part this window already has (`App::tempview_model`, a `section_box` on it is the same kind of
change), and what is missing is a second view on screen: a 3D picture with its own `Orbit` and thread beside or over the plan, which is docking, or a floating pane, and the measurement plan of section 9 says it is measured before
it is built (a wrapper round the plan doubled the wheel's cost). It is left until that run.

**Left from egui's views, found and not built:** the grips of a crop region and a callout (`crop_grips`, `callout_grips`: `modify` with `crop`, `move` of a callout), of a stair's path, a spot elevation, a placed image and a
shape's points (`stair_grip_drag`, `spot_grip_drag`, `image_grip_drag`, `shape_grip_drag`), each its own piece with its own preview; Tab through what lies under the pointer in a section; Previous Pan/Zoom over a section, a
sheet and a 3D view (the plan has it); the coordinates in the status bar over a section; Dimension, Detail Line and Trim in a section; Unhide Elements and Category, Override Graphics by Element, Graphic Display Options and Thin
Lines (the shortcuts' lane); the ViewCube; a pointer lock in Fly Mode; the Compositor pass and docking.
