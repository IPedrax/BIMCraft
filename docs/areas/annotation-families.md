# Annotation families

A family of category `annotation` is two-dimensional: lines, arcs, dots, fills, text and labels in its
own millimetres. In a project it is placed as an `Annotation` element on a sheet or on a flat view: a
level plan, a ceiling plan, a section or an elevation. It is absent from {3D}, IFC and GLB, and
schedules do not see it. One with `scale_with_view` off, drawn at the model's size, is a
[detail item](detail-items.md), which the Detail Component tool places.

## `scale_with_view`

The `scale_with_view` flag is a family field, on by default. It sets what a family unit means:

| `scale_with_view` | Family unit | A 1×1 square in a 1:100 plan | On 1:100 paper | On a sheet |
|---|---|---|---|---|
| `true` | 1 mm on paper | 100×100 mm in the model | 1×1 mm | 1×1 mm |
| `false` | 1 mm in the model | 1×1 mm in the model | 0.01×0.01 mm | 1×1 mm |

A sheet has no model scale, so both settings give one family unit = one paper millimetre. Changing a
view's scale redraws its instances: with `true` their paper size stays the same, with `false` their
model size does.

## Commands

```text
family {"name":"Table","category":"annotation",
        "parameters":[{"name":"Width","kind":"length","value":120},
                      {"name":"Height","kind":"length","value":48},
                      {"name":"C1","kind":"text","instance":true,"value":""}],
        "types":{"Standard":{}},
        "symbols":[{"fill":{"sketch":[{"start":[0,0],"end":["Width",0]},{"start":["Width",0],"end":["Width","Height"]},
                                         {"start":["Width","Height"],"end":[0,"Height"]},{"start":[0,"Height"],"end":[0,0]}],
                               "type":"Masking"}},
                   {"line":[[0,0],[0,"Height"]]},
                   {"text":{"at":[2,"Height / 2"],"height":2.5,"value":"{C1}"}}]}

annotation {"family":"Table","type":"Standard","sheet":"A101","at":[20,220],
            "params":{"C1":"1  Screw 8×220"}}

annotation {"family":"Table","type":"Standard","view":"Level 1","at":[0,0]}
```

`annotation` takes exactly one of `sheet` and `view`. `at` is in the view's own terms: paper
millimetres on a sheet, plan millimetres in a plan, along the line and up in a section or an
elevation. `modify` changes `at`, `angle`, `mirrored`, `type` and `params`; `move`, `rotate`,
`mirror`, `delete` and copy/paste work as they do for `text` in the same view.

## Symbols

- `line`, `arc`, `curve` (an ellipse or a spline, [its fields](families.md#ellipses-and-splines)) — the project's line
  style in `style` (`Thin Lines` by default); a circle is an `arc` from 0 to 360°.
- `fill` — its `sketch`, the lines round it as a drafting filled region's (a loop inside a loop is a hole; lines, arcs by
  `turn`, circles), solved by the project's `sketch::solve`; the project's fill type in `type`
  (`Masking`, `Solid Black`, a hatch). A mask hides the model under it, not other annotations.
- `text` — a `{Parameter}` label; `text_type` is one of the family's text types (below), `align` (`left`, `center`,
  `right`) and `valign` (`top`, `middle`, `bottom`) where its point is in its box and its lettering, `wrap` its box's
  width (where its text wraps), `box_height` its box's height and `angle` its Rotation, degrees counter-clockwise, each a
  number or a formula in family units. Its box stands on its point as `align` and `valign` say (its left side, middle or
  right side on it; its top, middle or bottom: `annotation::text_box`); without `wrap` it is as wide as its lettering, and
  without `box_height` as tall. Nothing is drawn of the box; it is what the Family Editor resizes, snaps to and aligns.
  Without `text_type` the family's stroke lettering is used at `height`, as before.
  A label lists its `parts`, as Revit's Edit Label does: each `{parameter, prefix?, suffix?, sample?, break?}`, the
  parameter one of the family's (up to 32 parts; words on one line, without braces). Parts on a line are joined by
  nothing but their own words (a space between two is one a suffix or a prefix says), and `break` starts the next one on a
  line of its own; a part whose parameter says nothing is left out, its
  prefix and suffix too. The Family Editor draws, as Revit's, each part's `sample`, else its parameter's name, and a label
  of no part `<Label>`, so it is seen and picked (`Family::samples`, never kept in a file). The
  `family` command gives a label with parts its `value` as their `{Parameter}` text (`Family::settle_labels`), which a
  build from before parts letters the same, so a file with parts needed no new `format`. A build before this one put a
  space between two parts on a line, and wrote `value` so: a label whose `value` says that (`Label::settle`) has the space
  put at the end of the first one's suffix when it is read, in a project and in a `.bimf` alike, so it letters as it did. A parameter's rename follows into
  its parts.
- `dot` — a filled dot.

## Text types

An annotation family holds text types of its own (`text_types`, `{name: {font, size, bold, italic, underline, width_factor,
letter_spacing, color, border, border_offset, border_pen}}`, the fields of the project's `text_type`), as Revit's annotation families hold
theirs. A text's `text_type` names one; a name the family hasn't is the project's (`Family::text_type`), so a family made
before families had text types still letters as it did. The type is what the project's text type is to a note: the font,
the size (capitals' height, which is the text's height), bold, italic, underline, width factor, letter spacing, colour and the border round
it. The text keeps what a note keeps: where it stands, what it says, its alignment, wrap and Rotation, and Visible. The
family's types stay the family's when it is loaded, so a family letters the same in any project; the project's text
types are never changed by it. `Family::check` refuses more than 64, a name blank, on more than one line or with spaces
round it, and a type a note couldn't be lettered in, whatever the family's category. The `family` command's `text_types`
replaces the whole map. A label that falls back to the project's type by name follows a `text_type` rename of that type, and
deleting a project type that such a label uses is refused with the family and symbol named; a family's own type of that name
does not follow the project's rename.

A family file that holds text types opens in a build from before them with the field left out and a warning naming it, and
its texts are lettered in the project's text types of the same names, or in the family's stroke lettering at their height,
which the Family Editor keeps the same as the type's size.

## Family editor

`File > New > Family > Generic Annotation` opens a paper plan: an annotation family has no {3D},
ceiling or elevation tabs. The plan's frame is `Width × Height` (100 × 50 mm by default), so a line
across the canvas stays a line in paper millimetres, not in model metres. **Scale with View** is in
Family Category and Parameters. Forms, connectors and adaptive tools are unavailable for an
annotation family: it is two-dimensional.

The category is called **Generic Annotation** everywhere: New Family, the Project Browser and the
family document's title.

On the Create tab (a 2D family has no Annotate tab), its Detail panel:

- **Line** — the project's Detail Line (`editor/line_tool.rs`): its contextual tab "Modify | Place Lines" has Line Style
  (the family's own and the project's) and the Draw panel's shapes (Line, Rectangle, Inscribed and Circumscribed Polygon,
  Circle, Ellipse, Partial Ellipse, Start-End-Radius, Center-ends and Tangent End Arc, Spline, Spline Through Points,
  Pick Lines), the Options Bar Chain, Sides, Radius and Offset.
  Each shape is made the moment it has its points: a straight run is a line symbol, an arc or a circle an arc symbol (a
  circle all the way round), an ellipse or a spline a [curve](families.md#ellipses-and-splines). A spline takes points
  until Enter, a double-click or a click on its first point, which closes it; Escape lets it go. Chained, the next starts where the last ended; Enter, a double-click or Escape ends a chain,
  and Escape again puts the tool down. Pick Lines copies the reference plane, reference line or line clicked. An arc's
  start, middle and end are grips: drag one and the arc is rebuilt through the other two. A curve has its handles, and
  **Edit Lines**, with lines, arcs or curves selected, sketches them again together.
- **Text** — a click places a text in the text type new texts take and opens it for writing where it stands, as a
  project's note is: typing writes, Shift+Enter breaks the line, Enter, Esc or a click outside finishes, and a new text
  left empty goes. A double click on a text opens it again, its whole text selected; one written over and left empty says
  what it said. The view letters it in its type as it is typed, and the whole writing is one step of the family's Undo. A
  label and a text in the family's own lettering are edited in Properties. Its Align, Vertical Align and Rotation are in
  Properties, a label's too; changing Align or Vertical Align keeps a box of a size given where it is, its point moving to
  where they stand it.
- **A text's box** (`editor/text_box.rs`): a selected text or label shows its box dashed, its four corners and four sides
  grips. A corner drags the two sides it joins and a side itself, along the box's own ways however it is turned, the other
  sides staying, its point taken along; its width is where its text wraps, so Properties has no Wrap Width. A grip snaps
  as a line's end does, and other symbols' points snap to the box's sides and corners (`Family::snap_shapes`). A box of
  no size given takes its lettering's when a grip or Align first takes it, a width a little over it, which wraps nothing.
  **Align** stretches a side onto a line: pick the line, then the side; the other sides stay, and a line not parallel to
  it is refused. Move, Copy, Rotate and a drag of the text take its box with it. `render::annotation_label_box` gives the
  box (`render::annotation_label_corners` the lettering's frame, which it is without a size).
- A selected text is lit as a project's selected element is: its own lettering drawn again in the selection's colour
  (`render::annotation_symbols`). It is picked and window-selected by its box, and by its lettering where that runs past
  it, turned with it, wherever its alignment puts it.
- **Label** — a click places a label in the text type new texts take and opens **Edit Label** on it
  (`editor/edit_label.rs`), as Revit's does: parameters on the left (Category Parameters, each with its kind), the
  label's parts on the right (Label Parameters: Parameter Name, Prefix, Sample Value, Suffix, Break; the Sample Value
  field greys its parameter's name, what is shown until it has one), Add (→) and Remove (←) between them, a double click
  on a parameter adding it, and Move Up and Move Down under the parts. The left lists, by its drop-down, the family's
  parameters, the open project's shared ones (Project Parameters: a dictionary's brought in, as one made in Project
  Parameters alone has no GUID a family can share, and is left out), a dictionary the project has loaded, or a Dictionary File (a `.bimparams`, table or shared parameters file, its path typed or browsed for). One
  taken from the project or a dictionary comes into the family as a shared parameter of the same GUID, so a project fills
  it in; added again, it is the one the family has, and one named as a parameter of the family's own is refused.
  **New Parameter…**, offered while the family's parameters are listed, makes one of the family's (a name, its kind, Type or Instance) and picks it. OK with no part is
  refused, saying so; Cancel takes a new label away. A double click on a label, and **Edit…** in its Properties (where a
  text has its Text field), open it again; the whole visit is one step of the family's Undo. An older family's
  `{Parameter}` text opens as the parts that say the same (`Label::parts_of`), and one parts can't say stays a text.
- A selected text's or label's Properties start, as a note's in a project, with its **Type Selector** (the family's text
  types; the one picked is what the next text takes) and **Edit Type**, which opens Text Type Properties on the family's
  own type: the project's dialog, its Duplicate, Rename, OK and Apply changing the family's draft, not the project, and the
  whole visit one step of the family's Undo. A text in one of the family's types has no Height of its own. Opened, a family
  takes in as its own the project's text types its texts name, and a family with none the project's default text type, so
  a new Generic Annotation family starts with the type the project's notes are written in.
- **Dot** — a click places a dot; it is drawn as a disc (1 mm radius by default).
- **Filled Region** — the project's sketched region: sketch mode on the plan (`region_sketch`), its outline and holes drawn
  with the Draw panel's shapes and Finish making them one region, of the Fill Type its Properties pick while it is sketched.
  A selected region's Edit Boundary sketches its lines again, arcs and circles as drawn; a region moves whole, as a drafting
  region does, and has no grips.
- **Masking Region** — the same with the `Masking` type: it hides the model under it.
- A filled region's boundary is invisible in a project by default (as in Revit); the family editor shows it as
  a dashed hint, which never reaches the family, a sheet or the project. A Line Style picked in its Properties draws the
  boundary in that style, as a drafting region's.

Drawing uses the same snaps as the project: endpoints, midpoints and intersections of symbol and form
lines, reference planes and lines, guides from the previous point, Shift and the snap marker. The
family editor has its own **Manage > Snaps**: object snaps, angles, alignment guides, tolerance and
snapping are configured for this family and are not overridden by the project's settings after the
first change.

**Guides from grids** is about structural grids only, not a coordinate grid. The snap engine
otherwise rounds a free point to 10 mm, which is far too coarse in a family, so its Snaps has a
separate **Snap to coordinates** with a **Step** in millimetres. The step is **1 mm** by default and
the switch is off: with nothing to snap to, a point follows the cursor exactly. Turn it on to round
free points to the chosen step. The same holds on an angle guide (the dashed line along 0°, 45° and the
rest from the last point), which the engine rounds to the nearest 10 mm along it: a family's point
there is as far along as the cursor, or the step's multiple with the switch on; and in a sketch
(Filled Region, Masking Region, a form's), whose free points had kept the engine's 10 mm
(`views::family_found`, which every snap in the family's plan and sketches goes through). Each lands
on a micron, so a pixel's floating noise is no length.

What a point snaps to among the symbols is one list for every tool in the plan (`views::snap_targets`, from the core's
`Family::snap_shapes`): a line by its ends, middles and along it; an arc as an arc, by its ends, middle, centre and
quadrants (not the chords it is drawn with); a dot as its circle; a region by its sketch's lines; a text's or a label's point
(the Snaps dialog's annotation switch); an array's items, and nested instances. The Line tool, Move, Copy, Rotate, Mirror,
Scale, Array and Measure take it, and mark what the point would land on, named, as the project's snaps do; a line's or a
region's grip snaps to it while it is dragged (to everything but its own symbol), and a sketch on Ref. Level (Filled and
Masking Region) has it too (`Targets::curves`, `anchors`). A press on a symbol lying on a datum takes the symbol, selected
or not, so a symbol drawn round the origin drags (its whole group with it, moving as it goes) instead of the datum, which
never moves. Align takes a symbol's straight line (a line's or a region's edge): as the reference where nothing else is
under the pointer, and as what moves, its whole symbol (its whole group) sliding square onto the reference, which it must
run along (`align_symbol`). While a line's end is dragged, Shift keeps it level or upright from its other end (a
region's corner, from the corner before it).

The project's rest marks are there too (`editor/rest_marks.rs`): with the Line tool, a Modify tool or Measure in hand,
the pointer resting on a point it snaps to (an end, a middle, a centre, a crossing, a text's point) fills a small ring,
and once it closes the point is marked (a rest on it again takes the mark off; three at most). A marked point, and the
points the tool has picked so far, lend guides level and upright through them, which a free point and a dragged grip
snap along, two of them crossing where they cross (`AlignmentGuideService::from_context`, the project's); the Snaps
dialog's Mark on Hover and Alignment Guides turn them off.

The Modify tab's tools take the symbols in the plan as they take a project's detail lines. Rotate, Mirror and Scale map
each symbol selected (`groups::transformed`: an arc's sweep turned over by a mirror, a text turned with a rotation, an
arc's, a dot's and a text's size scaled; a formula in one becomes its number). Offset picks a symbol's line or arc,
shows where it would go as the pointer moves, and makes it (or, with Copy, a copy) its distance off: a line moved square
to each of its pieces, mitred at its corners, an arc its radius more or less; in a 2D family the distance starts at 2 mm,
its size on paper. Trim/Extend Single and Multiple take a boundary (a symbol's straight line, a reference line, a plane's
trace or a form's edge), then each line to cut back or run on to it, the part clicked kept; Trim/Extend to Corner (TR)
takes two lines to where they cross; Split Element cuts a line in two where it is clicked, the second part in the same
groups (`editor/symbol_edit.rs`). They take straight lines of two points (Offset a
curve too, as a spline beside it); in an elevation they work on a sketch alone.

Symbols in the plan are selected by clicking and moved by dragging. The selected symbol shows its
grips: every point of a line and the start, middle and end of an arc, and an ellipse's or a spline's handles; a region (Filled or Masking) has
none, its lines changing by Edit Boundary. Drag a grip to change only it, or the symbol as a whole to move
all its grips. The selected symbol's Properties are shown in Properties. A label naming a parameter
the family does not have no longer blanks the view: it draws `{Parameter}` as a placeholder, and
Properties shows a red message listing the parameters that exist, under the Text field.

A 2D family has no Annotate tab: Line, Text, Label, Dot, Filled Region and Masking Region are on its
Create tab's Detail panel. Symbols group and array as the project's details do: Create Group (GP) and Array (AR), with Group and Associate an array
whose Number may be a parameter of the family, so a tag's ticks or a north arrow's rays come in as many as its type says
([groups and arrays](families.md)).

**Move, Copy, Rotate, Mirror, Measure and Create Similar** in this branch are PR #598's tools; there
are no copies of them here. Annotation symbols take part in its selection (click, box, highlight),
and Move/Copy carry the sketch of a Filled or Masking Region too. Rotate, Mirror and Scale of symbols
behave as #598 defines them; there are no annotation-specific variants of those tools.

## Used as a section's, an elevation's, a level's or a spot's head

A heading type (`SectionType`, `ElevationType`, `LevelType`, `SpotElevationType`) may name an annotation family in
`heading.family`, with a family type, an offset in paper millimetres and a map of parameter links. The type builds the family's
instance values from the view it belongs to: `Title ← {name}`, `Mark ← {number}`, `Name ← {name}`, `Elevation ← {value}`,
`Value ← {value}`, plus `{type}`, `{scale}` and the whole built-in `heading_text`. The family draws at the section's ends,
the elevation's mark, the level's line end or the spot's point, and the built-in mark is not drawn. The family's **Text
Rotation** list chooses **Upright** (labels stay horizontal, left to right, top to bottom), **Rotate with Family** (labels turn
with the symbol but a half-turn is flipped back so they read) or **Follow Family** (labels turn exactly with it). A missing
family, type or parameter is an error in `Model::check`; the drawing falls back to the built-in head.

The Ukrainian technical standard (ТЗ-054) owns four such families as its data: `UA – Section Head` (`Title`, `Mark`),
`UA – Elevation Head` (`Title`, `Mark`), `UA – Level Head` (`Name`, `Elevation`) and `UA – Spot Head` (`Value`), each with a
text parameter (`instance: true`, `kind: "text"`) and a label that reads it. Its types bind them as `Title ← {name}`,
`Mark ← {number}`, `Name ← {name}`, `Elevation ← {value}` and `Value ← {value}`. Applying the standard creates a family it
does not find; a family of the project's with the same name is never replaced (the built-in head is drawn instead), while a
copy of the standard updates the families it owns. Renaming the standard renames its families and every heading that names one.

## Styles a family carries

A family carries its own line styles, line patterns, fill patterns and filled region types (`line_styles`, `line_patterns`,
`fill_patterns`, `region_types` of the `family` command, each map replaced whole; `family/styles.rs`), as Revit's does:

- **Loaded**, the ones its symbols use come into the project, with the patterns those name. A name the project has
  already keeps the project's, which the family is then drawn in; where the family's own differs, the command's
  `warnings` say so. What nothing of it uses stays in the family.
- **In the Family Editor**, Properties picks a line's, an arc's or a curve's Line Style and a fill's Fill Type in drop-downs of the
  family's own and the project's. Save, Favorites and Load into Project keep a copy of each of the project's it uses
  (`styles::keep_used`), so the family takes them to another project. Its canvas draws it in its own, over the
  project's of the same name (`styles::lay_over`).
- **Manage > Additional Settings** in the Family Editor (`editor/own_styles.rs`) opens the project's Line Styles, Line
  Patterns and Fill Patterns dialogs on what the family carries: its own, with a copy of the project's its symbols are drawn
  in and of the patterns those and its own name (`styles::keep_used`). OK and Apply put the draft in the family, one step of
  its document's history, and never change the project. A style, a filled region type or a fill pattern renamed is renamed
  in the symbols drawn in it; one deleted that the project hasn't either leaves them in the default. What picks lines in a
  project's plan (From Drawn Lines, Custom, Redefine) is off there.
- Each is checked as a project's is, at most 256 of a kind. A style's pattern it doesn't carry is the project's, which
  the project's check reads once it is loaded.

## Title blocks

A title block family (`"category": "title_block"`, Title Blocks in the editor) is drawn as an annotation family is: symbolic
lines, text, labels and filled regions, 2D, its millimetres the paper's, its 0,0 the paper's bottom left corner. It is never
placed as an annotation symbol (`is_annotation` is false for it; `is_paper` is true for both). Nothing else about it is
special: it is a family with types, as Revit's.

- **Each type is a paper**: its `Sheet Width` by its `Sheet Height`, two length type parameters every title block has,
  edited in Family Types as any family's. Another size is another type (New Type, then its width and height). A side under
  100 mm or past the longest a sheet takes is refused, in Family Types as by the `family` command. Formulas and labels read
  them, so a border drawn at `Sheet Width - 10` follows every type.
- **Options** (`options` of the `family` command, Family Category and Parameters in the editor): `drawing_area`, two corners
  (numbers or formulas) inside every type's paper, where a sheet's views go; `folding_marks`, on unless it says `false`.
  A family of another category is refused either.
- **The starter** (`title_block::starter`, what New Family > Title Blocks opens): one type of the open project's standard's
  default paper; reference planes Sheet Right and Sheet Top on the paper's right and top edges, each held by a dimension
  labelled Sheet Width or Sheet Height from the centre datums (which are its left and bottom edges), so all four edges can be
  dimensioned to and snapped to; no lines: an empty sheet, its drawing area 10 mm in from each edge
  (`title_block::DRAWING_MARGIN`).
- **The canvas** is the paper: no elevations, the view fitted to it, its edge outlined and the drawing area dashed, neither
  printed, both drawn whatever tool is on and snapped to (`Family::outlines`); the family's dimensions stay drawn while a
  symbol is drawn; the reference planes' names stay one size on screen at any zoom, for every paper family.
- A preview (`render {family}`) draws the type on a sheet of its own paper.
- **On a sheet** it is placed at the paper's origin, one to a sheet, and the sheet's paper is its type's; its labels read the
  sheet (its built-in parameters: Sheet Number, Sheet Name, Scale, Created By, Approved By, Revision, Date, Scale Override,
  Sheet Index, Sheet Count), the project's information and the project parameters for Sheets, the project and Title Blocks
  ([views and graphics](views-and-graphics.md#title-blocks)). Edit Label lists them under Project Parameters, the sheet's or
  the project information's as its two radio buttons pick: the built-in ones, then the project's shared ones of that
  category (one not shared isn't listed); a project parameter picked comes into the family as a shared parameter, and a
  built-in one stays the sheet's or the project's. A sheet type names which title block its sheets have. Saved as a file of another name in the Family Editor (Save As),
  a family takes the file's name, as Revit's, and the file holds it: `Office.bimf` loads as `Office`. A `.bimf` loads and
  opens under its file's name whatever name it holds (one saved as `Family1`, a file renamed since), as an `.rfa` does; a
  `.json` keeps the name it holds.

## Limitations

- The number of rows and cells of a table is fixed by the template; there are no arrays or
  repeaters.
