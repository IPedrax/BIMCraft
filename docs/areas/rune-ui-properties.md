# The Properties palette in the Rune UI

The Properties palette of `crates/ui-rune`, to parity with egui's (`crates/ui-egui/src/properties.rs`, 4,892 lines, read and never edited
from here). This file is the inventory of what egui's palette does, the design that carries it over by field kind and by a table of
categories instead of a port line by line, and what is built and what is not. Notes for the crate: [crates/ui-rune/CLAUDE.md](../../crates/ui-rune/CLAUDE.md);
the plan for the whole Rune UI: [the Rune UI](rune-ui.md).

## 1. What egui's palette is

`BimApp::properties` lays out, top to bottom: the **Type Selector**, a **filter row** (what is shown, a count, Edit Type), the
**parameters** under group headers, a stack of **extra panels** for what a table of rows cannot say, and **Apply**. Every edit is a
command, mostly `modify`, so it is checked by `Model::check`, rolled back when it breaks a rule and undone like any change.

### What the palette is about (`Subject`)

| Subject | When | Rows from |
|---|---|---|
| `Element(id)` | one element selected (or a view's own element: a section, a sheet, a callout) | `rows(category)` |
| `Elements(category)` | several selected, all one category | the same rows, values shared or blank |
| `Mixed(n)` | several categories | none; the filter row is a drop-down of the categories, one picked narrows what the palette shows and edits (`palette_filter`), the selection stays |
| `New(category)` | nothing selected, a tool in hand | none: the Type Selector picks the type the tool places |
| `Plan(level)` | nothing selected, a plan | `PLAN` (a level's own plan), `PLAN_VIEW` (a plan view), `PLAN_DEPENDENT`; then the view's graphics, underlay and phasing |
| `CeilingPlan`, `View3D`, `Schedule` | nothing selected in those views | their own extra panels (camera, section box, schedule fields) |

A group's member selected outside Edit Group of it is greyed apart from the parameters that vary by group instance. A family
document's Properties are its own (`family_properties`). Several views picked in the Project Browser show what they share
(`picked_views_properties`, the rows every one has).

### The Type Selector

A 50 point card: an icon of the category, the family (or category) name over the type's name, a drop-down arrow. Its list is
`Model::type_names(category)`; for a door or a window also each family's types as `Family: Type`; for a component every family's
types (the Fixture tool's kinds only, from a fixture tool). A wall's list shows each type's layers as a sample and sets curtain walls
under a heading of their own (`type_sections`). Disabled when the category has no types, or when a floor or ceiling follows a room (`follows_a_room`: its type is the room type's).
Picking applies `modify {ids, type}`, with `family` too for a family pair and `family: null` for a project type of a door or window.
With several elements it shows the type they share, else none. **Edit Type** opens the Type Properties dialog (`edit_type`): one
of `TypeDialog`, `FamilyDialog`, or the dialogs of text, dimension, spot coordinate, grid and filled-region types.

### Groups and rows

A row is `(group, key, label, Kind)` (`type Row`): the group it is under, the field as `elements` names it (a field of a field after
a dot: `view_range.cut`, `values.Opening Area`, `extrusion.from`), its label, and the editor. The groups are: **Constraints**,
**Dimensions**, **Identity Data**, **Structural**, **Graphics**, **Text**, **Camera**, **Extents**, **Quantities**, **Other**, then
per project parameter and per family the groups those name (`Under`), and **Electrical**, **Title Block**, **Tied To**, **Phasing**.
A group header is a bar that folds; the folded set is by the group's name, shared by every element (`collapsed`).

The table, by category (`rows`, about 400 lines): wall, door, window, room, floor, ceiling, shaft, mass, level, propertyline, grid,
dimension, text, spot, spotcoordinate, line, region, detailgroup, modelgroup, repeatingdetail, schedule, view3d, tag, sheet,
viewport, component, column and structuralcolumn, rebar, footing, beam and stripfooting, every run category (`RUN_CATEGORIES`),
stair, ramp, railing, roof, section and elevation, detail, pointcloud, cadimport, image, link. A category not in the table shows no
rows. A wall has 19, a floor 15.

### The editor kinds (`enum Kind`)

| Kind | What it is | Shown as | Read back |
|---|---|---|---|
| `Text` | text | the string | the string |
| `Number` | a number, no unit (an angle, a scale) | to the hundredth | `f64`, finite |
| `Angle` | degrees | `12°` | the number, a trailing `°` allowed |
| `Length`, `LengthIf`, `Height` | a length in the project's units; `LengthIf` has no row when the element has none; `Height` is typed only while the top is unconnected | `Units::with_unit` | `Units::parse` (`10' 6 1/2"`, `3 m`, a bare number in the project's unit) |
| `Limit(hint)` | a length or nothing; the hint names blank (`Same as start`, `No Clip`) | as a length, blank for none | blank is `null` |
| `NumberOr(hint)` | a number or nothing (`Automatic`) | | blank is `null` |
| `Point`, `PaperPoint`, `Outline` | `x, y` in project lengths; on a sheet a note's point is in paper mm; an outline is corners parted by `;`, blank for none | | split at `,` and `;` |
| `Flag` | yes or no | a check box | `bool` |
| `Crop` | cropped or not | a check box | the `crop` command, not `modify` |
| `Level`, `TopLevel`, `UpperLimit` | a level by name; `TopLevel` or none is Unconnected; `UpperLimit` or none is Not Bounded (and keeps a room's top where it was by setting `limit_offset` with it) | a drop-down of the levels | the name, or `null` |
| `LocationLine`, `Justification`, `Choice(&[(value, label)])` | one of a fixed list | a drop-down | the value the command names |
| `LineStyle`, `RegionLines` | one of the project's line styles (a region's also Invisible, which is `null`) | a drop-down | the name |
| `Framing` | None or one of the project's framing types, with a button for its Type Properties | a drop-down | the name or `null` |
| `Attached` | whether a wall's top or base is attached, and a link to what it is attached to | a greyed check box and a link | none (Attach and Detach change it) |
| `Link` | an element it points at (a door's host) | a link that selects it | none |
| `Shown`, `LengthShown`, `AreaShown` (m² in the model), `Mm2Shown`, `VolumeShown`, `MetresShown`, `Values` (a dimension's) | derived, read only | text, in the project's units (`Units::area`, `Units::volume`) | none |
| `LevelName`, `ViewName` | a level or view by name, read only | text | none |
| `Range` | a plan's view range | an Edit… button that opens the View Range dialog | none |

### Which rows show, and what a row turns into

- **Relevant** (`relevant`): a detail line's Center Mark only for an arc or circle, its Revision only for a cloud; a wall's Top Offset
  only with a top constraint; Opening Area only when the element has one; Slope not for an extrusion roof; a floor's Joist Direction
  only when framed.
- **No row for nothing**: a `LengthShown` or `LengthIf` that is `null` for one element (a straight wall's radius); an image shows page,
  paper and scale only for a PDF.
- **A kind rewritten by the element** (`parameters`): `Height` is `LengthShown` once the top is a level; a hosted component's
  `Offset` is shown, not typed; `Point` is `PaperPoint` for a note on a sheet; a floor or ceiling that follows a room shows its level and offset (the room's) and does not take them; a component of a work plane based family shows Schedule Level, Work Plane and Offset
  from Host, and one that is not shows Level (`work_plane_row`).
- **Missing numbers are 0** (`field_of`): the JSON leaves a number out at 0, so a length or number it lacks is 0; a `null` it has is none.
- **Several elements** (`Elements`): each row shows the value they all share, else blank; blank across a selection may be values that
  differ, so no hint is shown; an edit changes all of them, in one `modify` with `ids`.

### How a value is applied

`modify {ids, <field>: value}`, nested through the dots (`nested`: `view_range.cut` is `{view_range: {cut: v}}`, which `modify` merges
into an object field and removes on a `null`). Text and numbers commit on Enter or when the field loses the keyboard, and Escape cancels
(`field`). A value that does not parse says `<key>: <why>` in the status line and changes nothing; a refusal from the core says its reason there too.
Other commands for other things: `crop` (a view's crop), `panel` and `circuit` (an electrical board's and a circuit's fields),
`modify {params: {name: v}}` for a component's family parameters and a project parameter, `modify {title_block | fields}` for a sheet,
and `type` from the Type Properties dialog for a type's own values.

### What else the palette holds

The extra panels, each its own function in egui. **By data, not by rows**: layers of the selected type drawn to thickness (`layer_picture`,
a click sets a wall's location line), a floor's slope arrow and presets (`floor_slope`), the door or window family picker (`opening_picker`),
a sketch's slope and pick, a roof profile's coordinates, **Tied To** (a wall's openings, a roof's or floor's attached walls, the dimensions
holding an element), a stair's flights, landings and turns and a ramp's flights, a curtain wall's part panel, **a component's family
parameters** (by their groups: lengths, materials, yes or no, text, formulas shown), a board's **Electrical** group, a circuit's,
**the project's parameters** for the category (`project_parameters`: a field each, a check box for yes or no, areas and lengths with units,
`vary_by_group`, `read_only`), a sheet's **Title Block**, **Phasing** and a view's phasing, **Graphics** (scale, detail level, discipline,
view template, V/G overrides: `graphics.rs`), **Underlay**, a 3D view's **Camera** and **Section Box**, a schedule's Edit… buttons, a
site point's own panel. Type Properties (everything under `TypeDialog`, lines 1133 to 1610 and 3791 to 4012) is the Type Properties
dialog, which is the dialogs session's work.

## 2. The design in Rune

egui's palette is one 4,900 line file because each panel above is a function of the palette with drawing and logic mixed. Rune keeps
the logic in `crates/ui-rune/src/props/` as pure code, tested without a window, and draws what it says in `ui/properties/`.

```
props.rs            the module: what the rest says, a pointer to each part
props/kind.rs       Kind, field_of, relevant, nested, shown, parse            (units: Units::length, area, volume, parse)
props/table.rs      rows(category): the table, a row for each parameter of each category, the views' rows
props/names.rs      category names (one and several) and group names, through lang
props/panel.rs      Panel::of(model, ids): the groups, rows and editors a selection has, values shared or blank
props/apply.rs      what an edit of a row becomes: a command and its params, or why it is none
props/types.rs      the Type Selector's list (slice 3)
app/properties.rs   App's slice: the panel, the text being typed, what is folded, what choice is open, the seams
ui/properties.rs    the palette: title, filter, type selector, groups   ui/properties/*.rs  a row's editor, the selector
```

- **Generalised by field kind and by category data.** A new category costs a row in `table.rs`. A new kind of editor is a `Kind` and
  an arm in `panel.rs` (what it is as an editor) and `apply.rs` (what it makes of an edit), and nothing in the UI unless it is a new widget.
- **The panel is a value.** `Panel::of` returns `groups: Vec<Group>`, each with `rows: Vec<Row>`, a row with its label, its text as shown
  in the project's units and its `Editor` (`Read`, `Text`, `Check`, `Choice` with each option's label and the value `modify` takes,
  `Link`, `Seam`). The UI draws it and sends back the row's key and what was done (`Edit`); `apply::command` is the only thing that makes
  params. So the whole palette, for every element of the sample house and the tower, is tested without a window.
- **Units**: lengths and areas are shown with `Units::with_unit` and `Units::area`, typed with `Units::parse`; files and commands stay in mm.
- **Never crash**: a hostile element's JSON (a string where a number is, an array of thousands, NaN as text) gives a blank value or a
  short row, never a panic (a test sweeps every element of both samples and a set of hostile values); counts and lengths are capped
  (`MAX_IDS`, `MAX_TEXT`, `MAX_OPTIONS`).
- **Where egui hardcodes what the core could say**: the rows table is in this crate (data, a row per parameter, marked with `msg!` for the
  catalog tool), the category names too (a copy of egui's `lang::category`, marked in `names.rs` as a duplicate to fold into the core). Nothing
  here needed a core change yet.

## 3. What is built

**Slice 1 and 2, the palette for an element (this branch).** `props/` and `ui/properties/`:

- `Panel::of(model, selection, filter, level)` is the whole palette as a value. One element, several of one category (a value they share
  shows, the rest are blank, an edit changes all of them in one `modify`), a mixed selection (the categories it holds, each a button
  that narrows what is shown and edited, the selection staying), and with nothing selected the plan of the level (egui's `PLAN` rows: name,
  associated level, level elevation, crop, section box, view range). Past `MAX_IDS` (1,000) elements it counts and lists no rows.
- Every row of egui's table is carried over (`table.rs` is a copy of `rows`, `PLAN`, `PLAN_VIEW`, `PLAN_DEPENDENT`), with the same rules for which
  row shows (`relevant`, no row for a length an element lacks, a hosted component's offset and a floor's that follows a room shown and not typed,
  work plane rows) and the same kinds. Lengths, points and outlines are shown with `Units::with_unit` and typed with `Units::parse`; areas and
  volumes shown with `Units::area` and `Units::volume`; commands and files stay in mm.
- The editors: read-only text, a field (Enter commits; a value typed over with itself is no edit), a check box, a list opened in place under its
  row (no popup), a link that selects what it points at, and a button for a dialog this window does not have (`seam`: View Range). A refusal, from the
  value typed or from the core, is said under the title of the palette and in the status bar, and changes nothing.
- Tests: `props/tests.rs` sweeps every category of the sample house and of a two-storey tower with its drawings (one element, three of a
  category, a field for each row typed over with itself, a check set the other way, every option of every list), and carries an edit through
  `Session::execute` and reads it back; `ui/properties/tests.rs` drives the window.

**Not built from egui's palette yet** (each is a row of the same shape, a kind, or an extra panel): the extra panels of the inventory above
(layers picture, floor slope presets, opening picker, sketch, ties, stair and ramp flights, curtain part panel, component family parameters,
the electrical group of a board and a circuit, the project's parameters, a sheet's title block, phasing, camera, section box, underlay,
schedule fields, a site point's panel), the greyed rows of a group's member, several views picked in the browser, a field committing when it loses
the keyboard (the kit's `TextInput` gives Enter only), the Framing drop-down's Type Properties button, `Apply` (a field commits on Enter, as in egui),
and the layer sample beside a wall type. Round 4 built none of these: it went to the dialogs and the scripts. The Revit shortcuts wait for the shared registry.

## Round 2: the Options Bar

What a tool in hand lets a person set before the click, so a tool no longer runs on the command's defaults or the first type there is
(egui: `lib.rs` `options`, `canvas.rs` `wall_params` and `run_params`).

- **The data** (`options.rs`, tested without a window): `controls(tool)` is the bar of each tool as a table (`Height`, `Field`, `List`, `Check`);
  `Settings` holds what was set (the top a height goes up to, the typed fields by key, the location line, the justification, the stair line, Chain,
  Gable, and the type picked for each category); `Settings::feed(tool, model, level, params)` joins it to the params the machine made (`tooling.rs`
  is not touched): the type (not over one the machine named, and a family tool takes a family only of its kinds), `top_level` or an unconnected
  `height`, `location`, `justify` and `offset`, `slope`, `overhang`, `gable`, `width`, `line`. A field that is no length, or a slope outside
  0 to 90 degrees, is refused with its text in the message and the click is given back. `items(tool, ...)` is what the bar shows, in the project's
  units; a height list ends with Unconnected, and its field shows only then. Fields default as egui's do (3000, 2600, 500, 30 degrees, the stair's
  1000), written in the project's units.
- **The App slice** (`app/options.rs`): `Bar` holds the settings, a `TextEdit` for each typed field of the tool in hand (made when the tool changes,
  what was typed kept in the settings between tools), and which list is open. `drive` calls `feed_options` on what a click makes, which also turns
  a chain the bar switched off into one wall per pair of clicks.
- **The Type Selector for a tool**: with nothing selected and a tool in hand the palette is about what it places (`Subject::New(category)`, title
  "New Wall"): the selector lists the category's types and a door's or window's family types too, with the pick (or the project's usual type) as the
  current one. Picking one stores it in the settings (`App::pick_type`), not as a change to an element. Selecting something brings the palette
  back to the selection; putting the tool down, to the plan.
- **The widget** (`ui/options_bar.rs`): a row pinned over the plan's top left (under the shape bar), with lists that open under it, fields,
  and Chain or Gable.

## Round 2: the typed length and angle

With a tool in hand and a point picked, digits typed over the plan are a length from that point, Tab goes on to the angle (degrees
counter-clockwise from east, a minus allowed) and Enter picks the point they make, toward the pointer when no angle is typed and as far as
the pointer when no length is (egui's `typed_length` and `drawing.other`).

- **`reading.rs`** (pure, tested without a window): `Typed` (the two fields and which Tab is on; a field starts with a digit or a point, an angle
  also a minus, and once it has something takes any character, so a unit, feet and inches or a fraction go to `Units::parse`; 64 characters at most),
  `point(base, cursor, typed, units)` (a length is above nothing and within `MAX_COORD`, an angle within a turn, the point finite and in
  range, each refusal naming what was typed) and `reading(typed)`, the line the status bar shows while something is typed.
- **`app/reading.rs`**: `type_text` (from the window's `Key::Text`), `typed_tab`, `typed_backspace`, `typed_escape` and `place_typed`, which pushes the
  point and goes through `tool_took_point` as a click there would, so the Options Bar's settings, the core's refusals and a chain all apply as for a
  click. A click, a change of tool and Escape spend what was typed; Backspace takes a typed character before it takes the last point.
- **Which tools**: a wall with its Line shape (a shape's own numbers are in the next section), a run, a stair or ramp's
  second point, a path, Move, Copy and Mirror. Rotate takes the number as an angle about its picked centre: Enter makes the two rays the machine
  turns between and the rotation is the core's `rotate`.

## Round 3: the tools' leftovers

- **A shape's own numbers** (`reading::numbers`, `shape_reading`; `App::numbers`, `place_numbers`): with the Wall tool's shape in hand and its first points
  picked, the digits typed are what the core's `draw::numbers` names for that shape: a rectangle's width and height (Tab goes from one to the other), a circle's or
  a polygon's radius, an arc's radius, a centre-ends arc's angle in degrees. Enter asks `draw::typed` for the next point those numbers make, on the pointer's side, and
  picks it as a click there would; a number that is none is refused with what was typed, and one that cannot be drawn (an arc's radius under half its chord, an
  angle of 180 degrees or more) says so and keeps the points. The status line reads them by name (`Width 3000 | Height _`). A shape with one number has no
  second field, so Tab is not its key.
- **Fillet Arc** (`tooling::fillet`, `fillet_radius_at`, `round`; `Held::Pair`): pick a straight wall, then a second; the click that sizes the arc is the third,
  and the radius is the one whose arc passes nearest it (the core's `curves::fillet_radius`, from where the two lines meet). The radius the Draw panel's shape options
  set would make it at the second pick; the shape options are not on the Options Bar yet, so today the click sizes it, or a number typed once the two walls are held
  (Enter makes `fillet {ids, radius}`; the digits are spent either way, and a refusal, an arc that does not fit, leaves the walls held to be sized again). The ghost is the arc
  and the two walls cut back to it, at the radius typed or the pointer's. egui's detail-line and sketch-line fillets are not here: the Wall tool is the only one
  with shapes.
- **Tangent End Arc** (`tooling::tangent_at`, `Ctx::tangent`, `Tooling::tangent`): the first point must be the end of a wall of the level or a detail line (or the start of one,
  which it leaves away from); the arc leaves the way that line ran. Refused with a message when no line ends there. The end clicked starts the next arc (`Chain::Last`),
  as egui chains it, and the Options Bar's Chain turns that off. The tangent is found when a point is picked and kept for the ghost, so no move of the pointer scans the model.
- **What stands before it is made** (`stand.rs`, pure; `App::stands`, `shape_preview`): a wall's ghost is its outline, the two faces and the ends, as thick as the type the
  Type Selector picked (else the project's usual one) and on the side the Options Bar's location line puts them (`walls::depth`). A door or a window is the element the
  core would make in the wall under the pointer (`opening_of`, fed by the same `Settings::feed` as the click: centred, hinged, facing, flipped by Space), and a
  column is one of the type picked; both are drawn as the plan draws them (`render::sketch`) and lit in the accent colour (`paint::lit`, layer `plan-stands`). Over no wall a door
  has no ghost. Not here: a structural column's, a footing's, a beam's and a component's ghost, and the dimensions egui writes beside them.
- **The shape bar** is two rows now (eleven buttons side by side are wider than the plan), and the Options Bar sits under it.

## Round 3: the discipline dialogs

egui has Reinforce, Quantities, Electrical Settings, a stair type's page and a curtain wall's Edit Pattern as windows of their own. Here each is a
`Discipline` (`discipline.rs`): the dialog described as data (sections of rows of cells: words, boxes, lists, check boxes, buttons; tabs; a foot of
buttons), with the text typed kept in `TextEdit`s, and one widget (`ui/discipline.rs`) draws every one. A dialog does what a button asks through a
`Host` (the model, the selection, `execute`, `batch` as one undo step, `say` for the status bar), which `App` is, so each dialog is tested with no window:
press, read the commands it made, read what it says. A refusal is the core's words, kept in the dialog (`error()`) and drawn inside it. The pure logic egui
keeps in its window crate is copied into each dialog's module (`ui-egui` is untouched).

- **Opening**: `App::open_discipline(Kind)`, from Find (rows of the same name come before the generic command's form, so Reinforce, Materials, Steel List and Cut Plan open
  their dialog), `Discipline::opened` asks the project for what the dialog shows at once. The dialog is taken out of `Dialogs` while it works, so it may run commands, and put
  back unless it asked to close (`Outcome`). A button that asks for a file (`Foot::file`, Export) opens the system's dialog first and `Discipline::saved` is told where.
- **Reinforce** (`discipline/reinforce.rs`, RF): egui's groups of fields for a beam, a column, a round column, a footing and a floor as data, the cover, the steel, and the
  standard to check against (NBR 6118's aggressiveness class, EN 1992's exposure class and fyk). The fields filled become the `reinforce` command's parameters (a number that is none
  is refused naming its group and what was typed); presets are the core's `reinforcement_preset` (save under a name, load into the fields, delete); the check's notes keep the dialog open
  with the bars made, and Remove Bars deletes what the command made for the host. Not kept: what was typed for the next host of the same kind (egui keeps it).
- **Quantities** (`discipline/quantities.rs`, QT, BL and CU): Materials, Steel List and Cut Plan as three tabs over `quantities`, `steel_list` and `cut_plan`, each result as tables (300 rows
  at most, the rest are in the file), Calculate, Export (CSV or Excel through the command's own `path`), and Create Schedules as one undo step. A cut plan waits for the stock length typed.
  Not here: the schedule made is not opened as a view.
- **Electrical Settings** (`discipline/electrical.rs`, `renames.rs`): the voltages, distribution systems and wire types as three tabs, each a table with rows to add and delete, edited as a
  draft and applied as one undo step by `voltage`, `distribution_system` and `wire_type` (OK closes, Apply reloads the draft from the project). The numbers are typed in boxes, a number that is
  none is refused naming its row and what was typed, a name blank or used twice is refused, and a voltage a system supplies cannot be deleted. A band left as the 10 per cent around its
  nominal follows the nominal typed (the core's `Voltage::around`). The commands go in an order the core can do them in, by `renames::plan` (copied from egui's `renames.rs`: a rename
  chain from its end, a swap through a spare name, a name freed by a delete taken, an entry deleted and made again changed in place).
- **Stair Type** (`discipline/stairtype.rs`): the selected stair's type as egui's stair page has it: what carries the treads (a list of four), the sizes that apply to that (a slab, treads and risers,
  stringers, a centre stringer, finishes), the steps (begin and end with a riser), the finish edge and the materials, the eight dimension rules each a least and a most with a tick (off, the building
  code's number shows), how plans show it on the level below, its own and the level above (ten ways), the lines, fill, walk line symbols and cut mark. The sizes that do not apply to the construction
  are not sent, so switching back finds them again. OK sends all of it as one `type` command (the type changes everywhere it is used) and Apply keeps the dialog open. egui's little pictures of
  the constructions and of the ways a stair shows in plan are not here. Opened from Find on a selected stair (a ramp's page is round 4's).
- **Edit Pattern** (`discipline/curtain.rs`): a curtain wall type's pattern, as egui's Edit Pattern window: the grid's columns and rows (a size each, add and remove, the fit and
  the justification), the borders and the corner mullion, which mullions run through, restarting the pattern at levels, the smallest panel, and the module and thickness it makes. egui draws the
  module to scale and a click picks a piece; here the pieces are three lists of check boxes (the panels, the vertical mullions, the horizontal ones, each named by its column letter and row number),
  and what is ticked is given a panel type, a mullion type and a join below (a mix of types has none picked). OK or Apply puts the pattern on the type as one `type` command. The type is the selected curtain
  wall's. Not here: the picture of the module, the curtain tools and panel pickers on the plan (egui's `curtain.rs` is also the plan's part picking, grid lines and segments), and the message about a
  segment left too small for a panel.

## Round 4: more dialogs

- **Ramp Type** (`discipline/ramptype.rs`): the selected ramp's type as egui's `RampDraft`: solid to its level or a slab of its layers, the solid's material, the ways plans show it on the level below,
  its own and the level above, the lines, fill and symbols. It shares the stair page's lists (`stairtype.rs`). OK or Apply sends one `type` command. A ramp made with no type is solid down to its
  level and has none to edit (the dialog says so). The type's layers are not here (they are egui's Type Properties' own, and Rune's Type Properties shows them as rows).
- **Run Script** (`discipline/script.rs`, `Cell::Area`, `Host::script_try` and `script_run`): Manage > Run Script as egui has it. The script, one command a line (`#` a comment), is Tried first (the
  core's dry run: what it would make, change and take away, and the warnings it would leave, with the project untouched) and Run goes ahead only once the same dry run passes, all or nothing and
  one undo step (`Session::script_atomic`); a line that would touch a file or the history is refused before anything runs. What Try said stays only while the text is the script it was of.
- **Markdown and reports** (`markdown.rs`, `discipline/report.rs`): `markdown.rs` is egui's parser for the subset a plugin's report may be written in (headings, paragraphs, strong and emphasised text,
  inline and fenced code, lists, GFM tables, quotes, rules; a code fence never closed is the one error), copied with its tests and no window in it, leaving `ui-egui`'s copy as it is. `Report` lays a
  parsed report out as rows (a heading strong, a list item a row, a table's cells side by side, a link that may be opened written with its address) or shows a text report a line a row, cut to 256 KiB
  and 1,500 rows, with Copy for all of it. A command whose reply has a `report` (a plugin function) opens one from the generic form's Run (`App::open_report`).
- **PyAddins** (`discipline/pyaddins.rs`, `Discipline::tick` and `busy`, `Host::poll_run`, `undo_mark`, `squash` and `select_ids`; the `bimcraft-pyaddins` crate is a dependency of the Rune crate, as of
  the egui one, and adds nothing to its lock but itself): the Player. The user's folder of Python scripts is listed (the samples are put in it once), the script chosen is read by Python for what its
  `main` asks for, and the form is made of that: a typed box for a number, a text or a length (in the project's units, given in millimetres), a check box for a yes or no, a list for a choice, a level or a
  library name (wall types, materials). Run checks the values against what `main` asks (`inputs::resolve`: a number that is none is said with the input's name and what was typed) and starts the
  script in the user's own Python in a process of its own. The window asks for frames while it runs (`ui::poll`): each frame its requests are answered as an agent's are (checked, one that would replace the
  project refused, `bridge::run`), what it printed and how it ended are shown under the form, a selection it asks for is made, and its commands are squashed into one undo step, `PyAddin`, at its end. Stop kills
  the process; so does closing the dialog. Round 5 added the ribbon buttons made of scripts, New Script and the Python and editor settings. Not here: restarting the last run, and the form remembering what it was given.
- **Plugins** (`discipline/plugins.rs`, `app/plugins.rs`; `bimcraft-plugin` is a dependency of the Rune crate, as of the egui one, which brings `wasmi` into its lock and no HTTP client): the plugin folder
  is read on a thread of its own when the window starts (`App::load_plugins_soon`, taken in by `ui::poll`) and put in the session's command registry. The dialog lists each plugin (its id, author, number of
  functions, loaded, disabled or failed and why, its palettes), switches it off and on, shows the file access its manifest asks for and lets the user allow it or take it back (kept in the folder's
  `state.json`), lists the folders that could not be read and the plugin log (the plugins' own words are not translated), and Refresh reads the folder again. Find lists the loaded plugins' functions by label
  and plugin name and runs one with no parameters (`App::run_plugin_function`): a reply with a `report` opens it (`report.rs`), a refusal is the status bar's. Round 5 added the ribbon tabs and the panels a plugin declares. Not here: the form of a function's parameters, and the file dialog before a function that needs a path.
- **Reinforcement Detail** (`discipline/rebardetail.rs`, DD): the dialog over `rebar_detail` for the reinforced beams, columns, footings or floors selected: where the sections are cut (stations, in
  the project's units, blank for the default), the scale, whether the steel list is on it, and which sheet it goes on (none, a new one, or one of the project's). Make makes the details, with the sheet
  first when a new one is asked, as one undo step; a refusal stays in the dialog. Round 5 shows what it made: the sheet it went on, else the detail itself (a reinforcement detail is not drawn in this window yet, so that view says so).

## Round 5: the seams, the ribbon's other tabs and the audit of the discipline tabs

**Seams of rounds 3 and 4, each with a test.** Opening a view drops the digits typed for a point (`forget_typed`, from `open_view`), and a view that is not a plan also puts down the tool in hand (the ribbon and the
Options Bar follow) as it already gave up a paste waiting for its click. Replacing the project (`execute` of New, Open, Recover, Highrise or Tower, `start_sample`, `open_path`) goes through one
`forget_old_project`: framing, history, points picked, selection, the paste waiting and the typed digits (the merge with rounds 5 of the views, the Assistant and Co-Work added what the views hid for now, the Assistant's chat and Co-Work's session to it, and a Co-Work join calls it too).

**What round 4 left.**

- **Reinforcement Detail** shows what it made through `Host::show_made` (defaulted): the sheet it was put on, else the first detail.
- **Plugin tabs and panels** (`app/plugins.rs`, `discipline/pluginpanel.rs`): the ribbon draws the tabs the loaded plugins declare after the built-in ones (the palette of the other profile lists them under the tools),
  a button running the function; the common Plugins tab also holds a button for each panel the plugins declare, and Find lists panels beside functions (`panel:<plugin>:<panel>`). A panel is a dialog of the
  framework, not a docked palette (Rune has no dock): its widgets as rows (labels, boxes for texts and numbers in the project's units, check boxes, lists of choices, of levels and of the library's names, the
  selection's size, buttons that wait for their condition, a table, a block of text), `on_open` and refresh called as egui does, the values sent as the call's parameters (a number that is none is refused by name,
  the widget's range kept), the answer's `panel` filling the widgets, the table and the text, and its `report` shown under them. The tests use a plugin assembled by hand (`plugin_fixture.rs`), so they need no WebAssembly toolchain.
- **PyAddins** (`discipline/pyaddins.rs`, `app/pyaddins.rs`): the ribbon's PyAddins tab holds the Player, Python and New Script, and a button for each the folder keeps (a script run with the inputs it keeps: the
  Player opens with it already running). The dialog has three pages: the player; New Script (a name, suggested as Dummy Script, 2, 3, the template written, the script chosen; a name taken or bad is said on the page);
  and the Python and editor settings (the path, the editor, Find Again, Install Skill and the commands for an agent), kept in the folder. Reload also reads the folder's buttons again (`Host::pyaddin_buttons_changed`).
- **Previews** of a structural column and an isolated footing before the click, as their commands make them (`stand.rs`, `stood_of`).

**The tabs of the other disciplines.** The ribbon had Architecture, Structure, Plumbing and Electrical with a few tools each. Structure now has Floor: Structural, the floor tool asking for a slab with `structural`. It also has the tools of egui's Plumbing (Pipe Fitting, Pipe Accessory), Electrical (Electrical Equipment, Wire),
Lightning Protection (Air Terminal, Down Conductor, Earthing Electrode, Earthing Conductor, Inspection Box) and Data (Data Outlet, Voice Outlet, Rack, Patch Panel, Cabling) tabs: a run is a tool of the same machine as a beam (`wire`,
`cabling`, `down_conductor`, `ground_conductor`: two clicks, the Options Bar's justification and height), a fixture is the first family of its kind at the click, as Outlet and Lighting Fixture are. Two tabs of buttons follow
the tools' tabs (`app/actions.rs`): Reinforcement (Reinforce, Detail, Materials, Steel List, Cut Plan, Frame, Remove Framing) and Circuits (Create Circuit, Panel Schedule, Load IEC 60617 Symbols). A button opens the dialog, runs Frame or
Remove Framing on the selected walls, floors and roofs (one step, the core's words when it cannot), or opens the command's form.

**The audit: what egui's Structure, Plumbing, Electrical, Lightning Protection and Data tabs have that this window lacks** (read from `structure.rs`, `mep.rs`, `reinforce.rs`, `steel.rs` and `rebar_detail.rs` against `discipline/`, `tools.rs` and `tooling.rs`).

1. Structure: Frame offers the project's framing types in a drop-down (the button frames with the default).
2. Structure: the Options Bar of an isolated footing (thickness, top offset) and the chain check of a run's tools; a run's contextual tab title and the status line's hint of the next click.
3. Reinforce does not keep what was typed for the next host of the same kind; Quantities' Create Schedules does not open the schedule it made (`Host::show_made` is there for it).
4. Create Circuit, Panel Schedule and Load IEC 60617 Symbols open the command's generic form, where egui's buttons act on the selected devices and board and on the library at once.
5. Fixture tools place the first family of the kind where the click is: no Space to turn it, no ghost before the click (only a structural column and a footing have one), no hosting on a wall (devices, boards, panels), a roof (air terminal), a pipe's height (fittings, accessories) or the level's depth (electrode, inspection box).
6. Runs have no ghost before the second click (`render::sketch` draws no run), Down Conductor's upright form (the same point twice with two heights) and Earthing Conductor's depth under the level are the command's defaults, and a run's ends cannot be lifted in a 3D view.
7. Cable Tray is in the Electrical tab only (egui has it in Data as well).
8. The fixture tools' shortcuts (PX, PF, PA, EE, DV, LF, AT, EG, IB, DT, VO, RK, PB) are not commands of the core, so they wait for the shared registry.

**Left from the lead's list**: the palette's extra panels (layers picture, floor slope presets, stair and ramp flights, parameters, electrical, title block, phasing, camera, underlay), the curtain module picture and its plan tools, and the previews of beams
and other runs, and of components.

## Round 6: the palette's data rows, the curtain picture, previews of runs and components

- **The palette's rows from the project's data** (`props/extras.rs`, merged into `Panel::fill`): a component's (or a door's, or a window's) instance family parameters under Revit's headings
  (a heading the family made up is Other; a parameter a formula works out, or that only reports, is read-only, a material a list, a yes or no a check box), the project's parameters of the
  category (`Project Parameters`: a field, a check box for a yes or no, read-only ones shown; an area is shown and not typed), and Phasing (Phase Created, Phase Demolished and the design option as lists, blank
  where the elements differ). An edit is a `modify` with `params`. A row's key is `&'static str`, so each parameter's key is made once and kept (`interned`,
  at most 4,096 names in a session; past that a parameter has no row). Not here: the layers picture, floor slope presets, the opening picker, a sketch's rows, Tied To, stair and ramp flights, the
  curtain part panel, a board's Electrical group and a circuit's, a sheet's Title Block, a view's Phasing, Underlay and Camera.
- **The curtain module, drawn** (`Discipline::picture`, `Picture` and `Patch` in `discipline.rs`, `ui/discipline.rs`): Edit Pattern shows one module to scale, each panel in its material's colour and each
  mullion a bar over its line (a line with none a faint one); a press picks a piece, Shift adds it, and the lists of ticks below show the same picks. A pattern of more than 400 pieces has no picture and keeps
  the lists. Not here: the curtain tools and panel pickers on the plan, the grid lines and segments.
- **Previews** (`stand.rs`): a run (beam, pipe, conduit, cable tray, wire, cabling, the conductors, a wall footing) is drawn from its start to the pointer before the second click, as `runs_of` makes it, and a family tool's
  component (the first family of its kind, or the type picked) stands at the pointer.
- **Reinforce keeps what was typed** for the next host of the same kind (`Host::kept_texts` and `keep_texts`, defaulted; `App::dialog_memory`, bounded). Create Schedules shows the first schedule it made. The isolated footing's Options
  Bar has its thickness and top offset.
- **A dialog does not outlive its project** (`forget_old_project` closes the discipline dialog, and one out working when its own command replaces the project is not put back): ids begin at the same number in every project,
  so a Reinforce left open would have armed another project's element. Tests also read a dialog over a model that something else (the Assistant's tools, a plugin) changed: the core's refusal is said in the dialog.

Still open from the audit above: Frame's drop-down of framing types; Create Circuit, Panel Schedule and Load IEC 60617 Symbols acting on the selection and the library at once (they open the command's form); a fixture's Space turn
and its hosting on a wall, a roof or a pipe's height; Down Conductor's upright form and Earthing Conductor's depth; lifting a run's ends in a 3D view; Cable Tray in the Data tab; the fixtures' shortcuts, which wait for the
shared registry.

## Round 7: drawings under the rows, the View Template list and View Range

- **Drawings under the palette's rows** (`props/extras.rs` `blocks`, `props::panel::Block`, `ui/properties/blocks.rs`; `Panel::blocks`, shown above the groups as egui's are under the Type Selector): a type's
  layers to thickness (a wall's across, with the six lines it can be located by as places to press; the one the walls share is picked, and a press is a `modify` of `location`; a slab's down, with nothing
  to press; a curtain wall has none), the four ways a door opens as tiles (`Opens`: a `flip` with `hand` and `facing`, for the doors among those selected that can flip at all) and the slope of floors
  (Flat, 1%, 2%, 5% as tiles, a `modify` of `slope` that keeps a falling floor falling; a floor with no slope arrow says it is flat, and drawing the arrow is the Slope Arrow tool, which this window does not
  have). A press is `App::palette_block(kind, arg)`. egui draws the door's plan with its arc and the slab at its angle; the tiles here say it in words.
- **View Template** is a list (the project's templates, or none) and sets the plan's `template` through `graphics`, in place of the seam.
- **View Range** (`discipline/viewrange.rs`, opened by the palette's View Range row through `App::open_view_range`, with no `Kind` of its own): one plan's Top, Cut Plane, Bottom and View Depth, each a list of what it
  is measured from (every level by name and Unlimited; the cut plane its own level alone) and an offset, run as a `modify` of the plan's `view_range` on OK or Apply, the core's words when the planes are out
  of order, and shown without Apply where a view template controls the range. Not here: several plans at once (measured from each one's level), and egui's picture of the planes in a section.
- **Seams that remain** (`Editor::Seam`, which says "is not in this window yet"): Visibility/Graphics (egui's dialog is large; the `graphics` command has `hide`, `show`, `categories` and `filters` for it) and Background
  Grids (`graphics` takes `background_grid` with `visible`, `spacing`, `divisions` and `rotation`; egui also draws the grid on the canvas).
- **Not built this round:** the family document's adaptive-point rows (Constraints, Adaptive Component, Graphics and Associate): a point is a node of the family's `Definition`, so they need a `Panel::of` over
  `doc.adaptive.modeller.selection`, an edit through `FamilyDoc::set_adaptive` and the "=" dialog over a node's fields, a slice of its own; and the palette's opening picker for windows, the sketch rows, stair and
  ramp flights, the curtain part panel, a board's Electrical group, a sheet's Title Block, a view's Phasing, Underlay and Camera rows.
