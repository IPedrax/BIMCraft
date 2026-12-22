# Area plans

A building's square footage: what it covers to the outside of its studs, level by level, on plans of its own, with a
table that adds it up. The code is `areas.rs` (the elements, their loops, rounding, lines from walls) and
`commands/areas.rs`; the tests are `crates/core/tests/area_plans.rs`.

## What there is

- An **area set** (`area_set`, `Model::area_sets`) is one way to measure the building, with area lines, areas, types and
  plans of its own. A project starts with **Gross Building** and **Rentable**. A set says which face of a wall its lines
  take (the outside of the studs unless changed), and one set at most is marked as the one sheets read (`sheet`), which
  every command works in unless told another.
- An **area line** (`area_line`, `Element::AreaLine`) bounds the areas of its set on its level and nothing else: no wall,
  room or floor reads it. It is any shape a detail line is. One taken from a wall keeps the wall's GUID, the face and the
  offset (`Picked`). It doesn't follow its wall yet: `on_wall` says whether it is still on that face, and a new area, area
  plan or Area Summary warns of the lines that aren't. Taking the walls again brings them back (below). Moved or redrawn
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
is the refresh. An inside wall's line that met one that moved goes after it as far as its wall does (`left_short`), and the reply
warns where it can't reach. A line that goes on along its wall past the outline, between a house and its garage, keeps its length.

The studs are the type's `structure` layer: a type whose sheathing is marked as structure is measured to its sheathing.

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

## Not yet

A tag is refused on an area until it has its own. A schedule saved as CSV or a workbook writes m², as every schedule does.
The summary's rows go by type, then name, not level by level from the bottom.

Still to come: drawing tools, title block labels that read an area or a group's total, a styled area tag, lines that follow their walls,
lines along floors' edges, colour legends, and IFC.
