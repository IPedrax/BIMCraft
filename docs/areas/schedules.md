# Project parameters and schedules

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.
Managing parameters as a set (dictionaries, import and export, batch changes): [parameters](parameters.md).

(A distribution board's panel schedule is not one of these: it is a view of its own, `panel_schedule.rs`, in [structure and MEP](structure-and-mep.md).)

A project parameter (`Model::parameters`) is a value each element of its categories may hold in its `params`, of its kind;
a component's `params` hold its family's instance values too, so a parameter for components can't take a family
parameter's name, nor any category's own field's (`schedule::own_field`). A schedule's fields are its category's own
(`OWN` in `schedule.rs`, read from `element_json`), the project parameters for it and, for components, doors and windows, the
parameters of their families (an element's own family's first, so `parameter` and `parameter_import` make no new one for doors
or windows under a name one of their families uses, unless it is that shared parameter), or calculated: a formula over the row's
others ([below](#formulas-and-the-numbers-shown)), a field with no value leaving it with none (an unset yes or no is no). Filters compare numbers as the schedule shows
them, so two that show the same are equal. The seven schedules every project has (`schedule::VIEWS`) aren't elements
until changed or placed (`schedule::standard`), and a schedule named as one of them, in any language or case, is that one; renaming a parameter renames it in schedules and in the formulas naming it. The last of them is the sheet list (`of: "sheet"`), the project's sheets by their numbers, a category
no view draws; its fields are a sheet's Number, Name, Type, Scale (its views', or its Scale Override), Created By, Approved
By, Revision, Date, Scale Override and Title Block (its sheet type's, `Family: Type`), its current revision and that one's date, description and whom it was issued to and by, the Revision Register (a column for each
revision: [revisions](revisions.md#the-revision-register)), and the project parameters for sheets.

A door's or a window's Head Height (`schedule::HEAD_HEIGHT`, `head_height` in its JSON and in `modify`) is how high its head
stands over its level: its Elevation from Level and its height. It is worked out, never stored: Properties shows it
under Sill Height, schedules and tags read it, and setting it moves the sill (`heads_at` in `commands.rs`). Sill Height is
above the same level, so the two differ by the height. A project
parameter, a family parameter or a schedule's calculated field that has the name already keeps it, so a file made before
this opens and reads as it did; no new project parameter of the name is made for doors or windows (`parameter`,
`parameter_import`). A family's own Head Height and the worked-out one share a schedule's column: each element shows its own.

A type's Type Mark (`type_mark.rs`), W1 for every wall of one build-up, is a text project parameter of the types, under one
GUID in every project. Every category with types has the field from the start; the parameter itself is made when a type is
first given a mark (`type_parameter {category, type, values: {"Type Mark": "W1"}}`, or its row in Type Properties), so a
project that uses none holds nothing for it. It can be renamed or deleted as any parameter can; renamed, a command that names
`Type Mark` still means it (`type_mark::read`), unless the project has another parameter of that name. A project that made its
own Type Mark keeps that one, under the GUID it was made with, and a component family with a Type Mark of its own reads that.

A Manufacturer, a Fire Rating and the rest of a type's, a door's and a room's are there the same way
([which categories have which](parameters.md#the-parameters-every-project-has)); a schedule of several categories offers the types' too.

A Mark and a Comments field (`type_mark::ALL`) are there the same way, for each element of every category that has no Mark of
its own: made when first given a value, each under one GUID in every project. A family's own Mark or Comments wins for its
components. Planting schedules, whose rows are plants, don't list them.

Every placed element has a Level and an Elevation from Level (`schedule::FROM_LEVEL`) in its schedule. The level is the one it
is on, else the highest building story at or below it, worked out and never stored ([levels](levels-walls-roofs.md)); the
elevation is how high it stands over that level by the point its own height setting measures: a window's or a door's bottom, a
wall's, a column's or a stair's base, a floor's top, a ceiling's or a soffit's underside, a
downspout's foot, a run's centre line at its lower end, a steel connection's lowest point. A fascia and a gutter stand as their roof does, and a part as its host.

Windows joined into one (`window_units.rs`) are worked out, never stored: `Model::window_units(wall)` reads one wall's openings, kept
until the elements, types or families change. Two are of one unit when a gap of up to 25 mm parts them side by side with their heads or
their sills in line, or one over the other with a side in line; a wider gap holds a stud, and they are two. They must stand in the same phases and
design option, and a window that touches a door is of no unit. The text value Window Unit (a parameter of windows under one GUID, made
when a window is first given it by `modify {params: {"Window Unit": "A"}}`) joins windows next to each other up to 300 mm apart that have the
same text, and parts those whose texts differ. Every window has the fields Unit Width, Unit Height, Unit Count, Unit Size ("(3) 3⁰5⁰", or "(2) 3⁰5⁰, 5⁰5⁰" where they differ), Unit Overall Size ("9⁰5⁰"), Unit Mark (the text, else the mark of the first
along the wall), Unit Head Height and Unit Sill Height, its own where it stands alone; a project parameter of the name is read instead. These always describe the whole
unit: a filter that hides one of its windows doesn't change them. A window schedule with `by_unit`
(One Row per Unit) lists each unit once: Count counts it as one, Unit Count its windows, a totalled field adds its windows up, and one that
differs among them reads `<varies>`.

A ramp's Slope is a percentage in its schedule and, with nothing over it to say so, `8.33%` in a tag, `1 : 12` where the
project is in feet and inches, or degrees where its units say slopes are (`schedule::field_text_with`).

A wall sweep schedule (`of: "wallsweep"`) has one row per sweep with a measurable run. It lists Wall, Profile,
Type, Level, Length and Volume by default. Id identifies the sweep itself. Selecting the row selects its wall.
Length follows the placed profile's area centroid between the stops, including any offset and excluding interruptions
at openings. A curved sweep uses the radius at that centroid. Vertical sweeps sum their clear heights. Volume is the
profile area less any holes, multiplied by that length. Both quantities assume square ends, with no allowance for
mitres or returns. The host wall's own quantities stay unchanged.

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
masses, mass floors, framing members, sheets and parts, which are counted in what they are parts of) and the fields they share (`SHARED`): Category (the element's, as elements name theirs), Family, Type, Level, Count,
Width, Height, Length, Thickness, Area and Openings Area, each its own category's field of that name where it has one
holding the same and empty where not; a door's or a window's area is width by height. A wall's, floor's, ceiling's and
roof's Area is the net surface `Model::quantities` works out (a wall's one face; a slab's or roof's surface by its slope),
not a gross area; a roof's plan is its own `Plan Area`, and a floor's too. And Material, its type's structure layer's (or
its thickest's), a run's type's or a family's first material parameter's. Its filters, sorting, grouping, totals and
calculated fields are any schedule's; only it lists categories.
Three categories have rows that are no elements, made in `schedule::sources`: `irrigationzone`, a row for each irrigation zone
([irrigation](irrigation.md#schedules)); `massfloor`, a mass at each level it crosses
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

## The grid on screen

A schedule in the window is a grid (`ui-egui/src/schedgrid.rs`) that lays out only the rows and columns in sight. Its headings and
its first column stay while the rest scrolls; the ones that stay are dropped where they would take more than half the window.
How each view of a schedule is scrolled, zoomed and picked (`schedgrid::View`, by `Sheet`) is the window's, never the project's;
every change to the schedule itself goes through the `schedule` command (`BimApp::change_schedule`), so it is one undo step.

| At | What it does |
|---|---|
| A cell | A click picks it and its row's elements; a drag, or Shift with the arrows, a range, whose count, sum and average are said below. A right click filters by its value or leaves it out |
| A row's number | Picks the whole row |
| A heading | A click picks the column's cells, with Shift every column from the one picked before; a drag moves the column. Its arrow or a right click opens the menu: sort, rename, total, format, insert, hide, freeze |
| A heading's right edge | A drag sets the width on paper (`Field::width_mm`, 5 px a millimetre at zoom 1); a double click lets go of it, and the column fits its cells |
| The keyboard | Arrows, Tab, Home, End and the Page keys move; with Ctrl to the ends; Ctrl+A every cell; Ctrl+F the search, whose Enter goes to the next match and Shift+Enter to the one before; Escape lets go |
| Ctrl with the wheel, or a pinch | Anywhere over the grid, headings and empty ground too: zooms from 50 to 300 % about the pointer, the cell under it staying there. Zoom to Fit (Ctrl+0) puts it back |

Over the grid stand the schedule's name, what its checks and its snapshot say, Find with Replace, and the zoom. A selection made in
another view brings its first row into sight.

### Its tab on the ribbon

A schedule opened, or made the active view, brings up its contextual tab, **Modify Schedule/Quantities**, once: another tab picked
over it stays until a schedule is opened again, and leaving the schedule goes back to the tab that was open before
(`BimApp::follow_schedule_tab`). The rows picked don't change it to Modify | Doors, and a tool's or a sketch's own tab goes before it.

| Panel | What it does |
|---|---|
| Fields | Schedule Properties at its fields, with a calculated value to write, or at the picked column's format; Calculate Total |
| Columns | A field put in after the column picked, columns taken out, renamed, moved, frozen, made as wide as typed (nothing typed: as their cells need), hidden and shown again; Show Hidden Columns shows them dimmed (`schedule::table_with_hidden`), which a sheet and an export never do |
| Rows | Sorted by the column picked; filtered by the cell's value, or without it; the filters cleared; the Filter and Sorting tabs; a row for each instance; the rows numbered in a first column; in a room schedule, [Rooms](#rooms-not-placed-yet); Delete Rows. Highlight in Model opens the plan the selected elements are in; Selected Only leaves their rows |
| Headings | One heading written over those of the columns picked, or taken away; the headings over the columns, or down a side on a sheet |
| Appearance | The style of every row, column or cell picked ([styles](#styles-of-rows-columns-and-cells)): text type, colours, bold, alignment, border and a row's height; all of them cleared. As on Sheet: the fills, stripes, conditional looks and letter case the sheet has. The columns' alignment, text type, borders and conditional formats, the Formatting and Appearance tabs, and their first look put back |
| Data | [Spreadsheet](#to-a-spreadsheet-and-back), and [Check and Compare](#checks-and-what-changed-since-an-issue) |

What acts on columns acts on all those picked, as one undo step, and is grey, its tip saying why, until some are. **Delete Rows** names
the elements and asks, since they go from the project; it is grey over rows of a part of something else (a curtain panel, a gutter, a
storey of a stair), whose element would go whole. A material takeoff's tab has only what works on one (As on Sheet, Highlight in Model, Selected Only,
Spreadsheet, Compare), a graphic schedule's its Edit. A panel schedule, a column schedule and a reinforcement detail have bars of
their own and bring no tab up; over any table the Modify tab has none of a drawing's tools.

The tab is a table, `PANELS` in `schedgrid/ribbon.rs`: a button more is one entry, `button(icon, label, tip, Do(act))` or `List(list)`,
with `.needs` (what must be picked, or why not), `.lit` and `.shows` (which schedules have it). Its act gets the schedule as the grid
reads it (`Shown`) and asks for a change (`Asked`), so it is one `schedule` command. Edit Tools and the preset editor know its panels
under `Modify Schedule`.

## Typing in the grid

A cell is written by `schedule_edit {schedule, set: [{ids, field, value}], dry_run?}` (`schedule/cells.rs`), which the CLI, scripts and
MCP run as the window does. `cells::kept` says where a field's value is kept, and the command that sets it anywhere else writes it:

| Kept in | Written by | For instance |
|---|---|---|
| The element | `modify` | A mark, comments, a room's name and number, a window's sill over its level, a level, a type, an instance parameter, a pick from a key table, a phase |
| The element's name, which others follow | `rename` | A level's and a sheet's name |
| Its type | `type`, `type_parameter`, `family` | A door's width, a type parameter, a family's type's value |
| A key table's row | `key_table` | What a pick's row says: not typed in the schedule, since every pick of the row reads it |
| Nowhere: it is worked out | | An area, a count, a formula, a height up to a level, a thickness of layers |

After writing, the cell is read again, and one that doesn't say what was typed is taken back. A cell that can't be written is
left out and said in `refused` with its reason, and the others are written, all in one undo step; two cells that give one type
different values refuse the second. When the whole leaves the project wrong (`Model::check`), up to 400 cells are tried one by
one and only the wrong ones left out; more than that change nothing. A text is read as typed: a length in the project's units or
with its own (`2.1 m`), an area in the unit shown, a decimal comma where there is no point.

In the window (`schedgrid/edit.rs`) a double click, F2, Enter or typing opens the cell, with what may be chosen there listed under it
(`cells::choices`); Enter writes and goes down, Tab goes along the row, Shift+Enter starts a line in a text, Escape leaves it. The next cell is the one
that stood below before the write, wherever the sort takes either row (`View::follow`), and what is typed faster than a slow frame waits
for its cell (`View::late`). A yes
or no turns over at once. Ctrl+D fills a range from its first row; the square at the range's corner, dragged down, goes on in its
series (`cells::series`: `D-01`, `D-02`). Copy and paste are a spreadsheet's (tabs and lines), one cell pasted over a range fills
it; Delete clears cells, never elements; Replace All, beside the search, is one undo step. Cells that can't be typed in are paler and
say why under the pointer. A type's cell changes every element of the type, and the status box says how many. A grouped row's cell
writes all the elements the row lists.

## Photos in cells

A project parameter of kind `image` holds a picture: `parameter {name: "Photo", kind: "image", categories: ["component"], scope:
"type"}` gives every furniture type a photo, an instance one each element its own. A value is `{"picture": id}`, one of
`Model::images` (`photos.rs`), so deleting, purging, copying into another project and undo follow it as they follow a material's
texture; `Model::check` refuses one the project hasn't got. Sorting, filters, conditional formats, CSV and IFC see the picture's
name; formulas refuse it. A material's and a railing part's values are kept elsewhere and can't be pictures.

- **Giving one**: `modify`, `type_parameter` and `schedule_edit` take a picture's id, its name where only one has it, or a file's
  bytes, `{name?, png: base64}`; `picture {path, name?}` brings a file in. PNG, JPEG and WebP; a phone's photo comes in upright,
  one over 1024 px a side is halved until it fits. A name another picture has gets a number. A picture no value or material uses
  any more is taken out when the value that held it changes, in a cell, by `modify` or by `type_parameter`
  (`photos::tidy`); one brought in with `picture` and not used yet stays. Opening a project reads each picture's size alone;
  its pixels are read the first time it is shown (`Picture::levels`). On a sheet the window sends each picture to the graphics
  card once, however many cells show it and through edits (`pictures.rs`).
- **In the window** (`schedgrid/photos.rs`): Insert Photo Column in a heading's menu adds the parameter and the field in one undo
  step (`photos::column`), each type's photo where the category has types. Ctrl+V puts the picture on the clipboard in the cells
  picked; double-click, Enter or Load Photo… asks for files, the first for that cell and the rest for the rows below, one for each
  row that shows another photo; Delete clears; copy, paste and fill take a photo along. Every row is 76 px high while a column of
  photos shows. A photo is scaled and sent to the graphics card once, by its picture's id.
- **On a sheet** (`sheet.rs`): a row with a photo is at least 25 mm high (less, or more, as `row_height_mm` says) and an unsized
  column 30 mm wide; the photo is fitted whole, by the column's alignment. The PDF embeds it at up to 300 dpi (`pdf.rs`).
- **In a workbook**: the photo is over its cell and its name under it, in `schedule_export` and in the plain `.xlsx`. The name is
  what comes back: a file brought back untouched changes nothing, another picture's name gives that picture, and a name the
  project hasn't got is refused.

## To a spreadsheet and back

`schedule_export {path, schedules}` writes schedules to be worked on in a spreadsheet, and `schedule_import {path}` brings back what was
typed there (`schedule/exchange.rs`; the workbook itself is `xlsx/book.rs`). The files `schedule {path}` and Export write are for
reading only and are as they were.

**The workbook** has a sheet for each schedule. Numbers are numbers in the project's units, the unit in the heading (feet and inches
counted in feet), shown with the field's decimals. What can't be typed in (`cells::editable`) is grey and locked; there is no
password. A cell with a choice has a drop-down (`cells::choices`), which insists on its list for a type, a level, a phase, a material, a pick from a key table or
a yes or no while its whole column has one list. Totals are formulas where the column's cells are what the total adds. Out of sight are a
first column with each row's key (its first element's GUID, `/2` for an element's second row) and the sheet `_BIMCraft`: for each
schedule its GUID, its columns' fields, kinds and units, what each cell said, and the elements of a row that lists several.

**Brought back**, a sheet is known by its key column's heading, a row by its key and a column by its heading, so sheets may be renamed,
rows sorted or taken out, and columns moved or added. Each cell is held to two things:

| The file against what it was written with | The project against it | |
|---|---|---|
| The same | | Nothing to do, whatever the project says now |
| Other | The same | A change |
| Other | What the file says | Done already |
| Other | Other too | A conflict: the project's stays unless `resolve: "file"` or `take` names the cell |

Changes go through `cells::write_cells`, `schedule_edit`'s own code, all schedules in one undo step, and what it refuses is said by the
cell's place in the file. A number is read in the unit the file was written in, whatever the project's is now; a text with a unit of its
own is that. A row without a key makes no element, a copied row is refused, a row taken out deletes nothing.

**A text file** (`.csv`, `.txt`) holds one schedule, its separator, quotes, title, headings, totals and decimal comma as asked. With its
GUID column it comes back too, held to what the project says now, since it can't say what it was written with.

In the window the **Spreadsheet** list on the schedule's tab (`schedgrid/exchange.rs`) exports the schedule or all of them and imports: the import is
tried first (`dry_run`) and its changes, conflicts and refusals listed, and only the ticked cells are written.

## Checks, and what changed since an issue

`schedule_check {schedule, checks}` holds a schedule's cells to rules (`Schedule::checks`, `schedule/check.rs`): a field has a value
(`required`), no other element has the same (`unique`; of a value the type keeps, no other type), it is in a `range`, it is `one_of` a
list, or a `formula` holds, written as a calculated field's and kept in the units it was written in (`Check::units`). A check may be of any field of the category, scheduled or not, and may say
its own `message`. Only `required` minds an empty value. In an `exact` schedule a range and a list
compare what the cell reads and a formula the exact numbers, so 900.4 shown as 900 is within a `max` of 900 and fails
`Width <= 900`; with shown numbers they agree. `check::problems` finds the cells that fail, reading one row for each element
through a schedule of the checks' own (the same filters, order and calculated fields), so that a row of several elements names the ones
that fail. A parameter renamed is renamed in the checks, one deleted takes its checks with it.

`schedule_snapshot {name}` keeps what schedules say under an issue's name (`Model::schedule_snapshots`, `schedule/snapshot.rs`): for
each row its elements' GUIDs and its values. `schedule_compare {schedule, snapshot | path}` says what changed since, up to now or up to
another snapshot (`to`), or from the same schedule of another project file. Rows are matched by the elements they share, never by place;
between several (a grouped row, a takeoff's), by what they say in words first. A number that reads the same as the schedule shows it has
not changed. A snapshot has a GUID, which a schedule compared with it holds (`Schedule::compared`), so it may be renamed; it is no
library entry, since an older version refuses a whole file for a kind of entry it doesn't know.

The grid marks what fails in red with a corner, what changed in amber, saying what it was, and new rows in green at their number
(`schedgrid/checks.rs`, which keeps them with the table they were found in). On its tab **Check** has the checks, **Compare** the
snapshots; over the grid **Problems** goes to the next one, **Changed since** lists what changed, rows that are gone too. A sheet has the marks only
when asked (`on_sheet`, `mark: "sheet"`), as fills of its cells, over the conditional ones (`snapshot::mark`).

## Rooms not placed yet

A building's programme can be written in the room schedule before there are walls: `room_add {rooms}` makes rooms with a number, a
name, a type and parameters' values and no place (`Element::UnplacedRoom`, `rooms/unplaced.rs`). They are of the category
`room`, so a room schedule lists them beside the placed ones and their cells are typed in the same way; their level, area and
other sizes are empty, not zero, and the field **Placed** says no. Nothing that asks where a room is sees them: plans, tags, the
building code's checks and IFC match `Element::Room`.

`room {point, place}` puts one between walls: the same element, so its id, GUID, name and values stay. `room_unplace` takes a room
off its plan again: its tags go, and the floor and ceiling made for it unless `keep_finishes`. In the window, a room schedule's
tab has a Rooms list (Add Room, Place Room, Unplace Room), and the Room tool's Options Bar picks which room a click places,
going on to the next one not placed.

## Lists of views, symbols and materials

Three categories whose rows no wall or door is (`schedule/lists.rs`):

- `view`, Revit's View List: a row for each view, with its kind, its scale, its level and the sheet it is on.
- `materiallayer`, a material takeoff: a row for each layer and framing of each wall, floor, roof and ceiling. An element has many rows,
  so what is asked of a row (a pick, a check) is asked of its element, and its cells aren't typed.
- `annotation`, the symbols of annotation families placed in views.

A sheet with `unlisted` (Hidden from Sheet List in Properties) is on no sheet list; it is printed and exported as any other.

## Keynote legends

A schedule of `keynotes` lists the keynotes in use by key, each once with its text; New Schedule names it Keynote Legend.
Its table, file and fields are in [classification](classification.md#keynotes).

## Graphical column schedules

`column_schedule` makes a view that draws the project's columns side by side against its levels (`Element::ColumnSchedule`,
category `columnschedule`; `column_schedule.rs`). It isn't a table of fields: it is a view of its own, as a rebar detail is, that
goes on a sheet with `place` at its own scale and prints with it. It holds only what is chosen: the scale, the kinds of column, the
levels it runs between and the ones it draws no line for, whether like places are drawn once, whether columns off the grid lines
are in it, and how many stand in a row. `layout` works out the rest from the model each time.

- **A place** is where columns stand within 5 mm of one another in plan; its stretches run from the bottom up, each with its type.
- **A location** is the two grid lines nearest the place that cross, letters first: `A-1`. Off them, it says by how much,
  `B(-200)-1(300)`, positive to the north and the east. A line counts as near by its drawn length, so of two lines that lie on one
  another the one that reaches the column names it. With no two lines that cross, the location is the point.
- **Drawing** (`sheet/columns.rs`): heights at the view's scale, strips as wide as the type within 2 and 12 mm on paper, types
  lettered up their side, locations in a row of cells. Each strip belongs to its column, so a view can pick and highlight it.
- **Its picture** (`render`) is as large as its paper, at 5 px a mm, made smaller to fit the `width` and `height` asked for and never
  more than `render::png_within` allows: a tower at 1:1 would take gigabytes.

In the window, View > Schedules > Graphical Column Schedule makes one and opens its tab (`columnsched.rs`), with its choices in a bar over the
drawing. A click on a strip selects every column it stands for. A deleted level is dropped from what the view names.

## The order of texts

A field sorts its texts letter by letter in any case, with the numbers in them by value (`by_numbers` in `schedule/rows.rs`): D-2,
D-2b, D-3, D-10, and Fixed 600 x 900 before Fixed 1200 x 1500.

## How a table is kept

A schedule makes a row once and keeps it (`schedule/rows.rs`). After an edit, only the rows the edit reaches are made again and
put back where they sort; totals and groups are then added up from the rows. An undo or a redo is one more edit. What each field
reads says how far an edit reaches (`schedule/depends.rs`):

| The schedule's fields read | Made again after an edit |
|---|---|
| Their element, its type, its host and its level: marks, types, sizes, lengths, phases, project and family parameters | The rows of what changed and of what points at it |
| The room a component is in | The same, while only components, doors and windows changed; else every row |
| A wall's area, openings' area and volume | The same, and the walls near the one that changed |
| A room's area, perimeter, volume and finishes | The rooms of the levels whose bounding walls, columns, lines or openings changed; every row when a roof, a slab a column is attached to, or a kind not known to be harmless did |
| Anything else: a floor's area, a member's bars, a circuit's load | Every row |

A level, a type, a family, a material or a project setting changed makes every row again, on every core. A tag, a view, a sheet's
viewport or a schedule's own look makes none. A material takeoff, wall sweeps and fascias are kept whole until something built or a
setting changes; a keynote legend, until a tag does too.

What only plans show (`visible_in`) is left out after the rows are made, so a view or a crop changed makes none again, and the
same rows serve every sheet the schedule stands on.

A schedule or a panel schedule goes on as many sheets as it is placed on, once on each (`Model::check`, `tables_placed`); every
other view goes on one. A placement holds only its spot and its turn: the columns, widths, filters and looks are the
schedule's, so a change shows on every sheet, and the table is worked out once for all of them. Place View on a sheet lists
every schedule that isn't on that sheet. Deleting the schedule takes it off every sheet; deleting one placement, off that one.

**Filters joined by and and by or** (`schedule/matching.rs`). A schedule lists the elements that match all of its filters, or any of
them (`Schedule.matching`, `match` in the command). Filters of one `group` count as one and join the other way round, so all with a
group is `(A or B) and C`, and any with one `(A and B) or C`. On the Filter tab the first list says all or any, a frame holds a group,
and + Or (+ And, where any will do) beside a filter puts another with it: the same again, which changes no row until it is edited. Filter
by This Value and Leave Out This Value narrow what is listed (`Match::narrowed`): where any will do they go with every choice. A
view's filter (`ViewFilter`) holds every rule and refuses a group.

`Schedule.visible_in` (List, on the Filter tab) lists only what plans show, before its filters: `"sheet"`, the plans on the sheet it stands on
(everything where it stands on none, and its own page says so); or plans by name, wherever it stands. The plan is the judge
(`render::shown_in_plan`): its own passes draw the elements, cropped as it is, and what they leave ink of is listed, so its
range, graphics, filters, phase and detail level count, and a window in a two-story wall is on its own floor's sheet only. A plan cut above
the doors' heads draws no doors, and lists none. What something else covers is listed still, and a room by its area, not its label. The list is kept with the model for each plan
(`Derived::plan_list`), so the schedules of a sheet ask it once. Sections, elevations and 3D views don't count: they see
through to the far side of the building. A part's row (a curtain wall's panel, a roof's fascia) goes with its element. A plan
deleted is forgotten, and a schedule left with none lists nothing and says so, never everything. `schedule {sheet}` gives the
table and the file as that sheet has them; a table's cell on a sheet (`table.rs`) reads the schedule as that sheet has it. A
total quoted to a reviewer (a building's area, its occupants) belongs in a schedule with this off.

A keynote legend with it lists the notes *tagged* in those views ([classification](classification.md)), and takes sections,
elevations and details of them as well as plans (`may_list`).

## Fields from elsewhere, text, and shares

`schedule/belongs.rs` gives an element fields of what it belongs to: `From Room: Name`, `To Room: Area`, `Room: Number` (a
component's), `Host: Type`, `Level: Elevation`, `Project: Client Name`. A source's fields are those of its own category's schedule
and hold what they hold there; `fields_for` adds the ones a schedule names to its category's, and `belongs::all` lists every one for
the window. The `schedule` command's reply lists them under `sources`. A door goes to the room on the side it opens to and from the
one behind it, looked for just past the wall's faces; its `swap_rooms` says the two the other way. A parameter renamed or deleted
is followed in `Host: …` too, and never in a formula's quoted text (`formula::renamed`). How far such a field reads is in
`depends::belonging`: the room's name and number as far as a component's own `Room Number`, a wall's type no further than the door
that points at it, and what is measured of either, everything.

`schedule/formula.rs` is a layer of text over the formulas of numbers. The reader is a family's (`family::parse_text`), and what is
of numbers alone is worked out as before, over its units (below). Besides, text goes in quotes and is joined by `&`, compared and
cut (`upper`, `lower`, `trim`, `len`, `left`, `right`, `mid`, `contains`, `number`, `hasvalue`), and a name with other letters goes in
brackets: `Mark & " / " & [To Room: Name]`. Each piece a number is made from text is worked out first and stands as that number
(`With::reduced`), so a length stays one through an `if` that compares text. `formula::check` says before anything is worked out
what doesn't go together. A number in text is how many of the formula's unit it is, to two places; a field with no value adds
nothing to a text, and leaves a number with none.

A field with `of_row` is worked out last (`schedule/late.rs`), from the row as it shows: a group's sums and its Count among them, and
what a column adds up to over the schedule (`total(Area)`) or the row's group by the first sort field (`subtotal(Area)`). A
percentage is `100 * Area / total(Area)`. It reads the schedule's own columns alone, hidden ones too, and nothing sorts or filters
by it.

A column is reckoned one way: `total`, `middle`, or `least` and `greatest`, together a range (`2000 – 4000`). Its `format` may name a
`unit` of its own, which its heading, its totals, what is typed in it and a file's column are in too. `zero` and `empty` are what
its cells say for zero and for no value, on screen, on a sheet and in the file `path` names, never in the data; a totals row says
`zero` alone.

## Formulas and the numbers shown

A schedule's formula works over what its fields are (`schedule/reckon.rs`), not only how many: a length times a length is an
area, `+`, comparisons, `min`, `max` and `if`'s branches need the same on both sides, and `check` refuses the rest in words
when the formula is written. A number with no unit beside a length, an area or a volume is in the units the formula was
written in (`Field.units`): `Area / 150` is square feet per person in a feet project, and stays so when the project's units
change. The `schedule` and `modify` commands give a formula the project's units when it is made or changed
(`schedule::settle_units`). `round`, `roundup` and `rounddown` round in those units, settled to six decimals first, so 3
is never rounded up to 4 by float noise. A formula with no `units` is from a file before format 27: the family formula engine
reads it as it did, in mm, m² and m³, over areas as `elements` tells them (0.01 m²), and its results don't change.

A schedule's rows read areas, volumes and perimeters unrounded (`commands::element_facts`, `EXACT`): 450 sq ft is 450, where
`area_m2`'s 41.81 is 450.04. Rows that differ by less than those places still group as one.

`Schedule.calculate` says what totals and formulas take: `shown`, a new schedule's, the numbers its cells show, in each
column's own decimals, so that a sheet can be added up by hand; `exact`, a file's that doesn't say, the values as they are.
The steel templates are made exact. Only what reads a cell rounds it (`Reckoning::counted`): the table's own cells, which filters,
grouping and an agent's reply read, stay exact, so a 12.5 mm bar shown as 13 mm is still 12.5 there. A file in the project's
units has the numbers shown (`as_printed`). The reply says which (`calculate`): its rows are exact, its totals add the numbers
shown. A grouped row adds its members' shown numbers, not the exact ones, so grouping changes no total; over many members that
drifts from the exact sum (200 rooms of 100.4 are 20,000, not 20,080), and `exact`, or more decimals, gives that. A formula
written in other units than the project now shows has no shown number to read there, and reads the exact ones.

A file (`FileUnits`) has the project's units, as numbers, with the unit in the heading; feet and inches are counted in feet.
`units: "metric"` on the `schedule` command writes mm, m², m³, W and m³/h, as the command's reply always is. The bar lists' files are metric.

## Ready-made schedules

`schedule {template}` makes a schedule whole, and `schedule {templates: true}` lists what there is, from one table
(`ready_made::ALL`): Door, Window and Room Finish Schedules, Room Finish Quantities, a schedule of each finish's totals (floor,
base, wall and ceiling) and Room Areas, beside the bar lists, the Materials Summary, the Plant List and the
[Area Summary](area-plans.md), which keep code of their own. New Schedule lists all but those four at its head, over the categories, with each one's
headings and what it adds shown before it is made. What it makes is a schedule like any other, changed after as one likes.

- `ready_made::plan` works out what making one would do and changes nothing, so the window shows it; `fill` does it.
- The Door and Window Schedule every project has are filled while they are as a new project has them, placed or not. Once
  changed, they are left alone and another is made with a number after its name. The reply says `filled` or `made`.
- The parameters its columns read (Fire Rating, which is the door type's; Hardware Set and the rooms' four finishes, each element's) are
  of [those every project has](parameters.md#the-parameters-every-project-has), made for all their categories and named in
  the project's language: two projects of two languages agree on them. One the project has already is used as it is, an
  instance's Fire Rating too; text of other categories' elements is given this category too. One in the
  way (a number, or a type's) is never changed: its column is left out, the reply's `notes` say so, and the window keeps the
  note over the schedule until it is dismissed (`ScheduleNote`, worked out again only when the project changed). Once the
  column can be there, the note offers it: `add_left` puts it in its place and `schedule {template, name, fields}` makes the
  parameter it needs, the schedule's filters, sorting and way of working things out left as they are.
- The finishes stay text: a kind can't change once there are values. An office that wants finish codes with a legend makes a
  key table and a parameter of its own for it, under another name (`Floor Finish Code`).
- A door family's own Fire Rating is its doors' alone: the project's is made all the same, for the others, and the two share the
  column. A parameter dictionary the project has loaded isn't read; a note says to import from it first.
- Room Areas adds up the rooms, inside their walls. It is less than a building's square footage.

- Stair Schedule is of category `stairstorey`, a row for each storey a stair climbs (`Row` of `schedule/rows.rs`): its number, the
  level it leaves and the one it reaches, its width, risers and treads. Its rows come in the order of the numbers.

### Room finish quantities

Room Finish Quantities lists each room's four finishes, each with how much of it the room takes; Floor, Base, Wall and Ceiling
Finish Totals list each finish once, added up over the building (a grouped schedule, sorted by the finish), rooms with none
given in a row of their own. New Schedule offers the four as one entry, Finish Totals (`ready_made::Set`), with a tick for each
and those the project has greyed; the command has a `template` for each. They read the finishes the Room Finish Schedule does, so what is typed in one is in all.

Floor Finish Area, Base Length, Wall Finish Area and Ceiling Finish Area are fields of every room, worked out when read and
never stored (`rooms/finishes.rs`); a project parameter of the name is read instead, as with Head Height. The rules:

- Always at the walls' finish faces, wherever the project measures rooms, so the floor's area is not the room's Area in a
  project that measures at centre lines. A room that isn't enclosed, or has no place yet, has none: blank, not zero.
- A wall goes from the room's bottom to its top (Unbounded Height, listed beside them as Height), and no higher or lower than the wall
  itself stands: under a roof it is attached to, or as its profile was edited. A ceiling does not stop it: set the room's
  Upper Limit and Limit Offset to the ceiling's height.
- A room taller than the walls it was found among (a living room of two storeys, a wall for each) takes the walls over and under
  them too, whatever their level, with their doors and windows, where they overlap in plan with the one below or stand on a
  separation line. Where two overlap in height it counts once, the wall the room was found by first. A wall that stands over the
  room's floor, away from its walls (a balcony's edge), is not counted.
- Doors and windows in the room's walls are taken off by their width and height, on both sides of a wall two rooms share.
- The base stops at doors, whatever their sill, and at windows down to the floor.
- Columns that bound the room take the finish; room separation lines and curtain walls take none, nor a base.
- The ceiling's area is the floor's: a sloped ceiling, a stair's or a shaft's opening and the floor inside a doorway are not counted.
- A frozen room's edge whose wall has moved goes the room's full height, with no openings.

Each room has one finish for each surface. A finish for each wall, and one that stops part way up, are not there yet.

A new ready-made schedule is a row of the table, with its translation in the project's catalogs; nothing else needs to know it.

A file inserted into a project that has its own Door Schedule brings its Door Schedule as an ordinary one, numbered
(`insert.rs`, `second_standard`).

## A phase, design options, links, and a schedule within another

- `phase` and `phase_filter` list what a view of them shows; `options`, for each set, the elements in the option chosen and those
  in none (`schedule/scope.rs`). A schedule with none of them lists every phase and every option. Renaming a phase, a filter or an
  option renames it here; deleting one leaves the schedule without it.
- `linked` lists what loaded links build beside the project's own, by the same filters and sorting. `Link: Name` says whose a row
  is. A linked element's id is no element's of this project, so its row has none: it is not picked, typed in or deleted.
- `embed` is a schedule within one of rooms, levels or walls (`schedule/embed.rs`): under each row, the doors, windows and
  components that stand there, their fields in the outer columns from the second. They are bands (`Band::within`), so the outer
  schedule's rows, totals and files' element ids stay as they are.

## Your own tables

A key table (`key_tables.rs`, `Model::key_tables`) says what goes with a word: a use and its area for each person, a finish and
its maker, a room's function and its rates. It has columns, each of a kind, and rows, each under a key; the table, its columns
and its rows are library entries (`Kind::KeyTable`, `KeyColumn` and `KeyRow`, named `table: name`), so a rename keeps their
GUIDs. `key_table` makes and changes one, `key_table_export` and `key_table_import` take it to a spreadsheet and back (rows by
key, a unit in a heading being what its numbers are in; what can't be read is refused by its row and the rest comes in).

An element holds only which row it picks: a project parameter of kind `key` with a `table`, its value the row's key in memory and
the row's GUID in a file (`Model::rekey_picks`), an element's own, its type's or a material's, for any category but the project and
title blocks (a type parameter may be for materials too: each holds its own value). Each column is then a read-only field of the category (`key_tables::looked_up`), worked out when read, so
schedules, formulas, filters, conditional formats and tags have it and a change to the table reaches every element at once with
none of them written. The field is called as the column is where the pick is named as its table (`SM per Person` of the pick `Use`
from the table `Use`), else with the pick in front (`Floor Finish Maker`), so four finishes of a room come from one list. No
pick, no value: blank, never zero.

A name is one field of a category: `key_tables::check` refuses a column, a pick or a parameter that would make two, and says who
has it. Renaming a key, a column, a pick or a table is followed by what names it (`key_tables::follow`), and a pick named as its
table is renamed with it, so no heading changes. A row that is picked goes only
with `replace`, and a column that a schedule, a view filter or a tag reads doesn't go until they stop. Insert from File and a
paste bring the table, or the columns and rows they need where the project has it, and say which rows stay as the project has them
and which columns would clash with a field here (`key_tables::bring`).

In the window, Manage > Key Tables (`crates/ui-egui/src/key_tables.rs`) lists the tables and types in the one picked, through a
grid (`cells.rs`) that draws and reads the keys and says what was done (`Did`). Typing goes over a cell, and the arrows then take
the value and move; F2 or a double click edits it in place. Tab goes right, Enter down, back to the column a run of Tabs began
in; past the last row is the row to add, made once its key is typed. A paste over the keys goes by key, as an import does,
elsewhere by place; one value fills the range picked; each cell and each paste is one undo step, and Ctrl+Z there goes no
further back than the window's opening. What can't be taken stays in red until put right or let go (Escape). A key typed over is
renamed and its picks follow. Use On… makes the pick's parameter; Properties and Type Properties give a pick a drop-down
(`key_tables::pick_list`), with what its row says under it; a click on Used by selects what picks the row (`key_tables::picking`). Schedule Properties marks such fields with the pick they come by.

## Groups, their headings and totals

A sort field may head and close the groups it makes (`Sort::header`, `footer`, `count`; up to four fields do). The heading and the
totals of a group are **bands** (`schedule/groups.rs`): they stand between a table's rows (`Table::bands`, each with the row it is
before) and are never among them. So a row stays its elements', and typing, checks, snapshots, Find, Excel and formulas read the
same rows with groups or without. `Table::lines` reads both down the page. A footer adds up the totalled fields and Count, of its
group's elements, also where `grouped` makes one row of several of them, and areas as they are rounded; a sum an open area is in
says so. `Schedule::no_grand_total` leaves out the row at the end. Area Summary is made of these ([area plans](area-plans.md)).
`groups::said` words a band: a text by itself, a number after its field's name, `Mark: none` for an empty one, `Total` before a
footer that adds something up, and how many elements it is of, but for a footer whose Count column says it.

- **Kept:** the bands are made with the table and kept with it (`rows.rs`): an edit that changes one row groups the rows again and makes
  no other row, and turning a 3D view makes nothing.
- **On a sheet** (`sheet.rs`, `Reading`): a heading stands across the table in the headings' lettering, bold, a step in for each group
  round it; a footer has its totals under their columns and says what they are of over the columns before them. The rules between
  columns stop where a text stands across them. The stripes go by the elements' rows.
- **In the grid** (`schedgrid/groups.rs`): lines that can't be picked or typed in, headings on the bar's colour and totals in bold under a line; the arrows go over them. Selected Only hides them.
- **In files** (`groups::laid_out`): `path` and `export` write them as rows of their own. The workbook that is edited in Excel and
  read back (`exchange.rs`) has them too, with the key `total` as the totals at the end have, and reads nothing back from them. With
  them the total at the end is a number, not a formula, which would count a group's rows twice.

`Field::over` is a heading over a column's own; columns side by side that say the same share it. A file with one row of headings
has both in one (`Column::full_heading`).

## Filters of several values, blank lines, row numbers

- A filter's `op` may be `between` and `not-between` (`value: [from, to]`, the ends counted in) and `one-of` and
  `not-one-of` (`value` a list of up to 256). `to` names another field of the same kind it is compared with, in place of a value; a
  view's filters take none. `match_case` has a text's capitals count. `check_filter` holds all of it.
- A sort field's `order` lists values that come first, in that order, whichever way the field runs. `blank` puts an empty line
  after each of its groups and `untitled` leaves a footer its count and totals. A blank line is a band as a heading is, never a row:
  no file, copy or total counts it.
- `grand_count` has the totals row say how many elements it is of.
- `Row Number` (`schedule::ROW_NUMBER`) numbers the rows as they stand, after they are sorted, so nothing sorts, filters or
  calculates by it.
- `only` lists chosen elements alone, by GUID, the filters applying as well: Use Selection in Schedule Properties. Once
  every one of them is deleted it lists nothing, not everything.

## A long schedule on sheets

A viewport of a schedule may split it (`Viewport::split`, `sheet/split.rs`): blocks of rows side by side, each under the headings,
the title over the first. `height` is the tallest a block may be, `blocks` how many there are at most, `gap` how far apart they
stand. `blocks` alone gives the least height that takes every row, so the blocks are about as tall as each other; `height` alone,
as many blocks as it takes; with both, some rows may be left over, and another viewport of the schedule **continues** it
(`Viewport::continues`), on the same sheet or another. Only the split is stored. Which rows a block holds is worked out from the
kept table as the sheet is drawn, so a row added on the first sheet moves the last one of it to the next.

- A block has one row at least, never ends on a group's heading, and never starts on totals, which take the last row over them along
  (but where a group is taller than a block).
- A continuation that nothing is left for draws nothing; `split::lost` has it too, `idle`, so the drawing's notes and the window say so.
- A schedule still stands once on a sheet; what continues it may stand there too. `Model::check` holds the chain: the same schedule,
  one continuation each, never round, and only of a viewport that may leave rows over (`height` and `blocks`). A schedule that
  lists what its sheet's plans show (`visible_in: sheet`) has no continuation.
- Deleting a viewport ties what continued it to the one before.
- `place` answers with `rows_left`, and `lines_left` with the group headings and totals; Properties shows them, with Continue on
  Sheet. A continuation takes the block height of what it carries on and, told no `split`, no number of blocks, so it holds all that
  is left; where its sheet has no room for all, as many blocks as it has room for (`split::fitted`), and the rest goes on again.
- What is left over and carried on by nothing, or reaches past the paper, is on no sheet (`split::lost`): the drawing notes it for `render` and `export`, and the
  window says so under the schedule, on screen only.

`duplicate_view` duplicates a schedule: all it is, on no sheet. The copy of one every project has is no category's standard.

### Shown another way on one sheet

A viewport's `table` (`sheet/placing.rs`) leaves out the title or the headings on that sheet, and fits the columns to `width_mm`
together: they keep their shares of it and their texts wrap. The schedule itself, and its other sheets, stay as they are. A
continuation counts the rows before it as each part really stands.

The grips over the columns of a placed schedule selected (`schedpaper.rs`) set a column's `width_mm`; of one fitted to a width, that
width. Whatever makes a schedule larger or smaller (`schedule`, `modify`), its viewports keep their top left corners.

## Formatting on sheets

A schedule's `Schedule` holds its formatting: `text_type` (a text type of the project's: its title, headings and cells
are lettered in it, in its colour; none keeps the built-in single-stroke lettering, 2.5 mm cells and a 3.5 mm title),
`border_pen` (the pen its frame, rules and borders draw in, 0 to 16; none keeps the standard rule pens: `Pen::HEAVY`
for the frame, `Pen::PROJECTION` under the title, `Pen::MEDIUM` under the headings and above the totals, `Pen::FINE`
between rows and columns) and `border_weight_mm` (an exact width on paper, 0.01 to 20 mm, over `border_pen` when both
are set), and `suppress_zero` (a cell whose value is zero is left empty, as a field with no value; `show_zero` is
its opposite and wins where both are given). `schedule` takes these as optional fields; null clears a text type,
pen or width. `schedule::check` refuses a missing text type, an invalid pen or a width outside `pen::WIDTH_RANGE`.
The sheet and its PDF read them: `sheet::table_of`/`table_size`/`table` lay the text out with
`text::layout` for its widths and draw it with `render::draw_label`, and give the frame and rules the exact weight or
the pen's from the project's line weights; the CSV/XLSX it writes leaves zero cells empty too, and Schedule Properties'
Formatting tab edits all four. The on-screen schedule table stays a plain, readable table (headings, rows, totals, no
appearance, conditional or rule effects), so every effect is seen on the sheet and in the PDF. Without these fields the
sheet table is exactly as before.

Each field also carries its own formatting, as Revit's Formatting tab has it:

- `alignment` (`left`, `center` or `right`) lines its cells up in their column; without one it follows
  `appearance.cell.alignment` (left). `heading_alignment` lines its heading separately (following
  `appearance.heading.alignment`, then the cells' alignment, without one).
- `heading_orientation` (`horizontal` or `vertical`) turns this column's heading a quarter turn counter-clockwise on the
  sheet and in its PDF, reading bottom to top; without it the column follows `appearance.heading.orientation` (horizontal).
  `cell_orientation` does the same for the column's cell text (heading, cells and totals), following
  `appearance.cell.orientation` without one. The heading row grows to the longest turned heading and its column shrinks
  to its cells; vertical text turns in the sheet and PDF. `vertical_alignment` places the column's cells
  (Top/Middle/Bottom) and `heading_vertical_alignment` its heading; both inherit the matching Appearance zone's vertical
  alignment (Heading also falls back to Cells, and Cells to the older schedule-wide `vertical_alignment`). Vertical
  headings place their rotated width by the heading alignment, so Left stays at the left.
- `total` sums the field in the totals row and over groups; `middle` shows the arithmetic mean (average) in the same
  places; the two are exclusive, and both apply to numeric fields only.
- `width_mm` gives its column a width on paper (1 to 2000 mm); without one the column fits its heading and widest cell.
  With `appearance.wrap`, text in such a column breaks at spaces to fit its inner width and its row grows to hold it.
- `heading_text_type` and `cell_text_type` letter the column's heading and its cells (with totals) separately in text types
  of the project's; each falls back to the legacy whole-column `text_type`, then to the appearance zone's `text_type`
  (`appearance.heading.text_type` / `appearance.cell.text_type`), then to the schedule's `default` text type. Fonts,
  sizes, bold/italic/underline, width factors and text colours come only from text types; legacy direct `heading_font`
  / `cell_font` fields in old files are ignored. `heading_case` and `cell_case` (`as-typed` | `upper` | `lower`) case the
  heading or cells alone, following the appearance's Heading/Cells case when unset; `cell_case` cases the whole cell
  text, unit symbol included (`900 MM` in upper, `900 mm` in lower), while the heading's unit keeps the project's
  lettering. The built-in single-stroke lettering has its own lower-case glyphs (at x-height), so As typed, Uppercase
  and Lowercase read differently with it as with any outline font, on every field and zone.
  `field_styles`/named styles copy these like the other visual field settings.
- `prefix` and `suffix` wrap every non-empty cell of the field (text, numbers and yes/no alike, totals included); unlike
  the old `format.prefix`/`format.suffix`, which still reads and maps there, they are field-wide rather than numeric-only.
- `heading_border_line_style` and `cell_border_line_style` name line styles of the project (`Model::line_styles`: pen,
  colour and dash pattern) drawing this column's own borders: the heading's (its top and left/right lines and the line
  under the heading) and the cells' (their left/right lines under the heading, the line under the heading, between rows
  and at the bottom, totals included). The table's rules skip those stretches rather than being drawn under the
  column's lines, so a column's border style replaces them there (no solid line under a dashed one); the other columns
  keep the table's rules. Each falls back to the legacy whole-column `border_line_style`, which still reads for old
  projects. `border_weight_mm` (0.01 to 20 mm) overrides the style's pen on paper; the legacy `border_pen` (0 to 16)
  applies only while no style is named. On the line under the heading the heading's style wins, else the cells'.
  `field_styles`/named styles copy these like the other visual field settings.
- `hidden` leaves the column out of the table, sheet and PDF, while the field still filters, sorts, sums and feeds
  formulas. A schedule keeps at least one field shown.
- `format` gives a number, length, area or volume (only those kinds have one): `decimals` (0 to 6, overriding the
  project's length decimals or the usual two for areas and numbers and three for volumes), `show_units` (whether cells
  carry their unit; for lengths, metric cells read `900 mm`; inches and feet read their marks in the number itself; unset
  follows the project's `Show units in values` for that quantity, Manage > Project Units → Format, and hides units in
  both cells and heading when that is off; an explicit Hide units keeps it in the heading as `Width (mm)` or `Area (m²)`
  with the project's own symbol, never the heading's case), `thousands` (a comma every three digits
  before the point in plain decimal numbers), `feet_inches` (a length as window and door tags letter one, `size_text.rs`:
  3⁰ for 3'-0", 2⁹⁻⁷⁄¹⁶ to 1/64", in a project in feet or inches; a metric one's lengths read as they do without it), and `prefix` and `suffix` around a non-empty value. The sheet, PDF,
  on-screen table and totals all read it. `total_format` is the same for the totals row alone, where it differs.
- `varies` says what a grouped cell shows when its rows hold several values: the word `<varies>` (`"varies"`) or custom
  text (`{"custom": "text"}`); none leaves it empty.

`schedule::check` validates these: formats only on numeric kinds, decimals 0 to 6, prefixes, suffixes and custom varies
text one line of up to `MAX_TEXT`, column widths in `COLUMN_WIDTH_MM` (1 to 2000 mm), and at least one field not
hidden. `schedule::table` applies hidden fields and `varies`; `schedule::shown_formatted` applies a field's format to a
cell; `schedule::cell_look` evaluates conditional formats; `schedule::apply_style`/`field_styles` copy named styles.

`Schedule::appearance` (`schedule {appearance: {...}}`, null resets) dresses the table, edited in Schedule Properties'
**Appearance** tab:

- Zone styles `title`, `heading`, `cell`, `total`: `{text_type?, background?: [r,g,b], alignment?: left|center|right,
  orientation?: horizontal|vertical, vertical_alignment?: top|middle|bottom, case?: as-typed|upper|lower}`. Each zone
  names the project `text_type` it is lettered in (that type's font, size, bold/italic/underline, width factor and
  colour); none follows the schedule's `text_type`. It also gives the zone its own horizontal alignment, orientation,
  vertical alignment and letter case (Vertical turns the text a quarter turn counter-clockwise, Title and Totals
  included), and `background` fills the zone on paper. Legacy direct `font`/`size`/`bold`/`italic`/`underline`/
  `width_factor`/`color` fields on zones are read from old files but ignored: fonts and text colours come only from
  text types. A vertical Title's row grows to the turned text's length (plus
  padding, and its table width to the lettering height), so the title frame contours round it and the text stays inside
  its cell; Vertical alignment places it along the row (Top, Middle or Bottom).
- `heading_case`: `as-typed` | `upper` | `lower` (older default for column headings; `heading.case` is the current one
  and wins); `heading_orientation`: `horizontal` | `vertical` (an older default for
  column headings; `heading.orientation` is the current one and wins); `vertical_alignment`: `top` | `middle` | `bottom`;
  `wrap`: bool; `stripe`: colour filling every other body row; `title_visible` (default true) and `title_alignment`:
  `left` | `center` | `right` (`title.alignment` is current and wins).
- Geometry: `title_height_mm`, `heading_height_mm`, `row_height_mm`, `total_height_mm` (0.5 to 500 mm; a row still grows
  when its lettering or wrapped lines need more) and `cell_padding_mm` (0 to 50 mm, horizontal each side and vertical
  above and below in the automatic height).
- `rules`: `frame` (outer border), `title` (under the title), `header` (under the headings), `rows` (between body rows),
  `columns` (between columns) and `totals` (above the totals row). Each is `{visible?, line_style?: name of a project line
  style, pen?: 0..16, weight_mm?: 0.01..20, color?: [r,g,b]}`. `line_style` draws the rule in that line style's pen, colour
  and pattern (Dash, Dot, Hidden, Dash Dot…); without one a rule falls back to the schedule's `border_line_style`, then
  the legacy `pen`/`border_pen` and `color`, then its standard pen (frame `Pen::HEAVY`, title `Pen::PROJECTION`, header
  and totals `Pen::MEDIUM`, rows and columns `Pen::FINE`) in ink. `weight_mm` overrides the width on paper.
  `visible: false` leaves the line out. `rules.title_edges` (`{top?, left?, right?}`) switches off the title's top, left
  and right contour lines while keeping the line under the title (`rules.title`, toggled by its Bottom line in the
  dialog); the title's contour is styled by `rules.title` and independent of the frame below it. `rules.frame_edges`
  (`{right?, bottom?, left?}`) switches each side of the body frame around the heading, cells and totals on or off on its
  own (none follows `rules.frame.visible`, so an old `frame.visible: false` still hides those sides until one is set);
  the body's top side is the title's bottom line while the title shows, and closes the table at its top without a title.
  A legacy `frame_edges.top` is read and ignored. The dialog shows Frame border lines checkboxes for Bottom, Left and
  Right only (Top is gone, since it is the Title's bottom line), and Title border lines for Top, Bottom, Left and Right.

`Schedule::total_label` words the totals row's first empty cell (the language's `Total` without one).

`Schedule::conditional` (`schedule {conditional: [{field, op, value, text_color?, background?, bold?}]}`, up to
`MAX_CONDITIONAL` = 32) colours or emboldens a shown field's cells whose value meets the comparison; operations are a
filter's. Later matching rules win colour by colour and bold accumulates. The sheet and PDF both read it, the totals row
included; the on-screen schedule table stays plain.

The project keeps named schedule styles (`Model::schedule_styles`): `schedule {name, save_style: "Name"}` stores the
schedule's `appearance`, `conditional` and each field's `FieldStyle` (`alignment`, `heading_alignment`,
`heading_orientation`, `width_mm`, `format`, `total_format`) by field name; `schedule {name, style: "Name"}` dresses
another schedule alike, keeping each field's formula, heading, hidden, total and varies.

The sheet and PDF (`sheet::table_of`/`table_size`/`table`, `draw_rule`, `draw_lines`, `wrap_text`) read all of it: zone
faces, widths and heights, padding, background fills, striping, conditional looks, separate totals format, custom total
label and visibility of the title. The on-screen schedule editor shows the same headings, rows and totals as a plain
table without those effects, for reading and picking rows. CSV/XLSX/ODS export values as before (suppress_zero still
blankens zero cells). Schedule Properties has five top tabs — **Fields**, **Filter**, **Sorting/Grouping**, **Formatting**
and **Appearance** — and the **Appearance** tab holds three sub-tabs: **Styles**, **Table** and **Lines**. The tab body has
a fixed height (it scrolls when longer), so the dialog's top edge does not jump when switching tabs, sub-tabs or rules;
grids inside it cap their column width and long hints wrap, so opening Field formatting never stretches the dialog.

**Formatting** starts with the schedule's **Title** (Text Type and Case), then lists the fields at left and edits the
picked field at right: Heading, Heading orientation (Use schedule
setting or Horizontal/Vertical), Cell orientation, Heading Text Type and Cells Text Type (Use schedule text type or a
project text type; each edits only the heading or the cells/totals of the column, migrating a legacy whole-column Text
Type to the other half), Heading case and Cells case (Use schedule setting, As typed, Uppercase or Lowercase), Alignment,
Vertical alignment (cells), Heading alignment, Heading vertical alignment, Column width, Heading Border Line Style and
Cells Border Line Style (a project line style or Use table lines; each draws only that part of the column's borders,
and editing one migrates a legacy whole-column style into the other half), Border Width, Hidden field, Calculation (`No calculation` / `Calculate totals` /
`Calculate middle`, with a tooltip explaining total
sums and middle averages), Multiple values indication as a dropdown (Use project settings / Display as `<varies>` / Display
custom text, with its Custom text field and a note that it affects grouped schedules only), Prefix, Suffix, and below
them the `Field formatting…` button and its bordered panel for the field's **cells**: Decimal places, Units (with a note:
Show units writes the unit in the cell and removes it from the heading; Hide units puts it in the heading with the
project's symbol unaffected by heading case; Use project settings follows Project Units' Show units in values for the
quantity and hides units everywhere when that is off), and Thousands separator. The totals row's own format and label
live in Appearance → Styles → Totals. Below the field settings are Copy formatting to all fields,
Reset field, Conditional Formatting… and Suppress zero (with a tooltip explaining it leaves zero-valued numeric cells empty
in the sheet, PDF, screen table and exports).

**Appearance → Styles** holds the named styles row, the schedule's Default Text Type and the four zone tabs (Title,
Heading, Cells, Totals). Every zone edits Orientation, Alignment, Vertical alignment, Text Type, Case (As typed,
Uppercase, Lowercase) and Background; Title also has Show title, Cells has Wrap text and Row stripe. **Totals** also holds
the totals row's formatting: **Total label** (words the first empty cell of the totals row), a **Field** picker over the
fields that calculate totals or middle, **Separate format for totals**, and Decimal places / Units / Thousands separator
for that field's totals. The Totals zone's Case applies to the totals cells and to the Total word/label (Uppercase gives
`TOTAL`, Lowercase `total`). There are no direct Font, Size,
Bold, Italic, Underline, Width Factor or text Color controls in the table settings: every font property comes from the
chosen project Text Type (edit the type in Text Type Properties).
Appearance → **Table** has only sizes: Title height, Heading height, Row height, Total height and Cell padding.
Appearance → **Lines** has the fallback Border Line Style (a project line style; Standard rule pens for none) and Border
Width, the six rules (Frame, Title, Header, Rows, Columns, Totals — each with a description and a hover hint, Totals
explaining it is the line above the totals row shown only with a calculated total) with Line Style (Use
all-lines style or a project line style — its pen, colour and dash pattern; there is no separate colour control) and
Weight (mm); other rules have Visible, while **Frame** has three Frame border lines checkboxes (Bottom line, Left line,
Right line — `rules.frame_edges`, falling back to `frame.visible`; its top line is the Title's bottom line) and **Title**
has its Title border lines (Top line, Bottom line, Left line, Right line); Title has no Visible checkbox — its bottom
line is the Bottom line toggle.
At the bottom of each Appearance sub-tab is its own reset button: **Reset Styles** resets only the zone picked (Title,
Heading, Cells or Totals: its Text Type, orientation, alignment, vertical alignment, case, background and that zone's
own fields — Show title for Title, Wrap text/Row stripe for Cells, the legacy alignment/case fields), leaving the other
zones and the Default Text Type untouched; **Reset Table** resets the five row heights and cell padding; **Reset Lines**
resets all line rules, the title's frame lines and the fallback border line style and width.

Not part of this model yet: fitting a table to the sheet's width, hiding a placed schedule only on sheets, date formats (schedules have
no date fields), per-column unit overrides (project units apply; `show_units` toggles the unit's display), and deleting
or renaming named styles.
## Styles of rows, columns and cells

`Schedule::overrides` (`schedule/overrides.rs`) styles a single row, column or cell: text type, colours, bold, alignment, a border's
line style and, of a row, its height. A row is its element's, by GUID, or in a grouped schedule its group's, by the values of the
sort fields; so it keeps its style wherever sorting puts it, and an element deleted takes its style along. `Dress` puts them
together, one over the other: the column's, the conditional formats', the row's, the cell's. The sheet and the grid both ask it; the
grid shows them always, and what else the sheet has with As on Sheet.

- A conditional format may colour its whole row (`row`), compare with another field (`to`) and show on sheets or on screen alone
  (`on`).
- `title_lines` are lines under the title, with the project's values where they say `[Project: Client Name]`
  (`schedule/titles.rs`).
- A schedule follows the style it takes (`Schedule::style`, `schedule/styles.rs`): saved again, the style dresses every schedule that
  follows it. `schedule_style` renames and deletes styles, brings them from another project's file with the text types and line
  styles they need, and names the one new schedules take. A style holds no overrides: those are of one schedule's own rows.

## Headings down a side

`layout` (`schedule/layout.rs`) stands the headings at the left or the right on the sheet (`sheet/aside.rs`): each field a row,
each element a column, `column_mm` wide or fitted, every text upright; a group's heading reads up its column. The table is the same
one turned as it is drawn, so its rows in replies, in the grid and in files stay a row for each element, which is what they are typed
in and read back by. Such a schedule is not split into blocks.

## Pipes, ducts, trays and conduits, and their fittings

A routed run's **Length** is its cut length, between the connectors of the fittings at its ends, since fittings are placed at
joints (routing R-4); **Centre Line Length** is its line from joint to joint, what Length was before. Fittings are scheduled
by carrier (`pipefitting`, `ductfitting`, `cabletrayfitting`, `conduitfitting`) with their Part, Size, Angle, System and
Carrier: [routing](routing.md#schedules-of-runs-and-fittings).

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
category's types, a sample beside each name: a filled region's patterns in their
colours, a wall's, floor's, roof's or ceiling's layers as a section cuts them (a
wall's exterior at the left, `render::type_sample`), and a struck box for a type
with neither. With no `columns` it lists the name, and the thickness where the
category's types have one. The dialog's Category lists the categories the
project has types of, by name. `note_block {sheet, at, width: 90,
items: ["Fire protection", "Install as drawn"]}` numbers its items and wraps
them at `width` mm. Both are tables in the file and in `elements`, with
`kind: "legend"` or `kind: "notes"`.

`table {id, …}` edits an existing table, legend or note block; `modify` still
changes `at`, `columns`, `rows`, `title` and `width` as it does for any element.
All three are annotation: they move with Move, copy with Copy/Paste, print with
their sheet, and are drawn in the element's own layer in exports.

## Graphic schedule

`graphic_schedule {id?, name?, category?, types?, columns?, graphic_heading?, graphic_width?, wall_around?, title?, width?, style?, merges?}` makes a **Graphic Schedule** in the **Project Browser**: a schedule view (`Element::Schedule` with `graphic`) of door or window types, of which each type's front elevation is drawn in the first column, from the family's forms in the front view at medium detail (a project-owned type shows its clear opening rectangle). The drawing is vector and follows the family's Visibility Settings (`Front/Back`, `Medium`, never `only_when_cut`); edges where faces meet above 20 degrees and silhouette edges are kept, triangulation diagonals are not. A family with no drawable forms falls back to the opening rectangle. The graphic column is 32 mm wide (the `columns[0]` width; `graphic_width` asks for 8…500 mm or 0 for the default); data rows are 40 mm high when `style.row_height` is 0, and exactly `row_height` when it is set (10, 20 mm, …). Its types are held by family and type name (`table::OpeningRef`), so a rename follows them (`names.rs`) and a type it lists counts as used; `Family: Type` names one whether or not another type has its name. A [graphical column schedule](#graphical-column-schedules) is another thing: columns drawn against the levels. A **Legend** of doors is a table of samples and thicknesses; this one draws each type's elevation. A CSV or spreadsheet of it has its columns of text.

`wall_around` (mm of the model, up to 3000; 0, the default, draws none) shows each opening in a piece of its wall: that much wall in a light tone on each side and over it, and under a window; a door's wall ends at the floor, a heavier line. The opening is the outline of the family's host-cutting voids where they pass the middle of the wall (so a splayed or rebated cut shows its middle), or its width by its height, and a casing or a sill that reaches past it hides the wall behind it (`table::WallPiece`). The elevation is fitted into its cell together with its wall, so more wall draws a smaller opening unless the column and the rows grow too. In the editor it is **Show a piece of wall** and **Wall on each side**, in the project's units. It is worked out with the rows, so a sheet draws it again only when the model changes.

A Graphic Schedule is a schedule view like any other: `graphic_schedule` never takes `sheet`, `view` or `at`; it is listed under **Graphic Schedules** in the Project Browser (Schedules/Quantities), opened from there, and dragged onto a sheet or placed with `place {sheet, view: id, at}` through a viewport. Dragging and snapping work as for schedules (the pointer's frame snaps to the title block's line ends and corners and to the corners of schedules already placed). Deleting the schedule deletes its viewports; deleting a sheet keeps it in the browser.

In the desktop, **View > Schedules > Graphic Schedule** creates one in the Project Browser with its default Door columns and opens its view tab (`graphicsched.rs`): the drawing a sheet has of it, zoomed and panned as any view; no dialog opens. In the Project Browser a click picks it and a double click opens its view, as with every schedule. **Edit Graphic Schedule…**, over the view and in Properties (also on a placed schedule's viewport), opens its editor, as a double click on one placed on a sheet does; a click in the view lets the selection go, so Properties shows the schedule. The editor has Category as a drop-down, Types as checkboxes (all or chosen), data columns as drop-downs with Add and Remove, a **Heading** text field for every data column (its `Column.label`, shown instead of the localized default), and a **Width** control for the graphic column and for every data column (0: automatic; any existing or added column can set its width). Graphic heading and Title each have their own row with the same wide text field. Dragging a table or a placed schedule on a sheet snaps its corners to the title block and the other tables/schedules (`paper::snap_drag`) like dragging a schedule from the browser. The data columns are `Type`, `Family`, `Width`, `Height`, `Sill`, `Operation` (default `Type`, `Width`, `Height`); `types` picks types (empty: every type of the category; `Family: Type` when names repeat). The rows and drawings are read from the model whenever the table is drawn or refreshed, so `refresh_table` picks up edits; the drawing is never stored in the file. `modify` renames the schedule and `delete` deletes it; deleting a sheet deletes only the viewport. `elements` reports `kind: "graphicschedule"`, `graphic: "elevation"`. The plain `legend` (placeholder sample) and `schedule` are unchanged.
