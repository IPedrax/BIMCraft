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
- Detail Level and Preview Visibility are buttons on the View tab, not the popups egui has; Hide and Isolate are always enabled and say why in the
  status bar when nothing is selected, where egui greys them.

## Slice 4: Properties, the browser and the ribbon

Built on the branch of slices 1, 2, 3 and 5, in files of its own (`family/props.rs` and `props/`, `family/ribbon.rs`, `app/family/props.rs`
and `ribbon.rs`, `ui/family/panel.rs` and `panel/`). The palette is data, as slice 5's dialogs are: a `family::props::Panel` is made from the
document (what is selected alone says which rows it has), the window draws it, and an edit of a row is one `family` command on the draft, so the
document's own Undo takes it back. Rune's fields commit on Enter, so none of egui's text drafts (`FormText`, `SymbolText`, `ConnectorText`) is needed.

- **Rows** (`Row`: a label, its text, an `Editor` and the "=" it may have). Nothing selected: the family's own, Identity Data (name, category) and
  Other (Work Plane-Based, Always Vertical, Cut with Voids When Loaded, Shared, Room Calculation Point and its X, Y, Z, Enable Cutting in Views
  with By Category, OmniClass Number and Title, Default Elevation), each a `rename` or an `options` patch (`own.rs`). A form: Constraints
  (Extrusion End and Start with "=", a revolve's angles, a blend's two ends, a sweep's path and profiles, Depth, Work Plane), Graphics (Visible
  with "=", Visibility/Graphics Overrides: Edit... opens slice 5's Visibility Settings), Materials and Finishes (Material with "="), Identity Data
  (Solid/Void, and what a door's or a window's void cuts); a number a dimension sets is shown and takes no typing (`form.rs`). A symbol (its
  points, or centre, radius, angles, text and align, each number with "=", Visible, Subcategory, Detail Levels), a reference plane (its name,
  Defines Origin), a reference line and a dimension (read only), a connector (what it carries, where it is and faces, its electrical data)
  and a nested instance (its type, X, Y, Offset, Angle and Visible with "=", and its family's own parameters under their groups). Several selected
  show only how many. A row that is a formula shows what it comes to and takes no typing; a number is typed in the project's units.
- **Associate Family Parameter** (`associate.rs`, `ui/family/panel/associate.rs`). A row's "=" opens a dialog listing the family's parameters of the
  kind the row holds, `<None>` and New Parameter (a name, and Type or Instance). OK ties the row to the one chosen, or unties it, the row keeping
  what it came to. A new parameter and the tie go in one `family` command (`parameter` and the part's patch together), so one Undo takes both.
- **The browser** (`browser.rs`, `ui/family/panel/browser.rs`). The forms, symbols, connectors and nested components, one row each; a click selects
  the part, so Properties show it. For what is selected alone: Move Up and Move Down for a form, and Delete. Moving is a whole `forms` replace with
  each form's id and GUID in its new order: `keep_parts` leaves what already has them, so every GUID stays with its form (and the dimensions that
  measure to it); the selection follows the form (`moving_a_form_keeps_every_guid_with_its_form...` in `props/tests.rs` shows it).
- **The ribbon** (`family/ribbon.rs`, `ui/family/panel/tabs.rs`). Revit's tabs as a table: Create, Insert, Annotate, View, Manage, Modify, and the
  contextual tab named for what is selected (`Modify | Extrusion`, `Modify | Void Extrusion`, `Modify | Multi-Select`, ...), which comes up when
  the selection makes it and goes back to the tab it came from when the selection goes, unless another tab was clicked meanwhile (`Ribbon::follow`).
  A tab is its panels, a panel its buttons, a button one `Act`. Live: Modify (lets go), Properties (shows or hides the column), Family Category
  and Parameters and Family Types, Work Plane > Set and Edit Work Plane, Visibility Settings, Filter, Purge Unused, Select by ID, IDs of
  Selection, Object Styles, Materials and Project Units (Manage), Save Family, Add to Favorites, Load into Project (and Close) and Delete. A tool of
  a later slice (Forms, Component, Reference Plane and Line, Dimension, connectors, symbols, Clipboard, Align, Move, Measure, Make Adaptive...) is
  in the table, greyed: the slice that builds it adds its id to `ribbon::WIRED` and an arm to `App::family_tool`, and its button lights. What
  Revit has and BIMCraft has not (Level, Model Text, Import CAD, Thin Lines...) is greyed for good, as egui's is.
- **On `App`** (`app/family/props.rs`, `ribbon.rs`). `sync_family_props`, which `poll_families` calls every frame, makes the panel and the box of each
  of its text rows again when the draft, the selection, the type previewed or the project changed (a box whose row shows what it showed keeps what
  was typed), and the ribbon's contextual tab follows. The handlers are plain methods (`family_prop_commit`, `_check`, `_choose`, `family_assoc_*`,
  `family_browse*`, `family_act`) that the window's elements call. A refusal (the core's words, or that an edit is for what is no longer
  selected) is said in the palette and the status bar and changes nothing. While Associate Family Parameter is open, Escape is its own (first the
  New Parameter page, then the dialog).
- **In the window** (`ui/family/window.rs`). The ribbon sits under the strip; the column to the right holds Properties (a heading, then groups that fold),
  the browser (its own scroll) and, at the foot, the summary slice 1's placeholder drew (name, forms, symbols, parameters, types, selected, file), kept
  so what already reads it still finds its keys. Slice 3's and slice 5's rows of buttons are where they were.
- **Tests.** Pure: `family/props/tests.rs` (every selection's rows, each kind of edit and its patch, hostile text refused with the draft as it was,
  Associate Family Parameter including a new parameter undone with its tie, the browser's lists, moves and deletes, `Props::sync`) and
  `family/ribbon/tests.rs` (the contextual names, `follow`, the panels of each tab, which buttons are lit). On `App`: `app/family/props/tests.rs`.
  On the window: `ui/family/panel/tests.rs` (`Runtime`: the ribbon and rows are there, a tab's panels, a dialog from a button, the contextual tab,
  the browser's buttons and the GUIDs, an "=" and `<None>`, a box typed in).

### Not in slice 4

- The Options Bar: egui's Depth is a Constraints row here. The contextual tab of a tool in hand (`Modify | Place Reference Plane`, `Place Lines`, ...) is
  the slice's that makes the tool, as is the dimension's Label (egui's Options Bar) and a reference line's or plane's Pivot (slice 7).
- The browser's right-click menu is buttons under its lists (Select is a click), and has no Edit Extrusion (slice 8) or Edit Family on a component.
  The Project Browser's Views group is slice 2's strip of buttons. Delete in the browser takes a connector or a nested instance, which the
  document's Delete key does not yet (the ribbon's Delete falls back to the browser's when the selection holds only those).
- A form's note that its dimensions and locks set it for the type previewed (egui's `held_forms`): a driven End or Start is greyed with no words.
  A symbol's number is typed as a number (egui's box also took a formula; "=" ties it to a parameter), a line's points are one box (`x, y; x, y`,
  a new line parts them too), where egui's is a box of lines.
- Defines Origin on a datum (egui ticks it in its draft; the core's `ref_plane` patch refuses a datum, so a datum shows it read only and a plane
  gives it back by unticking the other). Adaptive families' rows and panels (slice 9), and the Create tab's panels for them.
- Properties for a form being sketched (slice 8), and the palette docked or floating: the column is fixed at the project's width.
- The ribbon's Modify panel has `Mirror - Pick Axis` and `Mirror - Draw Axis` as egui's has them, and lacks Trim/Extend to Corner,
  Trim/Extend Single Element, Trim/Extend Multiple Elements and Split Element.
- The Connectors panel has five buttons where egui has one Connector button with a list, and the Annotate panel has a separate Symbolic Arc where
  egui has Symbolic Line with a Line and Arc list.
- A button has no tooltip or shortcut hint, so egui's hints (Modify MD, Properties PP, Reference Plane RP, Aligned Dimension DI, Component CM,
  Align AL, Move MV, Copy CO, Rotate RO, Delete DE) have nowhere to live.
- These English strings are new compared with egui's catalogs and fall back to English through `lang::t`: "A datum is pinned: it can't be changed",
  "A family needs a name", "It has no id yet: apply what is open first", "Its start is not a number", "Locked", "That is no longer what is selected",
  "`{}` is not a name a parameter can have", "The document has no family.", "`{}` is out of range", "`{}` is too long".
- Cached rows (`Seen` in `family/props.rs`) do not include the language, so they keep the old language until the next edit or selection change.
- Not checked in a window: how the ribbon and the rows look at 800 points high (the strip, the ribbon and slice 3's and slice 5's rows leave the
  canvas little), or against a card. Nothing here compiled when it was written: CI is the first compiler.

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

- Family Types' lookup tables and type catalogs (egui has none either; the `type_catalog` command loads one), the parameters the core works out from the opening's geometry (the
  Area row of a door or a window), and the table's greyed look for a value a formula works out (the cell shows what it comes to).
- Cancel takes back the commands the dialog made, not what egui's text draft held: a New Type or a deleted parameter is a command at once, so a
  second Undo after Cancel is not needed but a typed value that was never applied is simply dropped.
- Work Plane's Pick a plane and Pick a line (a click in a view, slice 6), Show, Dissociate (always greyed), Go To View and the work plane of a
  form being sketched (slice 8); the document's work plane is kept for the tools to read, and no view draws it yet. Visibility Settings of a
  nested instance (slice 6), and a dialog opened from a tab's contextual button (slice 4).
- Object Styles opening at the family's category, and a Manage dialog's own Undo going through the project's history in the family window
  (the project's Undo is the project's tab's).
- Select Previous, and the status bar's Select Elements by Face and Drag Elements on Selection toggles.

## Slice 6: the Create and Modify tools

Built on slice 5's branch, in `family/tools/`, `app/family/tools.rs` and `ui/family/tools.rs`. A document keeps one `family::tools::Tools`
(slice 1's empty stub, filled): the tool in hand (`Hand`: a Modify tool with the points clicked so far, Reference Plane or Reference Line with
its first click, Measure with its ruler, Component with its nested family and type, a Paste following the pointer), the Options Bar's
switches (`Options`) and boxes (Rotate's angle, Scale's factor, Offset's distance), what Copy last took (`Held`, with the text it left for
the system clipboard) and the press or drag now held.

- **How an edit is made.** Egui's tools change its draft's text fields; here the draft is a `Session`, so each tool works out the family as it
  would be, with the core's help, and `edit::put` makes the draft that family in one `family` command (`definition` with `overwrite:
  version_and_values`: parts that have an id and a GUID keep them). One command is one step of the document's history, and the core's own checks
  refuse a family that would not build, in its words, leaving the draft as it was. `edit::shift` (a move, or copies moved: `Family::copies`
  then `move_by`, the edits it solves applied to the lists by `apply_edits`, a nested instance, symbol, connector and dimension's line placed
  again, a number that is a formula refusing the move), `transform` (`Family::transformed`: Rotate, Mirror and Scale, with copies) and `paste`
  are pure functions of a `Family`. A copy goes right after its original in the forms (so a void cuts what its original cuts), the rest at the
  end; a refusal names the original, never its copy. A trap: a part with no id and a nil GUID at the place of an old one takes the old one's id
  (`keep_parts`), so every copy carries a fresh GUID (the core makes them).
- **Create** (`create.rs`, `make.rs`): Reference Plane (RP) and Reference Line by two clicks (Shift keeps it square; the line lies on the work
  plane Work Plane > Set gave the document, else the view's own: Ref. Level in plan, the Center plane an elevation faces), each selected
  when made and the tool going on until Escape; Symbolic Line, Symbolic Arc, Text and Dot and a connector of each of the five kinds made at the
  origin and selected (their numbers are Properties', slice 4); Load Family (`family {nest}` of a file, the core's refusal said in the
  strip), and Component (CM), which places the nested family and type in hand by one click on the work plane.
- **Modify** (`modify.rs`, `click.rs`): Move, Copy (with Multiple), Rotate (two clicks, Place Centre, or an angle typed in the box and Enter),
  Mirror - Pick Axis (a plane's trace, a reference line or a form's edge under the pointer) and Draw Axis, Scale (Graphical: three clicks;
  Numerical: the typed factor) and Offset (the typed distance toward the side clicked, a copy at first). Their points land on the references
  near them (`snap_to`), each tool is a state machine from the clicks to a `Next` (the next state, or the edit it asks for), and what cannot
  be done says why (`blocked`, `Said`). A tool starts again when another view is shown or the selection changes otherwise than by what the
  tool did. Only what the view shows is taken (a form Temporary Hide hides stays).
- **The drag** (`click.rs`): the canvas hands the primary button to the tools first (`family_tool_press`, `_sweep`, `_release`, true when
  taken). With a tool in hand a click is the tool's and no box is dragged out; with none, a press on an element selects it (alone, or added
  with Ctrl) and a drag past a click moves the selection, with Ctrl held as the button comes up copies it, drawn as ghosts of what is
  selected while it goes; Escape or a cancelled press gives it up, everything as it was. A press on nothing is still a box.
- **Clipboard** (`clip.rs`): Ctrl+C, Ctrl+X and Ctrl+V and the Clipboard row (Copy, Cut, Paste from Clipboard, Aligned to Same Place, Aligned
  to Current View for dimensions copied alone). The core's `Clip` is held in the document with a copy GUID that its text on the system
  clipboard carries, so a copy made in another window, or a project's, is refused naming where it came from. Paste following the pointer puts
  the copies' middle where the click is; its preview is a box round them.
- **Measure** (`measure.rs`, ME): a ruler by two snapped clicks, read in the strip and beside the ruler (length, angle, across and up), which
  stays on show until the next first click or Escape; no step of the history.
- **Keys** (`app/family/tools.rs`): RP, CM, ME, MV, CO, RO, RE and OF are the core commands' two letters, MM and DM both the core's `mirror`
  (told apart by what was typed); Escape lets the drag, the points clicked and the tool go in that order.

How it is tested: `family/tools/tests.rs` drives the pure functions on a table of two boxes of numbers (each tool's family, one undo step,
the refusals, the state machines, Measure, what Create makes, the clipboard and its text); `app/family/tools/tests.rs` makes a plan on its
thread and clicks, presses and drags in it as the canvas hands them over; `ui/family/tools/tests.rs` runs Rune's `Runtime` over the real
window (the rows, the Options Bar, a drag from the piece, Ctrl+C and Ctrl+V through Rune's memory clipboard).

### Not in slice 6

- The Modify tools in {3D} (egui works there on the view's work plane), the sketch's tools (Trim/Extend, Split, a sketch's own Move, Rotate
  and Mirror: slice 8), and Create Similar.
- "Constraints are not satisfied" as a dialog with Remove Constraints (slice 7): the core's words are said in the strip, and nothing is done.
  A lone reference plane's own drag through a label that gives its parameter the new length (slice 7's handles): a drag here is a move, which
  a label refuses. `apply_edits` applies what a move solves (planes, ends, sketch points, reference lines, arcs), not Align's edits.
- "Family Already Exists" and "Shared Family Already Loaded" for a nested family (Load Family says the core's refusal), the nested family's
  Edit Family and Delete in the browser and a nested instance's Properties (slice 4), Aligned to Selected Views, and the tools' use of
  Snaps' angle increment (Rotate's angle is exact).
- A paste's preview as the copies' outlines (a box round them instead), Select Elements by Face and Drag Elements on Selection as toggles
  (the drag is on, the face is on), and connectors, dimensions and symbols as things a click or a drag can pick in the views (slice 7 draws
  their marks; a selection made in Properties or the browser moves and copies all the same).
- A Shared nested family, or a family that nests one, is refused by Load Family until the document keeps its own name: the core keeps a Shared
  family nested in a family as a family of the draft's project too, and slice 1's `FamilyDoc::name()` and `family()` read the first family
  of the draft, so one that sorts before the document's own (Chair before Table) would have later edits patch the wrong family.

## Slice 7: dimensions and handles

Built on slice 3's branch, in files of its own (`family/dims.rs` and `dims/`, `family/handles.rs` and `handles/`, `app/family/dims.rs`,
`app/family/handles.rs`, `ui/family/dims.rs`, `ui/family/handles.rs`). Nothing is written while the hand moves, and nothing is written to a
text draft: every change is worked out on a copy of the family, solved for the type previewed, and sent as one `family` command, so it is one
step of the document's history, a refusal leaves the draft as it was, and the core says again what it will not take (`FamilyDoc::commit`
sends only the lists that differ, `dims::patch_between`; `dims::apply_edits` writes what a solve answers with, `constraints::Edit`, to the copy).

- **Dimensions** (`family/dims/`). `geom.rs` is the screen geometry (the padlock under each segment of a selected dimension, the EQ toggle, an
  angular arc, where Align's padlock stands clear of every line and of the other padlocks, the hit tests) over a small `V` point type;
  `pick.rs` the references (a plane, an extrusion's end, a sketch line seen edge on, a reference line's face, a circle's centre; a circle or
  an arc for Radial and Diameter, a line for Angular), which may follow which, and the dimension a click makes; `edit.rs` what a dimension,
  a drag or Align changes in the draft (`set_label`, `toggle_lock`, `toggle_equal`, `add_dimension`, `drag_plane`, `align`,
  `lock_alignment`, `remove_constraints`, `create_label`); `shown.rs` the marks of the view shown, worked out when the view, the family
  or the selection changes (`App::family_refresh`, each frame from `poll_families`, and after a change). A label is a length parameter of
  the family's (an angle for an angular dimension), or Create Parameter, which makes the parameter and sets the label in one step; a
  label, lock or EQ that adds nothing to the others is refused as over-constrained. "Constraints are not satisfied" (`Unsatisfied`,
  `Retry`) says why and offers Remove Constraints, which takes the constraints of the dimensions in it off and does again what was being done
  (`Retry::Drag`, `Retry::Align`, or any `family` patch: `Retry::Patch`), or Cancel.
- **Tools** (`app/family/dims.rs`). Aligned, Radial, Diameter and Angular Dimension and Align (`family_dimension_tool`, `family_align_tool`):
  references picked one after another, a click on nothing places the dimension; Align's second pick moves onto the first and leaves a padlock,
  open, beside it, which a click locks. A click with no tool in hand takes a dimension (select), a padlock (lock, or unlock an Align lock)
  or the EQ toggle before the view picks. Escape puts the tool down (`family_cancel_drag`).
- **Shape handles** (`family/handles/shape.rs`). With one extrusion or Blend selected, a plan or an elevation that sees its plane flat shows a
  handle at the middle of each edge of its profile, an elevation that sees an extrusion edge on one at mid-depth on each side it sees edge
  on: blue where it drags, grey, with the reason, where it can't, none where a lock or EQ holds the edge with no label. The drag offsets the
  edge along its normal (`family::handles::offset_edge`), the lines at its ends following, as one step; refused where it leaves no profile
  or a lock or dimension holds the profile where it is. A side that comes within 8 points of a reference plane or another form's side lines
  up with it (`Family::handle_targets`) and Align's padlock is offered beside it when the button is let go.
- **Handle to parameter** (`handles/params.rs`). A side or an end whose place is a labelled dimension's, or an end that is a formula of
  parameters, drags that parameter for the type previewed (an instance parameter its own value): the value is searched for on the flexed
  family (secant steps, then a bracket), a whole number for an Integer, a hundredth of a millimetre otherwise, and written as `Edit::Parameter`.
- **Pivots** (`handles/pivot.rs`). Pivot on the reference line or plane selected and the click that pins it (a crossing of planes, a line's
  end, a sketch's point, else the click's own point), the pivot's mark and swing range, its rotate grip (the parameter or the pivot's own
  angle, stopped at the limits), a reference line's end grips; `change_pivot`, `set_pivot` and `remove_pivot` are what Properties' rows call.
- **{3D}** (`handles/h3d.rs`). The same handles as arrows at the middle of each edge at mid-depth and on the End and the Start, drawn through
  the camera the picture was taken with, read along the arrow as the view was when the button went down; an arrow the view sees end-on or on
  a face turned away is not drawn. Nothing is written until the button is up.
- **Where it hooks.** `ui/family/canvas.rs` and `scene.rs` give the primary button's press to `App::family_gesture` and
  `family_scene_gesture` first (`Gesture`: down, move, up, cancel), and the view's own handlers take what they leave; `window.rs` adds the
  tool bar, the overlays and the two dialogs (Create Parameter, "Constraints are not satisfied"); `poll_families` calls `family_refresh`.
- **Tests.** Pure: `family/dims/tests.rs` (egui's `family_dimensions` on a document: a dimension added and labelled and flexing every type,
  Create Parameter and the over-constrained refusal, the padlocks and EQ, Align and its padlock, a labelled plane dragged, Remove
  Constraints, the screen geometry on a mark made by hand), `family/handles/tests.rs` (`family_shape_handles`, `family_handle_params`,
  `family_handles_3d`, `family_pivots`: which handles an L-shaped form has, an edge offset and refused, an End held and let go as one step,
  a pivot pinned, tied and swung); in the app, driven as the canvas drives it (a press, moves, a lift at points of the canvas):
  `app/family/dims/tests.rs`.

### Not in slice 7

- The dimension being placed is not drawn while the pointer moves (egui previews it), and a dimension's text is level, not turned with its line.
- A handle drag in a plan or an elevation is not live: the handle follows the pointer and a reading says what the drag would make
  ("Moved 120 mm", "Len = 1200"), and the form changes once the button is up (egui rewrites the draft as the hand moves).
- The End and Start handles in a plan or an elevation (egui's `end_drag`) and Drag Elements on Selection: handles there are the profile's
  sides. Hover lighting of a handle.
- Properties' pivot rows (Swing Angle with "=", the limits, Remove Pivot) and the label's Associate Family Parameter row: slice 4's palette
  calls `change_pivot` and `set_label`. Family Types' Lock column, and its "Constraints are not satisfied" after Apply (slice 5): it asks with
  `FamilyDoc::ask_unsatisfied` and `Retry::Patch`.
- A plane dragged by a Modify tool (slice 6): the call is `App::family_drag_plane` (`FamilyDoc::drag_plane_or_ask`), refused with the question.
  A tool of slice 6 in hand hides the handles through `handles::enabled`, where it adds its check.
- Sketch dimensions and a sketch's locks (slice 8), adaptive families (slice 9). Radial, Diameter and Angular Dimension share the code the
  Aligned one is tested through, and have no test of their own (they need a sketch with a circle or a pair of crossing lines).
- Handles of the form hidden in a view by its Visibility Settings in {3D} (only Temporary Hide/Isolate hides them there), and a handle on a
  mesh, a revolve, a sweep or a swept blend (egui has none either).
- Remove Constraints in "Constraints are not satisfied" sends the removal and the retry as two `family` commands, so it is two undo steps
  (every other edit of the slice is one command).

## Slice 8: sketch mode

Built on slice 5's branch, in files of its own (`family/sketch.rs` and `family/sketch/`, `app/family/sketch.rs`, `ui/family/sketch.rs`), before slices 6
and 7 were merged: what sketch mode needs of tools and dimensions is built here, on the core, and listed below for the day those slices share it. A
document holds one `family::sketch::Sketch` (`FamilyDoc::sketch`: the form being sketched, and Chain, which the Options Bar keeps for the document).
The lines are in the plane's own axes in millimetres, so every part is tested with no window.

- **Create and Edit.** Create > Extrusion, Blend, Revolve, Sweep and Swept Blend, solid or void (`App::family_create_form`), sketch on the work plane
  (`Dialogs::work_plane`) where the view shown sees it flat (any plane in {3D}), else on the plane the view faces (Ref. Level in a plan, the Center plane an
  elevation looks at), as egui's `default_work_plane`. egui asks Go To View when the Set plane is edge-on; Rune uses the view's own plane instead. Edit
  Extrusion, Edit Revolve and the others (`family_edit_form`, `family_edit_selected_form`) draw a form's lines again, worked out for the type previewed
  and each keeping its id and GUID; a view that does not see the form's plane flat gives way to the first that does, else {3D}. A mesh has no sketch.
- **The sketch** (`FormSketch`): the lines of the part on screen (`Lines`: picked, the ones Finish found wrong, a grip being dragged), the other parts
  waiting (`Part`: a Blend's base and top, a sweep's path and profile, a Swept Blend's two profiles; each on its own plane, `part_frame`, drawn grey
  while another is on screen), the typed Start and End, the Draw panel's tool and the points clicked, and its own history (Ctrl+Z takes back one change to
  any part's lines and the dimensions made). The shapes are the core's (`draw::make`, `preview`, `pick`, `fillet_lines`: Line, Rectangle, the two polygons,
  Circle, the three arcs, Fillet Arc, Pick Lines), Chain and a revolve's Axis Line as in egui.
- **The pointer** (`app/family/sketch.rs`): over a plan or an elevation the click is taken through `Staged::from_view` onto the plane
  (`plane::on_made`), in {3D} through the camera the picture was made with (`plane::on_3d`). A pointer that is drawing lands with `snap::among` over
  `Family::sketch_targets` (reference planes' traces, other forms' edges, the sketch's own lines), found again when the draft changes; a profile's plane has no
  targets of its own. With Modify a click picks a line (Shift adds), a press on a picked line's end drags it (every end there follows), a box takes what it
  holds (left to right) or touches (right to left). Pick Lines finds the nearest edge of another form, reference line or reference plane seen square on to the plane
  (`Family::edges_3d`; in {3D} the nearest on screen). A view that sees the plane edge-on says so and draws nothing.
- **Finish and Cancel.** Finish (`FamilyDoc::finish_sketch`) gives every line a GUID, checks the lines as the core does (`finish_check`: loops that close,
  cross or overlap named by line, a revolve's axis and the profile on one side of it; a Blend's base and top; a sweep's path as one chain and a Swept
  Blend's as one line or arc; the profiles closed), then makes the form and sends the draft's forms with it as one `family` command (`forms`, and
  `dimensions` when some were made), so it is one step of the document's history and a refusal of the core leaves the draft as it was and the sketch open. A line
  that comes back where it was shown keeps its formulas (`family::sketch::kept`). The form is selected. A refusal is said in the strip, the lines in red and the part
  it is about on screen. Cancel drops the sketch and the dimensions and selects the form that was edited.
- **Dimensions** (`sketch/dims.rs`). The Aligned tool measures two parallel straight lines of the sketch and Radial and Diameter a circle, named by
  `DimRef::Sketch`. A dimension is tried when it is made (the sketch's family must still flex for the type previewed), held with the sketch, written at Finish,
  gone with Cancel and with Ctrl+Z, and a line deleted takes its dimensions with it, as at Finish. Not in {3D} or in a view that sees the plane edge-on.
- **The window.** While nothing is sketched a row of Create buttons (and one of the void forms, and Edit on the form selected alone) is under the others; while a form is
  sketched four rows replace it (`ui/family/sketch.rs`): Mode (Finish Edit Mode, Cancel Edit Mode, the parts, Twist Left and Right), Draw, Modify (Modify,
  Delete, the dimension tools) and the Options Bar (Depth, Chain, Sides, Radius, Offset, what is asked next). The canvas is the document's own
  (`canvas::canvas` or `scene::canvas`) with the pointer's handlers replaced and the sketch laid over it. Ctrl+Z, Delete and Escape are the sketch's while it is open
  (`app/family/keys.rs`, three early returns).
- **Tests.** Pure: `family/sketch/tests.rs` (the shapes' lines and Chain, Modify's pick, grip and boxes, the cap, snapping onto a trace, a rectangle as one form and
  one step, a refused open loop and crossing lines with the draft as it was, a revolve's axis, Cancel, Edit keeping GUIDs and formulas, a Blend, a Sweep, a Swept Blend,
  a dimension written with the form and undone with it, a line deleted taking its dimension). App: `app/family/sketch/tests.rs` (Create's plane, clicks in a plan and
  in {3D}, Finish and its refusal in the strip, the keys, a grip and a box, the Dimension tool, the edge-on messages, Edit following the view, a sweep's profile
  plane). Window: `ui/family/sketch/tests.rs` (the Create row becomes the sketch's bars, the pointer draws with a shape, Finish, Cancel, the buttons of each form).
  They replay egui's `family_sketch`, `family_blend` and the parts of `family_sketch_dimensions` that need no dimension tool.

### Where slices 6 and 7 should share code with this one

- Slice 6: the Modify tools of a sketch in egui (`editor/modify.rs`: Move, Copy, Rotate, Mirror, Scale, Offset, Trim/Extend, Split, paste) act on `FormSketch::lines`
  (`Lines::picked` and `Lines::lines` are plain data); `FormSketch::edit` has no slot yet. Slice 6's reference plane and line tools may use `plane::on_made` and
  `plane::on_3d` for the click's place, and its own tests of `{3D}` work-plane clicks (`family_modify_3d`) are about those, not about sketching. `number_text`, `text_expr` and
  `expr_text` (`family/sketch/form.rs`) are helpers any slice that reads a typed number or formula needs.
- Slice 7: its Dimension tool should make a `FamilyDimension` and hand it to `FamilyDoc::add_sketch_dimension` while `FamilyDoc::sketching()`, and read the
  dimensions in effect from `FormSketch::dimensions(draft)`; its marks, labels, locks and Align's padlock (`FormSketch` has no `locks`, `changed` or `driven`)
  replace this slice's two dimension buttons. The Start and End handles of a selected extrusion (`end_handles`) are slice 7's and do not look at a sketch.

### Not in slice 8

- The Modify tools of a sketch (Move, Copy, Rotate, Mirror, Scale, Offset, Trim/Extend, Split Element, Trim/Extend to Corner), copy and paste of sketch lines
  (slice 6), Align and its padlocks, Pick Lines' Lock, Angular dimensions, a label that drives the sketch's lines at once (`drive_sketch`), a locked or labelled
  dimension, the draft's own dimensions shown and edited while sketching, Create Parameter for a label (slices 4 and 7).
- Work Plane > Set inside sketch mode and Go To View's dialog (the sketch begins on the view's plane or the document's Set one; a Set plane that the view
  does not see flat is replaced by the view's own), a double click on a form that sketches it again, Edit Vertices as a dialog (Twist Left and Right are buttons), Select Profile
  (`<By Sketch>` only, as egui), and a Properties group for the form being sketched (Start, End, Material, Solid or Void: slice 4's; `FormSketch::from`, `to` and
  `material` are the strings it should edit, and Depth in the Options Bar is the only box for them here).
- Dimensions are not drawn over the sketch (slice 7's marks), the snap's tag (its name next to the marker) and the alignment guides, a dashed Axis Line (it is solid green),
  the sketch's work plane tinted in {3D}, and box selection in {3D} (a drag there turns the camera).
- Modify with a grip in {3D}, a box in {3D}, and the status bar's prompt (the text is at the right of the Options Bar's row).
- A core refusal at Finish is shown in the strip's one line, which is truncated, so the useful tail of "family `X`: type `T`: form N: ..." can be cut off.
- While a sketch is open the sketch's pointer handlers replace the canvas's own (Rune keeps only the last `on_drag`, `on_pointer_move_local` and
  `on_hover_change`), so selection hover, box select and click select of the plan, elevation or {3D} are the sketch's own until it is finished or cancelled.
- The {3D} sketch overlay sits outside `family3d-world`, so it does not follow the live offset and scale: it is out of step with the picture for a moment
  after a wheel or pan, until the new picture arrives.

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

## The slices together

Slices 4 and 6 to 9 were written in parallel from the same base, so the places they share were reconciled when they were merged. What a
reader of one slice needs to know of the others. The rows of buttons the slices above describe (slice 3's two, slice 5's two, slice 6's
three, slice 7's tool bar, slice 8's Create rows, slice 9's three) were retired by the one-chrome work below: read each button they name as a
button of the ribbon with the same key.

- **One set of pointer hooks for each canvas.** Rune keeps only the last `on_drag`, `on_pointer_move_local` and `on_hover_change` set on an
  element. The plan and elevation canvas (`ui/family/canvas.rs`) has one closure of each: slice 7's `App::family_gesture` first (a handle, a
  grip, a padlock or a dimension tool takes the press, and only the primary button), then slice 6's tool in hand or drag of the selection
  (`family_tool_press`, `_sweep`, `_release`), then slice 2's pick, box and pan. Slice 6's press selects what lies under it, so it
  leaves a press alone that slice 7 will take as a click (`App::family_dims_takes`: a padlock, the EQ toggle or a dimension under it):
  otherwise a padlock standing on a plane's trace would select the plane and the click would find its dimension no longer selected. A
  drag of the selection that comes back within a click of its start is slice 6's release, never slice 7's click. {3D} (`ui/family/scene.rs`) asks slice 7's
  `family_scene_gesture` before the camera. A sketch (slice 8) replaces all of them on purpose, and an adaptive family's {3D} is slice 9's own
  canvas (`shown` in `ui/family/window.rs` picks the sketch, then the modelling view, then {3D}, then the plan).
- **One tool in hand.** A Create or Modify tool (slice 6) puts a dimension tool, Align or Pivot (slice 7) down and the other way round
  (`FamilyDoc::tool_down`, `Dims::drop_tools`); starting a sketch puts both down, and while a form is sketched slice 6's tools and paste
  refuse ("Finish or cancel the sketch first."), slice 7's tools do not start, and DI is the sketch's own Aligned Dimension. Shape handles,
  grips and padlocks are off while a slice 6 tool is in hand, and a click is the tool's.
- **Keys** (`app/family/keys.rs`, `family_key`): the questions, then slice 5's dialogs, slice 4's Associate Family Parameter, slice 7's two
  dialogs (a letter typed into any of them never reaches a shortcut), then slice 9's `adaptive_key`, then Undo, Redo, Delete and Escape.
  Undo, Redo and Delete are the sketch's while one is open. Escape gives up, in this order: the letters of a shortcut that wait (so a tool in
  hand survives a half-typed code, as in slices 3, 4 and 9), the sketch's shape and tool, a handle held, a dimension tool or Align's
  padlock, a drag or the tool in hand, then the selection.
- **Shortcuts** (`family_type`): HH, HC, HI, IC, HR and ZF are slice 3's, RP, CM, ME, MV, CO, RO, RE, OF, MM and DM slice 6's, AL and DI
  slice 7's. They are the core table's codes for `reference_plane`, `component`, `measure`, `move`, `copy`, `rotate`, `scale_elements`,
  `offset`, `mirror` (MM and DM both: the code typed tells them apart), `align` and `dimension`. No code is taken twice. Slice 7's arms come
  before slice 6's `Target::Command` arm, which takes every other command.
- **The ribbon is the one chrome.** Every button that has a feature is a button of the ribbon, lit by naming its id in `ribbon::WIRED` and
  an arm of `App::family_tool` (which calls the method the older row's button called; Load Family's file dialog and Copy's and Cut's text for
  the system clipboard are the window's `press` in `ui/family/panel/tabs.rs`, which needs the `Tx`), and keyed as the older row's button was
  (`Button::key`), so a test finds it by the key it always used. A button of a tool in hand is lit (`ribbon::lit`). Where each went:
  - **View**: Graphics has Preview Visibility (`family-preview`); Detail Level has Coarse, Medium and Fine (`family-detail-*`); Temporary
    Hide/Isolate has the five of slice 3 (`family-hide-element`, `-hide-category`, `family-isolate-element`, `-isolate-category`,
    `family-temp-reset`). The note "Temporary Hide/Isolate (HR resets)" (`family-temp-note`) moved to the views bar, over every tab.
  - **Create**: Forms (`family-create-extrusion`, `-blend`, `-revolve`, `-sweep`, `-swept-blend`), Void Forms, a panel of the five void ones
    (`family-create-void-*`; egui has one Void Forms button with a list), Model (Component, `family-tool-component`), Datum (`family-tool-plane`,
    `family-tool-ref-line`), Dimension (`family-tool-dimension`, `-angular`, `-radial`, `-diameter`), Work Plane (Set is the Work Plane dialog,
    `family-dialog-workplane`) and Connectors (`family-tool-connector-*`). Select has Modify and, with several selected, Filter
    (`family-dialog-filter`); Properties has Properties, Family Category and Parameters and Family Types (`family-dialog-category`, `-types`).
  - **Insert**: Load Family (`family-tool-load`), Save Family, Add to Favorites. **Annotate**: the four symbols (`family-tool-symbol-*`).
  - **Manage**: Settings has Object Styles, Materials and Project Units (`family-manage-*`) and Purge Unused (`family-dialog-purge`), Inquiry
    has Select by ID and IDs of Selection (`family-dialog-byid`, `-ids`), Adaptive Component has Make Family Adaptive and Four-Point Panel
    (`family-adaptive-make`, `-panel`) while the family is not adaptive.
  - **Modify** and the contextual tab: Clipboard has Copy, Cut, Paste and the two Aligned pastes (`family-clip-*`); Modify has Align
    (`family-tool-align`), Move, Copy, Rotate, `Mirror - Pick Axis`, `Mirror - Draw Axis`, Offset and Scale (`family-tool-*`) and Delete; Measure
    (`family-tool-measure`). The contextual tab adds Work Plane (Edit Work Plane), Mode (`family-edit-form`), Visibility (`family-dialog-visibility`,
    now also for a symbol selected alone, which the dialog takes), and for a reference line or plane that can turn Rotation (`family-tool-pivot`
    and, with a pivot, `family-remove-pivot`).
  - **An adaptive family's modelling view** ({3D}) has its own panels (`ribbon/modelling.rs`, as egui's `draw_panel`, `work_plane_panel`,
    `form_panel` and `test_placement_panel`), and only while it is shown (`FamilyDoc::modelling`): the family's plan and elevations are
    views like any other, where Reference Plane, the dimensions, Component, Move and the rest work, so they keep the ordinary Create and
    Modify (Manage is the family's: it drops Make Family Adaptive once the family is adaptive, whatever view is shown). Select's Modify is the
    modelling view's tool (`family-adaptive-modify`); Create has Draw (Line, Point Element), Work Plane (Set, Show), Form (Solid Form, Void
    Form) while lines are selected, Adaptive Component (Make Adaptive, `family-adaptive-adaptive`) while points are, and Test Placement
    (Replay Instance with a source, Capture Placement, Apply to Instance once replayed, Place Instance, Reset); Modify has Move, Copy, Rotate
    and Delete, lit while something is selected. Only the Options Bar stays as a row (below).
  - **Greyed on purpose**: the ones Revit has and BIMCraft has not (Model Text, Level, Import CAD, Image, Visibility/Graphics, Thin Lines,
    Close Inactive Views), Work Plane > Show of a family that is not adaptive (no view of the family draws a work plane yet) and Edit Family on
    a nested instance (no method opens one).
- **What is left of the rows.** The document's bar (Undo, Redo, Save, Save As, Add to Favorites, Load into Project, Load into Project and
  Close, Close Family: Revit's quick access toolbar, whose Undo, Redo, Save As and Close Family the ribbon's table has no place for, so its
  keys `family-undo`, `family-save`, `family-load`... stand), the views bar, and what only a mode needs: the Options Bar of a tool in hand
  (`family-tools-options`, with its prompt: slice 6), the label of a dimension selected (`family-dimensions-bar`, slice 7), the sketch's four
  bars while a form is sketched (slice 8) and the modelling view's Options Bar (`family-adaptive-options`: Placement Plane while a tool draws, the
  Depth box while lines are selected; only while the modelling view is shown, as both act on it alone). While a form is sketched the
  sketch's bars are its contextual tab, as Revit's, so the ribbon loses its tabs and keeps Select and Properties alone (Family Types is there; Load into Project is the document's bar).
- **Properties rows of an adaptive point** (slice 9 leaves them to slice 4: Constraints, Adaptive Component, Graphics and the Associate
  "=") are not built, and the one-chrome work did not build them: they are not small. A point is a node of the family's `Definition`, so they
  need a `Panel::of` that reads `doc.adaptive.modeller.selection` and the node it names (its host, its offsets as expressions, its
  placement number), new `Editor` kinds or reuse of the form rows' for a node's fields, an edit that is a change of the definition sent
  through `FamilyDoc::set_adaptive` (one command, as every modelling edit), the "=" dialog over a node's fields and a test for each kind of
  row. Left for a slice of their own.
- **Round 7's ribbon work.** A button that has a typed shortcut in this window says its name and the letters as keycaps for a tooltip
  (`ribbon::shortcut`: MD, PP, RP, CM, ME, AL, DI, MV, CO, RO, MM, DM, RE, OF, HH, HC, HI, IC, HR; MD and PP were wired in `family_tool_label`
  for it, and the View tab's labels lost their "(HH)"), and a greyed button says "... is not in this window yet". The lists egui drops down
  from one button are one button here too: Void Forms, Connector, Symbolic Line and Paste's Aligned options (`Button::list`, `ribbon::slots`;
  the table keeps every member as a button of its own with its key, the window draws a run of members as one button and a kit `Menu` whose
  rows are keyed as the buttons were, `Ribbon::list` says which is down). The panels row is still held at 202 points on every tab (Create
  needs fewer lines now, but nothing has measured how many, so the canvas does not move and 346 over it stays true; lowering `MIN_PANELS`
  waits for a measurement).
- **Not in the one-chrome work.** Project Units' list (it is one button, its list not known here); the contextual tab of a tool in hand
  (`Modify | Place Reference Plane`: the tool's options are the Options Bar, so the tab would only rename Modify, and it would move the
  ribbon under the tests that press two tools from two tabs); a ribbon that folds panels as egui's does at a narrow width (the kit can read
  an element's width, `Cx::layout_with`, one frame late, but `ui::view` takes `&App` alone, so a fold needs the view to take a `Cx` first;
  panels wrap here); Undo, Redo, Save As and Close Family in the ribbon (the document's bar has them); and every figure above, which no
  window has measured.
- **Height.** Over the canvas the window stacks, in points at 1280 wide: the strip 36, the ribbon (tabs 36 and panels, held at 202: Create
  wraps to four lines of about 43 with 8 between and 6 under the last, which the other tabs, of one to three lines and 151 at most, are
  raised to; 238 together), the document's bar 36 and the views bar 36: 346 in the common case (no tool in hand, no sketch), which leaves a
  canvas of 454 in a 1280 by 800 window (554 at 900) where the nine slices left 71 (171 at 900). A tool in hand adds its Options Bar (27 for
  a Datum tool, one wrapped row of about 38 for a tool with more to set), a dimension selected its label bar (36), the modelling view its
  Options Bar while it has one (36); a sketch replaces the tabs and panels by Select and Properties (about 53) and adds four bars (144):
  305 in all, 495 for the canvas. `ui/family/tests.rs` adds the rows up from the layout the Runtime reports (the rows stay under 400 and the
  canvas keeps 240), checks that every button of every tab lies inside the ribbon and the window, and that no button key appears twice in
  the window whichever tab is shown. These figures are estimates until CI has run: nothing here was measured in a window.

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
