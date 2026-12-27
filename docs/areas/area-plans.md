# Area plans

A building's square footage: what it covers to the outside of its studs, level by level, on plans of its own, with a
table that adds it up. The code is `areas.rs` (the elements, their loops, rounding, lines from walls) and
`commands/areas.rs`, and `areas/look.rs` what a window asks while areas are drawn; the tests are `crates/core/tests/area_plans.rs`
and `area_tools.rs`.

## What there is

- An **area set** (`area_set`, `Model::area_sets`) is one way to measure the building, with area lines, areas, types and
  plans of its own. A project starts with **Gross Building** and **Rentable**. A set says which face of a wall its lines
  take (the outside of the studs unless changed), and one set at most is marked as the one sheets read (`sheet`), which
  every command works in unless told another.
- An **area line** (`area_line`, `Element::AreaLine`) bounds the areas of its set on its level and nothing else: no wall,
  room or floor reads it. It is any shape a detail line is. One taken from a wall keeps the wall's GUID, the face and the
  offset (`Picked`). It goes where its wall goes (below). `on_wall` says whether it is on that face, and a new area, area
  plan or Area Summary warns of the lines that aren't, as a file from before lines followed may have. Moved or redrawn
  off the face, or with the wall deleted, it forgets the wall and stays where it is.
- An **area** (`area`, `Element::Area`) is placed at a point, and covers the smallest loop of its set's lines round it
  less the loops standing free inside. Loops are found as rooms' are (`geom::faces`), among area lines alone. Two areas
  share the one line between them. A loop with no area in it is a void: that is how a stair opening or a space open to
  below is left out. With no loop round it an area has no number, not zero; a second area in a loop has none either, and
  its command says whose the loop is.
- An **area type** (`area_type`, `Model::area_types`) says an area's set, its fill colour and the **total group** it is
  added in. The starters are Livable (group Livable), Garage, Patio and Porch (group Other) in Gross Building, and Rentable
  and Common in Rentable. They are a start, all of them changed, renamed or deleted freely. An area's **name** is free text;
  names are compared without case, so `Deck` and `DECK` are one name, printed as it was first spelled.

## Lines from walls

`area_line {walls: "exterior"}` follows the outside of the walls the level's plan cuts. What is outside comes from the
walls' plan (`outlines`): the outer boundary of what their centre lines enclose, so it doesn't matter which way round a
wall was drawn. Neighbouring lines are run to their corner; where one wall's face stands out past the next one's, a short
line closes the step. `walls: [ids]` takes the walls named, each on the side facing out of the building, or its own
exterior side for a wall inside it; `side` or `flip` says otherwise. A wall's line that stops short of another, as an inside
wall's does at the outside wall's drywall, is run on to meet it (`met`), and where two walls' faces are out of line a short line of no
wall closes the step. Only the lines a command takes from walls do so, and lines there already only to meet those; the reply
lists both (`extended`, `joints`). A garden wall that closes a court against the house is part of the outline, court and all:
name the walls there, or draw the lines. A court closed on every side by the building's own walls is inside the outline too,
and counts until the walls round it are taken by id, which leaves its loop a void. A wall type with no structural layer has no studs
to measure to: its finish face is used, with a warning. 

A wall has one line on a stretch of a face (`retake`). Taken again, the line there goes where the wall is now (`refreshed`),
the lines it takes the place of and the joints left behind by the move go (`removed`), and one already in place is left
(`already_there`). So after walls move or change type, `area_line {walls: "exterior"}` again, and any inside wall that moved by id,
is the refresh. An inside wall's line that met one that moved is cut back to it where it now runs past (`overshot`), or goes after
it as far as its wall does (`left_short`), and the reply
warns where it can't reach. A line that goes on along its wall past the outline, between a house and its garage, keeps its length. A wall whose
line was flipped keeps it on the face it was flipped to: the outline taken again gives it no second line.

The studs are the type's `structure` layer: a type whose sheathing is marked as structure is measured to its sheathing.

## Editing lines

`trim_extend`, `corner`, `split`, `offset` and `fillet` take area lines as they take detail lines, among the lines of one set on
one level; `trim_extend` also trims one to a wall, a grid or a detail line on that level's plans. A line edited along its wall
stays that wall's, an offset one as far out as it now is (`redrawn`); an arc that rounds a corner is no wall's. `flip` sends
lines taken from walls to their walls' other faces, over the same stretch, and what they met runs on or back to meet them.

## Checks and what a window asks

**Lines follow their walls** (`areas/follow.rs`), in the step of the command that moved a wall, flipped it or changed its type, and
its reply names them (`area_lines`). Where a set has the building's whole outline, it is taken again as `area_line {walls:
"exterior"}` takes it. Any other line is carried with its own wall: its face's whole line stays that, a stretch stays that
stretch, measured on the wall as it was, so a house moved far or turned leaves none behind. A wall turned round keeps its line on
the same side of the building, so on its other face. A line drawn by hand stays, but where it ended on a line that moved it runs on,
or is cut back, along itself to meet that line again. A line the command itself changed, and one that was off its wall before, are
left alone. An area whose walls
all went alike, as when a whole house is moved, turned or mirrored, goes with them, and its label (`areas` in the reply); lines
drawn by hand that hang together with that house's lines alone, a porch's say, go too. A new wall outside the outline is not taken in: that
is All Exterior Walls.

What can't follow is said, once, in the reply's `warnings` (`areas::warn_of_left`): its area keeps the number it had
(`areas::out_of_date`, `Look::out_of_date`) until those walls are taken again. So is an area that had a loop of its own and has none
after the lines went or were deleted, open now or sharing another's (`areas_lost`); the window names it in any view. Points, labels and
lost loops are looked at only on the levels and sets whose lines the command changed, so an edit costs its own level's areas.
The building's outlines are kept with the model (`Derived::outlines`), and laying the lines leaves what is kept of the walls as it was
(`Derived::walls_stand`). Nothing in the step may hold a second `Arc` of the model while it edits: the engine would lose what the command
changed and check the whole project (`area_speed_tests.rs`).

`area_check` says what is wrong on a level: areas no loop closes round and where each loop is broken (`gaps`), second areas
in a loop, loops inside the building with no area, and lines off their walls. It changes nothing.

A window asks the same of `Look`, made once for a model and then asked by point: `at` the loop under the cursor and the area in
it, `gaps`, `empty`. A gap runs from a line's loose end to what it would meet
straight on, or to the nearest other end, sooner square than askew. The shortest one that closes a loop round an open area is
marked; where no single one does, those on the loop that closing them all makes. An end a little past a corner is no loose end.
Empty loops are those inside the walls'
outline: a stair opening is one on purpose, so they are an aid on screen and never printed. `WallLines` gives the line a click
on a wall would lay, or the whole outline, and whether it is there already. `gone_together` says before lines are deleted which
areas would end up in one loop; to keep the later one, delete the first along with the lines. `names` and `plans` list a set's names with
their types and a level's area plans.

An area's label may stand away from its point (`label`): the point alone says which loop the area is in.
Where a wall or a line moves past the point and the same lines still close a loop, the point goes back into that loop, so areas never trade
numbers. A new line drawn round the point leaves the area there, covering what was fenced off. A new area clicked close to a line has its label clear of it.
Where a wall that moves would leave the label across an edge or outside, it slides back in, no farther than it must where that will do (`area_labels` in the reply).

## Rounding

It is done in one place (`rounded`, `total`, `shown`), which the plan's labels and schedules read, so that no two disagree
and every printed column adds up: each area is rounded, as its label reads; a name's row adds its areas so rounded, and a
total adds the rows. A
project in feet rounds to the whole square foot, a metric one to 0.01 m²; Project Units' decimals for areas say
otherwise. The `area_m2` a command returns is not rounded so.

## On plans, schedules and sheets

`area_plan` makes a plan view of a level with `area_set` on it. It fills each area in its type's colour and writes its name
over its area; the building is behind in halftone with its rooms hidden, which is the view's own Visibility/Graphics to
change. Areas and area lines show in the area plans of their set and in no other view. Everything a plan does (scale, crop,
notes, dimensions, templates, sheets, PDF) an area plan does.

Areas are a schedule category (`area`: Name, Type, Level, Area, Perimeter, Area Set, Total Group, Comments).
`schedule {template: "area_summary"}` makes the **Area Summary**: a row for each name, a total under each group, no total
of everything (a porch is not added to what is lived in), the totals on a grey ground. It uses two things any schedule can: a sort field's `footer`,
which ends each run of its value in a row of totals, and `grand_total: false`.

An area whose loop is open has no number, so neither has any total it would be in: its row in the Area Summary and the totals
under it say NOT ENCLOSED as the plan does, not the sum of the rest. A second area in a loop counts nothing and is left out.
To find it, open the area plans: the area that says NOT ENCLOSED has no fill, and its loop is missing a line.

An area's Name, Type and Comments are typed in a schedule's cells, its Type one of its own set's. A formula reads its Area as the
plan shows it (`calculate: "shown"`), and has no value while the loop is open; a check minds an open area as an empty value.

An area takes tags as a room does, of a tag type for areas (`tag_type {of: "area"}`), for several categories or of none (its
Name), and only on the area plans that draw it (`areas::drawn_in`): `tag` with `level` naming the plan. A tag stands in for the
area's own label, which then says only what is wrong (NOT ENCLOSED, REDUNDANT). An area line takes none. Areas take no project
parameters yet.

## In the window

The tools are `crates/ui-egui/src/areas.rs`, on Architecture > Room & Area; the tests are `tests/areas.rs` (with
`BIMCRAFT_AREAS_UI_DUMP=<folder>`, pictures of every look; `BIMCRAFT_AREAS_UI_FEET=1` takes them in feet).

- In a window too narrow for the tab, the three area tools go to Room & Area's list before any other tool leaves the ribbon
  (`ribbon::yielding_past`). On an area plan it is the other way round: Area Line and Area come first and stay, and Area Plan
  and the rooms' tools go to the list.
- **View > Schedules** offers the Area Summary of the set on screen (the project's usual one, off an area plan) until the
  project has it; after that it is among the schedules listed there (`area_summary_to_make`).
- **Area Plan** asks for a level and an area set. It opens the plan they have, else makes one, with lines round the exterior
  walls unless that is unticked: one step to undo. Area plans stand in the Project Browser under their area set.
- **Area Line** and **Area** work on an area plan. Pressed in any other view they open the Area Plan box first and go on from there.
- **Area Line** is the Detail Line tool with `Drawing::area` on, so every shape of the Draw panel draws area
  lines; `BimApp::line_in` says which command a line goes to. **Pick Walls** (`Tool::AreaWalls`) lights a blue strip where
  the line will go: on the Options Bar's face, which starts as the set's, and its Offset out from it. Space turns it to the
  wall's other side; Tab takes the run of walls joined end to end. **All Exterior Walls** lays or refreshes the outline.
- **Area** takes a name on the Options Bar, typed or one used before, which brings its type. Under the pointer the loop is
  filled in the type's colour with its square footage beside the pointer, before the click.
- **Area Types** (the Options Bar's button, or Edit Type on an area) lists a set's types with their colours and total groups;
  OK is one step to undo.
- **Keys**: the Area Plan, Area Types and which-area-stays boxes have the keys while they are up (`AreaTools::asking` in
  `BimApp::keys_taken`): Enter is OK, Esc closes, a letter starts no tool behind them. The Area tool's Name box has the caret
  when the tool starts and after each click, placed or refused, with the last name selected.
- **Picking** on an area plan takes a line before the area round it and both before the wall under them (Tab reaches the
  wall). Space there turns area lines only: an area plan never changes the building.
  A selected area line has a glow round it, on screen only: on a wall's face its own stroke is lost.
- **Editing**: Trim, Split, Offset, Fillet Arc and the grips take area lines as they take detail lines (`draw::drafted`). Space on a
  selected line of a wall turns it to the wall's other side. Dragging an area moves its label and leaves the area in its loop.
  To count another loop instead, delete the area and place it there.
- **What is wrong is marked** (`area_marks`): a dashed red line where the loop round an open area is broken, always; and, with an
  area tool in hand, a faint red fill over each loop inside the building with no area in it.
- **Walls that moved** from under their lines: the command that did it says so on the status line (`areas::left_behind`
  reads the reply's warning); the area plan draws those lines dashed in red and holds a note with how many areas show the
  number from before, with no tool in hand (`area_plan_note`); a schedule of areas has the same note above its rows.
  **Update Area Lines** there takes each such line from its wall again (`update_area_lines`), one step to undo.
- **Deleting a line between two areas** asks which one stays (`ask_which_area`); the other goes with the line, one step to undo.

What the pointer asks each frame (`areas::Look` and `areas::WallLines`) is made once for the model as it is.

## Not yet

A schedule saved as CSV or a workbook writes m², as every schedule does.
The summary's rows go by type, then name, not level by level from the bottom.

Still to come: lines along floors' edges, colour legends, and IFC.
