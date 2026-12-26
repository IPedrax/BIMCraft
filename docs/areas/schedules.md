# Project parameters and schedules

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.
Managing parameters as a set (dictionaries, import and export, batch changes): [parameters](parameters.md).

(A distribution board's panel schedule is not one of these: it is a view of its own, `panel_schedule.rs`, in [structure and MEP](structure-and-mep.md).)

A project parameter (`Model::parameters`) is a value each element of its categories may hold in its `params`, of its kind;
a component's `params` hold its family's instance values too, so a parameter for components can't take a family
parameter's name, nor any category's own field's (`schedule::own_field`). A schedule's fields are its category's own
(`OWN` in `schedule.rs`, read from `element_json`), the project parameters for it and, for components, the families'
parameters, or calculated: a formula over the row's others, read as the family formula engine reads (lengths in mm, areas in
m²), a field with no value leaving it with none (an unset yes or no is no). Filters compare numbers as the schedule shows
them, so two that show the same are equal. The seven schedules every project has (`schedule::VIEWS`) aren't elements
until changed or placed (`schedule::standard`), and a schedule named as one of them, in any language or case, is that one; renaming a parameter renames it in schedules and in the formulas naming it. The last of them is the sheet list (`of: "sheet"`), the project's sheets by their numbers, a category
no view draws.
New Schedule lists Multi-Category first, then the categories alphabetically by the name the interface shows; category labels are Title Case (`Cable Trays`, `Property Lines`), while the model's own order (`schedule::categories`) and lower-case keys are unchanged.
Once one of the seven is made the project's own — renamed, or given fields, filters or a sort — its `Schedule.standard` is set
(`#[serde(default)]`, so a file from before reads as it is), and `schedule::standard_id` finds it by its category and that flag,
whatever it is called; a file from before the flag keeps finding it by the built-in name. `schedule::named` with a built-in
name (in any language or case) answers that category's standard schedule first, so an open `Sheet::Schedule(cat)` shows the
same table after the rename, and `BimApp::schedules` leaves the standard out so the browser lists the category once, under its
new name. The `rename` command with `schedule: <category>` makes the built-in an element when it isn't one yet
(`Schedule { name: new, standard: true, .. }`, answered `created: true`) and renames it when it is; a built-in schedule may not
take another built-in's name, and `Model::check` allows one standard schedule a category. `rename` also takes a schedule by its
name or id, and a sheet's name by `sheet` (its number stays).
A component's Room Number and Room Name (as Revit's Room: Number and Room: Name) are the room it is in, found where it is
read and never stored (`Rooms::component`, the one rule `elements`, schedules, `load_points` and IFC share): the room on its
level whose boundary at the walls' centre lines holds its family's room calculation point (else its insertion point) in plan,
and whose height holds it, so an outlet on a wall's face is in the room on that side whatever the project measures rooms at
([families](families.md), `room_calculation_point`). `element_json` gives it as `room` (the room's GUID), `room_number` and
`room_name`; a component outside every room, or over or under it, has none.
A multi-category schedule (`of: "multicategory"`, `schedule::MULTI`, as Revit's Multi-Category Schedule) has a row for each
element of the categories it lists (`Schedule::categories`; none, every built one, `schedule::built`: not rooms, levels,
masses, mass floors, framing members and sheets) and the fields they share (`SHARED`): Category (the element's, as elements name theirs), Family, Type, Level, Count,
Width, Height, Length, Thickness, Area and Openings Area, each its own category's field of that name where it has one
holding the same and empty where not; a door's or a window's area is width by height. A wall's, floor's, ceiling's and
roof's Area is the net surface `Model::quantities` works out (a wall's one face; a slab's or roof's surface by its slope),
not a gross area; a roof's plan is its own `Plan Area`, and a floor's too. And Material, its type's structure layer's (or
its thickest's), a run's type's or a family's first material parameter's. Its filters, sorting, grouping, totals and
calculated fields are any schedule's; only it lists categories.
Two categories have rows that are no elements, made in `schedule::sources`: `massfloor`, a mass at each level it crosses
([masses](massing.md)), and `framingmember` (`schedule {category: framingmembers}`, Framing Members), a row for each member of
each framed wall, floor and roof, worked out as it is read and pointing at its host: Host, Host Type, Framing Type, Role, Section (one ply as
sawn, `38 x 89`; plies before it, `2 x 38 x 184`), Length (the cut length to the mm), Stock Length (0 where it is longer than
every stock length of its framing type), Level, Key and Count. Grouped by Role, Section and Length with Count, it is the cut list
([structure and MEP](structure-and-mep.md#wood-framing)).

`structuralframing` schedules the members a plugin materialized (`framing_members`), apart from the computed `framingmember`
category above: a row for each `Element::FramingMember` with Host, Host Type, System (the system's GUID), Role, Section,
Length, Volume, Mass, Key, Level and Count. Grouped by Role, Section and Length it is the cut list of what is in the model;
on the computed framing it says nothing. `mass_kg` is empty where the member has no density. CSV and XLSX go through
the same `path` as every other schedule.
A table goes to a file as CSV (`schedule::to_csv`, text a spreadsheet would read as a formula guarded with `'`) or, for a path
ending `.xlsx`, as a workbook of one sheet (`schedule::to_xlsx` over `xlsx.rs`, which writes the parts and the zip by hand on
`flate2`): headings in bold, numbers as numbers so they sum, text as inline strings, which a spreadsheet never takes for a formula.
A **material takeoff** is a schedule of `of: "takeoff"` with its own `Takeoff` spec (`takeoff.rs`): it lists not elements but
the layers of their types, as materials with an area, a volume and a mass, with waste, grouped by material, layer or type
([quantities](quantities.md#material-takeoff)). It is no schedule's fields, filters or sort (`schedule::check` refuses them),
and it is worked out from the model each time it is drawn, never kept.

A click anywhere on a row picks every element the row lists (a grouped row lists several); the selection is the model's, so
every open view — plan, section, elevation, 3D, in tabs, split, tile or floating — shows it, and in tile one click both
activates the schedule and picks the row. Ctrl adds, Shift removes, as on the canvas. A click on the schedule's empty
ground, outside its table, drops the pick as Escape does, and the Properties palette shows the schedule again. A schedule
placed on a sheet is a picture and is opened by a double click, as before.

## The same numbers as Revit

`crosscheck.rs` holds the numbers schedules show against Revit's ([tools/revit-crosscheck](../../tools/revit-crosscheck/README.md)):
`export_crosscheck` describes a project in plain numbers (walls by their centre lines, floors, shafts, doors and windows,
rooms by their points), a script of ours builds it again in Revit and writes what Revit reports, `kind,id,quantity,value`
by our element ids, and `compare_crosscheck` (and the test `the_small_tower_has_the_numbers_revit_gives_it`, once Revit's
table of the small two-storey tower is committed) compares them quantity by quantity within `crosscheck::tolerance`.
Compared: each room's area, perimeter, whether it is enclosed, its unbounded height and its volume, each wall's length
along its centre line, its net area and its doors and windows, each floor's area less its openings and shafts, and its
volume. Revit reports a wall's volume too, which we leave as `only_theirs` for now. Where the two define a quantity
differently, the difference goes here, with the rule the comparison applies.

- A room's volume is its area times its unbounded height (from its level and base offset up to its upper limit and limit
  offset), which is Revit's while nothing under its top bounds it. Revit also stops a room's volume at a room-bounding
  ceiling, floor or roof lower than its top, and a ceiling bounds rooms unless told not to; we don't yet. The description
  gives Revit each room's limits as ours. The tower's rooms reach 300 mm under the level above (3.7 m, the `room`
  command's default), over their ceilings at 2.7 m: Revit's volume of them is their area times 2.7 m where ours is times
  3.7 m, the one difference the comparison is expected to show until volumes stop at ceilings.
- Each level's computation height (where walls and columns are cut to bound rooms) goes to Revit as the level's.

## Schedules of bars

`schedule {template: "steel_list" | "steel_summary"}` fills a schedule of category `rebar` with the fields, filters, sort and grouping of a steel list or a steel summary where the call gives none, so every other parameter of the command still applies. The rule for marks, and the commands `steel_list` and `cut_plan`, are in [quantities](quantities.md).

`schedule {template: "materials_summary", level?}` makes a schedule of the six categories that have quantities (beam, column, structural column, footing, strip footing, floor), grouped by level and category, with the count, Volume, Formwork Area and Rebar Weight of each group totalled. It cannot split by a project parameter, because a schedule of several categories has none among its fields: `quantities` with `by` does. The same four fields (Rebar Ratio too) are on each of those categories' own schedules, appended after the default columns, and a multi-category schedule reads each category's own. A ratio is not a grouped column, because a total of ratios would add them: `quantities` gives it.

## Editable ODS type catalogue

Use `catalogue_export {"path":"types.ods"}` to write conduit, cable tray, wire
and cable geometry types. Edit the first sheet and use
`catalogue_import {"path":"types.ods"}` to apply it in one undo step. Keep the
headings and each existing type's GUID, category and name. Leave the GUID blank
for a new type. Width and depth are millimetres, Round is true or false, and
Material names a material in the project. The entire import rolls back if a
row fails validation.

This exchange is explicit. The project saves no workbook path and opening it
never reads or writes a workbook. Use regular .ods files. Both commands are
refused in read-only sessions and dry runs. The workbook is limited to 32 MiB
and 20,000 rows, including the headings.

## Fill an ODT template

Use `odt_template {"template":"cover.odt","path":"project-cover.odt","fields":{"ProjectName":"Library"}}`
from the CLI, a script, or MCP. The command copies a Writer document and replaces
the contents of named `text:variable-set` elements. Each requested variable must
occur once. Formula fields keep their formulas. Other document entries, including
styles and images, are copied. The source and project stay intact.

Use a regular .odt file for the source and a different .odt path for the copy.
The command validates the fields before replacing the destination atomically.
It accepts up to 256 fields, 256 archive entries, 32 MiB of content XML, and
256 MiB per archive. Co-Work guest sessions and dry runs refuse the export.

### Copy a linked Writer document set

Use `odt_set {"templates":["forms/master.odm","forms/cover.odt","info.odt"],"path":"issue","fields":{"ProjectName":"Library"}}`
to copy a master document and its linked documents into one directory. Supply all
members explicitly, with unique file names, and choose a new directory whose parent
already exists. Linked sections must refer to members of the set. A missing relative
path can be recovered by matching its file name to a member. Section names are checked
before publication and links in the copies point to the copied files.

Fields are replaced wherever they occur. A field may be absent from individual
documents, and an empty field map copies the set and updates its links. Existing
destinations are refused and the source documents stay intact. The set accepts up to
32 documents, 256 MiB of archives in each direction, and 128 MiB of content XML.
Co-Work guest sessions and dry runs refuse the export.

## Tables, legends and note blocks

A schedule lists the elements of a category. A TextTable on a sheet lists anything
else: a fastener schedule, the project's data, a list of requirements. On the
desktop, **Annotate → Text → TextTable** places one: click the sheet, then edit
its Markdown table in the dialog. The first line is each column's width in mm
(`| 10 | 80 | 30 |`; `0` is as wide as the cells need), then the headings, a
`---` line and a line for each row; Apply keeps it, Esc closes the dialog.
`table` makes the same table on a sheet (paper millimetres) or in a view, with
columns, rows, merged cells and a title:

```json
table {"sheet": "A101", "at": [20, 200],
       "columns": [{"heading": "№", "width": 10},
                   {"heading": "Item", "width": 110},
                   {"heading": "Quantity", "width": 30, "align": "right"}],
       "rows": [["1", "Screw 8×220", "900"],
                ["2", "Nail 3.1×90", "4500"]],
       "merges": [{"row": 0, "col": 1, "span": 2}], "style": "KD"}
```

A cell is literal text or `{value, source}`. A source is one of:

- `{"parameter": "Mark"}`: the project information's parameter, or one of its
  built-in fields (`Project Name`, `Client Name`, `Project Number`, …).
- `{"schedule": "Wall Schedule", "field": "Area", "total": true}`: the sum of a
  schedule column, or its first row's value without `total`.
- `{"formula": "{Quantity} * 1.05"}`: numbers, `+ - * /` and parentheses, with
  `{Heading}` replaced by that column's total.

Sources are read whenever the table is drawn, so a table never keeps a stale
number. `refresh_table {id}` returns the table as it now reads and makes a
legend's or a note block's rows again from its category or items.

Its style may give the title row, the heading row and every data row their own
least height in mm (`title_row_height`, `heading_height`, `row_height`; `0` is
as tall as the row's text needs). The TextTable dialog has the three fields under
Width.

`legend {sheet, at, category: "wall", columns: ["Type", "Thickness"]}` lists a
category's types, a sample beside each name. `note_block {sheet, at, width: 90,
items: ["Fire protection", "Install as drawn"]}` numbers its items and wraps
them at `width` mm. Both are tables in the file and in `elements`, with
`kind: "legend"` or `kind: "notes"`.

`table {id, …}` edits an existing table, legend or note block; `modify` still
changes `at`, `columns`, `rows`, `title` and `width` as it does for any element.
All three are annotation: they move with Move, copy with Copy/Paste, print with
their sheet, and are drawn in the element's own layer in exports.

## Graphic schedule

`graphic_schedule {id?, name?, category?, types?, columns?, graphic_heading?, graphic_width?, wall_around?, title?, width?, style?, merges?}` makes a **Graphic Schedule** in the **Project Browser**: a schedule view (`Element::Schedule` with `graphic`) of door or window types, of which each type's front elevation is drawn in the first column, from the family's forms in the front view at medium detail (a project-owned type shows its clear opening rectangle). The drawing is vector and follows the family's Visibility Settings (`Front/Back`, `Medium`, never `only_when_cut`); edges where faces meet above 20 degrees and silhouette edges are kept, triangulation diagonals are not. A family with no drawable forms falls back to the opening rectangle. The graphic column is 32 mm wide (the `columns[0]` width; `graphic_width` asks for 8…500 mm or 0 for the default); data rows are 40 mm high when `style.row_height` is 0, and exactly `row_height` when it is set (10, 20 mm, …).

`wall_around` (mm of the model, up to 3000; 0, the default, draws none) shows each opening in a piece of its wall: that much wall in a light tone on each side and over it, and under a window; a door's wall ends at the floor, a heavier line. The opening is the outline of the family's host-cutting voids where they pass the middle of the wall (so a splayed or rebated cut shows its middle), or its width by its height, and a casing or a sill that reaches past it hides the wall behind it (`table::WallPiece`). The elevation is fitted into its cell together with its wall, so more wall draws a smaller opening unless the column and the rows grow too. In the editor it is **Show a piece of wall** and **Wall on each side**, in the project's units. It is worked out with the rows, so a sheet draws it again only when the model changes.

A Graphic Schedule is a schedule view like any other: `graphic_schedule` never takes `sheet`, `view` or `at`; it is listed under **Graphic Schedules** in the Project Browser (Schedules/Quantities), opened from there, and dragged onto a sheet or placed with `place {sheet, view: id, at}` through a viewport. Dragging and snapping work as for schedules (the pointer's frame snaps to the title block's line ends and corners and to the corners of schedules already placed). Deleting the schedule deletes its viewports; deleting a sheet keeps it in the browser.

In the desktop, **View > Schedules > Graphic Schedule…** creates one in the Project Browser with its default Door columns and opens its view tab; no dialog opens. Double-clicking a Graphic Schedule on a sheet or in the Project Browser opens its editor (as **Edit Graphic Schedule…** in Properties, also on a placed schedule's viewport; the Edit button is not in the schedule's table view); clicking an empty spot in the Graphic Schedule view or its name in the Project Browser switches Properties to the schedule. The editor has Category as a drop-down, Types as checkboxes (all or chosen), data columns as drop-downs with Add and Remove, a **Heading** text field for every data column (its `Column.label`, shown instead of the localized default), and a **Width** control for the graphic column and for every data column (0: automatic; any existing or added column can set its width). Graphic heading and Title each have their own row with the same wide text field. Dragging a table or a placed schedule on a sheet snaps its corners to the title block and the other tables/schedules (`paper::snap_drag`) like dragging a schedule from the browser. The data columns are `Type`, `Family`, `Width`, `Height`, `Sill`, `Operation` (default `Type`, `Width`, `Height`); `types` picks types (empty: every type of the category; `Family: Type` when names repeat). The rows and drawings are read from the model whenever the table is drawn or refreshed, so `refresh_table` picks up edits; the drawing is never stored in the file. `modify` renames the schedule and `delete` deletes it; deleting a sheet deletes only the viewport. `elements` reports `kind: "graphicschedule"`, `graphic: "elevation"`. The plain `legend` (placeholder sample) and `schedule` are unchanged.
