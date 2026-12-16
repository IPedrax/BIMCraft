# bimcraft-ui-egui

The desktop front end, in egui: a thin shell over the core's `Session`. It reads `session.model` and changes it only through
`Session::execute` (a root rule); what any front end needs (what a plan shows, what is under the cursor) lives in the core. The
map of the modules is in the root `CLAUDE.md`; the write-up of how the window works (docking, settings, picking, snapping, clicks,
startup, tags) is [the desktop](../../docs/areas/desktop.md).

## Adding to the window

- **A tool or a button runs a command.** A new one is a command first (core), then a ribbon button or a tool that passes its
  parameters; its Revit shortcut goes in `SHORTCUTS` (`lib.rs`) and so in Keyboard Shortcuts (KS).
- **Labels use English source messages**, translated through `lang::t`, `lang::tf` or `lang::tc`. Mark indirectly selected labels
  with `bimcraft_i18n::msg!`; run `cargo i18n update` after changing messages. Translations live in `translations/ui/*.po`;
  unfinished entries fall back to English. See [translations](../../docs/areas/translations.md).
  `nothing_a_translated_interface_shows_is_left_in_english` catches known translations the window forgot to use. Core diagnostics stay English.
- **A ribbon tool that drops choices down** goes through `ribbon::choices(ui, &response, open, content)`, not `Popup::menu`: the
  tool may be a row in its panel's list, where a popup of its own would close the list (egui keeps one popup open).
- **An application dialog** uses `popup::Modal` with a title, `popup::body` for the scrolling form, and `popup::footer` for its
  bottom actions. Observe the returned `should_close()` so the corner close button and Escape follow Cancel/Close. A dialog is as tall as
  what it holds (at least its `min_height`, at most the window less a margin, the body scrolling past that), measured each
  frame, so it shrinks when its content does: never size it from what its area took last frame. Its content may run more than
  once a frame (egui's passes, in a window of its own too), so it borrows what it shows and never moves it out.
- **A colour** is edited through `colour::srgb` (or `colour::srgba`), never egui's `color_edit_button_*`: its swatch opens
  the Color dialog, a dialog of its own, where egui's would drop its picker down inside the dialog the swatch stands in.
- **A palette or a window** that docks or floats goes through `dock.rs`; settings the user keeps go in `settings.rs`
  (`settings.json`), never in a project.
- **The 3D view has two painters**: the core's software picture and the card's (`gpu.rs`, `gpu.wgsl`; the design is in
  [views and graphics](../../docs/areas/views-and-graphics.md)). `orbit.rs` picks one for each picture and picks through `Picker`, so a
  change to what the 3D view shows or how it picks goes through both. A test gives the app a card with `gpu::headless()`.

## Testing

- `app(script)` builds the window in Rev, the ribbon's profile, with Revit's palette layout: the tests of what the tools do were written
  round the ribbon. `bimcraft(script)` builds it in BIMCraft's own (the Tools palette, no ribbon) for what BIMCraft's chrome does.
- The app is driven as a user drives it (egui_kittest): `app(script)` builds one on a script's model, then `click(&mut h, P2(x, y))` at
  a model point, `press(&mut h, "Label")` for a button, `shortcut(&mut h, "EH")`, `key`, `type_into(&mut h, "Label:", "text")`, `pick`
  for a check box or radio button, and `h.state()` to read the app. New behaviour gets a test in `tests.rs` or, for an area, in `tests/<area>.rs`.
- Filter while you work: `cargo test -p bimcraft-ui-egui <part of a name>` (`dock`, `browser`, `autosave`, `unhide`, `tag_by_category`).
  The whole crate runs in about 35 seconds.
- Traps: `press("X")` panics when two nodes carry the label (a ribbon tab and a button; a palette and a window): check
  `h.state()` or set the state; a status box in the view's corner can lie over a modal's buttons, so a modal says its errors
  inside itself; a field inside a `Grid` comes out narrow, so use `ui.add_sized`.
- A texture's pixels (the 3D view's picture, a section's) are not in the context, and the harness hands each frame's uploads to a renderer
  that keeps none: `tests/light_canvas.rs`'s `Uploads` is one that does (`Harness::builder().renderer(..)`).
- After a change to how the window looks, look at it in the three looks (Light, Dark, Dark UI with a Light Canvas) and in both profiles
  (BIMCraft and Rev, `style::Profile`): [looking at the result](../../docs/areas/looking-at-results.md).

## The 2D canvas on the card

While a view zooms, `retained.rs` draws the kept drawing's motion mesh (`motion.rs`: each line a quad round its centre line, as
wide on screen as it was drawn, its last pixel faded on screen) rather than egui's triangles scaled, which blurred; a pan alone, and a view once still, draw egui's own triangles, exact. The motion mesh is made from the same shapes as the
triangles, so its colours and tints are theirs.

A plan's triangles are egui's own, made once from `canvas::paint_to`'s shapes and kept on the card (`retained.rs`), so a frame that
changes nothing is a draw call. A shape's look changes in `canvas::paint_prim`, for both paths. A new thing that decides what a plan
looks like goes in `retained::Look`, or the canvas shows it late. The window's renderer's options must stay what `retained::Pipeline`
assumes: no multisampling, no depth buffer, dithering on. The tests compare pixels with egui's renderer on a real card; a harness has no
card, so it stays on `canvas::paint`. While a view moves, the frame shows the last drawing moved (`canvas::Shown`, which also picks through
it, so use its `pick`s and `place`, not the view's pixels, for anything read from the drawing) and `PlanCache::moving` asks a worker for the
exact one; an edit or another level is made in the frame. Plan and numbers: [canvas acceleration](../../docs/canvas-acceleration-plan.md).

## Background view work

`section/tools.rs` owns vertical drawing tools, using core `drawing_plane` references and commands. Never send along/up points as model XY. Only the displayed model generation may commit a pick; view switches cancel partial picks.

Sections/elevations use `view_worker.rs` (bounded latest-request mailboxes) and `section_worker.rs` (snapshot-bound
geometry, pictures and overlays). The UI installs each picture and its picking/display list together, and reprojects
that completed generation during navigation. Never fall back to full geometry work on the UI thread when a job is late.
Keep selected-level grip endpoints in the worker result too; `render::level_ends` builds whole-model work.
The worker prepares with `SectionWork::new_deferred_cancellable` and fits with `section_fit_cancellable`; a job stopped part
way publishes nothing, and what the renderer keeps of it is whole.
With a graphics card (`Request::card`, the window's device, on which the worker makes a `Gpu` of its own), a state's first
picture is the processor's and the worker makes the state's `render::SectionCard` on a thread of its own beside it; a pan,
a zoom or a resize is drawn on the card from it (`SectionCard::through`) and read back (`Gpu::read_back`,
`Image::from_card`), so it picks and tints as the processor's picture. An edit stops that thread before the work is brought
up to date; where the card fails, the processor draws.

Ordinary UI harnesses use inline section execution for deterministic tool tests. `section::worker_tests`,
`section_worker::tests` and `view_worker::tests` exercise actual threaded publication, cancellation and navigation picking.
New worker lifecycle behavior needs a real-worker test, not only an inline harness assertion.

## Module map

One line per module: what it owns. Read the module's file and, for the areas it names, the write-up in `docs/areas/`.

- `lib.rs`: the app: ribbon, menus, tools, tabs, files. `canvas.rs`: the plan canvas (picks, tools, grips; a drawing made of the scans' index nodes read already, made whole on a worker); `retained.rs`: its triangles kept on the card. `chain.rs`: Tab's candidates in a plan or a section (a line's tangent chain, or the line), from the core's `chain` builder. `guide_refs.rs`: the references a rest or Q marks for snapping (a wall's face, a line, a grid), and the ring that marks them. `orbit.rs`: the 3D view (and the nodes of indexed scans streamed into it as it moves); `stream.rs`: that streaming, its loader threads, its queue asked afresh each move and the budget of the card's nodes ([point clouds](../../docs/areas/point-clouds.md)); `orbit/placement.rs`: a window's and a wall's drag there; `orbit/openings.rs`: Door and Window there, the opening shown before the click; `orbit/tools3d.rs`: Move, Copy, Rotate, Mirror and Level there, and the plane facing a side; `gpu.rs` and `gpu.wgsl`: drawing it on the graphics card (the nodes kept there, and eye-dome lighting); `gpu/raster.rs` and `gpu/points.wgsl`: the points by a compute pass with 64-bit atomics, where the card has them. `section.rs`, `paper.rs`: sections and sheets (a sheet's viewports turn with Rotate, and its preview uses `sheet::corners`; a sheet's Size and Orientation are drop-downs in `properties.rs`, shown only on a sheet with no title block); `select_title_block.rs`: Select Title Block, which New Sheet and the Title Block tool (TB) open: the project's title block types, None and Load…; `section/tools.rs`: Dimension, Detail Line, Trim/Extend and Move in a section's or an elevation's drawing plane; `section_worker.rs`, `view_worker.rs`: views made off the interface's thread. `properties.rs`: the Properties palette. `project_units.rs`: Manage > Project Units, its table of Length, Area, Volume, Angle, Slope, Mass Density, Time, Speed and Currency, and each one's format dialog. `browser.rs`: the Project Browser, its list picking (click, Ctrl, Shift) and its Delete (Del and the right-click menu) through `delete`/`delete_type` as one undo step. `dock.rs`: docking palettes and floating views. `settings.rs`: File > Settings. `lineweights.rs`, `objectstyles.rs`, `linestyles.rs`, `fillpatterns.rs`: Manage > Line Weights, Object Styles, Line Styles and Fill Patterns. `sketch.rs`: sketch mode (Edit Boundary, Finish and Cancel); `sketch3d.rs`: the sketch in the 3D view, on its element's plane; `contour.rs`: the one contour path of a new floor, ceiling, roof, shaft, Framing System and revision cloud. `standards.rs`: Manage > Technical Standards, a built-in preset read-only (UA — DSTU B A.2.4-4:2009 among them) and a copy of the project's edited whole, with Duplicate, the project's divergence and a Dimensions & Annotations tab of its section, elevation, level, spot and text types. `codes.rs`: Manage > Building Codes (an Overview and a tab for each discipline: [building codes](../../docs/areas/building-codes.md)) and the code check window; `codes/tree.rs`: a rule that is more than a number, shown as a form, a table or cards. `stairgrips.rs`: stair grips. `stairdisplay.rs`: Stair Display, how a plan or a view template shows stairs on the level below, their own and above. `shape.rs`: Shape Editing's actions, from a plan or the 3D view. `electrical.rs`: the Electrical Settings, the first sections of the Building Codes' Electrical tab. `notes.rs`: text notes written on the canvas, and Text Type Properties. `dimtypes.rs`: Dimension Type Properties. `typeprops.rs`: the look every Type Properties dialog shares. `draw.rs`: the Draw panel and its Options Bar. `groups.rs`: Create Group, Place Model Group and Place Detail Group, Repeating Detail, Ungroup, Edit Group, Exclude and Restore, and the group conflict dialog. `start.rs`: the start page. `context.rs`: the right-click menu. `find.rs`: Find (Ctrl+K), every tool and view by what is typed. `script.rs`: Manage > Run Script, a script tried and run in parts at its `save`/`open`/`new` file commands. `presets.rs`: the project's scale, the tools left out (Edit Tools) and named presets of the layout. `dialog.rs`: the file dialogs, on a thread of their own. `popup.rs`: movable dialog frames, scrolling forms and fixed bottom actions. `colour.rs`: a colour's swatch and the Color dialog it opens. `own_window.rs`: floating views, palettes and dialogs as windows of the app's own, borderless, to any screen ([the desktop](../../docs/areas/desktop.md#windows-of-the-apps-own-more-than-one-screen)). `window.rs`: the window's size, kept and fitted to its screen. `control.rs`: the control port, agents working on the window's project. `cowork.rs`: Co-Work in the window: Collaborate > Co-Work (CW), its dialog and Settings page, a guest's commands sent through `bimcraft_cowork::live` from `exec` ([Co-Work](../../docs/areas/cowork.md)); `cowork/chat.rs`: the session's shared AI chat, who pays, a guest's key lent once its owner says yes; `cowork/door.rs`: Ask to Join and the host's knock dialog, Make Host and a guest's window taking over.
- `projects.rs`: several projects open at once in one window: each its own session, view tabs, selection, undo and autosave; the document bar switches and closes them, and a family's Load into Project asks which project takes it when several are open. `tabcolors.rs`: Colorized Tabs on the View tab, the dialog of up to ten colours and their switches, assigned in open order to projects' and families' tabs ([the desktop](../../docs/areas/desktop.md)).
- `roof_edges.rs`: numbered eave/plane selection and draft pitches in plan/3D, applied through `modify` ([roofs](../../docs/areas/levels-walls-roofs.md)).
- `rehost.rs`: Pick New Host in plans, with snapshot-bound previews and commits through the shared command ([desktop](../../docs/areas/desktop.md)).
- `background_grid.rs`: the view/template grid editor and canvas layer.
- `underlay.rs`: a view's underlay on screen: made on its own worker after the view, kept on the card, snapped to; Properties' Underlay group, Underlay Settings, and its Move and Rotate ([views and graphics](../../docs/areas/views-and-graphics.md#underlays)).
- `bench.rs`: `bimcraft --bench`, a scenario run on the real window with every frame timed ([the desktop](../../docs/areas/desktop.md#benchmarking-the-window)). `pacing.rs`: on Windows, presenting without the driver's vsync and pacing frames to the monitor's refresh ([the desktop](../../docs/areas/desktop.md), Frame pacing). `software/`: the window without a graphics card: `software/mod.rs` which draws a start's window (`choose`), `software/raster.rs` egui's triangles drawn on the processor, `software/window.rs` the winit window, egui-winit and softbuffer around them; `BimApp` reaches its host through the `Host` trait (`lib.rs`), eframe's or this one ([the desktop](../../docs/areas/desktop.md), No graphics card). `opening.rs`: a big project read on a thread of its own, with its progress and Cancel. `swap.rs`: the banner that says the machine has started to swap. `motion.rs`: a plan's lines as they stay sharp while the view zooms ([sharp zoom](../../docs/sharp-zoom-research.md)).
- `finishes.rs`: a room's floor and ceiling in Properties, and what Delete asks of them. `minimap.rs`: the Navigator's minimap. `display.rs`: Graphic Display Options (GD), the 3D view's edges, ambient shadows and eye-dome lighting. `viewrange.rs`: View Range, a plan's or a template's planes, each from a level, under its picture. `halftone.rs`: Halftone/Underlay's slider.
- `graphics.rs`, `templates.rs`, `footer.rs`, `phasing.rs`: Visibility/Graphics, View Templates (and Assign View Template), the view control bar, Phasing and the Renovation palette. `filter.rs`: Filter on the selection. `parameters.rs`: Manage > Project Parameters, all of it. `projectinfo.rs`: Manage > Project Information. `classification.rs`: Manage > Classification Manager (CI), its AI step asked through the assistant's client. `inquiry.rs`, `recent.rs`, `autosave.rs`, `updates.rs`, `revit.rs`: Manage > Inquiry, Open Recent, autosave and recovery, the update banner, Revit files. `project_templates.rs`: project templates: the New Project popup, Settings > Templates and Save As > Template… ([the desktop](../../docs/areas/desktop.md#project-templates)). `pyaddins.rs`: the PyAddins tab and the Script Automation palette. `plugins.rs`: the Plugins window, the plugins' ribbon tabs and the report dialog; `markdown.rs`: the Markdown subset a plugin's report may carry, parsed once when the report opens and drawn in its dialog. `clipboard.rs`: Modify > Clipboard, Ctrl+C, Ctrl+X and Ctrl+V on the system clipboard, Paste from Clipboard's preview and the Aligned options ([copy and paste](../../docs/areas/copy-paste.md)).
- `assistant.rs`: the Assistant palette (AI) and its Settings page, the provider, model and key ([the assistant](../../docs/areas/assistant.md)).
- `panelsched.rs`: the panel schedule on screen, a distribution board's load schedule as a view ([structure and MEP](../../docs/areas/structure-and-mep.md)).
- `export/`: File > Export… with its page preview, printing and PDF settings, and exports written on a thread of their own with
  Cancel. `printsets.rs`: the Print Sets window, and a set named from the browser's pick. `publisher.rs`: the Publisher
  ([export](../../docs/areas/export.md)).
- `coordination.rs`: Manage > Inquiry > Coordination, for checking category pairs and opening BCF viewpoints ([export](../../docs/areas/export.md#coordination)).
- `coordinates.rs`: Manage > Project Location, the Location window (sites, points, the map system and its world map, Manage's
  cards, Convert), the site's points in Properties and the 3D view, and Rotate Project North's tool ([coordinates](../../docs/areas/coordinates.md)).
  `spots.rs`: the Spot Coordinate tool's type and Spot Coordinate Type Properties.
  `leveltypes.rs`: Spot Elevation and Level Type Properties, which Edit Type opens for a spot elevation or a level.
  `sectiontypes.rs`: Section and Elevation Type Properties, which Edit Type opens for a section or an elevation.
  `headingui.rs`: the Heading group they share with Spot Elevation and Level Type Properties: annotation family, type, offsets, Parameter Links, label.
  `gridtypes.rs`: Grid Type Properties, which Edit Type opens for a grid, and the type the Grid tool draws in ([grid types](../../docs/areas/views-and-graphics.md#grid-types)).
- `site/`: the Massing tab's site tools: Import from OpenStreetMap and Build Shell (`site/shell.rs`), the fetch on a thread of its
  own handed back to its unchanged command, and the map an area is drawn on (`site/map.rs`) ([geofetch](../../docs/areas/geofetch.md#the-massing-tabs-site-tools)).
- `materials.rs`: Manage > Materials, its three columns, and the Standard Colors window ([materials](../../docs/areas/materials.md)).
- `links.rs`: Link Model. `manage_links.rs`: Manage Links. `asset_manager.rs`: Manage > Annotation Settings > Asset Manager. `image_grips.rs`: a placed image's corner grips, and its tint and outline when selected or hovered. `scope_box.rs`: a selected scope box's corner and edge grips ([scope boxes](../../docs/areas/scope-boxes.md)). `scale.rs`: Modify > Scale (RE), its popups, points and preview ([the desktop](../../docs/areas/desktop.md)). `clouds.rs`: Insert > Point Cloud, a big scan read (or indexed: Keep full detail) on a thread of its own with its progress and Cancel, and the browser's Find Index…. `cad.rs`: Insert > Import CAD and Link CAD. `mesh.rs`: Insert > Import 3D Model. `section_box.rs`: the 3D view's section box, its Properties and grips, and Linked 3D View. `triad.rs`: the 3D view's navigation triad. `view_house.rs`: the view house, Revit's ViewCube as a little house, in the project's and the families' 3D views: its zones, names, drag, menu, House Colors and the choice of it or the triad ([the desktop](../../docs/areas/desktop.md#the-view-house)). `spacemouse.rs`: the 3D mouse, read on a thread of its own, moving the active 3D view. `fly.rs`: the 3D view's fly mode (FY), WASD, QE and the mouse. `camera.rs`: a 3D view's camera in Properties, bound to the view the 3D tab shows or one picked on a plan (perspective, lens, eye, and a camera view's name, eye and target). `structure.rs`, `mep.rs`: the Structure tab and the discipline tabs. `reinforce.rs`: the Reinforce dialog. `steel.rs`: the Quantities dialog (Materials QT, Steel List BL, Cut Plan CU), Structure > Quantities ([quantities](../../docs/areas/quantities.md)). `takeoff.rs`: View > Schedules > Material Takeoff and the Quantities dialog's button: the dialog that makes a takeoff view (its categories, grouping, waste, level and name). `rebar_detail.rs`: the Reinforcement Detail dialog (DD) and a detail's read-only tab ([rebar detail](../../docs/areas/rebar-detail.md)). `curtain.rs`: a curtain wall's Edit Pattern. `railingtype.rs`: a railing type's Edit Railing (its rails, posts, balusters and panel), a railing's Edit Hosts, and one part of it picked by Tab (its Properties, Delete leaving it out). `framing_members.rs`: a framed wall's members picked by Tab in a plan and the 3D view, their Properties and Delete ([structure and MEP](../../docs/areas/structure-and-mep.md#members-edited-one-by-one)). `profile.rs`: a wall's Edit Profile, sketched on its face in a section, an elevation or the 3D view (`sketch3d::Surface::Profile`, as a roof's profile is), and Go To View from a plan. `editor.rs`, `editor/*.rs`, `adaptive_*.rs`, `favorites.rs`: the Family Editor ([each file](../../docs/areas/families.md#where-the-code-lives)), adaptive families and Favorites. `style.rs`: look and feel, the BIMCraft and Rev profiles, light and dark, theme presets and the user's accent, floating cards or compact. `ribbon.rs`: the ribbon's panels, their lists, and folding them to fit. `titlebar.rs`: the window's own title bar and frame. `zoom.rs`: Zoom In Region, Zoom Out (2x) and Previous Pan/Zoom over any view's camera. `icons.rs`: the icons, drawn in code (`--example icon_catalog` exports them). `lang.rs`: language selection and the interface PO catalogs; `lang/font.rs`: Chinese and Korean font support. `tests.rs`, `tests/`: the app driven as a user does.
