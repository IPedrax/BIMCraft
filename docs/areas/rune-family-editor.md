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

### Not in slice 1

- The questions about a shared family nested in the one loaded, and about dimensions that measure to nothing (egui's `exists.rs`): the core
  refuses such a load and its words reach the status bar.
- A family renamed in its document loads into the project as a family of the new name (egui renames the project's one).
- Edit Family on an adaptive instance does not remember the instance for Replay Instance (slice 9).
- Quitting does not ask about documents with unsaved changes, and nothing goes back from the project to a document but Find and Edit Family:
  the project's top bar has no tabs (no tabs or docking exist in Rune yet).
- `Staged`, the views, the selection's picking, every dialog and tool: the slices above.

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
