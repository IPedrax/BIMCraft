# The desktop app: browser, docking, settings, picking, snapping, clicks, startup, tags

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

The Project Browser (`browser.rs`) builds its tree as `Node`s and draws it through its tab (`browser::Tab`) and its search
(`browser::spans`, wildcards and all, a pure function with its tests): a new kind of entry is a `Node` in `browser_tree`.
Its views, sheets and schedules come from the core's organization (`bimcraft_core::browser::organize`, the
[organization](#the-project-browsers-organization) below): `row_leaf` turns each of the core's rows into a `Node`. A row is
drawn by `browser::tree_row`, not egui's selectable label, which pads an unhovered row one stroke less than a hovered one and
so moved its name as the pointer came over it; the row's icon goes in front of its name, muted while what it stands for is on
no sheet and in the accent once it is (`browser::on_sheet`). A sheet has no icon but a `+` (`paint_plus`) that unfolds the
views and schedules placed on it (`browser::placed`), then what is drawn on it in 2D (`browser::drawn_on`: its tables, then its
notes, symbols, regions and detail lines; not its title block); a double click on a view opens it, not the sheet, and a click on
something 2D selects it.

A view or a schedule is also a drag source (`browser::BrowserDrag`, its `place` a `DragPlace`): dragged onto the open sheet it is
dropped at the pointer (`paper.rs`, `BimApp::drop_on_sheet`), which previews its frame and runs `place` there, so the
built-in schedule becomes the project's, a project schedule or a view is placed as it is, the new viewport is selected and one
undo step undoes it. A level's ceiling plan goes once it is a view of its own; panel schedules and reinforcement details are
not drag sources. While a schedule moves over the paper its corners snap, within `SNAP` screen pixels, to the sheet
border's, the title block's and the schedules already on the sheet's corners (`sheet::border_frame`, `sheet::title_frame`,
`paper::place_target`, `paper::placed_schedule_frames`), and the frame is previewed and placed at the snapped middle; a
small square marks the corner it took. A view goes where it is let go. A release off the paper changes nothing; with no sheet
open the status says to open one.

It is a list too: a click picks the row (a view, a sheet or a schedule opens on a double click), Ctrl adds or takes one, Shift takes the run from the last pick, and
the picked rows (`BrowserSel`) stay picked while views open. With the browser the last clicked, Delete (Del, or Backspace on
a Mac) takes the picked rows and never the view's selection behind them; anywhere else it deletes the view's selection as
before. Elements go in one `delete`, types and families through `delete_type`, all in one `Session::transaction`, so Undo is
one step and a used type rolls the whole batch back: its refusal names the users (an element's category, id, family, type,
level and position, or the heading, standard or group that holds it), and Select by ID finds an element by the id it says. Every row that can be deleted has Delete in its right-click menu (a
type says Delete Type, a family Delete Family, a link Delete); `{3D}`, the seven standard schedules, groups and headers have
none. A right click outside the picked rows picks the one clicked first, as a list does; a click on empty space lets the
picking go. A field or a dialog takes the key first, and a hidden palette keeps no focus.

The browser rows are a keyboard list too: ArrowDown/ArrowUp and Home/End move the picked row over the rows the current
tab, search and folded groups leave visible, without opening a view, and scroll the row into sight; Enter runs the picked
row's action (a view, schedule or sheet opens, a type's action runs, a link or element is selected). `BimApp::browser_rows`
keeps the pickable rows drawn last (`browser::VisibleRow`, in display order); `BimApp::browser_step`, `browser_edge` and
`browser_open_selected` move and open them from `BimApp::keys`, before the shortcuts, while `browser_focus` is set. A search
field, a rename editor, a dialog or a manual tool keeps Enter; with the tool in Modify and no field focused, Enter opens the
row. A folder or a family is no row of the list: the arrows pass it, and with one clicked last Enter opens nothing. A view placed
on an unfolded sheet has a row there and one among the views, so `BimApp::browser_cursor` keeps which of them the cursor is on.

A family's row in the Project Browser (Families, and All) sits inside the group of its category (`Family::category`):
every family of `Model::families` is listed under its category's group, and hosted door and window families
(`Casement Window`, `Single Door`, …) share the `Doors` and `Windows` groups with those categories' system types;
annotation families sit under `Generic Annotation`, title blocks under `Title Blocks`, and the other categories under
their own names (`Furniture`, `Plumbing Fixtures`, `Generic Components`, …). The category groups are listed
alphabetically and hold their families alphabetically, with no family at the top level. A family's row has **Edit Family**
and **Save Family As…** first in its right-click menu, before Rename and Delete Family; system families and type rows have
neither. Edit Family opens the family's document in the Family Editor (`edit_family`), bringing forward the one already
open with its draft kept. Save Family As… writes the project's definition of the family (not an open draft) to a `.bimf`
file picked in the system's save dialog: the snapshot is taken when the item is chosen, and the file is written locally
when the dialog answers, so the project, its history, active tab and open drafts stay as they were
([families](families.md)).

A row that names something (a level, a view, a schedule, a sheet, a family or a type) also carries a `browser::Ren`, which
survives the tree being built again each frame. F2 (or the row's Rename, with `F2` shown) opens a `TextEdit` in the row
over its name, for the row last clicked, whose accent bar marks it even when several are picked. Enter saves it as one undo
step, Esc cancels, and losing the focus saves what the command takes and cancels what it refuses, saying why in the row or
the status line. With the browser the last clicked, F2 is handled before the shortcuts, so a tool's F2 binding (Floor Plan)
does not take it; with no row to rename it falls through, and F2 opens the Floor Plan as its Keyboard Shortcut says.

### The Project Browser's organization

As Revit's Browser Organization and Archicad's View Map, the project (`Model::browser`, `bimcraft_core::browser`) organizes
the browser's three trees, views, sheets and schedules, one of two ways, the same for all three (`browser::Mode`). By
parameters (the default), each tree is grouped by the scheme in force for it: a library entry (`Model::browser_schemes`,
`library::Kind::BrowserScheme`) of up to six levels, each a field and optionally its first n characters (a sheet number's
discipline letter); none in force, views and schedules are grouped by type as the browser always was (a callout under the
view it is of) and sheets are one list. By hand, each tree has folders (`browser::Folder`, a part with an id and a GUID, nested
up to 16 deep) that hold rows as `browser::Item`s by GUID; a level's own plan is held by its level's GUID, `{3D}` and the
standard schedules by name, and a row finds its folder by any of its names (`Row::aliases`), so a rename that makes a level's
plan a view of its own keeps it in its folder. A row no folder holds is at the top of its tree, after the folders, which is
where a new view lands; a view deleted leaves its folder (`Model::prune_browser`, after every command).

Turned to folders (`browser_organization {mode: "folders"}`), the grouping in force becomes the folders (`browser::to_folders`,
named in the project's language); turned back to parameters, the folders go and every tree is grouped by its default again.
The commands are `browser_organization`, `browser_scheme`, `browser_folder` (make, rename, delete: what a deleted folder held
goes up to its parent) and `browser_move` (rows and folders into a folder or to the top), all checked in
`Organization::check`. In the window, every row's and group's right-click menu has Browser Organization… (`browser_org.rs`),
which picks the mode (it warns that going back to parameters takes the folders away), the scheme in force for each tree, and
edits schemes: New (grouped as the one in force to begin with), Delete, the name and the levels; OK runs it all as one undo
step, the schemes first, so the grouping picked is the one that becomes folders. Organized by hand, a folder row has an open
or closed folder for its toggle (`paint_folder`) and its own menu (New Folder, Rename, which is F2's, Delete Folder); the top
of a tree has New Folder; rows and folders drag onto a folder or the top of their tree (`BimApp::drop_target`), a picked row
taking the other picked rows along.
`BimApp::browser_ren` is the row F2 renames and `browser_edit` the name being edited. The picks follow a rename, so Delete
never acts on a name that is gone, and Delete on a renamed level plan still takes the level. The command is `rename`
([schedules](schedules.md), [families](families.md), [views and graphics](views-and-graphics.md)); a family's type and a
category's type go through `rename_type`, and the window follows them in `component` and `types`, so the Component tool
never goes on placing a name that is gone.
Palettes dock and float (`dock.rs`): `Docking` is where they are (stacks of tabs down the left or right side or along the
bottom, or floating windows), apart from its drawing, so tests and the settings file read it; a new palette is a row of
`Palette` and its body in `palette_body`. A view's tab floats it in a window (`BimApp::floating`; `views` are the tabs and
`front` the one the views' area shows): the active view (`BimApp::sheet`) takes the tools, any other on screen draws through
`view_pane` as it is, with the canvas `at_rest` and `passive` set so it takes no clicks, and a click makes it active. What
a view was drawn with is its own (`panes.rs`): the active view's in the window's fields (`canvas.drawing`, `cut`, `drafted`,
`paper`, `underlay`), every other one's in `BimApp::panes`, put in those fields only while it is drawn. So the views beside the
active one stand as still pictures while it is zoomed or panned, and are drawn again once after an edit; the view opened takes
its own along (`hand_pane_over`), and one that leaves the screen lets go of it (`prune_panes`). A new cache of one view's
drawing goes in `Pane`, or views side by side throw away each other's at every frame. Widget
ids inside a view are per view (`push_id`), so two views on screen never clash. The start page is `start.rs` (`BimApp::home`; the desktop's `main` shows it when given no file, the quick access bar's Home and Ctrl+D bring it back over a project and go back to it, `BimApp::toggle_home`, and `Home::over` says there is one behind it): its tiles' pictures are drawn on a thread (`start::picture`, a project file's 3D view) and a test waits for them with `Home::settled`. Its Sample Project button (`Pending::Sample`, `BimApp::open_sample`) builds the sample house, `bimcraft_core::sample::SAMPLE`, as a project with no file, so Save asks where to put it; it goes through `guard` like New and Open, and the script's steps are not undo steps, as with `--sample`. Its Families group (New Family, its categories dropped down, and Open Family…) opens a family document over the page ([families](families.md)). File > Settings is `settings.rs`, the user's
`settings.json` beside the favorites (`BimApp::use_settings`, which the desktop's `main` calls; tests never write it unless
they hand it a file): what it keeps is `Settings`, written when it changes, between drags; a setting still to come goes on
its page greyed out (`later`).

### Windows of the app's own (more than one screen)

A floating view, a floating palette and every dialog that goes through `popup::Modal` is a window of the app's own on the
desktop (`own_window.rs`, an egui immediate viewport), so it can be dragged off the main window onto any screen. None wears
the system's title bar, on any system (`own_window::borderless`: no decorations, and on macOS no title bar, title or traffic
lights either): each draws its own header, whose ground moves the window by the system's own move (`StartDrag`), so the
system's snapping works, and thin zones along its edges resize it (`BeginResize` on Windows and Linux; macOS can't be asked,
so there the window follows the pointer, `own_window::resized`). While BIMCraft has the focus its windows lie over the main
one (`WindowLevel::AlwaysOnTop`); while another app has it they are ordinary windows. Their corners are the layout's: in Floating
each asks the system for round corners when it is made (`egui_winit::round_borderless`, our change to the vendored
egui-winit: winit's `with_corner_preference`), which Windows 11 gives and no other system has a setting for; in Compact it asks
for none. There the window stays opaque and is painted square, the system cutting the corners. On macOS and on Wayland
the app rounds them itself (`own_window::paints_round`, `BimApp::round_windows`, set by `main.rs`): in Floating a dialog's
window is see-through (`with_transparent`) and its ground is painted with `popup::WINDOW_RADIUS`, in Compact it is opaque
and square. eframe gives every window the main window's kind of surface, so the main window is made see-through too, clears
to nothing (`App::clear_color`) and is told it is opaque again once it is up (`own_window::round`). X11 stays square,
since a see-through window needs a compositor nobody can ask for, and so does the processor's renderer, which can't draw
one. A dialog drawn inside the main window (the tests) is round in Floating and
square in Compact by its frame (`popup::studio_frame`). A floating view's header has Full Screen,
Minimize (the system's), Dock (back onto the tab bar) and Close, and the system's close (Alt+F4, Cmd+W) closes it as Close does; the
keys typed in it that nothing there took go to the main window's next frame (`BimApp::forwarded`, `raw_input_hook`), so
shortcuts, Escape and Delete work there too. A dialog in a window of its own is as big as what it holds, measured each frame,
first centred on the main window, which stays dimmed and takes no clicks behind it; a click there brings the dialog forward.
Its content is drawn in every pass egui runs of its window (`Modal::show` takes an `FnMut`): egui runs a pass again when it
meets something new, as a grid it hasn't measured, and shows that pass, so a dialog drawn only in the first came up empty and
shrank to its title for a frame each time a tab or a list brought a grid in. A dialog just asked for is laid out once unseen in
the main window before its window opens (`popup::Modal::show_own`), so the
window comes up whole at its size: opened at a guess and grown to what it measured, it came up small and filled in over the
next frames. A colour's swatch opens the Color dialog (`colour.rs`), a dialog of its own over the one it stands in, as Revit's:
egui's picker with the original and the new colour, the colour set at OK, so a picker never stretches the dialog it was opened
from. A list that opens in a dialog is drawn in the same window, which egui's popups can't leave. Its first frame is measured
unseen, placed as if it had no height, so the window leaves it be; the next, egui knows its size and opens it where the window
has room, below what opened it, above or beside, and the window doesn't change. Only a list that fits nowhere grows the window,
by its own size along the edge egui pushed it against, and the window stays that size until the list closes, then is the
dialog's again (`popup::window_size`, `popup::holding`): grown and shrunk round a list each frame, the window jumped.
Its room (`popup::body_room`) is still the main window's. Where egui can't open windows (the tests' harness,
`Context::embed_viewports`), all of them are drawn inside the main window as before, and a floating view's Minimize folds it
to its title and its Full Screen fills the main window. Full Screen, in a window of its own, is the system's on the screen
the view stands on (`OwnWindow::fullscreen`, a change of `with_fullscreen`); Exit Full Screen, or the system's own way out
(Escape or the green button on macOS), brings it back where it stood (`FloatView::fullscreen` keeps `at` and `size` while
it lasts). Palettes, settings and other dialogs have no Full Screen. A window of its own is dragged by the system, so it
docks by its Dock button or menu, not by being dropped on a zone.

A floating view that isn't the active one becomes it at a press, a wheel notch or a pinch over its drawing, and that press or
notch then acts in it as in the active view (`BimApp::wake_floating`, `Canvas::wake`): a view on another screen is seldom
the active one when the hand comes to it, and its first click or notch used to be spent on making it so. Its widget is a
frame too new to have been hit by that press, so the canvas takes it itself in the frame it woke (`Canvas::woken`, in `track`,
`navigate` and the 3D view's input). The pointer only passing over it leaves the active view, and the tool in hand, as they
are. A view docked beside the active one still takes its first click to become active.

Inside a window of its own the code runs in that window's pass of the one egui context: a call that takes the context's
lock (`ctx.viewport_id()`, `ctx.input`, `ctx.content_rect()`) must never be made inside another one's closure
(`ctx.data_mut(|d| …)`), or the window waits on itself for good. A dialog's room did that, and every dialog in a window of
its own froze the app on its first frame. The tests reach these windows as eframe does (`tests/own_windows.rs`):
`own_windows` turns embedding off and installs an immediate-viewport renderer that runs each window's pass inside the main
one's, with events sent to a window by its title or viewport; a lock taken twice fails a debug build after 10 s.

A working aid is drawn over a plan's or a ceiling plan's canvas, in `canvas()` right after the drawing: the view's name in the
bottom left corner (`BimApp::corner_name`, over the view control bar where that floats over the corner, `bar_cover`; a ceiling plan's
reads `Level 1 (Ceiling Plan)`, as an image's does). It is the window's alone: `render::draw` hasn't it, so no PNG, sheet or
printout does. A section or an elevation has the same label (`section_view`): the drawing its window paints,
`SectionOverlay::draw`, leaves the name out, where an image of the section (`render::section`) letters it in the drawing's own
lettering. File > Settings > User Interface > Plans has a box for it (`BimApp::show_view_name`; kept in `settings.json` as
`view_name`, on when the file doesn't say), and New and Open keep it. The screen-only origin marker it once had beside it is gone:
where the project's 0, 0 is, is the Internal Origin's mark, Site's in Visibility/Graphics ([coordinates](coordinates.md)), so the
view's graphics alone say whether it shows (`settings.json`'s `origin_marker` is still read and written, and does nothing). Tests:
`tests/origin.rs`, in both profiles.

The minimap (`minimap.rs`, the same in both profiles) is at the top of the Navigator, Rev's Project Browser, under a header that folds
it away: folded at first, so the tree keeps its room (the tests that click the tree's entries where they are drawn rely on it), and
egui keeps the fold for the session. Unfolded, it is as wide as the palette and no taller than a third of what is left of it. For the
active plan, ceiling plan, section or elevation it draws the whole view small (`render::plan`, `render::ceiling_plan`, or a section's
picture and `render::section_over`, fitted into `SIZE`), drawn again only for another model, view or canvas theme, never for a pan or
a zoom; the 3D view, sheets and schedules have none. The part the view shows is outlined on it, from the canvas's camera
(`Canvas::view`). A click centres the view there and a drag pans it as it goes, both through `Canvas::centre`, which keeps the zoom: a
drag begun on the outline takes the view with it, one begun beside it moves the view there first. `tests/minimap.rs` clicks and drags
it in both profiles (`Minimap::screen` is where a model point is on it).

View > Dark Mode and Settings > User Interface offer the same themes. **Dark UI, Light Canvas** keeps plans, ceiling plans,
sections, elevations and 3D views on a light background while the interface stays dark. Sheets stay white in every mode, as they print, unless the user ticks **Dark Sheets** under the themes (`Settings::dark_sheets`, off at first): then a sheet, and what is drawn as one (a graphic or a column schedule, a rebar detail), is dark wherever the canvas is (`style::sheets_dark`), and white again on a light canvas. It is the screen's alone: the core never hears of it, so PDF, PNG, print and the Export dialog's preview stay white. A dark sheet's paper is `canvas::sheet_paper` and its ink the canvas's (`Place::dark`, `canvas::color`); a section's or an elevation's edges are lines and take that ink, and where they are too many and so a picture (`Part::Projection`), it swaps paper and ink, as a hidden-line 3D view's does; a shaded 3D view and a section's scan (`Part::Picture`) keep their colours on the dark ground, and a photo or a placed picture is shown as it is (`paper::for_dark`). The sheet's drawing is kept through the change and its pictures are sent to the graphics card once for a ground, never for a pan or a zoom. `Settings::light_canvas` is saved alongside `theme`
in `settings.json`, defaults to false for older files, and is only read with the dark theme (`Settings::from_json` drops it from
any other, so a hand-edited file never leaves the menu with no choice picked). `style::dark` chooses interface colours;
`style::canvas_dark` controls canvas ink, fill and background conversion, and the section/3D image cache keys. Both software
and GPU 3D painters use the canvas background. What the drawing paints in a palette (the fill of what is selected or hovered,
a crop region's outline) takes it from `style::canvas_pal`, which follows the canvas, not `pal`, which follows the interface:
`DARK`'s fills are near-black on a white drawing. A light canvas has a palette of its own (`CANVAS_LIGHT`: a deeper hover stroke and
selection tint than the interface's `LIGHT`, which keeps the tints it always had, so the plain Light window's chrome is unchanged). A scan is dimmed only on a dark canvas (`canvas_dark`), so a dark interface
around a light drawing leaves it as it is.

New and Open (`BimApp::reopened`) keep the look: a new `BimApp` would run `style::apply` again, which sets the theme
preference back to the system's (and `keep_settings` would then write that over the user's choice), so `reopened` carries
`styled`, `theme_wanted` and `light_canvas` over.

Application dialogs use `popup.rs`: a shared modal frame with a draggable title bar and a corner × button. Each dialog keeps its own
position while the application is open; dragging is constrained to the application window. The × button follows Cancel/Close, so it never
applies a draft; so does Escape. A click beside a dialog, on the dimmed window behind it, does nothing: only its buttons, its × and Escape
close it. Nested dialogs keep their own positions and close independently. The dialog body scrolls separately from its footer;
OK, Cancel, Apply and other closing actions stay at the bottom, including on shorter windows and when tabs have different amounts of content.
Imports and installations keep their close button disabled while they replace the project or application. Native file dialogs keep their system frames.

The system's file dialogs (Open, Save As, the exports, Load Family, Link Model, a material's picture) are asked for through
`BimApp::ask_file` (`dialog.rs`), never with a blocking `rfd::FileDialog`: a native dialog run inside the window's event
handler nests a run loop in it, and on macOS a drag reaching the window meanwhile re-enters the handler and aborts the app
(issue 43). The dialog (`rfd::AsyncFileDialog`) is begun on the window's thread, where AppKit wants it and where a sheet does not
block, and waited for on a thread of its own; `ask_file` is given what to do with the path, and `BimApp::dialog_answered` does it in a later frame (a cancel does nothing; one dialog is open at a time). A step
that goes on after a save (the unsaved-changes prompt's Save) is that `then`. A file dropped on the window is queued in
`opens`, as one the system asked for, but a family dropped on a project, which is loaded into it ([the family library](family-library.md)). A test hands the app a `Dialog` whose answer it sends itself (`tests/dialog.rs`).

An ask made while the window is drawn is queued and begun at the frame's end (`BimApp::start_dialogs`), where the frame's
`eframe::Frame` is known: the dialog is parented with `rfd::AsyncFileDialog::set_parent`, so the window manager keeps it above
BIMCraft and gives it the focus (issue 49). A dialog that does not answer within `DIALOG_TIMEOUT` (60 s) is let go, the status
says so, and the next ask opens a new one; a second ask while one is still within the timeout says which dialog is open
instead of silently doing nothing. The portal window belongs to another process and is not closed by the timeout: the user
answers or cancels it.

The window's size (`window.rs`, issue 37) is `Settings::window` (its size in points and whether it was maximized, never its place:
Wayland tells an app none, and the window starts centred): `BimApp::watch_window` notes it once a frame, keeps it once it has held
still for half a second, and writes nothing for a window left as it started; `main` starts the window at the size the file holds
(`settings::window_in`). A window too big for its screen (the default 1440 x 900 on a laptop's, or a kept size after the screen
changed) is made smaller, once, in the first frame that knows the screen (`fitted`: 96% by 90% of it, never below the least a
window can be), and centred when it has taken the size.

The control port (`control.rs`, issue 41) is how an agent works on the project the window has open: `bimcraft --control PORT` binds
only 127.0.0.1, makes a token of 128 random bits and writes both to `bridge.json` beside the favorites (for the user alone; the
window takes it away when it closes), and `bimcraft-cli mcp --connect` runs its tools on the window's session. The protocol is
`bimcraft_core::bridge`. Generic `execute` and `script` cannot replace the project (`bridge::REFUSED`: `new`, `open`, `recover`,
`highrise`, by any name, and a script is read through before it runs), but the narrow `lifecycle` request behind the MCP tools
`save`, `new` and `open` can: it works on a file, and `new` and `open` first save the current project to its own file when it has
unsaved changes (one that has never been saved needs `discard_current: true`). A connection thread reads a line (at most 16 MB), checks the token, and hands the request to the
window through a channel; `BimApp::answer_agents` runs it in the frame as `BimApp::run` runs a button's command (`made_in`, then
`Session::execute`) and sends the reply back, up to sixteen a frame, and not while a file is being read or an update installed. A
request wakes the window (`Context::request_repaint`, from the context the first frame left in a `OnceLock`). Eight connections at
most; ten seconds, in all, to say the first line whole (a byte now and then does not count), and what is not a request, a web page's
HTTP say, is answered with an error and closed. A test (`tests/control.rs`) plays the agent on a real connection while the harness runs frames.

MCP server and the MCP script tools: the two MCP script tools (`plugin_script_list` and `plugin_script_run`, [plugins](plugins.md#mcp-script-tools)) go over the bridge as `{"op": "plugin_script_list", "plugin"?, "panel"?}` and `{"op": "plugin_script_run", "plugin", "row", "panel"?, "action"?, "values"?}`. The catalog runs on the window's session in the frame, in a read-only transaction, and answers at once. A run is checked against the fresh catalog, and its batches then go to a worker thread one at a time (`PanelJob::start_mcp_script_job`, the same worker as a panel's call): the status bar shows the running script's `@progress` stage and counts, its batch number and Cancel (`Progress::cancel`), and the one bridge reply is sent when the last batch ends, a batch fails, or Cancel stops the batches after the one running. The connection thread waits for that reply without the ten-minute `ANSWER` limit while the connection is open (the per-batch 30-minute hang guard still applies), and a peer that has closed is seen and sets the job's abandoned flag so the remaining batches stop. While a plugin job runs, `answer_agents` runs `execute` and `script` requests through `Session::reading` (reads answer; a change is refused, naming the running script) and refuses `lifecycle` requests, and `BimApp::exec` likewise lets the interface only read, so accepting the next batch into the project (`Session::accept_background`) cannot overwrite a concurrent edit; a second `plugin_script_run` is refused as busy.

A connected agent can read the current desktop context with the MCP tool `desktop_context` (no arguments), or the authenticated
bridge request `{"token": T, "op": "context"}`. The window answers on its UI thread with `project` (the project name), `selection`
(an array of `{id, guid, category}` for selected elements still present), and `active_view` (`{kind, name, id, guid}`). View kinds are
`plan`, `ceiling`, `3d`, `section`, `elevation`, `sheet` and `schedule`; a default view or built-in schedule with no model element has
null `id` and `guid`. A plan's ID identifies its actual level or plan view, including a dependent view, rather than its parent.
Selection belongs to the project and can remain selected while navigating to another view. Clearing or deleting it returns `[]`.
Home reports `selection: []` and `active_view: null`; a view removed before the next frame's cleanup also reports null.
During replacement of the project between frames, context returns an error asking the agent to retry after the window catches up,
rather than resolving old selected IDs against the new model. New/Open through the window clear the old context. A snapshot is
current when answered: agents should request it again after the user selects or navigates. It does not change selection, navigate,
edit the model, add an undo step, or access files, and is available through both window and connection read-only settings.
This is desktop state, not a model command or a field saved in the project file: headless MCP returns an explicit error explaining
`--connect`. Without a listening window the existing connection error applies; an older window without this bridge operation
reports unknown op. The active view is within the connected window, independent of which operating-system window has focus.

A connected agent can also move what the window shows, so who watches it work sees where: the MCP tool `desktop_show`, the bridge
request `{"token": T, "op": "show", ...}` (`bridge::Show`, done by `agent_show.rs`), each part only if it is said. `view` opens a view
by name (a sheet by its number), id or GUID, with `ceiling: true` its ceiling plan. `ids` selects elements and goes to them: in the
view named or on screen, or, where the one on screen draws none of them, in the plan of their level, else in the 3D view;
`select: false` goes there and leaves the selection, `ids: []` clears it. `extent` goes to two corners in the view's own axes instead (a
plan's x and y, a section's distance along its line and height, a sheet's paper; three numbers in a 3D view), `fit: true` to all of
the view, `margin` leaves mm round it. The reply is the context after it. The view is the user's, so it moves only with File > Settings >
Agents > Let agents move my view ticked (off by default, kept as `agents.show`), and not at Home, in a family, in a sketch, with a tool
in hand or while a pointer button is down. A request is worked out whole before any of it is done: one refused moves nothing. It
changes no model and no undo history, so who may only read may ask it too: where the project keeps a 3D view's camera, the
one an agent left (`Orbit::lent`) is on screen only, and is written back once the user's hand moves on from it. The Rune window
does not do it yet and answers as a headless session does.

File > Settings > Agents opens the same port without `--control`: Let agents work on this project, and its Port (0 for any free one),
both kept in `settings.json` (`agents`), so the window opens it again at its next start once `--control` has had its say
(`listen_as_kept`), with the same bridge file and the same rules. Unticked, the port is closed: a `Control` dropped stops listening
(its accept thread is woken by a connection of its own and lets the port go) and hangs up on its agents, so it can be opened again.
Allow agents to edit this project (on by default, kept too) is `bridge::Access`: off, `answer_agents` runs each request read-only
(`Session::reading`), so an edit, an undo or a redo, a script holding one, `new`, `open`, or a save over the project's own file
comes back as an error that names the box, while a save to a new file and what reads (inspect, schedules, render, exports to new
files, the sheets to PDF) still answers; the
user's own commands are never read-only. An agent may ask to only read as well (`"read_only": true` in a request, which
`mcp --connect --read-only` sends). The view control bar ends with the port's state, in both profiles (`agents_indicator`): Agents:
off, Agents: port N, or Agents: N connected (a connection counts once it has said a request with the token), with read-only when edits
are off; a click opens Settings at Agents.
A script request may ask for a dry run (`"dry_run": true`, `Session::script_dry_run`): the window runs it all or nothing, takes it
back and replies with what it would make, change and remove and the warnings the model would have, so the user's project and
undo history are as they were. It only reads, so it answers where agents may only read too, and a line that names a file or
would save, undo, redo or replace the project is refused, as is a `favorite` other than `list`: saving or deleting one writes the
user's favorites file, outside the project, even with no `path` given.
Manage > Macros > Run Script (`script.rs`) is the same for the user: a script typed or pasted in a dialog, one command a line as
the command line and agents write them. `Session::script_plan` cuts it at its file commands — `save`, `open` and `new` are
barriers — and `Session::script_run_plan` tries or runs the parts. Try checks the paths and runs each part up to the first
`open`/`new` as a cumulative dry run, and changes nothing: the project, its history and its files stay as they were. It says
what the parts would make and where it would save, open or create a file, and says plainly that the lines after an `open`/`new`
run on the opened project and are not tried here. Run does it in parts: each part is dry-run and then run as one undo step,
`Script` (`Session::script_atomic`), so a part before a file command is fixed when the file is written. `save` writes the
project (or an export) and starts a new part; `open` and `new` save the changed current project to its own file first
(a project that has never been saved is refused unless `discard_current`), then replace it and clear the undo history, and a
line's `@name`/`$last` never crosses a barrier. The status box says how many lines and parts ran and which files were saved,
opened or created. A script from outside the window (MCP) has no file commands: `script_dry_run` and `script_atomic` still
refuse them.

The interface's language is `lang::Lang`: a project's language, or Simplified Chinese (issue 38), which only the window speaks
(a drawing's lettering, `font.rs`, is drawn in code and has no hanzi, so a project is never in Chinese and `Lang::project()` gives
it English). Its words, including the schedule headings shown in the window, are in `translations/ui/*.po`;
missing or unfinished translations show English. Project text has separate catalogs; see [translations](translations.md).
Ukrainian is both a project's language and the interface's: the catalogs are `translations/project/uk.po` and
`translations/ui/uk.po`, and IBM Plex Sans and the stroke lettering both have its letters.
egui's own fonts have no hanzi, so the window in Chinese needs a font the system has: `lang::use_chinese_font` puts one behind egui's
(`lang/font.rs` tries each system's known places, then the Linux font folders, taking Noto Sans CJK's Simplified face) the first frame the
language is Chinese. Where there is none, `set_lang` leaves the language as it was and the status says why, and a settings file that says
Chinese on such a machine starts the window in English. The app holds the finder (`font_finder`) so a test can say there is none.

What a view hides or reveals for now (Temporary Hide/Isolate, Reveal Hidden Elements; `footer.rs`) is the window's, per `Sheet`, never the
project's: the plan, the section and the 3D view draw `BimApp::view_model`, a copy of the model whose view graphics went through the `graphics`
command on a scratch `Session`, made once for each model, 3D view and setting. A tool that needs the view's real model (select all, commands)
still reads `session.model`. What may be hidden, for the moment or for good (Hide in View, Override Graphics by element), is what
`graphics::draws_in` says the view draws, a camera view's mark on a plan and a 3D view's own section box among it, and its category is
`graphics::category_in`'s (`camera`, Cameras; `sectionbox`, Section Boxes). The Door and Window tools preview with `opening_of`, which the `door` and `window` commands insert too, so a
sketch is the element the click makes (`render::sketch`). When placing a door in plan, Space turns it left/right (a swing door's hinge jamb) and moving the pointer across the wall centre
swaps the side it opens to; a window's face follows the pointer's side, and Space turns it over, then left/right with it.
A click takes the pending flips and the next one starts as placed (`BimApp::place_space`). With doors or windows selected, Space
turns every one it can through all it can turn: a swing door through the four Opens pictures in Inspector order, a window its face
first. Walls in the selection turn as Space always did, and each press is one `flip` and one Undo step.

A door, a window or a component selected alone with Modify shows its flip arrows on the plan (`flips.rs`): `Model::flip_arrows`
says where each stands and which way it points, and which ways there are is its family's
([families](families.md#flip-arrows)). A click runs one `flip`; a drag begun on one does nothing. They keep their size on the
screen, move apart where they would run together zoomed out, and are drawn over the kept picture, so selecting redraws no plan;
nothing prints them. A pinned element shows none, nor do several selected, an element the view doesn't draw, or an elevation or
the 3D view. A component keeps Space for its quarter turn and turns over about its insertion point. With nothing in the
selection to flip, Space gives what is taken up again a quarter turn, as Revit's does (`BimApp::space_turn`, issue 470): while the
selection is dragged it turns as it goes, about the one component's or column's own point or else the point it was taken by
(`Canvas::moving_from`), and the drag goes on with it turned; not dragged, one component or column selected turns where it stands.
Each press is one `rotate`. A plan symbol's circuit label (`Label Position`, IEC 60617's symbol set) steps round right, above, left,
below on Ctrl+Space (Cmd+Space on macOS) in Modify, for every selected component whose family has that instance parameter, whatever
else is selected; Space does the same only where it would do nothing else, so with no flip and no quarter turn to give (several
components selected, not dragged): one symbol alone still turns (`BimApp::label_cycle`). Each press is one Undo step for the whole
selection, `Label Position`; the next value counts on from the component's own, else the family's, a value out of the four taken round.
A selected door or window shows two temporary dimensions from its middle
to the faces of the walls meeting its wall either side of it, or to its wall's ends where none does (`Model::opening_span`), as Revit's
measure to wall faces; typing one counts from that face. Placed or dragged alone within `SNAP` px of the middle between those faces, a
door or window lands on it (`Model::centred`): the click sends that `offset`, the drag slides by what reaches it.
A selected column or component, and the Column and Component tools' sketches, show up to four: how far it stands from the nearest wall centre
line or grid east, north, west and south (`Model::clearances`, which finds them in the core; `standing_dimensions` draws them); a typed one runs
`move` by the difference along that way.
A selected straight wall shows, besides its length, the clear distance to the nearest parallel wall on each side, square to it from
its middle (`Model::wall_placings`; `canvas/witness.rs` draws them an eighth of its length along it): from its near face to the other's, or to the nearest
grid's line where a side has no wall. A typed length moves the wall by the difference, the walls
joined to it stretching (`move`); what it is measured to stays. While the wall is selected both go on measuring to what they opened on,
though a grid or a wall comes nearer, as long as that is still on its side of the wall (`Model::on_its_side`); selected again, the wall's
open to the nearest. They keep their place on the plan as it is zoomed, and go while the wall itself is dragged.

Each end has a grip, a ring by the dimension on the line it measures to. A click takes it on through its wall's lines in the order they
stand: the near face, the layers' boundaries, the core's faces, the centre line, the far face and round again, lines that lie together once
(`Model::placing_references`); from anything but a wall it goes to the wall that side opens to. With a dimension on either side, the wall's
own two stop at its centre line, so they never pass each other. Tab with the pointer on a grip marks and names the next line (Wall Face,
Core Face, Layer Face, Wall Centreline) without changing the dimension, and a click takes it; the pointer gone, or Esc, forgets it
(`witness_tab`). The grip a click sends on to its line stays the pointer's while that rests where it was, so clicks and Tabs go on.

A drag takes the wall's own end to another of its lines, and the far end to a parallel line of anything on the plan that has one: a wall, a
grid, a door, a window, a column, a detail line, a component by its family's references. The ring follows the pointer, the walls and grids
it may go to are faintly marked (`Model::placing_marks`), and what is near the pointer catches it, marked and named (Grid A) before it is
let go; let go in the open it stays where it was. Over a wall it takes the line Prefer names, as the Dimension tool does. A wall or a grid within reach is taken before what stands against it
(`Model::placings_under`). Tab meanwhile goes on through the lines under the pointer in their order, and Esc drops the drag. Nothing else
under the pointer lights. Two references picked so may lie on each other: that dimension reads 0, and a length typed there takes the wall
off, away from the side the dimension is on.

A pick is the window's (`Canvas::witnesses`), never the project's, and lasts while the wall is selected. What each kind of end was last put
on (`placing::Habit`) is where the next wall's dimensions open, in any project, and the settings file keeps it (`witness_lines`): the wall's
own end and the wall measured to, each side of the plan by itself (`Model::keep_placing`), the walls that close its length, each end on each
side by itself (`Model::keep_closing`), and those that meet it between. A boundary of layers isn't kept, as the next wall may have none.
"Measure a selected wall from its location line" (Settings, Interface; `Habit::location_lines`) opens the two across the wall from its
location line to the other wall's instead, whichever line of it that is, or to a grid as before; the grips go on from there, and what is
picked then is that wall's alone. Its length, and walls that overlap, are measured as they were.

The wall's length is shown as the rooms along it have it (`Model::wall_chains`): on each side, between the faces of the walls that close it
there, broken at both faces of every wall that meets it on that side; one line where both sides say the same, the inside alone for an outer
wall, the wall's own end where nothing closes it. Doors and windows don't break it. The walls that close it have grips as the others do. A
wall that meets it between has one for both its references, no farther than its centre line, seen with the pointer by it. Past a broken
length its whole is drawn. Every number is at the middle of what it says, a wall's thickness farther out, whatever else is drawn there: a
temporary dimension keeps clear of nothing, so it neither moves nor goes as the plan is zoomed or the pointer moves, but for one too short
on the screen to be read. Made permanent, it stands clear of the walls. A number's buttons show with the pointer on it.

The Text tool's Leader (Options Bar) makes the first click the point the note's leader reaches and the next the note's top left corner,
in a plan, a section or on a sheet (`write_note`); Esc between them forgets the first. Leader Type, beside it, is how that leader runs:
Straight, Two Segment (a shoulder level with the note, its lettering's height long, then to the point) or Curved, an arc bowing from
that shoulder's corner (`LeaderKind`, the note's `leader_kind`). The same row appears while a note with a leader is rewritten, so a
placed note's leader changes its shape there, all its leaders alike.

A selected note shows two points on each of its leaders, whichever type that is: one at its tip and one at its elbow, in the
middle of a straight or curved one. A drag of the tip moves it alone; a drag of the elbow bends the leader there (`notes::Handle`). An elbow
dropped back on the line between a straight leader's ends straightens it. The text dragged on its own leaves both points where they are.

Choose **Add Leader** and click another target in the same view. Esc cancels placement. **Remove Leader** lists targets in
placement order with their coordinates. Adding, removing and dragging each take one Undo.

Align (AL) highlights the exact edge or axis under the cursor before either pick, leaving the selected reference as an
extended dashed line. It searches the candidates under the pointer for a usable line rather than letting annotation mask
one. `align::lines` in the core supplies wall faces and ends, opening jambs, grids, column faces and axes, structural and
MEP runs, components, slab and roof boundaries, stairs, ramps, railings and detail geometry. Straight segments of a
polyline or sketch are usable; curved edges are not replaced with straight chords. The `align` command turns the target
by the smaller angle about the picked line's midpoint and translates it onto the reference, as one undo step through the
usual transform and validation path. Hosted doors/windows can slide along their wall, and hosted railings follow their
stair or ramp. A refusal keeps the reference selected. On the second pick a floor's or region's model pattern remains
alignable when its line is closer than the boundary; picking the boundary aligns the element instead.

While a sketch is active, Align takes its reference from either model geometry or another sketch line, with a coincident
draft line taking priority over the saved boundary. Its second pick edits a sketch line. The same exact segment highlights
on hover before either pick, including straight segments of polylines. `align::sketch_lines` applies the rigid alignment to
the draft curve, keeps its id, GUID and style, and moves joined endpoints so a closed boundary stays connected. A sketch
reference stays fixed. Changes use the sketch's Ctrl+Z history and reach the model only through Finish Edit Mode; Cancel
leaves the model as it was. Invalid geometry leaves the draft and reference intact, and undo or Escape drops stale picks.

A sketch line picked alone in Modify has a small palette over a plan at its middle (`BimApp::edge_palette`, both profiles): Add
Vertex (which no panel offers while sketching), Split Element, Offset and Trim/Extend to Corner, each starting its tool. Edit Profile
and a sketch in the 3D view have none: the ribbon has the same tools. To find Edit Profile in the interface, select one straight,
upright wall (a curtain wall may be attached), open the Modify tab and its Modify | Walls contextual tab: the Mode panel has Edit
Profile and, once the wall is shaped, Reset Profile. The command catalog names the same menu (`edit_profile`, menu `Modify | Walls`);
`schema {category: "wall"}` and `capabilities {topic: "profile"}` describe it for agents. The sketch's contextual ribbon includes Align, Trim/Extend to Corner, Trim/Extend Single/Multiple Elements, Split and
Offset. Trim highlights sketch candidates and keeps its first pick lit; its prompt says which line to pick and to click
the part to keep. A failed trim leaves that first pick available for another target; a successful edit clears the error.
Multiple Trim keeps the boundary across successive target edits while that indexed line is unchanged, and drops it if
another edit removes, renumbers or changes it. Escape clears the first pick; Ctrl+Z takes back each trim as one draft step.

The same panel has Move, Copy, Rotate, Mirror - Pick Axis and Mirror - Draw Axis (`sketch/transform.rs`), greyed until lines are
picked (a click, a box or a Tab chain); typed (MV, CO, RO, MM, DM) with nothing picked they say so. They are the element tools
(`Tool::Move` and the rest), with the same clicks, previews, Options Bar (Constrain, Multiple, Rotate's Angle and Place Centre,
Copy) and an angle or a distance typed over the view; while a sketch is open `shift_selection`, `turn` and `reflect` take its
picked lines instead of the selection, through `Curve::map`, so an arc, a circle or a spline moves, turns and mirrors as a
curve. A moved line keeps its id; a copy is new, and the copies are picked after. Mirror - Pick Axis takes a straight sketch line,
or a wall's, a grid's or a line's axis. Rotate turns about the middle of what is picked until Space or Place Centre moves it.
Escape steps back a point (Move's base, Rotate's start) before it puts the tool down. Each finished operation is one step of the
sketch's Ctrl+Z, the model untouched until Finish Edit Mode, and a line Pick Walls placed loses its wall once moved off its face.
In the 3D view they take their points on the sketch's plane (`sketch3d.rs`, snapped as its other tools are), not the element
tools' points on the model (`edits_3d` is off while sketching), with their marks and the picked lines' shadow drawn there.

A point picked in a plan lands where `snap::snap` says, the core's so every front end agrees: on the end, middle or centre of
what's drawn (`Scene::of`; a column, structural column or footing gives its centre, the ends of its outline's corners and the middles of its edges from `Model::column_outline`, a round one's four quadrants), a round detail line's quadrants (`rounds`: a circle's, an ellipse's or an arc's points along its axes),
where two straight lines (walls, grids; not arcs) or a detail line's chords cross (never a line's chords with each other), where a
line from the last point touches a circle or an arc (`tangents`), else a scan's point where the cut plane cuts it
([point clouds](point-clouds.md)), the foot of the perpendicular from the last point
to one, a guide through that point at
a multiple of `Snaps::angle` from east or from the line before it (where the guide crosses a wall or grid it lands there, and a
grid point lying on it beats a rounded length), a wall's own line (its exterior face, its centre line or its interior face, whichever the pointer is nearest: `Model::reference_lines`, the same three a dimension measures to), the nearest point of a detail line, the ends of a door's or a window's two jambs (the lines its dimensions measure to, each across its wall) with the middle of the opening a point of its own, else the nearest 10 mm. That step gets finer as the view zooms in (5, 2, then 1 mm, the coarsest no wider than a quarter of the snap's reach, `snap::step`), as Revit's snap increments do, so the pointer never jumps across an invisible 10 mm grid on a close view (issue 915); with Snaps Off (SO) the next point lands exactly where it is picked (`Snaps::off`, `Snaps::round`).
The walls the cursor reaches add their outlines as the plan draws them (`outlines`: the corners and the
faces as lines), and a stair its corners, riser ends and landing edges (`stairs::reference_edges`); while the Stair
tool drafts one, `Snaps::stair_corners` keeps a stair to its location line's corners (`stairs::line_corners`). In a section or an
elevation, `snap` gives the corners and edges of a stair's steps as the view sees them, which its spot elevations and notes take.
Annotation adds its anchors (`Kind::Anchor`, switched by `Snaps::annotation`): a note's insertion point and leader, a tag's head
and, with a leader, its host's anchor, a dimension's line and stations, a spot elevation, section and elevation marks, detail
groups and repeating details. A camera's mark is not a symbol to snap to: its body, lens and name all land on its eye, its target
is an endpoint, and its sight line gives no nearest point. A mark the plan on screen hides (Cameras, or the camera, hidden in its
Visibility/Graphics or for the moment) lends nothing: `BimApp::snap` hands `render::camera_at` the plan's key, not its level, so a
plan view of the level answers with its own graphics. Rotate's Place Centre runs its preview through `found` and
`show_snap`, so its cross and marker stand on the point a click takes; so do the angle's start and end (with the angle guides
running from the centre), and the angle is the exact one between the snapped points. Digits typed over the view while Rotate
(or Rotate Project North) waits for its angle are the angle (`BimApp::typed_angle`, a leading minus turns clockwise), shown
on the ghost as "45° (Enter)", and Enter turns by it.
Scale (RE, `scale.rs`) is `Tool::Scale(Step)`: `Choose` while its popup asks how (`BimApp::scaling` keeps the choice, the
percentage and the length from one use to the next), `Base(factor)` waiting for the point that stays, `First` and `Second(a)` for
the two points (snapped through `found`, Shift squaring the second, a line and its length following the cursor), and
`Length(a, b)` while the popup at the second click asks the length they come to. It starts only in a plan, a ceiling plan, a
section or an elevation and with something selected it takes (`bimcraft_core::scale::scalable`, and in a plan or a ceiling plan
`scale::in_plan`'s model elements too: `BimApp::scale_takes`; `BimApp::scale_refused` says why not), and runs the core's
`scale_elements` in the view's own terms, so a section's detail lines scale by its along and up; a section sends only its
annotation, since its points aren't a plan's. In a plan the model elements are laid out bigger or smaller at their heights:
walls, runs, grids and sketched elements scaled, families, columns, doors and windows (with their walls) going where their
points go at their own size, stairs and ramps moved whole, section and elevation lines scaled as grids, so Scale makes a whole floor plan bigger.
The plan's preview draws what it scales grown about the point (`ghost_of` with the factor, the percentage's at the cursor, the
length's as typed). What the core leaves out goes in the status bar, each with why. The 3D view and sheets show nothing it
takes, so it says so there.

In a floor or ceiling plan, a straight wall or detail line, a door, a window, a column, a component or a ruler can take
its next point from a **local origin**, as Vertex BD's Set Local Origin does. Press **O** over a point (the usual snaps
find it), or choose **Snap From** in the right-click menu and click it: the point becomes the origin, marked with a cross
in a ring, and nothing is placed. Its table opens at once (`canvas::OriginTable`), the keys in X, as a panel of its own:
first at the drawing area's top right, clear of the preview, then wherever it is dragged by its title. It holds X, Y and
Z (only the axes in the view's plane take a value: Z is greyed in a plan), a length and an angle in
degrees counter-clockwise from east. X and Y place the point by coordinates from the origin; a length (with its angle, 0
by default) places it by polar coordinates. Typing either polar field disables X and Y. With only an angle, the pointer
moves the point along the bearing and a click places it there; typing a length fixes the point and Enter places it.
A tick on an axis keeps the point on the ticked axes alone: the other fields
grey out, and the pointer, clicked, moves along them only. A number alone is in the project's units, one with a unit
suffix in that. Tab steps the fields, Enter places the point, Escape lets the origin go and keeps any points already
placed; a click with nothing typed or ticked places where it is as always. The status bar shows the cursor's dx, dy from
the origin, or from the point picked last.

While a wall, a door, a window, a column or a component is being placed, the right-click menu's **Place by Start**,
**Place by Centre** and **Place by End** choose which point of it lands where it is clicked or typed (`canvas::Anchor`):
a door's or a window's jamb toward its wall's start, its middle, or the other jamb; a column's or a component's extent along
its own axis, or its insertion point; a wall's exterior finish face, centre line or interior finish face (its Location Line).
Another tool starts from the centre again. With a local origin set, a door's or a window's preview stands where the
origin's table puts it (redrawn as its numbers change), and its temporary dimension runs from the origin to the point the
menu chose, along its wall, rather than from the wall's ends. Placing a door or a window, the table opens with the keys in
Length, and the dimension's number is a field: what is typed overwrites it, and the opening's chosen point goes that far
from the origin along the straight wall the pointer was last on, toward the side the pointer was; Enter places it. Columns and components preview at the table's point as
well, with a temporary dimension from the origin to the chosen start, centre or end. Once a straight wall's start is
picked, its outline follows the table's target at the selected wall type's thickness and location line. The origin's
table has the same choice as three buttons along its top, a bar with its start, middle or end marked. Beside them, **Align to Wall** turns
the table's X along the wall at the origin (from its start to its end) and Y square to it, on its left, for a slanted
wall: X, Y, the ticks and the angle are the turned axes', and the origin's cross turns with them. For one wall, pressing
again restores east; where walls meet in different directions, the button opens a menu with each wall's ID and angle,
and an **East** option to reset the axes.

Revit's Quadrants (SQ) and Tangents (ST) are snaps of their own, in Manage > Snaps with the rest. The desktop's `BimApp::snap` gives
it the reach in px (`SNAP`, `PICK`) and the snaps in force (Manage > Snaps, kept while the window is open, or for one point
a shortcut's override: `snap_once`, `Snaps::only`, `Snaps::none`); `found` and
`show_snap` draw what a pick would land on (a line's or a wall's length is typed at the cursor; `Tab` arms the length and
then its angle, both degrees counter-clockwise from east (`line_angle_field`), and the typed numbers draw the preview; a
typed angle stands as typed until the pointer is swept, then mirrors into the quadrant the pointer is in (60, -60, 120
and -120 for 60), so a line is flipped without retyping it; while a length or angle is in hand, `Ctrl+A` selects that
field for overwrite, its whole number replaced by the next digit or emptied by Backspace or Delete; Enter or a click places
the point they show. Backspace goes, in this order, to a whole-selected field, a digit typed, a chain's last point and a dimension's last reference; with none of them it deletes the selection as Delete does, since a Mac's keyboard has no Delete key (`backspace_deletes_the_selection_as_delete_does_for_a_mac_keyboard`); an alignment
guide says what the point lines up by — "Horizontal", "Vertical", "Parallel" — or both at a crossing, "Intersection: Horizontal, Parallel"), and a point that moves with the cursor goes through them. A guide along an axis is anchored at a reference point of what's drawn; a
borrowed one is anchored at the point being drawn from and runs parallel or square to a straight run near it
(`AlignmentAxis::Inferred`, `AlignmentGuideService::inferred`), so a line drawn beside a slanted wall comes out
parallel to it. Where a guide comes from is the drawing's own context, not the whole model: the points of the chain
being drawn, the wall face or line the chain started on, the structural grids near the cursor
(`Snaps::guides_from_grids`), and the references a hand has marked. A reference is marked by resting the pointer on a
point or an edge until the ring closes — 150 ms of dead zone, then 300 ms of fill (`guide_refs::{DEAD, FILL}`) — or by
`Q` at once, before the first point as much as after it; `Q` again, `Esc`, finishing the command or changing tool or
view clears them, and a view keeps three (`CAP`). A wall is three references — its exterior face, its centre line and
its interior face, as `Model::reference_lines` gives them to dimensions — and a pick takes the one nearest the pointer,
which its tag names: `Exterior Face of Wall 100019`, not a bare `Nearest`. Before the first point `Tab` steps the pick
through the three from the line it has now (`Canvas::wall_face`); once the chain has a point, `Tab` steps the reading's
fields (length, then angle) and `Shift+Tab` steps the three, a number typed or not (`face_cycle`); for a tool that
draws no chain (Dimension, a curtain wall's parts, a section, the 3D view) `Shift+Tab` is `Tab`. The line held is drawn
in the canvas's hover ink before a click, so a face and a centre line are told apart before they are taken. A stair outside the rules takes `Tab` before both: the nearest stair that fits gives its
riser, tread and width.
With Modify (and in a sketch, a family document's plan or elevation, and the 3D view) `Tab` lights the tangent chain of the
line under the pointer: every line joined to it at a shared end, corners included, the whole rectangle or closed contour at once
(`bimcraft_core::chain::tangent_chain`, `Canvas::chain_candidates`). Where three or more lines meet, the chain takes the
straightest continuation and does not branch; a T junction or a crossing in the middle joins nothing. A chain keeps to its
own category, so a detail line never joins a wall or a grid, a reference line never joins a plane, and only what the view
draws is in it. The first `Tab` lights the chain, the next the line alone and the next line's chain, `Shift+Tab` steps back,
and the status bar says `Chain: 4 lines`, with the keys that step and take it. A door, a window or a group under a line is
a candidate too: when one is nearest, `Tab` steps to the next element beneath it as before and the hovered one closes the
cycle, so `Tab` reaches both the chain and what lies beneath it, and the old order of the elements underneath is kept. A chain cut at the cap (`CHAIN_MAX`, 512
lines) says so rather than looking whole. A click or Enter takes the whole chain (Ctrl adds, Shift removes); `Esc`, a click
or the pointer leaving it lets the light go, the selection untouched. Without `Tab` a click still takes one line. In a sketch's
Pick Walls, `Tab` lights the chain of walls joined end to end with the wall under the pointer, at any angle, as Revit's
"Chain of walls or lines" (`bimcraft_core::chain::wall_chain`, `Sketch::pick_chain`): it stops where three or more walls meet and goes
round once when they close. A click takes a line on every wall in it, joined at the corners, each on the side of the chain
the click was on (inside or outside a room); a second `Tab`, `Esc` or the pointer leaving it goes back to one wall. A marked wall is that same line: `Q` and a rest mark exactly what the tag names, and one
wall lends one edge pin — marking another of its faces moves the pin (`Marked::Moved`) rather than spending a second of
the three — while a point marked at a corner is a reference of its own. A marked edge lends its own line (a `Collinear`
guide, "On Line"), its direction parallel or square, and its middle; a marked point lends its X and Y and the directions
of the walls joined there, so a rotated corner gives its walls' directions and not the world's. A chain whose first point
the snap put on a wall draws with that line's direction and extension (`Canvas::start_edge`). A click on a chain's last point again ends it, as Escape does (walls and room separators) or Enter does (detail lines: a polyline is made); what was built stays and the next click starts another chain (`a_click_on_a_chain_s_last_point_ends_it_as_escape_does`). `Snaps::mark_on_hover` turns
the ring off;
`Q` stays. The rays are drawn only near the cursor: one enters at 8 px and leaves at 12 (`Canvas::alignments`), at most
two run at once (`find_alignments`), and each fades out 100 px past the point it locks, so a plan is never crossed by a
ray from an edge the hand has long left. Shift still squares the point against a collinear or grid ray, and the crossing
says `Angle` and `On Line`. Guides from the whole model — every wall in it, as Revit does — is
`Snaps::guides_from_whole_model`, off by default. Manage > Snaps picks how they are drawn (`GuideStyle`): Refined, the default, draws one-physical-pixel
solid plum hairlines in the canvas's own ink (`style::guide_ink`) — a quiet ray edge to edge, the stronger segment's last
100 px with the relation fading in from its source, a dot and ring on the source, a crosshair on a free cursor, a dot and a perpendicular
tick on one guide, a bullseye where two cross (even on a point an angle step also holds), a pill badge and the live length
beside the segment's middle; Classic keeps the dashed magenta, the blue squares and the tag at the cursor. Every label is
kept inside the view's edge, so a name over a point at the top is read a line lower. The badge takes the
corner round the glyph farthest from the guides through it, so a ray is never cut by the pill, and the live reading sits
outside the corner's dotted arc in a pill of its own, on the guide ink's paper. The live ruler's graduations and the angle arc are
finer in the refined look, and Measure's own ruler keeps its weight. Guides are drawn over the plan, never under it: the
retained plan is one mesh, so there is no seam to hide a guide pass behind, and a marked face and the dwell ring are
drawn again after the plan's own pass, so neither can be buried by a wall. A selected wall's ends are
grips (`grip_drag`): a drag runs `move` with `end`, Ctrl keeps the length; the angle beside each end runs `rotate` about it. A
wall joined at the end that moves keeps its joint, which slides along the wall it meets, so lengths change. At a corner where
a strip footing ends with it and another element also ends there, the footing's end goes with the wall's, as another wall's would.
A selected grid's ends are grips by the same code: a drag lengthens, shortens or leans the grid, and runs `move` with `end` (`start` or
`end`) on release, so the other end stays and `Model::check` refuses a grid with no length.

A click is made where the button was, not where the hand has got to. egui reads a click's position, and what lay under it, from the
pointer's last position in the frame, and counts two clicks in a frame as one, so a hand that moves on in the time between frames
(fast drawing) would click elsewhere, or once: `BimApp::pace` (run by `raw_input_hook`, with `show` asking for the frame that takes
the rest) cuts a window's events after a complete click — a press and its release with no movement past egui's click distance stay
in one frame, so a slow frame doesn't time the click past egui's click limit — or after the first button event of a drag or a
flick; tests hand events over through `deliver`. On slow frames `BimApp` stretches egui's `max_click_duration` to 2.5 frame
intervals (at most 5 s, back to egui's default on a fast render) so a press and release that do land in different frames still
count as a click. egui also takes a
press and release more than six points apart for no click (a drag, if a frame falls between), which a hand clicking on the move
makes, so for every tool but Modify that is a click where the button went down (`BimApp::clicked_at`, where the plan, sections and
sheets take their clicks), and what lay under it is read there (`under_at`), not where the hand has got to. In Modify a drag is its
move and its box, so only a press let go within `QUICK` (0.2 s) is a click wherever the hand went: the drag it began is not
finished (`Canvas::quick`, `BimApp::finish_drag`: grips, crop regions, a sheet's views, the plan's move and box) and the selection
that drag's start replaced comes back (`BimApp::grab`) for the click to pick from. A slower press is the drag it is. In the 3D view
a captured window or wall placement drag commits even when quick; another quick press is a click, and a camera the hand turned
meanwhile goes back (`Orbit::before`). There, as in Revit, Shift and the middle button orbit, round the point under the pointer,
and the middle button alone pans. With something selected the orbit turns about the middle of the selection's box instead, so
what is being worked on stays where it is in the picture (`Scene::orbit_pivot`, asked once as the drag begins and kept in
`Orbit::about`); a selection whose middle is out of the picture, off to a side or behind the eye, is passed over and the point
under the pointer serves, since turning about a point out of sight would swing the view away. Alt (Option on a Mac) and the primary button are the middle button, which a Mac's trackpad and
mouse don't have (`Orbit::navigate`, issue 459). The user's orbit key — Settings > Graphics, ⌘ on a Mac by default — and the primary
button turn the view, one key, for the same reason a trackpad can't make the middle button's Shift-and-middle gesture
(`OrbitModifier`).
Every view, 3D too, takes a trackpad through `scrolling.rs`: two fingers pan, a pinch or Ctrl and a scroll zooms, and a mouse's
wheel zooms; Shift and two fingers orbit a 3D view. On a Mac they use the same selected pivot as Shift and the middle button.
Releasing Shift stops the turn, and neither the rest of that gesture nor its momentum pans. Over a flat view (a plan, a section,
an elevation, a sheet, a drafting view, a family's plan and elevations) Alt with the primary button becomes the middle
button as the window's events come in (`scrolling::take`), so every tool there takes it as that one. Settings > Mouse and
Trackpad says whether two fingers pan or zoom (`TwoFingers`); a wheel zooms whatever it says. A scroll is fingers' only where
the system says so, never by the size of its step, which a free-spinning wheel's shares: macOS names what scrolled; Wayland
gives fingers in points and a wheel in notches (a compositor may give a free-spinning wheel's part notches as points); and X11 and
Windows give both as a wheel's, so there two fingers zoom and Settings says so. A Mac's wheel with a driver that smooths it comes
as a trackpad's, but in no gesture that began, and zooms. Some Linux desktops move the window by Alt and a drag, which the app then
never sees.
A primary drag alone never moves the camera: in Modify an uncaptured drag is a
selection box, as in a plan, adding to the selection with Ctrl held and taking from it with Shift (the family editor's views have no box, so there it still orbits, `Orbit::hand_orbits`); it takes levels by what of
them is drawn, the far edges of each plane and its head (`Orbit::select`, drawn by `canvas::box_shapes`), which picks what `Scene::in_box` finds: from the left what lies wholly
inside, from the right what it touches, by where the model is rather than what's in front, so what's behind is boxed too. What is drawn as lines (a component's model lines, a ground's contours)
is boxed by them, as the section box leaves them.
While a selection box is dragged, what letting it go there would change is lit in the hover colour, in every view that boxes: what
it adds to the selection, or with Shift what it takes away (in a sketch in a plan Shift adds, as Ctrl does), a group by its members
and, in a railing's Edit Hosts, the one host it picks (`canvas::box_lights`). Each view finds it with what the release calls
(`Drawing::in_box`, `Scene::in_box`, a family's `in_box`), so the preview and the selection can't differ, and asks again only when
the box, the camera or what is shown changed. It is lit once the button has been down longer than a click takes (`Canvas::holds`); in a
family's views and the adaptive modeller, as soon as the box is dragged past the few pixels a click may move, asked each frame.

A camera view picked alone in Modify shows the camera's two drag grips on its plan: a square at its eye and a circle at its
target, with the dashed line between them highlighted (`render::camera_part_at`, one of `render::CameraPart`'s `Eye`,
`Target` or `Line`). Dragging the eye square moves only the camera's eye in plan, keeping its height and the target, so the
camera turns toward the old target; dragging the target circle moves only the target, keeping the eye, its height and the
view's direction from the eye; dragging the line between them moves both points by the same vector in plan, keeping their
heights and relative placement. The nodes win within their reach (`CAMERA_NODE_REACH`, 8 px; the nearer node, the target on
a tie), then the inner part of the line within `CAMERA_LINE_REACH` (5 px), then the ordinary plan pick; only a camera
selected alone shows grips and drags this way, while the body, lens and name never start a move or a box (a click, double
click and right-click menu work as before, and a hidden or other-level camera has no zones). A node drag snaps as a point of
the plan does (`snap_without`, never to its own camera), with Shift squaring it off the fixed point, temporary alignment
guides and the snap marker; a line drag snaps its press and pointer like Modify's move, Shift squaring the offset. A
finished drag runs one `move`: `{"end": "eye"}` or `{"end": "target"}` for a node, no `end` for the line, so one Undo step
puts it back; Escape cancels the drag without a command, and the preview marker and grips are the window's overlay only,
never part of the plan's drawing or export.

On a sheet, a view, a schedule or a table under the pointer or selected keeps its own colours, with a border round its
frame (the core's `sheet::Frame`, which a sheet's `Drawing::frames` lists: a view's `sheet::corners`, so the crop, or all
the view draws where it has none, with its annotation margins; a table's own box): `BORDER` screen points wide at any zoom,
all of it outside the frame, in the hover colour under the pointer and the accent when selected, and a thin box round a
view's title. With the pointer on the title, which a drag moves alone, the title takes the border and the view the thin
line. Zoomed in until a lit frame's edges are off screen, the border runs along the inside of the pane. Notes, tags and
other annotation on the paper light as ink, as in a plan. The frames come from the framing the sheet's drawing makes
anyway, so no view is framed a second time, and the pointer moving, a drag's frame and Rotate's read the kept ones.

On a sheet, Rotate (RO) turns the selected viewports and sheet notes about the middle of the selection (a viewport's
`at`): the Options Bar's Angle and Enter, or two clicks, give the angle; Place Centre moves the centre; Space and
Shift+Space turn ±90° and keep the tool. Properties shows a viewport's Rotation as a number and as 0°, 90°, 180° and
270°.

A viewport's title settings belong to its viewport type (`viewport_types`, `ViewportType`; a project starts with
`Title and Scale`, and the `viewport_type` command lists, creates, changes, renames and deletes types as library entries of
`Kind::ViewportType`): a viewport's `type` picks one, the Type Selector moves the selection to another, and Edit Type… opens
Viewport Type Properties (Duplicate, Rename, OK, Apply, one Undo per dialog action), where a change reaches every viewport
of the type. Title Text is the type's one-line template, `{View Name}` by default, where `{View Name}`, `{View Scale}`,
`{Detail Level}`, `{Visual Style}`, `{Rotation}`, the view's own parameters (`Number`, `Type`, `Parent View`, `Detail
Number`…) and the project's parameters for its category are filled with the view's values (a `{…}` no parameter names stays
as written; hovering the field lists every parameter available to that viewport and its current value); Show Title
(`title_visible`) hides it, Show Scale (`title_scale_visible`) hides its automatic scale line (1 : n) under the rule
without hiding the name or the rule, Show Rule (`title_rule_visible`) hides the line under the name, Title Alignment
(`title_alignment`) puts the name and its automatic scale at the rule's left end, centre or right end (each aligned to that
edge or centre), Title Rule Extra (mm, 0 or more, 10 by default, `title_rule_extra`) is how much wider than the name the
rule is, and Title Margin (mm, 0 or more, 12 by default, `title_margin`) is the gap from the turned frame's left bound to
the title. The title's lettering formatting is the type's own `title_format`: font, size, bold, italic, underline, width
factor, letter spacing, colour, border, border offset and border pen, edited by the same controls Text Type Properties
shows for a text note (drawn from one shared `TextType` descriptor and `textformat::text_format_controls`); none, the
built-in single-stroke lettering. Editing the formatting changes the viewport type, so every viewport of it follows and no
project text type is created or shared; a legacy `title_type` naming a project text type is accepted by the legacy command
and copied from old files into `title_format` when the project is read, never stored on the type or viewport. The title's
position is the viewport instance's: Title Offset X/Y (`title_offset`, paper mm, `[0, 0]` by default) is its manual shift
of the title from the base place in both axes (+x right, +y up), shown in the selected viewport's Properties under
Viewport Title. Typing them there or dragging the title itself on the sheet in Modify changes only that viewport's
`title_offset`, so the viewport stays and the other viewports of its type keep their titles, one Undo. Every other title
setting, standard or annotation family, belongs to its viewport type and is edited only in Viewport Type Properties (Edit
Type) — the viewport's Properties has no other title controls, only Detail Number and Title Offset X/Y. Title Source (`title_source`, `standard`
by default) picks what draws the title: Standard
uses the controls above; Annotation Family hides those standard title controls and opens Title Family (`title_family`, an
annotation family of the project), Family Type, Family Offset X/Y and a field for each of the family's instance text
parameters. Each parameter is bound to a template of the view's title values (`{View Name}`, `{View Scale}`,
`{Detail Level}`, `{Visual Style}`, `{Rotation}`, `{Detail Number}`, `{Number}`, `{Type}`, `{Parent View}`, the view's own
parameters and the project's parameters for its category; a parameter named like Name or Title, Scale, Number or Type is
bound by default). The annotation family is drawn as the title at the title's base place plus its offset, horizontal on the
sheet, its labels reading the bound values (and `{View Name}`… directly); switching back to Standard keeps the family and
shows the standard title again. A viewport itself keeps its sheet, view, place (`at`), scale, angle, follow-scale flag,
detail number and title offset. Old projects' per-viewport styling `title_*` fields are moved into viewport types when the
file is opened while each viewport's `title_offset` stays its own (a type-level offset written by a brief earlier build is
given to its viewports on read); the old flat `place`/`modify` title fields still work: they pick the type with those
settings or make one for the viewports edited, never changing another viewport's type, while `title_offset` edits only the
selected viewports' own positions. The core's `sheet::title_plan`/`title_bounds` (and
`TitleStyle::of(&model, vp)`, `sheet::title_text`, `sheet::title_parameters`) measure, fill and place the title for
drawing, automatic placement, off-sheet warnings, picking and dragging alike. A viewport with a `detail_number` keeps
its old number prefix while its template is still `{View Name}`; an explicit template uses `{Detail Number}` or `{Number}`.

In Modify the arrow keys nudge the selection, as Revit's do (`BimApp::nudge_keys`, issue 529): right, left, up or down on screen in a
plan or a ceiling plan however it is turned, along its line or up in a section or an elevation (`move` with its `view`). A step is
`NUDGE_PX` pixels at the view's zoom rounded down to 1, 2 or 5 times a power of ten, at least a millimetre (`nudge_step`); Shift
makes it ten. Each press is one `move` and one Undo step, under Move's rules. A field with the keyboard, a dialog or another tool
keeps the arrows.
A 3D mouse (a 3Dconnexion SpaceMouse, SpaceNavigator, SpacePilot) moves the active 3D view as 3DxWare's object mode moves a
model (`spacemouse.rs`): the cap pans, pulling it toward you zooms in, twisting it turns the view about the vertical and tilting
it raises or lowers the eye, about the middle of the picture, while the window has focus. Like the hand it moves only the active
view, and only a 3D one: plans, sections and sheets it leaves alone, and a 3D view drawn beside the active one too. A camera
view's position is written back once the cap rests, and wheel turns 3DxWare may make of the cap are ignored while it moves. The
desktop app starts its reader (`BimApp::space_mouse`, on Windows and Linux). On Windows it reads the device's HID reports itself
(with 3DxWare running too, while its profile for BIMCraft passes the axes on as `HIDMultiAxis_*`), the axes found in its report
descriptor (`spacemouse/descriptor.rs`). On Linux it reads spacenavd, the open-source driver FreeCAD and Blender use
(`spacemouse/spnav.rs`): the daemon's Unix socket (`$SPNAV_SOCKET`, else `$XDG_RUNTIME_DIR/spnav.sock`, else
`/var/run/spnav.sock`, as libspnav looks), in its protocol 0, each event eight 32-bit integers. spacenavd gives every device's
axes in one frame (X right, Y up, Z away from the user, ±500 at full deflection), and its settings (`/etc/spnavrc`, spnavcfg:
sensitivity, dead zone, inverted or swapped axes) apply to BIMCraft as to every other client; the reader only moves them to
its own frame. A cap held still sends nothing there, so a reading holds until the next event, and a return to rest comes as
zeros. Buttons are left to the daemon. Without a daemon the reader looks again every two seconds and the cap does nothing;
when the daemon goes, the cap is at rest. With `BIMCRAFT_SPACEMOUSE_LOG=<file>` the reader logs what it found and every report
or event.

A window selected alone in Modify has a contrasting perimeter and its mark above the head in 3D.
Dragging its body slides it along and up its straight host wall. Shift holds the sill at its starting height,
including when pressed during a drag or recorded on mouse-up. The preview shows the sill and lock state.
Release the button before releasing Shift to place at that height. Escape cancels and keeps the selection.
The selected straight wall's dotted location line is also a drag target on its base plane when its base is unattached.
On a free wall Shift constrains the move perpendicular to its axis; an end joined to another wall defaults to
perpendicular movement and Shift releases that constraint. End/height grips, section-box grips, sketch tools,
dimensions and the visible work-plane patch take precedence. The window keeps its host, type, mark and GUID;
moving the wall uses the core's Move command to carry its openings and maintain joins.

Both gestures (`orbit/placement.rs`) preview the existing `modify` or `move` command against a snapshot and
commit once through `BimApp::run`. An invalid placement, lost focus, changed selection or intervening model edit
drops the pending gesture. A valid release adds one Undo step. Curved-host window dragging, rehosting, multiple
selection dragging, drag-time numeric entry and snapping are outside this interaction.
Fly mode (FY, or the wing on the 3D view's control bar; `fly.rs`) flies the active 3D view as a game's camera: W and S forward and
back where it looks, A and D to the side, Q up and E down, the mouse turning it about the eye (`Camera::flown` in the core), the wheel
setting the speed (it starts at what crosses the model in about eight seconds) and Shift flying four times as fast. A parallel view is
turned to perspective as it begins (`perspective`), since only a perspective view has an eye. While it flies the window holds the
pointer, hidden (locked where the system can, else confined to the window; the mouse's own motion, egui's `pointer.motion`, turns the
view), and a banner over the view says so. Clicks are dropped while it flies (`raw_input_hook`): X11 can't lock the pointer, and the
hidden one would click whatever it roamed over. The letters fly only with no Ctrl, Cmd or Alt held, so Ctrl+S saves and Alt+drag still
turns the view. Esc, FY or the wing again end it, and so do leaving the 3D view, opening a family, a dialog that takes the keys
(`keys_taken`) or the window losing focus (`BimApp::fly_frame`). A camera view writes where it flew to back to its camera once, as fly
mode ends however it ends, so a flight is one step to undo. It is the 3D view's only: elsewhere FY says so.
With the mouse still and no movement keys held, the camera stays exactly where it was. A stationary orbit drag
also leaves the camera unchanged. A zero turn skips the coordinate conversion in `Camera::orbit_about` so rounding
cannot move the target between frames.

A wall or column selected alone in Modify has handles in the 3D view (core `handles.rs`, drawn by `orbit::draw_handle`): a wall's two
ends at its base on its location line, which is drawn dashed along its base (`handles::location_line`), a column's place, and an arrow on the top and under the base of each, as a section box's faces have. A drag previews the element
and runs its command when it ends: an end or the place over its level's plane, snapped as a plan snaps; an arrow up or down, landing on
a level within a few pixels, changing the top offset or unconnected height and the base offset. A base dragged keeps the top where it
is. A top or base attached to a roof or a floor has no arrow, since it follows that. Attach Top/Base (`Tool::Attach`, `BimApp::attach_to`)
takes walls and columns, and picks its roof or floor in a plan or the 3D view; a column attached stands on or under what it's attached
to as a wall does (`walls::column_prisms`), and `Model::column_span` is what everything reads its heights from.

The Measure tool in the 3D view (`measure_point`, `Orbit::chain`) measures a chain of points of the model, corners, edges, the middle
of an edge or a point on a face, whatever the work plane: each segment's length at its middle, the total, and for one segment its run
along each axis (`dims3d::reading`). A click on the first point of three or more closes it, and if they lie in one plane its area
reads too (`dims3d::chain_reading`); Enter ends a chain, Esc clears it. Trim/Extend works in the 3D view as in a plan (`BimApp::trim_click`).

Startup (`apps/bimcraft/src/startup.rs`). A release build on Windows has no console, so a start that fails must say itself: `bimcraft.log`
and `graphics.json` sit beside the favorites (`startup::Files::beside`). `startup::begin` runs once the arguments are read (never for
`--version` or `--help`, which return before it), writes the log's first line and the panic hook, and picks the graphics for this start
(`Mark`: the choice, and whether the last start finished). A start is marked unfinished until its window has stayed up for `SURVIVE` (15 s)
or the app is closed the ordinary way (`startup::up`, `closed`); one that dies without a word, as a graphics driver can make it, leaves the
mark, and the next start takes the next choice on `LADDER` (wgpu's own, DirectX 12, Vulkan, OpenGL: Windows only), keeping the first that
survives. `graphics.json` keeps the backend's name (`{"backend": "DirectX 12", "starting": false}`), never its place on the ladder, so
reordering the ladder cannot change what a kept mark means; 0.8.0's marks (`"choice"`, a place on the old order) are read through that order. An error from `run_native` leaves the mark too, is logged, and on Windows shown in a message box (`startup::tell`: its words are
entries in the interface's PO catalogs). `WGPU_BACKEND` set by the user switches all of it off. A new way for the start to fail goes through `startup::note`, not `eprintln!` alone.

Frame pacing (`ui-egui/src/pacing.rs`). On Linux and macOS the system's vertical sync paces the window (wgpu's `AutoVsync`). On Windows it
held the window to a fraction of the screen's rate: measured with `bimcraft --bench` on the highrise (Radeon RX 590, 59 Hz, 2026-11-15), a
frame the window made in 2 to 4 ms came every 31 ms over Vulkan, every 33 to 47 ms over OpenGL and every 265 ms over DirectX 12, whatever the
frame latency or the timer's resolution, and every 1.3 to 3.6 ms without vsync. So on Windows (`pacing::system_policy`) the window starts
with `AutoNoVsync`, switches to Mailbox once its card is known to be DirectX 12 (`present_for`: it never tears; over Vulkan and OpenGL
`AutoNoVsync` is Immediate, which may tear), and `BimApp::frames` sleeps at the start of each frame (`logic`, its first pass only: egui's
sizing pass comes at once) so that frames come no closer than the monitor's refresh (`Pacer`, the rate asked of winit once a second,
60 Hz where it doesn't say). eframe counts that wait in the frame's `cpu_usage`; the benchmark's `cpu_ms` leaves it out (`Pacer::slept`). Every step of the same benchmark then ran at 16.9 to 17.0 ms on every backend. `BIMCRAFT_VSYNC=1` keeps the
driver's vsync, to compare. The tests have no pacer (`frames: None`). The core's own times on Windows matched Linux's (`docs/performance.md`), so
a Windows-only slowness is to be looked for in presentation first: run the benchmark and compare the frames' interval with their `cpu_ms`.

No graphics card (software rendering). Where the machine has no graphics card, wgpu draws on a software adapter: Direct3D's WARP
("Microsoft Basic Render Driver") on Windows, llvmpipe or lavapipe on Linux. Measured on a two-core Windows 11 VM with only a QXL display
(0.12.0, 2026-11-24): a frame that cost the window 4 to 7 ms took WARP 450 to 1000 ms of both cores, moving the pointer over a plan held
the process at 1.78 of 2 cores and starved the other applications, the processor stayed busy for 2 s after the pointer stopped (two frames
queued), and the pan's frames alternated between about 1050 ms and 50 to 90 ms, wgpu's one-second wait for the swap chain timing out. Now
`main` reads the adapter's type when the window comes up (`pacing::software`: type `Cpu`, or a known rasterizer's name), the log's
`window up:` line names it (`(Dx12, Cpu, software rendering, …)`), and `BimApp::software_rendering` says so once on the status bar and on
Settings > Performance. On a software adapter the surface is Fifo with one frame in flight (`pacing::surface_for`: Mailbox renders frames
only to throw them away), and the pacer paces frames by their work (`Pacer::took`, `Pacer::every_for`): a running average of
the frame's own pass and drawing, never the wait before it (so the wait can't feed back and grow the interval; a gap of over
1.5 s is a pause, not a cost), and frames no closer than that over `BUDGET` (0.5), so a 400 ms frame is followed by 400 ms of
rest, never more than a second. A frame that brings pointer or keyboard input skips the software adapter's budget wait (the
monitor's interval and the user's Limit still hold), so a click is answered in one pass rather than after the rest. Input that
comes meanwhile is gathered into the next frame, and `BimApp::pace` still cuts it after a click, so a click lands where it was
made. Settings > Performance > Frame rate limit (Automatic, 60, 30, 15, 10;
`frame_limit` in `settings.json`, `pacing::Limit`) caps the rate on any adapter; on Linux, where vsync paces a card, a limit makes the
pacer wait too (`Pacer::active`). `BIMCRAFT_SOFTWARE=1` draws on a software adapter anyway (DirectX 12's WARP on Windows; on Linux
lavapipe where Mesa has it), to reproduce a machine with no card, or for a user whose driver is broken; like `WGPU_BACKEND` it is never
kept. wgpu's, egui-wgpu's and eframe's own warnings now reach `bimcraft.log` (`apps/bimcraft/src/wgpu_log.rs`: the first 20 of a start,
then one line a minute counting the rest), and the frames whose surface wgpu couldn't give are counted (`on_surface_status`,
`pacing::surface_failures`) and reported by the benchmark per step and in all (`surface_failures`). Not changed, for now: dithering
(egui-wgpu's renderer is made before the adapter is known, so it would mean choosing the adapter before the window); the 3D view's CPU
workers (already `cores − 1`, so one on a two-core machine); the process's priority (it needs Win32 calls, and so `unsafe`). The real
fix follows.

The window drawn on the processor (`ui-egui/src/software/`). WARP's cost is emulating a whole Direct3D 12 device, not egui's few
triangles, so where the machine has no graphics card the window doesn't use wgpu at all. `main` chooses before the window opens
(`software::choose`): `BIMCRAFT_RENDERER=software` or `gpu` (the user's, logged, never kept); else Settings > Performance > Drawing
(Automatic, Graphics card, Processor: `drawing` in `settings.json`, read at the next start); else the processor when the graphics
ladder reached its last rung, `software` (`startup.rs`: every backend died; a 0.12.0 mark that ended on OpenGL moves on to it);
else wgpu lists the adapters (`software::adapters`, no device made) and the processor draws when every one is a software one or
there is none, and also when every one that is not software is on wgpu's OpenGL backend: on an NVIDIA card under Mesa that backend
drew the interface's letters as others altogether (the menus and panels in the wrong glyphs while the drawing stayed right), and
egui's atlas goes to the card whole and then a glyph at a time, which is what it got wrong. A card on Vulkan, DirectX 12 or Metal
is drawn on. The log says which and why (`drawing on the processor: no graphics card found, only Microsoft Basic Render Driver`).
`software::window::run` then opens a winit window as eframe would (egui-winit's `create_window`, `State`, `update_viewport_info`,
`process_viewport_commands`: input, IME, the clipboard, the cursor, the app's own title bar's drag and resize, CancelClose for the
unsaved-changes prompt), runs the same frame (`BimApp::logic_on` and `show`, through the `Host` trait that `eframe::Frame` also
implements), tessellates, draws with `software::raster` and shows the pixels with `softbuffer`. The raster snaps vertices to 1/256
of a pixel and covers pixel centres with exact integer edge functions and the top-left rule (no seam where two triangles share an
edge), solves each row's span rather than testing pixels, fills one-coloured triangles span by span, and blends as egui-wgpu does
into the window's non-sRGB framebuffer: gamma space, premultiplied. It draws 32-row bands on `cores − 1` threads. A frame that
draws what the one on screen shows (same primitives, textures and size: `raster::fingerprint`) is neither drawn nor presented. It
draws only when egui asks (its repaint callback wakes the loop), so idle takes nothing; the pacer paces it to the monitor and to
its frames' cost as on WARP. Without wgpu the plan canvas paints through egui's shapes (`Card::canvas` is none) and the 3D view
is the processor's, as in the tests. `tests/software.rs` draws the start page, the sample's plan, its 3D view and a sheet with
both and compares the pixels.

Tags. A `Tag` names an element at a `host` by a `label`: the name of one of the fields its category's schedule has (`schedule::field_text` reads it
as the schedule shows it, in the project's units), or, with none, the category's usual one (`Tag::usual`: a door's or window's `Mark`, a room's or an area's `Name`, else
the `Type`), `?` while that has no value. The host is anything `Model::anchor` finds a point for (a door or window's centre, the middle of a wall's or a run's
centre line, a column's, a component's or a room's point, the centre of a floor's, ceiling's or roof's outline, a stair's or ramp's start): a new kind of host is an arm there,
and `Model::check` refuses a tag whose host has none, or whose `label` isn't a field of it, saying which fields there are. A tag sits `offset` mm from that point (`Model::tag_offset`),
is drawn in plans only (a door's in a box, a window's in a hexagon, any other's as plain text, with a leader line when it has one), follows its host, and goes
with it. The Tag tool picks whatever `anchor` finds a point for, or, with nothing under the pointer, the room whose floor it is
(`Model::room_to_tag`), and the Options Bar's Label field is the `label` the click passes on; Tag All opens
a dialog (`TagAllDialog`) listing each kind the plan shows with how many have no tag in it (`tag_types::untagged`), doors and windows ticked;
`tag` without `ids` takes doors and windows unless given a `category`, or a list of them.

A tag may be of a tag type (`tag_types.rs`, `Model::tag_types`, the `tag_type` command), for one category: `parts`, the fields it
says in order with words before and after each and line breaks between (one without a value is left out with its words), the text
type it is lettered in (a line in one of its own when the part that starts it names one, `LabelPart::text_type`: `Lettering::Lines` stacks
them, centred, each in the middle of its own line's space), its shape (none, box, hexagon or circle) and a solid or clear background. A new type draws what a tag of
no type draws. Edit Type on a tag opens Tag Type Properties (`tagtypes.rs`; on one of no type it starts one), the Type Selector
lists No Type and the types for what the selected tags name, and picked while the Tag tool is on, a type goes on what it is for.
Such a tag holds no `offset` until it is moved by hand: `Model::tag_head` says where any tag stands, and every reader goes through
it. It writes nothing when it moves, turns or is copied with what it names (`place_tag`), and `modify {offset: null}` puts it back.

Where a type puts its tags is its `position`: `beside`, where a tag of no type goes, or `above`, `centered`, `below`, `left` or
`right`, `gap` mm on paper clear of what they name. `Model::tag_usual_place` works it out, kept for one state of the model with what the tag says (`Derived::typed_tag`) and never saved, from the tag, its host's own
plan box (`tag_reach`: a wall's faces and length, an opening's stretch of wall and what its door's leaf sweeps or its family draws off it, a family's bounds; a room or a floor is a point), its type and its plan's scale and
turn, and from nothing else drawn there. Up is up in the view, but for a tag whose Orientation is Model, whose own up it is. `orientation` is
how a new tag of the type starts; the Tag tool's Options Bar says By Type, or another for the tags to come. `leader` is `auto` (once
moved by hand clear of its host), `always` or `never`; a tag's own `leader`, true or false, wins over its type's (Leader Line in Properties: By Type, Yes or No). Dragging a tag to
within 1.5 mm on paper of where its type puts it snaps it there, marked with a ringed cross, and let go it holds no `offset` again
(`Model::tag_home`); Put Tag Back in its menu does the same from anywhere. `move` and the arrow keys never do.
A room with a tag in a plan, drawn or hidden, gives up its own label there, name, number and area, and says only that it is not
enclosed or redundant, which no tag says; the label, in pixels of the screen and not mm of paper, has a switch, Rooms > Label
(`roomlabel`). Such a room is selected by Tab on its tag, or Select Room in the tag's menu.
Tags don't make room for each other yet, and a
viewport at another scale than its view's keeps each tag where the view has it, so the gap on paper is that much more or less.

A tag may have words of its own round what it says (`prefix`, `suffix`, `above`, `below`; Before, After, Above and Below in Properties, as a
dimension's text): `TYP.` after one number, `VERIFY IN FIELD` under another, its type and every other tag as they were. They
stand outside its shape, which stays the size its label asks, so one mark reads the same across a sheet: before and after on the label's
baseline, over and under centred on it, in the type's lettering (`tag_types::Outside`). A tag of no shape has them among its lines. Where
one beside the shape is in the leader's way, it leaves from that word's outer end, level at first, as a note's does; past one over or under, it
leaves another side or turns a corner. A tag stands clear of what it names by its words too.
A tag with nothing to say still says so, without them.
Schedules, legends and the keynote list never read them.

A leader is straight unless the tag says otherwise: `leader_bend` bends it, `leader_end` ends it off the point the tag names, both mm
from that point as `offset` is, so they go with the element and stay when the tag alone is dragged; `leader_side` is the side of the
words it leaves from. One bent or ended by hand is drawn however near the tag stands (`never` draws none), and putting the tag back clears
all three (`settle_tag`). Mirrored or turned with its element, it keeps its shape, and leaves from the side that is there now
(`place_tag`). Its type ends it with `leader_arrowhead`, the spot coordinates' own list and drawing (none by default), `arrowhead_size` mm
on paper. `render::tag_leader` gives a front end the line it draws; the desktop puts three grips on it (`tagleader.rs`): the end, which
snaps and attaches again on its element's point, the middle, which bends it and lets go of a bend near the straight line, and the words.

Each kind of element has a default tag type (`Model::tag_defaults`): a category, or, for components, `component/` and the family's
category before plain `component` (`Model::tag_kinds`). A new tag takes its element's (`Model::default_tag_type`) unless it is given a
`type` (null for none) or a `label`; new projects start with a type for each common kind (`load_starters`, also `tag_type {starters:
true}`), each drawing what a tag of no type draws, and two more for rooms: Room Name and Area, and Room Name, Number and Area, on the
middle of the room, the name larger. A project saved before there were tag types has none, and its tags stay as they were.
With the Tag tool, a type picked in the Type Selector goes on the elements it is for, the others get their default; "By Category" gives
all theirs. A component swapped for a family of another category has its tag put on that kind's default in the same step, with a warning
(`tag_types::keep`).

A window type with `whole_unit` (One Tag for Joined Windows in its Type Properties) names every window joined with the one it is on
(`window_units.rs`): the tag stands off the middle of them all, a plan or an elevation tagged by kind gives each unit one, and each window of
it counts as tagged. The starters Window Size ("(3) 3⁰5⁰") and Window Size, Overall ("9⁰5⁰") are such types. A tag is neither added nor
taken away when a move joins or parts windows: Check Tags lists what that leaves twice tagged or without a tag.

A type `of` `multicategory` is for elements of any kind that is tagged, and its fields are a multi-category schedule's (Category, Type,
Mark…) and any project parameter one of its kinds has, left out by the others (`tag_types::fields`). Its Category is the kind's name in the
project's language. It is offered beside each kind's own types and, over a selection of tags of several kinds, alone; as a default it serves the kinds
that have none. The starter Multi-Category Tag is one, and no default.

A tag that loses what it names finds another (`tag_hosts.rs`): one of the same category and level, shown in the tag's plan and of its type's
kind, that is on the page where its leader ended, else where the point it named was. One there already (a wall drawn twice) takes it in
the same command. Otherwise the tag goes with its element and the undo step remembers it (`Step.tags`), so a window placed where one was
deleted has its tag back, with its GUID, type, view and words in place, for as long as that delete could be undone; no tag without a host is ever in
the model or a file. A tag deleted itself stays deleted, an element tagged in that plan already gets no second one, and the reply lists
what was given (`retagged`), which the desktop says in its status line. `modify {host}` gives a tag another element, its words where they
are; dropping its leader's end on another of the kind does that (`Model::tag_host_at`), lit while dragged. A tag pasted without its element
names the one it comes to (`tag_hosts::pasted`), and so does one copied alone, which with nothing of the kind there is another of the same
element's (`tag_hosts::landed`). A leader's bend and end go round with a door, window or component turned or flipped where it
stands (`tag_hosts::turn`).

A new tag of a type whose place is taken goes to the first clear spot (`tag_spots.rs`): the other sides of what it names, its middle, then
the sides again with room for one more tag between, and for two. By a wall or a run it slides along the two sides before it goes past an end,
where it would read as another's (`Model::tag_spots`); and of tags placed together, those of doors, windows and other things at a point
come first, then walls and runs, then rooms (`tag_spots::arrange`). What is in the way is read from the plan itself, drawn as it prints and only near
the tags (`render::draw_just`): all lettering, other tags' boxes, doors, windows, columns and components, the heads of marks, and the crop's edge; walls' lines
and hatching read under a tag. A spot found is an `offset` with `found: true`, which `tag_arrange` (Arrange Tags) may change again and a drag
clears; an `offset` someone gave stays, unless the tag is among those selected (`moved: true`). It is worked out when a tag is placed or arranged, never while
drawing; the Tag tool's preview keeps the spot it found until the tag or the model changes (`BimApp::tag_placed`). `tag_check` (Check Tags,
`tagcheck.rs`) lists a plan's tags that lie over lettering, say nothing, are cut by the crop or whose leader ends off what they name, and, apart from the
count, what has no tag among the kinds the plan tags (a room says its own label then, and the line says so) and what two tags of one type name.
The Tag tool offers no second tag on a room that has one (`Model::room_has_tag`).

A plan's tag is of the element's level, or of any other whose plan shows the element (issue 1408): a column that stands through several storeys is
tagged in each. `Tag.view` names that plan, a plan view, a detail of a plan or, for a level's own plan, the level (`Model::tag_view_in`); a tag without
one is in the plan of its element's level. In `elements`, the tag's `level` is the level of its plan, including for a duplicate plan.
`tag {level}` refuses, naming the element, a plan whose range, crop or graphics don't show it
(`render::shown_in_plan`), and never puts the tag on another plan instead; without `level` the tag goes on the element's own. A plan that stops
showing the element (a column cut short, another view range) keeps the tag and draws it again once the element is back (`render::plan_shows_host`).
Tag All and Tag as You Draw take what is of the plan's level alone, so what rises through is tagged by hand or by `ids`.

What can be tagged is what has a point in a plan (`Model::anchor`): a railing's and a bar's is halfway along its line, a mass's its middle.
A shaft, with no field to show, isn't one.

Tag as You Draw (`tag_drawn.rs`, `tagdrawn.rs`): a plan names kinds (`Graphics.tag_new`, `graphics {tag_new}`), or its view template does
(`controls: tags`), and what a command makes of them on its level, drawn in whichever view, has a tag in that plan in the same step: the kind's
default type (or the one named beside the kind) at the first clear spot. It answers changes and keeps no state true: an element made, a kind
ticked (which tags what is there), a view made. So a tag deleted stays deleted, and what comes into sight otherwise is for Tag All. What the plan
shows is asked of its range, graphics and crop (`render::shown_in_plan`), as Tag All asks, without drawing it. A tag so placed is `by_view`
until someone moves or changes it (`tag_drawn::touched`; arranging doesn't count, and a copy is the copier's); unticking its kind, or a
template that doesn't tick it, takes those away and no others. It runs after the groups' and the tags' own `keep`, so an instance's door
placed again and a window put where another was have one tag. Opening and inserting files tag nothing. For a few tags the spots are looked for in what
stands by them alone (`tag_spots::by`, `render::draw_only`), all of it but walls, so that whatever comes to letter in a plan is kept clear of; found
through the lookup, so a door costs the same on a large storey; tests hold it to
the whole plan's.

Material tags (`tag_parts.rs`, `tag_parts_tests.rs`; the window's in `tagtypes.rs`): `tag {material: true, at}` names the layer a plan or a section cuts at `at`
(`Model::layer_at`: a ray through the host's own layered solids, so it is the layer drawn there; a point off them means the nearest within a millimetre on paper, one farther off is
refused), or `layer` by id or GUID; where the view cuts none of its layers, which for a wall is never in a plan, the face it
sees: its paint, its outermost layer on that side, or what all of the element is made of (`Model::tagged_material`). `Tag.part` is the layer's GUID, and what it says is
read each time, never kept. Its leader ends in the middle of the layer, however thick the layer grows (`Model::tag_end`), and its words stand off the nearer side of the
element, tags of one wall in a column (`beside_material`). With another type on the host, the tag goes to the layer of the same material and function, else the only one
of its material (of two alike, the one as far through the assembly), as it does when the tag is given another host; else it keeps the GUID, says nothing, is flagged as any empty tag, and names it again when the layer is back (`tag_parts::keep`). Any reply lists the tags
that say something else now (`now_names`). A layer taken out and put back later is a new layer, which its old tag doesn't name. Its types are of the kind `material` (`tag_type {of: "material"}`), whose fields are the material's own and its parameters. It is
never the element's own tag: Tag All and Tag as You Draw don't count it. A wall's sweeps and a roof's fascias are tagged the same way, `Tag.part` being the sweep's or
the fascia's own GUID, and the leader ends on the piece shown there (`tag_parts::trim_at`, `trim_end`). The Material Tag tool lights the layer under the cursor.

Keynote tags (`classification/keynotes/tags.rs`, `tests/keynotes.rs`): a number on the drawing that the office's [keynotes](classification.md#keynotes) explain.
`tag {keynote: true}` with `at` or `layer` is of a layer or a trim, as a material tag is, and says its material's keynote; with neither it is
of the element, and says its type's, else its material's (`Model::tagged_keynote`). Tag types for them are of the kind `keynote`, whose fields
are `Keynote Number` and `Keynote Title` whatever the project's parameters are renamed to; the starters are Keynote (the number in a hexagon)
and Keynote with Text. Like a material's it is never the element's own tag (`Model::tags_note`). A tag type's `width` breaks its long lines
(`TagType::wrapped`) and its `align` says how they stand; any kind may have them.
A keynote of a place (`tag {note, at}`, `tags::Note`) names no element but a number of the list itself: `Tag::note` holds that, its words and its
point, and its `host` and its `view` are the view it is in, a level for its own plan. Moved alone its words go, with something else its
place does, and a copy has its own. `keynote {id, key}` changes a tag's number where it is kept (`Model::keynote_keeper`: the material, the
type, or the note itself), so in every tag of that; `here: true` makes that one tag a note on the place it points at. An element's number goes
to its type, though it reads its material's until then. The next number given makes the parameters where there are none (`tags::ready`);
another parameter of that name is in the way, which the list, the commands and the Options Bar say (`tags::in_the_way`). The window's (`keynote_tool.rs`): the Keynote tool numbers the
layer under the pointer, the whole element after Tab, or, with a number picked in the Options Bar's Note, the place clicked. What has no number
is asked for one, and a double click on a tag asks for another; both say whose it is and how many tags say it. Without a list the tool opens
the Classification Manager on the keynotes, where they are loaded or written (`keynote_list.rs`), in the grid Key Tables has
(`cells.rs`), sorted by number under what each is grouped under.

A tag's `orientation` is Revit's (issue 873): `horizontal`, the default and what a file without one holds; `vertical`, a quarter turn
counter-clockwise; or `model`, along what it names (`Model::tag_direction`: a door's or window's wall at the opening, a curved one's tangent, a
wall's or a run's line, a column's or component's angle), turning as that turns. Horizontal and Vertical are the view's, so a plan turned to true
north reads them level and upright; Model turns with the view. `render::tag_turn` works the turn out for every caller and keeps the lettering
readable from the bottom or the right (`upright`), never upside down, and one within a degree of vertical always reads from the bottom up; the box or hexagon turns with it, and picking hits the turned box. Revit's
family switch Rotate with Component is the same thing here, since tags have no families. What runs no way (a room, a floor) reads level, and
`tag`'s reply warns of it. Revit's free Angle is not built: Model and readable lettering cover the issue. The Tag tool's Options Bar has
Orientation, Properties has it under Graphics, and Space switches Horizontal and Vertical in the Tag tool and on a selection of tags only.

A tag may be in a section, an elevation or a detail of one (issue 894): `Tag.view` names it (`Model::vertical_view`), and its `offset`
is in that view's drawing plane (along the line from its start, and up), as its notes and spots are. It points at `Model::tag_point`,
its host's middle in the model (a door's or window's half way up its opening, a wall's half way up it, a column's, a run's, a component's
box's), which `Model::tag_anchor` puts in the view; `move` and a host's move work on that, so the tag goes with its host. Of a wall, a
column, a footing, a run, a floor, a ceiling or a roof whose middle is outside the view, it points at the middle of what the view has of
it (`Model::tag_point_in`, `tag_sight.rs`): a long wall is tagged where a shallow section cuts it. Its outline in plan is cut by the
line's ends and the clips, its height there by the crop; a door, a window or a component is there by its middle alone. It is drawn in
`render::section_finish` alone, and only while the view sees its host (`Model::tag_seen_in`: along the line, between the clips, in the
crop, and shown by the view's graphics); a callout of the section is its own view and has its own tags, as Revit's views do. `tag {view}`
tags what the view sees, refusing what it doesn't, and Tag All there takes the doors and windows (or `category`) it sees with no tag in
it, but none a reader can't see (`tag_sight.rs`, from the view's hidden-line picture): hidden behind something, or a door or window
edge-on; `ids`, or a click, still tags those. A door's or window's tag sits on it by default. Horizontal and Vertical are as in a plan; Model lies along a run's slope as the view
sees it, and level for the rest. The Tag tool works in a section's or elevation's canvas (`section.rs`): a click on an element tags it there. Before
the click the tag it would place is sketched with its head at the cursor, words, box and leader alike (`render::section_tag_sketch`, which
draws that one tag only, so its cost doesn't grow with the project); nothing is sketched over what the view doesn't see.

Type Properties (`typeprops.rs`). Every kind of type opens in one dialog, after Revit's: the shared title bar, then `head` (Family, shown and not picked, and
Type, with Duplicate… and Rename… beside it; either opens a Name row under it, Enter or its button doing it), then `table` (Parameter and Value
under group bars that fold, `Table::row` and its helpers for a field, a check box, a drop-down, a dragged number, a colour, a value worked out, and
`Table::full` for what spans both columns, a type's layers or a sample), then `foot` (what stopped it, and OK, Cancel and Apply). Each dialog keeps its
state and its commands: the project's own types and a family's in `properties.rs` (`type`, `family`, and `rename_type` for Rename), text types in
`notes.rs` (`text_type`, with `rename`), the project's list of them in `texttypes.rs` (Manage > Annotation Settings > Text Types, sharing
`notes::text_type_fields`), filled region types in `fillpatterns.rs`, where Duplicate and Rename change the draft OK applies and a
pattern's … opens the Patterns tab. The dialogs are one width, and the table's body one height where the window has room, known from the first frame:
a body that fitted its rows grew over a few frames, and a click meant for one row landed on the next. A refusal is said in the dialog.

A layered type's Layers (`properties.rs`'s `layer_editor`; a wall's, a floor's, a roof's, a ceiling's, a hardscape's, a ramp's and a
toposolid's). The rows run from a wall's exterior in, and from another's top down, and say so: a strip over the first row reads Exterior
Side (Top Side) and one under the last Interior Side (Bottom Side). Each row has a handle to drag it by, a strip down its left edge with six dots (the accent's on a core row),
Function, Material, Priority where the project goes by priorities, Thickness, Variable (a floor's, a roof's and a toposolid's),
Framed on a structure layer alone, and a square button with a cross drawn in code (called Delete). A layer is moved by dragging
its handle and no other way: arrows took the room a material's name needs. Framing, above the table, has a shorter picker and a
worded button, Edit Framing Type… (`typeprops::picker_with_button`), since a square of three dots was missed. Insert Layer puts a finish on
the outside or on top (10 mm, or half an inch where the project counts in inches); resting the pointer between two rows, before the
first or after the last shows a line there with a plus at its start, and a click on the plus puts the layer in at that place (Insert
Layer Here): the line itself takes no click, since the rows' boxes stand closer than it could be missed. The core's rows, the first structure layer to the last, are tinted with the accent,
their handles in it, since walls are placed and dimensioned by their core. Beside the Layers heading, where they stay in sight however many
layers there are, stand the Total and the Core in the project's units, and the total in millimetres too where those are inches or feet. Beside the table the layers are drawn to scale in the
rows' order (`layer_section.rs`), from the top of the Construction group, whose rows (Width, Framing) stand to its right
(`typeprops::Table::beside`), so that the drawing is as tall as the group, and where the rows run past what the dialog shows it keeps to the part shown, the whole of it in sight while the rows scroll beside it: each in its material's colour and cut pattern, one too thin to see still a line, the core bracketed
with its thickness and the whole with its own; a row under the pointer lights its layer in the drawing and a layer its row. A layered
type's dialog is wider than the others by the drawing (`typeprops::SECTION`). Everything is the dialog's draft until OK or Apply, as
before: one `type` command.

### Archicad profile

Choose **File > Settings > User Interface > Archicad**. The project keeps its units, language and names.
The menu bar opens BIMCraft's command panels. **Tools** includes the other disciplines, plugins and keyboard settings.
The next row has file, editing and view commands. The Info Box below it follows the tool or selection.
Use the type picker to change type and the button beside it to edit the type. The toolbox on the left has folding groups. **Marquee** starts a selection
rectangle on the plan even over an element. **Pointer** restores picking and dragging.

The Navigator includes the mini-map and the same Browser Organization, view icons and sheet placement as the other profiles.
The default project map lists stories from top to bottom. Custom grouping and manual folders follow the project.
Search filters the tree. Double-click a view to open it and use
the tabs to switch or close views. The default 3D tab accompanies a single plan on first entry. The properties
palette sits below the Navigator. Drag the divider to give it more room. The view controls sit below the drawing.
Choose **Floating** or **Compact** in Settings. The profile uses the shared theme and accent colours.
Pick a preset from the presets menu on the title bar. Use **Edit Tools** to choose toolbox and toolbar buttons.
**Done** saves the changes in the active preset.
The family editor keeps its own ribbon.

The settings file stores this palette arrangement separately from the one shared by BIMCraft and Rev.
**Reset Palette Layout** restores the current profile's panels. See [keyboard shortcuts](shortcuts.md) for the
automatic switch and manual overrides. The profile changes the workspace only. File formats are unchanged.

BIMCraft's tools and Find. BIMCraft has no ribbon: its tools are the Tools palette (`dock::Palette::Tools`, `BimApp::tool_column`), a
palette like the others, so it docks on any side, floats and closes, and the settings file keeps where (one a file from before it never
named docks first on the left). Down its left a rail of the ribbon's tabs (`TABS`, each with an icon); beside it, as rows under their panels'
names (`ribbon::rows`, which draws a tab's own panel code in the list mode a folded panel uses), the Select panel once
(`ribbon::skip_select`), the contextual tab's rows named for the tool in hand or the selection, and the open tab's. The rows scroll both ways
and never widen the column. Rev never shows the palette (`show` puts it away each frame) and BIMCraft brings it back. A family's tab
never draws it either (`drawn_stack`): its tools work on the project, and the family document has a ribbon of its own. BIMCraft's default
layout (`Docking::default`) is the Tools palette on the left and Properties over the Project Browser on the right, which BIMCraft calls the
Inspector and the Navigator (`Palette::label`); Rev resets to Revit's (`Docking::revit`). Find (`find.rs`, Ctrl+K in both profiles, and a
button on BIMCraft's title bar) lists every action a shortcut can be given (`shortcuts::ACTIONS`, with its keys) and every view the browser
opens (`BimApp::openable`), by every word typed (`find::matches`); Enter takes the first, a click the one clicked, Escape or a click beside it
closes it. BIMCraft and Rev share keyboard shortcuts. The tests of what the tools do drive Rev's ribbon (`app` is Rev's, with Revit's
layout); BIMCraft's own chrome is tested through `bimcraft` (`tests/profile.rs`, `tests/look.rs`, `tests/smallest.rs`).

The profiles differ in looks only: every feature one has, the other has too, the way its look shows it (Find is a wide button on
BIMCraft's title bar and an icon among Rev's; the tools are the Tools palette or the ribbon). Disciplines, Edit Tools and presets (`presets.rs`)
are window settings in `settings.json`, never in a project, and work the same on both. The discipline (`presets::Discipline`:
Architecture, MEP, Structural, Landscape, Team; Team, with everything, the default so nobody loses a tool) says which tabs the window
starts with: every one has Architecture, Insert, Annotate, View, Manage and the rest of what all use, and leaves out the other
disciplines' (`DISCIPLINE_TABS`, by the tab's English name; a tab not listed there is everyone's, so a new discipline's tab adds its
line). A chip on the title bar of every profile switches it at any time and lists the user's presets with the one applied ticked, Edit
Tools and Manage Presets. What is left out is `tabs_hidden`, by `BimApp::tab_name`: Edit Tools puts a box beside every tab (on the ribbon
and the Tools palette's rail; the Archicad workspace, whose tabs are menus and groups, lists them at the top of the toolbox), which takes
the tab out or brings it back, the last one excepted. Picking a discipline starts from its own tabs again; a preset of the user's keeps
theirs. A tab taken out while it is open gives way to the first that is shown (`leave_hidden_tab`), and Find still has its tools.
Edit Tools turns every
tool, a ribbon button or a
palette row, into a box to tick (`edit_tool`): a click ticks or clears it and takes no tool, and what is cleared is `tools_hidden`, left
out of the ribbon and the palette (Find still lists it). A big button that drops tools down (`drop_down`: Annotate > Tag's **More Tags**,
Material Tag, Framing Tag and Framing Callout, and **Tag Layout**, Arrange Tags and Check Tags) has no box of its own: in Edit Tools, as in a
panel's list and the Tools palette, its tools stand by themselves, and one taken out leaves the list too. A panel stacks at most three
small buttons (`stacked`), or two rows of icons alone (`small_button`, as a sketch's Modify panel): one more is taller than a big button and makes the whole ribbon taller. A panel's name is a box too: clearing it hides the whole panel, in either profile,
and keeps its tools in Edit Tools and Find; what is cleared is `panels_hidden`, keyed by `tab:<tab>/<panel>` (a plugin's
`tab:plugin:<name>/<panel>`). A right click on a panel's name — on the ribbon, on a folded panel's button, in Edit Tools or in the Tools
palette — opens the panels menu (`ribbon::panel_menu`): the tab's panels, ticked while they are shown, then **Other Tabs** with every
other tab's, a plugin's or a family document's. A tick hides or shows the panel at once, through the same `panels_hidden` and the same
queue as Edit Tools' boxes; the menu stays open to change several, and closes when the panel it hangs from goes. The menu changes the window, not a preset: **Done**, **Update from
Current Layout** or **Save Preset** keeps it. Both the menu and the preset editor list the panels from `BimApp::panel_groups`. A palette's dock
header (or a tab of a stack of palettes, and a floating palette's title) takes the same right click: its menu lists every palette the window
knows (`Palette::known`), ticked while it is open, and a tick closes or opens it at once through `Docking::show`, as View > User Interface's
boxes do; the menu stays open for several and closes with the palette it hangs from. The Tools palette is left out of every palette list —
this menu, Settings, the app bar's Palettes menu, View > User Interface and the preset editor — as the ribbon is: it is the tools' surface,
the ribbon in Rev and the left column in BIMCraft, not a palette. `Palette::switchable` is that list. Tools has no close box either, and
BIMCraft keeps it in the layout whatever a file or a preset said: a layout that closed it has it back on the next frame, as the ribbon is
always there; **Reset Palette Layout** remains for the palettes that do close. A tab every panel of which is hidden says so, with a button that brings them all back. **Done** in Edit
Tools keeps the palette layout, the panels and the tools in the preset the window wears (the one ticked in the presets menu); with
no preset of the user's chosen it changes the window only and says so. The ribbon and the
palette read both through `ribbon::tool_rules` and `ribbon::panel_rules`, set each frame; `ribbon::panel` leaves out a panel
the user does, `big_button`, `small_button`, `stacked_button` and `list_row` a tool. A preset (`presets::Preset`) keeps, by name, where the
palettes are and which are closed, the tabs, panels and tools shown, the profile, the discipline and the layout; reading a preset's palettes keeps
exactly the set it was saved with (`Policy::Preset`), so a palette added by a later version stays closed in an old preset, while the
window's own layout (`Policy::Live`) still opens it. Applying a preset puts its profile first, then its layout, tabs, panels, tools and discipline.
Settings > User Interface > Presets saves the layout now under a name, uses, edits or deletes one, shows every tool and every panel again,
and edits a preset's profile, palettes, tabs, panels and discipline without touching the window until Use. A preset's **Reset to Standard View**
resets its content (the standard layout of its profile, no hidden panels or tools, Team, floating), keeping its name, its place and its
profile; the window's own **Reset Palette Layout** is a separate action: the standard docking of its profile, every panel and every tool
shown again, the discipline's tabs untouched. A settings file's presets are read as hostile: unnamed, over-long
or repeated ones are left out, 32 at most; a preset from before profiles were kept in them leaves the window's profile alone when applied.
Rev's ribbon never draws the Tools palette, but the palette stays in the layout as the user's intent: switching profiles no longer
rewrites the saved palettes or the presets.

Both profiles start in BIMCraft blue and follow the system's light or dark mode. Settings > User Interface > Theme and
View > Dark Mode offer Light, Dark and Dark UI with a Light Canvas. DTG Light and DTG Dark are optional palettes, alongside
the dark presets Dracula, Midnight and AMOLED. All accept the user's colour overrides. Primary buttons use white semibold
labels on a deeper BIMCraft blue. With a custom accent, the label switches between black and white for contrast.
The Family Types preview, selected parameters and selected materials use the current palette. The drawing keeps its own
grid and selection colours. `style::palette`
works out the frame's colours from the profile, light or dark, the scheme and the accent, `style::follow` puts them in force each frame (and
the widgets' look once they change) and `pal()` returns them, by value. An accent (`with_accent`) is the fills and strokes, a quarter of it
over the card for what is picked, and its lettering stepped toward the text's colour until it holds 4.5:1 on every ground it is read on, so
any accent stays legible; the contrast test runs every theme and an accent of every kind on each. The drawing keeps its own colours
(`canvas_pal`). `settings.json` keeps the scheme and the accent beside the theme.

The desktop dialogs share a title area, a scrollable body and an action row that stays in reach in a short window.
[Family Types](../images/studio-family-types.png) shows a preview beside the parameter table.
[Materials](../images/studio-materials.png) keeps the library, properties and preview together.
[Settings](../images/studio-settings.png) groups preferences by page.
[Type Properties](../images/studio-type-properties.png) groups the fields by purpose.

Own colours over any theme, the same in both profiles. Beside the accent, Settings > User Interface > Theme takes a panel colour, a
canvas colour and a text colour of the user's own (`style::Look::panel_colour`, `canvas_colour`, `text_colour`), each with a Reset
that brings back the scheme's; `settings.json` keeps them as `panel_colour`, `canvas_colour` and `text_colour`, read as the accent is
(`colour()`), so one this version can't read is left out and the scheme's stands. Two grounds, because the window has two: the
cards' and the drawing's, which already part in Dark UI, Light Canvas. The panel colour (`with_ground`) is the cards' ground, with
their bands, buttons and hovered rows a step toward the ink that reads on it (black or white, `ink_on`, whichever holds more: one
always holds 4.5:1) and never so far that the ink stops reading; in Rev the chrome too, a step darker, as Rev's own is. What is read
on it (the text, the muted text, icons, errors, the contextual tabs) is stepped toward that ink until it holds, and the accent's
tints are made again over it (`with_accent`, whose tint of what is picked now steps back toward the card while the text would not
read on it). The text colour (`with_text`) is stepped the same way on every ground it is read on (in Rev the chrome's lettering is the
text's), and the dialog says so when it had to. The canvas colour is the paper the views draw on (`style::canvas_ground`, which
`canvas::color` returns for the drawing's white), and the drawing's ink follows it rather than the interface: dark ink on a light
one, light on a dark one (`canvas_dark`, from its luminance), so never black on black; a section's and the 3D view's pictures are
kept by their ground's colour, so a new one draws them again. `style::follow` restyles the widgets when anything in `Look` changes.
The contrast test runs every base with these colours at their worst (white, black, the grey both inks read worst on, a pale yellow,
a navy, pure red, and a text the panel's own colour).

The Inspector's pictures, the same in both profiles. Under the filter row, the type the palette shows is drawn when it has layers
(`properties::layer_picture`, for walls, floors, roofs and ceilings, `LAYERED`): each layer to its thickness in its material's colour, a
type without layers as one band. A wall's run from its exterior face to its interior one, with the location line the selected walls share
dashed where it runs (`walls::depth`, the core's own rule) and named under it; a click on the picture sets the line nearest it, through
`modify`. A floor's, a roof's or a ceiling's run from the top down. Under it, for doors that swing, which way they open (`opening_picker`): four
plans of a door in its wall (as placed, hand flipped, facing flipped, both), the one the selected doors share lit, a click setting
their `flip_hand` and `flip_facing` through `flip`; a door whose leaves slide, fold or stay put, or whose family turns one way alone, has no such pictures. A room's colour on plans is its type's, so it is set in the room type's Type Properties
(`properties::RoomRows`, Edit Type with a room selected): under Floor and Ceiling, the floor type and the ceiling type its rooms have
of their own (None first) and each one's offset from the room's level; under Graphics, Colour on plans and its swatches or any other
colour (`RoomType::colour`, red, green and blue, none for no fill), which plans draw as a fill of each of its rooms' regions behind
the model, as Revit's colour fill is (`render.rs`, `Drawing::solid_fills_under`): whatever stands in the room is drawn over it, and so
are a floor's outline and its pattern's lines, while a floor's solid fill (its material's, or a view's override of its background)
lies under it and shows only where no coloured room is. A limit: in a plan with a coloured room, every floor's solid fill is under
every floor's lines, so a floor seen through another's solid fill shows its lines. OK and Apply give them to the `type` command; a file from before format 20, whose rooms held a colour of
their own, opens with each on a type of its colour (`Model::coloured_room_type`).
A room that has a floor or a ceiling of its own shows them first in Properties
(`finishes.rs`, `connected_finishes`, under the Edit Type row): for each, its type, a link of its id that selects it, and Disconnect
(`room_finish`), after which the row says Disconnected and the button is Regenerate, which makes another; a room with neither has no
such rows. A floor or a ceiling that follows a room shows Connected to, the room's number and name, its link and Disconnect, and while
it follows, its Type Selector is off, its level and offset are shown and not typed, and the ribbon's Edit Boundary is off with the
reason as its tip. Delete (`delete_elements`, from the key, the menu and the browser) asks first when a room among what goes has a
floor or a ceiling that isn't going with it: Delete Them Too, Keep Them (`keep_finishes`) or Cancel. The Room tool places rooms of
the type its Type Selector shows.
For floors, their slope (`floor_slope`): a short section of the slab at its true angle from its slope arrow's tail, a dashed line
level with the tail, and the angle written on it in degrees and percent (its accessible label too); under it the steps Flat, 1%, 2%
and 5%, the one they share lit, a click setting `slope` through `modify` as the Slope field does, a falling floor kept falling. A
floor with no slope arrow says it is flat and how to slope it, with a button that starts the Slope Arrow tool for it: the picture
never makes up an arrow, since `Model::check` refuses a sloped floor without one.

What an element is tied to, the same in both profiles (Rev's in its ruled grid, BIMCraft's as Inspector rows). Each tie is a link,
named by the other element's category and id, that makes it the selection, which every view shows. In the element's own rows: a
door's or a window's Host Wall, a railing's, a spot's and a tag's host (`Kind::Link`), and beside a wall's greyed Top and Base is
Attached, the roof or floor it is attached to. For one element, a Tied To group (`properties::ties`) lists the rest: a wall's
Openings (`Model::referring`, the elements whose `refs` hold its GUID), a roof's or a floor's Attached Walls, and the locked or
equal dimensions that hold it (`Model::held_by` in `constraints.rs`: one kept equal that measures to it, or one with a locked
segment that ends at it). egui gives a link's node a label's role when its text is selectable, so `properties::link` names it a
link again; a test clicks one with `click_accesskit`, since a wall's rows run below the palette's fold.

Properties' filter. With a selection of several categories, the line under the Type Selector is a drop-down of them, as Revit's is
(`BimApp::selection_categories`): Multiple Categories first, then each category with its count. One picked is what the palette shows
and edits, the selection staying as it is: `BimApp::palette_ids` is the selection narrowed to it, and the palette's subject, the Type
Selector, Edit Type (from the palette, the ribbon or the right-click menu) and every edit the palette sends read it, never the selection.
`palette_filter` keeps the selection it was picked for, so a new selection starts it over.
A sheet has no Size or Orientation in Properties: its paper is its sheet type's title block's, shown read-only
([views and graphics](views-and-graphics.md)).
What the palette reads of its elements, `element_json`, it reads several times a frame (the Type Selector, the rows, a family's
parameters), and a component's says the room it stands in, which costs its level's room boundaries: `BimApp::elements_json` keeps
each element's for the model it was found in (`palette_json`, by a `Weak<Model>` as the canvas keeps room outlines) and finds what it
lacks together, among one `Rooms`, so a level's rooms are found once for the whole selection. On the 20-storey highrise with two rooms
a storey, 50 selected components cost 180 ms a frame read afresh; kept, 0.004 ms, and the frame after a change 3 ms on one level, 27 ms
over all twenty.

Select All Instances offers **Visible in View** (also SA) and **In Entire Project** in the canvas's context menu and on a
system or loadable-family type in the Project Browser. Browser selection needs no selected instance and leaves the placement
tool unchanged. Both use the read-only `select_instances` command: selected `ids` (ids or GUIDs) identify types, or `category`
and `type` / `family` and `type` name a browser type. Optional `within` restricts matching to candidate ids (empty means none);
omitting it searches the project. Matching uses library type identity, including the family for loadable types, without
computing rooms or serializing every candidate. View candidates follow the active view's graphics and temporary visibility;
the project scope includes hidden instances. Selecting creates no model edit or undo step.

View Templates (`templates.rs`). VT and View > View Templates open it as Revit's does, in the look Type Properties has: on the left a tab for each
kind of view (`ViewKind`: Plan, Elevation/Section, 3D; a template of no kind is on every tab), the templates of the one showing, and Duplicate…,
Rename… and Delete, with New from This View… (enabled on the tab of the active view's kind) under them, each opening a Name row; they run at once
(`template` with `like`, `rename`, `delete`, `from`). On the right the template picked: a table of Parameter, Value and Include, its rows the groups
its kind holds (`ViewKind::groups`), each group's Include box named for the group. Its settings edit a draft (`TemplatesDialog::drafts`, one per
template, kept through Duplicate and Rename); OK and Apply send each template's difference as one `template` command, Cancel drops them.
V/G Overrides, V/G Filters and Design Options open Visibility/Graphics on the template's draft (`VgDialog::for_template`: no Elements tab nor a
drawing's layers, which are a view's own; its OK puts the categories, filters and options back in the draft), View Range a small dialog of
its four offsets, and Background Grids the grid editor. A view's Properties name its template on a button (`properties::wide_button`, as wide as the drop-downs, as Edit… is), which
opens the same dialog as Assign View Template: <None> first, the view's kind's tab showing, and OK also sets the template the view follows.

Visibility sets (`BimApp::visibility_sets`, `templates.rs`, the same in both profiles) are view templates, switched from the view control bar: no
layer is given to an element, and no new kind of entry was needed, because a template already holds what a view shows and its phase and a view
that stops following one has its own settings back as they were. The bar's Visibility Set menu names the template the view follows (<None> for
its own), lists <None> and the templates of the view's kind (`listed`), and a pick is one `graphics {template}`. Its Save as field makes one from
the view as it is that controls only what it shows and its phase (`SET`: categories, filters, phase with its phase filter; `template {from,
controls}`), and the view follows it, the two in one transaction and one undo step; a name a template has already is said and makes nothing, as
`template` would change that one. A long name is cut short on the bar. The bar
runs onto a second row where the view is narrower than it, never under the palettes beside the view: its rows run down, so `footer.rs` starts
it as high as it was tall the frame before, and its foot stays on the view's.

The palette's rows are not striped: a stripe is `bar`, the group headers' colour. Buttons and drop-downs fill with `Palette::control`, a step past
`bar` (darker on light, lighter on dark), so a control never reads as a heading beside it.

The camera (`camera.rs`). The 3D view's Properties have a Camera group: Projection, a drop-down of Axonometric and Perspective that runs
`perspective` (off or on), and in perspective the Focal Length (a camera's mm, whatever the project's units) and the Eye Elevation, a length in the project's units. Focal
Length runs `perspective` with its `lens`; Eye Elevation is the camera's on screen, not the project's, and moves `Orbit::camera` by
`Camera::with_eye_elevation`. Each frame `orbit.rs` sizes the camera to the view through the view's lens (`orbit::lens_of`,
`Camera::sized`), so the eye stays where it stood as the lens or the window changes, and Home View and Zoom to Fit fit through it
(`Scene::fit_from`). Picking, Modify, the level grips and the section box grips work in perspective as they do parallel; a grip or an edge of
the box behind the eye isn't drawn.

The section box (`section_box.rs`). The 3D view's Properties have an Extents group: Section Box, a checkbox, and while it's on the
West, East, South, North, Bottom and Top faces as lengths in the project's units; BX turns it on or off (opening the 3D view). They run
`section_box`, which with no box yet fits one round what the view draws, its links too (`Session::seen`; Orient to View does the same
where a view limits nothing). In the view, `orbit.rs` draws the box's edges and, in Modify, an arrow on each face pointing out along its axis (a square
for a face square to the screen); a primary drag from one (`section_box::grip_at`, within `GRIP` points) moves that face by
`Camera::along` and `move_box_face`, the picture cut to the box as it goes (`Look::with_section_box`, part of the `Shot` it caches), and
runs `section_box` when the drag ends. The grip takes the drag, not the camera, and a click on a grip picks nothing behind it.
In Modify a click on the frame, within `PICK` points of an edge (`section_box::on_edge`), selects the box as Revit does: `section_box_sel`
holds its view, never `selection`, which is the model's elements (Delete would take the view); `BimApp::section_box_selected` says whether
it still stands. The frame is lit under the pointer and accented while selected, the green tab is Modify | Section Boxes, and Hide Element
and Hide Category (EH, VH), Override Graphics, Temporary Hide/Isolate and Unhide (EU, VU, under Reveal Hidden Elements) act on it through
`graphics.rs` and `footer.rs` as on an element, from the tab, the keys and the right-click menu. Hidden (`graphics::section_box_frame`),
neither the frame nor a grip is drawn or taken, and the view is cut as before. A
plan's (and a plan view's) Properties have Section Box under Extents too, a `Flag` row: ticked, the plan shows what the box keeps.

Linked 3D View (VIEW-13; `section_box.rs`, a button on a plan's view control bar in both profiles). On, the 3D view floats beside the plan
(`float_view`, the plan staying the view the tools work in) and is cut to what the plan shows (`plan_box`): its level, from its view range's
bottom (the level, unless the range says) up to its top (over the highest level, which has none, the top of the model and its links), across the part of the plan
the canvas shows (`Canvas::view`). `BimApp::follow_plan`, run with the active plan's bar, sets it again when the hand rests (no button down,
no wheel turning), so the 3D view follows a pan when it ends and another level's plan when one is opened. The box is the window's, like
Temporary Hide/Isolate: `footer::Temp::section_box` on the 3D view's sheet, which `BimApp::view_model` puts through `section_box` on the copy
of the model the 3D view draws, so the project, its undo and its file never hold it, and the 3D view's own box stays as it was. Off, the 3D
view goes back where it was (`section_box::Was`: closed, its tab at its place, or floating) and is drawn as the project has it; closing its
window ends the link. The selection is the model's, so the plan and the 3D view share it already. The plan's own Section Box flag reads the
project's box, never the link's, so a plan that follows the box and a 3D view that follows the plan never chase each other.

Extrusion roof **Edit Profile** uses the same 3D sketch interaction in an upright frame (`workplane::roof_profile`).
`sketch3d::Surface` distinguishes world-XY boundary coordinates from the profile's local along/up coordinates. It maps
profile picks with `Camera::on` and `Frame::coordinates`, and draws with `Frame::point`. The view initially faces the
profile so rotated roofs are immediately editable. Finish calls existing `modify`, with one history step; Cancel leaves
the model unchanged. [Scope, properties and tests](levels-walls-roofs.md).

Sketching in 3D (`sketch3d.rs`). Edit Boundary on a floor, ceiling, roof by footprint or shaft selected in the 3D view keeps the
sketch there, as Revit does: the lines are drawn over the picture on the element's own plane, `Model::sketch_plane` (a floor's
top, sloped with it; a ceiling's underside; a roof's base; a shaft's bottom), and `Sketch::plan` is
`Sheet::View3D`, so the window comes back to the 3D view until Finish or Cancel as it does to a plan (`BimApp::sketch_plan`,
while the element still has a plane). The view turns, pans and zooms as ever, and its clicks pick no elements: `sketch3d::Plane`
takes a point on screen to the plane (`Camera::on_slope`) and back. Modify picks a line where it shows (within `PICK` points of it
on screen, so a foreshortened line is as easy to hit as any), and a primary drag from a picked line's end holds that grip, not the
camera (`BimApp::sketch3d_grab`, before the camera moves), the ends there moved where it is let go; a Shift drag from anywhere else
is a box picking the sketch's lines (`sketch3d_box`: wholly inside from the left, touching from the right). The Draw panel's shapes, Pick Walls and Pick Lines (the element the picture shows under the
click), Split, Trim/Extend, Offset and Vertex take the plane's point as the plan takes its own, through `sketch_click`,
`sketch_modify` and `vertex_click`, snapped by `snap::in_sketch` in the element's level with reaches from the view's scale.
Align, which lines up with what a plan shows, says so. A view edge-on to the plane picks nothing on it, and says to turn it.

Work planes in 3D (`workplane.rs`; the core's in [views and graphics](views-and-graphics.md)). The plane has a patch of its own in
the view, as ArchiCAD's: a small square of it (`work_plane_ring`, the same size on screen at any zoom), by the model's south-west corner
on a level plane and about the point it was set through on another, lit with the plane's name under the cursor, that a click in Modify
opens the dialog from (where a wall in front hides it, the click is the wall's); so do the 3D view's right-click menu (Set Work Plane…, `Action::WorkPlane`) and the Architecture tab's Set, in
its Datum panel. The 3D view's control bar has Work Plane, a `footer::menu_button` showing the plane (`Level : Level 1`, `Reference
Plane : Ramp`, `Surface, 90°` or `Three points, 14°`, and `+ offset` when moved), which opens Revit's Work Plane dialog (T12,
`workplane::Draft`, a `popup::Modal`). Current Work Plane names it (a surface by the way it faces), with Show (`BimApp::show_work_plane`:
the plane drawn in the 3D view whether or not the dialog is up) and Dissociate (enabled only for a work plane on a reference
plane: `work_plane {dissociate}`, leaving it where the plane is now). Specify a new Work Plane takes it four ways (`By`): Name, a level or
a named reference plane of the project (`workplane::choices`); Pick a plane, a face of the model; Pick a line and use the work plane it
was sketched in, a wall, a beam, a pipe or another element drawn along a line, whose level is taken (`workplane::sketched_in`); Pick
three points (BIMCraft's own); and one Offset for each, along the plane's normal (up from a level, out from a surface). As Revit's, OK
by name runs `work_plane` at once; OK with a Pick closes the dialog while the pick is made (`Picking`) and the click sets the plane
(the third, for points), Esc going back to the dialog: Pick a plane and Pick a line light the face under the pointer (`Scene::face_at`,
the element's triangles in the plane of the one hit); Pick three points snaps each click to the corner seen nearest the pointer within
the snap's reach (`Scene::corner_near`, a square marking it, as a dimension's ends snap in plan), else the surface's point there (a
circle), the points taken drawn as dots (`workplane::aim`, `draw_aim`). What `work_plane` refuses is said in the dialog, which comes
back. The plane is drawn tinted, with a grid (`workplane::grid_step`) and its outline, over as much of it as the model spans and 2 m
round while the dialog is up, while Show is on and while a new outline is sketched on it, as a family's {3D} draws its own
(`workplane::plane_mark`). The plane and the patch are drawn into the picture, not over it (`workplane::marks`, core
`view3d::PlaneMark`): depth tested on the processor (`Image::draw_marks`, laid over the picture as shown, so a change of the marks
alone, the patch lit or Show turned on, lays them again without drawing the model) and on the card (`gpu.wgsl`'s `fs_marks`, a pass
over the picture reading the opaque depth): what stands in front of the plane hides it, what is behind it is seen through its
tint, and a face it lies on (a level's floor top) doesn't hide it, as a surface must be nearer by half a pixel's worth to. Floor,
Ceiling, Roof and Shaft picked in the 3D view sketch a new one on the work plane at once (`set_tool`, `sketch_on_work_plane`):
`Sketch::surface` holds the plane, `sketch_surface` gives it to `sketch3d.rs`, and Finish makes it on the level below the plane
(`workplane::host`), as high above it as the plane is. Each of the four lies level, so on a plane that doesn't (`workplane::is_level`:
sloped, or upright as a wall's face) its tool says the work plane must be horizontal and makes nothing; the plane itself may lie at any
angle, for what comes to sketch on one later (an opening on a wall). A Line or Polyline sketched in 3D shows the line to come,
from the last point to the cursor, with its length (`sketch3d_preview`; the other shapes' previews are `shape_preview`'s).

The navigation triad (`triad.rs`; the core's `triad.rs` has what any front end needs of it), the gizmo a 3D view shows in its corner
when the user picks it over the view house (below; never both). Left of the 3D view's navigation bar (`BimApp::triad_rect`, which
steps under the Options Bar as the bar does) stand the x, y and z axes in red, green and blue, turning with the camera, each end a marker (the positive a disc with its letter, the negative a
ring with a minus), the far ones fainter. A click on an end turns the camera to look from that side
(`triad::turned`): +z the top, -z the bottom, -y the front, +y the back, -x the left, +x the right; the target, closeness and lens stay,
and a second click on the end the camera already looks from turns to the opposite side. The camera never turns straight down
(`Camera::orbit`), so the top and bottom views stand at 89 and -89 degrees, north up in the top view and the same turn in the bottom.
A camera view's new position is written back to it as any turn is. Alt and a click on an end sets the work plane square to that axis
(`triad::plane`, the `work_plane` command with a surface): through the point of the plane the view was on that is nearest the camera's
target, to the millimetre, facing the way the end points (a plane square to z always faces up); Alt and a click on the triad's empty
space clears the view's own plane, back to the lowest level (nothing is done, and there is no undo step, where it is there already).
Hovering an end names the view a click turns to (`Top`, or `Bottom` when the camera is on top already), and with Alt held the plane it
would set. `BimApp::triad_input` makes the widget over the view's, sensing clicks and drags, so a click or a drag that begins on it is
its own and never reaches the model behind (the view under it is not hovered either); `view3d` turns the camera with what it asks, and
`triad_draw` draws over the picture, so the processor's and the card's alike, and the pick uses the camera alone, so it picks the same
on both. A floating or linked 3D view beside the active one draws it but takes no clicks.

### The view house

The ViewCube, shaped as a little house (`view_house.rs`), in the top right corner of the project's 3D view (left of its navigation
bar), of the family's {3D} and of the adaptive modelling view. A low-poly gable house, the model's directions plain on it: its front
is the gable with the door in its middle (the model's south, -y, Revit's Front), its right side the wall with the window in its middle
(east, +x), its top the roof, its bottom the floor. It turns with the camera, drawn on the painter from the camera alone, so it is the
same over the processor's picture and the card's, shaded by a light over the front left.

- **Drawn back to front by how it is made**, not by depth (`order`): its body (the floor, the walls, the gables) is convex and so is each
  slab of its roof, so the faces of one that face the eye never overlap; the roof's undersides and the far eave's fascia go first, then
  the body, then the roof's tops, eaves and verges, the farther slab first. By depth alone a long wall's middle came nearer the eye than
  the eave over it, and showed through the roof. Its faces are filled as plain meshes with their edges as lines of their own: egui's
  polygon runs its anti-aliased rim out along each corner's bisector by one over its sine, and a side seen nearly edge on shot out in
  long spikes as the house turned.
- **The house or the triad, never both.** The gizmo each environment shows is the user's (`Gizmos`, `view_gizmo` in `settings.json`):
  the project's 3D views the house by default, the families' {3D} the triad. Both have the same right-click menu, whose View House and
  Navigation Triad swap them; the triad stands where the house would. `Orbit::gizmo` is set by the view each frame, `Orbit::input` makes
  the one widget, and `Orbit::nav` keeps where it stood (`Nav`: the canvas and the corner). The family's stands in the canvas's corner
  as the project's does, up over the Options Bar's row its view keeps (untiled), not in the view's own pane below it. The adaptive
  modelling view always shows the house.

- **Zones, as the ViewCube's.** Each side is three by three: its middle looks from that side, a strip along its rim (a band 0.3 of half
  the side) from the edge it shares with its neighbour, a square in its corner from the corner of three. The roof (all of it, eaves and
  verges too) is the top; a gable over its eaves is the top edge over its wall. A pick finds the nearest face under the pointer and the
  band its point is in (`zone_at`); the zone under the pointer is lit on every side that shows it (`part`, the face cut to the zone's
  bands), an edge on two, a corner on three. `look` gives the camera's azimuth and elevation: a side's as Revit's (the top and bottom a
  degree short of straight, facing north), an edge's 45° and a corner's 35.26° between.
- **A click turns and fits.** The camera glides there (`Glide`, eased, the short way round, as long as the interface's animations take,
  instantly where they are off), then the model is fitted on the worker and the zoom glides to it too (`Orbit::turn_to`, `glide_frame`).
  The hand, the wheel, the 3D mouse or the triad take the camera from a glide.
- **A drag orbits** round the middle of what the view shows, as the hand's orbit does. **Home**, the small house over its corner, is
  Revit's default 3D view.
- **Names.** While the pointer is over it (or drags it) each side seen names itself (FRONT, RIGHT, TOP…, translated, in semibold), lettered in the
  side's plane: the galley's glyphs mapped onto the side, so a name leans and foreshortens with it, drawn just after its side so the
  eaves cover it as they cover the wall. A wall's reads along it, on a soft plate over the door or the window; the roof's lies on the
  slope facing the eye (over both, folded at the ridge, from above), and the roof's and the floor's turn to read as upright as they can.
  A side seen nearly edge on shows none. The side the camera looks straight at, as a click on it leaves it (`facing`; the top and
  the bottom from any azimuth), keeps its name with the pointer elsewhere, as the ViewCube's does.
- **Its menu** (right click), as the ViewCube's: Go Home; Zoom to Fit; Perspective and Parallel (the `perspective` command; the project's
  only); Orient to View, by kind (Floor Plans, Ceiling Plans, Elevations, Sections, 3D Views: the core's `orient::targets`), which runs
  `orient_to_view` (the view turned to look as the other does and, for a plan, a section or an elevation square to the axes, its section
  box set round what that view shows) and glides there; the family's offers its own plans and elevations. View House or Navigation
  Triad (above). House Colors… opens a dialog
  with the roof's, the walls', the door's and the window's colour and Reset; Settings keeps them (`view_house` in `settings.json`).

`Orbit::input` makes the house's widget over the view's before the triad's, so a click, a drag or a right click on it is its own; what it
asks comes back in `Input::house`, `navigate` does the turns and the drags, and the view does the rest (`BimApp::house_asked`; the family's
in `family_3d`). The adaptive modelling view takes its clicks and draws it, without the drag or the menu.

Floor goes into sketch mode at once, in a plan as in 3D, as Revit's does (`set_tool`); its sketch's ribbon has Walls' Outline
(`walls_outline_panel`), which puts the outline the level's walls enclose, and its courtyards, in the sketch as lines to edit
(`floor_outline`): what the tool's one click inside the walls made before.

Unhide. Only Reveal Hidden Elements lets what a view hides be picked, so the Modify tab's View panel offers Unhide Element and Unhide Category (EU, VU) for a selection
`BimApp::hidden_selection` finds the active view hiding: the elements hidden one by one, and the categories hidden whole. They run `graphics` with `show_elements` or `show`
(`unhide_selection`), the selection stays, and with nothing of it hidden EU opens the Elements tab as before and VU says so.
The right-click menu offers the same two (`Action::UnhideElement`, `Action::UnhideCategory`), each only where it would bring something back.

Filter. While something is selected, every tab's Select panel has Filter (FF), and the funnel by the status bar's count opens it too
(`filter.rs`): Revit's Filter, the selection counted by category, each checked to keep or cleared to leave out, with Check All,
Check None and the total kept; OK keeps what is checked selected. Its Filter by list goes further: any parameter every selected
element has, which `selection::common` finds (the schedules' fields their categories share, Category first, Count left out; what
schedules aren't of, lines, regions, text, tags, grids and views, has its fields in `schedule::MORE`: a line's Line Style), and
the list becomes that parameter's values (`selection::groups`, as schedules show them, numbers by value, `(none)` last), to keep or
leave out the same way. The `filter_selection` command gives agents the same: the groups, the shared fields, and with `keep`, the ids kept.

Undo's list. The arrows beside Undo and Redo (`BimApp::steps_list`) list `Session::steps`, each a `Step` the core keeps with its
undo snapshot: the command's label and the elements it made and took away, by category, which `step_name` turns into Create Walls
or Delete Door (else the label). A click runs `undo` or `redo` with `count`.

Several projects and family documents can be open at once, in any order: `projects.rs` keeps each background project's session, view tabs, selection, undo history and autosave as an `OpenProject`, all sharing the window's one row of view tabs (`BimApp::tabs`, each tab remembering its owning project or family; a new, opened or sample project adds its tab rather than replacing the one in front, and family documents stay open across switches). A family's Load into Project asks which open project takes it when several are open. The row is always a single line: when tabs don't fit, a `•••` tab at the end lists the hidden tabs by name. Right-clicking a tab offers the Group Tabs checkbox: grouped, a project's tabs sit next to each other (reordered when grouping turns on) and new tabs open within their project's group; ungrouped, new tabs open last. In the floating layout each group is its own little card; in the compact layout groups are separated by a wider gap. Settings > User Interface > Tabs (`tabcolors.rs`) has the Enable colored tabs switch, the Group Tabs checkbox (also on a tab's right-click menu) and Tab Colors…, which opens the properties window of up to ten colours (Tab 1 Color, Tab 2 Color, …), each with its own switch; while on, the tabs of open projects and families are tinted in opening order with the colours turned on, and the choice is kept in `settings.json`. An untouched blank first project gives way to the first project opened or started, and closing a project's last tab closes the project (the last one goes back to the start page). Tabs. Ribbon and view tabs are pills (`tab_button_with`): the open one in the accent's soft tint, a contextual one solid green
when open and tinted green when not. A view's × is part of its tab (`tab_button_with`'s `room`). The ribbon's tab row stays one
line: when the tabs do not fit, chevrons at the row's edges scroll it by one tab (`‹`/`›`, from the left edge and before the
fold button, inactive at the end they point to), a `•••` button before the fold button lists the tabs not wholly in view in row
order, and the wheel over the row scrolls sideways (vertical wheel right/left, Shift+wheel and horizontal trackpads as they
come, consumed so the view below stays put). The active tab is scrolled minimally into view on any choice, shortcut,
contextual tab, plugin tab or resize, and a tab reached with Tab/Shift+Tab is brought into view and activated with Enter/Space.

**A mode's sign.** A mode that has to be finished or cancelled (a sketch, a toposolid's points, a ceiling's slopes, a dormer
cut) shows beyond its green tab (`mode_sign.rs`): the ribbon's ground takes a little of the tab's green (9 parts in a hundred
in a light look, half that in a dark one, a least rise on the plain black look's black), a thin frame in the tab's green runs
round the view, and the mode's name stands in the view's lower left corner, over the view's own. Edit Group keeps its own
thicker frame and banner.

**A tool's contextual tab.** A tool has a contextual tab only when it has something to show there (`BimApp::tool_tab`,
`context_tab`): a mode to finish (a sketch, a stair), panels of its own (a wall's Draw, a sweep's Placement), or the few
choices of a placing tool. A tool with none (Text, Tag, Section, Room, Level and the like) leaves the ribbon on the tab it was
started from, the next tool a click away, and the Options Bar alone names it. A small tool keeps the Modify tab's panels where
they are and adds its own after them (`tool_panels`; first, down the Tools palette, where the end is out of sight): Reference
Plane, Grid and Room Separator a Draw panel of Line and Pick Lines with its Offset (`draw.rs` `datum_panel`: Pick Lines lays
the line along a straight line, wall or grid, beside it by the Offset on the side clicked); Door, Window and Column Load Family
and Tag on Placement, the plan's Tag as You Draw tick for that kind (`tool_tab.rs`); the dimension tools the Annotate tab's
Dimension panel, so another kind is one click.

**A schedule's contextual tab.** A view may have one too: a schedule on screen brings up Modify Schedule/Quantities, by its own rules
([schedules](schedules.md#its-tab-on-the-ribbon)).

When every tab fits, there are no chevrons, no `•••`, no extra gap and no scroll offset; its position is ephemeral window state,
never kept in settings or the project. A tab taken out by its box in Edit Tools (`tabs_hidden`) is none of the row's: the `•••`
button, **More tabs**, lists only tabs scrolled out of view, and "hidden" is said only of a tab taken out. In Edit Tools the row
has every tab with its box, part of the tab's width, and the chevrons reach them all.

The look. `style.rs` holds the tokens: the palettes, light and dark, with a dark app bar; the
card frame (`style::card`: 8 px corners, a hairline border and a soft shadow, standing `GAP` off the edges it's told to); IBM Plex Sans
and Mono (`assets/fonts`, SIL OFL 1.1; built into the executable, so `NOTICE` names them with their versions and sha256 and every package
carries it and both OFL.txt, as `copy_docs` in `packaging/env.sh`, `bimcraft.wxs` and `portable.ps1` do: `tests/fonts.rs` checks), with
`style::semibold` for titles and tabs (the body's face until the window has loaded it, a frame after `apply`). The semibold face is a
family of its own, and egui does not fall back across families, so the fonts with the hanzi and the Hangul join every family in
`style::families` (`lang::use_cjk_font`), whatever language the window speaks. `BimApp::show` paints the active view's ground (`backdrop`) under everything, then the app bar (Home, File, the
Quick Access Toolbar and the title, light on dark, `style::on_app_bar`), and the ribbon, the Options Bar, the status bar and each docked
palette stack as cards, so the gaps between them read as the view going on beneath. A drawn view (a plan, a section, the 3D view, a
sheet) fills its pane from the top of the pane to its foot: its tabs float over its top left on a card of their own and the view control
bar over its bottom left, each drawn after the view in a child `Ui` that takes no room of it (`Ui::new_child`; `scope_builder` would
allocate it, and an auto-sized floating view window would grow a little every frame), so they are over it for the hand too. A schedule
keeps its tab strip, so its first rows aren't under the tabs. A plan or a section is fitted into what the two cards leave clear
(`Canvas::room`, `FLOATING_CARD`), the Options Bar comes below the tabs (`BimApp::tabs_foot`), and a palette docks along the view only below
them. Views also stand side by side in Split or Tile (`dock.rs`, `Arrange`), each in a window of its own with a header; a click
on a schedule row in an inactive window both activates that window and picks what the row lists, while any other click only
activates it. A pick made on a schedule row is applied once, after every view has drawn (`BimApp::pending_pick`), so the plan,
the section and the 3D view all show it in the same frame. The Options Bar (`BimApp::options_bar`) floats over the view's top left, an `Area` above it, while there's something on it (a
contextual tab's name, a tool's options): coming and going it takes no room, so the view never moves under a drag when a selection
fills it, and a click on it never reaches the view. While a sketch, a toposolid's points, Edit Group or a railing's Edit Hosts (Finish alone) is open it starts with Finish and Cancel
(`BimApp::mode_chips`) in the Tools palette's layout, where the palette's own pair moves with the list over it; under the ribbon it has them
only while the ribbon doesn't show its Mode panel (`mode_shown`). File > Settings > Layout picks Floating (the cards) or Compact (`BimApp::compact`, kept in `settings.json` as
`layout`): the same pieces flush to the edges and square, the view's tabs and its control bar strips above and below it, `style::gap` and `style::card` reading it each frame (`style::follow`, given the `Look` the user kept: Compact and the Light Canvas).
Text holds 4.5:1 and a focus ring or an icon 3:1 on what it sits on, in both themes (`style::tests` computes WCAG's ratio for every pair the
window draws): `accent` is for fills, strokes and the drawing, `accent_ink` for the accent as text, an icon or a focus ring
(`style::focus_ring`, which on the app bar is the bar's lettering colour), `on_context` for the open contextual tab's lettering. A new pair of
colours goes in that test.

Profiles. File > Settings > User Interface > Profile picks the interface the window wears (`style::Profile`, kept in `settings.json` as
`profile`, a name this version doesn't know read as the default): BIMCraft's own, the default, or Rev, the ribbon tool its users know.
They differ in where things are, never in what the window is drawn in: Rev has the ribbon where BIMCraft has the Tools palette (`BimApp::show`), Revit's
palette layout and names (`Docking::revit`, `Palette::label`), and Find as an icon among the app bar's. The cards, the colours, the dark
app bar with File on it, the pills of the ribbon's and the view's tabs, the Options Bar over the view and the Layout choice are one code path and one
palette in both, so a change to the look reaches both.
What's left of the difference is read in the frame through `style::rev()`, never a second copy of a widget. Rev copies a layout, never another program's pictures or
words: its icons are the ones `icons.rs` draws. `tests/profile.rs` drives it, and `tests/smallest.rs` runs the least window in both profiles and both layouts.

The [icon catalog preview](../icons/egui-catalog/preview.html) and its [A4 cut sheets](../icons/egui-catalog/cut-sheet.pdf) (the same page, printed)
cover every command in `Icon::ALL`. The desktop embeds the two SVGs named for each enum variant from `crates/ui-egui/assets/icons`.
Controls up to 19 points use the 16 px line drawing, in the button's ink. Larger controls use the 32 px master, in colour (`icons/colours.rs`):
three tones of the user's accent for what the tool is about, three greys with a little of the accent's hue for the rest of the object, a grey for
bare lines, and a near-black outline. A top face is the lightest of its three, a left face the middle one, a right face the darkest; in a flat icon the accent
goes on what the tool makes or changes. So a master is drawn only in the nine colours `MASTER`, `MASTER_LINE`, `MASTER_LETTERING` and `OUTLINE` name (a test reads every
file), and the frame's own colours take their place before it is rasterized: the icons follow the accent picked in Settings, the theme and the panels' colour. The accent's
lightness is held between two limits, so a very dark or pale one still gives three tones, and a line on the bare ribbon is stepped until it holds 3:1.
`icons::paint` picks the drawing by its size and fades a large one as much as the ink given is faded, which is how a disabled button's looks;
`icons::paint_inked` keeps the line drawing and the ink at any size, for an icon whose colour says something (a sketch's green Finish and red Cancel).
How to draw one, and who may: [icons](icons.md).

The title bar (`titlebar.rs`). On Windows and Linux the window draws its own (`BimApp::own_title_bar`, set by `main`, which opens
the window without the system's decorations): the app bar is the title bar. Its bare ground moves the window and a double-click
there maximizes or restores it (`titlebar::drag_area`, laid out before the bar's buttons so they keep their presses), Minimize,
Maximize (Restore Down when maximized) and Close sit flush in its right end (`caption_buttons`, 46 points each, Close red under the
pointer), and `titlebar::frame`, over everything, resizes the window from 4-point zones along its edges (`titlebar::EDGE`; corners twice as long,
winning where they meet) and draws a hairline round it; a maximized or full-screen window has neither. The zones sit over the window and win
the hit test, so they are as thin as the room each layout leaves round its controls (the app bar keeps 5 above its buttons, the cards stand off by
`GAP`, a Compact card 3), the top edge stops short of the caption buttons and the right edge starts under them (`titlebar::zones`, given
where `caption_buttons` put them this frame), and a Compact card docked right pads its scrollbar in by the same 4. The titlebar tests run in
the window's real geometry (`own` fills the window, with none of the margin `app()` keeps). Moving and resizing are the
system's (`StartDrag`, `BeginResize`), so Windows' snapping works, and Close is the system's Close, so unsaved work is asked about.
The start page has a slim bar of its own (`start_title_bar`). Settings > User Interface > Title bar asks for the system's instead
(`system_title_bar`, kept in `settings.json`, read by `main` before the window opens and switched at once with `Decorations`);
macOS keeps its own.

The least a window can be is `window::MIN_SIZE`, 900 by 560 points (`main` gives it as the window's minimum), and nothing runs under, over or
past anything else there (`tests/smallest.rs`, in the window's real geometry): the app bar's title sits between the quick access and the
caption buttons, in the window's middle if it fits there and cut short with an ellipsis if not; the ribbon's tab row scrolls with
its overflow chevrons, More tabs `•••` menu and wheel, the fold button stays in reach at its right, and a tab just picked (a
contextual tab comes last of all) is scrolled minimally into view; the Options Bar wraps to a second line, and a view's navigation bar
steps under it where a drop-down (which doesn't wrap) still reaches over it (`BimApp::nav_corner`); and a stack of palettes standing over another leaves it `dock::LAST_MIN`, so its last card never runs under the status bar,
even when the window was brought down from a taller one. Nothing is fitted to a size below that: the window is asked not to go there.

The ribbon's panels (`ribbon.rs`). A panel's name, under its tools, is a button (named `Build ▾` for screen readers) whose list
(`ribbon::list`) draws the same tools again as rows: `ribbon::listing` turns `big_button` and `small_button` into `list_row`. A tab too
wide for the window makes room from the right, on the last frame's widths (`ribbon::tab`, `ribbon::fits`): a panel hands its last tools
over to its list (`ribbon::handed_over`: counted, not drawn), and when one tool left isn't room enough it folds to one button that lists
them all, and the panel before it is asked; what still doesn't fit scrolls sideways. A panel drawn with `ribbon::yielding` is asked
first and hands over all but its first tool at most (the family document's Model and Datum, whose last tools are greyed, not in
BIMCraft yet), or all but the first few it names with `ribbon::yielding_past` (Room & Area keeps Room and Room Separator, so a
window too narrow for the area tools lists them and leaves every other panel as it was); one drawn with `ribbon::kept` is asked last, once every other has folded (the family document's Family Editor, Load
into Project). Once every panel has made what room it can, `ribbon::tab` asks no frame more. A tool that drops a list of choices down (Project
Units, Schedules, Duplicate View...) goes through `ribbon::choices`, never `Popup::menu` on its own button: egui keeps one
popup open, so a popup of a row's own closes the panel's list that holds the row, and with it itself. In a list the choices are a
submenu of the row; a request to open them at once (UN) opens the panel's list when the tool has no button, and waits for a tab's second
frame, since its first lays out every tool (`a_tool_with_choices_of_its_own_opens_them_from_a_panels_list`).

Keyboard Shortcuts. Manage > Shortcuts (or KS, or Ctrl+Shift+K) opens `shortcuts_window` (`shortcuts.rs`): every action in the registry
(`ui_actions` plus `engine::commands()`, and the old names kept as legacy actions), with the bindings it has. A binding is a chord
(`Ctrl+D`, `Ctrl+Shift+D`, `F8`) or a two-key sequence (`WA`, `MV`); an action may have several, and the dialog's chips add, edit and remove them.
Sequences are typed plainly, without Ctrl, as the user chose on 2026-11-15: `sequence_letters` takes the letters and digits out of the frame's
events (a key held with Ctrl, Alt or Cmd is never one of them), and `BimApp::sequences` feeds them to the registry's sequences. A letter that begins
no sequence is dropped, and one that begins one waits for the next (`SEQUENCE_WAIT`, two seconds) before it is forgotten. A combination with Ctrl runs
only when Keyboard Shortcuts assigned it (`action_for_chord`), at once and with no wait. Digits and a unit still make a typed length while a tool takes one,
and a letter typed after them is the length's too, so a length never becomes a sequence.
Bindings are read from `Event::Key`'s `physical_key`, never from `Event::Text`, so `Ctrl+D` and `Ctrl+В` are the same key and the two letters work on a
Russian layout; modifiers match exactly (`matches_exact`), so `Ctrl+Shift+D` never runs `Ctrl+D`. Ctrl+C, Ctrl+X and Ctrl+V stay the clipboard's
everywhere, on a view too, because egui-winit turns them into Copy, Cut and Paste events rather than key events. The family document's keys come the same way,
through `sequence_letters` (never while a text field has the keys), its two-letter actions are looked up in the same registry (`family_shortcut`), and its
Ctrl chords (Save, Save As, Find, Undo, Redo) are the registry's too (`family_shortcut_action`). The registry's actions have stable ids
(`cmd.move`, `ui.file.save_as`, `legacy.…`) and are saved in `settings.json` as `Settings::shortcuts` (`version`, `profile`, `bindings`), a full effective
set, so a default the user deleted does not creep back. Controls: All, Assigned, Without keys and Changed; category and profile; Import (`bks`, `txt`, `json`, Revit XML),
Export (`txt`/`json`), Help (Markdown) and Reset All. The text format is `action = binding`, one line per binding, `#` comments; the same parser reads the old
`{"WA": "Wall"}` JSON, `<Shortcut … Shortcuts="WA#W1"/>` and `WA - Wall` / `WA = Wall` lines. Import has a preview with line-numbered errors and conflicts,
replace and merge modes, and writes `shortcuts.bak` beside the settings before applying; Markdown is a read-only cheat sheet and is refused on import.
The BIMCraft profile keeps the Revit-style sequences and adds chords; Home is `Ctrl+D`, `Ctrl+U` is free, and the guides are
`F8` only. `F2` is the Project Browser's Rename, a fixed function key beside F8 that Keyboard Shortcuts does not configure. A text field keeps its letters but allows Save, Save As, Open, New, Find, Settings, Export PDF and Properties (Ctrl+P and Ctrl+1); dialogs and
menus keep all global bindings away. A key never carries Revit's name for a tool BIMCraft lacks (Sun Settings, Detail and Model Line, Split Face, Brace, Beam System,
Reference Plane, the duct tools): it waits for the tool.
`BimApp::keys` checks bindings before the tool's contextual keys, and a binding that finds nothing to run reports it in the status bar rather than falling through.
Tests: `tests/shortcuts_kept.rs` and the unit tests in `shortcuts.rs`. Match Properties (MA) is the `match_properties`
command; with one element selected the window remembers its type for the next one drawn, with several it gives the others of the first's category its type.
The user-facing format, the ЙЦУКЕН table and the migration are described in [`shortcuts.md`](shortcuts.md).

Annotation dialogs and draw tools. Manage > Annotation Settings lists Line Weights, Line Styles, Line Patterns (Line Styles on its
Patterns tab), Fill Patterns and Text Types. Text Types (`texttypes.rs`) is the project's text types list, its properties and Sample
preview, and New…, Duplicate…, Rename…, Delete and Duplicate Standard…; its read-only, list and width behaviour is in
[views and graphics](views-and-graphics.md). Fill Patterns (`fillpatterns.rs`, also Edit Type of a filled region) and Line Styles
(`linestyles.rs`) edit a draft of the project's entries and send it as one transaction: what is deleted and made again under its name is changed in
place, and renames go through `renames::plan`, which runs a chain from its end and a swap through a spare name (the core refuses a rename onto a name
that is taken). A draft keeps the entries the project held when it opened and is refused over a project that has changed since (an agent's command),
so Apply never undoes or deletes what the draft never saw. A blank or repeated name is refused in the dialog. What an import or an export says
(`note`) is said in the dialog, not in the status bar, which can lie over its buttons. A PAT file is read by the `import_fill_patterns` command on a scratch
project that holds the draft's names, so the command's keep or replace rule and its caps are the dialog's too (Replace imported by same name is the command's
`replace`); an export to a name without `.pat` does not write over a file of that name with `.pat`. The preview draws a type as the plan does, in the canvas colours.
The note belongs to the Patterns tab (the types do not show it), a file's patterns are told in the singular for one, and a left-out pattern is named with its reason (the
core's message without the pattern's name it begins with), each cut at a word. In a test a file dialog is answered through `dialog::BEGUN`; no system dialog opens.

A dialog that holds a long list (these two, Edit Type, and Line Styles) never runs off the window: the list, and a fill pattern's families open under it, scroll in
the height the window has left (`style::dialog_room`: the window's height less the dialog's frame, what is drawn above the list, and what is drawn under it, the notes
and the row of buttons), so OK, Cancel and Apply stay in reach down to the least window, and the note and the error are boxes that scroll (`style::boxed_text`). When a
fill pattern's families are open they share the room with the list, half each. Line pattern segments scroll in their separate creator. `tests/smallest.rs` opens each with forty of everything and a long
note at the least window and asks that every button lie inside it. The room is worked out from the heights of the rows, not measured after layout, so a label that wraps
in a language with long words can take a row or two more than it reserved: the dialog then scrolls a little instead of fitting exactly.

Manage > Technical Standards (`standards.rs`) shows a built-in standard (NBR, ISO, ANSI, EU, JIS, UA — DSTU B A.2.4-4:2009, VN — TCVN 5671 / 5570) as a preset that is read-only: its
tabs say what it sets, the badge says `Built-in — read-only`, and Duplicate… makes a copy of the project's, either from the preset or
from what the project draws now (Start from the project's current settings), and switches to it. A standard of the project's is
edited in the same tabs: Overview (region, governing body, references, description, projection, default units), Line Weights, Sheets &
Margins, Object Styles, and Dimensions & Annotations, with Save, Rename and Delete. The Ukrainian preset's Dimensions &
Annotations tab shows its dimension type, `UA – Level Head` (`±0.000`), `UA – Spot Elevation` (`+3.600` in a frame),
`UA – Section` (`1—1`), `UA – Elevation` (`А—А`), its `UA – 2.5` to `UA – 10.0` text types, its four annotation families and
`UA – Title Block` (DSTU form 3, 185 × 55 mm); the same tab edits the adopted type names and the title block in a copy. A banner says when the project's values differ from
the standard and offers Save as my standard (a copy of the drawing) or Adopt the standard. Line Weights, Object Styles, and the Spot
Elevation and Level Type Properties dialogs follow the same rule: under a built-in standard their fields are read-only and a
Duplicate Standard… button makes the copy; under one of the project's they edit it. Project units are never locked. The dialog applies a
standard with Adapt Line Weights, Adapt Object Styles and Adapt Project Units (on by default), as one
undo step; changing the standard's fields saves into the project too. Adopt Dimensions & Annotations is kept with the project: on, the
standard's dimension type is written into the project, every dimension already drawn takes it, a new one takes it by default, its
adopted level head and spot elevation come in and every level and spot elevation takes them, and Properties refuses another
dimension, level or spot type with a message saying to change the standard or turn it off; off, they are the project's again.
The Dimensions & Annotations tab edits the standard's dimension type with every setting a project dimension type has (and its
name), its adopted level head and spot elevation (and their names), each in a collapsible list, with a preview of the numbers each
draws. A standard owns one level head and one spot elevation: only that type is shown and edited here; other types of the project
stay the project's. The previews show a negative, a zero and a positive value. With the preset selector focused, Up and Down walk the presets
without changing the open tab; Escape closes the dialog and drops its unsaved edits, as Cancel does. Delete on the active standard
first switches to the one it is based on, then deletes it; a standard another is based on is still refused. Import… reads a
`.bimstd` file into the project as a standard of the project's and makes it active; Export… writes the selected one out.

The window is on one project, the `uid` of the model it was built on (`BimApp::project`): a model of another `uid` in the session's place (a script's or an embedder's
New or Open; the control port turns an agent's away, `bridge::REFUSED`) starts the window over (`reopened`), so a sketch or a dialog's draft of the old project cannot be
finished into the new one, and gives the new project a recovery copy of its own (`autosave_document`). The replaced project's own recovery copy is not asked about: it stays until the new project's first snapshot is written and is deleted then (`select_destination` retires it, `cleanup_retired_autosaves` removes it), where the old code wrote the new project over it; File > New asks about unsaved changes first and then retires the copy at once, and a copy found on disk and not yet answered (a candidate in the Recover dialog) is never deleted this way. Hover and selection are drawn in the canvas's palette, not the interface's (`canvas_pal`): on a light canvas inside a dark interface the dark palette's
blues were 2.5:1 on white; `style`'s tests keep the two told apart and 3:1 on the paper in `CANVAS_LIGHT`, and keep `LIGHT`'s tints as they were. A section's picture is drawn first and once a frame, and the drawing over it
(`render::section_over`) takes its regions' ink from that picture (`Cut::draw`), so a pan or a zoom costs one picture; a hover that changes along with the view draws it a
second time.

The Draw panel's tools leave nothing behind: `set_tool` drops Insulation and Revision Cloud (the Detail Line tool's) and the lines picked for Fillet Arc and
Trim/Extend (`forget_picks`), a sketch's picks are dropped when its lines change (`track_sketch`, once a frame), except an unchanged Multiple Trim boundary, and when it ends, and a shape's typed numbers are
dropped when the shape changes. A fillet that does not fit keeps its two lines picked and spends the digits; a click that sizes the arc clears them. A number of the
Options Bar that the shape in hand takes and cannot read (`options_error`) is red and makes nothing. A sketch keeps the lines as they were before each change
(`Sketch::track`), so Ctrl+Z takes back a fillet, a trim or a grip move whole; it belongs to the plan it began in, and the window comes back to that plan until Finish or
Cancel Edit Mode (`BimApp::sketch_plan`; a plan whose level was deleted is nowhere to come back to, and holds neither the window nor the tool: a view that cannot use the tool takes Modify, as for no sketch). egui draws a Dot (a dash of a hundredth of a millimetre) about a pixel and a half long, so it shows; `a_dot_of_a_hundredth_of_a_millimetre_still_draws_about_a_pixel_on_the_canvas`
fails if that changes.

Limits of the annotation stack, left as they are: the desktop has no group type rename, delete or edit (the `group_type` command does them), and a group taken
apart with Ungroup and made again with Create Group cannot take its old name (the core refuses a name in use), so what was placed from the old type does not follow;
detail groups and repeating details are placed in plans only; Properties' Group row is read only. Pick Lines and the polygons are Draw-panel tools that make
curves, not commands, so an agent draws the curves they would make. A sketch's Trim, Offset, Split, Fillet, Join, Vertex and Convert Spline (`sketch_modify` and its neighbours
in `draw.rs`) act on the sketch the window holds with the core's `draw` and `curves` functions and are not commands, so the CLI and MCP cannot reach them. The Align tool on a
pattern sends `align_pattern`, saying the core's refusal when it gives one. The patterns list is not virtualized: rows off the screen paint
no swatch, but each still lays out its widgets. A sketch's Ctrl+Z takes back at most the last 100 changes (`sketch::UNDO`); an older one is forgotten. The window tells a replaced project by its `uid`, so
`open` of the very file the window already holds, put in the session's place by a script or an embedder, is not noticed: the file keeps its `uid`, and a sketch or a dialog's draft survives it
(the core's `Session` counts its replacements in a private `resets`; a public reader of that count would let the window see this one too).

The Line Styles Patterns tab opens a separate Line Pattern Creator for New Pattern and Edit. Its preview uses the core
pattern geometry (including font outlines) and can follow a curve. The creator saves into the parent draft, with its own
Cancel, so OK/Apply remains one undoable Line Styles transaction. See [views and graphics](views-and-graphics.md) for the
seven segment kinds, paper units, text fitting and centerline semantics.

The following interaction details describe plan dimensions; [vertical drawing tools](#drawing-tools-in-sections-and-elevations)
have their own supported references and restrictions.

Annotate > Dimension has Aligned (DI) and Linear, and Angular, Radial, Diameter, Arc Length, Spot Elevation and Spot Slope small beside
them (`BimApp::dimension_panel`); Spot Slope (`Tool::SpotSlope`) runs `spot_slope` where a floor or a roof is clicked in a plan. Aligned and Linear are one tool, `Tool::Dimension(mode, refs)`: a click near an endpoint picks it before the line
it ends (`canvas::dimension_pick`), marked with a square; a click on a reference already picked takes it out, Backspace the last, and Esc starts the chain over; after two, a click away places the dimension the Options Bar's Place says (Auto,
Aligned, Horizontal, Vertical; Space steps them), drawn as it would be while the cursor moves. `Tool::Round(kind, picked)` is Radial, Diameter
and Arc Length; after its arc, Arc Length takes two ends on it to measure between (`dims::arc_point`), or a click places the whole arc's. A new dimension takes the type the Type Selector names, else its kind's (`dimtypes::dimension_type_for`); Edit Type on one opens
Dimension Type Properties (`dimtypes.rs`), and Properties edits its prefix, suffix, text above and below, Replace With Text and Equality Display.
With one element selected, the numbers of the dimensions that measure to it are drawn smaller in `accent_ink`; a click on one opens an empty
field (`canvas::dimension_highlights`), and Enter moves the selected element, the opposite reference staying (an equal chain's far end stays). A double click on a number, or a click on the Aa button over a selected dimension's numbers, opens Dimension Text for that segment
(`DimensionTextDialog`); a segment's Replace With Text beats its number, and an equal chain prints its type's Equality Text in every drawing while
its EQ control appears over the middle of the chain. Selected, an aligned or linear one shows
a padlock under each segment (open while the segment is free, shut while locked), which a click locks or unlocks, and the EQ over the chain, struck through until a click makes it
equal or not — its ends staying, the inner references spreading evenly; a value typed into an equal chain makes every segment it.
A lock and a segment's own text belong to the segment between the two references they were put between: `Lock::segment` and
`SegmentText::segment` count along the string, and `dims::renumber` counts them again after each command, before the locks are kept, when
a reference is deleted, added or moved past, or the string mirrored or turned about. With one of its two references gone, a lock or a text
goes, and the reply's `warning` names the dimension and `dimensions_lost` lists it, for the note over the views' corner (`dims::unlocked`); a command that would bring another reference between a locked two is refused. A
placed dimension's references are changed from the right-click menu's Edit Dimension References or the Modify tab's button (`dimension
{id, refs, at}`): a picked reference clicked is taken out, another face, axis or corner added, and Enter confirms. Each of a selected
straight wall's temporary dimensions has a dimension-line button under its number, seen with the pointer by it, that makes it a permanent
dimension on the references it shows, locking nothing; by the whole of a broken length, one makes the whole permanent and another the broken
one, as one dimension. It stands where the temporary one is, or as far off as it takes for its line and its numbers, at the view's scale, to
be clear of the wall and of those that meet it (`Model::dimension_room`, `Model::clear_along`). A temporary dimension the view has a
permanent one of (`Model::dimension_between`) keeps its grips alone; a length to type goes to the wall's other side. A length ends on the
faces of the walls that close it (a wall merely near it doesn't), so changing the permanent one moves that whole wall. Typing an unbroken
length resizes the wall by the difference through `wall_length`: both free ends or both joined ends move evenly, one joined moves its free
end alone. One that ends on the side of a wall that runs on, or a broken one, is shown and not typed. A dimension measured along one wall
resizes it wherever its references stand — side
faces, corner handles, end faces or a mix — the wall being nudged until the measured value is reached (`dimension_value`), so face
corners at joined ends no longer leave it short. Tab over a dimension chain steps through its segments, a click picks one, and Delete takes only that segment out
(`dimension_segment`): the chains either side stay on their own references, the left keeping the dimension and the right becoming a new one.
A dimension selected also offers Edit Dimension References on the Modify tab, as its right-click menu does: the lines and points it
measures to light up, and a click on a lit one takes it out; a click on another face, axis or corner adds it (faces are independent), a
click in the open confirms and leaves the edit (Enter, or Finish in the Options Bar, too), and Esc or the bar's Cancel cancels. The
dimension is drawn as it is so far, in place of the one it was. Over a wall a click takes the line Prefer names, or one the
dimension has where that lies under the pointer (`dimension_choice`). Tab over an element steps through its faces, axes and corners,
those the dimension has among them, highlighting the reference a click would bind or take out, while creating a chain or editing one
(`dimension_references`). In a floor or reflected ceiling plan, an aligned or linear dimension selected has two grips on each witness line
(`canvas/dimension_drag.rs`), and Prefer in the Options Bar. The filled one, on the dimension line, is what it measures to: dragged
(`retargets`), it goes to an element's end, midpoint or compatible edge, or over a wall to the line Prefer names, Tab stepping on to the
others while the button is down; clicked, it goes on to the next line of the same element (`Model::next_reference`), again and again while
the pointer stays: a wall's in the order they stand, its layers' too, as a temporary dimension's do (`Model::faces_after`). With the
pointer on it, the line it is on lights and is named, and Tab lights and names the next, which a click then takes; the pointer gone, or
Esc, forgets it (`placed_witness_tab`). Right-clicked, its menu has Delete Witness Line, where two others are left. The open one, where the witness line
starts, sets how far from what it measures that is (`Dimension::gaps`). A
locked, equal or pinned dimension and a group's (outside Edit Group) have no grips. The highlighted reference and the preview show the new measurement before release. While it is dragged the old dimension
isn't drawn (`Place::hide`). A grip under the pointer lights, and nothing under it; the equality button moves aside where it would
cover one (`dimension_eq_hint`). Dropping in empty space or
pressing Esc leaves the reference as it was. A midpoint follows its element as the element moves or changes size. A drag from
the dimension line between its witness grips still moves the line along its normal. In a 3D view, selected aligned dimensions
also show witness grips for retargeting to model vertices, edges or edge midpoints. They use snap coordinates in world space,
as newly placed 3D dimensions do.

In the app bar beside Settings, the AI button (`BimApp::agents_toggle`) is Settings > Agents' Let agents work on this project, for a
quick switch, and is lit while it is on. Finish and Cancel Edit Mode wear green and red, in any theme, through the palette's `context`
and `error` (`inked_button`). On the ribbon a sketch's tab reads as Revit's does, left to right: Mode first, Cancel Edit Mode over Finish
Edit Mode (`BimApp::mode_panel`, `sketch::mode_button`; in the Tools palette they keep their place at the list's end), then Draw, whose
shapes stand in a gallery five across and three down in a darker well, the rest two scroll arrows away (`ribbon::gallery`,
`Drawing::gallery_top`; a list shows them all). While Pick Walls is on, its options come to the ribbon as panels
(`BimApp::pick_walls_panels`, `pick_on_ribbon`) and leave the Options Bar: a soffit's and a floor's Set Offset (Extend Into Wall, which measures from the
core's face and not the finish's, and Offset), a roof footprint's Slope (Define Slope: whether the lines picked from now on, and the ones
selected, slope) and Create Roof (Extend Into Wall, Overhang, from the same face). Pick Roof Edges brings none. A sketched roof's lines are
its edges: Finish sends `overhang` 0 and the sketch's Options Bar has no Overhang of its own, Pick Walls' Overhang being what sets a line out
from its wall (the Roof tool that takes its outline from walls keeps its Overhang). A roof whose lines were all picked with one Overhang
is the exception, as Revit's: Finish sends the lines on their walls' faces and that Overhang as the roof's own (`picked_overhang`), so the
roof meets its walls at its base height and its eaves hang lower. Lines picked with overhangs that differ stay the roof's edges, at its
base height, and the status bar says so, until a roof's edges have overhangs of their own. A picked line run on to its neighbour's at a
corner is still its wall's pick (`forget_moved_picks`). In the Tools palette Pick Walls' options stay on the
Options Bar. A button's tooltip written as "Name: what it does" shows the name in bold over the description (`tooltip` in `lib.rs`); any
other tip shows as written. The Line Style lists show a sample of each style (`linestyles::style_row`): the Options Bar's, Properties', and the patterns of the
Line Styles dialog and Visibility/Graphics' dashes (`sample_row`). A padlock open is hollow with its shackle swung clear; shut, it is
filled; its tooltip says what it does. The Type Selector's list is as
wide as the selector, a long name cut short and whole in its tooltip; wall types show their layers by share and material
(`layer_bands`), and a curtain wall's type, which writes a `curtain` pattern (`curtain_type`), goes under its own heading.

**Edit roof pitches** in the selected footprint roof's Properties enters a pitch-only selection mode in plan/3D.
`roof_edges.rs` maps numbered eaves to their source planes, draws edge/plane outlines with the canvas palette in
both 3D painters, and shows an explicit selection count. Ctrl/Command-click toggles edges; Shift-click removes.
The ordinary whole-element hover/selection is suppressed. A table lists each sloping edge with its pitch and its plate offset;
clicking its row picks it, as does clicking the edge or its "Edge n" name in the view. Selected pitch and Selected plate offset
stage changes; all pending edge numbers are listed before Apply pitches sends one shared `modify` command. Cancel/Escape discards them. The mode ends on
another tool, unsupported view, external selection or model revision. Undo/Redo asks to Apply/Cancel first. Geometry
updates after Apply; Defines Slope there turns the picked edges' slopes off or on, and Edit Boundary changes the footprint.

Roof footprint pitches: selecting several sketch lines with Ctrl-click or a selection box shares Defines Slope and
Slope in Properties. Mixed definitions show an indeterminate checkbox (click enables all); differing overrides show
Varies. Edits change only those draft lines and Finish sends one `edit_boundary`; Cancel discards them. Overall roof Slope
shows the common effective pitch or Varies, ignoring upright gables. With individual pitches involved, entering a value
opens Roof slope change: keep individual pitches or apply to all defining edges, with actual before/after eave elevations
and movement in project units. The core's `roof_with_pitch` and `roof_eave_height` supply the preview, and Apply sends the
choice and explicit eave acknowledgment through `modify`. A project change invalidates the preview before it can apply.
Overall, selected-edge and sketch pitch fields accept an optional degree suffix as well as ratios and percentages.
They show full-precision degree text, preserving an unchanged angle through a focus/Enter cycle. Roof Area is net
sloped surface; Plan Area is its net projection, and Openings Area is measured on the surface, as in `quantities.md`.
Tests and capture switches: `tests/sketch.rs`, `BIMCRAFT_ROOF_MULTI_DUMP` and `BIMCRAFT_ROOF_CHOICE_DUMP`.

A spot elevation and a level draw their label in a type, chosen in the Type Selector: Edit Type in Properties (or the Project
Browser) opens Spot Elevation Type Properties or Level Type Properties (`leveltypes.rs`). The dialogs set the label's units
and places, its marker (`symbol`, `symbol_size`, a triangle, none, a rectangle or an annotation family) and its lettering, and
a level's `show_name`; a preview under them reads zero,
`+3.6` and `-0.45` as the type will, with the project's signs. The signs themselves stay in Manage > Project Units.

A section and an elevation draw their head in a type too, chosen in the Type Selector: Edit Type in Properties (or the
Project Browser) opens Section Type Properties or Elevation Type Properties (`sectiontypes.rs`). The dialogs set the marks at
a section's ends (`flag`, `tick`, `annotation_family`, `none`) or an elevation's mark (`circle_flag`, `arrow`,
`annotation_family`, `none`), the heading's label and text offset, its numbering (`manual`/`auto`, Arabic or Cyrillic upper,
prefix, suffix, separator and skipped letters) and its lettering; a preview shows the head. **Start Marker** and **End Marker**
each open **Heading Family (Start Marker)** and **Parameter Links (Start Marker)**, or the **End Marker** pair, when
`Annotation Family` is picked; otherwise those groups stay visible, greyed and untouchable. Elevation's **Marker** does the same
for its one **Heading Family**. Every dialog puts **Heading Family** right after **Marker**, then **Parameter Links**; **Family
Type** and **Family Offset** appear only once a family is chosen. A family puts an annotation in the head: each instance text
parameter is given an owner value (`Title ← {name}`, `Mark ← {number}`, `Name ← {name}`, `Elevation ← {value}`). Whether that family's text stays
horizontal when the mark turns is its own **Text Rotation** list in Family Category and Parameters: **Upright**, **Rotate with
Family** (flips a half-turn back) or **Follow Family**. `{number}` is the view's **Number** in Properties, or the next free one
when the type's numbering is Automatic. `section` and `elevation` take the type and number, and `elements`/`modify` give and take both with the
finished `heading_text`.

## The Site tab

`site/` draws the Site tab (Revit's Massing & Site): **Model Site** and **Modify Site**, the ground's tools ([the site](site.md#the-site-tab)), and **Context**. Import from OpenStreetMap opens the
area box (a distance round the site's place, or a box of degrees; its km² against the 25 km² cap, live) for `fetch_osm` (default and level
heights; the Overpass query it
will ask, live, with Copy), and Build Shell (`site/shell.rs`) runs `building_shell` on the selected masses (Storey height; Outer walls,
Floors at each storey, Roof, Doors at the entrances), a box saying what was made and the notes. **Indoor Plans** (`site/plans.rs`) fetches what is mapped inside the selected
buildings and runs `osm_floor_plans` ([OSM import](osm-import.md#floor-plans)), then shows the ground floor's plan. The box an import ends with offers both for what it made (Build Shell for These, Indoor Plans for These); with more buildings than Indoor Plans takes it says to select some instead. The fetch runs on a thread of its own
and comes back through the unchanged command ([geofetch](geofetch.md#the-site-tabs-context-tools)); while it runs the window's keys
wait. Where the project is on Earth is Manage > Location's ([coordinates](coordinates.md)): with no place, the area box says so and
Fetch is off. **Pick on Map** (`site/map.rs`), in the area box's box of degrees, opens OpenStreetMap's map (`GeoSource::tile`, two loader
threads, only the tiles in view; the credit in the corner): drag to draw the box (Move map turns a drag back into a move; the wheel pressed
or the right button always moves), wheel or double click to zoom about the pointer, Go to (a pair pasted from a map, or a link: `geo::places`). A building's
link (openstreetmap.org's, or the OSM Simple 3D Editor's) is looked up on a thread, its box drawn, and the area box then offers Only this building
(`only`). Examples lists places to try an import on (`places::EXAMPLES`). The site's place is
marked. With no fetcher or no tile, the map is its lines of latitude and longitude. The tests (`tests/site.rs`) use a fake fetcher.

## Pipes, ducts, cable trays and conduits

Their tools draw with fittings shown before the click: the elbow, tee or reducer the click would place is worked out by
the click's own command on a copy of the model (`routing::tools::preview`) and drawn as the run is. The Options Bar adds Size
(the type's routing preference's sizes), Slope (pipes), Inherit Elevation, Inherit Size and Tag on Placement. They draw in
plans, sections, elevations and the 3D view, on its active work plane (`route_draw.rs`;
[routing](routing.md#drawing-in-every-view)); ducts have the HVAC tab. A component's
connectors snap as connectors. A selected fitting shows Revit's `+` and `−`; Show Disconnects marks open ends; the Routing
panel of a selection holds Connect Into, Cap Open Ends, Reapply Type, Change Slope (its slope typed in the Options Bar) and
Routing Preferences; Type Properties has the type's System Type and insulation, Properties a pipe's Slope Arrow. The window's part
is `routing.rs`; what it does is in [routing](routing.md#the-desktop-drawing-with-fittings). Components selected with connectors offer Generate Layout,
a panel of its own that pages through the core's solutions over the plan and builds the one shown (`generate_layout.rs`;
[routing](routing.md#auto-routing-route-and-generate-layout)).

## Background grids

Each plan, section and elevation keeps its canvas grid in its `Graphics::background_grid`, saved with the project, copied
with independent view duplicates, and edited through the undoable `graphics` command. Reflected ceiling plans use their
plan key's graphics, like their scale and other view settings; dependent plans follow their parent's graphics.
The Graphics group in a view's instance properties has a Background Grids Edit… button. The grid menu beside Temporary
Hide/Isolate (the glasses) keeps Show grids, independent Main grid and Subgrid checkboxes, Grid snapping and Grid settings….
The editor uses a draft: Apply/OK save one undo step, Cancel discards unapplied changes. File > Settings has no grid page;
application settings files from the earlier global implementation no longer affect views.

View templates can control Background Grids as a group (`Group::BackgroundGrid`, JSON `background_grid`), for plans and
elevations and sections. New from This View copies the effective grid. View Templates has a Background Grids row whose Edit… opens
the grid editor on the template's draft (`open_template_background_grid`; its OK hands the grid back, the templates' OK sends it). Followers use the
template's values and gray out their instance Edit button, bottom menu grid settings and any open editor; removing template
control restores each view's own grid. The engine rejects bypasses through `graphics` and `modify` too.

`core::background_grid` owns the lattice geometry, shared by painting and snapping. Both lattices start at the fixed view
origin (0, 0), with one counter-clockwise rotation in degrees. Main spacing X/Y is entered in the project's actual units;
subgrid divisions X/Y divide that spacing independently. Each grid has its own colour and pen (0–16), with default colours [230,230,230] for main and [245,245,245] for subgrid,
following the project's line weights and the Thin Lines display toggle. Main lines take precedence over coincident subgrid lines.
Dense subgrids disappear below four screen pixels; main grids thin by whole multiples without moving the origin. Drawing
is bounded to 4096 lines. Section/elevation textures expose empty paper behind the model while retaining opaque model faces.
Grids are canvas aids; they do not create elements or appear in sheet/export drawings.

Grid snapping is a global application preference (`BimApp::grid_snapping`, saved as `Settings::grid_snapping`), available
in Manage > Snaps and the bottom grid menu. It is not part of view graphics or view templates: the checkbox stays editable
when a template controls the active view's grid, and changing it creates no project undo step. New/Open retain the setting.
It uses intersections of the active view's enabled subgrid, or main grid when the subgrid is disabled; with neither enabled,
there is nothing to snap to. Show grids only controls display: snapping can remain on while the grid is hidden. Object snaps, one-point snap overrides and Shift
constraints keep priority; grid snapping replaces the free-point fallback and automatic angle guides. Sections and
elevations snap annotation placement in their local horizontal/height coordinates. Model validation rejects invalid
spacing, divisions, pens or rotation, and commands roll back the whole edit.

## Placing and editing in the 3D view

Door (DR) and Window (WN) work in the 3D view (`orbit/openings.rs`): the wall under the cursor takes the opening where the cursor
is on it, the middle of its stretch of wall within the snap's reach, a door swinging into the side the cursor is on and a window
facing out of it (Space flips them, as in a plan), a window at its type's sill. Before the click its shadow shows there: the box it
would fill, as wide and tall as its type and as deep as the wall, drawn over the picture. Nothing is made again for it, so the view
never waits on the cursor and a click is never lost to a picture being made. The click runs `door` or `window`, one undo step.
In a section or an elevation they also set the height: [below](#doors-windows-and-components-in-sections-and-elevations).

Move (MV), Copy (CO), Rotate (RO) and Mirror (MM, DM) work there too (`orbit/tools3d.rs`), through the same handlers as a plan's
(`shift_selection`, `turn`, `reflect`). Their points are taken as the drawing tools take theirs, on the face under the cursor and
snapped as its level's plan snaps; on an upright face (a wall's side) the point of it at its own height. The second point stays on
the first's plane, and while it is wanted the selection's shadow shows where a click would leave it (each element's box, a wall's
outline, moved, turned or mirrored as the command would, drawn over the picture), with the length or the angle beside the cursor. Mirror - Pick Axis takes the line of
the wall, line or grid clicked.

Turned to a side with the triad (Front, Back, Left or Right: `tools3d::facing`), the view works on a plane facing it for now, as
an elevation does: through the camera's target, square to the way it looks, said in the view's corner. Move and Copy then take
their points on that plane, so what they move goes up and down as well as along (`move` and `copy` with `by: [dx, dy, dz]`), and
Level (LL) places a level at the height clicked, its line drawn across the view until then. Away from a side, Level takes the
height of the surface under the cursor. Orbited away, the view's own work plane is back.

Right-click > Change Base Level lists the levels for what is selected when everything selected stands on a level and has an
offset from it (`relevel::can_change_level`); the level picked runs `change_level`, which puts each on it where it stands: its
base offset takes up the difference, a top tied to a level stays tied. Doors, windows, hosted components and group members are
not offered it.

## Where each tool works

`tool_views.rs` has one table of the kinds of view each tool works in (`views`: plans and ceiling plans, sections and
elevations, the 3D view, drafting views, sheets), with no catch-all, so a new tool doesn't build until it says. Three things
read it: the status bar's prompt in a view the tool doesn't work in, a click there (`click_elsewhere`), which says the same and
leaves the tool in hand, and what opening another view leaves in hand: a tool that works there stays, its picks begun again,
and another gives way to Modify, the status bar saying where it works. `tests/tool_views.rs` tries every tool in every kind.

## Tools that pick by a view's camera

Wall: Sweep, Wall: Reveal, Roof: Fascia, Gutter and Downspout, the tools of Modify | Wall Sweeps and | Fascias, Door and Window take a place
on the model as the view's camera sees it, so they work alike in the 3D view and in sections and elevations. They have one entry,
`orbit/by_camera.rs`: a view gives it an `Aim` (the pointer's pixel, the surface under it, what the view shows, and how it sees,
the core's `view3d::Sight`) and it does the hover, the paint and the click. Modify's pick of a sweep, a fascia or a gutter goes
through it too, with `Tab` going on to its wall or roof. A tool added to it works in all of these views at once.

A section or an elevation offers only what it shows: an edge within its crop and depth, not behind its line, on a roof it doesn't
hide. Of eaves on one line the nearer is taken. One that looks away from the view, or is seen end on, isn't offered, and a click on it
says to use a view it faces. An eave hidden behind another roof or a wall is still offered, as in the 3D view.

The end grips of a sweep picked are dragged there too, on a wall whose face looks at the view: the end goes to where the pointer's
line of sight meets that face (`EndPath::on_line`), on a curved wall as well. `Esc` during the drag leaves the end where it was, the
sweep still picked. Add/Remove Walls lights the sweep where a click would run it, in the error colour where it would be taken off;
where that is the side of the wall a section or an elevation doesn't see, the click changes nothing and says so.

In a plan the tools of a sweep or a fascia already picked work the same way: Add/Remove Walls, Modify Returns and Add/Remove
Segments (`camera_hover_plan`, which looks straight down through `render::plan_camera`). What is picked stays picked from view to
view, and a plan lights it along the wall's face (`sweep_ends::plan_lines`) or the roof's edges, whether or not it draws it
(`paint_parts_in_plan`); the face a click would run the sweep along lights too, in the error colour where it would be taken off.
A new sweep isn't placed in a plan, which doesn't say how high it goes.

## Doors, windows and components in sections and elevations

Door and Window place on the wall under the cursor where it faces the view (`On::face`): on one seen end on, or that the section
cuts across, a click places nothing and says why. A click just off the wall, within the snap's reach of the shadow, still takes the
last place; farther off the shadow goes. Here they set the height too, which the core works out (`opening_heights::stand`)
and the command takes as `level` and `sill`. A door stands on the floor of the story the cursor is on, or of the one the wall
starts on where the wall is too low over it. A window's middle follows the cursor. Within the snap's reach it takes its type's
sill above the story, or the head or the sill of another door or window, whichever is nearer: one in the same wall, or in another
that no wall hides from the view. Between those its sill rounds to the snaps' step, a whole inch (a half, a quarter zoomed in)
in feet and inches; with Snaps Off it follows the cursor. It never leaves the wall. The shadow says the window's head and sill
heights, and a dashed line goes to the neighbour it is level with. The heights of a view's openings are kept until the model changes.

The Component tool places a work plane-based family there with Place on Face, on the face under the cursor (a dot marks where).
Any other component stands on what is under it, which a section doesn't say, so it is placed in a plan or a 3D view.

## Attach, Join Roofs and Paint in sections and elevations

Attach Top/Base and Join Roofs take what the view shows under the cursor, a cut line first, passing over what they don't take
(`pick_what` in `section.rs`); a click on nothing they take says so and the tool goes on. Paint and Remove Paint take the face
seen there, as in the 3D view: a wall's, floor's or roof's own, or one face of a component (`BimApp::paint_seen`). Where
the section cuts an element it shows no face, and a click there says so. The status bar says what was painted, and that only a 3D view
shows it where the material has no surface pattern. A click made before the picture is drawn with the last one's paint waits
for it. Paint started in another kind of view still opens the 3D view.

## Drawing tools in sections and elevations

Aligned/Linear Dimension picks levels, grids perpendicular to the view line, that view's detail-line references or endpoints, and the lines of the wall, floor, ceiling, column, door or window under the cursor that the view sees edge on: their tops and bottoms (a sill, a head, a slab's faces), and their faces, ends and jambs standing square to the view line (`drawing_plane::references`; issue 682), and a stair's flights and its least headroom. Pick references, then click away to place; Space cycles placement modes. Dimension types and instance text use the existing Properties controls. These dimensions follow their references but do not drive geometry, lock it or impose equality yet. Mesh silhouettes, oblique grids and datum display endpoints are not dimension references.

Detail Line draws in along/up coordinates with the existing Draw shapes (Pick Lines and Fillet are not yet available). Move uses a base and destination, Shift/Constrain and typed lengths. It moves annotations only within their owning view, straight-wall openings along the host and in height, unhosted non-adaptive components in world coordinates, and model groups along the view (a group stands on its level, so Move and Copy hold the pointer level with the base point). Before the click, the selection is shown where it would go: its silhouette from the section's picture (`Image::silhouette`) and its cut lines, a group's members for the group. Unsupported categories or motion off an opening's host refuse the whole command. Trim/Extend Corner and Single/Multiple work on the view's detail lines through the same core operations as plan tools. Failed Trim retains its first pick. Escape and view switching cancel partial input. Every tool there (Detail Line, Dimension, Move, Scale, Text, Spot Elevation and a
Filled Region's sketch) places its points through one snap, `BimApp::section_snap` over `drawing_plane::snap`: the view's own
detail lines, regions, notes, spots and dimensions, the levels and grids across it and the lines of the element under the cursor,
their ends, middles and crossings (a floor's top on a wall's face) and the nearest point on them, as Manage > Snaps says; else the
background grid when grid snapping is on; else the nearest step, as in a plan (`snap::step`).

Filled Region and Masking Region (FR) sketch in a section or an elevation too: the sketch lies on the view's drawing plane
(`sketch3d::Surface::of_view`), as Edit Profile's lies on a wall's face, and Finish makes the region in the view.

Each annotation tool makes what it makes in the view it is used in: a plan view's own (not its level's plan), a ceiling plan's own
(`ceiling`), a callout's own, a section's or an elevation's. `tests/annotation_views.rs` uses every tool in each kind of view and
checks where it landed.

Commands: `dimension {view, refs, at:[along,height], ...}` and `move {view, ids, by:[along,up]}`; all other mutations retain existing commands. A vertical dimension's `level` anchor is its view GUID, also stored in `view`. Format 21 prevents older readers from resolving it as a plan dimension or dropping it. Format 20 needs no data conversion.

Level (LL) places a level where the click is, its line across the view at the cursor's height until then; the Options Bar's
elevation and Create still work. Move takes levels too, up or down only, and what stands on them goes with them. Copy copies
what is selected as far along and up in the model as the view says (`copy` with a `dz`); a level is copied only up or down, as a
new level named after it (`Level 2` gives `Level 3`).

Other model creation/modification tools still use their supported plan/3D workflows. Copy/Paste is separate work. This does not claim arbitrary model editing, full reference snapping, dimension constraints or complete Revit parity in vertical views.

## Lengths in fields

A new length's box is `length::model` (`length.rs`), or `length::paper` for a size on a sheet (a text's height, a tick), which is in
inches in a feet project and in millimetres in any other; the Family Editor's are. Both show and take the project's units: `3' 6"`,
`3'-6 1/2"`, `3-1/2"`, `3/32`; what is typed is read on Enter or when the box is left, never key by key, and a box left as it was
keeps its value whole. `length::follow` tells them the open project's units each frame. A box that keeps its text as typed (the
Options Bar's Offset in the Family Editor) is tidied by `length::tidy` once it is left.

A dialog that fills a field from the model and reads every field back when OK or Apply is pressed (Type Properties, a room type's
offsets, a stair type's rules, Edit Pattern, a view range, Reinforce, a project parameter's value, a family's type parameters)
fills a length with `Units::field`, never `Units::length`. `length` is what drawings show, rounded (3 mm in metres is `0.00`), so
a field left alone would be read back as 0. In mm, cm and m, `field` is `length` while that reads back as the value, else the
value in mm with its unit (`3 mm`), which `Units::parse` reads. Inches and feet round to a sixteenth of an inch and a hundredth
of a foot by design, so `field` is `length` there. The Properties palette commits only when its text changes and shows
lengths with `with_unit`; angles show a degree sign and accept input with or without it.

A project also keeps how many places lengths show (`Model::decimals`, the `units` command's `decimals`; Manage > Project Units
lists them under the units): metres and feet 0 to 5, centimetres 0 to 4, millimetres 0 to 3; inches and feet-inches take 0 to 4 as fractions of an inch, from whole inches to sixteenths. None, and the fewest, are what drawings always showed. A change of units starts again at the fewest.
Rounding (`Model::rounding`, the `units` command's `rounding`) comes first: 1 rounds to the nearest 10, 2 to 100, 3 to 1000 in the
project's units. The Units page lists both as one choice: `10`, `100`, `1000` before the point, `1` whole, and `0.0`, `0.00`, …
after it; the unit is left out of those labels when Show units in values is off. A field whose value the rounding would change
says the value itself in mm, so a dialog that reads every field back keeps it.
Code that has a `Model` shows a length with `Model::length`, `Model::with_unit` and `Model::field`, which pass the places on;
`Units::length` is for code that has only the units (so it shows the fewest places), and dimension types and schedules take
the places as `DimensionType::length` and `schedule::shown_to` do. Typed lengths are read exactly whatever places are shown.

Type Properties additionally stages the raw value, initial text and edit state of native dimension fields, layer thicknesses,
room offsets and family type lengths (`OriginalLength` in `properties.rs`). An untouched field keeps its raw value, even when
imperial display rounds or the value is finer than the typed-input parser's 0.001 mm precision. An actual text edit uses that
parser, including deliberately retyping the same rounded text. The snapshot travels with a reordered layer; Apply refreshes it.
An unchanged Apply/OK skips the type command, so one Undo reaches the real edit. Validation and history still belong to the
existing `type`, `family` and `type_parameter` commands. Instance/project-parameter change-only controls retain their existing
paths. Family Editor, the separate stair-rule table and other dialogs are outside this bounded staging repair.

## Editing a view on its sheet

A double click on a floor plan, a section, an elevation, a detail or a drafting view placed on a sheet goes into it there (`onsheet.rs`), with no tab of its own opened.
Every tool then works as in the view's tab: `BimApp::sheet`, which the tools ask, is the view, and `BimApp::through` says the sheet
and the viewport it is seen through. What asks which tab is on screen instead (the tab row, the browser's highlight, tiled panes,
Co-Work's presence, what is saved as open) asks `BimApp::tab_sheet`. Nothing else should ask `through`.

- **No camera of its own.** Where the view shows is worked out from the paper's camera and `sheet::frame` each time it is asked
  (`Canvas::view`, `onsheet::Framed`); zooming, panning and Zoom to Fit move the paper. The view's own tab keeps its zoom.
- **As on paper.** It is drawn in the paper's colours, white or Dark Sheets' own, clipped to its viewport (`Canvas::clip`), and at the viewport's scale where
  that isn't the view's (`graphics::hold_at_scale`, on the model drawn, never the project's). A tool may still click past the frame:
  an uncropped view's frame grows to what is drawn, and the paper stays still ([views and graphics](views-and-graphics.md)).
- **The rest of the sheet** is the last whole drawing of it, at about a third of its strength, and can't be picked. The frame carries the
  view's name on a tab, which a viewport only selected doesn't, and the view control bar shows and changes the scale the view is placed at. An edit leaves it as it is
  until the hand has paused; then a worker draws it again, so no edit waits for a sheet. A section shows the sheet's picture of it until its own is made.
- **Finishing**: a double click outside the view with nothing in hand, Finish in the Options Bar, Finish Editing View in the
  right-click menu, or opening any other view. Esc never leaves: pressed once too often, the next drag would move the viewport.
  While a sketch, a
  group or a railing's hosts are open in the view, theirs is the only Finish. What was picked stays picked on coming out. Undo and Redo stay inside, and an undo that takes the viewport away comes back to the sheet.
- **In a tab instead**: Ctrl and a double click, or Open View in Its Own Tab in the right-click menu. 3D views,
  graphic schedules and views turned on their sheet open so for now.
- **A schedule's cells** (`schedgrid/placed.rs`) are typed in where the sheet draws them, in every block of a split one and only the
  rows this viewport has: `sheet::split::cells` gives the drawing and the cells of one layout. Picking, typing, copying, pasting and
  filling are the grid's own code, which both go through (`schedgrid::Cells`: where a cell stands); fields, sorting and filters stay
  in the schedule's tab. The totals and headings are no cells.

## A title block's labels

A click on a sheet's title block selects it; with it alone selected, a click on one of its labels types over the label
(`title_block_labels.rs`), so a double click does both. The labels that can be typed over are framed while it is selected, one
that says nothing yet too, and the one under the pointer is lit. The field stands over the label, as tall as its lettering where
that can be read, with a line under it saying what else the value changes; a label of several parameters has a field for each.
Enter or a click elsewhere writes through `title_block {sheet, values}`, one undo step, and a click on another label goes on to
that one; Shift+Enter starts a line where the value may have several, Tab goes to the label's next parameter and Escape leaves
it as it was. A value refused on Enter keeps the field open with the reason under it. A label worked out from the model (the
scale, the sheet count, the current revision) says so in the status bar and opens nothing. Opening another view writes first
(`BimApp::finish_label`).

## The selection and the right-click menu

The selection is the model's, not a view's: opening any view (a plan, a section, the 3D view, a sheet, a schedule) keeps it
(`BimApp::open_sheet`), each view shows it, and a schedule's rows (`schedule::Table::ids`, `elements` in the command's output)
highlight what's selected and pick what they list.
Every view has the right-click menu of `context.rs`: an item is an `Action`, offered by `context_items` and done by
`act`. **Override** opens a list of two: **Override Instance Layers** (`BimApp::instance_layers_window`), one wall's, floor's,
ceiling's, beam's or structural column's own layers from a phase on, its type left as it is, greyed out with the reason where
there can be none; and **Override Graphics** (EO), how the view on screen draws the selection.

**A double click on an element edits it** (`double_click.rs`), as Revit's does and as the button its contextual tab has for it, in
Modify. `BimApp::double_click_opens` says what for the one element the clicks picked: a group, Edit Group; a floor, a ceiling, a flat
roof, a shaft, a filled region, a framing system, a soffit or a toposolid, Edit Boundary (one that follows a room says its outline is
the room's); an extrusion roof or a straight, upright wall, Edit Profile (a wall in a plan asks for a view that looks at it first, Go
To View); a railing, Edit Path; a hedge, Edit Line; a sketched ramp, Edit Sketch; a dormer cut, Edit Dormer Cut; a door, a window, a
column or a component, its family in the Family Editor. A section or an elevation opens what it can edit (a group, a profile, a
family) and says to open a plan or the 3D view for the rest. A stair has no sketch to open and does nothing, nor does a double click
with Ctrl or Shift, on a part picked of an element (a sweep, a fascia, a mullion, a framing member, a railing's post), or on a tag.
Marks that open a view, notes, keynotes and dimension texts take theirs first.
Settings > Mouse and Trackpad > Double click turns it off, or for groups, sketches or families alone (`double_click::Edits`, kept in
`settings.json` as `double_click`, all on when the file doesn't say): a double click then only selects.

## Units in values and signs

**Manage > Project Units** (UN) opens Revit's dialog: a discipline (Common), a table of the kinds of value a project shows —
Length, Area, Volume, Angle, Slope, Mass Density, Time, Speed and Currency — each with the format it is shown in, and a format
dialog of its own for the row picked. Length takes its units, rounding and places; Area and Volume take their own square and
cubic units; Slope degrees or percent; Mass Density kg/m³ or lb/ft³; Time s, min or h; Speed m/s, km/h, ft/s or mph; Currency
its symbol. Every change is the `units` command's (`area`, `volume`, `slope`, `mass_density`, `time`, `speed`, `currency`), kept
with the project, and undone as one step. The dialog also holds the user's **Show units in values** (on by default); Settings
has no Units page. Signs are the project's, set in each Format dialog: **Show + for positive values**, **Show ± for zero**,
**Sign after the number** and **Text by the sign**. A dimensional value in Properties, in a component's parameters and in Family Types then reads the number and its unit
(`12.34 m²`, `3000 mm`, `30°`), and the field's name never carries the unit. A field still takes a value with or without it
(`3000`, `3000 mm`, `3.00 m`, `12.5 m²`). `Show units` is the user's and lives in `settings.json` (`show_units`), never in the
project, so saving and opening a project does not depend on it; signs are the project's. Each row's Format dialog has the
format's own options (`Show units in values`, `Show + for positive values`, `Show ± for zero`, `Sign after the number`,
`Text by the sign`, `Suppress trailing 0's`, `Suppress 0 feet`, `Use digit grouping`, `Suppress spaces`, `Unit symbol`), kept
with the project; every quantity's format has its own
`Rounding` (`10`, `100`, `1000`, `1`, `0.0`, `0.00`, …) and places after the point. `Suppress 0 feet` on Length is read by
dimensions too, in every view (`Model::dimension_length`): `0'-7"` is drawn `7"`, and `5'-0"` stays. The table's
`Decimal symbol/digit grouping` picks how numbers write their point and grouped thousands (`123,456,789.00`, `123.456.789,00`,
`123 456 789.00` or `123456789.00`). Fields that only commit on change keep `Units::field`'s exactness; read-only values use `Units::length_to` and the project's `Model::area` and
`Model::volume_shown`.

**Sign after the number** puts the sign after the value, and **Text by the sign** writes a mark outside the sign, as Dutch
elevations do: `P+3000` before the number, or `3000+P` above the datum once the sign follows it, `800-P` below it, and a
plain `0` at it. The project's own `Model::signs` (the `units`
command's `signs` parameter, because the printed drawing depends on them) win when set; with none, spot elevations and level
labels take the Length format's signs, else their own convention (`+3.600`, `±0.000` for a spot elevation, unsigned for a level
label), and fields take their quantity's format. Rounding comes before the sign (`-0.0004` m at three places is `±0.000`).
Changing them is one command, so Undo is one step.

## The welcome

The optional startup splash replays the house from the first page without reopening the setup dialog.
Settings → User Interface → Startup saves `show_animated_splash`, off by default. Only a new desktop launch
plays it. A click or Escape dismisses it for that launch. Benchmarks skip it.

A newcomer is met by six pages over the window (`welcome.rs`): what BIMCraft is, with links to the website, the wiki and its
contribution page; the layout; the colours; the preset (a discipline); the shortcuts and the orbit key; and where to change all of
it later. Next is the only button, the dots under the page go to any page, and the × closes it.

- **When:** the desktop's `main` opens it when there is no settings file (`settings::first_run`), never for `--bench`. A damaged file,
  or a folder that cannot be read, is not a newcomer's.
- **Live:** a pick changes the window at once, through what Settings uses (`change_profile`, `pick_theme`, `pick_discipline`), and the
  start page is put away until the end. Shortcuts follow the layout until the user picks a set.
- **In the main window**, undimmed (`popup::Modal::over_the_window`), never a window of its own as other dialogs are on the desktop:
  opened while the main window is still coming up, that one came out behind it on Linux.
- **What it leaves:** nothing is saved while it is open (`keep_settings`). Get started keeps the choices; the × (or Escape) puts back
  what the window had, the defaults. Either writes the settings file, changed or not, so it does not return. A window closed
  half-way has answered nothing, and meets the welcome again.
- **Its pictures** are drawn in code: the logo building itself (`house`, after `assets/app-icon/bimcraft.svg`), and the layouts and
  themes in small (`window`, in `style::palette`'s colours). The animation ends, so an idle welcome asks for no frames.
- **To look at it:** `BIMCRAFT_WELCOME_DUMP=<folder> cargo test -p bimcraft-ui-egui --lib welcome_screenshots`. To meet it again, move
  `settings.json` away.

## Benchmarking the window

`bimcraft --bench SCENARIO [--bench-out REPORT.json] [FILE]` runs a scenario on the real window and times every frame
(`bench.rs`): what a headless test measures is the core's work alone; this is what the user waits for, the frames the window
shows on its own thread, with the card, the workers and the compositor as they are. A scenario is a step a line:

```text
idle 2                       two seconds of frames with nothing asked
select wall                  every element of a category selected (`select 100003 100004`, those ids)
keys HH                      the letters typed, as a keyboard shortcut is
click 640 520                a primary click at that point of the window, in points (`rclick`, the secondary button)
hover 700 500                the pointer moved there, nothing pressed
open /path/tower.bimc        File > Open (a big file opens on a thread, with its progress box)
wait 900                     until nothing is being made (the open, a plan, the 3D scene) for five frames, at most 900 s
zoom in 8                    eight notches of the wheel over the middle of the view, a frame apart (`out` the other way)
pan 300 150 30               a middle-button drag, 300 px right and 150 down, over 30 frames
view 3d                      the default 3D view (`view plan`, the first plan)
orbit 60                     Shift and the middle button, 6 px a frame for 60 frames
screenshot /tmp/shot.png     the window as it shows now
command move {"ids": [100123], "by": [0, 10]}   a command run as the window runs one (an edit); `wait` then waits
                             for what it changed to be drawn again, the 3D view's picture of the new model included
quit
```

Each step prints a line on standard error (its time, its frames, the median, 95th percentile and longest frame, the memory
allocated) and the report has every frame's interval, and the frames whose surface wgpu couldn't give (`surface_failures`, per step
and in all: a swap chain that timed out). To measure a machine without a graphics card on one that has it, set `BIMCRAFT_SOFTWARE=1`,
and on Windows hold the process to two cores: `cmd /c start "" /affinity 3 bimcraft.exe --sample --bench bench.txt --bench-out out.json`. A benchmark sends nothing to the network. Every frame is drawn while it
runs, as if the user kept moving.

Run it where frames are presented: a locked or hidden window gets no frames from its compositor (Wayland withholds them), so
on a machine nobody is at, start a virtual one and point the window at it:

```sh
kwin_wayland --virtual --width 1920 --height 1080 --socket wayland-bench --no-lockscreen &
WAYLAND_DISPLAY=wayland-bench bimcraft --bench tower.scenario --bench-out run.json
```

The window still draws on the real card; only the presentation is virtual. To see where a slow frame goes, sample the window's
main thread while the scenario runs (`eu-stack -p PID`, which needs no privileges where `perf` does): the frames named in the
samples are the ones to fix. Measured with it on the annotated 100-storey tower (2026-11-14): [large projects](../large-project-files-todo.md).

## LuxCoreRender settings and render windows

File > Settings > Rendering (`settings.rs`, `Page::Rendering`) keeps the host's LuxCoreRender settings in
`settings.json` under `render.luxcore`: `console` (the `luxcoreconsole` path; empty searches `PATH` and standard
folders, and headless hosts also read `BIMCRAFT_LUXCORE_CONSOLE`), `last_console` (the last non-empty path the user
chose, restored into `console` on load if `console` was blanked by an older file or a rebuild), `keep_temp`, `threads`
(0 = auto), `max_triangles` (default 10,000,000) and `sun_latitude`/`sun_longitude` (55.75/37.62, used by `sun_sky`
when the project has no WGS84 position). The Rendering page belongs to the host and stays available even when no
plugin is loaded, so rebuilding or disabling a plugin never hides the console path or clears it; clearing the field
by hand leaves `last_console` for recovery on the next start, and **Forget path** clears both. Test calls `luxcore_render_info` and shows the version, engines,
OpenCL availability, device count and binary. The settings are mirrored into the session, whose `luxcore` jobs build
scenes from the current view, run
`luxcoreconsole` without a shell and remove their temporary folders when done (or on failure/cancel/session exit).

`ui-egui/src/luxcore.rs` polls `bimcraft_core::luxcore::ui_jobs` each frame: a new active job opens a native
progress dialog with phase, percentage, samples, elapsed time and Cancel (closing it leaves the render running),
while the status stays queryable through `luxcore_render_status`. A finished job with `open: true` opens a PNG
viewer with **Open Folder** and **Close**; failures show the error in the status bar and, if the progress dialog is
open, there with a button to Settings > Rendering. Headless/CLI/MCP hosts have no windows and use the commands alone.

In a plugin's modal list dialog (`plugin_dialogs`), an expanded row may also show a **Preview** picture under its form
(`preview_large`, up to 256×256 px in a 96×64 point box) beside the small 24 point thumbnail in the row's header. A
redrawn dialog that names `focus_row` keeps that row expanded with its unsaved form values and search text, so a
material preview button can refresh the swatch without resetting what the user typed.

## Compressed save

File > Settings > Files has **Compressed save** (a tick in the File menu too), off at first and kept in `settings.json`: on, Save
and Save As write the project as `save {compress: true}` does, its JSON in a zip (`bimcraft_core::bimc`), several times smaller
and slower to save and open, as the box says; off, plain JSON. Exports take no such choice, and Open reads either.


## Pick New Host

With one ordinary door/window selected, the contextual Modify tools and its right-click menu offer **Pick New Host**.
It is enabled in floor and ceiling plans for an unpinned, ungrouped opening in an ordinary straight wall, outside Edit Group.
The user points at another drawn wall, sees the opening preview and distances, then clicks once to commit. A nearby stretch
centre uses the existing origin-aware opening centre snap. The cursor places the family insertion point; the command's
`offset` also permits exact millimetre placement of that point from scripts;
after placement the existing temporary dimensions remain available. There is no new drag gesture or numeric preview editor.

The target must share the source wall's level and base elevation. Sill, type, instance values, mark and interior/exterior-relative
hand/facing settings are retained. A thicker wall reevaluates a family's Wall Thickness. Invalid fit or unsupported hosts show
why and make no edit. Curved/slanted/profiled/curtain/grouped hosts are unsupported. Sections/elevations/3D show the action disabled; switch to
a plan. Existing plan visibility/picking determines which wall can be targeted.

`rehost.rs` keeps the source GUID, active view and model snapshot for the pending pick. Hover validation runs `pick_new_host`
on a scratch session seeded from the checked snapshot; the live click runs it through `BimApp::exec`, so the UI, connected agents and Co-Work use the same
operation. Escape keeps the original opening selected and changes nothing. Switching views or an intervening model edit
cancels the pending pick. A successful click returns to Modify with the same element selected and adds one Undo step.
`tests/rehost.rs` drives discovery, clicking, cancellation and stale previews; `tests/control.rs` exercises the connected
command and invalidation of a pending user pick. Rehosting changes the model, not the family's definition or placement defaults.

One component of a work plane-based family has the same command, in plans, ceiling plans and the 3D view (disabled in sections
and elevations, and for a pinned or grouped one). In the 3D view the pointer's face is taken: a wall's side, the top or
underside of a floor, a ceiling or a roof, or a level by its line; the component itself and its nested parts are looked
through to the face behind them (`Scene::surface_past`), and a shadow of its box with a mark at its insertion point shows where a
click leaves it. In a plan it is a wall under the pointer, on the side nearer it and at the height the component has, else an
upright reference plane, else what Place on Face takes: the highest floor or roof, or in a ceiling plan the lowest ceiling.
With nothing there the click says so; it never puts the component on the level. The preview reads `rehost::placed`, which the
command runs, so both agree; what only the whole model's check refuses (a locked dimension) is said on the click. Escape,
another view, another selection and another edit give the pick up; turning a camera view, which writes its camera to the
model, doesn't (`BimApp::write_camera`).

## Project templates

A project template is a `.bimt`: the same content as a `.bimc`. The core's `open` reads one (or any project given
`as_template: true`) and lets the file go: the session has no path, its undo history is empty, and the reply says `template:
true`, so Save asks where to put the new project and the template is never written over. `save` of a `.bimt` writes a template
and leaves the session's path as it was: the project still saves to its own file.

New Project (File > New > Project, Ctrl+N, the start page's New Project) shows a popup first (`project_templates.rs`,
`BimApp::new_project_window`): the templates by file name (with their folder when two share one), the first `MAX_SHOWN` (10)
of the list, a line saying how many more Settings holds, then **Empty Project** (`Pending::New`, the empty project New always
made) and **Browse…** (the system's dialog, `.bimt` only). A template picked goes through `guard` as `Pending::Template`, so
unsaved changes are asked about first; `open_template` opens it, and one that is gone is said and taken off the list. A template
opened (Browse…, Open, the system's open event) or saved is put first on the list when it isn't on it already, so New shows it;
one already listed keeps its place. Templates are not added to Open Recent.

The popup takes the keyboard while it is open: Empty Project is its default button and is focused when the popup opens, so Enter
starts an empty project; Tab and Shift+Tab move to the templates, Browse… and Cancel, and Enter activates the one focused;
Escape cancels. No window shortcut acts behind it.

The list is the user's, not a project's: `templates.json` beside `recent.json` in the configuration folder (`Templates::load`
reads it kindly, capped at `MAX_KEPT` entries and 256 KiB; a window made in a test keeps none until `keep_templates_in`).
Settings > Templates (`Page::Templates`) shows all of it, a line under the tenth marking those New doesn't list, a template
whose file is gone marked "(not found)", and Add… (at the end), Remove (the entry, never the file), Move Up and Move Down.

File > Save As is a submenu, as Revit's: **Project…** (Ctrl+Shift+S, as before) and **Template…**, which asks for a `.bimt` and
lists it. A `.bimt` typed in the project's dialog saves a template the same way, and what waited on the save (closing, New)
waits on, the project still being unsaved.

## Finishing and repeating tools

Place Wall Sweep, Place Fascia and Place Gutter end as Revit's do (checked in Revit 2027,
`bimcraft-contribution/interactions/gap-list.md`): a click on nothing pickable places nothing and goes back to Modify
(`BimApp::finish_placing`), and the sweep's aim is dropped as soon as the pointer leaves every wall, so it never lands on the
last wall hovered. The first `Esc` ends the run being placed (`fascia_current`, `gutter_current`, the sweep's held height)
and keeps the tool; the next one leaves it.

A placing tool started (one with a `Place …` or `Create …` contextual tab, `BimApp::place_title`) goes first in
`recent_tools`, once, at most five. The view's right-click menu offers `Repeat [Place Wall]` and `Recent Commands`, its list
newest first, and `Enter` in Modify with nothing selected, Tab-lit or typed starts the last tool again, as Revit's Repeat.
Inside a sketch neither is offered.

## The pointer of a tool

Over a view, the pointer says which tool is in hand (`cursor.rs` in `crates/ui-egui`). There are four:

- **Modify**: the system's arrow, bare.
- **A tool with a symbol of its own** (Wall, Door, Window, Component, Move, Copy, Rotate, Dimension, Align, Trim, Tag,
  Fascia, Gutter, Paint, Text and most others): the system's arrow, and the tool's own small icon (its button's, 16
  points) below and to the right of it, in the view's ink with a rim of the view's ground round its lines, so it reads
  over a drawing. File > Settings > User Interface > Pointer turns the symbols off.
- **A tool a symbol would only repeat, or that has none**: a crosshair open at its middle, with a dot at the point that
  clicks, alone. It is the sign that a tool is ready where what the tool draws is itself the symbol: a view's mark
  (Section, Elevation, Detail View, Camera), a datum (Level, Grid, Reference Plane, Scope Box), a line (Detail Line, a
  sketch's lines, Room Separator), a spot, Measure, and the tools that place a legend, a table or a north arrow.
- **A tool that cuts** (Split, a wall sweep's Modify Returns): a craft knife leaning up and to the right, alone, the tip
  of its blade the point that clicks. A new cutting tool takes it too.

The arrow is the system's own, so it differs from one system to the next and moves with the hand. The crosshair and the
knife are pictures of ours, drawn in code (`cursor/image.rs`: black with a white rim, so one picture reads on a light and
a dark view) and handed to the system as real cursors (`Context::set_cursor_image`), so they too move with the hand and
never a frame behind, and are the same on Windows, macOS and Linux. A picture is drawn once for each screen scale and
kept. Windows and X11 show a cursor's pixels as they are, so there it is drawn at the screen's scale; macOS sizes a
cursor in points from the one picture, so there it is drawn at 1 and is soft on a Retina screen; Wayland divides the
picture by the window's scale, so the first rule holds there too. Where a window cannot take a picture (a floating view
in a window of its own) the system's crosshair stands in. A tool's symbol is painted by the window beside the arrow, so
it follows the arrow a frame behind. In a split or tiled window only the active view sets the pointer; the start page
and a family's views show none, the window taking any picture back at the start of each frame.

Every tool is named in one list, `cursor::of`, which has no catch-all: a new `Tool` does not compile until it says
`Symbol` with its icon, `Cross` or `Knife`. `BimApp::show_tool_cursor` runs once the active view has drawn, and only
where the view itself left the cursor alone: over a grip, a flip arrow or a camera's handle the view's own cursor stays
and no symbol is drawn, since a click there is not the tool's. Off the view, over a palette or a dialog, the pointer is
the window's own. The symbol is drawn on a layer over the view, a few lines a frame; it rebuilds nothing of the view.

Not covered yet: the Family Editor's views, which hold their tools apart from `Tool`; and the pictures have not been
tried on Wayland, where the scale a cursor's picture is shown at is the compositor's.

## A column's or a beam's type

Type Properties for a column's or a beam's type (`membertype.rs`, held by `TypeDialog::member`) starts with **Kind**:
Rectangular or Circular, Standard Steel Section, or Custom Family ([the kinds](structure-and-mep.md#columns-and-beams-types-three-kinds-and-segments)).
Its **segments** are edited as a wall's layers are, with the same grips (`row_grips.rs`, which both tables use): a row each with a
grip that drags it to another place, a name, what its section is, a length and a cross; between two rows a plus puts a new one
there, and Add Segment puts one after the one picked. A column's rows stand as the column does, its top segment first; a beam's run
from its start. The last segment (a column's top one, a beam's at its end) takes what the others leave.

A column's dialog is wider (`membertype::BESIDE`), for the column drawn standing beside the parameters, as slender as it is but
never a thread. A beam's drawing lies over its rows, beside the section of the segment picked. A segment and its row light together,
and a click on either picks it. Of several segments, the one picked has the rows under the table, its own Kind first (Selected
Segment); of one, the type's Kind is the first row of all. Custom Family takes the place of them all.

A steel segment is picked by **Series** and **Size** from the region the structural building code offers, shown over them, or from
Project Sections, the project's own. One of another region keeps its series in the list. A section in no list is shown as Custom
and kept; a width or a depth typed over a listed size makes it one.

**Building Codes > Structural > Steel Sections** (`codes/steel.rs`) picks the region and holds the project's own sections: a row
each with a name and a shape, the one picked drawn under them beside its sizes. Types made of one follow it when it changes there.

A stacked element's Properties have the group **Segments** (`BimApp::member_segments`): each one's length and, for a column, what
its top is held to: By Type, Unconnected with a height, or a level with an offset.

Under it is how the element itself stands (`membershape.rs`, `BimApp::member_shape`; nothing for a family's). A column's group
**Slant and End Cuts** has Angle from Vertical, Slant Direction once it leans, Base Cut and Top Cut; a beam's **Slope, Curve and End
Cuts** has Slope Angle (which sets the end's level offset), Beam Line (Straight, Curved in Plan, Arched) with its Arc Angle, Start Cut
and End Cut. A cut is Level or Vertical, Perpendicular to Centerline, or At an Angle, whose two angles then have rows. What each does:
[structure and MEP](structure-and-mep.md#slanted-columns-curved-and-sloped-beams-and-end-cuts).
