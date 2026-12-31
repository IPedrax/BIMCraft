# Parameters

Manage > Project Parameters is the one place for everything about parameters: project and shared parameters in one table,
their categories, new parameters for families in bulk, transfer between families, dictionaries, import and export. The core is `crates/core/src/parameters.rs` and
`parameters/table.rs`; the window is `crates/ui-egui/src/parameters.rs`. Values on elements, schedules and tags: [schedules](schedules.md).

## Identity

Every project parameter has a library GUID (`Kind::Parameter`), whatever it is called. There is no separate shared kind: any
parameter can be scheduled and tagged, and "shared" only says it came from a dictionary (`ProjectParameter::dictionary`, a
`Kind::Dictionary` entry, by GUID in a file). `parameter {name, dictionary: null}` makes it a project parameter again, its GUID
kept. A GUID is made once: there is no action that gives a parameter a new one. Duplicate makes a parameter of its own instead.
`same_as` holds other parameters' GUIDs it was said to be, or merged from: a file holding one of those means this parameter.

## Instance and type

A parameter's `scope` says whose value it is. An instance parameter's value is each element's (`params`, set with `modify`). A type
parameter's is each type's, read by every element of the type: `ProjectParameter::type_values`, keyed by the GUID of the type's library
entry, so a rename can't lose it, and set with `type_parameter`. `parameters::value_of` is the one read: schedules, tags, view filters
and IFC go through it (IFC writes a type's value on each element, in `Project Parameters`). A `sync_library` drops the values of a type
that's gone. `modify` refuses a value on an element for a type parameter. A room's type is its room type, so a type parameter for rooms is set
in the room type's Type Properties. Stairs, ramps, masses and individual framing members have no types (`TYPELESS`), so their
parameters belong to instances.

Switching: instance to type wipes the elements' values; type to instance copies each type's value onto its elements (the owner's
decision, 2026-11-03). The window says which before Apply, and undo brings them back. Values are edited in the Type Properties of a type
(`type_value_rows`, for the types with such a dialog); Properties shows only instance parameters. A type duplicated in that dialog keeps
its values (`copy_to`).

## The parameters every project has

As Revit's Identity Data: a set of text parameters is there from the start (`type_mark.rs`, `ALL`), each a field of its categories in
Properties or Type Properties, schedules, tags and filters. The parameter itself is made, for all its categories, with the first
value given, so a project that uses none holds nothing for it; each has one GUID in every project. It can be renamed, deleted or
changed as any parameter, before anything has a value of it too (`type_mark::unmade`; `parameter` with `categories` makes one of the
project's own instead); renamed, a command that gives its first name still means it (`type_mark::read`). A project's own
parameter of the name, or a family's, is the one that is read.

| Whose | Parameters | Categories |
| --- | --- | --- |
| Type | Type Mark, Type Comments, Description | every one with types: walls, floors, ceilings, roofs, soffits, downspouts, doors, windows, columns, structural columns, components, railings, footings, strip footings, beams, steel connections, curbs, pipes, ducts, conduits, cable trays, wires, conductors, irrigation pipes (Type Mark: toposolids too) |
| Type | Manufacturer, Model, URL | those, but not footings and strip footings, which are poured on site |
| Type | Fire Rating | walls, floors, ceilings, roofs, soffits, doors, windows, columns, structural columns, beams, components |
| Type | Acoustic Rating | walls, floors, ceilings, roofs, doors, windows |
| Element | Comments | everything built, and rooms |
| Element | Mark | everything built that holds no Mark or number of its own (a door, a window and a downspout do; a room has its Number), but cables |
| Element | Frame Type, Door Finish, Hardware Set | doors |
| Element | Department, Occupancy, Occupant; Floor, Base, Wall and Ceiling Finish | rooms |

What it goes by: Revit's own properties, from Autodesk's public help (wall, door, floor, roof, ceiling, structural column, railing and
ramp type properties; door and room instance properties), and for the ratings IFC 4.3's common property sets: `FireRating` is in those of walls,
slabs, roofs, coverings, doors, windows, columns, beams, members, stairs, ramps and proxies, and not of footings, railings or
runs; `AcousticRating` is in those of what parts two rooms. The choices made:

- **Fire Rating is the type's**, as in Revit: a wall type is rated, not each wall. An office that rates each door switches its scope to
  instance, which copies every type's value onto its elements; the other way round values are lost, so this is the side to start on. The
  Door Schedule of an earlier version made each door's own under another GUID: a project that has that keeps it, and gets no other.
  Two projects, one of each, brought together have both, one as `Fire Rating 2`, unless `same_parameters` says they are one.
  Stairs and ramps have no type parameters (`TYPELESS`), so none yet.
- **All are text.** Cost is not among them: it has to be a number to be totalled. Keynotes and assembly codes are
  [classification](classification.md)'s, and a door's Frame Material is its family's material. Revit's
  Finish of a door is Door Finish here: the interface has Finish as what a button does, and families have a material of the name.
- A project that has one of these already keeps the categories it has: a category added to the table later is not added to it, since one taken
  off by hand would look the same. Project Parameters adds it.
- Properties keeps them in the table's order (`type_mark::place`), before and after they have a value; the project's own come after.

A new one is a `Given` in `type_mark.rs`, with a GUID never used before, and a row here.

## Picks

A parameter of kind `key` holds a row of a [key table](schedules.md#your-own-tables), named by its `table`. Everything else of it is a
parameter's: its categories, its scope, groups, IFC (as text). A dictionary or a parameter table writes it as text, since the
table stays in the project; one read back over it leaves it the pick it is.

## In groups

As Revit's Values are aligned per group type and Values can vary by group instance: `vary_by_group` on an instance parameter
(`ProjectParameter::vary_by_group`, off unless said) makes a grouped element's value its own in each group. `groups::keep_own`
keeps it when a group is placed again from its type and `groups::conflicts` doesn't see it, so `modify` sets it on a member
without Edit Group; a copy of a group takes its original's (`groups::commands::copy_own`). Aligned, a member's value is its group
type's: set alone it is a change from inside (a conflict), and it changes in Edit Group, every group of the type with it. Turned
back to aligned, each group's members take their type's value (`groups::align`, the reply's `aligned`). A rename, a delete, a
category taken off and a change of scope reach the types' members too (`groups::member_elements_mut`), so no group breaks. The
window's Group Values column sets it (greyed for a type parameter); in Properties, a member Tab-selected outside Edit Group of its
group (`groups::held`) sets only those that vary, the rest greyed under a note that says so.

## Dictionaries

A dictionary is a plain JSON file (`.bimparams`: `format`, `guid`, `name`, `version`, `revision`, `changed`, `parameters`) of definitions. BIMCraft
reads it from a local path and never fetches one (the network rule in the root `CLAUDE.md`), so a team keeps it on a shared drive
or in a Git repository, whose history and review are the governance a parameter list needs. A project embeds the definitions it
uses and records where each dictionary was and at which version (`Model::dictionaries`), so it opens without the file, and a newer
file changes nothing until it's imported: Add Checked to Project shows what it would change, as a dry run. The `dictionary` command
edits a file; the project isn't touched. `revision` counts up with each real change to the file and `changed` dates it; a project keeps the
revision it took (`DictionaryRef::revision`), which is how it can say it's behind. `version` is only a label of the team's own: nothing
compares it, and what would change is always worked out from the definitions. A definition holds a default `scope`, and
`vary_by_group`, its Group Values: where a file doesn't say, a parameter here keeps its own and a new one is aligned per group
type; an import that aligns one is a `modify` whose note says each group's elements take their type's values. The open
dictionary's table picks it in its Group Values column, greyed for a type parameter. An older BIMCraft passes it over, so the
file's `format` stays 1. A file of a newer `format` is refused.

A project keeps the dictionaries it has loaded (`dictionary_mount`, `Model::dictionaries`), any number, in its own file: they are there when the
window opens again and when the project does. Loading takes nothing in. A moved file is the same dictionary by its GUID and takes the new path, a
different one of a loaded name is refused, and one is taken off only when no parameter comes from it. A file that has gone says so, and Load
Dictionary finds it again. A radio button in the tab's top card says which is active; the rest of the tab and the Families tab's New Parameter
read the files (`ParameterManager::loaded`) when the tab opens.

## Import and export

`parameter_import` reads, plans (`parameters::plan`) and only then applies, so a dry run and an import share their code. A row is
matched by GUID first, then for a table with no GUIDs by name. A row of a name taken by another GUID is a `conflict` until `resolve`
says `same` (remembered in `same_as`), `separate` (comes in as `name 2`, keeping its GUID) or `skip`. A file can add categories, and
takes them off only with `replace_categories`, since that loses values. A change of kind that would strand values is a conflict.
`scopes` picks instance or type by the file's name, over what the file says; where neither says, a parameter here keeps its own and a new one
is an instance's, so a table with no such column changes nothing. A change of scope is a `modify` whose notes say what happens to the values.
Names are made nameable as an IFC import's are (`import::parameter_name`), and the row says so.

Categories are matched by our names, then Revit's (`match_category`, `OST_` names too). `map` settles the rest and is kept in
`Model::parameter_map`, so it is asked once. Revit categories with no category here land on `component`, all components: `broad`
says so. More categories to come only shorten that list.

In both `parameter` and `parameter_import`, `Structural Framing` (including `structuralframing` and
`OST_StructuralFraming`) keeps the meaning it has in existing files, `beam`. The reply says so. Use `framing` for
individual members created by `framing_members` or generated by a framing system. The parameter manager and exports use
that spelling too, so exporting and importing a member parameter keeps it on members.

Tables are `.xlsx` (`xlsx::read`: any workbook's first sheet) and `.csv` (comma or semicolon); columns by heading, in any order:
GUID, Name, Kind, Categories (split by `;`), Group, Description, Instance/Type, User Modifiable. Export writes `.xlsx`,
`.csv` and `.bimparams`. Definitions only: elements' values come in by `parameter_values_import`, below.

### Instance values from a table (CSV)

Run `parameter_values_import` with `{"path": "values.csv", "dry_run": true}` to check the file and count its
assignments. Run it again without `dry_run` to apply them in one undo step. The file has three columns, in any order:

```csv
Element,Parameter,Value
42,Equipment label,"Fan, west zone"
42,Inspected,yes
43,Inspected,no
```

`Element` is a project element's numeric id or GUID. `Parameter` names an existing instance project parameter
on that category. An empty value clears it. Lengths are in mm, areas in m², volumes in m³ and angles in degrees.
Yes/No values accept `yes`/`no`, `true`/`false` or `1`/`0`. Invalid or duplicate assignments stop the import, and so do quotes that
don't close.

It is read by the same code as every other table (`table.rs`: comma, semicolon, tab or bar, or an .xlsx's first sheet) and a cell means
what one of a schedule's spreadsheet does (`schedule::exchange::meant`): a decimal comma is a decimal. To edit a schedule in a
spreadsheet and take it back, use `schedule_export` and `schedule_import` ([schedules](schedules.md)); this one is for a list made
elsewhere, one value a row.

### Revit's shared parameter files

Read, never written (`parameter_export` refuses `.txt`; the owner's decision, 2026-11-03). The layout comes from Autodesk's public Revit
API documentation, "Definition File", so it isn't under the `.rvt` fence: tab-separated blocks, each headed by a `*` line naming its
columns, and columns are found by those names. UTF-8 and UTF-16 by the file's mark. GUIDs are kept. The file names no categories, so
the import asks for them, and instance or type. `VISIBLE` and `HIDEWHENNOVALUE` aren't read: nothing here hides a parameter, since a value
Properties doesn't show could only be set by a script (the owner's decision, 2026-11-03). A `DATATYPE` with no kind here (`FORCE`…) comes in as a number and is listed; a family type, a material or an
image is left out and listed. The file itself is never copied into a project.

## Between projects

Insert from File (`insert.rs`, `bring_parameters`) goes by GUID first, so a parameter renamed in either copy is still itself and
its values follow. One of a name taken here by another GUID comes in apart as `name 2` rather than being merged by accident, unless
`same_parameters` names it. Only what the inserted elements use comes along (a whole project brings all). A parameter takes on the
categories what comes in holds it for, and a value it can't hold (each project keeps its copy of a definition) is left off and listed.

## Batch, merge, purge

`parameter_batch` runs set, delete, duplicate and rename together, all or none and one undo step; `dry_run` restores the model after
checking it. `parameter_merge` moves values, schedule fields, filters, tags and calculated fields, refuses different kinds, stops on
values that differ unless `overwrite`, and adds the old GUID to `same_as`. `parameter_list` says what uses each (`usage`), which is what
`parameter_purge` goes by. A rename reaches tags and calculated fields too; `rename_in_formula` takes a name whole, spaces included.

`read_only` (the window's Editable), `group` and `description` are how Properties and Type Properties show a parameter; a command can
still set a read-only one. A group (`family::Under`) is one of Revit's, by its name (`identity-data`) or its heading, or a heading of
the project's own, for project and family parameters alike; Revit's are listed first, in their order, then the own ones by name. A
table's blank User Modifiable says nothing: a parameter keeps what it has. Area parameters are m², volumes m³, angles degrees.

`family_parameter_transfer` copies a family's parameters to others, with the parameters their formulas read; a name a family
has is skipped and listed.

## Families in bulk

`family_parameter_add` gives many families new parameters at once, all or none (`Model::check` goes over each family). A type parameter's
`value` is the family's own default, so it's every type's until a type sets its own in Type Properties. A family parameter may be `text`
(`family::Kind::Text`), which takes no formula and which a formula can't read; `group` puts it under one of Revit's groups or a heading of its own in Properties.

`definition` ties a family's parameter to a dictionary's or a project parameter's GUID, so the two are one parameter: a project parameter may
share its name with a family's only if tied (`family_clash`), a schedule has one column for it, and the element reads the family's value
(`schedule.rs` looks at the family first). A tied project parameter can't be renamed: there's no way yet to rename a family's parameter with
its forms' formulas, and two names would split the column. An integer, an area and a volume go in a family as numbers (`family_kind`).

## Project Information

As Revit's: an element of its own (`Element::ProjectInfo`, category `project`, `project_info.rs`), one in a project at most, with an id and a
GUID. The first `project_info` that sets something makes it; a read makes nothing and costs no undo step. It holds the fields title blocks
and IFC name a project by (`FIELDS`: number, client, address, status, issue date, author, organization and its description, building), all
text and one line but the address, and the values of the project parameters for `project` (a category like any other: a rename, a kind
change and taking the category off reach its values as they reach an element's; it has no type, so `TYPELESS`). The project's name stays
`Model::name`, which `project_info` sets too. It can't be deleted or copied (`deletable`, and `Model::check` refuses a second); emptied, it
says nothing. Revit's `OST_ProjectInformation` is ours by name (`NAMED_CATEGORIES`).

A sheet's title block letters them through its labels, by the built-in names (Client Name, Project Number, Project Status,
Project Issue Date, …: `title_block::BUILT_IN`), and the project parameters for `project` the family holds too. IFC
writes the status as `IfcProject.Phase`, the building's name and an `IfcPostalAddress` (its lines) on `IfcBuilding`, every field as typed in
`BIMCraft_ProjectInformation` on the project, and the project parameters in `Project Parameters` on the project, as any element's; the
import reads them back, and from another program's file the phase, the building's name and its address (lines, postal code and town,
region, country). Manage > Project Information (`crates/ui-egui/src/projectinfo.rs`) is the dialog: OK sends what changed in one
`project_info`.

## Sheets and title blocks

As Revit's Sheets and Title Blocks categories: a project parameter for `sheet` has a value on each sheet (`modify {ids: [sheet],
params}`, the sheet's Properties), and one for `titleblock` on each title block placed on a sheet (`Model::parameter_category` says
`titleblock` for an annotation of a title block family, `annotation` for any other). A title block family that holds a parameter of
the same name letters it in a label: the sheet's value for one for sheets, its own for one for title blocks, the project's
information for one for `project` (`title_block::values_on`). A placed title block can't be given a value of one for sheets or the
project (`title_block::read_from`), and its Properties leave those out. Typed over in its label on the sheet, or given to
`title_block {sheet, values}`, each goes where it is kept ([title blocks](views-and-graphics.md#title-blocks)).

A parameter for `sheet` may be a type parameter: its values are each sheet type's (`type_parameter {category: sheet, type,
values}`, Edit Type of a sheet), keyed by the type's GUID, and a sheet's is its type's. Every sheet also has built-in
parameters that are no project parameters and can't be deleted (`model::SHEET_FIELDS`): Sheet Number, Sheet Name, Created
By, Approved By, Revision, Date, Scale Override, and Scale, read only, from its views ([title blocks](views-and-graphics.md#title-blocks)).

## The window

Edits are staged in `ParameterManager::rows` and go in one `parameter_batch` on Apply; the footer counts them. Every tab is
`TAB_HEIGHT` tall and the message under it has a line of its own, so the window keeps one size from tab to tab and on the import page.
Add Checked to Dictionary, on the Parameters tab, writes the checked parameters into a loaded dictionary (`dictionary` with `names`).

The Dictionaries tab is in two parts, as the Location window is: a card at the top lists the dictionaries the project has loaded, with
New, Load and Remove, and a radio button for the active one; the white part under it is the active dictionary's parameters, staged until
Save Dictionary writes them as one revision. Its Edit menu only edits the dictionary (New Parameter, Merge File, Delete Checked, Categories
of Checked). Add Checked to Project opens the import page for those parameters.

Import is a dry run shown as a comparison (`review_view`): what the project has on the left, what the file has on the right, and a mark
between them, a blue arrow for what comes in (new or updated), a green tick for what the project has already, a red exclamation mark for a
decision, which is made in the row; the file's categories are mapped and instance or type is picked there too, and it runs again after each
choice. Remove categories the file doesn't list is `replace_categories`. The Families tab's table is staged until its Apply. Text in a
table's narrow column goes through `wrapped`, which knows its height first: a cell that grew later would run over the next row.

## Not yet

- Fire Rating and Acoustic Rating as `FireRating` and `AcousticRating` of IFC's common sets, and Manufacturer and Model in
  `Pset_ManufacturerTypeInformation`: they go out in `Project Parameters` under their names, as every project parameter does.
- Type parameters for toposolids and hardscapes: a toposolid's type is no library entry (`library_names`), so even its Type Mark can't be
  given, and a hardscape's is a floor's.
- A value for each type in the tools that have no Type Properties yet; the Families tab's Modify (existing parameters are changed in the Family
  Editor) and Discipline, which has no meaning here yet.
- Group Values in a table's columns (`.xlsx`, `.csv`, Revit's shared parameter files): a parameter that comes in from one
  keeps its own, or is aligned per group type when it's new. `parameter_merge` doesn't reach group types' members yet, so a
  merge that changes grouped elements' values is refused as a group conflict.
- Renaming a project parameter a family is tied to.
- Nested family parameters: they wait for family nesting ([ROADMAP](../../ROADMAP.md)).
- Dragging categories between parameters: Copy Categories From does that job.
- The definition's GUID through IFC: a project parameter's name goes out in its property set, its GUID doesn't, so one that has
  been through IFC is a new parameter. Requirements from IDS and URIs to bSDD build on that.
- Schedules that span linked models by GUID.
