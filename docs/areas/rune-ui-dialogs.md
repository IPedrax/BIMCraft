# The Rune UI: dialogs, command forms and settings

The dialogs half of the port in [the Rune UI](rune-ui.md) (stage 4 and the rest of stage 2), built on `IPedrax-Test/Rune-GUI-dialogs`
beside the plan tools and the other views. egui's dialogs stay the reference for behaviour (`crates/ui-egui`, untouched). The notes for
the crate are in [crates/ui-rune/CLAUDE.md](../../crates/ui-rune/CLAUDE.md).

## Piece 1: the generic command form, and Find

Every command in `engine::commands()` (282 of them) has an id, a Revit-style shortcut, a params doc written for agents and a JSON `run`.
Instead of one dialog written by hand for each, the dialog is made from that table: a command's doc is read as typed fields, what a
person types is read back as the JSON the command takes, and `Session::execute` runs it. The 18,000 lines of egui's manage dialogs are
the later, hand-built forms (Type Properties, Materials, Parameters: pieces 3 and on) for the commands where a generated form is not
enough; the generated one covers all the rest from the first day.

| Module | What it owns | Tests |
|---|---|---|
| `forms.rs` | the schema layer, pure: `Form::of(&Command)` reads the doc's leading `{…}` into `Field`s (`Kind`: number, text, id, ids, point, points, strings, choice, bool, any), `Form::params` reads the typed text back as JSON | 10, one of them a sweep over every command |
| `finder.rs` | Find, pure: the tools, the commands (by label, id, shortcut and menu) and the levels that have every word typed, best label first, 12 at most | 4 |
| `app/dialogs.rs` | the dialogs' state (`Dialogs` on `App`) and handlers: `toggle_find`, `pick_found`, `open_command`, `choose`, `run_form` | 8, no window |
| `ui/dialog.rs`, `ui/find.rs` | the two modal dialogs, as the kit's `Dialog`, `TextInput` and `Select` | 7, Rune's headless `Runtime` (`ui/dialog_tests.rs`) |

**How a doc is read.** The doc is prose that starts with a group: `{path, as_template?}`, `{at: [x,y], angle?: degrees, justify?:
top|centre|bottom}`. Each item is a field; a name with `?` is optional, anything else is required, and `a | b` names alternatives (none
of them required). What follows the colon decides the kind: `[x,y]` or `[x, y, z]` a point, `[[x,y],…]` a list of points, `[id,…]` ids,
`[name,…]` texts, `a|b|c` a choice (a select), `true|false` or `bool` a yes or no (a select too: unset, yes, no), a number a number box
that starts from that default (`storeys?: 20`), `degrees` or `mm` a number. A few names say more when the doc does not (`id`, `ids`,
`at`, `points`, `closed`, `name`, `height`, `angle`…). Everything else is `Kind::Any`: JSON when the text parses as JSON, else the text.
That is also why a name that reads as a number is never turned into one for a `Text` field (`name`, `rename`, `like`…), and why
`level`, `view`, `host` and `type` (a name or an id) stay `Any`.

A reading that cannot be sure gives a less typed field and never fails. A `…` item (`{id | ids: [id,…], …fields}`) or an item that is no
field's name turns on a box for more parameters, a JSON object merged under the typed fields; a doc with no leading group at all is that
box and nothing else. The sweep test checks that every command has a way to give its parameters, that no field name is repeated, that a
form filled with what each kind reads comes out as an object with every field, and that hostile text in every field is an error or a
value and never a panic. The reading of the first 150 docs was checked by eye in the design: the places it is loose are the quoted
alternatives (`name | "Solid"` is `Any`), a choice whose words are prose (`Any`), and a list of lists of lists (`Any`).

**Caps.** A number is finite and at most 1e12; a coordinate at most `MAX_COORD` (1e9); a list at most 10,000 items and a points list
`MAX_POINTS`; a text 10,000 characters; JSON a MiB (and parsed with serde_json's depth limit, so deeply nested text is text, not a
crash); an id 100 characters. A reply or a refusal is cut before it is shown (4,000 and 2,000 characters).

**The dialog.** `Dialog::new` over the kit, `fit` and a scrolling body of rows (the name, with `*` when required, and the control), the
prose of the doc above them, then the error and the reply, then Close and Run. Enter in a text box runs. A refusal, whether the form's
(`elevation is required`) or the core's, is shown inside the dialog and never in the status bar, where it could sit under a modal's
buttons; what the command replied is shown there too, as JSON, and the dialog stays open, so a query's answer can be read and a
command run again. A command that replaces the project (`engine::REPLACES`) starts the view again, as Open does. The form is
millimetres and degrees as the commands are: a project's units (`Units::parse`) are not applied by the generic form, only by the
dialogs that are written by hand.

**Find.** Ctrl+K (or the Find button on the top bar) opens a field and the rows under it; the arrow keys move, Enter or a press takes a
row, Escape or a press outside closes it. A tool is put in hand through `App::set_tool` (and left there when it already is), a command
opens its form, a level shows its plan. While a dialog is open the window's own keys (Delete, Ctrl+Z, Tab) are not read, so a key typed
in a field cannot delete the selection under it. egui's Find also lists the plugins' functions and the family document's own commands:
not here yet. The Revit shortcuts are matched as text (typing `WA` finds Wall) but are not bound to keys: they wait for the shared
registry.

**Words.** The dialogs' own messages are first written in this crate, and `cargo i18n` does not read it, so they show in English until
the tool learns this folder: Find, Close, Run, yes, no, More parameters, Find a tool, a view or a command, Nothing by that name, Tool, View, A
JSON object, like {"key": 1}. The form's errors (`elevation is required`) are English, as the Properties panel's are. A command's label is
the core's own, so it is translated where the core's catalog is.

**Not done.** Command-specific controls (a level picker where the doc says a level, a material picker, a file dialog for a `path`);
the form does not learn a command's parameters from the model (the types a family has, for example); undo and redo are the same
commands as any, not the top bar's buttons; the Find list does not show the keys a command is bound to.

## Piece 2: settings.json, the window's size, and the Settings dialog

| Module | What it owns | Tests |
|---|---|---|
| `settings.rs` | the user's `settings.json`, pure and the file's IO: `Settings` (language, theme, profile, window), read kindly, written atomically, `default_path()` beside the favorites | 4, in a folder of their own |
| `app/settings.rs` | the state (`Prefs` on `App`, the Settings dialog in `Dialogs`) and handlers: `use_settings`, `set_language`, `set_theme`, `set_profile`, `set_units`, the window's size kept once it has held still | 7, no window |
| `ui/settings.rs` | the dialog: four selects (language, units, theme, profile) and a Project Information button | 4, Rune's headless `Runtime` |

**The file.** It is the file the egui app keeps (`settings::beside` the favorites: `favorites::default_path()` with the file name
`settings.json`), and the four keys have the same names and values there (`language`: a catalog code; `theme`: `dark`, `light` or
`system`; `profile`: `bimcraft` or `rev`; `window`: `width`, `height`, `maximized`), so a choice made in either UI shows in both. This UI
reads that file as JSON, sets its four keys and writes the whole of it back, so every key it does not know (shortcuts, the assistant's,
colours: a hundred) is left as it was. The egui app writes its whole struct, so a key only this UI added would be dropped by it, and
this UI adds none. A missing, damaged or over-large (1 MiB) file is the defaults; a key it cannot read keeps what it was; a write goes
through `settings.json.new` and a rename. A test holds each of those. The file is read once, at the window's start (`lib.rs`'s `start`,
`size`); tests never reach the real one (`App::use_settings` takes a path, and the tests give it a folder of their own).

**What each choice does.** Language: `lang::set`, at once and at start; the dialog lists the thirteen catalogs in their own words.
Theme: `Dark`, `Light` or `System`, which draws dark because this front end cannot ask the system yet; `tok::theme` and the kit's
palette follow it (`App::dark`), so every panel that takes the theme does, and the plan's own drawing (the core's colours) does not
change. Profile: BIMCraft's palette or Rev's ribbon, unless the arguments asked (`--rev`, `--bimcraft` win over the file). Units: the
*project's* (`Model::units`), so it goes through the core's `units` command and into the project's file, not into `settings.json`; the
core's refusal is said in the dialog. Manage > Project Information is the command `project_info` as the generic form (it has every
field the command takes, none of egui's tabs).

**The window.** The size is read from the file when the window opens (`AppSpec::size`, held to 300 to 16,000 points) and kept again
once it has held still for half a second (the window's root reports its layout: `on_layout`; `ui::poll` writes it). Only the size is
kept, as in egui (Wayland tells an app no place). Maximized is applied at start (`rune::App::maximized`) and kept as the poll reads it of the window (round 7). Not done: a window too big
for a smaller screen is not brought within it (Rune does not say the monitor's size), and the place.

**Keys.** Ctrl+K is Find and Ctrl+, is Settings (both also buttons on the top bar, and Settings is in Find). The Revit shortcuts wait
for the shared registry.

**Words.** Written first here, so English until the tool learns this folder: Settings (in the catalogs already), Language, Units,
Theme, Profile, Dark, Light, Project Information and Close are in them (egui's), so those show translated; System, BIMCraft, Rev and Dialog
may not be.

## Piece 3: Type Properties

| Module | What it owns | Tests |
|---|---|---|
| `typeprops.rs` | the project's types as a form, pure: `all(&Model)` (every type of `Model::types` with its fields as a file writes them, the runs by their own categories), `of_element`, `fields`, `changes` | 3 |
| `app/types.rs` | the state (`TypeDialog` in `Dialogs`) and handlers: `open_type`, `open_type_of_selection`, `switch_type`, `apply_type` | 3, no window |
| `ui/types.rs` | the dialog: the type's name in a select of its category's types, its scalar fields in boxes, the rest as rows, Apply | 2, in `ui/dialog_tests.rs` |

The Properties panel's Edit Type button (and Find, "Type Properties") opens the dialog on the type of the selected element. There is
no per-category code: `Model::types` is written as JSON (the same JSON a project file holds), so a category's types are whatever the
core has (walls, floors, doors, windows, columns, roofs, ceilings, railings, rooms, the runs, curtain panels, framing types…), a type's
fields are its JSON object, and the scalars among them (numbers, text, yes or no: `props::editable`) are typed; layers and the other
structures are shown as rows and left to the commands made for them. Apply sends one `type {category, name, …}` with only the fields
that differ (numbers compared by value, so `200` typed is the `200.0` the type has), which "creates the type, or changes it everywhere it's used";
the dialog then shows the type as the project now holds it. A field that is no number, or a refusal of the core (a type's field the
`type` command does not take under that name), is said under the rows. A type is not renamed, duplicated or deleted here: those are
`rename_type`, `type` with `name` and `delete_type`, which Find opens as the generic form.

**Not done in this piece.** (Materials and Parameters were done in round 2: they are library managers.) A
layer editor for compound types; a picker for a field that names another type or a material; units in the boxes (millimetres, as the
type is held); the Type Properties of a family's types.

## Where it stands, and what piece 4 needs

Pieces 1 to 3 are on `IPedrax-Test/Rune-GUI-dialogs` with the Rune UI checks green on Linux, Windows and macOS (run 45652167699 at
938f8e7ef: fmt, clippy, 130 or so tests, the layout guard, and the two no-card measure jobs). The first run of piece 1 alone (45638982950)
had 4 failing UI tests: a dialog opens on a spring, so a press at once finds it still opening, and `rt.frame(0.0)` does not move the clock;
the dialog tests settle the clock before each press (as the kit's own dialog tests do).

**Piece 4, docking and tabs (`SplitView`, `TabStrip`), is not started, on purpose.** `SplitView` is an element that holds the sidebar,
the middle and the inspector, so using it puts a wrapper around the plan canvas, which is the one thing `rune-ui.md` records as having
doubled Linux's wheel cost (the wrapper alone, doing nothing, with `Exact` camera). It needs a measurement run on both machines before
it lands, and it edits the shared window layout in `ui/mod.rs` that the tools and views branches also change. A smaller step that
carries no such risk is `TabStrip` for the right-hand column (Properties and Levels as tabs), which does not wrap the plan.

**Run the Rune UI checks for this branch** with `gh workflow run rune-ui.yml --ref IPedrax-Test/Rune-GUI-dialogs`: the workflow's push
trigger names only `main` and `IPedrax-Test/Rune-GUI`, so a push starts the main CI alone. A second dispatch on the same ref cancels
the first (the concurrency group is per ref).

## Round 2: pickers, and the library managers

Fast-forwarded onto `IPedrax-Test/Rune-GUI` (be7bfa66f, with tools, views and properties merged), then the document-settings dialogs. egui
writes each of Materials, Visibility/Graphics, Parameters, Phasing and the styles as a dialog of its own; here one pattern carries them,
because each is a table of the project and a command of the core, and the generic form already runs the commands.

| Module | What it owns | Tests |
|---|---|---|
| `forms.rs` (`Kind::Pick`, `Class`, `options`) | a field the doc leaves untyped that is named `level`, `top_level`, `base_level`, `material`, `*_material`, `type`, `family`, `phase` or `line_style` is picked from the project's own names (a type is of the command's own category: `wall` offers the wall types) | 1, and the sweep |
| `app/dialogs.rs` (`FormState::options`) | the lists, read when the form opens; a picker with nothing to offer is `Kind::Any` again, so it is typed | 2, no window |
| `library.rs` | the managers, pure: `Source` (Materials, Line Styles, Line Patterns, Fill Patterns, Phases, Phase Filters, View Filters, View Templates, Text Types, Project Parameters, Object Styles), each a table of `Model` as JSON (an entry a file writes as a list, a line pattern's dashes, is `{"value": [..]}`) and one command; `changes`, `deletion` | 3 |
| `app/library.rs`, `ui/library.rs` | the dialog: an entry chosen from a list, its fields that can be typed, a new name, Apply, Delete, New | 5, no window; 2 in `ui/dialog_tests.rs` |

**A manager.** The entries are `serde_json::to_value` of the model's own table (the JSON a file holds). The fields that can be typed are the
entry's scalars that the command's params doc names (`library::editable`: the intersection, so a field the command would refuse is shown
and never offered), and Apply sends the command `{name, field…}` with just the fields that differ (`typeprops::differing`, numbers compared
by value), plus `rename` when a new name is typed and the command has one. Delete is `{name, delete: true}`, offered only where the command
has `delete`; New opens the command's own generic form. Object Styles is the one that is not `{name, …}`: its command takes
`{categories: {name: {projection, cut}}}`, so it has its own `Shape`, and an object style is not renamed or deleted (Reset is the command's
`reset`). The whole dialog is the Type Properties pattern, so a refusal or a field that is no number is said under the rows.

**Where each of the five is.** Materials: the manager (its colour, cut and surface patterns that are plain fields; textures and the
patterns' own settings stay rows). Visibility/Graphics: View Filters and View Templates are managers; the `graphics` command (hide and
show by category, element overrides, a view's own) is the generic form, found as Visibility/Graphics, as is `section_box` and
`graphic_display_options`. Parameters: Project Parameters is a manager; shared parameters, dictionaries, import, export and the batch
commands are generic forms. Phasing: Phases and Phase Filters are managers; design options, renovation and the overrides are generic
forms. Styles: Object Styles, Line Styles, Line Patterns and Fill Patterns are managers; Line Weights is the generic form (`line_weights`
takes lists of widths), as are Halftone and the others.

**Entry points.** The Manage button on the top bar opens Find on the word, which lists the managers first (they are also found by
name: Materials, Phases…) and then the commands the menu puts under Manage; every command stays reachable through Find as a form.

**Not done.** The tables egui draws (a Visibility/Graphics grid of categories by projection, cut, halftone and detail; a materials browser
with a swatch and an asset library; a pattern's drawn preview); colour and pen pickers (a colour is typed as a list of numbers or JSON);
pickers inside a manager's fields (a line style's `pattern` is a text box, not a list of the project's line patterns); nested entries (a
filter's rules, a pattern's lines, a material's textures) are rows, edited through the command's form; the shortcuts. New messages first
written here: Manage, Entry, Nothing here yet: use New, New name, A new name for it, New, There is no entry to change: use New, This kind
of entry is not deleted here.

## Round 3: the project-level dialogs

Coordinates, Classification, Title Blocks, the Publisher and the Start dialog. Four of the five are more managers (`library.rs`, now fifteen),
because each is a table of the project and one command of the core; egui writes each as a window of its own, with a canvas, tabs or a map.
Find lists them under the word Manage, and by name.

| Dialog | In egui | Here |
|---|---|---|
| Coordinates (Location, LO) | `coordinates.rs`: five tabs, a dial, a world map, a map-system search | `Source::Locations`: the project's sites, each with its shared east, north, elevation, angle, scale and map system (`crs`), changed through `location`; **Make active** (`activate`); the forms of `coordinates` (the Project Base Point and Survey Point, reset, acquire), `specify_coordinates` (CP), `rotate_project_north` (TN), `georeference` (its `search` finds a map system) and `convert_coordinates` as buttons (`Source::also`). PC is `spot_coordinate`, a tool command, found by Find. |
| Classification | `classification.rs`: setup, by hand and agent tabs | `Source::Classification`: the loaded tables (system, key, edition, source file, rows), taken out with `remove`; **New** is Load Classification Table (the file's path typed); the forms of `classification_systems`, `classification_parameters`, `classify` (`assign` as JSON), `classification_check`, `classification_brief` and `classification_answer` as buttons. |
| Title Blocks | `titleblocks.rs`: a preview and tabs of fields, texts, lines, size, logos | `Source::TitleBlocks`: the blocks, with `width`, `height` and `font` typed, rename, delete; New is `title_block`'s form (`starter`, `like`, `path` for a DXF, and `fields`, `texts`, `lines` as JSON); `title_values` (the project's values) as a button. |
| Publisher | `publisher.rs`: sets, folders, print sets, Publish with a bar | `Source::PublishSets`: the sets, with `folder` and `overwrite` typed, rename, delete; the folders are rows; the forms of `publish`, `print_set` and `export_formats` as buttons. |
| Start (and templates) | `start.rs`, `project_templates.rs` | `app/start.rs`, `ui/start.rs`, `recent.rs`: New (`new`), Open (the system's dialog), the sample house, the recent files and the templates; the dialog is opened by Find (Start). View Templates, egui's `templates.rs`, is the View Templates manager of round 2. |

**`library.rs` additions.** `Source::also` names the other commands a manager's dialog opens the forms of, as buttons under the rows (`lib-also-{i}`).
`library::deletes` and `deletion` use `remove` for a classification table (its doc names it after the leading group, where the form does not read it) and `delete` elsewhere. A table whose entries a
file writes as a list is `{"value": [..]}`, so every entry is an object. The Classification entries are never typed field by field (a table
is loaded again from its file), and **Make active** shows where the command has `activate` and the entry is not the active one.

**Start's lists.** `recent.json` (the projects opened or saved last, newest first, ten kept) and `templates.json` (the first ten are listed)
are the files egui keeps beside `settings.json`, `{"files": [path, …]}`, so the two apps share them. A file that is missing, over 256 KiB or
damaged is an empty list; an entry that is no path is left out; a write is whole or not at all. `App::open_path` and `save_as` put a file first
(a `.bimt` opened as a template has no file, so it is not noted). Templates are read here and managed in egui's Settings.

**Not done.** The Coordinates window's dial, world map and map-system picker (a system is typed as an EPSG code, searched with `georeference`'s
`search`), the by-hand code search and the AI agent of Classification (it needs the assistant crate, the network rule), the Title Blocks
preview and its fields, texts and lines tabs (JSON in the form), the Publisher's folders tree and its progress bar with Cancel (`publish`
runs in one command), the Start page's tiles with a picture of each project, the update line and the source link, and managing the templates'
list. The Start dialog is not shown at startup: the program still opens on its project. New messages first written here: Related, Make
active, Start, Start a project or open one, Recent, Templates, Sample house.


## Round 4: the manage dialogs, and the first slice of Building Codes

Fast-forwarded onto `IPedrax-Test/Rune-GUI` (d91d17834, with the views and properties merged). Five more of egui's dialogs are
`Discipline`s, the palette branch's framework (`discipline.rs`: a dialog described as data, one widget `ui/discipline.rs` draws it, a `Host`
that is the `App`): they are dialogs of their own in egui because they are not a table of the project and one command, which is what the
library managers are. Each is found by name in Find (before the command of the same name) and tested with no window against `App::sample()`.

| Dialog | In egui | Here |
|---|---|---|
| Snaps | `properties.rs` (`snaps_window`) | `discipline/snapset.rs`: the ten object snaps, Angle steps and the Alignment Guides (their tolerance, guides from grids, mark on hover, guides from the whole model). The switches are `Snapper::snaps`, which no command holds, so a press goes through `Host::put_snaps` and is in force at once. Grid snapping and Guide style are not here: Rune has neither yet. |
| Filter | `filter.rs`, core `selection.rs` | `discipline/subset.rs`: the selection by category or by any parameter every selected element has, each value checked, Check All and None, the total; OK keeps what is checked through `Host::keep_selected`. Nothing selected says so in the status bar. |
| Technical Standards | `standards.rs` | `discipline/standards.rs`: the five standards from the core (region, governing body, default sheet, units, projection, references, description) and the three Adapt boxes, applied with the `standard` command. egui's tables of each standard's pens, margins and folds are strings written in that window and are not repeated. |
| Manage Links | `manage_links.rs` | `discipline/linkset.rs`: a tab for each kind of file `links` names (BIMCraft, IFC, CAD, PDFs, images, point clouds, 3D models) with its status, how many instances place it and its path; Reload (`reload`, `reload_cad`, `reload_mesh`, `reload_image`) and Unload (`unload`) for the rows that can; Link Model opens the `link` form. Reload From and a path's relative or absolute form are the commands' forms. |
| Building Codes | `codes.rs`, `codes/tree.rs` | `discipline/codecheck.rs`, slice 1 below. |
| Templates (the list New offers) | `project_templates.rs` | The Start dialog adds a template (Add Template, the system's dialog) and takes one out (Remove: the list's entry, never the file); `recent::added` and `without`, `App::start_add_template` and `start_remove_template`. View Templates, egui's `templates.rs`, is round 2's manager. |
| File fields of the generic form | | A field named `path`, `file` or `save` has a Browse button beside its box: the system's Open dialog, or Save for a command that writes (`forms::writes_file`), and the file chosen is typed in (`App::set_field_path`). |

**The framework's additions.** `Host` gained `snaps_in_force`, `put_snaps`, `keep_selected` and `open_form` (a dialog that hands over to a
command's form asks for the form and closes in the same press), each with a default that does nothing so a test host needs none of them.

**Building Codes, the slices.** egui's window is an Overview tab (the region presets and the site's numbers, `site_climate`) and a tab for each
of the five disciplines. The work divides into: (1) the check and each discipline's code read: **done**; (2) choosing the base code and the
amendments over it (`building_code` `set`, `amendments`, from its `all`); (3) a rule's value changed for the project (`rules`, typed by the
rule's kind, with where it comes from, its source and its kind, and reset to the code's); (4) the rules that are more than a number: tables,
the rooms' kinds, cards (`codes/tree.rs`, 3,500 lines of egui, the largest part); (5) the Overview: region presets and the site's numbers;
(6) importing, exporting and saving a tab as a code of its own (`building_code_import`, `building_code_export`, `save`, `create`, `amend`);
(7) the findings window a Properties sign opens, which slice 1's Check tab already is for the whole project or the selection.

**Slice 1.** Tab Check runs `code_check` (all elements, or the selection with Selected elements only) and lists each element outside a rule with
its findings; Select and Select All put them in the selection. A tab for each discipline asks `code_rules` once and lists the code in force
(its name and edition) and its sections with how many rules each holds; a section opens to its rules: the rule, its value, its kind. Nothing
here edits a code: until slices 2 and 3, the `building_code` form (Find: building_code) chooses a code and changes a rule.

**Not done in this round.** The Coordinates dial, world map and map-system picker; Fill Patterns' drawn preview and line editor (the manager
changes a pattern's scalar fields and the `fill_pattern` form takes its lines); Reload From in Manage Links; Grid snapping in Snaps; Building
Codes slices 2 to 6; the shortcuts of the new dialogs (egui has none for them). New messages first written here: Select the elements to
filter first, Check what stays selected; OK leaves just that., What a picked point sticks to. A change is in force at once., Snap tolerance,
Guides from grids, Mark on hover, Guides from the whole model, Region, Default units, Projection, References, The project's standard,
Applied, Nothing is linked here, Used, Path, Reload, Unload, Link Model, Check, Selected elements only, Not checked yet, Nothing is outside a
rule, Nothing selected is outside a rule, Select All, {} findings in {} elements, and {} more, Code in force: {} {}, A reference: shown and
kept, checked by nothing yet, Add Template, Remove, Browse, {} is not a file, There is no settings folder to keep the list in.


## Round 5: the merge's seams, Reload From, and Building Codes' slices 2, 3, 5 and 6

Fast-forwarded onto `IPedrax-Test/Rune-GUI` (8ad388468, the three round 4 branches merged), then pushed to `IPedrax-Test/Rune-GUI-dialogs`.

**The seams of the merge**, each with a test:

- **PY, RS, BC, CK and DD open their dialogs.** A typed code arrives as a command (`Target::Command`) when a command has the label of the desktop's entry, else as the desktop's label (`Target::Desktop`). So the dialog is found from either: `Kind::command` names the command a dialog stands in for (`reinforce`, `quantities`, `steel_list`, `cut_plan`, `rebar_detail`, `building_code`), `Kind::of_command` is that the other way and `Kind::of_desktop` names the three codes no command has the label of (Player is PY, Run Script is RS, Code Check is CK). `run_shortcut_command` and `run_desktop` ask them first, so a chord of a command (`cmd.building_code`) opens the dialog too. `Kind::shortcut` lists BC and CK for Building Codes ("BC, CK"), and a test types the shortcut of every `Kind` and checks it opens that dialog, or says why it cannot, and never the generic form.
- **Find lists each dialog once.** `ranked` leaves out the command row of a dialog that stands in for it (`Kind::of_command`), so DD is one row. The Quantities dialog (QT) was called Materials in Find, which is also Manage > Materials; its label is Quantities now, the name of its command and of its window.
- **A dialog that opens another is not put back over it.** `discipline_tick`, `discipline_choose`, `discipline_press`, `discipline_saved` and the new `discipline_picked` give the dialog back through `discipline_put_back`, which does nothing when `Dialogs::any` says something opened meanwhile (a report, a command's form).
- **The paste lists close the dialog that was open** (`Mode::SelectedLevels` and `SelectedViews` in `app/clip.rs` did not call `Dialogs::clear`).
- `Kind::PyAddins` opens no real folder under `cfg!(test)`: the shortcut test would have seeded the user's own PyAddins folder.

**`Cell::Open`** is a button that asks the system's Open dialog (the kinds of file it offers, by extension) and tells `Discipline::picked` which file was chosen, through `App::discipline_picked`. `Foot` gained `filters`, the kinds a foot button's Save dialog offers (it was CSV and Excel for every foot, which was Quantities'), so Building Codes' export offers XML. `Foot.file` is an owned `Option<String>` now, so a button can suggest a name built at run time (a report's title); `Foot::saved` is still told the chosen path.

**A report's Save and scrolling.** `discipline/report.rs::Report` has a `Save` button beside `Copy` and `Close` (left to right: `Save`, `Copy`, `Close`) and a `Foot` file name built from the report's title with the format's extension (`.md` or `.txt`) and filter (`Markdown` or `Text`); `saved("save", path, host)` writes the report's exact source through `files::named`, says `Written to <path>` and clears its error, or keeps `Couldn't save the report: <why>` for the dialog to show while staying open. Nothing in the project changes. The report dialog has its own root key per report serial, so a new report opens with fresh scroll positions. Only the report's body uses `scroll_xy()` (`Discipline::scrolls_both`): when its content is wider than the dialog (a wide table, a long code line or unbreakable word, a long text line) it scrolls sideways as well as down; a report that fits keeps the plain vertical scroll, and every other discipline dialog stays vertical too.

**Reload From** in Manage Links is a `Cell::Open` on each row that has a reload: `reload_from` for a BIMCraft or IFC link, the kind's own reload with the file given (`reload_cad`, `reload_mesh` with `from`, `reload_image`) for the others, as egui does; an imported drawing or picture takes a file in its place too.

**Map System** (`discipline/mapsystem.rs`, Find: Map System) is the map tab of egui's Location window as a dialog of its own, over the `location` command: a search box asks EPSG's systems (`crs::search`) and the places (`places::find`, each with the systems it uses, the first tagged Recommended), a system picked is the active location's `crs` and one picked under a place also types that place's latitude and longitude, Clear takes the map system away, and Place sends the typed latitude and longitude through the map system (`location` with `latitude` and `longitude`, which refuses without one). The Locations manager stays as it was; its `crs` box is still typed.

**Fill Pattern Lines** (`discipline/patternlines.rs`, Find: Fill Pattern Lines) is egui's Edit Lines: a pattern is picked, each family of lines is a row of four boxes (angle, origin x and y, spacing) with Delete, Add Line adds a whole line, and Apply sends the pattern's `lines` (`fill_pattern`). A family's dashes and shift are kept from the pattern, which egui's dialog is not (it offers Edit Lines only for whole lines).

**Building Codes**, in the slices of Round 4 (the numbers are that list's):

- **2, base and amendments.** A tab for a discipline lists the codes there are (`m.codes.all`) and the ones held. The Base code list sets one (`building_code` with `set`, and the amendments that still stand over it), Add amendment lays another over the base or over one held, and Remove takes one away with the ones that stood over it. The order added is the order they win, the last first; the order cannot be changed here.
- **3, a rule's value.** A section opens to its rules, each with where it comes from (Code, Amendment, Library or Project), its kind and its source. A number or a text is typed, a yes or no is ticked, a table or a list is shown as text; Apply sends what differs from what is in force in one `building_code` call (`rules`), Reset Section takes the project's changes in that section away (`reset`). The rules are named by their keys (`riser_max`), as the core names them: egui's table of words for the stair and the other sections' rules is written in that window and is not repeated. A rule is changed for the project, never in an amendment (`amend`).
- **5, the Overview** is the last tab (egui has it first; here it is last so that the disciplines keep their places). A Region preset list sets all five disciplines in one undo step (`Host::batch`), a line for each discipline says what it holds (its button opens its tab), and the site's numbers are boxes (`site_climate`): a number, a text, or empty to take it away. The sources written for each number are not here.
- **6, codes in files and of the project's own.** Save as keeps the code in force under a name and holds the project to it (`save`), New amendment makes an empty one of the project's own over the base and lays it over it (`create`); Export writes the tab's discipline as XML (`building_code_export`, the Overview's writes all five) and Import reads a file (`building_code_import` with `set`).

**Not done.**

- Building Codes slice 4: tables, the rooms' kinds and cards (`codes/tree.rs`) are shown as text, not edited; an amendment's own rules (`amend`); delete one of the project's own codes (`delete`); the findings window a Properties sign opens.
- The Coordinates dial and world map, and Fill Patterns' drawn preview: they are drawn widgets (a dial, a map, a pattern) and the dialogs framework has no canvas. The map's job is done by typing latitude and longitude in Map System, the dial's by the Locations manager's angle box.
- Grid snapping and Guide style in Snaps: Rune has no background grid and no drawn guides in any branch; they are the views' (`background_grid.rs` is the core's).
- The shortcuts LS, NS and XS (Reload, New Script, Stop) are the properties' PyAddins; the viewing codes VV, VG, HH, HI, HR and RH are the views'.

**Signatures.** `Cell::Open` is a new variant of `Cell` (a `match` on a cell needs an arm), `Discipline::picked` is a new defaulted method, and `Foot` has a new field (`Foot::new` fills it; a literal without `..Foot::new(..)` needs it). `linkset::reload_of` has a third argument (private).

New messages first written here: Map System, Fill Pattern Lines, Search, Clear, Place, Latitude, Longitude, Place by latitude and longitude, Find a map system, Recommended, Systems, Pattern, A solid fill has no lines., The project has no fill patterns., Quantities, Reload From…, Files of this kind, Base code, Amendment, Add amendment, New amendment, Create, Save as, Save, A name, Code, Library, Project, Yes, Nothing changed, Reset Section, Apply, Overview, Region preset, Site and Climate, Import…, Export All…, Exported, Name the amendment first, Name the code first, {} is not a number.
## The updater's banner and the Assistant's panel

The user allowed on 2026-11-30 that the Rune crate depend on the three network crates (`bimcraft-update`, `bimcraft-assistant`, `bimcraft-cowork`; the root's manifest test lists `crates/ui-rune/` among the desktop's). Branch `IPedrax-Test/Rune-GUI-assistant`, from the network branch, so it merges with the dialogs in either order. The crate has no HTTP client of its own: the two crates bring `ureq`. Its manifest gained only a `[dev-dependencies]` pair that turns on those crates' `testing` feature (a table of answers and a queue of replies), so no test opens a socket.

**The updater** (`app/updater.rs`, `ui/updater.rs`). A window starts with `updater: None`, as `BimApp` does with `updates: None`; `lib.rs`'s `start` attaches `Updater::desktop` (none when `BIMCRAFT_NO_UPDATE_CHECK` is set or in a Flatpak) and starts the check at startup, which the user's `update.json` can switch off. The crate's `Updater` holds the state and does the work; the window reads it (`App::updater_banner`: Available, Downloading with its percent, Ready, Installing; a check that finds nothing says nothing there) and passes the presses on (`Press`: Update now, Later, Skip this version, Restart and install; Download and What's new open the release page through `Tx::open_url`). A check's end, a failure and "up to date" go to the status bar. A thread cannot wake the window, so `ui::poll` asks for a frame every 200 ms while a check, a download or an install is under way (`updater_busy`), and `Tx::quit` closes the window when an install went through. Settings has the check at startup, Check for Updates Now, and the version skipped (`Prefs` from `update.json`, beside `settings.json`). Not done: Restart and install does not ask to save first, because Rune has no unsaved-changes guard yet (the banner says to save first); no way to stop skipping a version.

**The Assistant** (`assistant.rs` the state, `assistant/persist.rs` the file, `app/assistant.rs` its slice of `App`, `ui/assistant.rs` the panel and `ui/assistant/` its parts). AI (the shortcut) or Find shows a column between the plan and Properties; a window with no network says so in it. The chat, the provider clients and the tools are the crate's `Chat`; the turn is taken in the frame (`App::poll_assistant`, from `ui::poll`, which asks for a frame every 50 ms while the chat is busy), and what the model asks for runs on the window's `Session` through `bridge::run` (`Access::Edit`), so nothing changes the project but `Session::execute`, and the turn is one undo step named `Assistant: …`. A new project (New, Open, the sample) ends the conversation (`assistant_project_replaced`), so a reply on its way never acts on it.

- **The thread** (`ui/assistant/thread.rs`) and **the composer** (`composer.rs`) hold nothing of the Assistant's: the lines, the checklist, the unfolded lines and what a press on one does come in as `Thread`, and the box, the files picked and what each button does as `Composer` (function pointers over `App`), so Co-Work's shared chat draws with them. What the thread shows: the user's message in a box, the model's reasoning folded under Thinking, its words, each tool call with its result under it (red when it failed), a note, and the `todo_write` checklist as a panel with a marker for each step.
- **The key.** Read from the provider's environment variable first, else typed in a box that shows dots. Remember keeps it in `settings.json`, only sealed (`seal.rs`: scrambled under the secret built in, or with a passphrase encrypted under the passphrase alone, typed once a session); a locked key asks for its passphrase; nothing logs it, shows it back or writes it as typed (a test reads the file and the elements for it). `Secret` prints as nothing and the state has no `Debug`.
- **What is kept.** The provider, the model, the sealed key and the tokens by project are `settings.json`'s `assistant` key, in egui's shape, so the two windows share it; every other key of the file is left as it is (`persist.rs`). The chat of each saved project is a file in `chats` beside it (`saved.rs`): read on the first look at a project, written when a turn is over, taken away when New chat empties it; Delete the saved chats is on the settings page.
- **Files.** Attach opens the system's Open dialog (one file each time); the file is copied to the chat's temporary folder, goes with the next message and is not sent again, and a chip takes it off.
- **Tokens.** Counted from what each reply reports, by project (a hundred told apart), shown on the settings page for one project or all, with a reset.
- **Settings page** (Assistant settings in the panel's header): provider, model (typed, with a list of the ones worth suggesting), the key, tokens, saved chats, and where the messages go.

**Not done.** Files dropped on the panel (Rune has no drop event wired); the Classification Manager's AI step and Co-Work's shared chat (rune-views's); the lend key in a Co-Work session; the chat in a window other than the main one; a progress bar for the download (a percent is shown).

**Signatures.** New `App` fields: `updater` and `assistant`; new `App` methods begin `updater_`, `attach_updater`, `poll_updater`, `set_updater_checks`, and `assistant_`, `attach_assistant`, `use_assistant_settings`, `poll_assistant`, `send_assistant`, `stop_assistant`, `toggle_assistant`, `toggle_assistant_settings`, `new_assistant_chat`, `attach_assistant_file`, `detach_assistant_file`, `sync_assistant_chat`. `finder::Found` has a new variant, `Assistant`, which `pick_found` matches; `run_desktop` takes the label "Assistant". No `Host` method is new from this branch (the merged tree has the properties branch's two defaulted ones, `show_made` and `pyaddin_buttons_changed`), and no `pub` signature is changed.

New messages first written here: Update now, Later, Skip this version, What's new, Restart and install, Check for updates at startup, Check for Updates Now, Save your project first: it is not asked., Skipping version {}: only a newer one is offered., Assistant, Assistant settings, Back to the chat, New chat, Attach, Attach files, Remove from the message, Send, Agree and send, Stop, Working…, Thinking, Provider, Model, Suggested, Show, All projects, Untitled project, API key:, Remember the key, Also protect it with a passphrase, Passphrase:, Unlock, Forget the saved key, Save the key, Delete the saved chats, and the other words of egui's page, verbatim.


## Round 6: drawn cells, grid snapping, Building Codes' forms, and the updater and the Assistant's loose ends

Fast-forwarded onto `IPedrax-Test/Rune-GUI` (3c4c8b7be, round 5 and the network ports merged), one commit for each item.

**Drawn cells** (`Cell::Canvas`). A dialog of the framework can have a drawn cell: the dialog makes a `Shape` (`Discipline::drawing(id, dark)`), the window draws it again only when `Discipline::stamp(id)` changes (a `memo`), and a `live` cell takes the pointer (`Discipline::gesture(id, Gesture)`: press, drag, release, wheel, in the cell's own points; `App::discipline_gesture` hands it over and puts the dialog back as a press does). All three have defaults, so a test host and the dialogs that draw nothing need none. `Cell` is `Clone` now (a form's rows are kept and handed out each frame).

- **Coordinates** (`discipline/mapdraw.rs`, `mapsystem.rs`). Map System draws the dial of project north and true north (the project's rotation, clockwise, with the arrow lettered by the sentence beside it) and the offline world map: Natural Earth's coastlines and borders on a latitude and longitude grid every thirty degrees, a pin for each location (the active one in the accent), the degrees typed as a cross. The map is dragged to pan, scrolled to zoom about the pointer (the whole world across its width to four hundred times that) and pressed to put the latitude and longitude in the boxes, as egui's; a system picked under a place takes the map to it (a city close, a country wide). The system picker is the search of places and systems the dialog already had, now reached from a Map System button in the Locations manager too. The view, its zoom and its pan are pure (`mapdraw::View`) and tested.
- **Fill Patterns** (`patternlines.rs`). Fill Pattern Lines draws the pattern as its boxes have it above the rows (`fills::strokes`, a drafting pattern at 5 points to its mm, a model one at a tenth of a point, a solid fill filled; a pattern too dense to draw is paper), made again at each keystroke. The line editor was round 5's.

**Grid snapping** (`snapping.rs`, `snapset.rs`). The Manage Snaps dialog has Grid snapping as egui's: a free point (or an angle step, never Shift's line or a point on an object) goes to the nearest crossing of the plan's enabled background grid, the view's own or its template's, hidden or not (`Snapper::grid_snapping`, put in force through two defaulted `Host` methods). Rune has no way to draw or edit the background grid yet, so a view's grid is turned on with the `graphics` command's form (`background_grid`), and until it is the switch finds no lattice.

**Building Codes, slice 4 and Delete** (`ruletree.rs`, `codecheck.rs`). A rule that is a table, a list or an object has Edit… and opens as a form (egui's `codes/tree.rs`): an object is a row for each key, a list of plain values (up to 64) one box with commas, a list of rows a row of boxes each with Delete and Add Row, a list of objects (a room's kinds, a utility's cards) a card each named by its `name`; what is typed is read back over the kind each place had, a box left as it was keeps its value exactly, and Apply sends the whole rule (`rules`, a table is given whole). The form has at most 800 boxes and 800 rows, and what is not shown is kept; deeper than six levels is words. A code the project saved, made or imported has Delete (`delete`: the project keeps its rules, as its own, over the code it was based on). egui's columns for a table, pasting rows as tab-separated text and the cards' folding are not here.

**Restart and install asks** (`app/updater.rs`). The window knows whether the project is modified (`App::dirty`: its model is not the one it was opened or last saved with, `saved_model`, set by Save, Save As and by every replaced project). Restart and install on a modified project asks, as egui does: Save and restart (when the project has a file), Restart without saving, or Cancel; an unsaved project is saved with Save As first (the message says so). A project as saved installs at once.

**Files dropped on the Assistant's panel** (`ui/assistant.rs`, `App::drop_on_assistant`) are attached as Attach's are; the panel takes the accent while a file is over it, and a file dropped anywhere else is not the message's.

**Not done.** Building Codes: a rule edited into an amendment (`amend`), the findings window a Properties sign opens, the site numbers' sources, a table's columns and pasted rows. The map: no names beside the pins, no reading of the degrees under the pointer, and no tile map. Fill Patterns: New Pattern made of detail lines picked in a plan. Grid snapping: a view's grid cannot be drawn or edited in Rune yet.

**Signatures.** `Cell` has a new variant, `Canvas`, and is `Clone`; `Gesture` is new; `Discipline` has three new defaulted methods (`drawing`, `stamp`, `gesture`) and `Host` two (`grid_snapping_in_force`, `put_grid_snapping`); `Snapper` has a field `grid_snapping`; `App` has a field `saved_model` and methods `dirty`, `discipline_gesture` and `drop_on_assistant`; the assistant's `State` has `dropping`; `Press` has three new variants and `Banner` one (`Asking`), and `Slot` a field `asking`; `paint::rgb8` and `rgba8` are `pub(crate)`; `ui::discipline`'s cell draws a `Canvas`. No `Kind` is new and no required `Host` method.

New messages first written here: World map, Preview, True north is {}° from project north, clockwise, Edit…, Only the first boxes are shown: the rest of the rule is kept as it is., {} cannot be read: {}, Delete, Add Row, Back, Grid snapping and its note, Save and restart, Restart without saving, Cancel, BIMCraft {} is ready, and this project has changes that are not saved., Save the project first (Save As): it has no file yet.

## Round 7: typed shortcuts that were "not in this window yet", Underlay Settings and Purge Unused

Lane C of round 7, on `IPedrax-Test/Rune-GUI-dialogs` from `af0b1e449`. Every typed code and chord of the core's table was checked against `App::run_desktop`: what still said "not in this window yet" and has a dialog or a command here now does it.

- **A snap override** (SE, SM, SI, SC, SP, SQ, ST, SN, SO; SS takes it away): `Snapper::once` (`snapping.rs`, `Once`, `Snapper::now`) replaces `Manage > Snaps` for the next point picked, as egui's `snap_once` does. `land` and the guides read `now()`; the status bar says "Snap: Endpoint (next point)" or "Snaps off (next point)" (`Snapper::note`) before the rest of the status line. It is spent by the click or the typed point that makes the point (`tool_took_point`), by Escape (first, before the points picked), by a tool put in hand and by Modify.
- **AG, OG and F8** switch `Snaps::alignment_guides` (Orthogonal Guides is the same switch, as in egui). **A tool named by its words** (PX, PF, PA, EE, LF, AT, EG, IB, DT, VO, RK, PB and SB) is put in hand (`tools::id_of_label`; MM and DM are the `mirror` command's, DW (Demolish) has no tool here).
- **The managers by their codes**: a library command's shortcut (LO Location, TB Title Blocks, PH Phasing and the others of `library::ALL`) opens the manager, as Find's first row does, not the generic form; FT (Filters), VT (View Templates) and CI (Classification Manager) are desktop codes and open theirs. Design Options (DO) has no manager: it stays the generic form of `option`.
- **Keyboard Shortcuts** (KS, Ctrl+Shift+K): a report of every typed code and chord with what it does, in the interface's words (`keys::listing`, in the Report dialog). It is read-only: egui's dialog also rebinds keys, which waits for profiles.
- **Underlay Settings** (UD; `discipline/underlayset.rs`, `Kind::UnderlaySettings`, `Host::plan_shown`): the plan on screen's underlay: Show Underlay, the view it shows (a list of the plans, sections and elevations but itself), its colour (the eight swatches, by their hex), fills, annotation, in front, and its place typed (east and north in millimetres, the angle in degrees; Apply, Reset Position), Remove Underlay. Each change is one `underlay` command. egui's Move and Rotate pick two points in the view, which a dialog cannot do, and the boxes are millimetres, not the project's units. Only plans are offered as the view shown (a section's picture is drawn by a worker in egui, not on the frame), and the dialog is of the plan on screen.
- **Purge Unused** (PU; `discipline/purge.rs`, `Kind::PurgeUnused`, which stands in for `purge`): the seven kinds as boxes, what they would take out listed from a dry run (200 at most, the count whole), Purge N in one undo step.
- **Convert to Sketch** (TS, a desktop code) and **Separate Storeys** (SY, the `stair_storeys` command's own) run `stair_sketch` and `stair_storeys` on the selected stair; with nothing selected they say so, and the core refuses anything but a stair.
- **The window's maximized state** is applied at start and kept (`App::window_maximized`, read from `Tx` by the poll); a maximized window's size is not the one kept.
- **Runtime tests** now tap through the Coordinates map (a press puts the degrees in the boxes, a drag pans and is no press, the wheel zooms) and Restart and install (one tap on a project as saved; the question, its three answers and the file saved first on a modified one).

**Left out, and why.** PP and NP (hide the Properties palette and the Project Browser): the window has no state for either, and the panels belong to the properties lane. TL (Thin Lines): a paint flag of the plan, the views lane's. EU, UE, VU, EO, VV, VG, HH, HI, HR, RH are the views'; LS, NS and XS the properties' PyAddins. DO (Design Options), MM, DM and DW (no tool). MD and PP in the family window are wired (round 7's ribbon work).

**Signatures.** `Kind` has two new variants (`UnderlaySettings`, `PurgeUnused`; `Kind::ALL` is 21) and `Kind::of_desktop` knows "Underlay Settings"; `Host` has one new defaulted method, `plan_shown`; `Snapper` has a field `once` and methods `now` and `note`, and `snapping::Once` is new; `tools::id_of_label`, `keys::listing` and `App::window_maximized` are new. No `App` field and no required `Host` method.

New messages first written here (the ones the egui catalogs may already hold are English until `cargo i18n` learns this folder): Type the letters one after the other:, Keys:, {}: select a stair, The underlay of {}, Underlay Settings is for a plan: open one first., East, north (mm), Angle (degrees), East, North, Angle, Apply, Remove Underlay, Unused, and {} more, Paste Aligned, Connector.

## Round 8: Select by ID and IDs of Selection

`discipline/select_by_id.rs` is Manage > Inquiry > Select by ID for the project, the Rune counterpart of egui's `inquiry.rs`: `Kind::ById` stands in for the core's `select_by_id` command (so Find lists one dialog row and not the generic form) and is listed under the word Manage beside the managers. The dialog's area takes the focus when it opens; each change of the list is searched with `inquiry::find` in `Discipline::tick` (the project is never cloned) and the line under the area says `Finds N.`, `Finds N; nothing has these: …`, `Finds K in the library, not elements.` or `Finds 0; nothing has these: …`. `OK` is on only when at least one element was found. `Add to the selection` appends to the current selection without duplicates; `Show: open the plan they are in, zoomed to them` opens the level's plan and frames the extent with 70% of the canvas and the egui 2 m minimum (`Host::show_plan_extent`, `App::show_plan_extent`; the same plan is not reopened, only its camera moves). What is only in the library is named as such in the status line and changes nothing; so do Cancel, Escape and a direct OK with nothing found. The status says `Selected N.` or `Selected N; nothing has these: …`. Selecting changes neither the model, the undo history nor the project's modified state, and the selection is kept as any other. The Enter/Cmd/Ctrl+Enter key in the area goes through `Discipline::submit`; with nothing found it does nothing. The egui strings are reused through `t`/`tf`, so the existing catalogs translate them. Tests: state tests in `select_by_id.rs` and a window test in `ui/dialog_tests.rs`. `finder.rs`'s list is 18 rows so Select by ID and IDs of Selection fit under Manage beside the fifteen managers and Manage Links.

`discipline/ids_of_selection.rs` is Manage > Inquiry > IDs of Selection, the second Inquiry dialog (`Kind::Ids`, standing in for the `ids_of` command and listed under Manage beside Select by ID). It opens on the current selection; with nothing selected it says `Select something to see its IDs.` in the status line and opens nothing. The table has Category, Name, ID, GUID and IFC GlobalId from `inquiry::names` (the category translated through `props::names::category`, the raw category key in copied text as in egui), the notes say `N selected.` and what was copied last. A row's Copy puts `id\tguid\tifc` on the clipboard and says `Copied the names of <category> <id>.`; the foot has Copy IDs, Copy GUIDs, Copy IFC GlobalIds, Copy All (header `Category\tName\tID\tGUID\tIFC GlobalId`, rows with raw category, name, id, guid and ifc, tab-separated) and Close. All copying goes through `Host::copy_text`; the model, undo history, selection and project's modified state stay as they were, and Close, Cancel or Escape close the dialog. State tests are in `ids_of_selection.rs` and a window test in `ui/dialog_tests.rs`.

**Signatures.** `Kind` has two new variants, `ById` and `Ids` (`Kind::ALL` is 26); `Host` has a new defaulted `show_plan_extent`; `Discipline` has a new defaulted `submit`; `App` has `discipline_submit` and `show_plan_extent`. No field is new.

New messages: none (all are egui's, already in `translations/ui/*.po`).
