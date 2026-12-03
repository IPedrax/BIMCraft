# The Family Editor in Rune

egui's Family Editor (`crates/ui-egui/src/editor.rs`, `editor/*.rs`, `adaptive_*.rs`, `favorites.rs`: about 23.6k lines, 45 test files)
is being rebuilt in `crates/ui-rune`, in nine slices, on `IPedrax-Test/Rune-GUI-family-<n>` branches. Most of the logic is core code already
(`family/views.rs`, `constraints*`, `handles`, `sketch`, `select`, `clipboard`, `visibility`, `nested`, `purge`, `planes`, `adaptive/edit.rs`);
the egui files are widgets around it, and the edit surface is one command, `family`, which takes patches (a form, symbol, ref_plane,
ref_line, dimension, connectors, options, nested instance and parameter) plus `dry_run`, `solve`, `save`, `path`, `definition` and `overwrite`.

## Decisions the slices rest on

1. **The draft is a private `Session` holding the family**, as egui's `scratch` is, seeded with the project's materials and pictures.
   Every edit is a `family` command, so history is that session's undo, Save is `family {save}`, opening is `family {path}` or
   `{definition}`, and Load into Project is `family {definition, overwrite}` on the project's session. That leaves out egui's text drafts
   (`FormText`, `ParamText`, `SymbolText`, about 450 lines): Rune's fields commit on Enter, so a half-typed formula never reaches the
   session. A drag previews on a cloned `Family` through `family::constraints` and commits one command on release.
2. **The family is a second window root.** While a document is shown, `ui::family::view` replaces `ui::view`, and `ui::family::on_key`
   replaces the project's keys, as egui's "a document that takes the whole window". The project's window, keys and `ViewKind` stay as they are.
3. **Same pieces, not the same `ViewKind`s.** The project's views read `App::session`; the family's will come from a staged scratch model
   (`Staged`), rebuilt per draft. They reuse `paint::base` and `paint::lit`, the section canvas's picture-under-drawing layer for elevations,
   `Snapper::land` on the staged model, and for {3D} `Orbit::ask` on the document's own `Orbit`.
4. **New code in new folders only**: `family/` (pure), `app/family/`, `ui/family/`. Tests go in `x/tests.rs`, because the layout test counts
   `x_tests.rs` toward the 1,200-line cap.

## The slices

| # | What | Needs | Lane |
|---|---|---|---|
| 1 | The spine (this file's "Slice 1" below) | nothing | alone first |
| 2 | Plans and elevations from the staged draft on `worker::Latest`, click, hover and box selection, zoom history, ghosts, origin and connector marks (`family/views.rs`, `select.rs`, `ui/family/canvas*`) | 1 | A |
| 3 | {3D}: the document's `Orbit`, tints by part, a void seen through, plane marks, Preview Visibility, Detail Level, Temporary Hide and Isolate (`family/scene.rs`) | 1, 2's marks | A |
| 4 | Properties rows, the Forms and Symbols browser, `=` Associate Family Parameter, Revit's tabs as a table (`family/props.rs`, `ribbon.rs`, `ui/family/panel*`) | 1 | B |
| 5 | Dialogs: Family Types, Family Category and Parameters, Parameter Properties, Visibility Settings, Work Plane, Purge Unused, Filter, Manage's (`family/dialogs.rs`, `ui/family/dialog*`) | 1 | B |
| 6 | Create and Modify tools: planes, lines, symbols, connectors, nested components, Move, Copy, Rotate, Mirror, Scale, Offset, drag, Clipboard, Measure (`family/tools.rs`) | 2 | A |
| 7 | Dimensions and handles: Aligned Dimension, Align, labels, locks, EQ, shape handles, handle-to-parameter drags, pivots (`family/dims.rs`, `handles.rs`) | 2, 3 | A (or B) |
| 8 | Sketch mode: Create Extrusion, Blend, Revolve, Sweep, Swept Blend and Void, Edit sketch, Finish and Cancel (`family/sketch.rs`) | 2, 6, 7 | after both |
| 9 | Adaptive: the modelling view, points, Make Adaptive, Create Form, the placement test (`family/adaptive.rs`) | 1, 4 | B |

Slice 1 declares every module and a `Default` sub-struct on `FamilyDoc` for each later slice, so lane A (2, 3, 6, then 7 and 8) and lane B
(5, 4, 9) share no file. Each slice replays the named egui test files (`family_views`, `family_types_dialog`, `family_modify`, ...).

## Slice 1: the spine

- **`family/doc.rs`, `FamilyDoc`.** A draft of one family in a `Session` of its own, opened three ways: `from_project` (Edit Family: the
  project's family as defined), `blank` (New Family of a category, egui's blank boxes, a window with its Sill plane and the dimension that
  locks it) and `from_file` (Open Family, through `family {path}`). `edit(patch)` runs a `family` command with the draft's name; `undo` and
  `redo` are the session's. The draft's history starts after the family is loaded (`reset_shared`), so Undo never takes the family away.
  `unsaved` is true when the session's model is another `Arc` than the one saved, opened or loaded. `selection` is a set of part GUIDs
  (form, symbol, plane, line, dimension); Delete takes the selected forms and symbols as one step. `save_to`, `add_to_favorites` (run on a
  copy of the session, as egui does, so it is not an edit) and `load_params` (the command that makes the project's family what the draft is).
- **`family/docs.rs`, `Families`** (`App::families`). The open documents, `DocId`s that are never reused, the one shown (`active`; none is
  the project), `of_family` and `of_file` to bring an open one forward (a family is never open twice), the names New Family takes
  ("Family1", "Family2"), and the two questions waiting for an answer: `asking` and `closing`.
- **`family/exists.rs`.** "Family Already Exists": the answer is only the command's `overwrite` (`version`, `version_and_values`), Cancel
  keeps the project's. A load into a project that has the family asks unless the core's dry run says it would change nothing
  (`overwritten: false`). `Choice` is the answer to "Save changes to {family}?".
- **`app/family/`.** `open.rs` (Edit Family, from the right-click menu's new item on a selected instance, New Family, Open Family),
  `load.rs` (Save, Save As, Add to Favorites, Load into Project and Load into Project and Close, the two answers, Close Family: each by
  `DocId`, so an answer that comes after the document closed loads nothing and says so), `keys.rs` (Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z on the
  document's own history, Delete, Escape; with a question open the keys are its and Escape says no).
- **`ui/family/`.** `window.rs` (a strip with the project's tab and one for each document, a `*` after one with unsaved changes; the bar of
  Undo, Redo, Save, Save As, Add to Favorites, Load into Project, Load into Project and Close, Close Family; Ctrl+S), `canvas.rs` and
  `panel.rs` (place holders: slice 2's canvas, slice 4's Properties rows; the panel lists the name, category and counts), `ask.rs` (the two
  questions as the kit's `Dialog`). `ui/mod.rs` has three early hooks (`view`, `on_key`, and `poll`'s `poll_families`, which does nothing yet).
- **Where else it reaches.** `app/start.rs` and `ui/start.rs` (New Family lists the categories in the Start dialog, Open Family asks a
  file), `finder.rs` (Find lists New Family and each open document), `context.rs` and `app/menu.rs` (the Edit Family item).

### Not in slice 1 (as slice 1 was)

- The questions about a shared family nested in the one loaded, and about dimensions that measure to nothing (egui's `exists.rs`): the core
  refuses such a load and its words reach the status bar.
- A family renamed in its document loads into the project as a family of the new name (egui renames the project's one).
- Edit Family on an adaptive instance did not remember the instance for Replay Instance (slice 9 does).
- Quitting does not ask about documents with unsaved changes, and nothing goes back from the project to a document but Find and Edit Family:
  the project's top bar has no tabs (no tabs or docking exist in Rune yet).
- `Staged`, the views, the selection's picking, every dialog and tool: the slices above.

## Slice 2: plans and elevations

Built on slice 1's branch. The selection in `FamilyDoc` stopped being a list of GUIDs and became `family::select::Selection`, a set of the
core's `Picked` (a form or a symbol by its place in the family's list, a plane, line or dimension by GUID), as egui's is; `delete_selection`
reads it and a form taken out moves the places after it (`taken_out`).

- **`family/views.rs`, `Views`** (`FamilyDoc::views`). Which view is shown (`Which`: Floor Plan, Ceiling Plan, Back, Front, Left, Right), each
  view's zoom (a multiple of the frame that fits the family, 0.05 to 50) and pan (mm), the 20 frames Previous Pan/Zoom walks back through
  (a zoom command pushes one; the wheel and a pan do not), the frame each view was fitted to, kept while the family changes and fitted
  afresh once the family outgrows it (`holds`), what the pointer is over, the box being dragged, and the thread. Zoom and pan are reckoned
  from the frame held (`view_now`), so a wheel turned again before the answer comes follows the one before; the point under the pointer
  stays under it.
- **`family/views/render.rs`, the thread's job** (`worker::Latest`, as the project's section does, so a newer ask cancels the one being made):
  the family placed in a scratch project (a component, or a door or a window in a wall, as egui's `scratch` does), flexed for the type
  previewed, staged by the core (`family::views::stage`) and one view drawn (`draw_lines_at`). The staged model, the drawing and the frames
  come back together as `Made`, which is what a click is picked in. The same ask is not made twice (`Asked`).
- **`family/select.rs`, `Scene`.** A `Made` seen as something to pick in: `pick` (a nested instance by its face, a reference line, a
  plane, then a form by its face or its edge, egui's order), `in_box` (left to right what lies wholly inside, right to left what it
  touches, and with Select Elements by Face a crossing takes a form by its faces too), `pieces` (what each part is drawn with, which
  lights it and which a box takes it by) and `planes_under`. Select Elements by Face is on.
- **`app/family/views.rs`.** The handlers over the document shown: `family_show`, `family_resize`, `family_zoom` (the wheel), `family_zoom_by`,
  `family_fit`, `family_previous_zoom`, `family_pan`, `family_hover`, `family_leave`, `family_sweep`, `family_release` (a click if the press
  hardly moved, else the box it dragged out) and `family_cancel`. `poll_families` asks the thread when the ask changed, takes the answer in
  and wakes the window while the thread works.
- **`ui/family/canvas.rs`.** The canvas as the section canvas is made: an elevation's picture under the drawing as shapes, the selection
  and the hover as strokes over it, the box, a note while the view is made. The primary button picks or drags a box, the middle button pans,
  the wheel zooms. `window.rs` has a bar of the six views and Zoom to Fit and Previous Pan/Zoom.

### Not in slice 2

- Dimensions and connectors as things to pick and box (slice 7), the origin and connector marks, ghosts and halftone for the forms a type
  hides (slice 3's Preview Visibility), Visibility Settings (slice 5), Tab through planes that lie on one another, Select Previous and Zoom
  In Region. While a new view is made the last one stays on screen as it was (the project's plan moves it through a live offset and
  scale; the family's small views are made fast enough that this is a frame or two).
- Symbols are drawn and picked at the default Detail Level, not the document's (slice 3).

## Slice 3: {3D}, and how the document looks at its views

Built on slice 2's branch. {3D} is the seventh view (`family-view-3d`). The document gained one thing every view takes, `family::scene::Display`
(the Detail Level, Preview Visibility and what Temporary Hide/Isolate hides for now: the document's own, neither saved nor a step of its
history nor an unsaved change), and slice 2's plans and elevations now read it.

- **`family/scene.rs`, `Scene`** (`FamilyDoc::scene`). Whether {3D} is shown (`on`), the `Display`, the document's own `Orbit`, the family
  last staged, the part under the pointer and the thread. `ask` asks the staging thread, `poll` takes in its answer and the picture, `paint`
  asks the `Orbit` for the picture of the staged model (`Orbit::ask`: the parts selected tinted in the project's selection colour, the
  hovered one in its hover colour), `pick` and `hover_at` read the picture, and `marks` and `lit` say what lies over it and what is lit.
- **`family/scene/stage.rs`, the thread's job** (`worker::Latest`, as the views'). egui's `staged_3d`: the family placed once with its solids
  hidden (a door's or a window's opening still cuts its wall) and each solid form and nested instance beside it as a family of its own, so the
  picture's `Image::pick` finds a part (`Staged3::part`, element to `Part`). A form the type hides, or its Visibility Settings leave out of
  {3D} at the Detail Level, is drawn ghosted (`ghosted`: a grey, see-through material the scratch project holds) unless Preview Visibility is
  on; a void is a part only while it is the one thing selected, drawn see-through; what Temporary Hide/Isolate hides is left out, and a door's
  wall is hidden through the view's graphics. The view the picture is looked at through is a `{3D}` of the scratch model, with the Detail
  Level and the level hidden. `ghosts` is the plans' version of the same rule.
- **`family/scene/hide.rs`, `Temp`.** Hide Element (HH), Hide Category (HC), Isolate Element (HI), Isolate Category (IC) and Reset (HR), as
  egui's `temp_hide.rs` has them for a family that is not adaptive. The forms (solid and void), the family's own reference planes and, in a
  door's or a window's preview, the wall are the categories; forms are kept by GUID, where egui keeps a `tag`. The plans and elevations leave
  the same forms and planes out (`Made::hidden`, the scene's `hidden`: no click picks them, no box takes them) and hide the wall.
- **`family/scene/marks.rs`.** The reference plane selected as a patch of the plane round what the family takes up (300 mm of margin, as Work
  Plane > Show lays one) and the reference line selected as a strip; the insertion point (O1).
- **Views reading `Display`.** `Views::ask` takes it and `Request` carries it: the Detail Level reaches the level's and the elevations'
  graphics (so the symbols the plans draw follow it, and `Scene::detail` is no longer the default), Preview Visibility off draws a form the
  type hides, or the view's Visibility Settings leave out here, halftone as a component of its own (`(hidden in type)`), and on leaves it out.
- **`app/family/scene.rs`.** `family_show_3d`, `ask_family_scene`, the wheel (`family_scene_zoom`), the camera's press, drag and release
  (`family_scene_grab`, `_drag`, `_release`: the middle button pans, Shift with it orbits, the primary button orbits once it has travelled
  past a click), the click (`family_scene_click`: the same `Picked` selection the plans make), the hover, `family_detail`,
  `family_preview_visibility`, `family_temp` and `family_type` (the two letters HH, HC, HI, IC, HR and ZF typed in the document; the project's
  other shortcuts do nothing there). `poll_families` asks and polls both threads and wakes the window while either works.
- **`ui/family/scene.rs`, `controls.rs`.** The {3D} canvas as the project's 3D view is made (the picture moved through the live offset and
  scale, the marks over it projected through the camera the picture was taken with and moved with it); two rows of buttons under the views'
  (`family-detail-*`, `family-preview`, `family-hide-element` and the others, and the cyan and orange frames, Preview Visibility's name
  and the note "Temporary Hide/Isolate (HR resets)"). The insertion point is a ring with a cross in the plans and elevations and a tripod in
  {3D}.

### Not in slice 3

- The ViewCube, the triad, the 3D mouse and the card's picture (the project's 3D view in Rune has none); {3D} is the processor's picture only.
  Marks are shapes over the picture, so a form in front of a reference plane does not hide it as the card's depth-tested marks do.
- Connector marks (they need connectors as things to pick: slice 7), the dashed lines that drop the {3D} tripod to Ref. Level, Work Plane >
  Show and a Modify tool's ghost boxes in {3D} (slice 6), the forms' 3D handles (slice 7), a double click that sketches a form again
  (slice 8) and Temporary Hide/Isolate of an adaptive family (slice 9). Apply Hide/Isolate to View waits for the views to keep anything for good.
- Previous Pan/Zoom in {3D}, a home view, and a camera that is fitted again as the family grows (it stays where the hand left it; Zoom to Fit
  frames it again).
- Detail Level and Preview Visibility are buttons in a row, not the popups egui has; Hide and Isolate are always enabled and say why in the
  status bar when nothing is selected, where egui greys them.

## Slice 5: the dialogs

Built on slice 2's branch, in files of its own (`family/dialogs/`, `app/family/dialog.rs`, `ui/family/dialog.rs`). A document holds the one dialog
open (`FamilyDoc::dialogs`, `family::dialogs::Dialogs`), and it is a `discipline::Discipline`, the dialog as data, so the project's one widget
draws it (`ui/discipline.rs` takes a `Route`, project or family, so a handler calls `App`'s project methods or the `family_dialog_*` ones) and it
is tested with no window. A press runs through a `DocHost` (`app/family/dialog.rs`), which implements `discipline::Host` for the document and is
the only second `impl Host`: its `model()` is the draft's, its `family` command, `edit_work_plane` and `undo` are the draft's own (`FamilyDoc::edit`
and `run`), any other command is the project's, and the plugin, script and selection methods do nothing. The family dialogs are not in
`discipline::Kind::ALL`. Three pseudo-commands reach the document itself and nothing else: `preview_type` (the type the views preview),
`work_plane` (the plane Work Plane > Set gave it, `Dialogs::work_plane`) and `select` (the parts a dialog chose: `dialogs::encode` and `decode`).
Every change a dialog makes is one `family` command on the draft's private session, so Undo takes it back; a refusal is the core's words, said
inside the dialog, which stays open. A dialog starts from a copy of the draft's family, and what is typed waits in its boxes.

- **Family Types** (`dialogs/types.rs`, `param.rs`). The Type name list with New, Rename and Delete Type (the last type stays), a search over the
  parameters' names, one table (Parameter, Value, Formula, Lock) under the headings the palette lists, each folding its rows, and New, Edit and
  Delete Parameter, Move Up, Move Down and Ascending, Descending. Value, formula and lock wait in the boxes until Apply or OK, which send one
  command (`parameters`, `types`, `dimensions`): a formula that does not read, or "Constraints are not satisfied", comes back from the core and is
  said in the dialog. The commands that are not typing (a type, a parameter, a move, a sort) run at once after what was typed, one command each;
  Cancel takes back the commands made since the dialog opened or was last applied (`undo` on the draft). A page over the table is the Name box
  of New and Rename Type, and Parameter Properties (family or shared parameter from a shared parameters file, name, Type or Instance,
  Reporting, kind, category for a family type, group or a heading of its own): its OK is the `parameter` patch, which renames wherever the
  parameter is named. The type picked is the one the views preview.
- **Family Category and Parameters** (`dialogs/category.rs`). The name, the category list under a filter and the options table (Work
  Plane-Based, Always Vertical, Cut with Voids When Loaded, Shared, Room Calculation Point, Enable Cutting in Views with By Category, OmniClass
  Number and Title, Default Elevation, and a door's or a window's Operation). Apply and OK send what differs as one command (`rename`,
  `category`, `operation`, `options`); Cancel changes nothing.
- **Visibility Settings** (`visibility.rs`) of the form or the symbol selected alone (a symbol takes only the detail levels), **Work Plane**
  (`workplane.rs`: Edit Work Plane for a form selected alone, `edit_work_plane`; else the document's own), **Purge Unused** (`purge.rs`: what
  `Family::unused` finds, offered unticked, taken out by one `family` command), and the selection's **Filter**, **Select by ID** and **IDs of
  Selection** (`selection.rs`).
- **Manage** (`family::dialogs::Manage`, `App::open_family_manage`): Materials, Object Styles and Project Units are the project's own dialogs
  (the library managers and Settings), drawn over the family window (`ui/family/dialog.rs` mounts the project's layers too) with a note, from
  `App::family_manage_note`, that they change the project now: not on Load into Project, and the family's Undo leaves it. Escape closes them.
- **Openers.** A plain method on `App`, `open_family_dialog(Kind)` and `open_family_manage(Manage)`; the family window's two rows of buttons
  (`ui/family/dialog.rs`) call them, and slice 4's tabs will. With a dialog open the document's keys are its: Escape says no (inside Family
  Types' Name page or Parameter Properties it goes back to the table), the rest goes on to the box that has the focus.

### Not in slice 5

- Family Types' lookup tables and type catalogs (egui has none either), the parameters the core works out from the opening's geometry (the
  Area row of a door or a window), and the table's greyed look for a value a formula works out (the cell shows what it comes to).
- Cancel takes back the commands the dialog made, not what egui's text draft held: a New Type or a deleted parameter is a command at once, so a
  second Undo after Cancel is not needed but a typed value that was never applied is simply dropped.
- Work Plane's Pick a plane and Pick a line (a click in a view, slice 6), Show, Dissociate (always greyed), Go To View and the work plane of a
  form being sketched (slice 8); the document's work plane is kept for the tools to read, and no view draws it yet. Visibility Settings of a
  nested instance (slice 6), and a dialog opened from a tab's contextual button (slice 4).
- Object Styles opening at the family's category, and a Manage dialog's own Undo going through the project's history in the family window
  (the project's Undo is the project's tab's).
- Select Previous, and the status bar's Select Elements by Face and Drag Elements on Selection toggles.

## Slice 9: adaptive families

Built on the merge-3 branch, in files of its own (`family/adaptive.rs` and `family/adaptive/`, `app/family/adaptive.rs` and
`app/family/adaptive/`, `ui/family/adaptive.rs`). egui's `adaptive_view.rs`, the modelling edits of `adaptive_editor.rs`, the Test Placement
panel of `editor/document.rs` and `adaptive_place.rs` are the originals; the edits themselves are the core's (`adaptive/edit.rs`), so this is
the window around them.

- **Making a family adaptive.** A document that is not adaptive has Make Family Adaptive and Four-Point Panel (`family-adaptive-make`,
  `family-adaptive-panel`), each one `family {adaptive}` command, and the window then shows the modelling view: for an adaptive family {3D}, the
  seventh view, is the modelling view (`FamilyDoc::modelling`: adaptive, and `scene.on`), and `ask_family_scene` stages nothing for it.
- **An edit is one command.** `FamilyDoc::set_adaptive(&Definition)` sends the whole definition as `family {adaptive}` on the draft's own
  session, so Undo, Redo, Save and Load into Project carry it, and what the core refuses (`Definition::check`, a plane the family lacks) is its
  words in the strip, the draft as it was. `Basis` is what an edit reads, owned (the definition as it stands, the values of the type previewed
  and the family's planes and lines); `Seen` is the evaluation the view draws and picks in, kept in `Adaptive::seen` while the draft's model
  (the same `Arc`), the type previewed and `Adaptive::revision` are the same (`FamilyDoc::refresh_adaptive`, which `ask_family_scene` calls each
  frame the modelling view is shown). `App::adaptive_edit` is the one path of a change: the definition copied, the modeller's method run on the
  copy, and a copy that differs committed.
- **`family/adaptive/modeller.rs`, `Modeller`.** The tool (`Draw`: Modify, Point Element, Line and its chain, Move and Copy, Rotate), what is
  selected (node ids, in the order selected: Make Adaptive numbers by it), the work plane (Placement Plane, Set, Show), the camera (Revit's
  default orientation fitted to the family and its datums: `geometry.rs`), and what a press, a drag and a click do. A press with Modify in hand
  takes a gizmo arrow, a point (dragged over the work plane through its place, Shift keeping it along the plane's x or y) or empty space (a
  box, a window left to right and a crossing right to left, Ctrl adding and Shift taking away); with another tool in hand the primary button
  orbits. A click selects, places a point on the work plane, hosted on a line or snapped onto the point under it, adds a point to a chain (the
  first again closes the profile), or is the first or second click of Move, Copy or Rotate (the core's `move_elements`, `copy_elements` and
  `rotate_elements`). The middle button pans, Shift with it orbits, the wheel zooms about the pointer. Enter ends a chain of two or more open,
  Escape gives up Set, ends a chain, puts a tool down and then lets the selection go, Delete removes what is selected with what depends on it.
- **A drag previews, a release commits.** `Modeller::drag` moves a copy of the definition (`Adaptive::work`), which the view shows, and the
  release commits it as one step; a cancelled press drops it. Point Element and Line, Make Adaptive (a toggle: the points selected become
  placement points in the order selected, or go back to reference points and the numbers close up), Create Form (Solid Form, Void Form: one
  closed profile extruded the Depth, two or more lofted; the Depth box takes millimetres above nothing and is put back to the one in force
  when it is not) and Delete are each one step. A click the core refuses (a point on a work plane that has gone) and a Make Adaptive of points it
  takes none of (a hosted point) say why in the strip; of a mixed selection Make Adaptive changes the points the core takes.
- **`ui/family/adaptive.rs`.** The canvas as Rune shapes through the camera the modeller holds (nothing is a picture, so no thread): a grey
  ground lighter towards the bottom, the work plane tinted with a metre grid under Show, Ref. Level dash-dot and the reference planes dashed
  green and named, the forms far triangles first shaded by how squarely they face a light, their folded edges, the lines, the points (a
  placement point filled and numbered, a shape handle a square, a reference point a ring) with their planes and axes where Show Reference
  Planes says, the selection in the accent, the hover, the gizmo, the box. Three rows of buttons stand over it: the tools (Modify, Point
  Element, Line, then with a selection Move, Copy, Rotate and Delete, with points Make Adaptive, with lines Solid Form, Void Form and the Depth
  box), the work plane (Placement Plane, which steps through the list the family offers, Set and Show) and the Test Placement.
- **Test Placement** (`app/family/adaptive/place.rs`). Edit Family on a selected instance remembers it (`Adaptive::source`). Replay Instance
  makes the test placement the instance's own, with its type and parameters (so a deformed instance is seen as it is); Capture Placement
  takes the points of the adaptive instances selected in the project through `adaptive_capture`; Apply to Instance gives the placement back
  with `modify`, and Place Instance puts a new instance on it with `adaptive_place`, each after loading the family into the project as Load
  into Project does; Reset puts every point where the family has it. All of them are steps of the document's history but the last two.
- **The project's Component tool** (`app/family/adaptive/project.rs`). With an adaptive family in hand (the Type Selector's, else the first the
  tool would place) each click is the next adaptive point, on the level, and the last places the instance (`adaptive_place`); `App::picked`
  holds the points, so Escape and Backspace work as for any tool. `app/tooling.rs`'s `drive` asks it first.
- **How it is tested.** `family/adaptive/tests.rs`: the modeller on a bare `Definition` (the egui file's points, profile, form and numbering;
  gizmo and plane drags; Set; box, Move, Copy, Rotate, Shift; the keys; hostile pointers) and a document's one command, Undo, refusal and
  working copy. `app/family/adaptive/tests.rs`: the same through the handlers in the view's points, the Test Placement against a project
  with instances, the Component tool. `ui/family/adaptive/tests.rs`: the Rune `Runtime` clicking the buttons and the canvas.

### Not in slice 9

- A point's Properties rows (Constraints, Adaptive Component, Graphics, Identity Data) and the "=" Associate Family Parameter (slice 4: they
  read `doc.adaptive.modeller.selection` and change the definition with `FamilyDoc::set_adaptive`), egui's raw tree of every element and its
  evaluation, and its fields for the test placement's frames by hand (the placement changes by Replay, Capture and Reset only).
- The ViewCube, Temporary Hide/Isolate of an adaptive family's elements (HH, HC, HI, IC, HR still act on the forms of a family that is not
  adaptive), a right click that ends a chain, the greyed tools of Revit's tabs (Rectangle, Circle, Pick Faces, Align, Offset, Mirror, Split) and
  the Draw gallery, and slice 4's tabs: the three rows of buttons stand in for them.
- The grips of an adaptive instance selected alone in a plan (a drag of one is `adaptive_move`; the project's `grips.rs` knows only the ends
  of a line), and a click within a few points of another instance's adaptive point snapping onto it.
- Apply to Instance and Place Instance, when the project has another version of the family, show "Family Already Exists" and do nothing more:
  answer it and press the button again.
- Find's entry for an open document only brings it forward and remembers no instance: Edit Family on a selected instance does, a document
  that is already open included (`edit_selected_family` remembers it after `edit_family`).
- The modeller's tool, selection, camera and work plane belong to the document and are neither saved nor history.

## Risks the later slices carry

- **Shared files.** Other sessions edit `app.rs`, `app/*.rs`, `discipline.rs` and `ui/mod.rs`; slice 1 touches them in a few fixed places
  (`lib.rs`, one `families` field on `App`, three hooks in `ui/mod.rs`, an arm in `App::act`, `Found`'s two variants).
- **`discipline::Host`** has about 25 methods and `App` implements it. A family dialog that needs the document's model must not add a second
  `impl Host` (it breaks whenever another session adds a method): use `Discipline` and its one widget with a `DocHost` wrapper whose
  window-level methods do nothing, and keep family dialogs out of `discipline::Kind::ALL`.
- **Reordering forms** is a whole-list `forms` replace that binds by place: a slice-4 test must show the GUIDs survive, else Move Up and Move
  Down need a command that does not exist.
- **{3D}** is the software picture only (no card, no ViewCube, triad or 3D mouse); the family needs tints, see-through voids, plane marks and
  overlays drawn through `Camera::project`. Check that `Orbit` exposes its `Camera`.
- **Sketch mode does not exist in Rune.** egui's project sketch (floor, roof, shaft boundaries) and the family's share `Sketch`: tell whoever
  ports the project sketch before slice 8, or two `sketch.rs` appear.
- **Elevation pictures** (`render::section_picture`) are hidden-line renders: put them on `worker::Latest` from the start.
- **No tabs or docking in Rune yet**, and a `SplitView` over the plan doubled Linux's wheel cost: the family window has its own strip and no splitter.
- **Words.** `cargo i18n` skips ui-rune: reuse egui's English strings verbatim so the catalogs already hold them.
- **CI.** One branch a slice, then `gh workflow run rune-ui.yml --ref <branch>`: a push alone starts only the main CI.
