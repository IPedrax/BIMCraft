# bimcraft-ui-rune

The desktop front end in [Rune](https://github.com/anomalyco/rune), a thin shell over the core's `Session`, begun on `IPedrax-Test/Rune-GUI`.
Experimental: **the egui front end (`crates/ui-egui`) is the shipped UI** until this one reaches parity, and the two stay in step
(every feature in both, differing only visually). Why Rune, the measurements, the migration order and what is shared in the core:
[the Rune UI](../../docs/areas/rune-ui.md). The root rules hold: never crash, parameters are hostile, test first, the UI reads
`session.model` and changes it only through `Session::execute`, words through `lang::t`, `tf` and `tc` with English fallback.

## A workspace of its own

`crates/ui-rune` is `exclude`d from the root workspace and has its own `Cargo.lock`. Rune needs `[patch.crates-io]` forks of winit,
wgpu-hal, naga, parley_engine, sctk-adwaita and the accesskit crates, and a patch applies to every crate of a workspace, so eframe's
winit and wgpu would be replaced too. So here, inside `crates/ui-rune`:

- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` (the root's `--workspace` does not reach it); CI is
  `.github/workflows/rune-ui.yml`. The toolchain is pinned in `rust-toolchain.toml` (Rune's own), not `stable`.
- **Bumping Rune** is one revision in every `rev` of `Cargo.toml`: `rune`, `rune-kit` and the nine `[patch.crates-io]` lines (winit, sctk-adwaita,
  parley_engine, wgpu-hal, naga, and accesskit_windows, accesskit_macos, accesskit_atspi_common and accesskit_unix), all the same hash.
  Read Rune's root `Cargo.toml` at the new revision for its patch list first (it gained `accesskit_unix` at 3c25119c6; a patch line Rune does
  not have, or one it adds, is a `cargo` warning or a build that links the published crate), compare its `rust-toolchain.toml` with
  this crate's and the workflow's `rustup toolchain install`, and read the `default` features of `crates/rune/Cargo.toml`: ours are those minus
  `ogg-audio`, `hunspell` (MPL-2.0 `spellbook`), `png` (the web's) and `wayland-csd-title`. `cargo metadata` fetches the revision and rebuilds
  `Cargo.lock` without compiling anything; CI is the compiler. Rune never rewrites `dev`, and a pin is a hash, never a branch.
- The network rule holds, with this crate one of the desktop's (the user ruled so on 2026-11-30): it depends on `bimcraft-update`,
  `bimcraft-assistant` and `bimcraft-cowork`, which bring `ureq` and `ring` into its graph, and on no HTTP client of its own
  (`reqwest`, `hyper`, `rustls` stay out of its manifest). It is no dependency of `bimcraft-core`, the apps or the CLI. The root's manifest
  test lists it among the desktop's. Only the panels of the updater, the assistant and Co-Work reach those crates; every other module and every
  test stays off the network (an `App` starts with no updater, no assistant network and no Co-Work session, as a `BimApp` does; Co-Work's tests use this machine's address).
- Rune's `ogg-audio` default feature is left off (it brings MPL-2.0 audio decoders on macOS). Rune's licence (MIT) and Inter (OFL) are in
  the root `NOTICE`, and the OFL text in `assets/fonts/inter/OFL.txt`.

- **Words** go through `lang::t`, `tf` and `tc` (English fallback), over the catalogs the egui crate reads. `cargo i18n` extracts only
  `crates/ui-egui`, `crates/core` and `apps/bimcraft`, so a message first written here is not in `translations/ui/bimcraft-ui.pot`
  and shows in English until the tool learns this folder (`catalog/extract.rs`'s roots); the ones a test reads are already there.

## Testing

- The app is driven headless through Rune's own `Runtime` (`src/ui/tests.rs`): `Runtime::new(App::sample(), view, size, Env::new(..))`,
  `rt.frame(0.0)`, a pointer at window points (`rt.find(key)`, `pointer_down`, `pointer_up`, `pointer_move`, `wheel_event`), then the
  state and the elements read back (`rt.state`, `rt.elements()`). A window is never opened in a test. Ctrl and Shift held for the
  presses that follow: `rt.physical_input(PhysicalInput::Modifiers(..))` (a handler reads them as `tx.mods()`); the middle button:
  `rt.button_down(x, y, PointerButton::Middle)`; the window's keys: `rt.on_key = Some(ui::on_key)` first, then `rt.key(..)`. A press moves
  no pointer (`pointer_down` sets the place and runs no hover), so a test that wants hover moves first. The poll: `rt.poll = Some(ui::poll)`,
  and `rt.frame(dt)` steps the clock by `dt`, so a test of what waits for the camera to be still frames 0.2 s.
- A tool in hand is `app.set_tool("wall")` or the palette's `tool-wall`; the snap is then `app.landing`, and a click (`release` with no travel, or a tap)
  picks `landing.at` into `app.picked`. A test that wants a place far from every wall and grid uses a model point such as (-30000, -30000), where the
  snap is the nearest 10 mm, and one that wants a guide from the plan sets `app.snapper.snaps.guides_from_whole_model = true`.
- What needs no window is tested without one: `app.rs` (state and handlers), `camera.rs`, `paint.rs`, `props.rs`, `status.rs`, `lang.rs`.
- Rune looks at itself: `bimcraft-rune --snap out.png --size 1280x800`, `--tree out.json`, `--script s.json --frames N` render and
  drive it with no display, on whatever Vulkan the machine has (lavapipe with no card): [looking at the result](../../docs/areas/looking-at-results.md).

## Module map

One line per module. A new module adds its line here, not to the root.

- `lib.rs`: the modules, and `run()` (the window). `main.rs`: the `bimcraft-rune` binary. `software.rs`: `--software` (or `BIMCRAFT_SOFTWARE=1`), which tells the
  window `CpuFirst::Only` (`App::cpu_first`) so a machine with no card never makes a GPU; `RUNE_CPU_FIRST` still overrides it, inside Rune.
- `app.rs`: the state (`App`) and what its handlers do, the one place that meets the core: `render::draw`, `Drawing::pick`,
  `Session::execute` for every change. It holds no widget, so it is tested without a window (`app/tests.rs`). In `CameraMode::Live` (the
  Windows default; `BIMCRAFT_RUNE_CAMERA=live|exact` chooses, and the doc has the measurements behind the default) the plan on screen is the
  last drawing (`drawn`) moved by the camera through `live_offset` and `live_scale`, which the plan binds, and drawn again exactly once the
  camera has been still for `SETTLE` (`settle_if_still`, from `ui::poll`) or something needs the exact drawing (a release, a command).
- `ui/`: the elements, a function of `App`: `mod.rs` the window (laid out by profile) and its keys, `plan.rs` the canvas (the drawing kept as
  one element while it is the same, the pointer and wheel handlers, the primary button's click and box, the middle button's pan, the hover, selection and box layers), `topbar.rs` (Open and Save through
  the system's file dialogs, Undo, Redo, the zoom buttons), `tools.rs` the BIMCraft profile's palette, `ribbon.rs` Rev's, `properties.rs` (the palette: the panel's groups, each folded by its header;
  `properties/editors.rs` a row's editor: text, a field, a check box, a list opened in place, a link; `properties/selector.rs` the Type Selector and Edit Type), `browser.rs` (every view the model has, in groups,
  one row each), `canvas.rs` (the canvas of the view shown: one for each kind of view, the plan canvas for plans), `status_bar.rs`.
- `profile.rs`: the two profiles (BIMCraft's palette, Rev's ribbon), one table drawn two ways. `project.rs`: where a project comes from
  (`--sample`, `--highrise`, a file through the core's `open`) and what the arguments ask. `tools.rs`: the table of tools both profiles draw.
- `select.rs`: what a click or a box does to the selection (`How`: replace, add, take away; `Rubber`, the box being dragged, a window
  left to right and crossing right to left), the same rules as egui's canvas.
- `snapping.rs`: where a point picked at the pointer lands (`Snapper::land`: the core's `snap::snap` and `AlignmentGuideService`, the pixel reach,
  the held guide; `Landing::tag`, the words). `paint/snap.rs`: what a pick shows, in one shape (the points picked, the guides, the snap's glyph). The state is
  `App::landing`, `picked` and `snapper`; it is made only with a tool in hand (`App::reland`, from `rehover` and after a command), and the plan's snap layer is
  only there then. What egui's canvas has and this does not is listed in the doc's slice 4.
- `tooling.rs`: the plan tools as data (`SPECS`, one `Spec` for each drawing tool of `tools::TOOLS` and each Modify tool that works on the selection or on elements picked: the core command it ends in and a `Kind`) and
  `advance` and `finish`, the pure state machine from the points picked to a `Step` (more, ignore, done, run, refuse). `app/tooling.rs`: `App` carries a `Step` out through
  `Session::execute` (`finish_tool`, `back_point`, `set_shape`, `shape_preview`); a child of `app` so it reaches the private handlers. `paint/preview.rs`: `ghost`, what the next
  click would make as strokes. `ui/draw_bar.rs`: the Draw panel's shapes for the Wall tool, over the plan while it is in hand. What is built and what is not: the area write-up
  [the plan tools](../../docs/areas/rune-ui-tools.md). Their tests: `tooling/tests.rs`, `app/tooling_tests.rs`, `ui/tooling_tests.rs`.
- `context.rs`: the plan's right-click menu as data (`Action`, `Item`, `items`, from the selection and the tool); `app/menu.rs`: `open_menu`, `act` and what each item does; `ui/menu.rs`:
  the `rune_kit::Menu` over the plan. `grips.rs`: the grips of the wall, run or grid selected alone (which end a press takes, where a drag lands, the `move` it ends in); `app/grips.rs`:
  the press, the drag with the snap from the fixed end, the release; `paint/handles.rs`: the squares. Both are copies of egui's logic, in the area write-up's words ([the plan tools](../../docs/areas/rune-ui-tools.md)).
- `tempdim.rs`: the temporary dimensions of the element selected alone as data (`dims`: a wall's length and clearances, an opening's stretches, a standing element's four) and `apply`, the command a typed
  length makes; `app/tempdim.rs`: the dimensions and the numbers typed into them (`App::temp`, `commit_dim`); `paint/dims.rs`: where each stands and its strokes; `ui/tempdim.rs`: the layer and a `TextInput` at each line's middle.
- `camera.rs`: pan, zoom and Zoom In Region of the plan, in the core's `View` (the history Previous Pan/Zoom walks back is `App`'s). `paint.rs`: a `Drawing`'s primitives as Rune shapes (dashes split,
  lettering through `text::triangles`, what cannot be drawn counted). `reading.rs`: the typed length and angle, and a shape's own numbers (what is typed, the point it makes) and `app/reading.rs` its slice of `App`; `options.rs`: the Options Bar as data and pure functions (the controls of each tool, the settings, how they join a click's params, the type picked for a tool); `app/options.rs` its slice of `App`; `ui/options_bar.rs` the bar over the plan. `stand.rs`: what stands before it is made, pure (a wall's outline by its type and location line, the door, window or column a click would make), which `App::stands` draws as the plan does. `props.rs` and `props/`: the Properties palette's logic with no window ([the palette](../../docs/areas/rune-ui-properties.md)): `kind.rs` the editor
  kinds, shown and typed in the project's units; `table.rs` the rows of each category as data; `names.rs` the categories' names; `panel.rs` `Panel::of`, the groups,
  rows and editors a selection has (values shared or blank); `extras.rs` the rows that come from the project's data (family parameters, project parameters, Phasing); `apply.rs` what an edit becomes (`modify`, or `crop`); `types.rs` the Type Selector's list; `view.rs` the plan's own Graphics rows.
  `app/properties.rs`: the palette's slice of `App` (the panel, the text typed, what is folded or open, the handlers a row calls, the seams for dialogs).
  `discipline.rs` and `discipline/`: the discipline dialogs as data (`Discipline`: sections of cells, the text typed, what a button asks through a `Host`; `reinforce.rs` Reinforce, `quantities.rs` Materials, Steel List and Cut Plan, `electrical.rs` Electrical Settings with `renames.rs`, the order a draft's renames and deletes are asked in, `stairtype.rs` a stair type's page, `curtain.rs` a curtain wall type's Edit Pattern, `ramptype.rs` a ramp type's page, `script.rs` Run Script, `report.rs` a plugin function's report, `pyaddins.rs` the PyAddins Player: a script's form and a run polled each frame, `plugins.rs` the Plugins dialog; `app/plugins.rs` the folder read on a thread, a function run, and the ribbon's extra tabs (`plugin_tabs`), `pluginpanel.rs` a plugin's panel as a dialog, `app/pyaddins.rs` PyAddins' tab and buttons, `app/actions.rs` the Reinforcement and Circuits tabs, `rebardetail.rs` the Reinforcement Detail dialog, `Picture` and `Patch` a drawing a dialog shows to scale (the curtain module); `plugin_fixture.rs` a plugin for tests, assembled by hand), `markdown.rs` the Markdown subset a report may be written in (pure, copied from egui's parser), `app/discipline.rs` their slice of `App` (opening, a press, the file asked for) and `ui/discipline.rs` the one widget that draws them ([the palette doc](../../docs/areas/rune-ui-properties.md#round-3-the-discipline-dialogs)). `status.rs`: the status line. `lang.rs`: `t`, `tf`, `tc` over `translations/ui/*.po`, the catalogs egui reads.
- `forms.rs`: the generic command form, pure: a command's params doc (`Command::params`) read as typed fields (`Form::of`) and what is typed read back as its JSON
  (`Form::params`), every number and list capped; swept over every command by a test. `finder.rs`: Find (Ctrl+K), pure: the tools, commands and levels that have the words typed.
  `app/dialogs.rs`: the dialogs' state and handlers (`Dialogs` on `App`: Find, the open form, Run through `Session::execute`; a refusal is kept for the dialog, not the status
  bar). `ui/dialog.rs` and `ui/find.rs`: the modal dialogs over the kit's `Dialog`, `TextInput` and `Select`, mounted as absolute children of the window's root. Detail:
  [dialogs](../../docs/areas/rune-ui-dialogs.md).
- `settings.rs`: the user's `settings.json` (language, theme, profile, window size), the file the egui app keeps: read kindly, the four keys merged into the file as it is and written atomically. `app/settings.rs`: its state and
  handlers (`Prefs`, the Settings dialog, units through the core's `units` command, the window's size kept once still). `ui/settings.rs`: the Settings dialog. Detail: [dialogs](../../docs/areas/rune-ui-dialogs.md).
- `typeprops.rs`: Type Properties, pure: `Model::types` read as JSON, a category's types and one type's fields (scalars typed, the rest as rows), and `changes`, the `type` command's parameters for just what differs. `app/types.rs`: the dialog's state and handlers
  (Edit Type on the selection, switching type, Apply through `Session::execute`). `ui/types.rs`: the dialog.
- `views.rs`: which view the window shows (`ViewKind`: plan, ceiling plan, section or elevation, 3D view, sheet, schedule) and what the Project Browser lists
  (`tree`, `Views`): whether the model has a view (`exists`, `keep`), the plan kinds' `draw` and `fit`, a view's `name` and `title`. No toolkit, so it is tested
  without a window. `app/open.rs`: `App::open_view`, which shows another view and keeps the selection (the model's, not a view's). Detail:
  [the views](../../docs/areas/rune-ui-views.md).
- `worker.rs`: `Latest`, a thread that makes the newest of what it is asked (a newer request cancels the job being made and replaces the waiting ones; a panic is an
  error), polled by the window each frame. `section.rs`: the section or elevation on screen (`Cut`: its camera, the picture and drawing the thread made, what a click or box
  finds); `section/render.rs`: what the thread makes (egui's `section_worker.rs`, for one picture a pixel to a point). `app/section.rs`: the section canvas's handlers on `App`.
  `ui/section.rs`: its canvas (the picture and the drawing as one moved layer). Detail: [the views](../../docs/areas/rune-ui-views.md#2-sections-and-elevations-sectionrs-sectionrenderrs-workerrs-appsectionrs-uisectionrs).
- `sched.rs`: a schedule on screen (`Grid`, `make`): the core's table as text cells in the project's units and language, the elements each row lists, the totals; `app/schedule.rs`: the grid
  made again after a command, `pick_row`, `row_lit`; `ui/schedule.rs`: its canvas, a `rune_kit::Table`. `paper.rs`: a sheet on screen (`Paper`: the camera framing the whole paper, the
  picture its thread painted of the core's `sheet::draw`, picks and boxes through the sheet's drawing), `paper/render.rs`: what that thread makes; `app/paper.rs`: its canvas's handlers;
  `ui/sheet.rs`: the canvas, a picture and the frames of what is lit. Detail: [the views](../../docs/areas/rune-ui-views.md).
- `orbit.rs`: the 3D view on screen (`Orbit`: the core's `view3d::Camera` orbited, panned and zoomed as Revit's, the software picture its thread made of the model, what a click or box
  finds in it); `orbit/render.rs`: what that thread makes (the `Scene`, kept and brought up to date by an edit, and its picture); `app/orbit.rs`: the canvas's handlers on `App`;
  `ui/view3d.rs`: the canvas, one picture moved through the live offset and scale. The card path is not here: what it would need is in the area doc. Detail:
  [the views](../../docs/areas/rune-ui-views.md).
- `app/export.rs`: `App::export_view`, the view shown written through the core's `export` command (and `export_target`, `export_file_name`); `ui/export.rs`: the top bar's PDF and PNG
  buttons, which ask the system's dialog for the file. The form for the command's other parameters is the dialogs' generic command form. Detail: [the views](../../docs/areas/rune-ui-views.md).
- `library.rs`: the library managers, pure: Materials, Line Styles and Patterns, Fill Patterns, Phases and Phase Filters, View Filters and Templates, Text Types, Project Parameters and Object Styles, each a table of `Model` as JSON and one command; what can be typed is what the command's doc names. `app/library.rs`: the dialog's state and
  handlers (Apply, Delete, New through `Session::execute`). `ui/library.rs`: the dialog. `forms.rs` also has the pickers (`Kind::Pick`: a level, a material, a type, a family, a phase, a line style). Detail: [dialogs](../../docs/areas/rune-ui-dialogs.md).
- `app/start.rs`, `ui/start.rs`, `recent.rs`: the Start dialog (New, Open, the sample house, the recent files and templates, found by Find) and the lists egui keeps beside `settings.json` (`recent.json`, `templates.json`), read capped and written whole. The managers of `library.rs` also take Locations, Classification, Title Blocks and the Publisher's sets, each with buttons to the forms of its related commands (`Source::also`). Detail: [dialogs](../../docs/areas/rune-ui-dialogs.md#round-3-the-project-level-dialogs).
- `keys.rs`: Revit's two-letter shortcuts typed (`Typed`: the letters waiting, the two seconds, the second that makes nothing) and a chord written as the core's table writes it; the table is the core's
  (`crates/core/src/shortcuts.rs`, which a test holds to egui's). `app/keys.rs`: what a code or a chord does, through the buttons' own methods, and the status bar's "not in this window yet". `ui/mod.rs`
  `on_key` reads the typed letters and the chords in every view. Detail: [the views](../../docs/areas/rune-ui-views.md#6-revit-shortcuts-cratescoresrcshortcutsrs-keysrs-appkeysrs-uimodrs).
- `views/find.rs`: the browser's search (egui's wildcards). `app/browser.rs`: a press on a row (open, pick together with Ctrl or Shift, a type's Type Properties, select a link), the tab, and what the browser's menu items do; the
  menu's items are `context::browser_items`, the same `Action` and `App::act` as the plan's menu. Detail: [the views](../../docs/areas/rune-ui-views.md#7-the-project-browsers-leftovers-viewsrs-viewsfindrs-appbrowserrs-uibrowserrs-contextrs).
- `clip.rs`: the clipboard without a window (`Mode`, the view on screen as `copy_to_clipboard` and `paste` take it, `views_like`, `Choose`, the list Selected Levels and Selected Views tick); `app/clip.rs`: Copy,
  Cut and the paste (`copy_selection`, `pasted_text`, `paste_at`), the system clipboard queued in `clip_out` and `paste_asked` for `ui::clipboard_io`; `ui/choose.rs`: that list's dialog.
- `app/underlay.rs`: Show as Underlay and the underlay drawn with the plan (`App::underlaid`, a layer of `ui/plan.rs`); `app/groups.rs`: Create Group, Ungroup, Edit Group, Exclude, Restore from the plan's menu and GP, UG, GE, EM, RA;
  `app/workplane.rs` and `ui/workplane.rs`: the 3D view's work plane named in the top bar and its dialog. Detail: [the views](../../docs/areas/rune-ui-views.md#8-clipboard-underlay-groups-and-the-work-plane-clipsrs-appclipsrs-uichoosers-appunderlayrs-appgroupsrs-appworkplanes-uiworkplanes).
- `discipline/snapset.rs`, `subset.rs`, `standards.rs`, `linkset.rs`, `codecheck.rs`: round 4's dialogs on the discipline framework: Snaps (the plan's `Snapper::snaps`, through `Host::put_snaps`), Filter on the selection (`Host::keep_selected`), Technical Standards (`standard`), Manage Links (`links`, `reload`, `unload`) and the first slice of Building Codes (`code_check`, `code_rules`); `recent::added` and `without` and the Start dialog's template list; `forms::is_path` and the Browse button of a form's file field. Detail: [dialogs](../../docs/areas/rune-ui-dialogs.md#round-4-the-manage-dialogs-and-the-first-slice-of-building-codes). Round 5 made `codecheck.rs` the Building Codes dialog's slices 2, 3, 5 and 6 (`codecheck/tests.rs`), added `mapsystem.rs` (Map System) and `patternlines.rs` (Fill Pattern Lines), `Cell::Open` and `Discipline::picked` (a file to read), `Foot::filters`, Reload From in `linkset.rs`, and `Kind::command`, `of_command` and `of_desktop` (a typed code or a chord opens a command's dialog): [round 5](../../docs/areas/rune-ui-dialogs.md#round-5-the-merges-seams-reload-from-and-building-codes-slices-2-3-5-and-6).
- `app/orbit_box.rs` and `app/orbit_handles.rs`: the 3D view's section box (its on and off, its grips dragged along their axes) and the handles of the wall or column selected alone; `paint/boxframe.rs` draws both over the
  picture. `orbit.rs` also holds the lens and the view's own camera (`Stored`, `Orbit::follow`) and the hover tint; `app/orbit.rs` the Projection toggle. `sched.rs`: a schedule's rows sorted by a column (`Shown::sort`, rows keep
  their `origin`); `app/paper.rs` carries a view or a note of a sheet. Detail: [the views](../../docs/areas/rune-ui-views.md#9-the-3d-view-schedules-sheets-and-sections-round-4-orbitrs-apporbitrs-apporbit_boxrs-apporbit_handlesrs-paintboxframers-schedrs-apppaperrs-sectionrs).
- `app/viewgraphics.rs`: WF, HL, SD (the 3D view's visual style) and EH, VH (hide the selection, or its categories, in the view shown) as the shortcuts run them.
- `tempview.rs` and `app/tempview.rs`: Temporary Hide/Isolate and Reveal Hidden Elements (HH, HC, HI, IC, HR, RH): what a view hides for now, one setting for each view, and the copy of the model the view is drawn from (`App::tempview_model`; the cyan frame is `ui/canvas.rs`). `orbit/fly.rs` and `app/orbit_fly.rs`: Fly Mode (FY); `app/orbit_camera.rs`: a camera view's camera written back once still. `app/section.rs` also has Move in a section (`section_tool_click`). Detail: [the views](../../docs/areas/rune-ui-views.md#10-round-5-temporary-hide-and-isolate-fly-mode-the-camera-kept-the-live-cut-move-in-a-section-tempviewrs-apptempviewrs-orbitflyrs-apporbit_flyrs-apporbit_camerars-appsectionrs-uischeduletestsrs).
- `cowork.rs`, `cowork/ai.rs`, `app/cowork.rs`, `app/cowork/door.rs`, `app/cowork/ai.rs`, `ui/cowork.rs`, `paint/cowork.rs`: Co-Work. `cowork.rs` is what needs no window (`Prefs`, `State` with the session and the dialog's boxes, `address`, the colours, `on_screen` and `view_of`, `marks`) and `cowork/ai.rs` the shared chat's state (`Lending`, `Shown`, `Ai`, the chat as it goes out and is read back);
  `app/cowork.rs` the handlers, the pump `ui::poll` calls, the funnel `App::exec`, `exec_batch` and `exec_script` that every command goes through, but a script's requests (`Host::poll_run`) and the Assistant's tools, which run by `bridge::run` and `Chat::poll` on the local session and which the host's pump relays (a test names them), the presence and following; `door.rs` Ask to Join and
  Make Host (the chat goes with it); `app/cowork/ai.rs` the shared chat in `App` (a guest's message on the host, whose key pays, a key lent once asked); `ui/cowork.rs` the dialog, the knock and lend windows, the top bar's badges and the marks over a view; `paint/cowork.rs` pointers and 3D eyes. Detail: [the views](../../docs/areas/rune-ui-views.md#11-co-work-coworkrs-appcoworkrs-appcoworkdoorrs-uicoworkrs-paintcoworkrs).

- `family.rs` and `family/`: the Family Editor's part that needs no window ([the family editor](../../docs/areas/rune-family-editor.md)): `doc.rs` `FamilyDoc` (a draft of one family in a `Session` of its own, edited by the `family` command, with its own undo, saved, loaded into the project), `docs.rs` `Families` (`App::families`: the documents open, the one shown, the two questions waiting), `exists.rs` ("Family Already Exists", the close question's `Choice`), `category.rs`; `select.rs` (slice 2: `Selection`, the core's `Picked` set, and `Scene`, what a click, a hover and a box find in a view) and `views.rs` with `views/render.rs` (slice 2: which view is shown, zoom, pan and their history, and the thread that makes a view: the family in a scratch project, staged, drawn); `adaptive.rs`, `dialogs.rs`, `dims.rs`, `handles.rs`, `props.rs`, `ribbon.rs`, `scene.rs`, `sketch.rs` and `tools.rs` are empty, one for each later slice. `app/family.rs` with `app/family/` (`open.rs`, `load.rs`, `keys.rs`, `views.rs` the pointer, wheel and view buttons over the document shown): its slice of `App`; `ui/family.rs` with `ui/family/` (`window.rs` the window that replaces the project's while a document is shown and its Ctrl+S, `ask.rs` the two questions, `canvas.rs` the plan or elevation shown, `panel.rs` a placeholder for slice 4, `dialog.rs` empty).

- Slice 5 (the family's dialogs; [the family editor](../../docs/areas/rune-family-editor.md#slice-5-the-dialogs)): `family/dialogs.rs` (`Kind`, `Manage`, `Dialogs`, the dialog open on a document, `encode` and `decode` of a selected part) with `dialogs/types.rs` (Family Types), `param.rs` (Parameter Properties, a page of it), `category.rs` (Family Category and Parameters), `visibility.rs`, `workplane.rs`, `purge.rs` and `selection.rs` (Filter, Select by ID, IDs of Selection), each a `Discipline`; `app/family/dialog.rs` (`DocHost`, the only second `impl Host`; `open_family_dialog`, `open_family_manage`, the `family_dialog_*` handlers); `ui/family/dialog.rs` (the rows of buttons, the dialog over the window); `ui/discipline.rs` draws both the project's and a document's (`Route`, `Shown`). The `family.rs` entry above says `dialogs.rs` is empty: it is slice 5's now.
- `assistant.rs` (the Assistant's state: provider, model, key, sealed, agreement, counts) with `assistant/persist.rs` (its `assistant` key in `settings.json`), `app/assistant.rs` (its slice of `App`: the turn taken in the frame, the chat kept for each saved project) and `ui/assistant.rs` with `ui/assistant/` (`thread.rs` and `composer.rs` hold nothing of the Assistant's, for Co-Work's chat; `page.rs` its settings); `app/updater.rs` and `ui/updater.rs` the updater's banner and Settings rows. The two network crates are dependencies of this crate (the user allowed it 2026-11-30); a window starts with none attached, so no test phones home: [the updater and the Assistant](../../docs/areas/rune-ui-dialogs.md#the-updaters-banner-and-the-assistants-panel).
- Round 6 (dialogs): `discipline/mapdraw.rs` (the dial and the world map as shapes, the map's view) and `Cell::Canvas` with `Discipline::drawing`, `stamp` and `gesture` (a drawn cell, and the pointer on it); `discipline/ruletree.rs` (a rule that is a table, a list or an object, as a form: `codecheck.rs` Edit…); `Snapper::grid_snapping` (`snapping.rs`, `discipline/snapset.rs`); `App::dirty` and the restart question (`app/updater.rs`); files dropped on the Assistant's panel (`ui/assistant.rs`): [round 6](../../docs/areas/rune-ui-dialogs.md#round-6-drawn-cells-grid-snapping-building-codes-forms-and-the-updater-and-the-assistants-loose-ends).
