# Views: scale, detail and style, and visibility and graphics

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

A view's scale, detail level and visual style are in its `Graphics` (`scale`, `detail`, `style`; the `scale`, `detail` and `visual_style`
commands, which the view control bar's menus, Properties' View Scale, Scale Value 1:, Detail Level and Visual Style, and WF, HL and SD run). A
3D view has a detail level too (F8), which only a family's forms' Visibility Settings read; its bar's Detail Level menu and its Properties' row run `detail` on it ([families](families.md), *Visibility Settings*). A
view template controls them as groups of their own (`Group::Scale`, `Detail`, `Style`, in `Graphics::resolved`, `check_followed` and the three
commands, which refuse what a template controls); `render::scale_of`, `detail_of` and `Look::with` read the value in force, never the view's own, and
the bar and Properties show it greyed out, the template named on hover (`controlled_note`). A scale is the n of 1 : n (`graphics::SCALES`);
`render::annotation` turns it and the zoom into `Drawing::k`, the factor annotation is drawn at (`Drawing::px`, `Drawing::grow`: annotation is
laid out one pixel to the pixel and grown about its anchor; it is the pens' factor at any zoom, so annotation keeps its size in the model as
the model does, and a plan drawn near its view takes tags `TAG_REACH` mm of paper past it, for a tag's family may draw a line that long, and leaves out those that draw nothing near it), and 1 on a sheet (`draw_at`, `section_at`), where the viewport's scale already
sets paper size. Every plan, section and elevation has a scale: one with none of its own is at its project units' default,
1 : 100 or 1/8" = 1'-0" (`Units::default_scale`, `Graphics::scale_n`, `graphics::scale_of`), and `scale` refuses null. A viewport
placed with no scale takes the view's, and follows it when the view's scale changes (`sheet::follow_scale`); one placed
at a scale of its own (`place` with `scale`, or `modify`) keeps that one (`Viewport::follow_scale`, written only when off,
FORMAT 18, and Properties' Follow View Scale switches it); `follow_scale: true` gives it its view's scale at once, whatever
`scale` the same `modify` gives. An unscaled 3D view instead takes the finest offered project scale from the
default up at which `sheet::spot` finds it and its title a place in the sheet's room, clear of the views there and the title
block, or in the title block's drawing area (`sheet::default_scale`); if none fits, it takes the coarsest offered scale and may
still extend off the sheet, which `place`'s `warning` says. Explicit viewport scales, assigned view/template scales and explicit
positions are preserved. `place` returns the chosen `scale` with its id and position. The units name the scales and list the ones offered (`Units::scale`, `scales`,
`parse_scale`): metric 1 : n; in inches or feet the architect's (12" = 1'-0" to 1/32" = 1'-0") and the engineer's (1" = 10'-0" to
1" = 200'-0"), and 1 : n for any other. The Scale menu, Properties, templates and sheets' titles name them so, and a scale is typed
as n, 1 : n, or two lengths (`1/4" = 1'-0"`).

A viewport's frame is what its view draws and `ROOM` round it (`sheet::framing`). A cropped section, elevation or detail of
one has its crop's middle for the frame's (`render::section_on_paper`), so its crop is centred where it is placed: names of
levels take room, as much either side, only where the crop shows a level, and grids over and under it only where it shows a
grid. Its paper and its picture cover its crop alone (`sheet::crop_box`), so its frame hides nothing of the view beside it; a
cropped drafting view's paper does too. The papers of all the views lie under all their drawings, so what a view leaves blank
(the `ROOM` round it, a corner nothing is drawn in) hides nothing of its neighbour's lines; a paper is there for a click over the
view to pick it. A schedule or a panel schedule, whose table has no such room, keeps its paper right under it, over the views
drawn before it, and a 3D view's or an uncropped section's picture covers what it covers.
`keep_still` leaves such a viewport where it is when its heads take another room.

With `detail_number`, `place` sets `Viewport::detail_number`, the view's number on that sheet: a positive integer no other
viewport there has, for any view but a schedule or a panel schedule, which have no title. It belongs to the viewport, so it
stays as that is moved, turned or renumbered, and is apart from any code the view has of its own (a drafting view's or a
callout's `number`). The sheet titles the viewport `N name`; a viewport type's title text puts both where it says
(`{Detail Number}`, `{Number}`). A section's head and a callout's mark print a reference such as `3/A301` to the view they open, a
reference callout's to its drafting view, read each time they are drawn. A plan that isn't cropped has room in its frame for a callout that prints
one (`render::callout_extent`); a callout that prints none takes no room, as before. Use `modify {detail_number: N}` on the viewport to
renumber it or `modify {detail_number: null}` to clear its number; in the desktop, Detail Number in its Properties.

The names F2 in the Project Browser changes are the views' own fields: a plan view's, a level's own floor or ceiling plan's
(see below), a section's or an elevation's, a callout's and a 3D view's. `rename` is the one command for them, by `id`, by
`view` (a name, an id, or `{3D}`/`3D`), by `level` with `plan: floor|ceiling` for a level's own plan, and it makes the default
3D view an element the first time it is renamed: `View3D { name: new, ..View3D::default_view() }`, answered with
`created: true` and opened in the 3D tab by the window. `{3D}` and `3D` name the 3D view, so no other view may take them. A
level's own floor and ceiling plans are `PlanView` elements with `primary: true` and `ceiling` saying which, hung from the
level so its annotation shows, with a view range and graphics of their own (copied from the level, and changed like any plan
view's); the first rename makes one (`created: true`), and its name is then the view's,
not the level's. Until then the row falls back to the level's name. A primary plan may share its own level's name; another
level's name is refused. A sheet's name changes with `rename` too; its number does not (it stays Properties' or `modify`'s),
and a name that is another sheet's number is refused so `Model::sheet_numbered` stays unambiguous. Every new name is checked
by `Model::check` (views' names are one each), which the engine runs before the command's step is kept, so a refusal leaves
the project as it was.

A sheet's title block is a family placed on it, whose labels letter its project name, sheet name, scale and sheet number
([title blocks](#title-blocks)). The desktop, rendered sheet images and PDF share this lettering.

Background grids are view-owned graphics (`Graphics::background_grid`), controlled by a view template through the
`background_grid` group. `graphics` and `template` accept a grid patch (spacing in millimetres, divisions, rotation, two
styles and visibility), or null to reset it. `Graphics::resolved` supplies the effective grid, and both the
commands and `check_followed` protect template-controlled values. Instance Properties and the bottom view control bar
open the view's grid editor; View Templates edits the template's grid. The controls are disabled in a follower, with the
template named on hover. Grid snapping is a separate global preference in Manage > Snaps and the bottom grid menu,
and is never controlled by a view template. Details: [background grids](desktop.md#background-grids).

The view control bar's High Contrast Point Clouds (`footer.rs`, wherever the project or a link holds a scan, in a plan, a section, an elevation
and the 3D view) fills the view's `pointcloud` category with one colour, the user's, in one `graphics` command; how it behaves is in
[point clouds](point-clouds.md).

Paper space and model space. A view's geometry is model millimetres; its annotation and its line weights are millimetres of the paper the
view stands for, 1 : n of the model. A sheet is that paper ([`sheet::DENSITY`] px to the mm). On screen, or in an image of a view, `k`
says how big the paper is at the zoom: a paper mm is `DENSITY * k` px. A line's weight is a pen (`pen.rs`): 1 to 16, each a width on
paper at 1 : 100 from 0.10 to 2 mm (our own steps, not Revit's: what's seen, pen 4, 0.18 mm, and what's cut, pen 10, 0.35 mm), and 0, a hairline, which every output draws as thin as it can whatever the scale
and the zoom (a width of 0 in the display list: tiny-skia's hairline, PDF's `0 w`, an SVG pixel with `vector-effect="non-scaling-stroke"`,
a pixel on screen). What a pen draws is the project's line weights (`pen::LineWeights`, `Model::line_weights`, the `line_weights`
command, Manage > Line Weights in the desktop, `lineweights.rs`): the model's pens 1 to 16 at each of a list of scales, a view taking
the column of the scale nearest its own (`LineWeights::at`), and the annotation's at any scale. A project that hasn't set them has
our own start for its units (`default_for`: metric or imperial columns, the model's pens wider at finer scales, by the fourth root,
and at 1 : 100 the pens' own widths, `Pen::mm`). A drawing keeps each line's pen (`Drawing::pens`, `stroke`), an override sets the pen
(`Look::dress`), and the last step of drawing a plan, a section, a sketch or a sheet's own lines sizes each line (`Drawing::weigh`),
as annotation where its owner is a dimension, tag, text, spot elevation, grid, level, room or mark (`annotates`), else as the model;
a drafting view shows no model, so all it draws is annotation;
a view on a sheet takes the line weights at its viewport's scale. A line right along where two pieces of one element meet, a gable roof's ridge, crosses neither piece; `view3d::seam_cuts` gives what both have there, so the roof is cut on its ridge as beside it. Cut outlines are inked over the poché: `cut_edges` keeps of each
outline what isn't against another's on its outer side, so joins stay clean. Where two runs meet (two walls at a corner), `turn_corners` carries each a pixel on round the corner into the other, so the corner is a join inside a line, mitred square, not two ends with a notch between them; an outline nothing lies against is one closed line (`ink_cut`), no corner of it an end. A column the plan cuts is solid poché: a compound wall's layers (their fills and patterns, and the lines between them) are cut back to outside its outline (`outside_columns`, `geom::subtract_convex` and `geom::line_outside_convex`, for outlines are convex), so a wall that runs into or through a column shows nothing of itself inside it. PNG, SVG and PDF join a pen's lines mitred and lettering's round (`Part::mitred`), so a V's point doesn't stick out. A pen is as wide as on the paper however far the view is zoomed (`paper_of`), and a tool's preview draws its pens as the plan it is in does. So are a model line's dashes (a beam's or a pipe's centre line, what's overhead, an override's Dashed and Dotted: `Drawing::dash`, `render::on_paper`; an annotation line's, a grid's, a level's, a section's mark, are as big as its lettering) and a material's cut hatch, its lines 1.2 mm apart on the paper (`GAP`) where its layer is 0.8 mm across it or more (`PATTERN_ROOM`), so the scale, not the zoom, decides whether a layer is hatched; a repeat under two pixels draws solid and a hatch whose lines would run together is filled. The desktop draws a line its pixels at the zoom, at least one (`canvas::on_screen`); Thin Lines draws every line one. A
file from before pens (format 3) held weights in pixels of a sheet's drawing, and opens with each the nearest pen (`pens_from_pixels`).
Which pen each kind of line draws with is named once, in `pen.rs` (`Pen::CUT`, `Pen::PROJECTION`, `Pen::HEAVY` and the rest), never a number at the draw site: a cut is `Pen::CUT` in plan and in section alike. A category's own lines are its Object Styles'
(`styles.rs`, `Model::object_styles`, the `object_styles` command, Manage > Object Styles in the desktop, `objectstyles.rs`): the
draw site marks them `BY_CATEGORY`, and `Drawing::by_category` gives each the cut or the projection pen of its owner's category, by
its `Part`, before `Look::dress` puts a view's overrides over them. Marked: what's cut (`cut_edges`, plan and section), what's
seen (floors, walls and columns below, roofs, ceilings, runs, components, shafts, masses, stairs' and ramps' edges, railings), a
door's or window's family forms and symbols, a door's leaf and swing. The rest keep their own pens, as Revit's subcategories
would: a compound element's layer lines, an opening's jambs and glass, a stair's cut line and walk line, a floor's holes. A project
holds only the categories set apart from `styles::default_of` (which draws as before: cut pen 10, seen pen 4). What's next on this
foundation: annotation categories' object styles and subcategories, viewports as windows onto their views, and printing.

**Technical standards.** A project follows a built-in standard (NBR, ISO, ANSI, EU, JIS, UA — DSTU B A.2.4-4:2009 — and VN — TCVN 5671 / 5570, `standards/vn.rs`:
`standards.rs`, `TechnicalStandard`), one of its own (`Model.standards`, a `StandardDefinition`), or none, which means ISO. A
built-in standard is a preset of the code and is read-only in a project: its line weights, object styles, sheet margins,
and the level heads, spot elevations, section and elevation types and text types it owns (`level_types`,
`spot_elevation_types`, `headings.rs`, `text_types`) can only be changed in a copy of the project's. The Ukrainian preset
(`standards/ua.rs`) sets A0–A4 with a 20 mm binding margin, 5 mm elsewhere and room for a 185 × 55 mm title block, the 0.18–1.40 mm line
series, its object styles and BIMCraft Lettering text types, `UA – Standard`, `UA – Section` (Arabic `1—1`), `UA – Elevation`
(Cyrillic `А—А`, skipping З Й О Ч Ь Ы Ъ), `UA – Level Head` (metres, three places, `±0.000`) and `UA – Spot Elevation` (a
rectangle frame), with the four `UA – … Head` annotation families and their `Title ← {name}`, `Mark ← {number}`,
`Name ← {name}`, `Elevation ← {value}` and `Value ← {value}` bindings. It owns no title block: a
ДСТУ form 3 inscription is a title block family to load. Its numbers are a
starting point checked against the standard where cited, not a certification. `custom_standard` makes that copy (`like` a built-in or another copy of the project's), and Duplicate starts
it from what the project draws now (`from_project`), so switching to it changes no drawing. Its own copy is edited whole: name, region,
references, description, projection, default units, sheet margins, pens, object styles, dimension style, and its own level heads and
spot elevations; the generic commands (`line_weights`, `object_styles`, `level_type`, `spot_elevation_type`) write to both the project
and the active copy. Applying a standard (`standard {set}`) copies its values into the project by `adapt_line_weights`,
`adapt_object_styles`, `adapt_units` and `adapt_annotation_types` (the last on by default, and in `adapt_all`). In the desktop,
`adapt_annotation_types` and `adopt_dimension_types` are one switch, Adopt Dimensions & Annotations. `adopt_dimension_types`
is a setting kept with the project: on, the standard's dimension type (`NBR – Standard`, `ISO – Standard`, …; every setting a
project dimension type has, and its own name) is put in the project, every dimension already drawn takes it, a new dimension takes
it by default, the adopted level head, spot elevation, section and elevation types (`NBR – Level Head`, `NBR – Spot Elevation`, …;
`UA – Section`, `UA – Elevation`) go in and every level, spot elevation, section and elevation takes them, and any other dimension,
level, spot, section or elevation type is refused with a message saying to change the standard or
turn adoption off; off, the types are the project's again. A standard of the project's is named after itself as it is made, so its
types never write over another standard's, and its text types are `<name> – Text 2.5` and so on. Sheet margins are read from the active definition at drawing time
(`Model::standard_margins`), so a copy's own margins are its
sheets'. A project's values that differ from its standard are shown (`Model::standard_differs`) and are never repaired on opening.
Projection, and the parts of dimension style a project type has no field for (text in a line break), remain descriptive in this
version; the terminator, witness gap and overshoot and text height make the type. A standard of the project's is a library entry
(`Kind::Standard`), so it travels with the project and a template and is named by GUID in a file; the old `"standard": "nbr"` reads
as the built-in one, and FORMAT does not change. A standard of the project's may be written as a `.bimstd` file (`custom_standard_export`)
and read back with `custom_standard_import`, which adds it as a standard of the project's (or replaces one of the same name) and may
make it the project's at once (`set`). The file is that standard's JSON, not the project's.

Doors > Opening and Windows > Opening (`dooropening`, `windowopening`, rows of `graphics::SUBCATEGORIES`) are what Revit draws a
door's swing and a window's opening lines in: a family symbol names its subcategory (`subcategory: "Opening"`, the English name,
checked against its category's by `Family::check`), and a door of the project's own type draws its swing there too. The starter
doors' and windows' symbols all name it. `Family::marks_tagged` and `Model::opening_marks` give each mark its subcategory's key,
and the plan leaves out a mark whose subcategory the view hides (`Graphics::hides`, so the category hidden hides it too). A
`Drawing` keeps the subcategory each primitive is drawn in (`subs`, beside `owners`): `by_category` gives it the subcategory's
object style, and `Look::dress` the view's row for it (`Look::sub_paint`: the row laid over the category's, under the filters and
the element's own override). Object Styles has a row for each (`styles::model_sub`, `model_subs`; the desktop's dialog lists it as
Doors > Opening), drawing in its category's pens until given its own (`styles::inherited`). Rooms' subcategories have no Object
Styles row. Revit's Plan Swing and Elevation Swing aren't rows: BIMCraft has no elevation symbols, and the swing is Opening. A view,
template or Object Styles naming either key is part of what FORMAT 18 says an older build would refuse.
Columns > Column Finish, Structural Columns > Column Finish and Beams > Beam Finish (`columnfinish`, `structuralcolumnfinish`,
`beamfinish`; `graphics::member_finish_key`) are the finish round a [member's core](structure-and-mep.md#columns-and-beams-types-three-kinds-and-segments):
hidden, a plan draws the core alone and a 3D view leaves its solids out.
A family's own subcategories ([families](families.md#plan-symbols), `crate::subcategory`) are a project's from when the family
is loaded (`Model::subcategories`), each by its key, `category:name` in lower case (`lighting:lens`): a row under its category in
Visibility/Graphics and in Object Styles (Lighting Fixtures > Lens), drawing in its category's style until given its own
(`styles::inherited` reads the category off the key, `subcategory::parent`). `Graphics::hides` and `hidden_by` read its category
the same way (`graphics::parent_of`), `Graphics::check` and the `graphics` command take a key the project has (any case), and
`Look` lays its row over its category's as a built-in one's, under the filters and the element's own override; a view template
that controls categories carries it. A component's marks carry their subcategory as an opening's do (`Model::component_marks`,
`render::tagged_marks`), so a plan leaves out one the view hides. A family's form drawn in a subcategory, a built-in one or the
family's own, carries it too (`family::Piece::sub`): a plan draws its outline in it and leaves it out where the view hides it, a
section outlines its cut in it, and its 3D solid is tagged for it (`Solid::part`: a tag from `subcategory::FIRST_TAG`, 16,
up, one per key for the program's life by `subcategory::tag`, at most 240; past them a form draws with its component, whatever
the view says of its subcategory), so `Look::shows_part` leaves it out of the 3D view and of sections' and elevations' pictures where the
view hides it (`Look::subs_hidden`), and its edges take the view's row of it for their colour (`Look::sub_edge`). Its key is kept for the drawing as a built-in one is, once per
key for the program's life (`subcategory::intern`): only when a drawing tags a line with it or a view has a row of it, never by a
dialog, which holds keys as strings. An object style holds a `color` and a `pattern` as well as its pens, for any row: the
pattern is one of the project's line patterns by name (`Model::line_patterns`, as a line style's is; none, Solid). The model
check refuses one the project hasn't got, a file naming one opens with it drawn solid and a warning
(`Model::repair_line_patterns`), deleting a pattern a style uses is refused, a rename follows into the styles
(`Model::lib_refs_mut`), and the Asset Manager lists a style among a pattern's users. `Drawing::by_category` draws a line marked
`BY_CATEGORY` in the style's colour and one marked `BY_CATEGORY_OWN_COLOUR` (a symbol given a colour, a faint line under the cut,
a mass's outline) in its own: the mark is carried on the line's pen, so a colour is never told apart from the ink by its value.
Either takes the pattern where the line is solid and isn't lettering, as a line style's is drawn: dashes where the pattern is
only dashes, spaces and dots (`LinePattern::dash`), else its waves, offsets or text piece by piece (`LinePattern::geometry`), the
pieces' lines keeping the line's part and their dots and lettering `Part::LinePattern`; plans, SVG, PDF and DXF take them from the
drawing. The `object_styles` command lists a family's rows after the rest, with their `name`, and gives `color` and `pattern`
(null for ink and solid; `pattern` a name, Solid in any case for none); the desktop's dialog has Colour and Line Pattern columns,
the pattern picked among Solid and the project's patterns. `reset` gives a family's subcategory its category's style too. All of it is in format 21, unreleased: a build that reads up to 20 refuses the project.
Walls > Framing (`framing`) is a framed wall's members ([wood framing](structure-and-mep.md#wood-framing)): shown, the 3D view
and sections draw the members and not the structure layer they stand in, and a plan at medium or fine detail clears that layer's
band and fills and outlines the members its cut plane crosses (coarse draws the wall as before); hidden, the layer comes back.
Walls > Structure, Substrate, Thermal, Membrane and Finish (`wallstructure`, `wallsubstrate`, `wallthermal`, `wallmembrane`,
`wallfinish`; `graphics::WALL_LAYERS`) are a compound wall's layers of each function: hidden, a view draws the wall as its other
layers, so a framing plan can show a wall's members without its finishes. The 3D view and a section's projection leave out each
layer's solid, which carries its function in its visibility bits (`family::visibility::with_layer`, set in `view3d::layered_with`;
`Look::forms_show` asks); a section cuts such a wall from its layers' solids, and a plan outlines it by its shown layers' bands,
with no line between a layer shown and one hidden. A framed wall's members are Walls > Framing's whatever its structure layer is.
Floors > Framing (`floorframing`) is a framed floor's joists, rims, trimmers, headers and blocking in the 3D view and sections, in
place of its structure layer (hidden, the layer comes back whole); Floors > Framing Lines (`floorframingline`), off unless a view
shows it, draws their outlines dashed in a plan, as hidden lines under the floor's top: the framing plan. It is a subcategory of
its own because the joists drawn on every plan would hatch the floor, and one key can't be on in 3D and off in plans.
Roofs > Framing (`roofframing`) and Roofs > Framing Lines (`roofframingline`, off unless a view shows it) are the same for a
framed roof's rafters, ridge boards, eave boards, trimmers, headers and blocking ([roofs](structure-and-mep.md#roofs)): in place
of its structure layer in 3D and sections, and dashed in a plan of the roof's level, the roof framing plan.
Each Framing Lines has a row for each kind of member under it, as a framing plan's general note tells them apart ("joists
dashed, u.n.o."): Joists or Rafters (hip rafters too), Beams and Headers (headers, trimmers, rims, eave and ridge boards) and
Blocking (`floorjoistline`, `floorbeamline`, `floorblockingline`; `roofrafterline`, `roofbeamline`, `roofblockingline`;
`graphics::framing_line_of`). A kind is hidden with its Framing Lines and drawn as that row says (its weight, pattern, colour)
unless its own row says otherwise (`graphics::framing_line_group`).

A sheet has no size or orientation of its own: its paper is its title block type's Sheet Width by Sheet Height
(`Model::sheet_paper`, [title blocks](#title-blocks)), each side from 100 to 1219.2 mm (`MIN_PAPER`, `MAX_PAPER`, which the
title block family's check holds its types to). A sheet with no title block is on the standard's default paper, landscape
(`Model::untitled_paper`). `sheet` and `modify` refuse `size` and `orientation` and say to give the sheet a type whose title
block is of that paper. The named papers (`model::paper`: ISO A0–A4 and B1–B4, ARCH A–E and E1–E3, ANSI A–E and Super B,
with their aliases) are still what the standards' margins and the export's pages are named by. The maximum is the ARCH E
long side, 48 in: at the sheet drawing's 5 px/mm, a page is at most 6096 × 6096 px, below the render command's ordinary 8192
px side limit.

What is drawn of a view stays where it is on the paper while the view changes. A viewport stands by the middle of its frame
(`at`), so a frame growing at one side, by a wall drawn past an uncropped plan's edge or a crop dragged, would slide the whole
drawing: after each command the engine moves the viewport by as much the other way (`sheet::keep_still`), in the same Undo.
It measures only a model that has passed its check. In Co-Work such a move is nobody's edit (`cowork::worked_on`), and a
person's own Undo leaves it out when others edited since.
The title hangs from the frame's bottom left corner still, so it makes way for what is drawn there. A viewport the command
itself placed, moved or changed (its scale, its angle) is left where that put it. Asking a view what it shows
takes the whole model, so the box each placed view is framed by is kept with the model (`Derived::view_box`) and carried on to the
changed one (`sheet/kept.rs`): a cropped view's unless the view itself changed, an uncropped one's while everything the command
changed, before and after, stays inside the box and still reaches each edge it reached. Only the other views are asked again, so an
edit inside a building costs what it costs with no sheets. What an element reaches is its solids' box and what plans alone draw of
it (`kept::reach`); a kind it doesn't know has the uncropped views asked. `kept::views_asked` counts them for the tests, and in the
crate's own tests every box carried on is held to one asked afresh. A schedule keeps its top left corner instead (`sheet::regrown`), as
it is read: typing a longer word or adding a row makes it grow to the right and down.

A viewport may be turned on its sheet: `Viewport.angle` is degrees counter-clockwise about its middle (`at`), kept in
`[0, 360)` and written only when it isn't 0 (FORMAT 21). Its frame, its paper and its contents turn together; its title
(the view's name, rule and scale) stays horizontal under the turned frame's bounds. `place` takes `angle`, `modify` sets
it, and `rotate` turns it about its middle (`about` may be left out for one viewport); a viewport is never copied or
mirrored, and it turns apart from model elements. `footprint`, `spot` and `off_paper` use the turned bounds, so a view's
free place and its paper test account for the turn and the title. A section's or a 3D view's picture carries
`Prim::Image.angle` and painters turn it at paint time, without resampling; `sheet::corners` gives the four corners in
paper mm to a front end's preview.

A section's picture on a sheet has five pixels to the millimetre, and one picture has at most `view3d::MAX_SIDE` pixels
a side, 819 mm of paper. `section_picture_in` draws a longer one in parts and joins them, each drawn a few pixels past its
seam so that an edge on the seam is whole; `MAX_PARTED`, the most
pixels so joined, is more than the largest custom sheet has.

In the window a section, an elevation and a 3D view are a picture under lines, grips and picks. Where the drawing area is wider or
taller than `MAX_SIDE` pixels (a wide window on a sharp screen), a section or an elevation keeps the screen's own pixels and is drawn in
tiles that overlap by the same few pixels (`render::tiled_section`), up to `MAX_PARTED` in all, past which the whole is scaled down
evenly (`section_worker::section_pixels`). A 3D view stays one picture, with fewer pixels a point, both ways alike
(`section_worker::density`, which its camera follows). Either way what is drawn over the picture stays on it.

On screen a sheet shows no such picture (`sheet::draw_on_screen`, which the desktop's `paper.rs` calls): the edges past the line of a
section, an elevation or a detail of one are lines, in their categories' projection pens, so they are sharp at every zoom. They are
the lines a PDF has with **Vector projected edges** ([export](export.md)); `sheet::draw`, a PNG and a PDF without it keep the picture.
They are traced once for a state of the model, with the sheet's drawing: a zoom, a pan or a hover traces nothing. The picture's
pixels say which edges show (`view3d/projected_edges.rs`) and the surfaces where each lies (`view3d/projected_lines.rs`). What a
pixel of the picture, 0.2 mm on paper, doesn't catch is not drawn. An edge the pixels break over a gap of a pixel is joined, never
past the edge's own end (`joined`); a strip narrower than a pixel may still come out in dashes. A view of
too many edges keeps its picture, which the drawing's notes and, once, the desktop's status bar say; `sheet::Busy` remembers it
by its frame, so one that an edit makes lighter is tried again when its frame changes or its sheet is opened again. A scan's points stay a picture, and so do the blank faces
over a picture placed at the view's back, which they hide.

A 3D view in hidden line or wireframe is lines on screen too (`view3d/view_lines.rs`, `Scene::view_lines`), parallel or through a
camera, in the colours its picture has and its categories' projection pens. Wireframe's are the model's edges projected
(`Scene::edges`), those in a row or one over the other joined. Hidden line's are traced as a section's are, but twice as finely, in
parts where that is more than the largest picture, and an edge the pixels break is joined again; a section box ends the
surfaces where its faces go through them, its caps give their own outlines and patterns, and a silhouette is as wide as the view
says. Levels, scope boxes and components' model lines are cut where something nearer hides them. Shadows and a scan's points are no
lines: they stay a picture under them (`Scene::picture_lined` without its lines). Shaded stays all picture. A sheet's 3D
views share one most of lines (`MOST_LINES`), as they are drawn again at each step of a pan: past it the busiest becomes a picture,
by the same `Busy`. `Busy` also keeps what each 3D view drew, with the project it drew: an edit of nothing but sheets, viewports,
schedules and 2D drafting (`same_in_3d`) draws none of them again. A PDF and a PNG keep the picture of a 3D view, whatever their options.

A detail of a section or an elevation is seen along a line of its own, which starts where its region does, so on a sheet
its frame is measured from there, not from the start of the view it is a detail of.

The sizes come from public standards. The A and B series are ISO 216's: A0 841 × 1189 to A4 210 × 297 mm, and B1 707 × 1000, B2
500 × 707, B3 353 × 500 and B4 250 × 353 mm. ANSI A to E are ANSI/ASME Y14.1's (Decimal Inch Drawing Sheet Size and Format): 8.5 × 11,
11 × 17, 17 × 22, 22 × 34 and 34 × 44 in. Y14.1's own sizes are lettered flat sizes A to F and roll sizes G to K, and the ARCH series
is not among them, so the ARCH sizes and Super B follow PWG 5101.1-2023, the Printer Working Group's Media Standardized Names, whose
Table 3 lists ARCH A 9 × 12, B 12 × 18, C 18 × 24, D 24 × 36, E 36 × 48, E2 26 × 38 and E3 27 × 39 in, 30 × 42 in (ARCH E1) as
`wide-format`, and Super B 13 × 19 in; its Table 4 lists the ISO sizes again. An inch is 25.4 mm exactly, so the inch
sizes go into millimetres with no rounding.

Family components are split by category. A component is of its family's category (`graphics::category_of`; `component_category` names
each `family::Category`: `furniture`, `casework`, `plumbing`, `drain`, `pipefitting`, `pipeaccessory`, `equipment`, `outlet`, `switch`,
`airterminal`, `earthing`, `inspectionbox`, `lighting`, `generic`, `dataoutlet`, `voiceoutlet`, `patchpanel`, `rack`, `mechanical`, `specialty`, `audiovisual`, `fireprotection`, `firealarm`, `entourage`, `planting`, `site`; `graphics::COMPONENTS`),
and each is a row of `graphics::MODEL`, so of Visibility/Graphics, Object Styles and `object_styles`: a power plan hides the luminaires
and a lighting plan the outlets. A door's or a window's family is placed in a wall as a door or a window and has no row. `component`
(`graphics::COMPONENT`) is no row but still a name, for every one of them: `drawn` and `styles::known` accept it, `Graphics::hides` takes
a family category as hidden when it is, and `Look::with` lays a category's own override over the one `component` says (hidden if
either is), as `styles::inherited` lays an object style over it, so a project from before (a view, a template or Object Styles that
names `component`) opens and draws as it did. A view filter and a schedule still name `component`; both pick every family component.
The desktop splits `component` into its rows in a dialog's draft (`Graphics::split_component`), so the rows show what the view does and a
click shows one again. A new `family::Category` is a compile error in `component_category` until it has its row; the key is the name it
goes by in a file (a test compares them), and a new one goes in `MODEL` and `COMPONENTS`, and a name in the desktop's `lang::category`. A
column's or a beam's family shares the row of the project's own columns and beams (`column`, `structuralcolumn`, `beam`), which `component`
doesn't name. What a person reads (Properties, Filter, a schedule's Category) is `graphics::named_category`.
A new project starts with three plan templates for the electrical disciplines that control the categories alone
(`graphics::starter_templates`, named by the project's language through `Language::word`): Electrical Power (luminaires in halftone),
Electrical Lighting (outlets hidden) and Electrical Ceiling (the devices that stand on the floor or the wall hidden, luminaires and cable
trays kept). A project from before has none. File format 13 is the one that has these rows: a build that reads up to 12 refuses it on
opening, with an error about a category, not "saved by a newer BIMCraft".

Detail lines and their line styles (`lines.rs`): a `LinePattern` is a freely ordered sequence of 1–32 graphic segments, each length mm
on paper, so it reads the same at any scale (`Solid` is none, a name no pattern takes); a `LineStyle` is a pen, a colour and a
pattern; both are library entries (`Kind::LinePattern`, `Kind::LineStyle`), so a style names its pattern and a detail line its style
by GUID in a file, and a rename (`rename_entry`) follows everywhere. A project starts with ours, named in its language
(`lines::patterns`, `lines::styles`); one in use can't be deleted. A `DetailLine` (category `line`, Lines in Visibility/Graphics) is
drawn in one view, as a text note is: a level's plan or its ceiling plan (`ceiling`), a section or an elevation, or a sheet, in the view's own
terms, and goes with it. `render::detail_line` draws it in its style's pen with the model's line weights (the annotation's in a
drafting view), its colour and its
pattern's dashes in pixels at the view's paper (`LinePattern::dash`); a repeat under two pixels draws solid. A primitive's dash is
any list of on and off lengths (`Prim::Line::dash`), which SVG, PDF, the PNG and the canvas all take. The desktop has Annotate >
Detail Line (DL; a line a click, as walls are, chained until Enter or the first point again; the Options Bar's Line Style and
Chain; the Draw panel's other shapes, below). While a wall or a detail line chains, Backspace and Ctrl+Z take back its last point
and the segment built to it (`BimApp::undo_chain_point`), so a point cannot outlive its wall or line; a shape still being clicked (an
arc, a spline, a polyline or a revision cloud's line) has made nothing yet, so it loses the point alone. Manage > Line Styles
(`linestyles.rs`: styles and patterns on two tabs of one
draft, applied as one undo step). Patterns > New Pattern or Edit opens the separate Line Pattern Creator
(`linestyles/creator.rs`), with a live straight/curved preview and segment controls, add, reorder and delete. Save Pattern
updates the library draft; Cancel Pattern discards just the creator, and the parent Cancel discards the whole draft.
Segments are Gap (`space`), Straight (`dash`), Dot (`dot_length`, its reserved length, with a circle exactly the pen width),
Offset (`length`, `count` 2–9, `distance` between adjacent lines symmetrically about the centerline), Wave and Zig Zag
(`length`, `frequency` in cycles per segment, `amplitude` from centerline), and Text (`length`, `size`, `text`). Text uses
bundled IBM Plex Sans on Linux, Windows and macOS, with the annotation font fallback for missing characters. Its size is
maximum capital height; it scales uniformly down when its reserved length is shorter than the text. Text is centered on
the axis and each glyph rotates with its own curve tangent. `lines/pattern.rs` makes shared stroke/fill geometry for
preview, canvas, PNG, SVG and PDF; old alternating dash/space/dot patterns retain native dashes. On canvas and paper,
pattern lettering uses the same non-zero contour tessellation as notes, keeping counters transparent during selection
and hover as well as ordinary drawing; dots retain their pen-sized polygon rendering. Tiny or excessively dense
patterns draw solid with bounded work. Region profiles, snapping, alignment and dimensions use the original centerline.
Format 9 adds these segments; older dash/space/dot patterns open unchanged. Next: patterns made from lines drawn in a view.

A detail line and a sketch line are any `curves::Curve`: a polyline (straight segments and arcs, each arc's turn in degrees
counter-clockwise as a wall's; a line or an arc is one of two points), a circle, an ellipse whole or partial, a spline by its
control points (a clamped cubic B-spline, uniform knots unless it holds its own), or a spline through points (a cubic by the
distance along them, each end free or leaving along a tangent). In a file and in a command a curve is flat, the fields of its
shape (`curves::Fields`; `curve_struct!` makes a type that holds one among its own fields, since serde's `flatten` won't take
`deny_unknown_fields`), so an older file's `points` and `closed` read as they did. `Curve::points` draws it with chords no
further than `FLAT` from it; `nearest`, `split`, `map` (a move, a turn or a mirror), `handles` and `moved` (grips) and
`check` are the rest. Splitting is exact but for a spline through points: a polyline's segment or arc divides, an ellipse's
span does, and a control-point spline gets the knot inserted to the degree's multiplicity (Boehm's algorithm) so its halves'
control points are the original's; a spline through points becomes two through the original's points on each side and the
cut, leaving it along the original's tangent, with points of the original added where it strays most until it is within
`FIT_TOL` (QCAD turns the halves into control-point splines instead; Revit won't split a spline at all). A closed curve opens
where it's cut. Commands: `split` (detail lines as walls), `join_polyline` (PJ), `explode` (EX), `fillet` (FL), `corner`
(TR, two detail lines as two walls), `trim_extend` (detail lines and straight walls to a boundary, itself either: Trim/Extend Single and Multiple
Elements; a wall's doors, vertical sweeps, hand-placed curtain grid lines and what hangs on its sides stay where they stand, and one
with an edited profile is refused, `commands::trimmed_wall`) and `offset` (OF; `draw::offset` keeps arcs concentric and mitres a polyline's corners). `draw::meet` finds where two
lines or arcs cross, run on along their lines or circles, and `draw::trim_to` brings one to it, keeping the part picked.
`draw.rs` is Revit's Draw panel as data: each `Shape` (Line, Rectangle, Inscribed and Circumscribed Polygon, Circle,
Start-End-Radius, Center-ends and Tangent End Arc, Fillet Arc, Spline, Spline Through Points, Ellipse, Partial Ellipse,
Polyline, Pick Lines), how many clicks it takes, what `make` builds from them with the Options Bar's Sides, Radius and Offset,
and the `preview` with the cursor as the next point; `wall_segments` turns lines, arcs and circles into walls and
`element_curve` is what Pick Lines copies. The desktop's `draw.rs` keeps each tool's shape (detail lines, sketches, walls; the
walls' panel offers only lines and arcs), gathers the points in the tool, and makes the lines, sketch lines or walls as one undo
step; Join into Polyline and Explode Polyline sit on Modify | Lines and work on picked sketch lines too. A detail line
selected alone shows its handles as grips (corners, control points, points passed through, a circle's or an ellipse's centre;
a spline's frame dashed), dragged and snapped, then `modify` with the moved curve's fields (the other shapes' set to null).
Modify's Split, Trim/Extend to Corner, Trim/Extend Single and Multiple Elements and Offset take detail lines as they take
walls, and while sketching they change the sketch's lines (`sketch_modify`).

Vertices come and go (`vertex`; Modify | Lines' Add Vertex and Delete Vertex, on sketch lines too): `Curve::with_vertex`
cuts a polyline's segment, inserts a knot in a control-point spline (one control point more, the curve exactly as it was)
or a point in a spline through points; `without_vertex` takes a corner, a control point or a point out. `convert_spline`
(Convert Spline) turns a spline through points into the same curve by control points, exactly (`fit_to_control`: knots at
the points' distances along, a tridiagonal system for the control points with the fitted spline's end conditions), and
one by control points into one through points within `FIT_TOL` (`refit_with`); Revit converts neither way.

Revit's Insulation is a detail line with an `insulation` width: `DetailLine::drawn` gives `lines::batt`, a prolate cycloid
along its curve (loops the whole width across, `BULGE` times it apart), so it splits, offsets, joins and takes grips as any
line does, and follows arcs and splines, which Revit's doesn't. Annotate > Detail > Insulation draws it, its Width on the
Options Bar; Properties shows Insulation Width. A revision cloud is the same idea: a detail line with a `cloud` arc length (and
a `revision`, any text) that `drawn` turns into scallops (`lines::cloud`, arcs of `SCALLOP` degrees bulging out of a loop
whichever way round it was drawn, to the left of an open line). A scallop ends at each corner where the way turns by more
than about 25 degrees (so a rectangle's scallops never cut a corner) and, past 1,024 scallops or more corners than that
allows, the scallops are even and fewer, each drawn within its share of `MAX_DRAWN` points. A line is a cloud or insulation
(`DetailLine::check` refuses both). `revision` is a label: it is kept with the cloud and `elements` lists it, and no
schedule reads it yet. Annotate > Detail > Revision Cloud sketches its contour in the plan (the same Boundary Line as a floor's,
with Arc Length and Revision on the Options Bar): a rectangle or any shape from the Draw panel, Line closing on the first
point, and Finish makes one cloud for every separate closed loop or line that joins no other, in one undo step. In a section
or an elevation, where sketch mode isn't drawn, it still places clouds by clicks as before. `centre_mark` is Revit's Center Mark Visible: a 3 mm cross at each of `Curve::centres`, the Options Bar's Show
Centre for new arcs and circles.

Linework (`linework`, LW) is Revit's: an edge of a model element drawn in a line style in one plan, or hidden there. The
plan's `Graphics::linework` holds each as the element's GUID, the edge's two ends and a style (`None` hidden).
`render::edge_at` finds the edge picked: the plan drawn again around the point without its linework, the nearest
segment of the element's lines within `LINEWORK_REACH`. `render::linework` restyles, after `Look::dress`, the parts of the
element's lines that lie along that edge (collinear within a pixel, over its length), so one face of a wall changes and the
rest of its outline doesn't. Picked again, an edge's entry is replaced; `remove` takes out the one nearest the point (the desktop's
`<By Category>`), not every edge within reach: both faces of a thin wall are. An entry on an edge the element no longer draws (a
wall across a styled face cut it in two) is stale: the drawing still restyles what it overlaps, and where the edge picked has
no entry, `remove` takes the nearest stale entry within `LINEWORK_REACH`, one a call, never one on another edge that is
drawn (`render::edges_at` lists the edges drawn). A view's linework is checked (`Graphics::check`):
at most `MAX_LINEWORK` (2,000) edges, ends within `MAX_COORD`, and a line style the project has. The drawing splits an element's
lines along all its edges in one pass (`render::linework`: the cost is the prims plus the edges, not a pass over every prim for
each edge). A line style a view's linework uses can't be deleted, and an element's entries go with it.

Drawing labels (for example grid heads) use `font.rs`'s single-stroke lettering: capitals and lower case (at x-height,
ascenders to the capitals' height and descenders below the baseline), Latin with its accents, Russian and Ukrainian
Cyrillic (Ґ, Є, І, Ї), digits, leaning prime and double-prime marks and the ellipsis. Lower case is its own glyph, not
the capital shrunk, so letter case settings (`heading_case`, `cell_case`, Title case) and mixed-case names read as
typed. A character it has no
glyph for retains the question-mark fallback; `Drawing::notes` and the `render` reply's `notes` name the character and
the label it stands in (up to 40 characters), once per drawing each, up to the drawing's 32 diagnostic entries. Text
notes use the separate font fallback below, so a character outside the drawing lettering does not by itself warn for a
note.

Text notes and text types (`text.rs`). A `Note` is drawn in one view, as a detail line is, and is of a text type
(`Model::text_types`, library entries of `Kind::TextType`, so a file names a note's type by GUID and `rename_entry` follows a
rename): Revit's font, size (its capitals' height on paper, mm), bold, italic, underline, width factor, letter spacing
(`letter_spacing`, mm on paper added after every character of a line except the last, spaces and tabs included; from -2 to 20,
negative tightening, `LETTER_SPACING_RANGE`, 0 unless set and left out of the file at 0), colour, and a border
`border_offset` mm on paper round its text in pen `border_pen`, from whose side nearer its end a leader starts: straight from
there, in two segments (a shoulder level with the note, its lettering's height long, then to the point), or as an arc bowing from
that shoulder's corner (`LeaderKind`, the note's `leader_kind`). The type's `leader_arrowhead` ends each line, from
the list spot coordinates and tag types share (`spots::Arrowhead`: `filled`, `filled_wide`, `empty`, `dot`, `empty_dot`, `none`),
`arrowhead_size` mm on paper long; unless told, `filled_wide` and 2 mm, the arrow notes had before they could choose, which the
file leaves out. Its `background` (`dims::Background`, a dimension's: `opaque` or `transparent`, which the file leaves out)
puts the paper behind the text of notes, viewport titles and annotation labels, out to the border where there is one
(`render::text_background`), and a view draws such a note after the rest of its annotation (`render::opaque_note`), so it hides
what it crosses whichever was placed first; a tag type and a dimension type have their own.

A note takes a single `leader` (straight by default) or a list of `leaders` (two segments by default). Each list entry
is a target in view coordinates or a target and an explicit elbow. For example, this note points to two joints.

```text
text {"text":"SEAL","at":[244,190],"leaders":[[100,0],{"end":[500,0],"elbow":[385,177.5]}]}
```

Moving the note alone keeps its targets and explicit elbows fixed, a single `leader`'s target too. Automatic shoulders follow
the text. Moving a selection together, copying, rotating or mirroring transforms the whole annotation. A straight leader
with an elbow runs straight to it and on to its target, a curved one as an arc through it; a note whose `leader_kind` is made `straight` loses the elbows it
had. `modify` replaces the list, and `"leaders":[]` clears it. Format 78 keeps readers that only understand one leader from
silently discarding targets. Existing single-leader notes load unchanged.

A project starts
with 2.5mm, 3.5mm and 5mm in Arial; `text_type` makes, renames and deletes them, and lists what uses each type (`usage`: notes and annotation-family labels that fall back to it, `text::text_type_usage`). Deleting a type in use is refused with the note ids or family and symbol named, and a rename follows notes and fallback labels of annotation families; a family's own type of the same name is left alone. A type's font is a name:
any font the system has, or one we carry (IBM Plex Sans, IBM Plex Mono, BIMCraft Lettering: `font.rs`'s single-stroke
lettering, capitals and lower case). `text/system.rs` lists the system's fonts once (`system::index`): it looks through the folders Linux, Windows
and macOS keep them in and reads each file only as far as its OpenType table directory and its `name`, `OS/2` and `head`
tables (family, weight, width, italic, whether it varies its weight), from the public specification, every offset checked; a face
is read whole (`system::load`, kept, up to `MAX_FONT`) only when a note is lettered in it. `text::resolve` turns a type's font
and a character's bold and italic into a `Face` (of a family, the face upright or italic as asked, then of normal width, so
Windows' Arial Narrow, which names its family Arial, doesn't letter Arial, then of the nearest weight): ours by name; else the
family; else its stand-ins (`system::substitutes`:
Arial by Liberation Sans, Arimo, Helvetica, Nimbus Sans, DejaVu Sans…, Times New Roman and Courier New likewise); else Plex
Sans. So Arial, the default, letters on any system, and a file naming a font this one hasn't opens (`TextType::check`
takes any name) and draws with what stands in; the `text_type` command refuses a font the system can't letter, unless the
type has it already. A family's own bold and italic faces are taken where it has them; else a variable face is set to
`wght` 700, any other is made bold by its outline drawn round heavier (our lettering by heavier strokes), and italic by
slanting it. A character a face hasn't is lettered from Plex Sans, then Plex Mono, then the system's wide fonts
(`system::FALLBACKS`: Noto Sans CJK, Microsoft YaHei, PingFang…), else drawn as the lettering's question mark.
`text::shape` reads a glyph's outline with `ttf-parser` once and keeps it. A line is laid out by `text::shapes`, which hands each
stretch of Thai to `text/thai.rs`: `harfrust` places its vowels and tone marks by the font's own `GSUB` and `GPOS` tables (a
tone over an upper vowel stands higher, sara am's ring goes under the tone), and each character still has one `Shape` and one
`Placed`, a mark's 0 wide, so runs, carets and selections count characters as before; a font may draw a vowel and its tone as
one glyph, which the vowel's shape then holds. No letter spacing goes before a mark, and a click never puts the caret there.
Thai a face hasn't is lettered from `system::THAI` (Leelawadee UI, Tahoma, Noto Sans Thai, Thonburi…). Other scripts whose marks
need placing (Arabic, Indic ones) are still drawn a character at a time. `text_type` without a name lists the fonts
(`text::families`) and what letters each type here (`drawn_with`); Type Properties shows "drawn with" when that differs. A note may override bold, italic and underline on parts of itself: `override_format`
lets its `runs` (character ranges, a line break one character) count, each setting any of the three either way, so a part
stays bold, or not, whatever type the note gets. `modify` with new `text` alone keeps the runs on what didn't change
(`text::remap`: the common start and end keep theirs, what came in takes the format before it). `text::layout` lays a note out
in mm on paper (lines `LINE_PITCH` sizes apart, each character's place and width), adding `letter_spacing` after every
character of a line except the last and those a Thai mark follows (so `Line.width`, `Layout.width` and `Layout.letter_spacing` keep it and `Placed.advance`
stays the glyph's own width), and notes and title blocks carry it in
`Prim::Text` with placement and exact fallback paint (letters as non-zero `Prim::Fill` rings, our lettering, Plex Mono's bold
and underlines as lines; `Part::Text`). Existing painters draw that fallback. The desktop's editor reads the layout
for its caret, its selection and a click's place (`Layout::caret`, `boxes`, `index_at`; `boxes` stops at the selected glyph's
end, not in the spacing before the next character, and a click in that spacing selects the next character;
`Drawing::note_frame` turns layout mm into the drawing's pixels and back). The canvas fills a letter, holes and all, from
`text::triangles` (strips between every corner's and crossing's height), kept by its points for the frames that draw it again.

A note's own setting is `Note::block` (`text::Block`), which `text::layout_block` lays out: `width` (mm on paper) breaks its
lines after a space, a tab or a hyphen, between ideographs, or, for a word wider than the note, where it must
(`Line::wrapped`; the caret after such a line's last character stands on the next); `columns` puts that many columns of
`width` side by side, `column_gap` apart, each filled to `column_height` before the next (the last takes what is left), or
all as even as the lowest height that holds them (`pour`); `modify` gives a note of no width one when it is put in columns. `paragraphs` (`text/paragraphs.rs`; a paragraph is what stands
between line breaks) sets stretches of them in a `list` at a `level`, with a `hanging` indent. **A number is never text**: `paragraphs::marks`
works the numbers out as the note is laid out, and `Line::mark` holds their letters, lettered as the paragraph's first
character is, not underlined; `elements` lists them as `marks`. A list counts on through blank lines and deeper paragraphs, and starts at 1 again after a paragraph no
deeper that isn't of it, unless that first item says `start` or `resume`. A level's text stands where the widest number of
that level leaves room, so 9. and 10. line up; an unnumbered paragraph one level deeper stands under the item's text. In a paragraph that
isn't in a list, `hanging` moves every line but the first in, and the first tab of its first line reaches there (a term,
then what it means). `line_spacing` (times `LINE_PITCH`) and `paragraph_spacing` (mm on paper after a line break) are the
type's, or the note's own. `modify` with new `text` alone keeps the paragraphs' lists as it does the runs
(`paragraphs::remap`).

On the desktop (`notes.rs`), the Options Bar of a note being written has List (with Start at 1 and Continue Numbering),
Decrease and Increase Indent and Hanging (the hanging indent), for the paragraphs selected. In a list Enter starts the next item, and on an empty one
goes up a level or ends the list; Tab and Shift+Tab change the level, and a numbered item takes the numbers of the list it comes into (1. a. i. going deeper); Backspace at an item's start takes its number away
and leaves its text where it is. The frame of a note written or selected has a grip on its right side, its columns' width, and in
columns one at the foot of the first, their height (`Grip`); its layout is kept from frame to frame (`note_laid`). Properties has the rest.

**What is pasted into a note being written keeps its lists** (`text/paste.rs`). The clipboard's HTML, as Word, Google Docs, LibreOffice and
browsers write it, is read for its lists and levels, its indents and hanging indents, bold, italic, underline and all-capitals
styles (`from_html`; `text {html}` takes the same); a list keeps the numbers it had (`paragraphs::number_as`), 4) and (4) come in as 4., and a
number a note can't write (1.2) stays as text. A table's cells come in a tab apart. Without HTML the numbers typed in the plain
text are read (`from_text`): those a tab follows, and those a space follows where the lines count on, so a line that begins with an
initial or a year stays as it is. Bold turns the note's Override Formatting on. Ctrl+Shift+V pastes the text alone. The desktop reads the HTML
through `arboard` (`notes::system_clipboard`), as egui hands over plain text only; on Wayland, where that finds none, the plain text's numbers do.
What comes in is hostile: its size, elements, rules and tags are capped, and any text at all gives a note's text or none.

**Words are found and replaced across a project** (`text/find.rs`, the `find_replace` command): in text notes, what is typed at
dimensions, note blocks, text tables and table headings, room names and sheet names, everywhere, in one view or in the elements
given. A note's lists and bold stay, and what comes in is lettered as the first character it replaces; words of notes that carry on
are found in the one that shows them. What is in a group is left, and said (`in_groups`): it changes in Edit Group. Annotate > Find/Replace (`find_replace.rs`) lists them as they are typed, beside the drawing and not over
the whole window; a click on a row opens the view or sheet and selects the text, Enter goes to the next, and Replace and Replace All
are the command. The list is found again only when the project or what is asked changed. The Family Editor has a dialog of its own.

**Spelling is checked** (`text/spell.rs`, `check_spelling`) against SCOWL's English word lists up to level 60 (a list with a free
licence, in `NOTICE`; no spelling library, as those looked at are MPL-2.0 or unclear), about 420 words of building (`data/spelling/building.txt`, a line
each: add what is missing there) and the project's own (`Model::spelling_words`, the `spelling_words` command). `data/spelling/make.py` makes the
packed list, which is unpacked the first time a word is looked up. American spelling is right in a project of feet or inches, both in
others, or as asked; the dictionary is English alone, so a project in another language is checked only when `english` says so. Words
in capitals are checked too, but not those of up to four letters (GWB, TYP), nor what has a digit, a web address or a name like BIMCraft.
Suggestions are the words one or two letters away, the commonest first, and first of all the same letters in another order or
other vowels between the same consonants. Annotate > Spelling (`spelling.rs`) lists the words, with Change, Change All, Ignore and Add to
Dictionary; it changes them with `find_replace`.

`check_spelling` gives suggestions for its first twenty words, as each is a look through the whole dictionary; `suggest` gives any other's.

**A text type may be all capitals** (`TextType::all_caps`, All Caps in its properties): notes, tags and labels of it are drawn in capitals
and keep their text as it was typed, so taking it off brings the small letters back, and find and spelling read what was typed. A
letter whose capital is two (ß) stays as it is.

**A note carries on in others** (`text/flow.rs`): the first of a run holds the text and lists the rest (`Note::then`); each of
those has no text of its own, points back at the first (`continues`) and knows which it is (`part`), so a note is laid out from
itself alone (`flow::layout`), in any view or on any sheet, with what those before it have no room for in their
`column_height`, the numbers going on. A list's item goes over whole, unless it alone is taller than the note; then its line that breaks between the two goes on at the
width of the second. `text {continues}` makes one,
right after the note named. After each command `flow::settle` puts the runs it touched in order: the type or spacing `modify` gives any
of them is given to all, and the text is the first's to change; the first deleted leaves the text to the next, and one after it gives what it showed back to the
others; a copy of a whole run is a run, and of one note of it a note by itself that says what that one showed, its numbers kept
(`flow::alone`); one note of a run isn't cut to the clipboard. `elements` lists what each `shows` and its place `from` in the
text. A run is laid out once, each note from where the one before stopped, and kept in the core while it is as it was (`flow::laid`). A plan drawn again takes the whole run, as each note of it points at the first and that at the rest. On the desktop, Continue in
Another Note (the Options Bar of a selected note) places the next with a click, in this view or after opening another; the
notes of a selected one's run are framed and joined by arrows (on screen only), Join with Previous Note takes it out of the run again, and one written shows the part under the caret, which goes from note
to note with it. FORMAT 52 holds it.

FORMAT 48 holds lists, columns and spacing, and an older file has none of them. FORMAT 22 holds `letter_spacing`, which an older file reads as 0; a file of format 7 has notes with a `size`: reading it
gives each a type of that size (`Model::typed_notes`), and `Model::check` refuses a `size` left on one. A note holds up to `MAX_NOTE` (30,000) characters and `MAX_RUNS` (5,000) runs.

Detail groups (`groups.rs`) are Revit's, and so are model groups: both are written up in [groups](groups.md). `create_group`
(GP) makes the detail lines, filled regions, text notes and dimensions given, all of one view (a dimension only with what it
measures), into a group type (`Model::detail_groups`) holding them as `Member`s about the middle of them, with their view a
token, and puts one `DetailGroup` element in their place whose members are those elements, kept as they are. Members are parts
(`HasPart`, `parts_now`): each has its own id and GUID, and their line styles and region types are library references like an
element's (`lib_refs_mut`), so renames reach them; `Model::check` holds each to what the same element in a view must be
(`annotation_ok`). A placed group is an origin, an angle and `mirrored`; `groups::place` makes its members from its type
(through `commands::transform`, as Move and Rotate take elements), and they are drawn, picked and snapped to as any element:
a click on one picks its group (`groups::group_picks`), Tab the member. `ungroup` (UG) leaves its members as plain elements;
`group_type` renames a type (its groups follow) or deletes it while nothing is of it. A `RepeatingDetail` places a group's type
along a line every `spacing` from its start, each turned along it (at most `MAX_REPEATS`), as Revit's Repeating Detail
Component does with a detail component; those are drawn, never elements ([groups](groups.md#files) says which of its members). A view draws every member of every group and repeat in
it each time, so `Model::check` caps what one view's detail groups and repeating details place: a group its type's members, a
repeating detail its members once for each repeat, and `MAX_PLACED` (10,000) is the most in a view (measured with the probe `probe_the_cost_of_the_most_hatched_regions_a_view_may_place`,
10,000 hatched regions take about 0.1 s to draw at 3 m across and 0.5 s at 30 m across, 2.8 million primitives, on a machine that
is not busy, in a dev build (the core is built at opt-level 2 there) and in release alike, and up to 0.29 s and 1.10 s in the dev
build on a busy one; the 200,000 it once allowed took 6 s and 30 million primitives). A placed member that is a huge circle costs
more (the probe `probe_the_cost_of_placed_members_that_are_huge_circles`: 8,192 points each, about 0.2 ms to draw and 3 to 5 ms to
rasterize, 8 ms on a busy machine), so a view at the cap of them can take a minute or more to render; the cap stays. A member note keeps its own angle under a pure mirror
(it still reads the right way round) and turns with the group's angle. The file holds a group type's members as elements, and
`Model::read` leaves out of them what this build doesn't know, as it does for any element
(`/detail_groups/<name>/members/<i>/element/...`). Deleting a line style that a filled region or a group's member is drawn in
is refused with the region's or the group's name. On the desktop, Annotate > Detail has Detail Group, Repeating Detail and
Create Group, and the right-click menu has Create Group, Ungroup, Pin and Unpin: a pinned element stays where it is, and
`move`, `rotate`, `mirror`, `align`, `delete` and the drawing tools refuse it until it is unpinned (`pin`, `unpin`).

A project with any of this (line styles and patterns, fill patterns, region types, detail lines, regions, groups, repeating
details, sketches) needs file format 6, and every file is saved as 6 now, with or without any of it: a build that reads up to 5
would fail on one with a serde error, so 6 makes it say that the file is from a newer BIMCraft (even for a plain project). Nothing
in a file of 5 changes, so `Model::migrate` has no step for 5 to 6.

The Options Bar's Offset puts a line, an arc or a polyline beside the points clicked; a rectangle, a polygon or a circle grows
by it as a whole (`grown`, its corners joined), an ellipse grows or shrinks by it, a partial ellipse is set beside the
points clicked, and only a spline takes none (`Shape::takes_offset`). While a Draw tool
draws, its next line is previewed where the Offset would put it; Pick Lines previews the line beside the one under the
pointer, and Space flips the Offset to the other side, the preview and the line the last click makes following it. Modify's Offset takes
ellipses and splines too, as a spline through points within `FIT_TOL` of the true offset (`curves::offset_fit`), refused where
it would fold over itself. While a shape is drawn its numbers can be typed (`draw::numbers`, `reading`, `typed`): a rectangle's
width and height (Tab between them, the canvas taking the Tab from egui's focus), a circle's or a polygon's radius, the third
point's radius, angle or reach; anything else typed is a length toward the cursor, as a line's, in sketch mode too. The canvas
labels them as they read (`shape_dimensions`). A spline or a polyline finishes with Enter, a double click or the right-click
menu's Finish Drawing; Fillet Arc previews the arc nearest the cursor and its radius, Offset a dashed ghost of the copy, and
Trim/Extend and Fillet's picks so far show in the selection's colour. Trim/Extend to Corner with two lines or walls selected (or
two sketch lines picked) joins them at once, each keeping the part toward its middle.

A wall a door's or a window's own voids cut ([families](families.md): `Family::host_voids`) is cut in their shape: its pieces
there are meshes a section slices (`view3d::slice`), their layers split in plan, the lines between layers drawn up the cut alone;
a plan clears the voids' slice at its cut plane within the wall's faces (`render::level_slice`).

`Drawing::detail` is the level the plan or the section is drawn at: coarse leaves out a compound element's layers and an opening's
symbols, and draws a beam in plan as one line (`runs::one_line`), medium its patterns (`cut_layer`, a floor's `surface`), fine draws as before. In the 3D view `Look::style` picks how
`Scene::picture` draws: shaded as ever, hidden line as a section's picture is (paper faces, edges), wireframe by `Scene::edges` (where
surfaces meet at an angle or end, found once) drawn through the faces; a pixel within two of a line picks its element.

The 3D end grips of a straight, upright wall display its length during a drag. In open space the length rounds about the fixed
end, retaining the pointer's bearing. Multiples of 100 mm and 1000 mm temporarily hold the length, with a wider capture and
release range at 1000 mm. Alignment to a visible neighbour's end or extended axis, and the set clearance from a nearby wall
face, take precedence and use the exact landing. A guide marks the wall reference while it holds. Manage > Snaps > 3D Wall
End Drag sets the length step (10 mm by default, zero to disable rounding) and the clearance (zero disables clearance).
Ending a 3D wall-end drag that would add or remove a wall join leaves the model as it was.

The processor's picture is made at a **scale** (`view3d::PictureScale`): `Full` at rest, and `Half` while the camera moves — a drag,
the wheel, a pinch, the 3D mouse, a selection box or a section box's grip (`Orbit::paint`, from whether `Orbit::navigate` settled).
A half picture has half the view's pixels on each axis, is stretched over the view with `TextureOptions::LINEAR`, and is kept as a
stand-in: once the camera rests, one full picture is drawn and the stored scale no longer matches, so the view settles on it without
drawing full frames in between. The card always draws the view's own size. `Image` carries the view's logical `view_width` and
`view_height` beside its own pixels, so picking, `covered`, `point` and `in_box` take view coordinates and map them to the half
picture; the work plane's marks and the section box's caps are laid on the full picture only. Hidden line, wireframe, the scans'
dots, ambient shadows, silhouettes, section paint and level marks all run in 32-row bands on `render_pool`, each band owning its
rows, so a parallel frame is the serial one bit for bit and a cancellation returns no picture rather than part of one.

A mesh form's faces are its own, not its planes: `facets` welds the triangles that share an edge, at a micron, and groups those that
turn less than `SMOOTH` degrees there, so the side of a 24-sided post is one surface while two squares in one plane are two faces.
`Scene::face_at` returns the triangles of the face clicked — the one a work plane is set on too — where before it took every
triangle of the element lying in that face's plane.

A view's graphics (`graphics.rs`; `Level`, `Section` and `View3D` each hold `graphics`) hide and override by category, by view
filter (`Model::view_filters`: categories and a schedule filter's rules, `schedule::picks`) and by element: an element's own beats
the filters' (the first applied prevailing), which beat the category's, and hiding by any of them hides. `Look::of` resolves a
view to what it hides and how it paints the rest; the drawing code asks `look.shows(id)` wherever it loops over elements (plans,
sections, `cut_outlines`, `seen_below`, `view3d::Scene::picture`) and `look.dress` recolours the finished `Drawing` by owner and
by `Part` (`Drawing::part` marks what is drawn as projection, cut, lettering or hatching (and the lines between layers), so a
new drawing of what a view cuts sets `Part::Cut`; a hidden door's opening is drawn owned by none, the wall's; the cut walls' union fill has no owner and takes its colour at the draw site, `cut_unions`).
A sheet's viewport has all of its view's drawing, what no element owns too (`sheet::view_into`): a hidden door's opening, the infill
where one was demolished. So a drawing made for a sheet (`draw_at`, `section_at`) leaves out its own name, which the viewport letters. A view template
(`Model::view_templates`), for a kind of view (`ViewKind`: plans, elevations and sections, or 3D views; `from` sets it, none is any),
controls groups of the views that follow it (categories, filters, a plan's view range through
`Model::view_range_of`, a phase with its phase filter, design options, scale, detail level, visual style), and they can't change those
(`graphics`, `scale`, `detail`, `visual_style` and `modify` refuse). Snaps, Tag All, the desktop's Select All
Instances and the framing of sections and 3D views take what `Look` shows too. A level's ceiling plan is its plan's view;
in a plan an override's transparency is that of its elements' surfaces alone: `render::see_through` makes the solid fills of a
surface pattern (the material's or the view's) `Part::SeenThrough`, and a material's picture as clear, so the CAD drawings, scans,
images and ground drawn before them show through in the window, PNG, SVG, PDF and DXF; a pattern's lines, outlines and what the
view cuts stay opaque, and PDF/A-1, which has nothing see-through, prints a fill in the colour it has on white paper. In 3D a surface is seen through as much as the greater of its material's `transparency` (`Tri::alpha`, in
plain views too) and the view's override for its element (not in a plain view); both painters take it from `Tri::alpha`.

`graphics` hides individual elements with `hide_elements`/`show_elements` and whole groups with `hide_groups`/`show_groups`
(group instance ids, expanded into the non-excluded drawable members' `Graphics.elements[guid].hidden` overrides; other member
overrides stay). A detail group is accepted only in its own view, while a model group is hidden independently in each view. The
reply's `hidden_groups` lists groups whose drawable members in that view are all hidden by element override (not by category).
These are view-own settings: `hide_groups`/`show_groups` are refused for view templates, like `hide_elements`/`show_elements`.

A 3D view sketches on its work plane (`workplane.rs`), as Revit's Work Plane > Set and more: `View3D::work_plane`, a `WorkPlane` on a
`level` (a GUID, in `visit_refs!`), through three `points`, on a `surface` picked on the model (a point and a normal), or on a
reference plane of the project (`ref_plane`, a GUID in `visit_refs!` too; T12), each moved `offset` mm along its normal; with none, the
lowest level (`Model::work_plane`). On a reference plane it follows the plane, moved or turned with it; its `surface` is kept beside
it as where the plane is now (`Model::settle_work_planes`, after every command where `settle_hosts` runs), so a build that doesn't
know `ref_plane` leaves the key out and reads the same plane, dissociated: no FORMAT step. `work_plane {dissociate: true}` (Revit's
Dissociate) drops `ref_plane` and keeps the surface; deleting the plane does the same. `work_plane {name}` takes a label of
`workplane::choices` (`Level : Level 2`, `Reference Plane : Ramp`: the levels low to high, then the named planes by name) or a bare
name, refusing one that is both a level's and a plane's; `{ref_plane: name | id | GUID}` names the plane directly; the reply says the
`name` the dialog's Current Work Plane shows (`WorkPlane::name`) and the `ref_plane`'s id. `Model::check` refuses a `ref_plane` beside
a `level` or `points`, or naming what isn't a reference plane. `WorkPlane::resolve` gives it as a `workplane::Frame`,
a point and a unit normal, at any angle, upright too: three points along a line are refused (`workplane::through`, facing up unless
upright), and `Model::check` resolves it. `Frame::over_plan` is it as a `walls::Plane` over the plan, as a floor's top is, for a sketch
that stays plan lines raised onto it (none for an upright one); `Frame::axes` are its level and up directions. The `work_plane` command
sets it (making the default 3D view, as `section_box` does), moves the plane as it is given only `offset`, or, given nothing, clears it;
deleting its level clears it too. `workplane::host` is the level what is made on it stands on: the highest at or below the plane, else
the lowest; a floor, a ceiling, a roof or a shaft is made only on a level one (`workplane::is_level`, the desktop's check). The scene
says what a work plane is picked from: `Scene::face_at`, the face under a pixel (where, which way toward the camera, and the element's
triangles in its plane), and `Scene::corner_near`, the corner within so many pixels that nothing nearer hides, both of what the view's
look shows and inside its section box.
`Camera::on_slope` finds the point of such a plane under a pixel, `Camera::at_depth` a pixel's point at a depth, and the 3D pictures
say what point of the model a pixel shows (`Image::point`, from the depth the processor's picture now keeps; `gpu::Mesh::point`).

A 3D view may be cut to a section box (fork issue 1), as Revit's Section Box: `View3D::section_box`, a `SectionBox` of six planes
square to the axes from `min` to `max`, `on` or off (off, it keeps its extents), set by the `section_box` command (which makes the
default 3D view, as `graphics` does, and with no extents fits the box round `Model::model_box`, `SECTION_BOX_ROOM` clear of it), and
checked in `Model::check` (usable numbers, `MIN_SECTION_BOX` between the planes on each axis). `Look::of` carries a view's box while
it's on (`Look::section_box`; `with_section_box` puts another in, for a box being dragged), and `Scene::picture` cuts to it: the view
is square on, so `Boxed` turns a pixel and its depth into a model point with one sum, and `raster` keeps a pixel only where that point
is in the box (a triangle wholly past one plane is passed over first), `dots` a scan's point only where it is, and the wireframe each
edge as far as it runs inside (`within`, Liang and Barsky's clipping). What it cuts away isn't drawn, so it isn't picked; the edge
where a cut face meets paper is drawn as any edge is. A level whose plane is above or below the box is
left out, and the rest are cut to its sides. A section's picture has its own clip and ignores the box. The card cuts to it too: the mesh holds all it would hold without a box
(`Mesh::section_box`), a pixel outside it is discarded by the point it shows (`fs_scene_cut`, `fs_clear`), `Mesh::visible_cut` leaves out what lies wholly past a side,
and a pick asks `Boxed` as the picture does. So a face being dragged is a uniform (`Gpu::draw_cut`), and builds nothing.

Orient to View (`orient.rs`, the `orient_to_view` command; the view house's menu offers it: [the desktop](desktop.md#the-view-house)), as
Revit's ViewCube menu has it: a 3D view turned to look as another view does, and cut to what that view shows. A floor plan is looked
at from above and boxed by its crop (the model's extent without one) from the bottom of its view range to its cut plane; a ceiling plan
(a level's with `ceiling: true`) from below, from its cut plane to its top; a section or an elevation square to its line, boxed along
its line from its near clip to its far clip (as far as the model reaches without one) and as high as its crop; another 3D view from
where it looks (its camera's eye, else its azimuth and elevation), its box left as it is. A section box is square to the axes, so a
section or an elevation at an angle is looked along without one. The command sets the box (unless `box: false`) and returns the
`azimuth` and `elevation`, which the desktop's 3D view glides to and `render` takes.

What the box cuts is capped, as Revit fills it (`view3d/caps.rs`): `CapSource` holds the solids a section cuts (no mass, no
component's form), in their layers (`layered_with`, which says which layer each piece is), found once for a model, and each face's
cut is made once for where it stands (`CapSource::face`, kept for the last `KEPT` faces): a level face by `level`, an upright one
by `Solid::cuts`, a section's own, so the caps match what a section at the face would show. `CapSource::caps` leaves out what the view
doesn't draw, as its shaded solids do (`Solid::seen_in`: a stair's headroom unless shown, any part whose subcategory is hidden, a
curtain wall's panels or mullions; a demolished layer the phase filter doesn't display), clips each ring to
the face, fills it as a section at the view's scale and detail fills it (`render::cap_fill`: the view's or its template's cut
pattern override, else the layer's material's cut pattern, drawn by the 2D code into a drawing as dense as a sheet and read back
as strokes; a solid pattern is the cap's colour, else the cut fill override, else the layer's material colour) and outlines it in
the edge colour. The processor draws them over its picture (`Image::capped`: each cap where nothing nearer is, picking its
element, then its lines where nothing nearer hides them); the card draws their triangles in the opaque pass with the uncut
pipeline (`Gpu::draw_capped`; each cap a plane of its own from `CAP_PLANE`, so its edges come from the post pass) and their lines
with the levels' marks. Moving a face keeps the scene and the mesh: the window (`Orbit::caps_for`) asks a worker for the caps of
the new box, with the source kept while `scene_kept` holds, so only the moved face is cut again; the picture is hollow until they
come back. Settings > Performance > Fill what the section box cuts turns it off (`cut_fills_3d`); a 3D view's PNG and a sheet's
3D viewport are capped too. A mesh that isn't closed (some imports) or a component's form stays hollow. Its grips are the core's: `box_grips` (the middle of each face: west,
east, south, north, bottom, top), `box_edges`, `move_box_face` (a face moved along its axis to 10 mm, stopping short of the face across
from it) and `Camera::along` (how far, mm, a drag on the picture moves a point along an axis; none for an axis pointing at the camera).
The box is a setting of its view, hidden in it as Revit hides one: its frame and grips go, and the cut stays. It is no element, so in
its view's graphics the view's own id names it (`graphics::is_section_box`), and `sectionbox` (`graphics::SECTION_BOX`, Section Boxes
among the annotation categories) is its category: `graphics` takes that id in `hide_elements`, `show_elements` and `elements`, in that
view alone, and a view template hides the category (FORMAT 76). `graphics::section_box_frame` is what a front end asks: how the frame is drawn (the
box's own override over its category's), or none where either hides it. `category_in` and `draws_in` are `category_of` and `draws` for
one view, which knows its own box. Nothing of it goes into a `Look`, so hiding the box keeps the scene and the mesh. A copy of the view
(`duplicate_view`) hides its own box, by its own id.
A plan may follow the box (`section_box` on a `Level` or a `PlanView`, set by `modify`; a dependent view follows its parent's,
`Model::plan_box`; Duplicate View copies it): while the default 3D view's box is on, the plan shows what the box keeps, its range
from the box's bottom up to its top, where it cuts (`Model::shown_range`), and its crop the box's sides, within its own crop if it has
one (`Model::shown_crop`). What a plan draws and snaps to reads those; `plan_range` and `crop_of` stay the plan's own, which commands
(dimensions, joins, Duplicate View) and Properties use. A ceiling plan keeps its own range.
Visibility/Graphics lists each tab's categories alphabetically by the name the interface shows, with Latin accents folded
(`lang::sort_key`), the same key a schedule's New Schedule list uses. Projection and cut pattern
cells edit independent foreground and background overrides, using the project's fill patterns (including imported PAT patterns),
colours and a combined preview. Unchecked layers inherit; `<None>` explicitly hides a layer. OK/Apply submits the draft as one
`graphics` command; Clear Overrides clears only that cell. Annotation categories expose projection patterns for filled regions.
The Annotation Categories tab lists `graphics::ANNOTATION`, Cameras (a camera view's mark on a plan) and Section Boxes (a 3D view's
own box) among them.
Styles hold `foreground` and `background` as optional `{pattern: name | null, color: [r,g,b]}` layers, alongside the existing
`fill` colour. Element, filter and category precedence resolves each layer separately. Plans, reflected ceiling plans, section
cuts and regions draw the layers with the same bounded pattern renderer as filled region types; the pattern's drafting/model
target sets its scale. Pattern references follow library renames, save as GUIDs, and prevent deletion while used by a view or
template. The 3D renderer continues to use the solid `fill` colour for shading; it does not draw hatch patterns.

Set `no_fill: true` in a `cut` or `projection` style to omit its solid and patterned model surface paint in plans and
reflected ceiling plans, without hiding outlines, opening jambs or symbols; it also omits compound-layer interface lines,
a framed wall's members at the cut and the ceiling tile grid. Set it to `false` to restore paint over an
inherited `true`, or patch it with `null` to inherit again. The phase override is the base, below categories, filters
(first wins) and elements. Set `no_fill` by command; Clear Overrides in the matching pattern cell clears it. It does not
change sections or 3D. Hiding both pattern layers with null patterns is not the same as suppressing the surface paint.
For example, `phase {"overrides":{"demolished":{"cut":{"no_fill":true},"projection":{"no_fill":true}}}}`
keeps the demolished line style while suppressing both fills.

**Hidden edges in floor plans**

In **Properties → Graphics**, set **Discipline** and **Show Hidden Lines** on the plan. A duplicate plan can show a different
discipline on the same level. The two settings affect the drawing of hidden edges only. They leave the workspace, model and
view range alone.

| Show Hidden Lines | Result |
| --- | --- |
| By Discipline (default) | Architectural (default) and Coordination omit concealed edges. Structural, Mechanical, Electrical and Plumbing show them dashed. |
| All | Show the concealed edges in any discipline. |
| None | Omit the concealed edges in any discipline. |

For example, `graphics {"view": "Level 2", "discipline": "structural", "show_hidden_lines": "by_discipline"}`.
Use `"all"` or `"none"` to override the discipline. Pass `null` for either field to restore its default. A plan template can
control `discipline` and `show_hidden_lines` independently. Older files use the defaults and retain their existing template controls.

Only elements the view shows and its range reaches contribute edges. A wall cut above a column keeps its fill and hatching.
The column's own projection draws over the cut where covered (`render/hidden.rs`, `stage::HIDDEN`). A line on the cut boundary
is left to the cut. For a visible floor or roof, `render/under_roofs.rs` splits projected lines at the cover, including the
edges of openings. Exposed portions keep their usual line style. A beam's centre mark stops at the slab. An outline-only slab
or cut (`no_fill`) does not mask edges. Hidden lines have the same owner and take the same projection overrides as visible ones.

The setting lives on the view. Filters and categories still govern visibility and line appearance. The framing system contour,
framing-line subcategories, lines above the cut and how services cross each other (`mep_hidden`) have separate controls.
Ceiling plans, sections, elevations and 3D views keep their existing rendering.

A 3D view may be seen in perspective, as through a camera, rather than parallel (axonometric): `View3D::perspective`, a `Perspective`
with the `lens` it is seen through (its focal length, mm on a 35 mm camera, whose 36 mm of film, `FILM`, is the picture's width; 10 to
600 mm, checked in `Model::check`) and `on` or off (off, it keeps its lens), set by the `perspective` command, which makes the default 3D
view as `section_box` does; `View3D::lens` is the lens while it's on. The camera is `view3d::Camera` with `lens` set: the eye stands back from
the target along the view as far as makes `scale` true at the target (`Camera::eye_distance`, the focal length in px over the scale), so
orbit turns it about the target, pan carries both, zoom walks it in (a point on the plane through the target staying under the cursor),
`Camera::sized` keeps the eye where it stood as the picture or the lens changes, and `with_eye_elevation` raises or lowers it looking at the
same target from as far across the plan. `fit_from` fits a perspective with the eye as far back as puts a ball round what is shown inside
the picture's narrower side. `Camera::project` keeps "larger is nearer": in perspective `d² / a - d` for a point `a` mm in front of an eye
`d` from the target, as near as a parallel view's at the target and straight across the picture of a plane (it goes as `1 / a`), so the
rasterizer's barycentric depths stay exact, and `point_at` turns a pixel and its depth back into the model point (textures, the section
box's `Boxed`). What is less than `NEAR` (10 mm) in front of the eye is cut away: a triangle into the one or two its near part makes
(`Projector::in_front`, as weights of its corners, so a curve's lighting carries over), a line to its near part (`Camera::in_front`: edges in
wireframe, levels' marks, the section box's frame); a point behind the eye projects to no number. A face is lit on the side the eye is on
(`Camera::toward`), as the card's `front_facing` is, and how far a line may lie behind a surface and show is a pixel's worth where the
line is (`Camera::slack`). `Camera::along` takes, in perspective, the point on the axis nearest the line from the eye through the pointer,
so a dragged section box face stays under it. `render` of the 3D view goes through its lens, and `eye_elevation` puts the eye that high. A
sheet's 3D viewport stays parallel (its scale is paper's). The card draws perspective too: `View::perspective` gives the shader the
focal length, how far the eye is and a depth of `a + b / ahead`, 1 at `NEAR` and 0 past the far side of the mesh (a reversed depth, as
precise far off as near), with the same `NEAR` cut by the card's clipping; `Mesh::pick` cuts and projects as the processor does.
`picking_the_mesh_in_perspective_finds_what_the_cpu_picture_shows_from_afar_and_from_within` and
`the_card_draws_in_perspective_what_the_processor_does_from_afar_and_from_among_the_walls` compare them, from outside and with the eye
inside the house (`view3d::inside`).

A 3D view may have a **camera of its own**, as Revit's Camera tool makes one: `View3D::camera`, a `ViewCamera` holding the model
point its `eye` stands at and the `target` it looks at (both `[x, y, z]` mm), with the view's `perspective` on. The `camera` command
makes a new named view from an eye and a target (the eye never on the target, checked in `Model::check`), gives one to an existing
view (the default `{3D}` among them, made by name as `perspective` makes it), or, with a `view` and none of `eye`, `target` or
`lens`, reads one back (`null` eye and target for a view with no camera yet — reading makes nothing). A view that already has a
camera keeps the point a change leaves out, so `lens` alone or one point alone changes just that; a view without one needs both.
`view3d::Camera::at` builds the render camera from the
eye, target and lens, its azimuth and elevation the direction from the eye to the target and `scale` the focal length over the
distance, so `Camera::eye` is exactly the eye given; `view3d::camera_of` does the same for a view and a scale, for a sheet's 3D
viewport. On the desktop the Camera tool (View tab) clicks an eye then a target in a plan, each at a height over it from the Options
Bar, and opens the new view: `BimApp::active_3d` is the 3D view the 3D tab shows (a camera view by id, or none for the default),
`BimApp::open_3d` sets it (and resets the on-screen camera, so the view stands from its own camera), the Project Browser lists every
3D view under 3D Views. Properties (`camera.rs`, `BimApp::camera_properties`) is one panel bound to a view: the 3D tab passes the
view it shows, and a camera view picked on a plan passes the picked one, so both show the same Name, Eye, Target and Focal Length
and edit it the same way (`camera` for the camera, `modify` for the name). Graphics, phasing and the section box stay with the view
on screen (`graphic_view`), not with a camera view picked on a plan: its mark shows its camera, its project parameters and its
phase. Each 3D view is drawn, picked, fitted and capped as its own Visibility/Graphics say (`Look::of_3d_view`): `render` with a
camera view's name, and the 3D tab through `Orbit::show_view`, which carries the view to its scene, fit and cap jobs and makes the
mesh again when another view is shown (`view3d::scene_kept_in` keeps it only while that view looks as it did). A camera view
shows no Azimuth or Elevation: those
(`View3D::azimuth`, `View3D::elevation`) only frame a 3D view **without** a camera on a sheet (`sheet::framing`, `camera_of`), so a
view on a sheet whose view has a camera shows its name alone. A camera edit while its view is on screen drops the on-screen
camera (`Orbit::camera`), so the next frame stands the view from the model and the settled hand has nothing old to write back. A
camera view's mark is drawn on its level's plan
(`render::camera_mark`, the level from `Model::camera_level`): a symbol at its eye, a dashed line to what it looks at, pickable so a right
click opens the view (`Action::OpenView`) or a double click does. The mark is of the annotation category `camera`, Cameras in
Visibility/Graphics, as Revit's (`graphics::ANNOTATION`; `category_of` gives it to a `View3D` with a camera, while `Element::category`
stays `view3d`, which the lookup and the commands ask by): a plan hides it with the category, as an element (Hide in View, the
`graphics` command's `hide_elements`, `camera`/`cameras` in its `hide`) or for the moment (HH, HC, HI, IC), and then
neither draws nor picks it, nor snaps to it (`render::camera_at` asks the plan's `Look`); other plans of the level still show it.
`graphics::draws_in` is what every hide path asks of an element (whether views draw its `category_of`, not its `category()`) or of the
view's own section box.
A camera view selected alone in Modify shows the mark's interactive grips in the window: a square at the eye (`E`) and a
circle at the target (`T`) with the sight line highlighted, drawn as overlay (`BimApp::camera_grip_overlay`) and never in
`render::camera_mark`, `render::plan`, export or sheets. `render::camera_part_at` gives the visible camera part under a
pixel of the plan (the nearest eye/target node within 8 px first, target before eye on a tie, then the inner line within
5 px, leaving out cameras another level or `Look` hides); `render::camera_at` keeps its own body/lens/name hit for picking
and snapping. Dragging the `E` grip moves only `eye` in plan, dragging `T` moves only `target`, and dragging the line moves
both together, each keeping the heights `eye.z` and `target.z` (the camera stays on its level). On release the UI runs
one `move`: `move {"ids":[id],"by":[dx,dy],"end":"eye"|"target"}` moves one camera point (keeping the other point and every
projection field, never resetting `perspective`, `oblique` or `axonometric`), and the existing `move` without `end` moves
both points. A camera's body, lens and name start no drag; grip drags snap without the camera itself (`snap_without`),
Shift squares a node off the other point, and Escape or a quick click commits nothing. Orbiting, panning or zooming a camera view writes its eye and target back
once the hand and the wheel have let it be (`view3d` reads the on-screen `Camera::eye` back into the view), so leaving it and returning comes
back to where it was left. A camera moved elsewhere — its mark dragged on a plan, a command, undo — moves the view already showing
it: `Orbit::built` holds the camera the picture was built from, and a difference with the model's means the picture stands from the
model anew instead of its old camera being written back over the move; a floating window, drawn while the hand works in another
view, writes nothing.

**Parallel cameras and axonometric views (FORMAT 22).** A 3D view with a stored `camera` and `perspective.on == false` is drawn
parallel along its `eye` → `target` direction: `Camera::parallel_at` builds that camera, `placed_camera` returns it for
`(camera = Some, lens = None, …)` (scale from `parallel_frame.height` when present, otherwise 1.0 for the caller to fit), and
`perspective {on: false}` after `camera` keeps the direction (and pan/zoom) instead of falling back to `azimuth`/`elevation`.
`camera {…, parallel: true}` makes a parallel camera at once (`perspective.on = false`, `parallel: true` in its reply, keeping
the lens for a return to perspective); `perspective {on: true}` returns perspective and clears any oblique preset.
An `axonometric` preset keeps a stored `camera` but does not use it while the oblique or axonometric projection frames the view
(`View3D::active_camera` is `None` then): the camera keeps its mark on the plan in plan views, editing the projection never
loses its eye and target, and returning to perspective puts the view back in the same place. Parallel framing is cleared by
the preset, so the preset fits the visible content again.
`View3D::oblique` is `None`, `Military` or `Cavalier` (FORMAT 22: `axonometric` kinds; files of 21 have none, and
`Model::migrate` needs no step). `axonometric {view?, kind?, azimuth?, elevation?, angle?, scale?}` sets `isometric`
(`azimuth = -45°`, `elevation = atan(1/√2) ≈ 35.2643897°`), `free` (given angles, current ones where left out), `military` (plan
x-y true size rotated by `angle`, 45° unless set, z vertical scaled by `scale`, 1 unless set) or `cavalier` (front x-z true
size, depth +y at `angle` from horizontal, 45° unless set, scaled by `scale`, 1 unless set; 0.5 is a cabinet-like depth);
`angle` is -360° to 360°, `scale` 0 to 10, kept when switching between military and cavalier and cleared on leaving oblique.
The same values are editable in Properties as **Oblique Angle** and **Oblique Scale** (`oblique_angle`, `oblique_scale` on
`View3D`, omitted when default), where an oblique view shows those instead of the unused `azimuth`/`elevation`; a `modify` of
those fields updates the projection and refits the view. Without `kind` or angles it reads `kind`, `azimuth`, `elevation`,
`angle`, `scale`, `oblique`, `perspective` and `parallel` without changing the model. `Camera::axes` gives
oblique views their non-orthonormal `(back, right, up)` axes from the kind, angle and scale, `dual_axes` keeps the inverse basis so `Camera::project`,
`unproject`, `point_at`, `at_depth` and the ray methods (`on_plane`, `on_slope`, `on`) stay mutual inverses, and `Boxed` uses the
same inverse basis to cut triangles and pixels to the section box. `Look::shows` plus the section box (including a scope box
followed into `View3D::section_box`) bound `visible_extent` and the clipped framing points: `camera_in` and `camera_of` fit only
visible clipped geometry (falling back to the whole model when nothing is visible), and on a sheet a parallel or oblique view is
centred on that visible content at the sheet's scale `k = DENSITY / scale`, so `sheet::framing`/`size`/`corners`, `place`,
`default_scale`/`free_spot` and PDF/PNG/SVG exports shrink to the section box plus `ROOM` instead of the whole model.
`render` and the desktop's `Orbit` fit through the same `Scene::fit_from`/`fit_from_target` (respecting the view's camera,
oblique preset and clipped look; a parallel camera without a stored frame keeps its target), and `Orbit::built` also notices
changes of oblique preset and angles. Panning or zooming a parallel camera or oblique view writes its `parallel_frame`
(`target`, `height`) back; the direction stays the camera's or the preset's. The ViewCube menu offers Isometric, Military,
Cavalier and Free Axonometric (calling `axonometric`), and Properties shows the current projection type and the editable Oblique
Angle/Scale. The ViewCube house itself is an orthonormal orientation indicator: an oblique projection's axes are not an
orthonormal camera, so its house turns by the view's ordinary azimuth/elevation rather than showing only the roof. The card projects
oblique axes through the same `right`/`up`/`back` dot products in `gpu.wgsl`, lighting with the processor's normalized light,
and cuts the same section box uniform in parallel and perspective; oblique meshes skip the screen-side culling in
`Mesh::visible_cut`. BCF keeps its perspective and orthographic cameras; an orthographic viewpoint imports as
`parallel_frame` and now frames through `camera_of`, while an oblique view exports as the nearest orthographic parallel camera
by its `azimuth`/`elevation`.


The 3D view is drawn on the graphics card where there is one ([where this is going](../3d-acceleration-plan.md): no limit on size) (File > Settings > Performance turns it off: `BimApp::card`, `settings.json`'s
`gpu_3d`). `view3d::gpu::Mesh` is the triangles a view shows as f32 vertices relative to the middle of what is drawn (millimetres far
from the origin would overflow f32), each with its colour, normal, face normal, plane, element and texture; the textures' mip levels as
words (`Skin`; `Mesh::lookups` gives the level a zoom looks up, as `Sampler::level_for` does); and a bounding volume hierarchy built on
the view worker before the first pick. The first card upload runs on a worker too; the view waits with progress until the scene and
upload are both ready. Zoom to Fit and Home fit on a worker. Surfaces seen through come after the opaque ones (`Mesh::clear_from`), each element's transparency in its `Owner` (an element whose layers differ in transparency has an `Owner` for each).
A component is held once for each shape and placed for each copy (`Mesh::shapes`, `shape_vertices`, `instances`): the scene notes which
runs of its triangles are a family shape placed to the last bit (`Scene::placements`, from `component_geometry::SharedComponents`), and the
mesh draws a copy from its shape when every triangle has the colour, texture, face, curved normals and transparency that the shape's first
copy has. A round run (a pipe, a conduit) is a copy too: `runs::Geom::tube` is `runs::unit_tube` placed by `Geom::tube_place`, its line
along the tube's x and its radius along y and z, so one tube for each material serves every round run. A copy's place is a point and three
axes square to each other (`ComponentInstance`: a component's turned, a tube's stretched), and a normal goes along each axis by its share
over the axis's length squared, which keeps it square to a stretched surface. A painted copy, or one the view colours or makes see-through
on its own, is drawn from its own triangles. Each copy's plane numbers
are the scene's (`instance_planes`, read by `vs_instanced`), because the scene numbers planes across the whole model and an edge is
drawn where the number changes. A shape's opaque triangles come first and those seen through after (`Shape::clear_from`, drawn by
`vs_instanced_clear` with the copy's `clear_owner`). A pick goes through a hierarchy of triangles and copies, then the copy's shape's own,
each box placed as the copy is, and it tests the triangles the scene holds, so ties go to the first in the scene as before. `Mesh::flat` is
the mesh with no shapes, and `copies_placed_draw_the_pixels_of_their_own_triangles_and_tubes_of_their_runs` holds the two pictures equal, byte for byte.
A frame draws only what can reach its picture (`Mesh::visible`). The triangles drawn of their own come in runs (`Mesh::groups`: at most
1,024 triangles and a sixteenth of the mesh's width, never across `clear_from`), and each copy stands on its own. Each is tested as a sphere
against the six sides of the clip volume, padded for the card's f32, after a coarse grid of cells has settled what lies wholly in view or
wholly out. What is left out lies past one side, so it can't reach a pixel; what is drawn keeps its order, since a tie between touching
faces goes to the first drawn. So the picture is the same to the pixel. The card draws the runs of triangles (joined across gaps of up to
2,048, which draw nothing in view) and gathers the copies a view sees, in their order, into one buffer (`Uploaded::seen`), one draw a shape.
`groups_hold_what_is_drawn_in_order_and_a_view_leaves_out_only_what_it_cannot_see` (core) and
`leaving_out_what_the_view_cannot_see_draws_the_same_pixels` (the card, byte for byte against drawing all of it) hold it.
A frame draws at most a budget of triangles (`FRAME_TRIANGLES`, `Mesh::cost`). Past it, while the camera moves, it draws the nearest within
the budget (`Mesh::nearest_first`) and a grey box for each of the rest; when the camera stops, the next frames draw the exact picture a part at
a time into the same targets, and the post pass runs only when it is whole, so the settled picture is the one drawn in one go. `Gpu::draw`
says whether it drew the exact picture, and the 3D view asks for frames until it has
(`past_a_frame_s_budget_the_view_stands_in_while_moving_and_settles_on_the_exact_picture`).
After an edit the 3D view's worker brings the last scene up to date (`Scene::update`, `view3d/update.rs`) instead of making it whole: the
triangles of what the edit touched are made again, with what points at it either way, what touches it (its box grown a little) and, for a
wall, the walls whose location lines come within the thickest wall of it, round after round from each element that came out otherwise;
every other element's run of triangles (`Scene::spans`), planes, faces and normals is kept. A plane is numbered against the planes the
scene found before (`PlaneTable`), a curve by its element alone (`local_curves`), a copy by the shape its key names (`ShapeKey`). An edit
of the library or the project's settings, or one that touches a quarter of the elements, is the whole scene again. `Scene::new` stays the
whole computation, and `a_scene_brought_up_to_date_by_an_edit_is_the_scene_made_whole` and
`random_edits_of_a_tower_bring_its_scene_up_to_date_as_made_whole` hold the update to it: the same triangles, planes shared alike, the
same copies and the same picture.
`Mesh::new` refuses only what the machine can't hold, with a reason, never for what a view shows or its size (a scan's points are `Mesh::dots`, in the opaque surfaces' targets and depth under their own plane number, which the post pass draws no edge at; hidden line is the same passes, surfaces and ground paper: `Mesh::lines`, `Gpu::swapped_ink`; wireframe has no surfaces, only `Mesh::wires`, each a line whose pixels `fs_wire` finds by the steps `wire_pixels` takes, and `Mesh::pick` finds the last drawn within two pixels, tinted ones last): `Gpu::upload` puts it in as many buffers as it takes (`limits_for` asks for the adapter's own limits; a card that runs out holds fewer of its triangles of their own, a wireframe's lines and a scan's points at once, letting go and bringing back as views want them: `Gpu::card_bytes`, `Uploaded::bring_in`, [the 3D plan](../3d-acceleration-plan.md); a change of the section box alone keeps the mesh, and so does one of what neither the scene nor the mesh reads, a camera view's
camera written back or a 3D dimension: `Orbit::keep_for_a_new_box`, `view3d::scene_kept`), and the processor draws those as before, and sections and sheets always. `Mesh::pick` is `Image::pick` without a picture: the
same projection and barycentric test for triangles (the nearest seen through where it is nearer than the nearest opaque one), and for levels the same `LevelMarks` that `Scene::picture` draws (`level_marks`: one
definition of a level's lines and head). The desktop's `gpu.rs` and `gpu.wgsl` draw it in passes into a texture egui shows like the
processor's picture: the opaque surfaces (lit as `picture` lights them, textured as `Sampler::at` looks up), those seen through (the
nearest in front of the opaque depth, with their own planes, owners and depths), then an edge in each layer wherever the plane changes between a pixel and the one
to its right or below, and across all of a surface only two pixels across between others (`view3d::edge_at`, `gpu.wgsl`'s `sliver`: a
face seen nearly edge on, a door leaf's top under its head, would otherwise show its colour between its two lines a pixel here and there, a
broken line), else the surface tinted halfway where selected. The nearest translucent surface's edges and silhouette blend over the
opaque picture at the surface's opacity, including the part of a stroke just outside the surface. There the stroke takes its colour
and opacity from a visible neighbour without covering a nearer opaque object or changing what a click picks. The levels' lines draw
where nothing opaque nearer hides them. What changes between pictures is the camera and the lines; the owners' tints and the textures'
lookups are written again only when they change. A change to how
the processor shades, draws an edge or marks a level goes in the shader too: `the_card_draws_what_the_processor_does` and the core's
`picking_the_mesh_finds_what_the_cpu_picture_shows` compare them (and, seen through,
`the_card_draws_what_the_view_sees_through_as_the_processor_does` and `picking_through_what_the_view_sees_through_finds_what_the_cpu_picture_shows`), and skip on a machine with no graphics adapter. The card is for Vulkan, Metal and DirectX 12: on OpenGL wgpu panics in the shader compiler for what the shaders read (a depth texture; buffers in a vertex shader), so `Gpu::new` refuses it, and puts whatever else a compiler stops at under `catch_unwind`.
The card is made the first time it is wanted (`Card::ready`: compiling its shaders is not a start's cost), and one that can't be made says why on the Performance page.
A device error is caught
in the card's own error scopes, never left to wgpu's handler (which ends the program), and hands the view to the processor for good.

A graphics driver reset can leave draws and uploads returning success with blank output. The window and its section workers
share one device-loss callback. It requests a repaint so even a stationary 3D view switches to CPU rendering and picking.
BIMCraft retires the lost renderer for the session and keeps the reason on the Performance page. The window itself draws
through the same device, so the status bar asks the user to restart BIMCraft to restore the 3D view.

In the interactive project and Family Editor 3D views, visible component curves gain detail after the
camera has been still for 200 ms. Each component uses a power-of-two tolerance based on its
apparent size. In perspective this lets nearby copies show smoother curves than distant copies.
The current picture stays available while a worker builds the replacement. The processor and
graphics card pick from the geometry they display, and section box fills follow the same chord
bands. Edits carry the bands of surviving components forward. Export and sheet scenes use the
default chord tolerance.

A 3D view's **Graphic Display Options** (Revit's GD) are `View3D::display`, a `view3d::DisplayOptions`: `edges` (on unless turned
off; only Shaded leaves them out, as Hidden Line and Wireframe always draw them), `silhouette` (an outline that many px wide, 0 to
`MAX_SILHOUETTE`, 10, checked in `Model::check`; 0 for none) and `ambient_shadows` (off unless turned on), set by the
`graphic_display_options` command (GD; it makes the default 3D view as `section_box` does, keeps what is left out, and with
nothing given reads them back). `Look::of` carries them (`Look::display`), so the desktop, a sheet's 3D viewport and `render`
draw them alike; a section's picture ignores them. Both come off the opaque depth the rasterizer already has, before a scan's
dots are in it, in nearness as `Camera::project` gives it, measured in pixels' worth (`Camera::slack`), so they read the
same parallel and in perspective. Ambient shadows (`view3d::ambient`) are a screen-space pass: for each pixel, the pixels
across from each other at eight offsets (`AMBIENT`, 4 to 12 px, four lines at two reaches); over a plane the depth runs
straight, so their mean is the pixel's own, and only where the surfaces round it rise toward the eye on both sides (a corner,
the foot of a wall on a floor) does it darken, by `AMBIENT_DARK` of its light at most; a neighbour more than `AMBIENT_REACH`
pixels' worth a pixel off in depth is something else, in front or behind, and counts for nothing, so nothing casts a halo. A
silhouette (`view3d::outlines`) is wherever two neighbouring pixels are one on a surface and one on nothing, or on different
planes `OUTLINE_GAP` (4) pixels' worth apart in depth: each pixel whose square `width + 1` across (from `width / 2` before it)
holds such a pair is drawn in the edge's colour, so a straight outline is exactly `width` px wide. The card does the same in
`fs_post` (`ambient`, `outlined`, `worth` in `gpu.wgsl`, the options in the globals' ninth vector, from `Mesh::display`), so
no pass is added: `the_card_draws_edges_silhouettes_and_ambient_shadows_as_the_processor_does` compares them. The card draws a
scan's points in the same pass as the surfaces, so a pixel a point covers is asked of no neighbour for a silhouette and counts as
nothing for ambient shadows, as the processor, which finds both before its points are drawn, has it: the two can differ only under
a point. Hidden Line on the card draws its edges whatever `edges` says, as the processor's does.

A 3D view's light (`view3d/light.rs`, `graphic_display_options`' `light`, the dialog's Lighting rows) comes from one of three
places. `"viewer"`, the default, is over the viewer's left shoulder and turns with the camera, as every view was lit before.
`{azimuth, altitude}` stands still on the building: degrees clockwise from project north and above the horizon, so it reads
against the plan and doesn't move when the site's angle to true north is set. `{date, time, utc_offset_minutes?}` is the sun at
the project's place (`sun.rs`, turned from true north to project north through the site's own conversion); each view has its
own date and time, so a sun study is several views side by side. Without an offset the clock is the place's longitude to the
nearest hour, never UTC, and the reply's `sun` says which was used; the dialog shows it beside the time (`UTC-3`). While the
sun is down, or the project has no place, the view is lit from the viewer and the dialog says why; the command refuses the sun
for a project with no place. `Light::lit` works the light out as `Lit` (the viewer's, or a vector), which `Look::lit` holds, so
anything kept by its look is kept by the vector. `Shade` is the one formula for the processor's picture, a section box's caps
and the card (`gpu.wgsl`'s `lit`, given the vector in the globals' `light`): 62% edge on, 100% square to the light, and under
a light in the model a face loses up to 10% as it turns its back, so two shaded walls at a corner are still two tones. The
light is one vector a frame: turning the camera rebuilds nothing, and neither does changing the light, since the card keeps its
mesh (`Look::same_but_light`) and is handed the light as it draws (`Gpu::light`). A section's picture and a family's 3D view keep the viewer's light. The desktop's dialog (`display.rs`) opens by GD and from the view control bar's Visual Style
menu, alike in both looks of the window, and runs the command on the 3D view on screen. Low-poly plants are never outlined
in Shaded ([planting](planting.md#low-poly-plants)).

Cast shadows (`view3d/shadow.rs`, `graphic_display_options`' `cast_shadows`, the dialog's Cast Shadows tick) darken a face
where something stands between it and the view's light. The scene's opaque triangles are drawn once from the light, depths
only (`ShadowMap`, made by the rasterizer the picture uses, through a parallel camera whose back is the light's vector), and a
pixel of the picture is in shadow where its point lies behind the map's depth. The point is where the pixel's ray meets its
triangle's plane, worked out in `f64`, not the picture's `f32` depth, so it is exact far from the camera; it is tested a
little out along the face's normal (0.4 of a texel square to the light, up to 2.3 edge on) with half a texel of depth to spare, which keeps a lit face from shading itself
without letting light in under an eave, and the nine texels round it, weighed by where the point lies in its own, soften the edge, which is smooth however near the
camera stands (`OUT_SQUARE`, `OUT_EDGE_ON` and `DEPTH_SPARE` are the numbers, named for a painter that samples the map
another way to read). In shadow a face shows what one turned
straight from the light shows, 52% (`Shade::shadowed`), so a shadow is as dark as the darkest wall, never darker, and a face turned from the
light is unchanged. Hidden Line shows one tone, 80% of the paper (`HIDDEN_LINE_TONE`), for a face in shadow and a face turned
from the light; Wireframe shows none. What casts is what the view shows that is less than half clear (`CLEAR`): glass casts
none, a wall the view makes 30% see-through still does. The map is fitted (`Scene::shadow_fit`, the camera and the texel any painter of the map draws through) to what casts that
is not ground (toposolids and toposurfaces receive, and cast where they fall inside it), inside the view's section box
(each face's box cut to it, since a wall the box cuts open has no corner inside), at 25 mm a texel up to 4,096 texels
a side and four million in all (a map is drawn again after each edit), when the texels grow instead (`ShadowMap::texel` says how coarse). Scans neither cast nor take a shadow. The map
depends on the scene, the light's vector and what the view shows (`Look::casts_as`: not its style, its display options or
its light), never on the camera or the picture's size, and a section box being dragged casts as the box before it did until its command runs (`Look::dragging_section_box`): the scene keeps two (`Scene::shadow_map`), so the window and a sheet
share one, turning the view makes none, and an edit makes one with the new scene. A command that makes a picture makes its scene too, as ever, so each picture of
a shadowed view through `render` or `export` pays for its map (about a second on a 20 storey tower). Hidden Line's tone does
not depend on how high the sun stands, which is what a shadow study on a sheet wants; Shaded's shadow is fainter the lower
the sun (71% of the open ground at 18 degrees, 55% at 60). The viewer's light casts nothing, since it
lights whatever is seen; with the tick on, the command's reply says whether shadows are cast now (`shadows_cast`) and what to
change when they aren't (`shadows_why_not`: the viewer's light, the sun down, a project with no place), and ticking Cast
Shadows in the dialog under the viewer's light stands the light still where it was (`Light::fixed_from`) and says so. A section's and an elevation's pictures cast none.

The card casts the same shadows from the same map: it holds the map's depths in a buffer (`gpu.rs`'s `Cast`, sent once a
map, 4 bytes a texel) and the opaque surfaces' shader (`cast_lit` and `cast_leaves` in `gpu.wgsl`) places a point by the
map's `Frame` and weighs the nine texels as `ShadowMap::lit` does, so the two pictures differ only by `f32` at a shadow's
edge; hidden line's tone goes to the picture's pass beside the colour. The card draws no pass from the light: it holds only
what the camera sees of a big mesh, and a map from part of it would lose the shadows of what is out of sight. The worker
that makes a scene and its mesh makes the map with them (`orbit.rs`'s `cast_by`), so the interface's thread only hands the
card what is kept: a turn of the camera sends nothing, a change of light or of the Cast Shadows tick keeps the mesh
(`Look::same_but_light`) and brings another map, and an edit drawn as a patch over the mesh has a map of its own (`Scene::shadow_map_over`), which goes when the patch
does: the scene's own map (made and kept first where the scene has none for this light), its depths copied and drawn again
only in the rectangle round the elements that cast otherwise than before, through the map's camera moved by whole texels
(`touch_shadow_map`; a patch makes again what touches the edit too, most of it as it was, so only an element whose casting
triangles differ counts). An edit that changes nothing that casts has the scene's own map, the same `Arc`, and the card
is sent nothing; one that reaches past the map or over half of it has a map made whole (`ShadowMap::drawn` says how many
texels were drawn). The processor's own picture after an edit (`update.rs`) still makes its map whole.

The 3D scene can be exported as glTF 2.0 binary, for Blender and other viewers (`gltf.rs`: `save` to a `.glb`, which the CLI's `--save` and
`convert` and the MCP server reach too, and File > Export > 3D Scene as glTF in both profiles). It writes the triangles of `Scene::facets`,
the ones the processor's picture and the card's mesh are made of, as the default 3D view shows them (`Look::of_3d`): its phase and phase
filter, its design options, what Visibility/Graphics hides, and the colours and transparency it paints, linked models included
(`extras.linked`). A section box on that view is not applied, the whole of each element shown is written, and neither are textures, edges,
levels, point clouds or the camera. There is a node and a mesh for each element, the node named by the element's id with its `id`, `guid`
and `category` in `extras`, and a primitive in the mesh for each colour the element is shaded in (a compound wall has one for each layer).
A primitive's material is the scene's sRGB colour in linear light, as glTF's base colour is, blended with alpha `1 - clearness` where the view
sees through the surface (a mass is, by default), and always double sided, as the scene draws both sides of every surface. Positions are in
metres, turned and not mirrored: east stays x, up becomes y and north becomes -z, so the winding is kept. Curved surfaces keep their smooth
normals, vertices that agree in position and normal are shared within a primitive, and a triangle with no area is left out. A scene past
`gltf::MAX_TRIS` (the card's limit) is refused with how many triangles there are, and an empty one with what to show. The tests read the
chunks back (header, lengths, alignment, the JSON, a box's bounds and volume); the Khronos validator (`npm i gltf-validator`, then
`validateBytes`) reports no errors, warnings or hints on the sample house and on the 20-storey tower of `run --highrise`.

The 3D view works round what is under the cursor, on both painters. What a pick finds has a point: `view3d::Surface` is the
element, the model point where the line of sight through the pixel meets the surface the picture shows there, and its normal turned
toward the camera. The processor's picture finds it from the triangle its pixel holds (`Scene::surface_in`), the card's mesh from
the triangle its pick finds (`Mesh::surface`), and on a level's mark it is the level's plane; `orbit.rs`'s `Picker::surface` asks
whichever drew the picture on screen. A drag orbits round the surface's point under the pointer where it began
(`Camera::orbit_about` turns the whole camera about it, so the point keeps its pixel, in perspective too), round the target where
nothing is; the wheel zooms toward it (`Camera::zoom_about` closes the target and the eye in on it), and with nothing under the
cursor zooms about the cursor as before. `the_surface_under_a_pixel_is_the_same_through_the_mesh_as_the_picture_and_an_orbit_or_a_zoom_about_it_keeps_it_there`
checks the two painters agree, and `tests/working3d.rs` drives it in both profiles, on the card where the machine has one.

The 3D view's tools draw on a **work plane**, as Revit's (`workplane.rs`): `work_plane` takes the surface under the cursor and,
for a face that is level and turned up (a floor's top, a flat roof's, a level's plane), gives the level its points go on (the face's
element's own level, a level's plane that level, else the highest level at or below it) and the offset over it, to the micron;
with nothing under the cursor, the lowest level's plane, the ground. A face that isn't level, or is turned down, gives none, and
the status line says what the tool draws on. Every drawing tool takes its points so in the 3D view (`orbit.rs`'s `aim`), and each
point snaps as its level's plan snaps (`snap3d`: `snap::snap` on the plane's level, from the points the tool has picked, Shift squaring
the step, within the snap's points as the plane is foreshortened there; else the nearest 10 mm). The Wall tool (WA): the first
point's plane holds for the rest of the chain, whatever the cursor passes over, and each wall goes through `place` as in a plan, with
`base_offset` from `Orbit::wall_base`, which `wall_params` reads while the 3D view places a point. A run's tool (beams, wall footings,
pipes, ducts, conduits, cable trays, wires, conductors, cabling) takes each end on the face it is clicked on, so a run from a floor's
top to a wall's or a column's top climbs (`place_run_lifted`: `offset` and `end_offset` over the start's level, the Options Bar's
offset over each): that is a brace; where nothing is under the cursor, its end stays on its start's plane. Column (CL), Structural
Column and Isolated Footing stand on the face (`place_column`, `place_stand_lifted`: `base_offset`, or a footing's top `offset`, its
height over the level), and Component (CM) and the MEP fixtures run `component` with that level and offset. `Orbit::plane` keeps the
last point clicked and its plane, which a chain or a run's end takes only while it is the tool's own point before. The point under the
cursor is drawn as a plan's snap, naming what it snapped to (a free point: Nearest, of the element whose face it is), with the wall
or run from the point before and its length. Where neither a level face nor the ground meets the line of sight, the tool says what
it needs (`needs_face`, by the tool's title). Floor and Ceiling sketch on the view's work plane (below), which may be set on a level
face picked on the model.

A level's own plan is the level (its `view_range`, `crop` and `graphics` are the level's); every other plan of it is an `Element::PlanView`
(Revit's Duplicate View: `duplicate_view`). A plan has a key: the level's id, or a plan view's. `Model::plan_level` says
which level a key shows, and everything that draws or measures the model takes that level (`draw_plan`, `plan_shows`, the canvas's tools), while
what is the view's own takes the key: its graphics (`graphics_of`), view range (`view_range_of`, which a template may control), crop (`crop_of`)
and annotation. Annotation says which view it is in: a note or a spot elevation by `view`, a dimension or a tag by an optional `view` beside its
`level` or its host (none: the level's own plan), and `Model::annotation_in` asks whether a plan draws it. A command that takes a `level` takes a
plan view too (`plan_param`): what is built stands on its level, what is dimensioned or tagged is in the view; a tag and a dimension take a
detail (callout) of a plan there too, and are in it (`annotation_plan_param`).

A level's ceiling plan and each plan view's are drawings of the same key, so a plan's annotation (a dimension, a tag, a note, a spot, a
detail line, a filled region) says which of the two it is in: `ceiling` (issue 681). The commands that make one take `ceiling: true`
(refused outside a level's plan or a plan view), `Model::annotation_in(e, key, up)` asks of the floor plan or, `up`, the ceiling plan, and
`draw_plan` draws each plan's own; Tag All counts the tags of the plan it tags in. The desktop's `BimApp::exec` adds `ceiling` to every
annotation command (`CEILING_ANNOTATION`) run while a ceiling plan is on screen, so no tool can forget it. A detail group or a repeating
detail isn't placed in a ceiling plan (its members are the floor plan's): the commands refuse `ceiling`, and `Model::check` refuses a detail
group holding a ceiling plan's annotation. A snap doesn't know which of the two drawings it is asked in, and takes the annotation of both. A dependent view (`parent`) follows
its parent's view range and graphics (`plan_source`; `graphics`, `scale`, `detail` and `visual_style` refuse it, naming the parent), has a crop
of its own and draws its parent's annotation as well as its own. Deleting a view deletes what is annotated in it and its dependents; a level
takes its plan views with it. A project that has none writes the same file as before. A plan's own name, lettered at its bottom left, is in the drawings that make an image (`plan`, `ceiling_plan`: `titled`), not in the window's (`draw`, `draw_ceiling`) or a sheet's (`draw_at`), where the tab and the viewport's title say it. The desktop: View > Duplicate View, DP, and the Project
Browser's right-click, which also has Delete for a plan view; `Sheet::Plan` and `Sheet::Ceiling` hold the key.

Sections also accept plain `duplicate_view` (the default mode): **Project Browser > right-click a section > Duplicate**.
The copy opens as an independent `Element::Section` with a new id and GUID and a unique default name (`<view> Copy 1`), or
the supplied `name`. Its cut line, far clip depth, crop, graphics (including scale, detail and any assigned template) and
underlay start as the source's. Rename and view edits affect the copy alone; template-controlled settings still follow the
assigned template. The Browser opens the copy as `Sheet::Section`, even from a plan or ceiling plan. **Duplicate with Detailing**
(`mode: "detailing"`) also copies the source view's annotations in the same undo step. Copied annotations get their own IDs and
GUIDs. A copied dimension refers to the copied detail lines or to the shared model geometry it measures. Plain duplication
leaves the annotations in the source. Duplication of sheets remains unsupported.

A 3D view is duplicated too (`duplicate_view` with a 3D view, `{3D}` or `3D` for the default one, which needn't have been
made and isn't made by it): a new `Element::View3D` with the source's camera, projection, section box, graphics, display
options, background and work plane, named `<view> Copy 1` or as `name` says. `detailing` copies its 3D dimensions as the copy's
own; `dependent` is refused. `seen` stands the copy where the source is looked at from rather than where it is stored: `{eye,
target}` in perspective, which become its camera, or `{azimuth, elevation, target, height}` for a parallel view, which become its
angles and its `parallel_frame` (a parallel camera is turned about the target, as far from it as it stood; a parallel view
given `{eye, target}` takes them as its parallel camera; a `seen` with both an eye and angles is refused). That matters for
the default view, which stores none of a hand's orbit: the window passes its on-screen camera (`BimApp::duplicate_3d`), so
**Project Browser > right-click a 3D view > Duplicate** (or Duplicate with Detailing), the View tab's Duplicate View and DP with
the 3D view on screen all give a view that opens as the source was left, a saved viewpoint. The copy opens in the 3D tab.

Elevations support plain **Duplicate** from their Project Browser right-click menu, or `duplicate_view` with the elevation's
name or id and `mode: "duplicate"` (the default). The copy opens as an elevation under Elevations, named `<view> Copy 1`
(or the next unused number); the command also accepts `name`. It has a new id and GUID and retains the source's direction,
line, reference, mark, far clip depth, crop, scale, detail level, graphics, assigned view template and underlay. Its name and
view settings can be edited independently; template-controlled settings still follow the assigned template. Both views
show the same building model, and the copy and its settings survive saving and reopening the project. Plain duplication
leaves view-specific annotations, including text and detail lines, in the source. **Duplicate with Detailing** copies
the elevation's annotations as it does for sections. **Duplicate as Dependent** applies to plans. View > Duplicate
View and DP stay with plans and the 3D view.
`Element::Elevation` holds its own `Section` settings and opens through `Sheet::Section`; the existing file format stores it.

### Duplicating a view

**Advanced Duplicate…**, on a view's right-click menu in the Project Browser and in View > Duplicate View, asks what the copy takes
along, each a tick: dimensions, tags, other annotations, the graphic overrides of single elements (and the view's Linework), the
elements hidden one by one, and the view settings. It runs `duplicate_view {view, include: {dimensions, tags, annotations, overrides,
hidden, settings}}` (`duplicate.rs`, `Include`); a key not given is as `mode` has it, so `detailing` with `include: {tags: false}` is all
but the tags. Without `settings` the copy is set as a new view is (no template, categories, filters, phase, scale, crop, view range or
underlay of the source's; a 3D view no section box), but is still the same view of the model: a section keeps its line and depth, a 3D
view its camera, a drafting view its scale. A detail group comes whole, and what measures or names annotation that stays behind (a
dimension between detail lines not copied) stays too, counted in the reply's `left_out`. What the source's graphics say of its own
annotation is said of the copies (`follow_copies`). The window's box (`crates/ui-egui/src/duplicate.rs`) keeps its last ticks while the
app runs. A dependent view and a schedule take no `include`.

### Copying graphic overrides

**Copy Graphic Overrides** and **Paste Graphic Overrides**, under Override on the right-click menu, draw the elements selected as
another is drawn: the override one element has in the view on screen is kept by the window (`BimApp::overrides_held`) and given to
the selection in the view it is pasted in, in place of what each had there. It runs `match_overrides {view, from | override, from_view?,
to}` (`commands/overrides.rs`). Whether a view hides an element is never copied: one hidden stays hidden and one shown stays shown.
A grid's `heads` go to grids alone and a scan's colours to scans; a group takes it as its members do. An element with no override
copied takes those of others away.

**Copy View's Graphic Overrides** and **Paste View's Graphic Overrides** do it for a whole view: from the right-click menu of a view
in the Project Browser, or of the canvas with nothing selected. Copying keeps which view it was (`BimApp::view_overrides_held`), and
pasting gives every override that view has of single elements then to the view clicked, or to all the views picked with it. It runs
`copy_view_overrides {from, to: [view, …], hidden?}`. An override replaces the one the other view has of the same element and leaves
those of other elements; another view's annotation is left out, and hidden elements go along only with `hidden: true`.

Fill patterns, filled region types and filled regions (`fills.rs`) follow line patterns and styles. A `FillPattern` is
families of parallel lines as a PAT file has them (`HatchLine`: an angle, an origin, a spacing across, a shift along, and
dashes, a space negative and a dot 0), drafting (mm on paper, so the same at any scale) or model (mm in the building); no
lines, it fills solid. `fills::strokes` lays a pattern over any outlines with holes (inside an odd number of rings), each line
cut to the view's window (what lies past it is never counted or drawn), and gives up rather than draw past a cap: more than
50,000 strokes, or more work than `fills::MAX_WORK` (a line tried against every edge, a dash stepped over), which bounds a
dense pattern over an outline of thousands of corners and dots a twentieth of a millimetre apart. A pattern that gives up draws
none of its lines and says so in `Drawing::notes` (`the fill pattern of element 100012 has more lines than a view can hold at
this scale`), which the `render` command returns as `notes` for plans and sheets; a front end can show them. `FillPattern::check`
wants a dash (a dot, 0, is one), a space and a pattern at least `MIN_SPACING` long in a family's dashes, so a list of spaces
only draws nothing and never trips a cap. `render::filled_region` draws a region's
masking (paper), its background and its foreground pattern, then its boundary's sketch lines, each in its own line style
(`SketchLine::style`, a library reference as the region's is) else the region's, or not at all (`invisible`, or a region
of invisible lines with none of its own); in sketch mode the Options Bar's Line Style is what the lines drawn take, and the
lines picked take it at once. A plan draws its regions after the model and before the annotation, in a loop of their own (sections
and sheets likewise), so a masking region hides the walls under it but not the note on it. A `FilledRegion` is annotation of
its view (`Model::annotation_plan`, so a duplicated plan has its own) and its sketch is a `sketch::SketchLine` list, solved
when drawn, any number of outlines; Edit Boundary edits it as any other. Patterns and region types are library entries,
renamed with their references (a type follows its patterns, a region its type and line style) and refused deleted while
used. The desktop has Annotate > Region (Filled Region, FR, and Masking Region, sketch mode with the type and the line style
in the Options Bar), Properties (the Type Selector above the instance fields, Line Style with invisible lines), and Manage >
Annotation Settings > Fill Patterns (`fillpatterns.rs`: the patterns as one draft, each a name, drafting or model and a
swatch; one of whole lines (Simple Lines, `FillPattern::whole_lines`) edited line by line with Edit Lines (an angle, an origin
and a spacing each: a shift only staggers dashes, and dashed patterns are drawn and made with Custom), one made of lines
redefined from lines (Redefine, as wide as Edit Lines), any other (dashed, imported or a starter's) kept as it came, and Import and Export of PAT files at the right, Replace imported by same name saying what an import does
with a name the list has; region types are edited from a region with Edit Type, on the same draft).

Manage > Annotation Settings > Text Types (`texttypes.rs`) is the project's text types in one dialog: the scrolling list
pinned to 2.5mm, 3.5mm and 5mm first and then alphabetical, showing each type's actual font (Drawn with: where the font is
stood in for), size, used-by count and a `(standard)` mark for a type the technical standard owns; selecting one shows its
properties on the right in the shared `notes::text_type_fields` form (Color, Border Line Weight, Background, Show Border, Leader/Border
Offset, Text Font with Search fonts and the fallback hint, Text Size, Bold, Italic, Underline, Width Factor) and a Sample
preview drawn through the core's layout and glyph outlines with Latin and Cyrillic in both cases, digits, `mm` and `m²`, and
the border when Show Border is on. New…, Duplicate…, Rename… and Delete run `text_type` (the names checked in the dialog for
blank, too long, control characters or a taken name; a refusal is said in the dialog), while OK and Apply send the edited
type's fields as one command and Cancel/Esc/the close button drop the draft. While fields are unapplied, switching rows and the
structural actions are disabled so nothing is lost unseen. Under a built-in standard the dialog says `Built-in — read-only`,
disables the fields and New/Duplicate/Rename/Delete, and offers `Duplicate Standard…` (`custom_standard` from the project's
settings), after which the copy is editable. Text Type Properties (`notes.rs`) remains the Edit Type dialog of a note and of
an annotation family's own text types, sharing the same fields.

A line pattern is made of lines drawn too (`lines::make`, the `make_line_pattern` command): the detail lines picked, all of one
view, read along the line between two points, which is one repeat. What each covers of it is a dash (pieces that overlap are one,
what runs past the repeat is cut off), one shorter than `DOT_BELOW` (0.25 mm) on paper is a dot at its middle, and the gaps are
the spaces; the pattern starts with its first dash or dot, the space before it at its end, and its lengths are the drawing's on
paper at the view's scale. A line more than 2% of the repeat off it is refused, as is a repeat the lines cover whole. On the desktop, Line Styles > Patterns > From Drawn Lines takes the detail lines selected before the dialog opened
(`lines::make::from_drawn`: the repeat runs from one end of them to the other, closing with the mean of the gaps drawn) and
opens the pattern creator on the result, to adjust before saving.

A custom pattern is made of lines drawn, as pyRevit's Make Pattern makes one (`fills::make`, the `make_fill_pattern` command):
the detail lines picked, all of one view, cut to the rectangle between two corners (the tile), each a family that runs on into the
next tiles' copies of itself. A line repeats only at a slope `(i W, j H)` of whole tiles (`i`, `j` at most `MAX_STEPS`, 48), so one
drawn at another is turned to the simplest such slope within `TURN` (0.25°), else the nearest; its family's dashes are its length
and a space to the repeat `L = |(i W, j H)|`, its lines `W H / L` apart, each shifted along by the lattice's other vector
`(c W, d H)`, `i d - j c = 1` (Euclid's). A line on the tile's edge and its copy on the opposite one are one family; curves go as
their drawn points' chords. A model pattern is as drawn; a drafting one is the drawing on paper at the view's scale, which the
pattern keeps (`FillPattern::drawn`, saved with it): turned from one to the other (the dialog's Type, or `fill_pattern`'s `target`
without `lines`), it is rescaled (`retargeted`), and the dialog offers Redefine for it where a simple one has Edit Lines, which
picks the lines and corners again and keeps its name and type. A pattern holds at most `MAX_FAMILIES`
(256) families. In the desktop, New Pattern > Custom hides the dialog while the lines are picked as anything is (Enter, or the
right-click menu's Finish), then the corners (`Tool::PatternCorner`), and brings it back with the pattern previewed: OK, Pick
Again, Cancel. Esc, another tool or another view brings the dialog back. `pat.rs` reads and writes PAT files (`;%UNITS`,
`;%TYPE`, a negative offset stepping the other way; a pattern that can't be one left out with why) for the dialog and for the
`import_fill_patterns` and `export_fill_patterns` commands. A PAT file is hostile input: `read` stops after `MAX_PATTERNS`
(2,000) patterns and counts the rest, `Read::left_out` names the first `MAX_LEFT_OUT` (100) with `left_out_count` for all, a line
is cut at 22 fields and a bad one is echoed to 40 letters, a family whose dashes are all spaces is left out, and a file over
`MAX_TEXT` (16 MiB) is refused unread. A byte that isn't UTF-8 is read as the Latin-1 letter with its number, which is right
for accents and not for Windows-1252's punctuation at 0x80 to 0x9F. The description after a pattern's name isn't kept. The
`import_fill_patterns` command takes the file's `text` up to that size too (a name is limited to 256 letters, a file isn't) and
replies with the first 100 `left_out` and `left_out_count`.

Edit Type opens a region's Type Properties from either a selected region or an active sketch: select a type, create a
new one, duplicate one with its settings, or rename it. Foreground and background each have their own pattern (including
None) and color; masking controls whether paper hides geometry underneath. The combined preview shows both layers and
a sample line behind them, so masking can be checked before applying. The Patterns tab edits and creates patterns in
the same draft. Apply and OK update definitions and the selected instances in one transaction; a type edit affects every
region of that type, a duplicate is assigned only to the selected instances or the active sketch, and Cancel discards
unapplied work. Duplicate or blank names are refused without replacing another definition. Renames preserve library
identity and update the active sketch's type reference. The palette's Type Selector and Edit Type use the same region
types as the Options Bar.

The instance parameter grid has no second Region Type field: the Type Selector is the type control. Non-masking regions
replace model backgrounds while retaining visible cut outlines, cut foreground patterns (including solid foregrounds),
and projected model lines. `render/regions.rs` finds the drawing's ink once (the model layer's lines and patterns, less what a
later fill covers, so a low wall hidden by a cut wall does not reappear; and a section's or elevation's hidden-line picture as
runs of its pixels, which is all the ink an elevation has) and gives each region the part of it in its area: the outline less
its holes, inside an odd number of rings, less the masking regions drawn before it. A line is kept where it lies in the area or
within half its stroke of it (its pen's width as it will draw, from the owner's object style while the pen is not set yet), so a
region edge sketched on a wall face keeps the whole face; Visibility/Graphics weights wider than the object style's are not
allowed for. Lines are cut by the rings and the masks as they are, never by boolean operations on polygons (which are cubic in
the corners an outline can have): only the model's filled patterns are, by the pieces of the area they reach. The pieces of a
polyline that meet stay one line, so its corners keep their joins, and a dashed line's dashes stay where they were (the dashes of
the cycle a piece begins in are solid lines of their own). A section's ink belongs to the region that keeps it (`Part::Pattern`),
so a sheet's viewport, which keeps what an element owns, has it. A caller that has the section's picture (the desktop's, a sheet's,
`section_png`'s) hands it in (`render::section_over`, `section_at_over`), at the view's size or a multiple of it (a screen with more
pixels to the point), and the ink is the picture's own pixels, as runs: a row of a pixel's height, and a run of up to two pixels
that sits on one of the row above (the edge of a tall wall) joined to it as one vertical line, so 200 walls 20 m tall at 4000 x 2600
px are some hundreds of lines and not a million runs. A picture of more than 250,000 runs (noise, not drawings) keeps the first
250,000 and the drawing's `notes` say the ink of the last rows is under the region. `render::section` draws a picture of its own
when a non-masking region wants one, which costs what the picture does, every call. Masking still hides the model; detail annotation remains above the
region. The same display list feeds the desktop, PNG, SVG and sheet viewports.

Limits, kept as Revit has them or not yet built: a non-masking region with a solid background hides a room's tag text while its outlines
stay (Revit keeps room tags above filled regions: not verified); grids, levels and room fills are drawn before the regions, so a masking
region hides them; a region is over the model and under the annotation, in the order of its id, until `arrange` (Bring to Front,
Send to Back, Bring Forward, Send Backward: [detail items](detail-items.md#draw-order)) puts a view's detail elements in an order; Move and Rotate carry a region's or a floor's model pattern with it (`pattern_origin`), where Revit may leave a model pattern fixed in
the building, and Align moves it; a filled region drawn on a sheet itself is plain annotation over the viewports, so a solid one hides
what lies under it (Revit has no regions on sheets).

Sketch snapping (`snap::in_sketch`) combines the visible model's wall faces and slab edges, detail lines and existing
region boundaries in the active view, and the draft's own lines. It supports endpoints, midpoints (of each segment of a
polyline), intersections (where two walls meet is one too), perpendiculars, nearest points and angle guides, the anchors of
annotation (a note's insertion point and leader, a tag's head, a dimension's stations, a spot elevation, section and elevation
marks, detail groups and repeating details), and a camera's eye and target rather than its mark's body or name, honoring Manage > Snaps
and one-point overrides. An element being edited is omitted as a model snap target; its draft supplies the boundary instead.
Rectangle and arc previews use the same origin points and Shift constraint as a click. Annotation in another independent view,
or hidden by Visibility/Graphics, is excluded. A plan view cuts where its own view range says (`plan_range` of the view, not of its
level); a section or an elevation has no plan to snap to, only its own detail lines and regions. Of what the plan builds, the
nearest `MAX_OUTLINES` elements within reach have their outlines snapped to (one `walls::Index` for them all), and the nearest
`MAX_NEAR` chords are tried against each other. Ceilings snap in a floor plan as well as a ceiling plan, because a snap does not know
which of the two the cursor is in, and the members of a detail group are not snap targets.

The reference workflows are Autodesk's [fill layers](https://help.autodesk.com/cloudhelp/2024/ENU/Revit-GetStarted/files/GUID-8A38ADC8-98A6-4A30-BD21-1886F044F6ED.htm),
[region editing](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-DocumentPresent/files/GUID-183D9B1E-6554-4C19-9EA9-B32C8D2A5C9D.htm),
and [sketch snaps](https://help.autodesk.com/cloudhelp/2022/ENU/Revit-Customize/files/GUID-A3947840-1F30-41D7-AF75-B61687952A07.htm).
Boundary weights follow each boundary line's style. See also Autodesk's [region masking behavior](https://www.autodesk.com/support/technical/article/caas/sfdcarticles/sfdcarticles/Filled-Region-with-solid-fill-does-not-cover-all-elements-in-Revit.html).

A material's cut and surface each have a foreground and a background ([materials](materials.md)). Either may be one of the project's fill patterns (`Material::cut_pattern`, `surface_pattern`, a
library reference like a region type's), over the patterns drawn in code (`model::Pattern`), which stay for the materials
that name them: `material` takes either name for `cut` and `surface`, and the desktop's material editor lists both. A fill
pattern a material shows can't be deleted, and is renamed with it. `render::fill_pattern` draws a fill pattern for a
region, a cut layer and a floor's or a ceiling's surface. A wall's cut layer in a plan lies on the project's axes from its
origin, not along the wall (`render::cut_layer` takes `P2(1, 0)` there, as a section already did), so walls of one material show
one hatch that runs on through their corners whichever way each wall runs; a floor's or a roof's layer in a section still runs along
its slope. A model pattern is aligned and
rotated as Revit's: a filled region and a floor hold `pattern_origin` and `pattern_angle` (`fills::strokes_placed`), which
Move, Rotate and Mirror carry with the element, and Properties shows Pattern Angle. Align with a pattern line picked second
(`render::pattern_line_at`) lays that line on the reference, the whole pattern with it: it turns the short way when the two lines
don't run the same way, then moves across the reference alone, so its joints along it stay where they were
(`Model::align_pattern`, `fills::lock::onto`, to the micron; the error says when the element has no model pattern or a line has no
length). `align_pattern` is the command, and `rotate_pattern` turns a pattern about a point. `pattern_origin` and `pattern_angle` are in the `modify`, `filled_region` and `floor` command docs, and
`elements` shows them for a region and a floor even at their defaults.

**A pattern locked to a line** (`fills/lock.rs`): `pattern_lock` on a filled region, a floor or a toposolid names a line of another
element as a dimension does, and how the pattern lies on it (degrees from it, mm across it). `lock::keep`, after all a command
moved, lays each locked pattern again, so paving stays square to a wall that is moved or turned; the wall never follows the
pattern. The lock holds the angle and the distance across, not the place along: turned away and back, the joints along the line may
lie elsewhere in their module. A flipped wall's lock goes to the face now where its line was. It reads only the patterns that are locked (`derived::pattern_locked`). A pattern is locked only when asked: `align_pattern`
with `lock`, the open padlock Align shows after its second pick, or the Options Bar's Lock to the line picked, which is off at first, stays as it was
left, and locks elements Align lines up too. A lock ends when the pattern alone is moved or turned off its line
(`lock::by_hand`), when its line's element is deleted, on a copy whose reference wasn't copied with it, or by a click on its shut
padlock (`modify` with `pattern_lock: null`), which shows while its element is selected or Align is on. The pattern then stays as
it lies, and the command's reply and the status line say so (`unlocked`). A detail line locks only a region of its own view.
Not lockable: floors' edges and reference planes, which give dimensions no line in plan either.

With a region, a floor, a toposolid or a ceiling selected alone, Tab over a line of its pattern picks the pattern (`pattern_pick.rs`): all its
lines light, Move, a drag and the arrow keys shift it (`move_pattern`), Rotate turns it, and Delete puts it back level from the project's zero, a ceiling's through its middle, never deleting the element.

**A ceiling's tiles** are laid the same way: `Ceiling::pattern_origin` (none: they run through the middle of the box round it,
`lock::ceiling_start`), `pattern_angle` and `pattern_lock`. The tiles of its type and its material's pattern start at one place and turn
together, in the ceiling plan and in the 3D view's textures (`view3d::pattern_frame`). The tile lines are a part of the drawing of their own
(`Part::Tiles`), which picks and overrides as the ceiling's projection lines do. Turned about their middle, tiles never laid go on running
through it. They are picked in a ceiling plan alone, as a floor plan draws none.

## Surface patterns in elevations

Sections and elevations show the surface patterns of what lies past the cut (`render/surfaces.rs`): a wall's outermost layer on
its exterior and its interior, a roof's, a floor's or a ceiling's on its top and bottom, or the paint over them, and a
component's painted faces. The material's surface, or its background, must have a pattern of lines (`surfaces::of_lines`): one of the
project's fill patterns, or a ready-made one (`Material::surface`: brick, a grid), whose lines `fills::ready_made` says as a model fill
pattern, the ones a plan hatches. A solid one, concrete's dots, insulation's zigzag and an image fill show in plans only, and the Materials
window warns of it (`render::pattern_shows_in_section`). Every detail level shows them. A wall's ends and openings' sides, a slab's edge, sweeps,
fascias, framing members, curtain walls and curved faces but an upright curved wall's sides show none, nor a wall some of whose layers the view hides.

- **Lines, not pixels.** The picture (`Image`) is as it was. Whoever draws it, the processor (`surfaces::attach`) or the card
  (`surfaces::of_card`, `CardFaces`), leaves with it the patterned faces it shows (`view3d::Surfaces`), and `surfaces::draw`
  puts their lines under the drawing's cut, thin, in the material's surface colour, owned by their element (`Part::Pattern`). So they
  stay sharp on a sheet, take the element's halftone, and pick as it. `SectionOverlay` keeps them (`surfaces::Kept`) while the
  picture's faces are the same, so a selection doesn't find them again.
- **In the face's plane.** `Frame::of` says where a pattern starts, and nothing else does. Across is level, from the project's
  zero; up is up the face, from the project's zero for a wall, so courses are level round corners, and from the face's eave for a
  roof. It is then projected, so an angled wall's or a roof's is foreshortened.
- **A roof's slopes** (`fills/slope.rs`): `slope::slopes` says of each face of a roof the plane of its top, its axes, and where its pattern
  starts and how far it is turned, for the elevations and the plans both, so the two show one set of courses, foreshortened in a plan as
  the slope is. A plan draws them wherever it draws the roof's own lines, cut by its openings, shafts, voids and the roofs joined to it
  (`render::roof_patterns`), and by any other roof the plan shows where that one's top is the higher (`render::roof_tops_seen`), so a porch
  roof's courses end at the eave over it. `Roof::surface_patterns` holds what a slope says
  itself, by the footprint's edge it rises from: its start across from that edge's start and up from its eave, and its angle. Align, Rotate and
  Move lay one slope, by `edge` or by the slope `line` lies on; courses moved up one slope no longer meet the next ones' at the hip, which the
  reply says (`faces`). There is no lock: the pattern goes with its slope. Edges are numbered again when the footprint changes,
  by a command or by following the walls it was picked on (`slope::keep`, `pick_walls::edges_now`), and what lay on a slope that is gone is said (`patterns_dropped`). `modify` merges the slopes given over the others (`slope::given`).
  A slope never told counts its joints from the project's zero, so they stay there when the roof moves, as an untold wall's do. Align
  takes an edge of a slope, its ridge above all, as a reference too (`slope::edge_at`), one no lock holds to. A view's override of a roof's pattern still lies
  flat in a plan.
- **A wall's side may say it itself** (`fills/side.rs`): `Wall::surface_patterns` holds for the exterior and the interior where the
  pattern starts, along the wall from its start end and up from its base (either may be left to the project's zero, so a course
  lined up says nothing of the joints), how far it is turned, and its lock. It goes with the wall when that is moved, mirrored or
  scaled, and stays where it was on the building when the wall is stretched, flipped or split. A side never told counts from the
  project's zero, so untouched walls line up with each other wherever they stand. A slanted
  wall's courses are laid up its side, as they are built.
- **Round a curved wall** (`fills/round.rs`) each side is rolled out by its own radius, its pattern laid on that and bent back (`Round`,
  the one place that says so): courses are level with the walls beside it, and joints crowd as it turns away until they would be under a
  pixel and a half apart, where they end. Never told, a joint stands at the wall's middle, so a bay is the same to either side. A view shows
  the side that faces it the squarest. Align takes a level or an upright line there, an upright one as far round the wall as it stands;
  the padlock takes a level one. A pattern turned climbs round the wall in chords within a quarter pixel of the curve. A wall both curved
  and slanted shows none. A drum's flanks are picked in the elevation beside. Its start end moved, the joints go round with it.
- **Align, Rotate and the padlock** work there as in a plan, on the side the view sees, `align_pattern`, `rotate_pattern` and `move_pattern` taking the
  `view` and points in its terms. Align's reference (`side::reference_at`) is what a dimension measures to there, another pattern's
  line, or a roof's slope seen edge on, its top or its underside (`side::slopes`). So the siding on a dormer's side wall is laid along
  the main roof's slope.
- **Locked** (`fills/lock.rs`), the line is where the reference's plane meets the wall's side (`on_side`): a roof's slope is named by its
  footprint's edge, `{id, face: {edge}}`, and is followed when the pitch, the height or the footprint changes. A slope that becomes a
  gable, or a roof deleted, ends the lock and the pattern stays as it lies.
- **What hides it.** A line is cut to its face's outline exactly, then kept where the picture's pixels show that face, so an end
  behind something nearer is right to a pixel, and a post a pixel wide cuts it.
- **When it is too fine.** Lines under a pixel apart at the view's scale, foreshortened, are left out, as in plans, and a face
  within about 10° of edge on (`FACING`) shows none. A view's faces share 50,000 lines:
  each pattern's lines are counted over all its faces, and patterns are let in from the fewest lines up. One with no room left is
  on none of its faces, and one note names it and says how many elements it is left out of. A drafting pattern's spacing is foreshortened like a model one's.
- **In a PNG** a level or upright line lies on whole pixels and ends square (`surfaces::on_pixels`), as the picture under it.
- **Overrides.** An element's or a category's projection patterns (`Style::foreground`, `background`) replace the material's; one
  with no pattern hides it. They reach the same faces whose material has no pattern, or that have no material.
- **The card** draws a patterned view too, but for one where a plane of an element shows two materials, which its picture can't
  tell apart: the processor draws that.

Tests: `surface_pattern_tests.rs`, `component_paint_plan_tests.rs`.

## The 3D scene's modules

`view3d.rs` is the 3D scene, its software rasterizer and picking; `view3d/projected_edges.rs` and `view3d/projected_lines.rs` a section's edges as lines, `view3d/view_lines.rs` a 3D view's; `view3d/background.rs` its background; `view3d/light.rs` its light
and `view3d/shadow.rs` its shadows; `view3d/gpu.rs` its graphics card mesh and picking; `view3d/caps.rs` what a section box cuts, filled; `view3d/tris.rs` its triangles, each shape held once; `view3d/lay.rs` how a picture is rolled round a curved surface ([materials](materials.md#how-a-picture-lies-on-a-surface)); `view3d/face_align.rs` where a face's picture and pattern start, turned and scaled ([Align Material](materials.md#align-material)); `view3d/sight.rs` how a view sees an edge a tool picks.

## A 3D view's background

A 3D view may show something of its own where the model doesn't, as Revit's Graphic Display Options > Background
(`view3d::background`, kept in `View3D::background`). Its fill is the canvas's paper (none, the default), one colour, two colours
meeting at the picture's middle, a gradient through colours each at a percent down the view (1 to 16 of them, in any order,
blended between and held past the ends), or a picture the project holds, filling the view (cut to its shape), fitted inside it or
stretched over it. With a horizon on, everything the view shows at elevation 0 and below is the ground's colour, over the fill: its
edge follows the camera as it turns (`horizon_y`: in perspective the eye's level, far off; a parallel view has no eye, so as if
seen through the default lens, as far above the middle as the camera looks down: from the top the ground fills the view, from
below the sky). The `background` command sets both; a picture given by `path` is taken into the project's
pictures as `image` takes one, and Purge Unused counts the view as using it. In the window it is the Background row of the 3D view's
Properties, whose button opens the Background dialog (`background.rs`): the kinds, a colour button for each colour, a gradient's
colours with where each is (Add Color, Remove), a picture to browse for and how it lies, the Horizon and its ground's colour, a
preview, OK, Apply and Cancel.

The processor's picture has it painted in where nothing is drawn (`Background::paint`: no surface, nothing seen through and the
paper showing), and so does `render`'s PNG. The card leaves those pixels clear (`Gpu::see_through`, the post pass's `display.w`),
and the window paints the background under its picture, the colours as a mesh and a picture as a texture made once.

## View range and the underlay

A plan's view range (`view_range.rs`; `Level::view_range`, `PlanView::view_range`, a template's `view_range`) is Revit's: four planes,
each a level (`Base`) and an offset over it. `associated` is the plan's own level, `above` and `below` the next level up or down (none
there: no limit), `{"level": guid}` a level by name, `unlimited` no limit (the top up, the bottom and the view depth down, infinite in
`PlanRange`). The cut plane is always over the plan's own level. The fields are `top`, `cut`, `bottom`, `depth` (mm) and `top_from`,
`bottom_from`, `depth_from` (written only when not `associated`); a top with no offset and no base is the level above, as files have
always said (`ViewRange::plane`, `with`). `Model::plan_range` turns it into heights (`range_heights`, `plane_height`). `Model::check`
keeps the planes in order in every plan as its template or its own range has them (`check_range`): top ≥ cut plane ≥ bottom ≥ view
depth, an unlimited bottom taking an unlimited view depth; the level above as the top may still be under the cut plane, which then
shows nothing over it, as before. A plan's planes may name any level, which `visit_refs!` lists; `delete` measures a plane whose level
goes from the plan's own level at the height it was (`view_range::rebased`). A template's planes never name one (`range_ok` with
`template`): it serves every storey, each plan measuring from its own level, and a template made from a plan takes its range so
(`view_range::relative`).

What a plan draws of an element follows where its heights stand in the range (`PlanRange::zone`, `Zone`): over the cut plane and
under the top, only doors, windows, casework and generic models (`shown_over_cut`; one that starts on the top itself stands on the
level above and is left out), and the dashed overhead lines of roofs, runs and bars; a door or a window all over the cut in a wall
the plane cuts is drawn by its jambs and a line between them, the wall not opened
(`render::opening_over`). What the plane passes through is cut. What lies under it with its top at or over the bottom is seen in
projection (a floor whose top touches the bottom too). What lies under the bottom with its top over the view depth is the underlay:
drawn as it would be, then every line and fill of it lightened (`Drawing::fade_owned`, after `Look::dress`). Walls, columns, runs,
floors, components, curtain walls, roofs, toposolids, railings and ramps of every level are drawn by their heights so; stairs keep
their storeys' own display.

Halftone is how far toward the paper (`Model::halftone`, 1 to 100 percent, 50 as a project starts; `graphics::Fade`): the underlay,
Visibility/Graphics' Halftone, a link and a stair's halftone part all take it (`Look::fade`). The `halftone` command sets it, and Manage >
Annotation Settings > Halftone/Underlay is its slider (`crates/ui-egui/src/halftone.rs`). The desktop's View Range dialog
(`crates/ui-egui/src/viewrange.rs`, Properties' View Range: Edit…, and the template editor's View Range row) shows each plane as a list
of what it is measured from and its offset, under a picture of the four planes (`assets/help/view-range.jpg`, the project's own, without words:
`viewrange/picture.rs` sets them over it in the interface's language).
One plan's lists are its levels by name and Unlimited (`Mode::Plan`: its own level is written as `associated`, the level above and
below by name); plans picked together and a template's are Associated Level, Level Above or Below, and Unlimited (`Mode::Relative`),
each plan measuring from its own level. A plan following a template that controls its range shows it greyed, the template named.
An order the core refuses names the plane out of place and the one it crosses, each where it is (`view_range::clash`): "the bottom
(+2000 over the plan's level) is above its cut plane (+1200 over the plan's level): the bottom can't be higher than the cut plane".
That is English, for agents; the dialog asks `Model::range_clash` first and says the same in the interface's language.

A floor plan that looks down on a roof hides what stands under it (`render/under_roofs.rs`): the lines of walls, columns, runs,
stairs, ramps, railings, floors, components and lower roofs are left out where a roof the view shows is over them, and stay where they rise through it, as a
chimney does, stand clear of its eaves or are under one of its openings. Heights are compared along each line, so a roof plan needs no
view range set to the storey under its roof. A roof joined into another (`Roof::join`) hides the other's eave, which goes on under
it, and isn't hidden by it. A roof the view hides hides nothing, nor does one the cut plane passes through; the ground
is drawn whole. `Roofs::hide` runs once the model's passes are drawn, before regions and annotation, on every roof the plan looks at, so
a plan drawn again after an edit hides the same.

## Selecting overlapping project elements

In a 3D view, section or elevation, move the pointer over the elements and press Tab to reach the next candidate underneath.
The status bar names the candidate, and the view highlights it, including an outline for concealed geometry. Click to
select it. Press Tab again to continue or Shift+Tab to cycle backward. Moving the pointer or switching views starts
again with the ordinary front pick. The cycle skips hidden elements and geometry outside the view's clipping limits.
Tab visits connected chains and the parts of a selected curtain wall before continuing to the owners behind them.

## Reference planes in views

A project's reference plane (`hosting.rs`) is drawn as Revit draws one. In every plan, an upright one is a dashed line along it in
the reference planes' green, and its name, when it has one, is lettered just beyond its end, at the size the view's annotation is
(`render::plane_name`). A section or an elevation draws each plane square to it (its normal across the way it looks, within
1e-6, whatever its tilt about that) as its trace over the whole frame, dashed green, named inside the frame by the end it reaches
(`section_base`); one it looks straight at, or askew, has no trace there. Names don't lie on each other: a view letters them in
the order it draws the planes, once every plane's trace is known, and a name whose box would overlap one lettered before goes beyond
its trace's other end; crowded there too, it goes beside its own trace, its box a hair off the line just inside an end (one side,
then the other, then by the other end, then stepped in along the trace), the first place clear of the other names and of the other
planes' traces inside the picture taken (`render::plane_name_px`). So a name always touches its own plane's line and never stands
across another's, and a plane alone is named where it always was. In a section or an elevation, whose traces run to the frame, a
trace stops short of every name that lies on it, its own beyond its end (so it runs up to its name, as Revit's) and any other's
crowded onto it, a stub left past a name going too (`render::cut_traces`): no name lies on a trace in any of a family's views
(`family::views::tests::no_plane_name_lies_on_a_trace_in_any_view`). `render::tests::a_named_reference_plane_prints_its_name_in_plan`,
`a_section_draws_the_reference_planes_square_to_it`, `the_names_of_two_planes_close_together_do_not_overlap` and
`crowded_plane_names_stay_clear_and_by_their_own_traces` hold these. These are what a family's plans and elevations draw its planes
with ([families](families.md#the-familys-views)).

## Tab and a line's chain

In Modify, `Tab` over a line lights its tangent chain: the path of lines joined to it at shared ends, whatever the angle at a
two-line corner, and at a three-way joint the straightest continuation alone (`chain::tangent_chain`, part of a plan's and a
sketch's picking). Corners continue it, a contour closes on itself, and a T junction or a crossing in the middle joins
nothing. The chain is one category and one context: in a plan, detail lines of its view, grids, reference plane traces,
walls by their axis, beams, pipes, ducts, conduits, cable trays and room separators; in a section or an elevation, its
detail lines; in a sketch, its lines; in a family's plan or elevation, its reference lines. A detail line never joins a
wall, a grid or a reference plane, and hidden elements, links and geometry another view holds are out of it. The family
editor chains its reference lines by their real 3D ends, so two lines its plan shows meeting but at different depths do not
join. Lighting is pre-selection only: it changes neither the selection nor Undo, `Shift+Tab` steps back, `Esc` lets it go,
and a click or Enter takes every line of it. In the 3D view the chain follows the projected axes of walls, grid lines, runs
and separators; a family's 3D view chains its reference lines, and a 3D sketch its lines. How Tab and picking work is in
[the desktop](desktop.md).

## Linked models

A `Link` element (`link.rs`; commands `link` and `reload`) is another project shown in this one as a reference. The file holds its name, its
path, where its origin stands (`at`) and a turn (`angle`); what it read is `Model::loaded`, by path, outside the file (`serde(skip)`), filled by
`link`, `reload` and `open` (`relink`, which doesn't follow the links of a linked file). The views draw `link::seen(model)`: the project with
each loaded link's built elements (`built`: not its views, callouts, sheets, schedules, panel schedules, rebar details, annotation, detail lines, filled regions, detail groups, rooms, grids, links or its project's information, none of which has a place in plan: one of them brought in failed the whole link, which `seen` then draws as not there, and every IFC has its IfcProject's) moved and turned by `commands::transformed`
and brought in with `insert::insert_as(.., linked: true)` under ids from `LINKED` up (`ids.rs`), so `link::is_linked(id)` tells them; a level of the
link at the height of one of the project's (1 mm) is that level, another comes in named `link: level`. Everything that takes a `&Model` draws and snaps to
them without knowing: `Look::with` makes a linked id halftone, and picking never answers one (`Drawing::pick_all`, `in_box`, `Image::pick`,
`in_box`, `shows` and `Mesh::pick` leave them out). The commands that make an image (`render`, `save` to svg, png or pdf) draw `seen`; the desktop's
`view_model` does, cached by the project's `Arc`. The schedules, `Model::check`, IFC and every command that edits work on the project itself.
In the desktop, Link Model reads a big file (an IFC of 1 MB, a project of 16 MB) on a thread of its own with the box Open has, its stage,
bar and Cancel (`opening::Then::Link`), and hands the model read to `link` in `Session::ready`, which `link`, `reload`, `reload_from`
and `insert` take rather than read the file again (`engine::read_project` is the read they share).
To do: a link's graphics overrides and visibility per view, hosting on a linked wall.

### Manage Links

`links {kind?}` (`link/manage.rs`) lists, as Revit's Manage Links does, every file the project reads from elsewhere, a tab for
each kind: `projects` and `ifc` (links, by their path's extension), `cad` (`Model::cads`, linked or imported), `clouds`, `models`
(families made by `import_mesh`, which keep `Family::source`: the file's absolute path, the object, the OBJ's units and up, and
the point the family stands on in the file), `images` (the pictures placed in plans, a row for each picture and file) and `pdf` (the PDFs' pages placed, the same way). There's one row for each file, as Revit
lists a link's type: `path` as kept, `path_type`, `resolved` (relative to the project's file), `status` (loaded, not loaded,
unloaded, not found, imported) and its `instances` with their `ids`.

`unload {id}` sets `Link::unloaded` on every link of that file and drops it from `loaded`. It's an undo step, and it's kept in
the file, so `open` (`relink`) doesn't read the link. `reload {id}` loads it again, and `reload` without an id reads only the
loaded links. `reload_from {id, path}` points every link of the file at another and reads it; a file that can't be read
refuses the command. `reload_cad {cad, path}` is a drawing's Reload From, which links an imported drawing from then on.
`reload_mesh {path, from?}` rebuilds each family of a 3D model from the object of its name, about the point it stood on, so
its components stay. The window is `crates/ui-egui/src/manage_links.rs` (Insert > Link);
tests are `links_tests.rs` and `tests/manage_links.rs`.

### Images in plans

`image {path | picture, level?, view?, at?, width?, link?}` places an `Element::Image` (`model::PlacedImage`), as Revit's Insert >
Image and Link Image do: a picture of `Model::images` (`texture::Picture`, the one store pictures have, so the same pixels are one
picture, at most `MAX_SIDE` px a side and `MAX_IMAGES` of them) with its middle on `at` on a level, `width` mm across and as tall as its
pixels say, in every plan of its level or one (`view`). `render::images` draws it under the CAD drawings and the model: the
picture's nearest pixel to each of the view's, clipped to the view, as one `Prim::Image` owned by the element, so it's picked,
moved, turned, mirrored and deleted as any element. Linked, it keeps
its file (`path`), which `reload_image {id, path?}` reads again for every image of that picture and file, and Manage Links lists on
its Images tab; the picture it showed goes when nothing else shows it. The Asset Manager lists it among the picture's users.
A picture placed is kept up to `texture::MAX_PLACED_SIDE` (4096 px) a side, where a material's is kept to `MAX_SIDE` (1024; a texture of a larger one is looked up from the level that fits, `Sampler`):
`Picture::import_at`. A file that fits is kept byte for byte, so a JPEG stays the JPEG it came in as (`Picture::is_jpeg`), as
small as it was; one halved to fit is written again as what it was (a JPEG at quality 90 through jpeg-encoder, or a PNG). A
project file holds either under the picture's `png` key, which every version reads (both are known by their first bytes).

A PDF's page is placed the same way, as Revit's Insert > PDF: `image {path: "….pdf", page?}` draws page `page` (from 1) through
`pdf_in.rs` and hayro (Apache-2.0 OR MIT), over white at up to 150 dpi and 4096 px a side. Unless `width` says, it stands at its paper's size at the plan's
scale (`graphics::scale_of`), so a drawing printed at that scale lies true over the model. `PlacedImage::page` keeps the page,
which `reload_image` draws again; Manage Links lists it on its PDF tab. A file past `pdf_in::MAX_BYTES`, an encrypted one, or a
page it hasn't is refused. `pdf_pages {path}` lists a PDF's pages and their paper sizes, which the desktop's Insert > PDF asks
from when there is more than one (`mesh.rs`, `PdfPageBox`): each page a card with its picture, drawn small on a thread of its
own by `pdf_in::thumbnails` (up to `MAX_THUMBNAILS`, stopped when the box closes), so a long PDF never holds the window up.
A PDF's page stands as tall as its paper's aspect says (`PlacedImage::height`), not its picture's, which whole pixels round.

A PDF's page is drawn as vectors, not as its picture: `pdf_in::drawing` runs hayro's interpreter into a `Device` of its own
(`Collect`) that keeps each path filled or stroked (flattened to 0.05 pt, with its colour, width and dashes), each glyph as the
fill of its outline, and each raster picture in the page with its transform, up to `pdf_in::MAX_POINTS` points (past that, and
for patterns, shadings and stencils, the drawing says `cut_short`). The project keeps the PDF itself (`Model::pdfs`, a
`PdfDoc` keyed by the id of the page's picture in `Model::images`: deflated, as base64, read again when the project opens),
and `render::pdf_page` draws its items into the plan each time, a line as wide as it prints at the image's size (a pixel at
least), a picture in it resampled through its transform. The picture of the page (drawn at up to 2048 px) stays beside it,
which an older version, leaving `pdfs` out of a file, shows instead.

Its fills are drawn by the non-zero rule, as every output fills (PNG, SVG, a sheet's PDF, and the window, which takes a placed
image's shapes as `render::Part::Picture`, fills them as it fills a letter and feathers every edge half a point each side,
`canvas::feather`: a mesh has no anti-aliasing of its own, and without it a stroke thinner than a pixel, a serif letter's bars
at a plan's zoom, showed or vanished by where it fell between pixels): a glyph's counters stay open as
they're wound, and an even-odd fill's rings are wound again by how many of the others each lies in (`pdf_in::wind_even_odd`),
so a frame's opening stays open too. Text is its fonts' own outlines where the PDF embeds them, as most do (a subset of each).
A font it only names comes from `pdf_in::interpreter`'s resolver: one of PDF's standard families (Helvetica or Arial, Times or
Times New Roman, Courier or Courier New) is this computer's font of it or one drawn to its widths (`text::system::substitutes`:
Liberation, Arimo), a CID font is looked for by its own name (`pdf_in::system_font`, its PostScript name read as a family by
`family_of`), and else hayro's Foxit fonts (BSD-3, in `NOTICE`) draw it. hayro reads an ordinary font of another family in the
standard one nearest it whatever the computer has, so such a font, and a CID font the computer hasn't, is a stand-in: the page's
resources name them (`pdf_in::stand_ins`), `image` and `reload_image` return them as `missing_fonts`, `elements` shows them, and
the desktop says so on placing it and shows them in Properties (Fonts Substituted). It is decided where the project is open:
the project holds the PDF, never a font. In the window a selected or hovered image keeps its own colours under a light tint
over its whole page, and a selected one is outlined (`image_grips.rs`, `image_frames`).

With `snaps` (Properties' Snap to Its Lines, a PDF's only) a placed PDF is snapped to as a CAD import is: `snap::pdf_scene`
gives the straight edges of its strokes and of the shapes it fills near the cursor, their ends and middles, and an edge
shorter than 2 points (a step of a curve followed) its line alone; a glyph's fill (`Item::Fill::letter`) gives nothing, so
text doesn't crowd the snaps.

An image draws under the model, or over it with `front` (Properties' Draw in Front of Model): `render::images` runs twice, under
the CAD drawings and after the model. `flip_x` and `flip_y`, and its angle, are what `mirror` makes of it about
any line. `modify` takes its `width`, and for its size two keys that aren't
fields: `height`, and a PDF's `scale` (1 : n, its paper's size n times), each setting the width at its aspect; `elements` shows
a PDF's `paper` and `scale`. The right-click menu's Bring to Front and Send to Back set `front` of the images selected. In the
desktop its corners are grips, on a sheet too (`image_grips.rs`): a drag resizes it about the corner
across, keeping its aspect; bars on its edges crop it and a round grip over its top turns it, stopping at each 15 degrees. The Modify
tab offers only Move, Copy, Rotate, the Mirrors and Delete while images alone are
selected. Tests: `image_tests.rs`, `tests/manage_links.rs`. Still to come: a PDF's clip
paths (everything on a page is drawn, clipped or not).

A picture goes on a sheet too: `image {view: "A101"}`, with the paper's millimetres for `at` and `width` (96 px to the inch
unless given). `PlacedImage::level` is then none and `view` the sheet, which `Model::check` holds it to. `sheet::draw` draws it over
the sheet's views, whose white paper would hide it, and under its regions, lines and notes; with `front`, over all (Properties' Draw in Front of Lines there). `image` takes
a file's bytes as `data` (base64) besides a `path`: what a paste gives, so it reads no file, and a plugin or a Co-Work guest may
([copy and paste](copy-paste.md#pictures-from-other-programs)).

An image turns (`PlacedImage::angle`, degrees counter-clockwise about its middle) and is cropped (`crop`, the shares of the picture
cut off its own left, top, right and bottom). `at`, `width` and its height are of what the crop leaves, so all that asks where an
image is asks `corners`, `place` and `unplace`, and `shown_at` and `picture_at` go between that and the whole picture, mirrored or
not. `modify {crop}` alone keeps what is left where it stood, as large (`PlacedImage::cropped`; Reset Crop in the right-click menu
is `crop: null`). A turned picture is one `Prim::Image` with an angle; a PDF's page is drawn square, cut to its crop and then turned
(`render::pdf_page_turned`).

A section, an elevation or a detail of one takes an image too (`view`, no level; `at` along the line and up, a detail's in its
section's coordinates: `render::section_shift`). One in front is drawn over the model and under the view's regions and notes. One
at the back is behind the model, a sky or a site photo: the section's own picture then has its paper cleared where no model stands
(`Image::clear_paper`) and is laid over `render::section_behind`, in a PNG, on a sheet and in the window (`section.rs`, `Behind`,
which keeps it with the model and the framing). A section with none at the back is drawn exactly as before. In a PDF/A-1 file, which
allows nothing see-through, the section's own picture is laid on what is under it first (`Drawing::under_image`). A section that
isn't cropped takes in its pictures as a plan does (`render::section_bare`).

A turned picture can't be cut to a box by a smaller part of it, so `Full::cut` is the ring of it that shows: its view's edges
(which on a sheet are its frame), a crop region's or a print's region's. `Prim::cut_turned` makes it; a PDF clips to it and the
window draws it as that ring.

A drawing holds none of a placed picture's pixels: its `Prim::Image` has an empty `rgba`, and in `full` the project's `Picture` and
the part of it that lies there. What needs pixels asks `Prim::pixels` (a PNG, an SVG); a PDF embeds the picture itself, up to
300 dpi (`pdf.rs`, `placed`); the window draws a quad of the picture's texture. `pictures.rs` in the window holds the textures: one
for each of the project's pictures, sent once however many plans, sheets and schedule cells show it, through pans, zooms and edits
(`a_picture_goes_on_the_card_once_through_pans_zooms_edits_and_views` counts them), at up to 2048 px a side, and once more whole
when a view zooms in past that. Past 256 MB it lets go of those asked for longest ago that no view shows. A print in grey or black
carries `Full::grey`, so its pictures are as fine as in colour. A plan's pictures under all the rest leave its
lines on the card as they were kept (`retained::under`). What a plan takes in (`render::plan_shows`: its print, its place on a
sheet, Zoom to Fit) reaches round its pictures, so one beside the building isn't cut off. Tests: `tests/placed_pictures.rs`, and the window's `tests/pictures.rs`.

## Grid types

A grid (`Grid`, the `grid` command) is a named axis for dimensions and snaps, and it draws in a grid type (`grids.rs`,
`Model::grid_types`, a library entry `Kind::GridType`, the `grid_type` command), as a dimension draws in a dimension type. A
grid names its type (`type`) as a file names any type; a new grid takes the project's default type, `Grid - ISO 128`.
`Model::type_names("grid")` and `Model::default_type("grid")` are what fills a Type Selector and enables Edit Type, and a
grid's type is checked like a dimension's (`Model::check`).

| Field | Meaning | Default |
|---|---|---|
| `symbol` | What each end draws: `bubble` with the name, `annotation_family`, or `none` | `bubble` |
| `heading.family`, `heading.type` | The annotation family and type at each end when `symbol` is `annotation_family` | none |
| `line_pattern` | A line pattern of the project by name (`lines.rs`), its lengths mm on paper; none, a solid line | `Grid - ISO Dash Dot` for the ISO type |
| `line_pen` | The pen the line and its bubble are drawn in | 4 (0.18 mm on paper) |
| `color` | The line's and its name's colour | `[60, 100, 150]` |
| `font`, `text_size` | The name's font (the system's, IBM Plex or our lettering, as a text type's) and capitals, mm on paper | Arial, 2.5 mm |
| `bold`, `italic`, `underline`, `width_factor` | Its lettering | off, 1.0 |

A pattern is in mm on paper, so its chain scales with the view's scale and reads the same on every sheet, as a detail
line's does; the renderer turns it into pixels with `sheet::DENSITY * d.paper` and raises every segment to at least 2 px,
so the dot of a chain stays visible in egui's kept canvas. The bubble's radius follows its name (`max(2.2 mm, 0.6 ·
text_size + half the laid-out name)`), and its name is laid out by `text::layout` in the type's text and centred in it.
A view's Visibility/Graphics is applied after the type, so it still overrides the dash, the colour and the weight, and
hides the category; the type is only the default.

The type says what a head is, and the view at which ends of the line it stands: `Override::heads` (`start`, `end`, `both` or
`none`; without it, both), for one grid (`graphics` with `elements`) or for the category (a filter picks no grids), so a view
template can hold it too. `start` and `end` are the grid's own in a plan, its foot and its top in a section or an elevation.
The grid, its extent and what is dimensioned to it stay as they are. In the desktop (`gridheads.rs`) a grid selected with
Modify in a plan has a tick box past each end, for this view only, and Properties has one for each end in plans, sections and
elevations. Ticked back to what the view's category says, the grid's own override goes (`graphics::grid_heads_patch`).

A project starts with six types (`grids::types`), one reading of each standard rather than an exhaustive one — lengths in
the standards are fixed in line-weight groups, and bubble sizes may be an office standard of their own:

| Type | Pattern | Pen (mm on paper) | Text | Source |
|---|---|---|---|---|
| `Grid - ISO 128` | 12.7 / 3.2 / dot / 3.2 | 4 (0.18) | 2.5 mm | ISO 128-2 chain line; ISO 128-23; EN ISO 7519 |
| `Grid - DIN 1356` | 20 / 4 / dot / 4 | 7 (0.25) | 2.5 mm | DIN 1356-1; DIN 15-1 (Strichpunktlinie) |
| `Grid - ASME Y14.2` | 20 / 3 / 5 / 3 | 9 (0.30) | 3.5 mm | ASME Y14.2 centre line |
| `Grid - Architectural` | 15 / 2 / 2 / 2 / 2 / 2 | 4 (0.18) | 2.5 mm | office practice, not a standard |
| `Grid - Continuous` | solid | 4 (0.18) | 2.5 mm | coordination and zone grids (NCS practice) |
| `Grid - Compact` | 6 / 1.5 / dot / 1.5 | 4 (0.18) | 2.0 mm | templates for dense plans, not a standard |

The set is open: any type may be changed, duplicated or made on any pattern of the project, and put on any grid. The
Project Browser's Families lists the project's grid types under Grids, where a right click's Delete Type, or Del on the picked
row, deletes one nothing uses. A type a
grid uses can't be deleted; `purge` leaves grid types alone, as it leaves text and dimension types. `insert` brings a grid
type, and the line pattern it names, from another project, and format 21 holds them: a file of 20 or before opens with each
grid in `Grid - ISO 128` (or the first type there is) and the starter set put back (`Model::typed_grids`).

## Dimensions

Sections/elevations use `drawing_plane::reference` for aligned/linear dimensions: levels, grids perpendicular to the
view line, detail references owned by that view, and what the view sees edge on of walls, floors, ceilings, columns, doors
and windows (issue 682): `Face::Top` and `Face::Bottom` (a floor's and a ceiling's faces, a wall's top and base, a door's or
a window's head and sill, a column's top and base), level lines as far along the view as the element reaches; and the
element's upright plan references (a wall's faces and ends, a column's, a jamb or a door's centre) where they stand square to
the view line, as tall as the element. A height that isn't one level line (a sloped or shaped floor, a wall or a column
attached over or under, a profiled wall) and an upright face at an angle to the view are refused, saying what to measure
instead. Their placement is `[along,height]`, and both `level` and `view`
hold the view GUID. Format 21 protects that interpretation; format 20 needs no data conversion. These dimensions
measure only: locks, equality and driving values are refused. The plan reference/constraint behavior below remains
unchanged. See [vertical drawing tools](desktop.md#drawing-tools-in-sections-and-elevations) for the supported input.

A wall is measured across its thickness as Revit measures a compound wall (issues 579 and 680; file format 22): beyond its
centre line and finish faces (`left`, `right`), its core's faces (`core-left`, `core-right`: Revit's Faces of core) and centre line
(`core-centre`: Center of core), and its layers' boundaries, each named by the layer's GUID in the wall's type
(`{"layer": GUID}`, the boundary on the exterior side of that layer: the exterior face of the studs, say; `{"layer-inside":
GUID}`, its interior side, which is what a flipped wall's `layer` becomes, as `left` becomes `right`). The core is the span of the
type's structure layers (`walls::core_faces`); a wall with none falls back to its finish faces and centre line, as Pick Walls'
core does. `walls::reference_offset` places each line; `walls::layer_references` lists those that lie apart from the centre line
and finish faces, once each, the core's before the layers' (so a point on the studs' face finds the core's face), and
`Model::reference_lines` and a section's `drawing_plane::references` offer them after the wall's own, which is what Tab steps
through. A type change that takes away a layer a dimension measures to goes through, as Revit's does: the dimension loses that
reference, or is deleted left with fewer than two, and the reply's `warning` says so (`dims::drop_lost_lines`, in the
command's step); a type's layers given again keep their GUIDs (`commands::keep_layers`): by the GUIDs given, as Type Properties sends
them, so a moved layer takes its dimensions with it; without, by place when as many are given, else alike layers from
each end, so one inserted or taken out moves no dimension onto another layer. The Dimension tool's Options Bar has Revit's **Prefer** (`dims::Prefer`: Wall
centerlines, Wall faces, Center of core, or Faces of core, the default; the desktop remembers it between starts): a click anywhere over a
wall takes the line it names nearest the pointer (`dims::preferred`), however near another line lies, and lights it: the drawn line itself turns
the hover colour, where it is and as thick as it shows (`render::lit`, which leaves out what fills drawn later cover: a wall's
outline shows only its half outside the layers), and a line of its own stands where none is drawn, as on a wall's centre line; the
lines picked already are in the accent, and the element is left untinted; Tab steps on from that line to every other line across the wall, nearest first (a door's and a window's are all
reached too). A section and an elevation pick the same way (`drawing_plane::picks`), but for a wall's top or bottom right under the
pointer, which are taken as they are. A click on a witness line's
grip steps through the lines most often wanted instead (`Model::next_reference`: a wall's centre line, faces and core faces; a door's or a
window's centre line, left and right jambs). From the first pick on, the dimension follows the pointer in the project's halftone
(`BimApp::dimension_following`, painted over the plan or the section, which isn't drawn again): with the reference under the pointer in it,
or, with nothing there and one pick, its string run to the pointer itself (`Dimension::loose`, never stored). Floors already follow a wall's core: Pick Walls' **Extend into wall (to core)**,
on for a floor, as Revit's.

A dimension (`Dimension`, the `dimension` command) measures the model as it is, so it follows what it measures. Its `refs` are lines
(`Reference {id, face}`: a wall's centre line, faces and ends, a door's or window's centre and jambs, a column's or structural column's two
centre lines, along its angle and across it (`Face::Across`, file format 18), its left and right faces and its start and end caps (`Model::column_reference_line`;
a round one has only its centre lines), a grid, a straight detail line, a component's reference planes) or, with
`point: start|end`, the point at that end of one (`Model::reference_point`: a wall's centre line ends where its location line does, a face where
the outline turns off it, so at the mitred corner; a detail line of any shape at its ends; `reference_points` lists them, `endpoint_at` finds the
nearest, `{endpoint: [x, y]}` in a command). A point given to the command finds what the plan of its level draws (`commands::near_point`): the
walls its cut plane passes through (`Model::cut_by`) and the columns (`Model::column_cut_by`, the plan's own test, so a column standing on a level
below that runs up through the cut is one), their doors and windows, the grids, the components on the level and the plan's detail lines.
A component is measured as Revit measures a family instance, by its family's reference planes (`Model::component_reference_lines`, issue
537): those that stand upright, seen edge on in plan, and are a reference (Strong, Weak or one of the named sides and middles, never Not a
Reference), each where it stands for the component's values (`Family::flexed`), mirrored, turned and moved with it as its symbols are. Its datums
are its centre lines, `Centre` along it (Center (Front/Back)) and `Across` (Center (Left/Right)), as a column's; any other plane is
`Face::Plane(GUID)`. Where planes lie over each other, a point and the Dimension tool take a strong or named one before a weak one, as
Revit prefers the strong reference. A component tilted off the plan or placed by adaptive points has none. The reference names the plane
by its GUID, so a family loaded again (`family {path | definition, overwrite}`) keeps the project's dimensions to every plane it gives
again with its GUID, wherever that plane now stands and in whatever order; a plane given with no GUID takes the one of the plane of its
name, or that says the same (`library::keep_known_parts`), so a publisher writes them. A load that takes away a plane a project dimension
measures to, or makes it Not a Reference, takes the reference with it, and says so; one that tilts it out of the view's line is refused whole; `invalid_dimensions` deletes only the family's own. **The parts of a family** (`family_parts.rs`, file format 57). A component, a door and a window are measured to their
family's reference planes and to the flat faces of its own solids, the faces its voids cut among them, as the line a plan, a section or an
elevation sees each edge on as. A plane named for a side (Left to Top) is held by that name (`{"named": "left"}`), so another family that
has one takes the dimension over; any other by its GUID (`{"plane": GUID}`), and given so, one with a side's name is held by the name
(`Model::spelled`; a file of 47's as it is read), so no line is measured to twice; a face by its form and its own key (`{"solid": {"form", "cut"?,
"face"}}`, the keys of `family/faces.rs`). What a shape has is worked out once for its family, type and values and kept with the model's
copies (`Derived::family_parts`). `Model::reference_lines` lists an element's own lines alone, so a click takes what it did; the parts are a
second list, `family_parts::picks`, which Tab steps on to after the own lines: those by the pointer, parallel to the first line picked, the
nearest first, one for each place, a named plane before another plane before a face. Between a door's or a window's sides, where a
click takes the wall or nothing, they come first, then the opening's own lines, then the wall's others. While Tab is inside a family, a label by the pointer says of
what (`family_parts::label`). A part a view doesn't show is not gone; one its family no longer has is: `dims::drop_lost_lines` takes the
reference out in the command's step, or the dimension with fewer than two left, and the reply lists them in `dimensions_lost`, which the
window's note counts, with Show. For that to be true, a family's lists given again without ids are matched by what they say, not by
place (`keep_forms`, `keep_planes`, `keep_form_lines`): a form taken away never leaves its name to the next. Not measured: nested families'
parts, round faces, meshes, symbolic and model lines, and parts in a linked model from the window.

A linked model's element is
measured as Revit measures into a link: the reference keeps the link (`Reference::link`, the project's element) and the element's
GUID in the linked file, which never change, so it survives the link moved, reloaded or linked twice (`link::origin_of` finds them
for an element the views bring in, whose id there, from `LINKED` up, is given anew each time). It is measured in the link's model
and placed as the link stands (`Model::link_map`, the views' own `link::placement`). It only measures: no locks, no equality, no
alignment, and only in a plan. `visit_refs` gives the link for it, so taking the link away takes its references (a dimension left with
one goes), and `Model::check` keeps a dimension whose link isn't loaded, or whose element is gone, undrawn rather than refuse the
project. A point given to the command is found in the views' model (`link::seen`), linked walls and all. `reference_geometry` gives either as
a line, a point as a line of no length, and `crossings` lays
them along the way the dimension measures (`measured_along`): a linear one's `orient` (horizontal or vertical), else square to its first line,
else from its first point to the next elsewhere. `Model::check` refuses a line not parallel to the first, or not square to a linear one's line,
and points all in one place. Mirror keeps the end of a line along the element and flips the one across it (`Reference::mirrored`); Flip swaps
both. A column, which Mirror turns by its reflection rather than running it back, swaps its left and right faces and the ends of what runs across
it instead (`Reference::mirrored_column`), and so do footings. A plan measures to the footings it shows (issue 1411): an isolated one has a column's
lines, a strip one its centre line, its faces, as far as its mitred outline runs, and its ends (`Model::strip_reference_line`). A point given to the
command where a footing's line lies with that of the wall or the column it carries is on what stands there. A linear one given no `orient` runs vertical where `at` is east or west of everything it measures, else horizontal; the desktop's Auto
(`dims::Placing::kind`) also lays an aligned one where the cursor is among the points (`Orient::follow`), as Archicad does. Radial and diameter
dimensions measure round columns, curved walls (centre line or a face) and circles and arcs (`reference_arc`); arc length, a curved wall's or an
arc's length along it (`reference_sweep`), all of it or, with two point references after the arc, between them (`Model::arc_span`), its line an arc through `at` round the same centre. `dims::round_at` picks the face nearest a click.

Each dimension has a dimension type (`dims.rs`, `Model::dimension_types`, a library entry `Kind::DimensionType`, the `dimension_type` command),
Revit's type parameters with lengths in mm on paper: Dimension String Type (continuous, baseline, ordinate), tick mark (diagonal, arrow, open
arrow, dot, none) and its size, line and tick pens, colour, dimension line extension, Witness Line Control (gap to element, or fixed to the
dimension line with its length), witness line gap (a witness line may have its own instead: `Dimension::gaps`, model millimetres
from what it measures, the command's `gaps`, file format 47; a grid's in a section or elevation starts at
the grid's end there, as `drawing_plane::grid_stands` has it drawn: 600 mm past the crop, or past all an uncropped view shows, or
at its scope box's top or bottom) and extension, baseline spacing, centre marks, and its text: font (as text types take one,
`DimensionType::lettering`), size, bold, italic, underline, width factor, offset, opaque or transparent background, Read Convention, units and
rounding (`DimensionType::length`: places after the point, or in inches and feet and inches the binary fraction of an inch, as a project's
`decimals`: 3 is an eighth; spot coordinate types round alike, all through `dims::rounded`), and the radius and diameter symbols and the
equality text. A project starts with `Diagonal - 2.5mm Arial`,
which aligned, linear, angular and arc length dimensions start in, and `Arrow - 2.5mm Arial`, which radial and diameter ones do
(`dims::default_type`); a file of format 9 gives its dimensions their kind's (`Model::typed_dimensions`). A dimension's own text, Revit's
instance values, is a prefix, a suffix, text above and below, Replace With Text and Equality Display, and a segment may have its own over it
(`texts`, `SegmentText`, the `dimension_text` command; `Dimension::text` reads one through the other, `dimension_segment_at` finds a segment by a
point); `Model::dimension_labels` is what its
numbers read (and `elements` shows as `labels`): a baseline string's each from its first reference, an ordinate's each witness line's, the first 0.
An aligned or linear dimension may be kept equal (`equal`, Revit's EQ, which also turns its Equality Display on) and have segments
locked at a length (`locked`, `Lock`; the `dimension_constraint` command). `constraints::keep` runs in `Session::execute` after every undoable
command, before the check: each constrained dimension is solved on its own line (its `stations`, each with its reference), a locked segment tying
two stations rigidly and equality tying all its segments to one length (a locked one's, else its ends', which stay where they are, so an inner
reference dragged goes back); a run of tied stations stays where what the command moved puts it, else where its first is. What has to move is
moved by `commands::move_by`, as `move` moves it, and the dimensions are solved again (`PASSES`) until all hold; where they can't (locked
lengths that differ made equal, one element pulled two ways), the command is refused, saying which dimension, and nothing changes.
A length typed for a segment (`dimension_value`; in the window, a click on the selected dimension's number, as a temporary
dimension's takes one) moves what the segment ends at, its second station's reference, along the dimension by the difference
(`move_by`), and a locked segment is locked at it; the other locks then hold or the command is refused. Align with `lock` (Revit's
padlock: in the window, the open padlock Align offers on the line it moved) leaves a lock: a dimension of the aligned line's reference
and the reference's (`to`, else whatever has a line along it), its one segment locked at 0 and `alignment` set, which
`constraints::keep` holds as it holds the others, so the two lines stay on one line whatever either is moved by; one that can't hold
with the other locks is refused, and the project is as it was. A lock is drawn by a front end, never on paper (`render/dimensions.rs`
draws nothing of it): the window shows each locked segment's shut padlock whether its dimension is selected or not, and each alignment
lock's padlock beside where its lines meet, which a click unlocks (deletes). Format 15 holds them; 14 would read one as a dimension of
nothing.
`render/dimensions.rs` draws them all as the type says (`Ink`: its lines, ticks and witness lines, and its numbers laid out by `crate::text`
over the paper where the background is opaque). A number wider than the segment between its witness lines moves past the outer witness
line of the dimension string (the nearest one, the right on a tie; further out if another narrow number is already there), on paper
millimetres, as a narrow dimension at its scale needs; a number that fits stays between its witness lines. Move Narrow Text Outside
(`auto_text_outside`, true by default) turns that off, keeping every number between its witness lines: on the dimension type for all of
its dimensions, and in a dimension's Properties, the `dimension` command or `modify` for one. A dimension holds a setting of its own only
where it differs from its type's; set to what the type says, it follows the type again. Any number may also be dragged to a place of its own in a plan or a section/elevation: grab it with
Modify and drag it, and `dimension_text {id, segment, offset: [dx, dy]}` puts it there by command (model mm in the view's plane from its natural place;
`offset: null` clears it). `SegmentText::offset` keeps it; a number farther than `text_offset + 1.5 * text_size` paper mm from its
segment's centre on the dimension line draws a leader line from that centre to the number's edge, as Revit's moved dimension text does,
or to the edge of the text above or below the number where that comes first (none from under the words themselves),
and the core's `render::dimension_text_places` gives the front end where each number stands for its overlay and drag.
When the value and the lower text straddle a dimension line, each stands off it by the type's `text_offset` in paper mm.
Both rows follow a dragged value. Radial and diameter labels and three-line stair labels keep their rows together beside the line.
While it is dragged a number snaps, with a thin guide, to the row it stands in off its dimension line, the middle of its segment, the
place the dimension lays it (dropped there it has no offset of its own), and the rows and columns of other moved numbers that read the
same way within 100 paper mm (`render::TextSnaps`, found once as the drag begins, so moving the pointer walks no model). It works in plans,
sections and elevations, and is off with the alignment guides. The selected dimension's numbers have a grip each, at the end farther from
the witness lines (`canvas/dimension_number.rs`).

A 3D view has dimensions of its own (`Element::Dimension3D`, the `dimension_3d` command; `dims3d.rs`), as Revit's aligned dimension in a 3D
view: two references (`Ref3`), each a point of the model or a point on an edge (its two ends with it), and a point its line passes through,
kept by the view (`view`, a GUID: deleting the view takes them with it) and of a dimension type as a plan's are. Between two points it measures
straight from one to the other; to an edge, square to the edge's line, so between two parallel edges it is how far apart they are
(`dims3d::ends`). They hold places in space, not references to elements: moving an element leaves them, and `move`, `rotate` and `mirror`
take them in plan when they are moved themselves. They draw as marks (`dims3d::marks`, `Mark`: a polyline in the picture's pixels, its width
and colour), through any camera and at any paper size (`SCREEN` pixels a paper millimetre on screen, `sheet::DENSITY` on a sheet): a
witness line from each end of what it measures to its line, its line, a tick at each end and its number lettered along it in our strokes
(`font.rs`), reading from the left, on the side away from what it measures; nothing hides them. `dims3d::paint` paints marks into the
processor's picture, which the `render` command does for a 3D view; a sheet draws them as its own lines over the view's picture, so they print
in its PDF; the window draws them over the picture on either painter (the card's too) with the theme's ink, the selection's colour when
picked. Visibility/Graphics hides them with Dimensions (`category_of`). In the window the Aligned Dimension tool (DI) in the 3D view picks a
corner seen within the snap's reach (`Scene::corner_near`), else an edge within a pick's (`Scene::edge_near`, the point of it nearest the
cursor), else the point of the face there; after two, a click places the line where it meets the plane through the two that faces the
camera most (`dims3d::line_through`), and the status line says how long it is. In Modify a click on a dimension's lines picks it before what
the picture shows under them (`dims3d::pick`).

## Title blocks

A sheet's title block is a family of the Title Blocks category ([annotation families](annotation-families.md#title-blocks)),
placed on the sheet as Revit's: an `Element::Annotation` of that family, at the paper's origin, unturned, one to a sheet
(`Model::title_block_on`; `Model::check` refuses it moved, turned or doubled). There is no built-in title block: a project
draws only the title block families it has loaded or made. The sheet's paper is the title block type's Sheet Width by Sheet
Height (`Model::sheet_paper`); a sheet with none is on the standard's default paper. A title block's border, lines, fills and
lettering are the family's symbols, drawn by `sheet::draw` as any annotation is, and exported on the `titleblock` layer
(`Model::parameter_category`).

- **Sheet types** (`Types::sheet`, `model::SheetType`, Revit's sheet's family types): a sheet is of one (`Sheet.type`), and
  the type names its title block (`title_block`, `Family: Type`, or none), so its paper. Every project has `No Title Block`
  (`model::SHEET_TYPE`). The empty project `new` makes (New Project > Empty Project, and an agent's `new`) also has the
  BIMCraft Title Block (`commands::STARTER_TITLE_BLOCK`, `crates/core/data/families/BIMCraft Title Block.bimf`, loaded as
  Load Family loads a `.bimf`) and its sheet type `A3`, which a new sheet takes: a logo, the project's information (Client
  Name, Project Name, Project Address, Building Name), Sheet Name, Project Number-Sheet Number, Scale, Created By and
  Revision, its drawing area left of the title strip. A bare `Model::new` (the tests') has none. `type {category: sheet, name, title_block}` makes or changes one; changing its title block swaps
  it on every sheet of it. After each command the engine keeps each changed sheet's title block its type's
  (`sheet::title_blocks_unkept`, `keep_title_blocks`): placed, swapped (keeping the values the new family has parameters
  for) or taken off. A title block a sheet's type doesn't name is refused by `Model::check`, as is a sheet whose type wants a
  title block it hasn't got. Project parameters for Sheets may be type parameters, their values the sheet type's
  (`type_parameter {category: sheet}`), as instance ones are the sheet's.
- **A new sheet** is of `sheet {type}`, or `sheet {title_block}` names the title block (`"Family: Type"`, or a family for its
  type of the standard's paper) and the sheet takes the sheet type with it, made when there is none, named after the title
  block's type (`commands::sheet_type_with`); `"none"` (or `false`) is No Title Block. Without either it takes the first
  sheet type with a title block, else No Title Block. The reply says its `type` and `title_block`.
- **`title_block {sheet, type}`** gives a sheet the sheet type of that title block, the same way; `modify {type}` gives it
  another sheet type. Without a sheet it lists the title block families, the sheet types and the parameters a label may read.
  `sheet` alone reads what its labels say, and `values: {parameter: value}` changes it (below).
  `annotation` refuses a title block family, and `rotate_project_north` passes title blocks by.
- **A sheet's built-in parameters** (`model::SHEET_FIELDS`), which every sheet has, `modify` changes, schedules list and
  title block labels letter by name: Sheet Number (`number`), Sheet Name (`name`), Created By, Approved By, Revision, Date,
  Scale Override (instance values, text), and Scale, read only (`sheet::scale_text`): its viewports' scale, one scale or
  "As indicated" for several, schedules and panel schedules left out; Scale Override's text when that is given.
- **Labels** read what the sheet and the project say (`title_block::values_on`): the sheet's built-in parameters and Sheet
  Index and Sheet Count (`title_block::SHEET`), the project's information (`title_block::project`: Project Name and
  `project_info::FIELDS`), and each project parameter the family holds too: one for Sheets is the sheet's value (or its sheet
  type's, for a type parameter), one for Title Blocks the placed title block's, one for the project its value there. A placed
  title block's value of a parameter for sheets or the project is refused (`title_block::read_from`).
  `title_block::lettered` says what a sheet's title block letters.
- **Labels typed over** (`family/title_block/labels.rs`): `labels::on` lists a sheet's labels that read a parameter, each with
  its box on the paper, its text and, for every parameter it reads, the value as it is typed and whose it is (`Of`: the project,
  the sheet, its sheet type, the title block or its type), or why it can't be typed (worked out, read-only, a picture). A label
  that says nothing has the box its parameters' names would take. `title_block {sheet, values}` writes each value where it is
  kept, by `project_info` or as the parameter's cell in a schedule is written (`schedule::cells::set`), all in one undo step or
  not at all; whose a value is follows the order `values_on` reads it in, so the label always says what was typed. The desktop's
  field over a label is `crates/ui-egui/src/title_block_labels.rs` ([the desktop](desktop.md#a-title-blocks-labels)).
- **Making one:** `family {category: "title_block"}` in full, or New Family > Title Blocks in the desktop, which starts from
  `title_block::starter`: one type of the standard's paper, its edges reference planes held to Sheet Width and Sheet Height,
  no lines, and a drawing area 10 mm in from each edge. The Family Editor's Edit Label lists, under Project Parameters, the
  sheet's or the project information's (two radio buttons): the built-in ones and the project's parameters for that category.

A definition's `drawing_area` (a type's, [annotation families](annotation-families.md#title-blocks)) is where views go: `place`
without `at` (`sheet::spot`) keeps the complete view and its title, rule and scale (`footprint`) clear of other viewports and
inside the sheet's room (`Room`): the title block's drawing area when it gives one, else the border 5 mm in, of the active
technical standard's margins. It keeps the room's middle for the first view when it fits, then tries beside or below existing
views and the room's corners. Long titles reserve their actual lettering width; schedules keep their title inside their table.
A viewport's title settings belong to its viewport type (`viewport_types`, a library entry `Kind::ViewportType`, listed and
edited by `viewport_type`; a project starts with `Title and Scale`, and a type can't be deleted while a viewport is of it or
while it is the last). A viewport names its type by `type` (`Viewport.type_name` in JSON): `place` takes `type` and `modify`
changes it, so every viewport of a type shares its title, rule, automatic scale line, alignment, margin, text type and
template. The type's fields are `title_visible`, `title_scale_visible`, `title_rule_visible`, `title_rule_extra` (mm, 10 by
default, 0 or more), `title_alignment` (`left`, `center` or `right`, left by default), `title_margin` (mm, 12 by default, 0
or more), `title_format` (the type's own
lettering: font, size, bold, italic, underline, width factor, letter spacing, colour, border, border offset, border pen;
none, the built-in lettering; a legacy `title_type` project text type is only an old file's/command's input, copied into
`title_format` and never stored on the type), `title_text`, `title_rule_visible`, `title_rule_extra` (mm, 10 by default, 0
or more), `title_alignment` (`left`, `center` or `right`, left by default), `title_margin` (mm, 12 by default, 0 or more),
`title_visible`, `title_scale_visible`; or,
with `title_source` = `family`, the annotation family `title_family` (its `family`, optional `type`, paper `offset`, constant
instance `params` and `bindings` of its instance text parameters to templates such as `{View Name}`, `{View Scale}`,
`{Detail Level}`, `{Detail Number}`, `{Number}`, `{Type}`, `{Parent View}`, the view's parameters and the project's
parameters for its category) whose symbols draw the title at the title's base place plus the viewport's `title_offset` and the family's offset, its bounds from its
marks, each text's where it is lettered (`family::annotation::bounds`, the frame of every annotation family's instance); the standard title fields are then unused but kept for switching back. The
automatic scale line under the rule can be hidden (`title_scale_visible`, Show
Scale in Viewport Type Properties): the name and rule stay, and a hidden scale line takes no room in `footprint` or
`title_bounds`. The rule itself can be hidden (`title_rule_visible`, Show Rule), made wider than the name by
`title_rule_extra` mm, and the name and its automatic scale each sit at its left end, centre or right end
(`title_alignment`); hidden rule, scale and extra width all stay out of `title_bounds`. `title_offset` (Title Offset X/Y in the viewport's Properties, paper mm from the title's base place, `[0, 0]` by default)
is the viewport instance's own: typing it there or dragging a title changes only that viewport's title, one Undo, leaving
its type and the other viewports of it alone. The viewport instance's Properties has no other title parameter but Detail Number (they are
reached by Edit Type, Viewport Type Properties); the viewport keeps its sheet, view, place, scale, angle, follow-scale
flag, `title_offset` and detail number. `place` and `modify` still accept the old flat `title_*` fields: a change picks the
type with those settings or makes one from the viewport's, so an old script keeps its per-viewport effect without changing
another viewport's type, while `title_offset` changes only the selected viewports' own title positions. A file from before
viewport types (no `viewport_types`, or a viewport without `type`) gets each viewport a type made from the old styling
fields it held, sharing one where they are equal (`Viewport Title`, numbered; the defaults use `Title and Scale`), and keeps
each viewport's `title_offset` on the viewport; a `title_offset` an earlier build wrote inside a viewport type becomes each
of its viewports' own on read. That conversion happens on the file's JSON as it is read, so a `Viewport` holds no styling
title fields (only its `title_offset`) and `ViewportType` holds its formatting once (no `title_type` reference).
When no candidate fits, placement continues right of the other views, off the paper without stacking them. Give `at` to choose
a position yourself; existing viewports are not rearranged. Whenever a view or its title reaches past the paper, `place` still
places it and says so in its reply's `warning` (`sheet::off_paper`). A schedule dragged on a sheet snaps to the corners of the
title block's lines (`sheet::title_corners`). Moving a table annotation or a placed schedule (including a Graphic Schedule) on
a sheet snaps it the same way: `paper::snap_drag` snaps its corners to the title block's lines' ends/corners and to the
corners of the other tables and schedules on the sheet, marking the snapped corner.

**Older projects.** A file of FORMAT 22 (title block families placed on sheets) opens with a sheet type for each title block
its sheets have (`sheet::types_of_22`), named after the title block's type (`Family: Type` when that name is taken), and
`No Title Block` for the sheets with none; its sheets' sizes and orientations are left out. A file of FORMAT 21 and before
loses its title blocks: the old built-in box and a project's own title blocks of lines and fields are left out, and its
sheets are on the standard's paper with none until a title block family is loaded (a breaking change: title blocks are
families only). Old favorites' title blocks are left out too.

**In the desktop**, New Sheet asks which sheet type (Select Title Block, `select_title_block.rs`: each sheet type with its
title block, then the title block types no sheet type names yet, which make one, and Load… for a family file), as Revit's
asks which title block; the Title Block tool (TB) asks again for the open sheet. A sheet's Type Selector picks its sheet
type, and Edit Type changes the type's Title Block for all its sheets; Properties shows its built-in parameters, Scale and
Title Block read only (`Family: Type`, the sheet type's, which `modify` refuses on a sheet and schedules list). A selected
title block's Type Selector gives its sheet the sheet type of the one picked. The Project Browser's Families list title block
families under Title Blocks, each with its types.

## Annotation crop

A view's crop region cuts its model. What of its annotation shows is its annotation crop's to say (`annotation_crop.rs`,
`AnnotationCrop {on, left, bottom, right, top}` on a level's own plan, a plan view, a section, an elevation and a callout;
`annotation_crop {view, on?, margin?, left?, …}`, `modify {annotation_crop: {…}}`, View > Annotation Crop, Properties >
Extents, and a handle on each side of its dashed outline in the view). On, what is placed in the crop region or the margins
round it shows; off, the crop region leaves annotation alone. The margins are mm on paper, 0 to 300, past the crop region's
sides, so they hold when the scale changes and go with the crop region when it moves, and none reaches inside it.

A piece shows whole or not at all (`Shown`), by one point: a note, a symbol, a table and a spot elevation by where it was
placed (a leader's end doesn't count), a tag by its head, a dimension by the point its line was placed through. In a plan's
margins a tag also needs what it names to reach into the crop region, and a dimension one thing it measures to, so nothing
labels what isn't drawn. Datums, section and elevation marks, rooms' names, detail lines and filled regions are cropped as
the model is.

`annotation_crop` is None until it is set, and then a view draws as it did before there was one (`of`): a plan as on with no
margins, a section or an elevation as off. A plan cropped for the first time, by `crop` or by a scope box, starts on with 25 mm
(1" in feet and inches), as does a new callout of a plan; `crop {annotation: false | margin}` starts it otherwise. Sections
and elevations stay off until they are turned on, since the datums that fill their edges stay with the crop region anyway.

On a sheet there are two boxes. The viewport's frame is the crop region's alone, and its middle is the viewport's place, so
turning the annotation crop on or dragging it never moves the building on paper; annotation is drawn past the frame. What the
view takes of the paper is the frame and the margins that something stands in (`sheet::past_used`, `annotation_crop::reach`),
so an empty margin neither keeps a view off a sheet it fits nor moves its title: automatic placement, the check that it fits, the
title's place under it and the outline of a dragged viewport (`corners`) go by that. So a title drops by the whole bottom
margin when the first thing is placed in it, and comes back when the last one goes. Turned off, the view takes the paper as far
as its annotation reaches and 10 mm, leaving out what would take more than 100 mm of a side, so its title and an exported picture clear it; a section never set takes none, as before. A view drawn on paper of its own (an
exported PNG, PDF or DXF) grows by the margins (`framing_alone`), as does Zoom to Fit. The outline and its handles belong to the
window and never print. A handle dragged shows its margin on paper, to half a millimetre or a sixteenth of an inch, and
annotation placed or moved where the view hides it is said in the status line (`annotation_crop::hides`).

## Callout: detail views and callouts

A Callout (`detail_view`, `model::DetailView`, category `detail`) is a fragment of a plan, section or elevation shown
larger. In the interface it is called **Callout**, as in Revit; on the ribbon it is **View > Create > Callout**, and in the
browser it is the **Callouts** group with a subgroup for each parent view. The model keeps its parent (`parent`), the
fragment rectangle (`region`) and its own scale (`scale`, 1…50, 5 by default); old projects open without migration,
because it is a new view, not a change to the existing ones. `region` is in the parent's coordinates: the south-west and
north-east corners of a plan, or its distance along the line from its start and its heights for a section or an elevation.
`elements` gives `kind: "detail"`, `parent`, `parent_id`, `region`, `scale` and `number`.

Rendering uses the same pipeline as the parent (`render::detail`, `render::detail_at`). A detail of a plan is drawn by
`draw_plan` with the detail itself as the key: `Model::plan_level` follows the parent's level, `crop_of` gives `region`,
and `graphics_of` and `scale_of` give the detail's settings. So everything the detail shows is cropped to the fragment,
and its annotation (`text`, `detail_line`, `filled_region`, `dimension`, `repeating_detail`) is kept in the parent's
coordinates and follows the model. A detail of a section or an elevation is built by `Model::section_geometry`: the parent
line is cut by `region` horizontally and by `crop` in height; `section_finish` shifts annotation by the start of the
region, so it stays in the parent's coordinates. `drawing_plane` uses the parent's line for such a detail.

On the parent, a Callout shows the **fragment boundary** — the `region` rectangle — and its mark (`render::detail_boundary`,
`render::detail_mark`): an 8 mm circle on the paper with its number (`number`, such as `D-03`) and a leader that leaves the
mark and **stops on the boundary**, never running on to its middle. The mark's position is kept in `DetailView::mark` (in
the parent's coordinates); without one it stands at the north-east corner. The mark can be dragged, and the leader follows
it to the boundary.

The boundary is editable on **both** views: on the parent and on the Callout's own view. A selected Callout shows four edge
grips; dragging a grip changes `region`, and so both the boundary on the parent and the area the Callout shows. Dragging
the boundary or the mark moves `region`/`mark`; annotation inside the Callout stays in the parent's coordinates. The mark
and boundary belong to the view, not to the model, so they never reach a schedule. A number may be given by hand, else it
is taken in order (`D-01`, `D-02`, …). `modify {region}` moves the fragment; the crop and the mark follow. Deleting a
Callout removes its mark and boundary; deleting its parent removes the Callout and everything drawn in it.

The mark shows the view's name (`View Name`) without the automatic number prefix: `D-01 Corner` reads as `Corner`, and a
renamed view shows its new name at once. The number stays a separate `number` field in Properties.

A Callout's scale is changed as any other view's: the **Scale** bar at the foot of the view and **Properties → Graphics →
View Scale** — a drop-down, with the `Scale Value 1:` field beside it. It is kept in `DetailView::scale` (1 : n), and
`graphics::scale_of` gives it to everything that reads a view's scale; sheet viewports follow it as they do for a plan,
section or elevation.

The manual **Callout** tool asks for two opposite corners of the fragment on a plan, section or elevation. The scale
`1 : n`, name and number are set in the Options Bar; after the second click the view is made, and the boundary and mark
appear on the parent.

On a sheet a detail takes `region / scale` paper millimetres (`sheet::framing_in` through `render::detail_extent`), is
placed by `place` as any view, is titled with its name and scale and prints to PNG/PDF; `render {view}` draws the detail
itself (`detail plan` or `detail section`). The Project Browser lists Callouts in the **Callouts** group; a detail of a
plan opens as a plan, and a detail of a section as a section.

## Drafting views and Replace View

A **Drafting View** (`drafting_view`, `model::DraftingView`, category `drafting`) is a drawing of the project's own: a sheet
in its own 2D coordinates, in millimetres at 1 : 1, showing no model. In the interface it is **View > Create > Drafting
View**, and the browser lists it in the **Drafting Views** group. The model keeps its name, scale (1 to 100000, 1 by default),
optional crop (`crop`, south-west and north-east corners in its own coordinates; absent, everything drawn with a metre
round it) and number (`DR-01`, `DR-02`, …). `elements` gives `kind: "drafting"` and the crop.

All it draws is in the annotation's pens, whatever its scale: a detail line, a region's boundary and a dimension in the same pen
are as wide as one another, in the window, on a sheet and while a line is being drawn.

The browser's organisation (`browser.rs`) has it as `RowKind::Drafting`, a type of view like the others. On the desktop its
annotation symbols and detail items are the Component tool's: Annotate > Annotation Symbol and Detail Component start it, as in a
plan.

Its coordinates are its own: `Model::plan_level` is none, `render::view_angle` is 0, and `drawing_plane::DrawingPlane::of`
gives the identity plane (x right, y up, the origin at 0, 0), so the existing annotation works unchanged. `detail_line`,
`filled_region`, `text`, `dimension`, `repeating_detail`, `detail_group`, `annotation` and `detail_component` name it in `view`
and are in its millimetres, stacked in its draw order (`arrange`) as a section's are; a
dimension measures its own detail lines (or points), because there is no model to measure. `render::drafting` (and
`render::drafting_at` for a sheet) draws its annotation alone, over the pictures placed in it (`image {view}`, those with `front` over
it all); the window draws a screen more on each side and moves that drawing, kept on the card, through a pan, drawing it again
when the project changed, a zoom ended or the view came past it (`drafting::Drawn`); elements copy and paste
between it and other views (`clipboard::Frame::Drafting`); `render::drafting_extent` gives its crop, else the bounds of
what is drawn with a margin, and an empty view keeps a ten-metre sheet round its origin. `render::drafting_fit` fits it into
a picture, as `render {view}` and the canvas do.

`place` puts it on a sheet as any view; `sheet::framing_in` frames it by its extent, the viewport is titled with its name and
scale (1 : n), and it prints to PNG/PDF/SVG with the sheet. IFC and glTF leave it out: it has no geometry. `duplicate_view`
copies the view and all annotation whose `view` is it, with a new number; `crop {view}` crops it or, with `region: null`,
shows everything again; what the copies measure, tag or group is the copy's own; `scale` changes its 1 : n as a Callout's, and its viewports follow when they do.

**Insert from File.** When `ids` explicitly selects a drafting view, `insert` brings its drawing in the same undo step.
For example, `insert {"path":"details.bimc","ids":[100002]}` brings the view and its own notes, pictures, dimensions and
detail items. The dimensions measure the imported lines, including when the source view has been inserted before.
Sheet placements and reference callouts stay behind. Use `with_contents: false` to bring only the requested elements and
their dependencies. Selecting a single note never selects all the other notes in its view.

**Replace View** (Revit's Replace View on Sheet) is `replace_view {sheet?, view, with, delete_source?}`. It changes only
`Viewport::view`: the viewport keeps its place, turn, scale policy and detail number (a section's number is taken afresh
when it has none, a schedule drops it), and a `warning` says when the two views' paper sizes part or the new one reaches past the paper. The
replaced view stays in the project, unplaced, with its annotation, unless `delete_source` and nothing else holds it (no
other sheet, no reference callout or [reference section](#reference-sections) opening it). One command is one undo step.

A **reference callout** (`detail_view {parent, region, drafting}`) is a mark on a plan, section or elevation that opens an
existing drafting view instead of making a fragment: `DetailView::target` holds it, `render::detail_extent` gives none (it
has no drawing of its own), `place` refuses it, its name is the target's, its number its own. Deleting the mark leaves the
drafting view; deleting the drafting view takes its marks. This is Revit's **Reference Other View**, limited in this version
to drafting views.

`Table`, `Legend` and `Note Block` can be placed in a drafting view: their `view` is the drafting view, their `at` is in
its millimetres, `render::drafting` draws them with the view's annotation and `render::drafting_extent` includes each
table's full rectangle (`table::size` times the view's scale), not just its top-left corner, so crop, fit and sheet framing
cover the whole table. A **Graphic Schedule** (`graphic_schedule`) is a schedule view (`Element::Schedule` with `graphic`)
listed under **Graphic Schedules** in the Project Browser: it lists door or window types with each type's vector front
elevation drawn from the family's forms (`table::TypeGraphic`, `fit_graphic`), one image per row, with configurable columns
(`Type`, `Family`, `Width`, `Height`, `Sill`, `Operation`) and per-column widths. It is created from **View > Schedules >
Graphic Schedule** in the Project Browser (no dialog, not on a sheet yet), opened in its view tab, and dragged onto a
sheet (or placed with `place`) as a schedule, with the same snapping to title-block lines and other schedules.
**Edit Graphic Schedule…** in Properties opens the editor (Category and columns as drop-downs, types as checkboxes, a
Heading and width for every column, separate wide Title and Graphic heading rows, and Row Height controlling the rows);
the same button is over the schedule's view, which shows the drawing a sheet has of it. See [Schedules and quantities](schedules.md#graphic-schedule).

A **Type Elevation** (called Graphic Legend before, as its command and file keys still are: `graphic_legend`, `Element::GraphicLegend`, category `graphiclegend`) is a single door's or window's
front elevation in a drafting view, not a table: its family's forms projected to the front view at actual size in the view's
millimetres about `at` (the middle of the opening's bottom), with an optional title lettered below. It lives only in a
drafting view; the Annotate > Text panel's **Type Elevation** tool, grey in every other view with a tip on how to make a drafting view, places the type chosen in the Options Bar, whose narrow
Category and Type drop-downs are only as wide as their widest name; the category defaults to Door's starter family type
(`Single Door`, which draws its frame and handles, rather than a project type's plain rectangle). The command takes `view`,
`at`, `category`, `type?` and `title?`. Selecting one shows its Type Selector in Properties: a drop-down of
the door and window types grouped under Door and Window; picking one changes its category and type through
`graphic_legend {id, category, type}`. Its title is a parameter of the legend (Identity Data > Title in Properties, changed by
`modify`), not a dialog; there is no separate Edit button. Its font is another parameter (Graphics > Font, `title_font`, a
drop-down of `text::families()`; empty means BIMCraft Lettering) and is drawn with `text::layout`/`render::lettering`. The
title may insert parameters in braces — `{FamilyName}`, `{FamilyType}`, `{Category}`, `{Width}`, `{Height}`, `{Sill}`,
`{Operation}` and the family's parameters such as `{Frame Width}` or `{Leaf Thickness}` (case-insensitive, spaces optional); hovering the
Title field lists every token with its current value, and the drawn title is expanded (`table::graphic_legend_title`). It
is picked, moved, copied, duplicated with its view, exported and printed with the drafting view; deleting the view deletes
its legends.

## Elevations that look at a reference

The Elevation tool asks for something to look at (`elevation.rs`): a straight wall, a line (a detail line, a grid, a line of a
CAD drawing) or the edge of a floor, a roof, a ceiling or anything else with a straight edge, the project's or a link's. The
canvas hovers what `elevation::reference` answers for, in the model the views draw (`link::seen`), and a click runs
`elevation {on, at}`: `on` the element's id (a link's element by the id that model gives it, which the command looks up in
`link::seen` again) and `at` the point clicked. `reference` gives the line outright instead, for a script or an agent.

The edge is taken once and kept in the elevation as a line (`Section::reference`, two points): a wall's centre line as far as its
outline reaches, else the element's straight edge nearest `at` (`align::nearest`). It is not a tie: the wall may move or be
deleted and the elevation stays as it is, and a link's element needs no id that survives a reload. `elevation::place` puts the
mark at `at`, or `OUT` (1.5 m) from the line on `at`'s side when `at` is on the line (within a metre, as a click on a wall is),
and `new_line` runs the view's line through the mark, long enough to see the whole edge and a metre past each end.

An elevation with a reference always looks square at its line from the side its mark (`elevation::mark`: the middle of its
line, or where the mark was put apart from it) is on:
`elevation::settle` turns its line about the line's own middle, keeping its length, and the engine settles every elevation a command made or
changed (`elevation::keep`, after the command and before the checks), so a move, a turn, a mirror or a `modify` of its ends
all leave it facing its line, and one taken to the line's other side turns round. Past the line's ends it looks at the line
carried on; on the line itself it stays as it was. Moved alone (or with other marks) its reference stays where it is; moved,
turned, mirrored or copied together with anything else, the reference goes through the same motion (`transformed`), so a
building moved with its elevations keeps them as they were. The desktop draws a mark dragged alone as it will stand, turned
round past its line. `modify` with `reference` null lets the line go, and the elevation is then an ordinary one;
the building elevations of `facing` and those of `start` and `end` never have one. `reference` is one of FORMAT 18's: a build
that reads up to 17 refuses the file, saying it is from a newer BIMCraft, rather than drop the line the elevation looks at.

## A section's and an elevation's extent in plan

Selected alone with Modify, a section or an elevation shows its extent on the plan as Revit does (`canvas.rs`'s
`view_extent_overlay`, from `elevation.rs`): the line the view starts at, long dashes and dots in the accent colour, the line
its near clip starts the band at (`near`, Properties' Near Clip Offset; `elevation::near`, only past the line) and, when its
far clip is on (`depth`, Properties' Far Clip Offset), the line it sees as far as (`elevation::far`) with the two sides between
them, dashed. `elevation::grips` says what can be held: a round grip at each end of the line only while the view is
cropped (uncropped the line moves and doesn't stretch, since the view then shows everything along it), and a pair of arrows in
the middle of the far clip line.

A view's label in plan (a section's head text and sheet reference, an elevation's name behind its mark) moves by `label_offset`
mm on paper, x right and y up: `section` and `elevation` take it, `modify` and Properties' Label Offset change it, and a view
without one draws as before. The plan's extent includes the shifted label, so a sheet frames and places the view with it whole;
an elevation mark's box (`elevation_mark_box`) does too.

Each part moves through `move` with the part as its `end` (`elevation::Part`, worked out by `elevation::dragged`, which the
desktop also draws its preview from): `start` and `end` go along the line and no shorter than `SHORTEST` (what is noted in
the view keeps its spot over the model, as after `crop`); `far` goes to and from the line and sets `depth`; `line` moves the
line the way it looks, which is how a drag from an elevation's line off its mark goes. A section dragged by its line moves whole.

## A section's and an elevation's depth band

A section or an elevation sees a band parallel to its line: from `near` mm past the line, the way it looks, to `depth` mm past
it (`Section::near`, `Section::depth`; one struct holds both kinds of view). Without `near` the band starts at the line, and
without `depth` it has no far end, so a view of an old file (FORMAT 21 and before) draws as it always did. `near` is 0 or more,
`depth` is above 0, and both are lengths in mm from the line, never absolute heights; with both, `near` must be short of
`depth`. `elevation` and `section` take them, `modify {near, depth}` changes either (`null` puts `near` back to 0 and drops the
far clip), and `elements` gives `near` (0 when none) and `depth` (null when none).

The band limits the picture itself: the screen drawing, `render`, a viewport on a sheet and the PDF, SVG or PNG made from it,
and point clouds, which lose the points before `near` and beyond `depth`. Plans and the 3D view never read it. A far clip
already worked this way; the near clip is the same plane on the other side, so `section_camera` builds it as
`Clip { near: -near, far: depth - near }` (`Clip`'s depth runs toward the camera). `crop` limits a view along its line and up,
not in depth, and `crop`, `scale` and `place` change neither clip. A `near` above 0 also cuts away the plane of the cut
itself, on the line: that is the price of the band, so ordinary sections and elevations leave it at 0. The wall-elevations
plugin of ТЗ-029.2 uses the band to see one wall and a little behind it.

An elevation's mark is apart from its line (`Section::mark`; none while it has never been moved apart, and the mark is then at
the line's middle). A drag of an elevation's mark runs `move` with `end: mark`: the mark alone goes anywhere. When it crosses
the line the elevation looks at, the elevation turns round and its line comes over to the mark's side, as far from the
reference as it was; moved whole across (the Move tool, or with other things), the line turns round where it stands. Changing
the line (its grips, `crop`) pins the mark where it stood. `mark` is FORMAT 18's too, so a build that reads up to 17 never draws
the mark back at the middle.

## Underlays

A plan, a section or an elevation may show another view under it (or over it). It is Archicad's Trace & Reference, not Revit's
Underlay: Revit's shows a plan the elements of a range of levels, looking down or up, which BIMCraft doesn't offer (a view's range
and orientation are its own, and a ceiling plan shows no underlay). It is a working aid, not printed, exported or put on sheets.
Any plan (a level's or a plan view), section or elevation but itself can be shown, drawn as its own view range, graphics
(Visibility/Graphics, its template, detail level, scale) and crop draw it. It is the view's own, saved with it (`Level::underlay`, `PlanView::underlay`, `Section::underlay`: `underlay.rs`'s
`Underlay`), and a duplicate of the view has it too; deleting the view an underlay shows takes it off the views that showed it. The
`underlay` command sets it: `source` (null takes it off), `on`, `color`,
`fills`, `hide_annotation` (on by default: dimensions, tags, notes, grids, levels, marks and other annotation categories,
`graphics::ANNOTATION`, and all lettering), `front` (over the view, rather than behind), `offset`, `angle`, `move`, `rotate`
about `about`, and `reset`.

- **Fitted by the internal origin.** A plan's coordinates are the model's; a section's run along its line from its start, and up
  from 0, so the internal origin falls at its projection on the line, at height 0 (`underlay::origin`). The underlay's points go
  to `origin(target) + offset + R(angle) (p - origin(source))` (`underlay::place`); `source_view` turns that into the `View` the
  source is drawn through, so a plan source is drawn by `render::draw` straight into the target's pixels, turned however it is.
  A section draws only square to its axes: it is drawn over a square that still covers the view once turned, then its lines
  are turned and its picture resampled (`turned`).
- **One colour, never picked.** `restyle` draws every line in the underlay's colour and every fill and pattern in a light wash
  of it (or leaves them out without `fills`), and owns none of it, so nothing in it is ever picked or highlighted. A section's
  picture of what it sees past its line comes as a picture of its own (`Underlaid::picture`), its ink in the colour and its
  paper clear. What lies outside the target's crop region is cut away (`cropped_to`).
- **Snapped to.** `Underlaid::segments` are its lines in the target's coordinates; `snap::snap_with` adds the nearest of them
  (at most 256) to a plan's snaps, so ends, middles and crossings with the plan's own lines snap; a section's Move and Rotate
  snap to them with `snap::among`.
- **On screen** (`crates/ui-egui/src/underlay.rs`). The view's own drawing comes first: the underlay is asked of a worker of its
  own (`view_worker::Latest`, which keeps a section's `SectionWork` for the next job of the same model) only while the view's
  worker is idle, so a pan or an edit never waits on it. Until a new one comes, the last one of the same view and source is
  shown, moved with the view. Its lines are triangles kept on the card (`retained::Retained`, one of its own), so a frame that
  changes nothing costs a draw call. Behind the view it is painted over the paper and the background grid and under the
  drawing (a section's picture lets it through, its paper clear, as under a background grid); in front, over the drawing.
  Properties' Underlay group has Show Underlay (on with nothing chosen yet, a plan's starts with the level below, else above),
  the view it shows and Underlay Settings (UD opens it for the view on screen), which has the rest and says an underlay is a
  working aid, not printed or exported; Move (two points) and Rotate (a centre and two rays) pick in
  the view while the dialog stands aside, Esc stops them, and Reset Position puts it back. The Project Browser's right-click
  Show as Underlay puts a plan, section or elevation under the view on screen. A ceiling plan shows none.
- **Not yet:** an underlay is not printed, exported or drawn on sheets, by design for now (Underlay Settings says so); a source
  view's own underlay isn't drawn in it; a change
  to another level still makes it again (a revision check on what the source shows would spare that).

## Elevation labels, types and signs

A spot elevation reads its height through `Model::elevation_text`, and a level's label through `Model::level_elevation_text`;
both end in `dims::signed`, so the project's `Model::signs` (Manage > Project Units, the `units` command's `signs`) decides one
sign everywhere. With none, a spot elevation is `+3.600` at zero `±0.000` and a level label unsigned; with one, `positive`
writes `+` or nothing before a positive value and `zero` writes `±` or nothing at zero, rounding first. The settings are in the
project because the printed drawing depends on them.

A label's units and places are its type's: `SpotElevationType` and `LevelType` (`crate::elevation_types`, the
`spot_elevation_type` and `level_type` commands). `units` is the type's own or the project's, and `decimals` is the type's own or
the project's precision. A type may therefore read metres to three places while the plans are in millimetres, and a spot
elevation now keeps the project's precision: with `units m, decimals 3` it prints `+3.600`, not `+3.60`, and in feet and
inches to an eighth it reads to an eighth (a type in inches in a metric project reads sixteenths). The sign stays a
project setting; a type has no field for it.

The type also draws the marker: a spot elevation's filled triangle, none, a rectangle or an annotation family (`symbol`,
`symbol_size`), and a level's open triangle, circle, none or an annotation family, with `show_name` for its name over the line
and its height below. With `annotation_family`, the type's `heading.family` draws the symbol; the built-in mark is not drawn. A rectangle
symbol puts the text itself in a rectangular frame on the shelf, as Ukrainian drawings mark a level. Edits of both are in Type
Properties (`leveltypes.rs`), opened by Edit Type in Properties or the Project Browser.

### Level heads: ends, and jogs

`level_heads.rs` owns what stands at the ends of a level's line in a section, an elevation or a callout of one. A level type's
`heads` (`left`, `right`, the default, or `both`) says which ends have a head. A view may turn either end's on or off for one
level, and give it a jog; both are kept in the view (`Section::level_heads`, `DetailView::level_heads`, by the level's GUID) and
changed by the `level_head` command, for one level, several or `all`. An end set as the type has it stores nothing, so it follows
the type again. Left and right are as the view is seen, and a head at the left is the right one's mirror image with its lettering
still reading left to right (`PaperMark::flipped` for an annotation family).

A jog is a step in the line, in millimetres on paper so it holds at any scale: the line leaves its height `bend` in from its end,
reaches the head's `knee` in, `up` higher or lower, and runs level to the head. **Only the head moves: the level stays where it is
and a jogged head still reads its true height.** `start_jog` picks the least that clears the other heads at that end, in the
levels' order where it can. Several levels asked at once are placed together (`spread`): the heads that overlap spread evenly
about their middle, always in their levels' order, whatever order they were named in; a head jogged already or of a level not
named stays, and the rest fit round it. Nothing jogs by itself. The view's framing makes room for the heads it shows
(`HeadRoom`), and where that changes the box of a view on a sheet, whatever changed it (a head, a type, a rename, a level
deleted), the engine moves its viewport after the command (`sheet::keep_still`) so the drawing and its title stay put on paper.
The title staying where it is, a head jogged down at the left can land on it: drag either one clear.
The 3D view's level heads are not reached: they stay at the far edges' right end, with no jogs.

In the desktop (`levelheads.rs`) a level selected with Modify has, at each end, a tick box past its head for this view only, a
button on the line that jogs it, and once jogged two round points in the button's place: one slides where the jog leaves the line,
the other moves the head up, down and along; dragged back level with the line, the jog is taken away. Where several close levels
are selected, their controls step along their own lines clear of each other, and the one under the pointer lights its line. The right-click menu has
Show Level Head (Left, Right, Both, As Type), Add Jog and Remove Jog for every level selected, and Properties a tick box for each
end. The type's pick is Heads, in Level Type Properties and the technical standards' editor.

## Section and elevation types

A section and an elevation have a type too: `SectionType` and `ElevationType` (`crate::headings`, the `section_type` and
`elevation_type` commands). The type owns the marks at a section's ends (`flag`, `tick`, `annotation_family`, `none`) or an elevation's mark
(`circle_flag`, `arrow`, `annotation_family`, `none`), its heading and its numbering. A section may have a different
annotation family at each end (`start_family`, `end_family`); an elevation's family is in `heading.family`. While an end's
marker isn't `annotation_family`, its family fields are shown greyed and are not used. The heading's `label` is a template over `{number}`, `{name}`,
`{type}` and `{scale}`, and of a section, `{sheet}` and `{detail_number}`: the number of the sheet its view is on and its own there, nothing
while it is on none; none keeps the view's old name, so an old drawing is unchanged. `text_offset` moves the built-in text
on paper. A heading may name an annotation family (`heading.family`) with a family type, an offset and instance-parameter
values. The family draws the head instead of the built-in mark: its instance text parameters are bound to the view's own
values (`Title ← {name}`, `Mark ← {number}`, `Name ← {name}`, `Elevation ← {value}`), and its labels read them. If the family,
its type or a parameter is missing, `Model::check` says so and the drawing falls back to the built-in mark. A family's **Text
Upright** option (Family Category and Parameters) keeps its labels horizontal, left to right and top to bottom, while its
lines, fills and dots turn with the instance. Its **Text Rotation** list chooses **Upright** (always horizontal), **Rotate with
Family** (turn with the symbol, but flip a half-turn back so it reads) or **Follow Family** (turn exactly as the symbol does).
An elevation's family mark turns perpendicular to its line; the text follows the family's choice.

`numbering` chooses `manual` or `auto`, `arabic` or `cyrillic_upper`, a next value, prefix, suffix, separator and the letters
an elevation skips. A new view of an automatic type takes the next free number; a manual one takes the **Number** in Properties.
Existing numbers are kept, and a number is unique among sections and among elevations. `section` and `elevation` take `type` and `number`; `elements` and `modify` give
and take both, with the finished `heading_text`.

Edits are in Section/Elevation Type Properties (`sectiontypes.rs`), opened by Edit Type. The marker, heading label and text
offset, numbering and lettering are there; the preview shows the head. Level and spot dialogs (`leveltypes.rs`) also carry a
Heading group with the same label and text-offset fields; their families are reserved for the same family work.

### Reference sections

A place built as another section shows it needs that section's mark, not one more view. A **reference section** (`section {start, end,
target}`) is that mark: `Section::target` holds the section it opens, and it is no view of its own. `Model::section`, `Model::views`
and `Model::view_name` give none for it, so it has no row in the Project Browser, goes on no sheet and holds no annotation; a command
that needs a drawing refuses it and names the section it opens (`Model::section_opened`). It holds its line, its type and its label's
place, and `Model::check` refuses the rest (a number, clips, a crop, an underlay), as it does a target that isn't a section or is a
reference section itself.

Its head prints the target's values, all but `{type}` (`Model::section_values`): `{number}`, as the target's type writes it, `{name}`,
`{sheet}` and `{detail_number}`. They are read each time it is drawn, so a section renamed, renumbered or put on another sheet is so on every
mark that opens it. It starts of the target's type, so the two heads look alike. A project that tells them apart (a `SIM` beside the number, say)
gives it a section type of its own, whose heading label or annotation family has the word: nothing in the program does. Deleting the mark
leaves the section; deleting the section takes the marks that open it, as reference callouts go with their drafting view.

`modify {id, target}` puts it on another section, or makes one of a section that is a view, which must have nothing drawn in it and
be on no sheet; `target: null` makes it a view of its own again, with a name and a number as a new one takes them. In the desktop
(`section_reference.rs`) the Section tool's Options Bar has **Reference another section** and the section to open, Properties a
**Reference** group for a section picked on a plan, and a double click on the mark opens the target. The ends of its line move freely
(`elevation::grips`), since it crops nothing.

## Starting view

As Revit's Starting View, a project names the view it opens on (`Model::starting_view`, `starting_view.rs`). There is no
button for it: the Project Browser's right-click menu has Make Starting View on every view of the project (a plan, a
ceiling plan, a section, an elevation, a callout or a drafting view, a 3D view, a sheet, a schedule), and it runs the
`starting_view` command with that view and where it was last shown. A drawn view keeps its middle and its zoom (`at`:
model mm, paper mm on a sheet, and pixels per mm), the 3D view its camera (`camera`: azimuth, elevation, the zoom at the
target and the target); a view never shown keeps neither and is fitted as it opens. It is an edit of the project's, an
undo step saved with it.

When a project opens (`BimApp::new`, so a file opened from the menu, the start page or the command line), the window opens
the starting view as its one tab and sets its framing or camera. The view is held by GUID; a deleted view leaves the
starting view pointing at nothing (`StartingView::resolve` finds none), and the project opens on its lowest plan as one
with no starting view does. `starting_view {}` says what it is, `{clear: true}` forgets it.
