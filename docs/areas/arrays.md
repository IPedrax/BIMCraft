# Arrays

Revit's Array with its Group and Associate, laid out in Archicad's Multiply's ways: `crates/core/src/array.rs` (the commands,
the element and its rules; tests in `array_tests.rs`) and, in the window, `crates/ui-egui/src/array.rs` (the dialog, the clicks,
the preview, the count and the grip on the plan, Properties; tests in `tests/arrays.rs`).

## What an array is

`array {ids, kind, count, ...}` copies the selection. With `group` (the default for every kind) the selection becomes
a group, or stays the one group it already is, and each item is a group of that one type: Edit Group changes every item, as in
Revit. The array itself is an element (`Element::Array`, category `array`) that is never drawn: it holds the layout and its
groups' GUIDs (`members`, row after row for a matrix, a nil GUID where an item has gone). Model groups make a model array, detail
groups a detail array (`detail`), in the detail groups' view: notes, detail lines, filled regions and annotation symbols array as
detail groups, flat in their view (a detail array that would rise or tilt is refused).

| Kind | Layout | Keys |
|---|---|---|
| `linear` | along a line, in plan or in space | `to`: [dx, dy] or [dx, dy, dz], from the first item to where `fit` says |
| `radial` | round a centre, counter-clockwise for a positive angle as seen from where `axis` points | `centre` (or `about`) [x, y] or [x, y, z], `angle` in degrees, `axis` [x, y, z] (up unless given) |
| `matrix` | rows of columns | `to` along the columns, `to2` along the rows (each 2 or 3 numbers), `rows` |
| `path` | along a line of the model, from its start | `path` (a curve's fields) or `path_of` (a wall, a grid, a reference plane, a room separator, a detail line, a run, or a list of lines that meet end to end, joined: a polyline; a spline is followed alone); `spacing`; `rotate` turns each item with the path |
| `elevate` | straight up | `rise` in mm |

`fit` says what the click measured, as Revit's Move To and Archicad's methods do:

- `second` (Revit's Move to 2nd, Archicad's Increment): `to` and `angle` reach the second item; a path's `spacing` is the step.
- `last` (Move to Last, Archicad's Distribute): they reach the last item, the rest spread between; a full 360° turn and a closed
  path divide into `count` spaces, so the last item doesn't stand on the first.
- `last_space` (Archicad's Distribute −1): they reach one space past the last, so the items divide the distance into equal spaces.

Archicad's Spread (the spacing typed, the count from the drag) is the window's: it works out the count and sends `second`.

The first item's placement is the array's `at`, `rise` and `turn`; item `i` is the first moved by `Array::motion(i)`, a move,
a rise, then a turn about a point (`Rigid`). A radial array round a tilted `axis` (one not straight up or down) swings its items
round it, unturned: they keep standing upright. Heights are measured from the items' level (a group's) or their wall's base (a
door's): a `centre` given with a z is the model's height, turned into that.

### Places, kept

The array keeps where each item stands (`places`: x, y, z and angle, absolute) and changes them only when the array is changed:
`array` and `edit_array` lay them out (`Array::laid_out`), `keep` moves them with a rigid motion of every item, respaces them
when one item moves. So what an array is made from may change or go: its path's line moved or deleted, its count's grip left,
and it stands where it was; a file's places that don't match its items are refused by `Model::check`. A view never works an
array out: it reads `Array::place(i)` (`shown_motion` for a front end's preview).

### Groups up off their level

A model group stands `offset` mm above its level (Revit's Origin Level Offset; `Placement::rise`), its members raised by that
(`relevel::lifted`) and lowered again when Edit Group captures them. `move` and `copy` with a dz change a group's offset rather
than its members, so an array that goes up, or `elevate`, is groups of one type, each its rise higher.

### Doors and windows along their wall

A lone door or window arrays along its wall and up it (`kind` linear, matrix or elevate): the array's `host` is the wall, its
`at` and places in the wall's terms (x the offset along it, z the sill), and `to` is taken along the wall wherever it points.
Its items are the openings themselves, not groups (a group can't hold a door without its wall): they are kept alike, so a change
to one's type, width or any other value is a change to all, each keeping its own offset, sill and mark. Items that would run past
the wall's end or below its base are refused, saying how many fit (`array::in_wall`).

### Running out

Items that would run past the end of their path, round past a whole turn, or out of their wall are refused with an error that
says how many fit and what to give instead (`count`, a smaller `spacing`, or `fit` last). The window asks first, through
`array::plan` (the array a command would make, made of nothing): it previews and makes as many as fit and says how many of those
asked for that is.

## Kept after every command

`array::keep` runs in `Session::perform` before `groups::keep`, on the arrays a command touched (changed, or one of their groups
changed), found through the lookup's referrers, so an edit elsewhere costs nothing:

- A group deleted, ungrouped, or retyped to another group type leaves a hole: its place stays in `members` as a nil GUID, and its
  dot shows empty on the plan. An array left with fewer than two groups is removed; its groups stay as plain groups.
- Every group moved or turned by one rigid motion (Move, Rotate, a drag of all of them): the array moves with them.
- One item of a linear array or a matrix moved and not turned: the array respaces from the first item (its `to`, `to2`). The first
  item moved alone keeps the last where it stands.
- Anything else (two items moved apart, an item turned, one mirrored) is refused with `array::APART`, which says to use
  `edit_array` or `dissolve`.

`edit_array {id, ...}` takes the array or any of its groups (or doors), and the same keys as `array` (`count`, `rows`, `fit`,
`to`, `to2`, `centre`, `axis`, `angle`, `path`, `path_of`, `spacing`, `rotate`). Items keep their places by column and row: a count made bigger fills new
places with groups of the type, a smaller one deletes the groups past it (and their members). `dissolve: true` removes the array
and leaves its groups where they stand. Deleting the array deletes nothing else. Copy and Mirror refuse an array: copy or mirror
its groups.

`Model::check` holds an array to `array::layout` (2 to `MAX_ITEMS` items, finite points, a direction that isn't nothing, a matrix's
two directions not parallel, a unit axis, a radial angle within a turn, a path long enough, a place for every item) and to its
items: each live group of its group type and kind (each live opening of its wall and category, for a hosted array), and none in
two arrays. A file holds an array as it holds any element (`lenient` reads it kindly); IFC writes its
groups' members, not the array.

## In the window

Modify > Array (AR, `Tool::Array`) needs a selection, and works in floor and ceiling plans, sections, elevations and the 3D
view. Its clicks are taken on the view's `Board`: a plan's x and y; a section's or an elevation's drawing plane (along and up);
the 3D view's active work plane, at whatever angle it lies. Off a plan, model items' steps go as 3D vectors (`to`, `to2`), a
radial array's centre as a point in space and its `axis` as the board's normal; what the view draws (detail groups) steps in the
view's own terms. Its dialog has a tile for each layout (the five
icons, `Array`, `ArrayRadial`, `ArrayMatrix`, `ArrayPath`, `ArrayElevate`, drawn in the SVG set's style) and, for all but Elevate,
one for each method, drawn in the dialog's painter: four items in a row (round an arc for Radial) with the measure the click makes in
the accent. Under them are Number, Rows, Spacing or Rise, Angle, Group and Associate, and Rotate with Path. What the options keep is
`BimApp::arraying`, kept from one Array to the next.

- Linear: a start point, then where the second item (or the last, or one space past it, or how far for Spread) goes.
- Radial: the centre, then the angle's start and end; with an angle typed (not Spread), the centre alone.
- Matrix: a start, a point along the columns, a point along the rows.
- Along Path: a click on the line to follow, which is lit under the cursor. The path runs from its end nearer the selection, and
  for Increment a second click says where the second item goes along it.
- Elevate: OK makes the copies.

Each point snaps as any point does (Shift squares it to the first); in the 3D view it snaps as Measure's does, to a corner or an
edge seen near the cursor (`measure_point`), taken straight onto the work plane, else it is where the cursor's ray meets the plane.
From the second point on, a length typed (and after Tab an angle) puts the next point that far toward the cursor, as a wall's
length does, in every view (`BimApp::array_aimed`, Enter `array_enter`); the count beside the cursor says what is typed. Before the
last click every item is drawn where it would
stand (at most `ARRAY_GHOSTS` of them), with the count beside the cursor (and "N of M fit" when the items run out): in a plan the
selection's own lines (`canvas::ghosts`); in a section or the 3D view the boxes round the selection (`array::boxes`, at most
`ARRAY_BOXES`) moved to each item's place, or, for detail groups in a section, their lines. Along Path in a section or an
elevation takes only what the view draws; a model item follows a line picked in a plan or the 3D view. The last click runs
`array` and selects the first group (or door).

With one group of an array selected, the plan shows Revit's controls (`array::controls` in the core, `BimApp::array_controls` in the
window): a dashed line through the first row (an arc for Radial, the path as it runs), a dot at each item (an empty one where an item
has gone), the centre's cross, the count past the last item (a click types a new one, a matrix's rows too) and a square grip at the
item `fit` measures to. Dragging the grip shows the items as they would stand, and on release runs `edit_array` with what
`array::dragged` works out: `to`, `angle`, or a path's `spacing` (with fit second). Properties adds an Array group: the layout,
Number, Rows, Move To (2nd, Last, Last −1, keeping the items where they stand), Spacing (kept as typed until Enter or a click
away, `BimApp::field`) or Angle Between, Rotate with Path,
Select All Items and Dissolve Array.

The Family Editor's Array (AR) shares the dialog (`array::form`, `array::numbers`) with Linear, Radial and Matrix, and keeps an
array of a group of symbols in the family itself, its count a number or a parameter's formula ([families](families.md)).
