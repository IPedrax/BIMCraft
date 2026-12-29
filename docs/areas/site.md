# The site: toposolids

Revit 2024's Toposolid: the project's ground as a **solid** — a boundary on a level, a thickness under it, and a top shaped
by elevation points and split lines. The element is `Toposolid` (`model.rs`); its ground with sub-divisions is
`site/topo.rs`, its by-points outline `site/points.rs`, its contours and labels `site/contours.rs`, Simplify `site/simplify.rs`,
Create from Import `site/import.rs` on #454's surface (`site/surface.rs`, a survey's terrain: [site plan](../site-plan.md)), Sub-Divide and Edit Boundary `site/subdivide.rs`.
The commands are `toposolid`,
`toposolid_import`, `subdivide`, `simplify_toposolid`, `contours` and `label_contours`; the tests
are in `site_tests.rs` and `tests.rs`, the desktop's in `ui-egui/src/tests/toposolid.rs`.

## The Site tab

The desktop's Site tab (`ui-egui/src/site/`), as Revit's Massing & Site:

- **Model Site**: Toposolid (its boundary sketched on the plan's level, or clicked **By Points**, the type Properties
  shows), Create from Import (a points file or a drawing the project holds, from any view: its box picks the level that
  hosts it and, for a points file, its Positioning: Center to Center, or By Shared Coordinates with Acquire), and
  [Flat Contours](#ground-from-flat-contours) (a drawing's contours that have no heights), and
  Import Toposurface > From LandXML…, From Point Cloud… or From Elevation Data… ([toposurfaces](#toposurfaces),
  [LandXML](landxml.md), [a point cloud's ground](#ground-from-a-point-cloud), [elevation data](#terrain-from-elevation-data)).
- **Modify Site**: Property Line, [Site Check](#what-may-be-built-on-a-property), Sub-Divide (its Sub-Divide Offset on the Properties palette while it sketches), Simplify
  Surface and Label Contours (the last three on the one toposolid selected; a label line is picked with Tab and deleted
  with Delete), [Graded Region](#graded-region), [Excavate](#excavate) and Remove Excavation. Edit Boundary is the Mode panel's, as a
  floor's; Modify | Toposolids has Shape Editing's Modify Sub Elements, Add Point, Add or Remove Point, Add Split Line and Reset Shape, as a
  floor's, for a toposolid (a sub-division's top is its toposolid's).
- **Properties**: a toposolid's Level, Height Offset From Level, Contour Interval (its type's Contour Display wins when it
  has rows), Pattern Angle and Name; a sub-division's Sub-Divide Offset and its toposolid.
- **Surface**: [Surface Tools](#surface-tools), [Hardscape](#hardscape) and [Curb](#curbs).
- **Context**: Import from OpenStreetMap and Build Shell. Location stays on Manage.
- **Landscape**: Terrain Analysis, Place Plant and Planting Area ([planting](planting.md#the-window)), Scatter and
  Step Walls ([landscape tools](#landscape-tools)). Number is on Annotate > Tag, as it numbers any elements.
- **Modify | Toposolids**, with a toposolid selected: Surface Tools, Excavate and Terrain Analysis too, so they are at
  hand without going back to the Site tab.

The tools work in a plan and in the 3D view ([the site tools in the 3D view](#the-site-tools-in-the-3d-view)).

A toposolid type's Contour Display opens from Type Properties (Construction > Contour Display: Edit…).

## The element

`Toposolid`: `type` (its type's name: what it is made of, see below), `level`, `boundary` (a simple ring in plan,
counter-clockwise; concave fine), `openings` (holes through it, each a ring inside its boundary and clear of the others,
as a floor's are: its sketch's inner loops, `toposolid`'s `openings`, or what a closed loop split off left), `offset` (its flat top's height over the level), `shape` (points and split lines on its top,
a floor's `Shape`), `interval` (the mm between the contour lines plans draw when its type has no Contour Display; 1000, 0 for
none), a `name` and `params` (phases, design options, project parameters); `host`, the GUID of the toposolid it sub-divides,
`labels`, its Label Contours lines (parts with ids and GUIDs), `excavated_by`, the elements that excavate it,
`graded_from`, the existing toposolid a proposed one was graded from, and `flat_bottom`, its bottom's height when that is
level.

## Sub-divisions

`subdivide {id, sketch | boundary, type?, offset?, name?}`, Revit's Sub-Divide: a toposolid with `host` set, on its host's
level, with no points of its own. Its top is its host's inside its boundary raised by its `offset` (Revit's Sub-divide
Offset); its bottom is its host's top plus `min(offset, 0)` less its type's thickness. Its host is cut under it down to that
bottom, so each spot of the ground has one top, one surface pattern and one material, never two hatches over each other
(Revit's sub-divisions overlap their parent). A lowered one reports its `excavation_m3` (area times depth). `Model::check`
refuses one past its host's boundary, over another, on another level, of a sub-division or with points; moving or deleting
the host takes its sub-divisions with it. Tops are kept by what they are made of (`Derived::top`), so a survey of thousands
of points is triangulated once.

## Contours

A toposolid type's `contours` are its Contour Display: rows `{start, stop, interval, single, sub, on}`, each drawing a line
every `interval` from `start` to `stop` (or one at `start` when `single`) in Primary or Secondary Contours; the first row to
draw a height wins. With no row on, the toposolid's own `interval` draws Primary Contours; it is 0, none, unless one is
given, so a ground draws only what its type says. A new project's `Generic - 300mm` draws a line every metre, every
fifth in Primary Contours. A host's contours leave its
sub-divisions out; a sub-division draws its own on its raised top.

The `toposolid` category's four subcategories in Visibility/Graphics and Object Styles each draw lines of their own:

| Subcategory | What it draws | Plans | 3D |
|---|---|---|---|
| Primary Contours | contours of a Primary row, or the toposolid's own `interval` | yes | yes, on the top at their heights |
| Secondary Contours | contours of a Secondary row | yes | yes |
| Contour Labels | `label_contours`' elevations | yes | no (Revit's are a plan's too) |
| Folding Lines | where two planes of the top meet inside its outline (`site::topo::folds`); off by default, as Revit's | yes, when shown | yes, when shown |

In a plan the ground is drawn first, under all that stands on it (`render::stage::GROUND`): its surface, then its outline,
contours, folding lines, pits' edges, path lines and labels. A wall cut by the plan, a floor's solid fill or a room's
colour covers them as it covers its grass, so a wall on the ground and past its edge shows whole, with no outline running
through it. A toposurface's edges and contours are drawn there too.

A toposolid with Smooth Shading has no Folding Lines, nor does a sub-division (its top is its toposolid's). In 3D a
toposolid's top is never cut by edges between its facets: what shows its breaks is its Folding Lines, so hiding them hides
them in every view, and a subcategory off unless shown stays hidden in a 3D view until its row shows it
(`Look::line_edge`).

`label_contours {id, from, to, right_reading?}` adds a label line: each contour it crosses writes its elevation along the
contour, its top uphill (Revit's labels read downhill), or right-reading when asked; `remove` and `clear` take them away.

**The datum.** A toposolid type says where its contours count their heights from (`FloorType::contour_datum`: an
`origin` and `at` mm over it): the file's own zero (`internal`, as it comes), the toposolid's `level`, the Project
`base` Point or the `survey` point, the active site's shared elevation. The interval's multiples and the Contour
Display's rows are heights of that datum (`contours::datum` is where its zero stands), so with `survey` the lines fall
on whole metres of shared elevation however the site is placed, never between whole numbers, and a label prints the
datum's height. `type {category: toposolid, name, contour_datum: {origin, at?}}` sets it; `contours` tells each line's
`z` and its `height`. On the desktop Contour Display has Measured From and Offset over its rows.

On the desktop a label line is picked with Tab: over a line of the toposolid selected alone (or, with nothing selected,
of the one under the cursor), Tab steps through the label lines there (`site::contours::labels_near`), the one picked
drawn lit with a dot at each end, its toposolid the selection. Delete then takes that line away and never the toposolid
(`label_contours`' `remove`); a right click on toposolids with labels offers Remove Contour Labels, which clears them
all in one Undo step.

## Split

`split_toposolid {id, sketch, closed?}` cuts a toposolid along a line (Revit's Split Element): an open one across its
boundary, or a closed loop inside it, which cuts an island out and leaves a hole where it was (`openings`). Each piece
is a toposolid of the same type, level, offset and interval; the one with the toposolid's first corner keeps its id and
GUID, the others are new, with names of their own. It is one Undo step.

The outline is cut as a planar graph (`site::split::cut`): the area's edges and the line's legs inside it, each cut
where another meets it; a leg that ends inside, reaching nothing, is taken off; the faces between them are the pieces,
and a loop inside a piece a hole in it. So a line may cross the boundary any number of times and make as many pieces.

The ground stays as it was. Before it cuts, the line gets a corner wherever it crosses a fold of the old top
(`split::folded`), and each corner the split makes is a point of both pieces at the old top's height, so the two tops
meet without a step; a point that lies on the line is a point of both pieces, never a reason to refuse. Each piece
keeps the points and split lines that lie in it, a split line the line crosses in two parts, and the folds of the old
top the line crossed become split lines of the pieces, so the triangles either side of the cut stay in the planes they
were in. A survey of 25 points split off its diagonal holds what it held to a cubic millimetre a square metre
(`a_line_across_splits_a_toposolid_in_two_and_the_tops_meet_without_a_step`).

A sub-division goes with the piece it lies on, and one the line crosses is cut by it too, each part on its piece. A
contour label line stays with every piece it reaches. Refused, with nothing changed: a line that cuts nothing, one that
crosses itself, a sub-division (split its toposolid), a loop inside a sub-division (it would be left with a hole) and a
piece under 1 m².

On the desktop it is Modify | Toposolids > Split: a sketch mode (Split Toposolid) with the Draw panel's lines; Finish
joins them end to end (`sketch::open_path`), a loop when they come back to their start, and runs the command, the
pieces selected.

## Excavate

`excavate {id, by | remove | clear}` names what cuts a toposolid (Revit's Excavate): floors, roofs, walls, footings,
strip footings, structural columns, other toposolids and components, kept as `Toposolid::excavated_by` (GUIDs, in no
order). Their solids are cut out of the toposolid's, and out
of its sub-divisions', so excavating works after sub-dividing. `remove` and `clear` take cutters away and the ground is
whole there again, to the last bit: nothing of the toposolid changes but its solid, its top (`topo::top`: its contours,
the heights read on it) and its points stay as they are. A cutter deleted is forgotten by the grounds it cut.

A cutter is read as prisms, a ring in plan between two planes (`site::excavate::cutters`): a floor's and a roof's slabs,
a wall's solid (`walls::prisms`, its openings left in), a strip footing's run, an isolated footing's and a structural
column's outline from base to top, another toposolid's as it stands uncut, a component's box. Each slab of the ground is cut by each
(`excavate::less`): where a prism reaches into it, what is left is the slab under the prism and the slab over it, both
between planes still, so a cut ground is slabs as an uncut one is, and its volume, its 3D mesh and its IFC body follow
with no solid modeller. What is cut out is the cutter's own solid, as Revit's is: the ground over a floor buried in it
stays. `excavation_m3` is what the cutters take (a sub-division's adds what its offset digs): every kind of them, walls and
foundations as well as floors. Properties shows it as Excavation once something digs in the toposolid, and a schedule of
toposolids has the field. A graded region's Cut is another figure, surface against surface ([Cut and Fill](#cut-and-fill)),
and no cutter moves it. A plan draws the pits'
edges (`excavate::outlines`): where a cutter opens the top. The contours and folding lines plans and the 3D view draw stop
there (`contours::shown`, `topo::folds_shown`, by `excavate::Pits`), and no label is written over a pit; what `contours`
tells is the ground's own, whole.

A dig never opens through the ground's bottom (`excavate::deepened`, before the cut). Where a cutter's lowest point lies
at the bottom of the slab over it or under it, that slab is carried down under the cutter's outline grown by the type's
thickness, level, to the thickness under the cutter's lowest point: the pit keeps earth as thick as the ground under its
floor and beside its sides, as the ground follows its top its thickness under it, and a 300 mm ground dug 2 m for a
basement is a pit with earth round it rather than a hole with the floor hanging in it. A dig that ends inside the ground
leaves it as it is. The deepest cutters carry down first, and no ground is carried down twice; `excavation_m3` counts
what is dug from the ground so carried down, and the toposolid's volume holds it.

Its 3D mesh (`topo::ground_mesh`) draws each slab's side wherever no other slab stands against it (`topo::side`): along
each side, between the corners of the slabs beside it and the places their heights cross, what of its height no
neighbour covers. A pit's sides are whole however the slabs round it were cut (the sides of the pieces a cut leaves meet
it part of the way along), and two flush pieces of one top still draw nothing between them. A section box caps the
ground (`view3d::caps`): its slabs are prisms there, each in the layer of its type it lies in and filled with that
layer's material's cut pattern, and the seams between slabs of one layer are left out of the cap's outline: all of an
edge that another slab's runs along, though the two are not the same edge (`caps::without_seams`). A layer cut by one face
of the box is one cap number (`CapTri::cap`) however many slabs it is in: the desktop's graphics card inks a line wherever
two numbers meet, which the software renderer doesn't, so look at a cap on the card too. Beside a pit the slabs stand at different heights, and only
what no other covers is an edge.

**Cut Geometry** works with the ground both ways (`commands/cut_geometry.rs`): `cut_geometry {target: toposolid,
cutter}` takes any element that excavates and adds it to `excavated_by` without `open` (its solid cut out, the earth
over it kept, as a buried foundation's); `cut_geometry {target: wall | floor | ceiling | roof, cutter: toposolid}` puts the
toposolid in the target's `joined_by`, and the target loses what lies in the ground in 3D and section (the toposolid's
own solids are its slabs, each a closed prism: `view3d::own_meshes`). `uncut_geometry` takes either back. On the desktop
the Cut tool picks a toposolid first by its edge, then what cuts it by its outline; or a wall, floor, ceiling or roof, then
the toposolid that cuts it.

Refused: a sub-division (excavate its toposolid), a toposolid by itself or by its own sub-division, and anything that is
not a floor, a roof, a wall, a footing, a strip footing, a structural column, a toposolid or a component. `Model::check`
holds a file to the same.

Two flags change what a cutter takes, each a list of cutters kept beside `excavated_by` (`Toposolid::dug_open`,
`filled_under`; `FORMAT` 22):

- **`open`**: the ground is dug open from the cutter's underside up to the sky, not only where the cutter's own solid
  is: a basement slab's pit, with nothing left over it (`excavate::cutters` lifts the prism's top).
- **`fill`**: where the ground lies under the cutter's underside, ground is brought up to it (`excavate::filled`, before
  the cut). `fill_m3` is what that adds, `volume_m3` the ground with it. The ground under the fill keeps its own layers,
  its finish where it lay; the fill (a `Slab` with `fill`) is made of the type's structural layers alone
  (`topo::fill_layers`): from the first Structure layer to the last, with any layer between them (a membrane between two
  gravels), never a finish over or under them. They lie from the fill's top down, the variable one among them, else the
  lowest, taking up its height; a type with no structural layer fills with all of them. So no grass lies under a slab.
  A section draws the fill the same way (`render::fill_layers_cut`), each layer in its cut pattern with a thin line
  between two, over the ground's own layers.

**`slope`** (percent, 1 to 1000) is another thing: no cutter is kept, the ground itself is reshaped
(`excavate::sloped`). Under each element named the ground is set to its underside (cut, and filled too with `fill`), and
from the element's outline it rises or falls at `slope` until it meets the ground as it lies (it daylights). Each edge of
the outline has one side, a flat plane `slope` steep square to that edge (`site/sloped.rs`). The sides are a roof's slopes
the other way up and come from the same straight skeleton (`skeleton.rs`), whatever the outline's shape: two meet in a hip at an outer
corner and in a valley at an inner one, and an edge its neighbours close in front of ends there; under an element that
falls, an edge's side is still `slope` steep across it. On level ground the slopes so come up in the outline grown by
the depth over the slope, its sides straight and its corners mitred. An element whose underside is of several planes is
one digging a piece, the lowest of their sides holding (with `fill`, the highest), and so are several elements dug at once.
The points and split lines are the tool's, where the new top folds and nowhere else: round the outline, along each
hip and valley, where the sides come up through each flat piece of the ground, and where two diggings meet. Where a side
reaches the toposolid's edge first it ends there at the graded height. Refused: `open` with `slope`, an element that
stands off the toposolid, one whose underside is steeper than the slope, and a slope that does not meet the ground within 200 m. What it does is an edit of the top, undone
with Undo and not with Remove Excavation.

On the desktop Site > Modify Site (and Modify | Toposolids) has **Excavate**, lit once one toposolid is selected
(`ui-egui/src/site/excavate.rs`). Step 1: click each element that digs (a click again takes it out; what cannot dig is
passed over), in a plan or the 3D view, then Finish Picking or Enter; with the cutters selected beforehand it goes
straight to step 2. Step 2, a box: **Dig only** or **Dig and fill**; over what digs, **Open to the air** (`open`) or
**Keep the ground over it** (a buried foundation: the box starts there when everything picked is a footing or a strip
footing); **Straight down** or **Sloped**, with the
Steepness in percent read back as "1 up for every N along" and the angle, and a warning that a sloped cut changes the
ground itself. Remove Excavation works on an excavated toposolid alone (everything) or with the cutters to take away.

## Graded Region

`graded_region {id, phase?}` is Revit's Graded Region: the ground as it stands is kept and demolished in a phase
(its Phase Demolished), and a copy of it, made in that phase, is the proposed ground to shape, its sub-divisions copied
onto it and the old ones demolished with the old ground. The phase is the one named, else the session's (`phase
{now}`), else the one after the ground's own, past a Demolition phase (the proposed ground is new work, never made
in Demolition unless that phase is named); it must come after the ground's, so a project of one phase needs another
first. The copy remembers what it was graded from (`Toposolid::graded_from`); each of its points, split lines and labels
is a part with an id of its own.

Refused: a sub-division, a ground already graded ("Toposolid X is already graded by Y: edit Y"), a graded region
itself, and a ground demolished already. `Model::check` holds a file to the same: `graded_from` names an existing
toposolid of its own that is not graded itself, made in an earlier phase, so there are no chains.

Deleting the proposed ground restores nothing: the existing one stays demolished, as Revit leaves it, and its Phase
Demolished is the user's to set back (`modify {id, params: {"Phase Demolished": null}}`). Deleting the existing ground
leaves the proposed one a ground of its own, graded from nothing.

On the desktop it is Site > Modify Site > Graded Region, on the toposolid selected: a box says in four plain steps what
will happen (the ground kept as existing, a copy made the proposed ground in the phase picked, the copy opened for
shaping, cut and fill read between the two) and offers the phases after the ground's own; Make Graded Region does it,
and the proposed ground comes out selected with Modify Sub Elements on. Its cut and fill are in
[Terrain Analysis](#terrain-analysis).

## Cut and Fill

`cut_fill {id}` tells what grading takes away and brings, for a proposed toposolid against the existing one it was
graded from: `cut_m3`, `fill_m3`, `net_m3` (fill less cut), `area_m2` (the plan both cover) and `outside_m2` (what of
the proposed ground lies past the existing, where there is neither). A schedule of toposolids has Cut, Fill and Net
Cut/Fill, the Properties palette shows them for a graded region, and `elements` tells them as `cut_m3`, `fill_m3` and
`net_cut_fill_m3`.

They are exact, surface against surface (`site::cutfill::between`). Both grounds' tops, with their sub-divisions', are
flat pieces: a convex ring under a plane. Where a piece of the one lies over a piece of the other, the difference of
their heights is a plane too; cut along the line where it is nought, each part's volume is its area times the difference
at its middle. A grid of the existing pieces' boxes keeps each proposed piece to those near it. So the figures follow
the two tops alone: a type's thickness, a variable layer or a flat bottom never moves them, and a boundary edit moves
them only by what it covers or uncovers. A plane tilted a metre either way over a flat 10 m square cuts 25 m³ and fills
25 m³ to nine figures (`cut_and_fill_of_a_tilted_plane_against_a_flat_one_is_exact`).

## A flat bottom

`modify {id, flat_bottom: z | null}` gives a toposolid a level bottom at a height of its own (mm, the project's z)
instead of one that follows its top: the solid runs from there up to the top. The type's thickness becomes the least it
is: where the top comes nearer than that to the bottom, or under it, the bottom drops to keep the thickness
(`site::topo::whole_slabs`). Volume, the 3D mesh and IFC follow; its Thickness stays its type's. A sub-division has
none: it lies on its toposolid. With one, a variable layer's own level underside is not used.

The stored field is `flat_bottom`, not the plan's `bottom`: `bottom` is already what `toposolid` and `elements` tell,
the lowest and highest its underside runs. On the desktop Properties has Flat Bottom, a checkbox that levels the
bottom where its lowest point is now, and Bottom Elevation under it.

## Standing on the ground

A toposolid's top is a face things stand on, as a floor's is (`FaceRole::Top`; a toposolid has no other).

- **Components**: `component {…, host: {face: {element, face: "top"}}}` takes a toposolid. The component stands on the
  ground under its point and follows it when its points move, when the toposolid is raised, and when the component is
  moved. Any family may stand on the ground, work plane-based or not; it stays plumb unless its family is work
  plane-based and not Always Vertical. The ground is the toposolid read with its sub-divisions
  (`site::cutfill::ground`): a component hosted on a toposolid stays hosted on it when a sub-division is made under it,
  and rises or sinks with that sub-division's offset (`hosting::unsettled` looks again at what stands on a toposolid when
  one of its sub-divisions changes). A sub-division is not a host of its own.
- **Split** moves what stands on the toposolid to the piece it stands on (a component by its point, a wall and a railing
  by where its line starts), and **Graded Region** moves it to the proposed ground.
- **Walls**: `attach_base` may name a toposolid of its own (`wall {…, attach_base}`, `modify`, the desktop's Attach
  Top/Base with Base): the wall's base follows the ground under it, as it follows a shaped floor. A top is not attached
  to the ground.
- **Railings**: `railing {path, hosts: [toposolid]}` and `railing_hosts` follow its top.

On the desktop a component placed in a plan over the level's ground is hosted on it (the Options Bar's Place on
Toposolid, on as it comes; off, on the level), unless something stands higher there, a floor or a roof.

## Picking and annotation

- **Snaps**: a toposolid's outline's and holes' corners and its shape's points are endpoints, and its split lines are
  lines to run along, as a floor's (`snap.rs`).
- **Picking by face**: with Select Elements by Face on, a click anywhere inside a toposolid's outline in a plan selects
  it when nothing else is under the pointer; off, only its lines do.
- **Spot elevations and spot slopes**: `spot` reads the ground's top at its point and follows it; `spot_slope` reads
  the slope of the facet under it, the toposolid's own or its sub-division's (`Model::top_plane_at`).
- **Tags**: `tag` takes a toposolid, with any field its schedule has (Name, Area, Volume…), at the middle of its outline.
- **Paint**: `paint {id, face: "top", material}` paints its top: a plan draws that material's surface pattern in place
  of its type's (`params.Paint.top`).
- **Visibility/Graphics**: a view's surface pattern override for the Toposolid category (`graphics {view, categories:
  {toposolid: {projection: {foreground, background}}}}`) is drawn over its top in that view, at any detail level.

## Toposurfaces

A toposurface (`site/toposurface.rs`, `Element::Toposurface`, category `toposurface`) is terrain brought in from other
software and **kept for compatibility**: its points in the project's coordinates and its triangles exactly as the other
program made them, so what comes in goes out again unchanged. It has no thickness, no type and no level. It is not a
modelling tool: `add_point`, `edit_boundary`, `split_toposolid` and the other shape commands refuse it ("A toposurface
is kept as imported: Create Toposolid from it to edit the ground"), and `modify` changes its name, contour interval,
Smooth Shading and material, never its points.

- **Made by** `toposurface {points, triangles?, breaklines?, name?, source?, interval?}`, which every importer goes
  through (`toposurface::make`): [`landxml_import`](landxml.md), IFC terrain, a point cloud and elevation data. Without `triangles` the points
  are triangulated, `breaklines` along triangles' edges (260,000 points at most that way). Up to 500,000 points.
- **Checked** (`toposurface::check`): triangles name points it has, each has area in plan, and none lies over another
  in plan ("Toposurface X has triangles N and M overlapping in plan"; found through a grid, two that share an edge or a
  corner do not overlap).
- **Create Toposolid** (`toposolid_from_toposurface {id, type?, level?, simplify?, boundary?, name?}`), Revit's Create
  Toposolid from Topography: its outline (the widest loop of its edges, the holes in it holes through the toposolid) or
  a `boundary` given, and its points inside as shape points. A toposolid holds 250,000 points: more are thinned evenly
  to fit, then `simplify` (the share to keep) lets go those that shape the top least; an outline of more than 2,000
  corners is straightened. The reply's `notes` say what was done. The toposurface stays.
- **Shown**: plans whose view range reaches it draw its edges and its contours every `interval` mm, every fifth a
  Primary Contour and the others Secondary (subcategories `toposurfaceprimary`, `toposurfacesecondary`), and its
  triangles' edges where a view shows them (`toposurfacefolding`, hidden unless shown); 3D views one mesh, shaded as a
  toposolid's top is, with its contours on it; a section its profile, a line, where the cut crosses it. A spot
  elevation reads it where nothing of the plan's level stands. A schedule of `toposurface` lists Name, Area, Points
  and Source.
- **Kept between draws** (`Model::toposurface_kept`, by a stamp of its points and triangles): its pieces, a grid to find
  the one over a point, its edges, and whether any triangles overlap.
- **In a file**: past 10,000 points its numbers are packed (little-endian, deflated, base64), as a point cloud's are;
  `FORMAT` 22.
- **Out**: [LandXML](landxml.md) and IFC (`IfcGeographicElement` `.TERRAIN.`, an open face set; see below).
- **In the window**: Site > Import Toposurface; Properties show its Area, Points, Triangles, Contour Interval, Smooth
  Shading, Material, Name and Source; Modify | Toposurfaces has Create Toposolid, and no shape editing, Edit Boundary
  or Split.

Guesses, to revisit: a toposurface has no contour labels and no Contour Display rows (it has no type), so its
subcategories are three, not a toposolid's four; its material is typed by name in Properties.

## Ground from a point cloud

`toposurface_from_cloud {cloud, classes?, spacing?, boundary?, method?, name?}` (`site/scanned.rs`; Site > Import Toposurface >
From Point Cloud) makes a toposurface of a placed scan's ground, where the cloud stands.

- **Which points**: a LAS or LAZ file says what each point lies on, and class 2, Ground, is read unless `classes` names others.
  A scan nobody classified is refused until `classes: null` says to read every point. The reply counts the points of each class.
- **Thinned**: one point is kept in each square of `spacing` mm (1000), the lowest in it, or by `method: "median"` the middle one
  by height, which a stray low point doesn't pull down. Up to 160,000 are kept, more than a toposolid holds; past that the
  refusal names a spacing that would do.
- **A big scan** has its points in its index, not in the project: the index is read whole when it is at hand. When it isn't, the
  top the project holds is read and the reply's `of` says how many points there are.
- **Triangulated** within the hull of its points (`triangulation::scattered`), so a notch in the survey's edge is bridged: give a
  `boundary` to leave it out.

Classes are kept with the scan ([point clouds](point-clouds.md#classes)).

## Terrain from elevation data

`fetch_elevation {bbox? | radius?, spacing?, zero?, name?}` (`site/heights.rs`; Site > Import Toposurface > From Elevation Data)
fetches the ground's heights round the site from open data and makes a toposurface of them, through the same hook and under the same
rules as `fetch_osm` ([geofetch](geofetch.md#the-grounds-heights)). It is for context, not a survey: most of the world has a
height about every 30 m, and trees and roofs may be in them.

- **Where**: the site needs a map system and a place (Manage > Location); one with none is given it in the box, in the same undo
  step. At most 25 km².
- **How fine**: a height every `spacing` mm (20,000: 1 km² makes 2,601 points), read between the four heights round it.
- **How high**: the data's heights are above the sea. `zero: "site"` takes the site's own height from them; `"ground"` makes the
  ground at the project's origin the project's zero. Unless told, it is the site's where the site has one. The reply says which
  height above the sea is zero, and the site's own height is never changed.
- **Credit**: the project's information keeps it (Data Attribution), and the box and the reply show the sources' own words.

`toposurface_from_heights {grid: {origin_lonlat, step, rows, cols, heights}, …}` makes one of heights from anywhere, a grid of
degrees with metres above the sea (null leaves a hole), and needs no network.

## Surface tools

Heights set between known ones, floors laid on the ground, and the ground coloured by what it is
(`site/grade.rs`, `site/drape.rs`, `site/colours.rs`; the window's are `ui-egui/src/site/surface.rs`).

- **`interpolate_point {id, at, from | from3}`**, Revit's Interpolate between Points: a shape point at `at` whose
  height lies on the line through the two points of `from` (read at `at`'s foot on it in plan, past its ends too) or on
  the plane through the three of `from3`. Each is `[x, y, z]`, a height in the project, or `[x, y]`, the ground's own
  there.
- **`grade {id, from, to | to_xy, slope?}`**: the ground from one point to another made one straight grade. A shape
  point at each end, a split line between them, and every shape point the segment passes over and every split line it
  crosses given the height the grade has there (a crossing becomes a point both lines run through, since no two lines
  may cross). With `to_xy` and `slope` (percent, rising when positive) the far end's height comes from the slope. A
  line that leaves the outline or runs through a hole is refused. The reply gives the grade.
- Both shape a floor or a flat roof as they do a toposolid.
- **`floor_from_toposolid {toposolid, boundary | sketch, offset?, type?, level?}`**, Revit's Floor from Toposolid, and
  **`shape_by_topography {id, toposolid, offset?}`** for a floor there already (`drape::draped`): a shape point at
  every vertex of the ground's top inside the floor (its sub-divisions' too), at each of the floor's corners and where
  its outline crosses the top's edges, and a split line along each of those edges inside it, so the floor's top is the
  ground's, exactly, `offset` over it. A floor holds 2,000 points and 2,000 split lines: past that the lines are left
  out and the points that shape the top least let go (`simplify.rs`), and the reply's `simplified` says from how many
  to how many. A corner with no ground under it keeps the floor's own height, and so do the floor's own points out
  there. A pad joined to the ground is this and `excavate {id: toposolid, by: [floor]}`.

In the window: the Site tab's **Surface** panel > **Surface Tools**, a list: Ground Height (the height, slope and
aspect read beside the cursor, a click keeping the reading in the status bar), Interpolate Point (three steps the
Options Bar and the status bar name: two clicks on points whose height is right, each marked with its height and joined
by a line, then a click wherever a new point goes, its height read beside the cursor before the click; the two stay
picked, so point after point is placed, and Esc picks two new ones), Grade Between Points (two clicks, at the Options
Bar's Slope % when one is typed), Floor from Toposolid (a sketch, with Offset from Ground on the Options Bar) and Shape
by Topography (the floor selected laid on the toposolid under it).

The Site tab is as wide as its tools: one too many and its last panels fold into lists, their buttons out of sight. So
Modify Site stacks Graded Region, Excavate and Remove Excavation, the Surface panel's three tools are small buttons
stacked, and the Landscape panel stacks Terrain Analysis, Place Plant and Planting Area, then Scatter and Step
Walls (Modify | Toposolids keeps Terrain Analysis and Excavate big);
`the_site_tab_keeps_every_panel_in_sight_at_the_windows_usual_width` holds the tab to 1280 px.

### Analysis colours

A view's ground coloured in bands, the view's own (`Graphics::surface_analysis`, set by `graphics {view,
surface_analysis: {kind, bands?, ids?} | null}`; a view template holds none):

- `kind`: `elevation` (mm in the project), `slope` (percent), `aspect` (the compass bearing of the way down, degrees
  from project north; a band whose `from` is over its `to` runs through north; level ground has none) or `cutfill` (a
  graded region's height over the ground it was graded from, mm: under 0 cut, over 0 fill).
- `bands`: `[{from, to, color}]`. With none, six are made over what the ground ranges through, in steps a person would
  choose (1, 2 or 5 times a power of ten); eight sectors for an aspect; three of cut and three of fill. They are worked
  out, never stored: the reply's `surface_analysis.shown` are the bands in force.
- `ids`: the toposolids and toposurfaces coloured; none, every one.

The colours are exact: a top is flat pieces, so each is cut where its plane crosses a band's edge (`geom::clip`), never
coloured by an average. By slope and by aspect a piece falls whole into one band. Cut and fill cuts each piece of the
proposed top where it lies over each piece of the existing one and bands the difference; ground that stands within a
millimetre of where it stood is unchanged and not coloured. A plan fills each colour as one shape, so no seam shows
between two pieces; what lies in no band keeps its own look.

`legend {view, at, kind: surface_analysis}` places a legend of the bands (a table of kind Legend, category
`surface_analysis`): a row a band, its colour beside it, headed Elevation, Slope, Aspect or Cut and Fill. It lists the
bands again whenever the view's analysis changes.

In the window: **Terrain Analysis**'s left column (Site > Landscape, and Modify | Toposolids) has Elevation, Slope,
Aspect, Cut and Fill and None for the plan
on screen (the kind chosen again turns it off), Edit Bands… (a table of from, to and colour, with Add, Remove and Auto)
and Analysis Legend (a click places it).

Not yet: the colours in 3D views. The 3D scene's solids are shared by every view and a view's look recolours whole
elements, so tinting part of one element by band needs geometry of the view's own in both renderers.

## Hardscape

Paving (a path, a drive, a patio) is an element of the **`hardscape`** category (`site/hardscape.rs`): a floor that
says so (`Floor::hardscape`), so all a floor is drawn, cut, shaped, scheduled and exported by serves it, with a category
of its own for Visibility/Graphics, Object Styles, schedules and classification.

- **Types** are floor types that say so (`FloorType::hardscape`), kept with the floors' so no two share a name, and
  listed apart: `type_names("hardscape")` and `type {category: hardscape, name, layers | thickness}`. They have a
  floor type's layers. A new project has `Paver - 75mm`, 75 mm of Paving. A floor of a hardscape type, and a hardscape
  of a floor type, are refused by `Model::check`.
- **`hardscape {host, centreline, width, offset?, type?}`**: on toposolid `host`, `width` wide along the line, its
  corners mitred (`path::outline`). An end drawn past the ground's edge is cut back to the edge, and an end on the edge
  ends along it, so a path may be drawn from outside the site (the old `path` refused that).
- **`hardscape {host, boundary | sketch, openings?, offset?, type?}`**: an area on the toposolid.
- On a toposolid its top is the ground's (`drape::draped`, as Floor from Toposolid) raised by `offset`, its Offset
  from Ground; the ground is cut where it lies in it (it is among the ground's `excavated_by`); and after any command
  that reshapes the ground, a sub-division of it or the hardscape, it is laid on the ground again
  (`hardscape::follow`, run by the engine after each command). So its top is not shaped by hand while it is on a ground.
  Moved or its boundary edited, a centreline's hardscape keeps the outline it has and is an area from then on. A copy
  cuts the ground as the first does. With its ground deleted it stays as it lies, a hardscape drawn free.
- **`hardscape {boundary | sketch, level?, offset?, type?}`**: drawn free as a floor is, on a level at an offset.
- `modify {id, hardscape: {centreline?, width?, offset?}}` changes one on a toposolid and works its outline out again.
- Refused, saying where: an outline or a path's edge outside the toposolid, a centreline that leaves the ground between
  its ends or turns back too sharply for its width, a sub-division as host, a floor type.
- It is an exterior floor (rain falls on it: [stormwater](#stormwater)). A plan draws paving that lies on a ground
  whatever the view range, as it draws the ground. IFC writes it as an `IfcSlab`, user defined, of object type
  `PAVING` (IFC4.3 has `PAVING` among a slab's kinds; IFC4 and IFC2x3 have not), and reads one back as a floor.

In the window: Site > Surface > **Hardscape**, a list: **By Centerline (on Toposolid)** (lines joined end to end; the
Options Bar has Width, 1.5 m when blank, and Offset from Ground), **By Area (on Toposolid)** (an outline) and **By
Sketch** (an outline anywhere, with Offset from Level). The first two take the toposolid selected, or the project's only
one. While it is sketched Properties shows the hardscape types, and the one picked is the new one's
(`ui-egui/src/site/hardscape.rs`).

## Curbs

A curb is an element of the **`curb`** category (`site/curb.rs`): a run, as a beam is, whose section is a curb's.

- **Types** (`types.runs["curb"]`, `type {category: curb, …}`): `width`, `depth` (its height), `material`, a `shape`
  (`square`, `splayed`, `half_battered` or `bullnose`: `profiles::Shape`, the cut corner on the paving's side, sized by
  `web` and `flange` or by `radius`) and **`lift`**, its Vertical Offset: how far its top stands over the edge it is
  placed on. Changing a type's `lift` moves its curbs by as much. A new project has a square, a splayed, a half battered
  and a bullnose one and a flush edging.
- **One element, one sweep.** A curb's line may bend as often as it likes (`Run::curb`, a `CurbLine`: the points between
  its ends, whether it closes, its host and edges, whether it is turned over). `curb::Swept` carries the section along it
  as a railing's rail is ([railings](levels-walls-roofs.md)): each stretch mitred on the plane halving each bend, so its
  corners are the very ones the next stretch starts in, but the section kept upright and a line allowed to close. So a
  corner has no notch, a curve cut into facets has no faces across it, and the 3D view shades it as one surface. A turn
  too sharp to mitre (past about 143 degrees) ends each stretch square. A straight curb drawn free has no `CurbLine` and is
  the run it always was; so is each curb of a file from before this, which stays in the pieces it was made in until it is
  taken off and put on again.
- **`curb {points, closed?, …}`** draws one along the points. Points that start where a free curb of the type ends, at its
  height, make that one longer, and close it when they come back to its start: so the window's Draw, a click at a time,
  makes one curb.
- **`curb {host, edges?, type?}`** stands curbs along edges of a hardscape, a floor, a toposolid or a sub-division: its
  outline's and those of the holes in it (`edges` counted from 0 round the outline counter-clockwise, then on round each
  hole of its `openings` clockwise, so the host is always to the left; all that have none when left out): off the host,
  outside its outline or inside its hole, and against the edge, its top the host's top there plus `lift`, a point wherever that changes slope. Edges beside each
  other with the same type have one curb; an edge put beside a curb makes it longer, and one between two makes them one (the
  lower id stays). Where another type goes on round a corner each is cut on the plane halving it (`CurbLine::before`,
  `after`). An edge that has one is refused. `remove: true` takes the curbs off those edges: one that loses an edge from its
  middle is two.
- **It follows its host** (`curb::follow`, run by the engine after each command, once the hardscapes are laid): on the same
  edges, laid along them as they are now, at the top as it is now. Moved, turned, mirrored or reshaped with as many
  corners, an outline has the same edges. Drawn again (Edit Boundary, `modify {boundary}`), or with other corners, its edges
  are found again (`curb::carried`): those still on an old edge's line are that edge; what lies between two of these is what
  lay between them, by its place along; an edge a corner is put in is curbed on both sides of it; paving along a line keeps
  its two sides and its two ends. A hole is the hole it was by its place among them, or, where there are more or fewer or
  they are drawn again, by where it lies (`curb::same_holes`). A curb whose edges are gone goes, as with a hole filled in. Moved by itself, or its host deleted, it is a curb drawn
  free from then on, where it lies. A copy made with its host is on the copy; one made without it is free.
- **`flip {ids}`** mirrors it where it stands: its line stays and its section is turned over about it, so its splay, batter
  or rounded corner is on its other side. It is refused where the section is the same either way round. An edge added beside
  a curb turned over goes on turned over.
- Its level's plan draws a curb seen from above whatever the view range, as it draws the ground, and another level's plan
  where that one's range reaches it, its top in its material at fine detail; sections and the 3D view cut and show its shape; IFC writes it as an `IfcMember` (user defined, `CURB`), a
  straight one with its section's outline as the profile, one that bends as the closed surface it is drawn with; schedules list curbs by type and length.

In the window: Site > Surface > **Curb**. Its Options Bar has **Draw** (a line, click by click, as a beam), **Add to
Edges** (each click on an edge stands a curb of the type in Properties along it; the edge under the cursor lights up)
and **Remove from Edges**. On a curve, which an outline holds as short straight edges, one click takes all of it
(`curb::curve_at`: edges going on that turn under 30 degrees each and are about as long). **Space** mirrors the curbs
selected. Type Properties has Shape, Width, Height, Vertical Offset, the splay's or the corner's
sizes, and Material. The Type Selector shows each curb type's section beside its name, and Shape is picked from pictures of
the four (`ui-egui/src/site/curb_pick.rs`, drawn from `curb::section`).

## The site tools in the 3D view

The Site tab's tools work in the 3D view as in a plan (`ui-egui/src/site/in3d.rs`):

- **Sketches** (Toposolid By Sketch, Property Line, Sub-Divide, Split, Floor from Toposolid, Hardscape) are drawn on a
  level plane: a level's, or for one on a toposolid a plane half way up its top, so a click lands near what the picture
  shows under the cursor. The lines are plan lines either way: what is made lies on the ground, not on that plane. Their
  lines picked, Move, Copy, Rotate and Mirror take them there as in a plan, by points on that plane
  ([the desktop](desktop.md), the sketch's contextual ribbon).
- **Point tools** (Ground Height, Interpolate Point, Grade Between Points, Label Contours, Toposolid By Points, Curb's
  Add to and Remove from Edges) take the plan point of what the picture shows under the cursor, or of the lowest level's
  plane where it shows nothing; the points they hold are marked on the ground.
- Excavate picks what digs there, and Shape Editing's tools were there already.

Not in the 3D view: Analysis Legend (a legend belongs to a plan) and the stormwater display, which are a plan's.

## What may be built on a property

A property line can say what may be built inside it, and `site_check` (`site/limits.rs`) holds what is built to it.

**The limits** are fields of the [property line](property-boundaries.md), set by `property_line` and `modify`:

- `setbacks {front, side, rear, per_edge}`, mm, and `edge_roles`, what each edge faces: `front`, `side` (the default) or
  `rear`. `per_edge` gives an edge a setback of its own. When the number of corners changes, both lists go.
- `max_height` over `height_base` (project z; the property's level unless given).
- `max_coverage_pct`, the building's footprint of the site's area, and `max_far`, the floor area ratio.

What a property doesn't say comes from its architectural code's `zoning` section
([building codes](building-codes.md#zoning)); the generic code has none, so nothing is limited until someone says so.

**The buildable area** is the property less a strip along each edge as wide as its setback (`overlay.rs` cuts them out), so a
concave plot, and one the setbacks cut in two, come out right. With a height limit it is a **volume**. A view draws both, the
area dashed in a plan and the volume see-through in 3D, once `graphics {view, buildable: true}` or Visibility/Graphics >
Property Lines > Buildable Area turns it on. It is no building: it stretches no level, moves no camera while hidden and is not in
IFC.

**The name and area** in the middle of a property are optional: `label: false` leaves them out of one property (Show Name and
Area in Properties), and Visibility/Graphics > Property Lines > Name and Area out of one view.

**`site_check {property_line?, ignore?}`** answers for each property: `site_area_m2`, `buildable` (rings), `buildable_m2`,
`buildable_m3`, `footprint_m2`, `coverage_pct`, `gross_floor_area_m2`, `storeys`, `far`, `height`, `ground` (the ground's average
height along the boundary) and `issues`, each with the elements' ids, how far (`by`), where (`at`) and which `edge`:

| Kind | What it says |
|---|---|
| `outside_property`, `over_setback` | a part of an element is past the line, or in a setback |
| `underground_outside_property`, `underground_over_setback` | the same, of an element that lies wholly under the base: often allowed |
| `over_height`, `over_coverage`, `over_far` | more than the limit |
| `setback_under_code` | the property's own setback is less than its code's |

It checks the 3D shape of each element, not its axis: a roof's eaves over the line are found. What it leaves out: the
ground, plants, linked models, the city's masses from OpenStreetMap, what is demolished, and what `ignore` names (ids or
categories: walls that are fences).

How the figures are made: the footprint is the walls, floors, columns and masses that rise over the base, and the floors of
the storeys whose walls do, as one shape; eaves are not in it. A storey's floor area goes to its walls' outer faces. A level
with floors and no walls (a roof deck) and a storey most of which lies under the base (a basement) are not counted. Local
rules differ on all of these: the figures are for design, not for a permit.

In the window: **Site > Modify Site > Site Check** (`ui-egui/src/site/limits.rs`) picks a property, draws it with its edges by
what they face, takes the limits, and lists the issues, each with Show. The selected property's Properties have the limits too.

## Paths and curbs on sub-divisions

The first paths were sub-divisions, and the commands remain for scripts and for files that have them; the window makes
[Hardscape](#hardscape) and [Curbs](#curbs) now. `curb` is the element's command, so a sub-division's kerbs are
`path_curb`.

A **path** is a sub-division drawn as a line with a width (`site/path.rs`, `Toposolid::path`): `path {host,
centreline, width, offset?, cross_slope?, crown?, type?, curbs?}`.

- Its **outline** is its centreline offset half its width each side, the corners mitred (`path::outline`). It is worked
  out by the commands that set the path (`path`, `modify {id, path: {...}}`), never by `Model::check`, and kept as the
  sub-division's `boundary`, so everything that reads a sub-division reads a path.
- Its **top** is the ground's raised by `offset` and tilted across by `cross_slope` percent: falling to the right of
  the way the centreline runs when over 0, to the left when under; with `crown`, both ways from the centreline. The
  tilt is worked out stretch by stretch of the centreline, each side of it a quadrilateral out to the edge
  (`path::pieces`), and along its length the path follows the ground. Its bottom keeps the ground's own slope, so it
  lies flush in the ground it cuts; a cross fall deeper than the path is thick is refused.
- Refused, saying where: a centreline that turns back too sharply to mitre, an outline that crosses itself, and a path
  that leaves its toposolid ("Path X runs outside its toposolid at (x, y)"). A width is over 0 up to 100 m, a cross
  slope within 20 %.
- An **area path** is a sub-division as it is: `path {host, boundary | sketch}` makes one.
- A plan draws the centreline in the subcategory Toposolids > Path Centrelines, hidden unless a view shows it.

A **curb** is a kerb standing against an edge, on the ground beside the path: `width` wide, `height` deep, its top
`reveal` over the path's top at the edge, its section `square`, `splayed` or `half_battered`, in a `material`.

- A path's are its `curbs: {left?, right?}`; a paved area's go on its outline with `path_curb {id, from?, to?, …}` (from one
  corner round to another, or all the way round; `remove` takes them off) and are kept in `Toposolid::curbs`.
- It follows the edge's line in space, cut into straight stretches (`path::stretches`); it **stops where its body lies
  in another path or paved area** of the same toposolid, so where a lane meets a road the road's curb opens for it and
  the lane's curbs end at the road.
- **Dropped kerbs**: `ramps: [{at, width}]`, where along the edge the curb lies flush with the path. Either side it
  rises to its reveal at the slope the project's building code allows a ramp (`ramps.slope_max` of the architectural
  code, read through `Model::rules`): a 150 mm kerb comes down over 1.8 m at 8.33 %, over 3 m at 5 %.
- Plans draw each curb's two top edges; the 3D view and sections its solid (`path::solid`, a closed mesh a section
  cuts); a schedule of toposolids has Path Length and Curb Length; IFC writes a sub-division's curbs as one
  `IfcBuildingElementProxy` of object type `Kerb` (IFC4.3 has `IfcKerb`; IFC4 and IFC2x3 have none).

A **terrace** is a sub-division whose top is level at a height of its own (`Toposolid::flat_top`): the ground over it
is taken away and the ground under it filled up to it (`topo::left_under`). `terrace {host, lines, heights}` makes one
between each two of the lines drawn across a slope, and a retaining wall along each line (`retaining_wall`), its top
at the higher ground beside it and its foot under the lower. `subdivide {…, flat_top}` makes a pad the same way, and
`modify {id, flat_top}` moves one.

Properties show a sub-division's Level Top, Path Length and Curb Length.

Not yet: a hardscape's cross slope and crown (a sub-division path has them), dropped kerbs on curb elements, arcs and
splines in a centreline other than as the sketch facets them, and a Terrace tool in the window.

## Irrigation

Irrigation pipes that follow the ground at a depth, drip lines, sprinklers and valves: [irrigation](irrigation.md).

## Stormwater

Where rain runs on the ground is worked out, never stored (`site/flow.rs`; the commands in `site/stormwater.rs`).

- **The surface** is the tops of the toposolids (their sub-divisions, paths and terraces with them) and of the floors
  marked **exterior** (`Floor::exterior`, the Exterior row of a floor's Properties: a terrace, a paved yard), which
  cover the ground under them, as flat convex pieces with their planes (`flow::Net`). Toposurfaces join it where the
  project has no toposolid, or when `ids` names them. It is kept with the model until an element changes
  (`Derived::flow`), and so are the catchments worked out on it.
- The pieces need not share corners: a sub-division's edge cuts its host's triangles where it likes. So each edge
  knows, stretch by stretch, the piece across it (`Net::across`), and the rim of the ground is where there is none.
- **Following water** (`Net::trace`): on a piece it runs straight down the slope (a piece falling less than 1e-6 is
  level and holds it) to the edge; across the edge if the piece there carries it on; **along** the edge if that piece
  falls back to it (a valley) or stands more than 1 mm above (a step, a kerb's foot: water turns along it); over a
  step down onto the piece below. At a corner it takes the steepest way down among the pieces that meet there, into
  one or along an edge. It ends at a **drain** (a component of the drain category standing on the surface, within
  500 mm of its height, which takes what passes within its own size, or within `drain_radius`), at a **sink** (a
  low point with no way down, or a level piece), or over the **edge** of the ground.
- **Valleys** are the stretches two pieces both fall to, and the foot of a step a piece falls to; **ridges** those
  both fall from.
- **Catchments** (`Net::catchments`): each piece goes whole to the outfall the water from its middle comes to, and
  water that runs onto a piece is taken where that piece's goes, so the ground is followed once however big; a ring
  of pieces each running onto the next is settled by following the water itself. The rim's outfalls are its runs of
  stretches water crosses that touch each other, each at its lowest point.
- A sink's **ponding** is the water that stands before it spills: up to the lowest point of the edge of its
  catchment (over a step, the step's top), its area the part of the catchment's pieces under that height.

`flow {ids?, spacing?, view?, drain_radius?}` tells the sinks, valleys, ridges, the paths from a grid of seeds and the
outfalls. `catchments {ids?, rainfall?, coefficient?}` tells each outfall's area, its runoff coefficient weighed by
area and its flow by the Rational Method, `Q = C · i · A`, with a `storm_size_hint` that `storm_size` takes.
`drainage_check {ids?, tolerance_m2?, spacing?, reach?}` warns of **ponding** (a sink with more standing water than
the tolerance), **water running at a wall** (a path from open ground that meets a wall standing in the ground it runs
on; paths that start under a floor not marked exterior are under the building and left out) and **flat paving** (a
paved piece falling less than the code's least slope).

The numbers are a building code's, in the Plumbing tab's **Stormwater Runoff** section (`site/runoff.rs`,
`data/codes/plumbing/hec-22.json`): the runoff coefficients by kind of surface and the least slope of paving, from
FHWA's HEC-22 (4th edition, Tables 4.1 and 5.2), a public-domain design manual, so every number is marked practice.
A coefficient is a range there; `coefficient` takes its high end (the default, for a peak flow), its middle or its
low end. Which material is which kind of surface is read from the material's name by the section's words (Grass,
Asphalt, Concrete, Paving, …, in English or the project's language), a lawn's row by the piece's own slope; a
material no word matches is the section's `ground`, or `paving` for a floor. These words are BIMCraft's reading, marked
assumption, and the project's to change. The rainfall is given, the project's Site and Climate's, or the storm code's
default up to the area that code allows it for.

A plan draws it where its view asks: `graphics {view, flow: {arrows?, valleys?, sinks?, spacing?}}`. The arrows stand
on a grid `spacing` mm apart (10 mm on the view's paper without one: 2 m at 1:200), the valleys are a heavier line,
and a sink is a circle with a cross and the area of the water that stands there. They are the subcategories Flow
Arrows, Valleys and Sinks of toposolids, each drawn for the element whose top it lies on, so a view hides or restyles
them as any other. In the window they are in Terrain Analysis's left column, with Flow Spacing, Catchments and Drainage
Check, whose Show opens the plan at the place (`site/stormwater.rs` of the desktop).

Not yet: the arrows in a 3D view; a wall or a kerb's body turning the water (only a step in the ground does); a
triangle split where the flow from it parts to two outfalls (it goes whole to one, by its middle); gravel and water
among the kinds of surface (HEC-22's table has neither).

## Planting

The plant library, the project's plant databases and the planting category have a write-up of their own:
[planting](planting.md).

## Fast edits

One point of a survey of thousands is edited as quickly as one of a dozen: under 50 ms on 18,769 points in a release
build, the move, the plan's top and its contours together (`a_point_move_on_19k_points_takes_under_50_ms_in_release`, an
ignored test, since it measures; `timing_of_one_point_edits_on_big_surveys` prints the parts for several sizes. Both by hand:
`cargo test --release -p bimcraft-core --lib -- --ignored --nocapture <name>`).

- **Only what the edit touches is triangulated again** (`triangulation::Net`). A large top's triangulation is kept with its
  neighbours (`Derived::net`). A point moved, added or taken out, or a split line changed, opens the triangles round it and
  closes them again; `Net::edited` gives up, and the top is triangulated whole, where the outline changed or more than one
  point in 20 did. The result is the one a whole rebuild makes, triangle for triangle
  (`local_retriangulation_equals_a_full_rebuild`, 300 random edits).
- **A height changed triangulates nothing**: a top's triangulation in plan is kept by its outline, holes, points' places and
  split lines (`Model::triangulated`), and its planes by its heights too (`Model::kept_planes`).
- **The command names only what changed**: `edit_shape {id, change: [{from: [x, y], at?, z?, remove?}]}`, so a move doesn't
  carry the whole survey there and back.
- **A drag shows what it would leave**: while a point is held, in plan and in 3D, the creases and the contours it changes are
  drawn where they would be, only those that change (`ShapeCache`, `crates/ui-egui/src/shape.rs`), and letting go is one
  command.
- **The cursor and the labels look nothing up in the whole survey**: what Modify Sub Elements can pick (`view3d::ShapePicks`:
  points, corners, edges and folding lines, each where the top is) is worked out once for a state of the model and kept with
  the marks, and each move of the cursor only measures how far they are; the height labels of a frame read one
  `Model::shape_tops`. By hand: `a_hover_over_19k_points_takes_under_10_ms_in_release`.
- **Crowded marks thin out**: past 300 points in sight none but the selected has its height written beside it, and the dots
  shrink and the creases go as the points come closer on the screen, so a survey seen whole still shows its contours.

### Big grounds

A survey is often a hundred thousand points and more, so a toposolid takes 250,000 (`MAX_TOPO_POINTS`). What keeps that
usable is one rule: **a thing done at a place looks only at the ground there.** Code that walks a whole top for each point,
line or cutter is quick on a dozen points and never comes back on a survey. What there is to keep to it:

- **A top's pieces are found by where they lie** (`site/pieces.rs`: `Top`, `Pieces::near`), through a tree of boxes made the
  first time it's asked. A sub-division, a path, a height under a point, a curb, a split, a sloped excavation and the ground
  under a component ask it.
- **A sub-division cuts only the pieces it lies over**, and the cut top is kept (`Derived::tops`), so many sub-divisions cost
  what they cover, not the whole ground each.
- **A drag is worked out on a patch** (`shape_change.rs`): the points round the held one are shaped apart, and where the patch
  comes out the same as the ground at its rim, only the creases and contours inside differ. Where it doesn't, the whole ground
  is worked out, as before; a test holds the one to the other over random moves.
- **3D picks search a big element's triangles by place** (`view3d/screen.rs`, `Near`), and its mesh pairs each side with the
  piece across it (`topo::ground_mesh`) instead of looking round every one.
- **Letting go hands no list of points about**: the schedules and Properties don't write a ground's points out to read its type.

Measured in the window on an M4 Pro, release build, 28 December 2026 (three sub-divisions at 99,856 points, twenty at 247,009):

| | 99,856 points | 247,009 points |
|---|---|---|
| Import from a points file | 1.2 s | 3.5 s |
| A frame with a point held, plan / 3D | 6 / 16 ms | 12 / 37 ms |
| Letting go of it, until the plan shows it | 0.3 s | 0.8 s |
| Letting go of it, until the 3D view shows it | 0.6 s | 1.7 s |
| Undo | 0.2 s | 0.6 s |
| 3D view first drawn | 0.5 s | 1.5 s |

At half a million an import took 9 to 19 s, a frame in 3D 0.2 s and the window 9 GB, which is why the limit is where it is.

`a_big_ground_worked_on_in_the_window` (`crates/ui-egui/src/tests/topo_perf.rs`, ignored, since it measures) does it all by
hand in the window, plan and 3D: import, sub-divisions, drags, undo. `TOPO_N` is how many points, `TOPO_SUBS` how many
sub-divisions: `TOPO_N=250000 TOPO_SUBS=20 cargo test --release -p bimcraft-ui-egui --lib -- --ignored --nocapture
a_big_ground`.

## Simplify

`simplify_toposolid {id, keep}` keeps `keep` % of the points, those whose height differs most from the plane through their
neighbours first; split lines and their ends stay.

## Create from Import

`toposolid_import {file | text | import, …}`: a points file (CSV or text, columns `xyz`, `yxz`, `pnezd` or `penzd`, in mm,
cm, m, in or ft) or a CAD import's points, lines and polylines at their elevations (`layers` to pick some), through #454's
surface: contours kept as edges and simplified within `simplify` mm, closed loops under `ignore_loops_under` m² left out,
clipped to `boundary`, its outline the toposolid's. A toposolid takes up to `MAX_TOPO_POINTS` (250,000) points; more are
simplified to it ([big grounds](#big-grounds)).

A points file is placed by `position` (`site/import.rs`, `place`), as Import CAD's Positioning: `center` (the default) puts
its middle on `at` (the origin) and its lowest point on `level`, so a survey in a map's coordinates, kilometres off and a
hundred metres up, lands where the views look; `origin` takes its coordinates as the project's; `shared` reads them as the
active site's (`Georeference::to_internal`: turned, scaled in plan), so they land at the site's heights whichever level
hosts the toposolid (the level's elevation comes off each point). `acquire: true` with `shared` first sets the site from
the survey, its middle and foot rounded to the metre (`Georeference::acquire`), so it lands on the origin and the next
survey of the site follows. A drawing's points are where the drawing is placed, so `position` is refused with `import`.
`boundary` is in the project's coordinates.

**Outliers.** `outliers: {k?, sigma?}` (or `true`) leaves spikes and holes out before the surface is made
(`import::outliers`): a point whose height is more than `sigma` (3.0) times its `k` (8) nearest neighbours' median
absolute deviation off their median, and that stands alone there, none of those neighbours being as near its own height.
So a blunder goes and a ridge, a kerb or a wall's top, each of whose points has a neighbour at its height, stays. The two
numbers are statistics' settings, not a standard's values. The reply lists what was left out (`outliers: {count,
dropped: [{at, z, median}]}`). Left out, or null, every point is kept, so a script written before the filter imports
what it did. On the desktop Create from Import has Drop outliers, ticked as it comes, and says afterwards how many it
left out and where the first of them stood.

## Ground from flat contours

Most surveys come as a drawing whose contours are all drawn at 0: main ones alone, or main ones on one layer and those between
on another, broken where their height is written. `flat_contours` (`site/flat.rs`) works their heights out from how they lie; nobody
draws lines across them.

1. **Which pieces are one contour** (`flat/join.rs`). Pieces of a layer that touch end to end are one. The other ends are paired
   across the gaps between them, all at once and as cheaply as can be in all: a pair costs its gap's width, more the less the two
   ends run on towards each other, less where a number is written in the gap; it never crosses a contour or another pair. An end
   left loose costs much inside the survey and little at its edge, where the ground beyond is empty. So a gap may be wider than
   neighbouring contours are apart. The widest bridged is 2.5 times the drawing's usual gap, unless `gap` says. A pair is joined
   by a straight segment, which the ground keeps as part of the contour.
2. **How the ground runs** (`flat/rise.rs`). Lines are cast to both sides all along every contour, to the first other contour they
   meet: two that face each other over bare ground. Between them the height differs by one interval, or by none over a ridge or
   through a valley. The closer and the more alongside, the surer the slope goes on across; the surest are believed first and make
   a tree over the contours, and that gives each its place and its uphill side. The rest must fit it: what doesn't is an issue.
   Main contours with others between them check it: where one isn't `major_every` places from the next, a ridge was taken for a
   slope, and the least sure link that puts it right is turned.
3. **How high it is** (`flat/written.rs`). A number written in a contour's gap, or against it, is its height; how far apart they are
   from one contour to the next is the interval, and most must agree, so coordinates and parcel numbers drop out. In metres,
   or feet for a drawing in feet or inches. Two facing contours of known height say themselves whether a ridge lies between. `known`
   gives the heights of contours at places, over what is written. With neither, the lowest contour is at `lowest` (0, or what puts
   the main contours at whole multiples).

Which way is up, where no two known heights say it, is a guess (`guessed_up`): water cuts valleys sharper than ridges, so contours
bend sharpest where they point uphill, and closed ones stand round tops more often than hollows. `flip` turns it. What the lines
can't say at all: a ridge between straight, parallel contours with no main one and no height near; give one height either side.

**Issues** name the place: a contour that ends inside the survey, contours that don't fit together, a written or given height the others
don't agree with, an interval other than the one written. `shift` says how much every height is off where all the main contours miss
whole multiples by as much. `elevated` says the lines have heights of their own: `toposolid_import` without `flat` reads them.

`toposolid_import {import, layers, flat: {interval, major_layers, known, zero, …}}` makes the ground; `zero` is the survey's height that the
project's zero stands at.

In the window (`ui-egui/src/site/flat.rs`): **Site > Model Site > Flat Contours**, or the link in Create from Import. It guesses
the layers from their names (`flat::guess`: major, main, index, principal, maestra…; minor, sub, curva…) and shows every contour in the
colour of its height at once, the gaps joined dotted. Where the drawing has heights written there is nothing to say: Make Toposolid.
Where it has none, type Lowest contour at, and press Turn Upside Down if hills are hollows; or click a contour or two (the highest and the
lowest) and type their heights. Joining is done again only when the drawing or its layers change (`flat::trace`), heights at each key
(`Traced::heights`).

`tools/contours/flat_contours.py` makes the drawings the tests read (`crates/core/tests/files/flat-contours.dxf`, and
`flat-contours-valleys.dxf` with `--valleys`: main contours alone, gaps wider than the contours are apart): made-up ground, in metres. The
tests hold each contour's height and the ground made to the ground they were drawn from. `BIMCRAFT_CONTOURS_DXF` and
`BIMCRAFT_CONTOURS_LAYER` name a real survey whose lines have heights, read as if they had none and held to them.

## Edit Boundary and Smooth Shading

`edit_boundary` takes a toposolid as a floor: its outline sketched again, one ring. The points inside stay; each new corner
gets a point at the old top's height there (or the nearest old edge's), so the ground keeps its shape. A sub-division's
outline changes alone.

Smooth Shading is each toposolid's own (`smooth`, a checkbox in its Properties, `modify {id, smooth}`), so one can be an
earth ramp with its breaks shown and the next smooth ground. In 3D a toposolid is one mesh of its slabs
(`site::topo::ground_mesh`): with Smooth Shading its top shades with normals averaged at each point and has no Folding
Lines; without, each facet shades flat and its folds draw as Folding Lines where a view shows them. A linked model's
toposolids come with their own setting, so a smooth one is smooth in the host's 3D view.

## Landscape tools

What a landscape plugin adds to Revit, as commands of the core (`site/analysis.rs`, `ground.rs`, `scatter.rs`,
`numbering.rs`, `retaining.rs`; tests in `landscape_tests.rs`). Each is made of what the project already has, so what it
makes are ordinary components, groups, walls and railings (a hedge is an element of its own), and each call is one Undo step. `ground_at`, `scatter`,
`hedge` and `retaining_wall` are the site plan's commands (its WP17, WP26 and WP22), with what each adds to its contract
said below.

On the desktop they are the Site tab's Landscape panel (`ui-egui/src/site/landscape.rs`), each a box over what is
selected: Terrain Analysis over the toposolids selected, or every ground with none selected (two columns that fill the
box: on the left what colours the plan and shows rain water, the old Analysis list; on the right the ground's totals,
both tables side by side, read again with the breaks typed, and the cut and fill of a graded region),
Scatter over the one toposolid or sub-division selected, and
Step Walls over the walls selected (`retaining_wall`'s `walls`, with `step` and `bottom: stepped`). Number, over the selection in
the order it was selected, is on Annotate > Tag. `ground_at` and
numbering `along` a line are the commands' alone so far.

### Terrain analysis

`terrain_analysis {id | ids, slopes?, elevations?, subdivisions?}` reads how steep and how high a ground is: its area in
plan and on the slope, its lowest, highest and mean height, its mean and steepest slope, and the area in each band of
slopes (percent) and of heights (mm). A top is flat pieces (`site::topo::top`), so a piece has one slope and falls whole
into one slope band; by height it is cut where its plane crosses a break (`geom::clip`), so a band holds what truly lies
between its heights, and the bands add up to the ground. A toposolid is read with its sub-divisions, each at its own top
(`subdivisions: false` for its own top alone); several are read as one. With no breaks given it makes a handful of round
bands of its own (`own_breaks`: steps of 1, 2 or 5 times a power of ten), so no practice's slope classes are in the code.

### Ground height

`ground_at {at | points, id?}` tells the ground at a point: how high the top of the toposolid, sub-division or
toposurface under it stands (the highest where they overlap; `id` reads one toposolid with its sub-divisions, or one
toposurface, alone: `Ground::read`), its slope in percent and in degrees, and its aspect, the compass bearing of the
way down, from project north (`aspect`) and from true north as the active site turns the project (`aspect_true`). Past
the ground's edge every one of them is null, which is no error: a script asks about many points and reads which are on
the ground. `site::ground::Ground` holds the tops once and answers for many points; Scatter, Hedge and the retaining
wall stand on it, and `Ground::breaks` tells where a line crosses from one flat piece of a top to the next.

### Scatter

`scatter {boundary, families, density, seed?, min_spacing?, host?, rotate?, …}` scatters components over an area: rocks,
site furniture, a car park's lamps. `families` are picked by `weight`; the area is `boundary`, or toposolid or
sub-division `host`'s own outline, no nearer the edge than `inset`. At random there are `density` a square metre times
the area in places, none nearer another than `min_spacing` (fewer when they will not fit); `rotate: random` turns each
its own way. The random ones come from `seed` through a generator of the module's own (SplitMix64): the same seed places
the same scatter, so a script, a test and Redo agree. Each stands on the ground under it plus `offset` (`ground: false`,
on the level). What it places is one model group (Scatter, Scatter 2…), so a click picks the lot and Tab one of them.
Beyond the plan's contract it has `pattern: grid`: a place every `spacing` (one number, or along the rows and between
them), its rows turned by `turn` and every other one shifted half a place with `stagger` (a planting triangle). `scale`
is left out: a component has no scale of its own yet. One call places 2000 at most; a grid too fine for its area is
refused before it is counted.

### Hedge

`hedge {line, plant, spacing | density, rows?, stagger?, rotate?, age?, planted_height?, …}` makes a hedge
(`Element::Hedge`, `site/hedge.rs`): one element, a line planted in rows. A plant every `spacing`, or `density` of them a
metre, from the line's start to its end (a place on a corner takes the leg that reaches it; a line that comes back to its
start has one plant there); up to three `rows` a spacing apart with the middle of them on the line, every other one half
a place on with `stagger`; `rotate: along` turns each the way the line runs there, `random` each its own way by `seed`.

Its plants are not elements. As a planting area's, they are worked out from the hedge's own values each time
(`hedge::bed`, a `planting::Bed`, which is what plans, 3D views, IFC, the season and the planting schedule read of either),
so changing its line, plant, spacing or rows, by `hedge {id, …}` or `modify`, moves them all. They stand on `host`, the
toposolid its line is over unless told otherwise (`ground: false`, on the level; `ground: true` with an `id`, the one under
it now), and follow it when it is reshaped. A hedge holds 2,000 plants at most. `hedge {id, bake: true}` makes them
components in one model group named as the hedge, or `Hedge – <family> <type>`, and removes it. In IFC it is an
`IfcGeographicElement` (`Hedge`, set `BIMCraft_Hedge`) made of its plants.

On the desktop Site > Hedge sketches one. Selected, Properties has its plant, spacing, rows, stagger, rotation, age and
planted height, and Modify's Hedge panel has **Edit Line** (its line redrawn, as a railing's path) and **Bake**.

What is no plant in rows (a road's lamps: `plant` a family of another category) is placed as single components in one model
group named `Hedge – <family>`, as `scatter` places them. Hedges of projects made before are such groups and stay so.

### Numbering

`number {ids | along, parameter, start?, step?, prefix?, suffix?, digits?}` numbers elements in a row into a project
parameter: trees, lamps, parking spaces. `ids` are numbered as they are named; a line `along` numbers what it crosses in
the order it meets them (their 3D boxes in plan, `view3d::bounds_among`), and only what can hold the parameter, so the
ground under a row of trees is left alone (`categories` narrows it further). A text parameter holds prefix, the number
padded to `digits`, and suffix (`T-001`); an integer or a number parameter the number itself.

### Retaining walls

`retaining_wall {host?, line | walls, step?, top_offset?, type?, bottom?, embed?, round?, railing?}` makes a wall over
sloping ground whose top follows the ground: one wall for each leg of `line`, or the straight `walls` that are there,
each shaped as it stands (a wall with a door or a window in it is refused, since its base moves). Its top runs
`top_offset` over the ground under its line, read exactly (`retaining::under`: a point at each place the ground breaks,
two where a sub-division's edge makes it jump). With `step` the top steps instead, in level runs of `step` at most (each
leg in equal ones), each over the highest ground beside it, read along its middle and both its faces
(`retaining::beside`); `round` takes each top up to the next multiple, so the tops step by round heights, and `railing`
puts a railing along each run. The `bottom` runs `embed` under the ground: following it (`ground`, the default), level
under each run's lowest ground (`stepped`), or in one straight line under the lowest ground of the whole wall
(`straight`). The wall is an ordinary wall with an edited profile (`walls/profile.rs`), so it draws, joins, schedules
and exports as one, and `modify {id, profile: []}` takes its shape back. A line that leaves the ground, and a wall that
would have no height somewhere, are refused.

The ground is read when the command runs: the wall keeps its shape when the ground changes later, until a wall's base
can attach to a toposolid (the plan's WP10). `host` is optional (without it the whole ground is read), and `walls`,
`bottom`, `embed`, `round`, `railing` and `footing` are beyond the plan's contract. `terrace` comes with the paths (the
plan's S-8).

`footing`, a strip footing type's name, puts a wall footing under each wall with a straight bottom, its top on the
wall's base (`strip_footing`, glued to the wall as any is), and under each level run of a stepped one, its top on the
base there; a bottom that follows the ground has none, since a footing is level. The desktop's Step Walls box offers
both: Bottom, stepped with the top or straight under the lowest ground, and a Wall footing of any wall footing type the
project has, the default one too.

## The type: what it is made of

A toposolid type (`Model::types.toposolid`, a `FloorType`: `thickness` and `layers`) is a compound structure like a floor's,
from the top down: each layer a `function`, a `material` and a `thickness`. Its thickness is its layers' total, Revit's
**Default Thickness**, and that is how thick every toposolid of the type is: the instance's Thickness is read-only. The
project starts with `Generic - 300mm`, 10 mm of Grass, a finish, on 290 mm of Gravel, [variable](#a-variable-layer), so a
toposolid is 300 mm thick until its type says otherwise; `type {category:
toposolid, name, thickness? | layers?}` makes or changes one, and every toposolid of it follows. `Model::migrate` gives a file
from before `FORMAT` 21 that type.

On the desktop Type Properties has the layer editor a floor type has (Top Side and Bottom Side, Insert Layer, Function, Material, Thickness, Up,
Down, Delete, and the layers drawn beside it), and the Properties palette draws the layers of the toposolid selected, top down, in their materials'
colours.

### A variable layer

One layer of a toposolid type may be `variable` (the Variable box beside it in the layer editor; one at most, so
ticking another unticks it), as a floor's or a roof's. The toposolid's bottom is then level instead of following its
top: its type's thickness under the lowest point of its top, as Revit puts it, so the variable layer is as thick as its
type says there and thicker everywhere else, the layers over it following the top and those under it level
(`Model::toposolid_under`). Its Thickness stays its type's; its volume, its 3D mesh and its IFC body run down to that
bottom (`site::topo::Slab`: a ring in plan between its bottom plane and its top's). Under a sub-division the toposolid
is cut down to the sub-division's bottom as ever, and left out where that bottom comes under the level underside. A
sub-division lies on its toposolid, so a variable layer in its own type changes nothing of it.

A point's `z` is above the flat top, as a floor's shape points are. `toposolid`'s `points` are survey points whose z is in
project coordinates, and the command stores them relative to `elevation(level) + offset`. `add_point {absolute}` does the same
conversion. A corner with no point on it stays at the flat top (the level and its offset), as Revit's Create from Sketch has
it, so an import that would have the survey reach the edge puts a point on each corner.

## Toposolid by Points

`toposolid {points, outline?, concavity?, level?, offset?, interval?, name?}` with `points` and neither `boundary` nor
`sketch` makes one from survey points (`site/points.rs`). Its outline is the points' convex hull (`outline`: `"hull"`, the
default) or a concave hull (alpha shape, `outline`: `"concave"`) whose outline edges are at most `concavity` mm, 3× the
median nearest-neighbour spacing when omitted; `concavity` alone asks for the concave outline. Points within a millimetre of
one another in plan are one, at their mean height. The outline comes from the constrained Delaunay triangulation of the
points, keeping triangles whose every edge is within the limit; a concavity too tight to make one simple ring around every
point is refused, saying what to raise, and holes are filled (a toposolid has one ring). Every point keeps its own height,
and each outline corner without a point gets one at the surface's height there. `outline` and `concavity` are refused with
`boundary` or `sketch`; at least three points not in one line are needed.

On the desktop, Site > Toposolid > By Points clicks points in a plan at the Options Bar's **Elevation** (relative to the
plan's level, or to the project's zero with **Absolute Elevation**) and picks **Hull** or **Concave**. Each click shows as a
cross with its height and, from three points, the outline they would make, dashed; clicking the same spot again changes its
height. Esc takes back the last point and a second Esc cancels; Finish Edit Mode makes the toposolid and selects it, one
undo step. Cancel Edit Mode drops the points.

## Create from Sketch, then Add Point

`toposolid {type?, sketch?, boundary?, points?, level?, offset?, interval?, name?}` makes one. Its outline comes as `sketch`
(the Sketch Editor's lines, solved into one ring as a floor's are) or as `boundary`; it refuses one that isn't simple
(the sketch solver: crossings, spikes, zero-length edges), a sketch with a loop inside its outline (a toposolid has no
holes), a point outside it, fewer than three corners, an interval out of range, and a type nothing has or one whose
thickness is 0. `Model::check` holds the same rules and checks the shape as a floor's is checked. A point may lie below the
level: the bottom follows the top, so the solid is its thickness everywhere (a pit is just a dip in the top), where Revit
refuses a point below its base.

A toposolid is **shapeable**: `Model::shapeable` returns a `Floor` view of it (`toposolid_as_floor`), as `roof_as_floor` does
for a flat roof. So `add_point`, `edit_shape`, `add_split_line` and `reset_shape` work on it with no code of their own, and
the desktop's Shape Editing panel on Modify | Toposolids (Modify Sub Elements, Add Point, Add or Remove Point, Add Split Line,
Reset Shape; Elevation Base, Along Surface or Absolute, the height labels and the 3D grips) does too. Add or Remove Point
takes off the shape point clicked, and the split lines ending there unless it is a corner, or else adds a point at the
Options Bar's Elevation (relative to the element's level, or absolute), in a plan or the 3D view. `reset_shape` leaves it
flat at its offset, its perimeter kept.

## Geometry

- `toposolid_faces`: its top in convex pieces, each with its plane (`floor_faces` of its view): one plane without a shape,
  its triangulated planes with one.
- `toposolid_solid`: a closed `Polyhedron`, its top's planes and, `thickness` under them, the same planes plumb (the bottom
  follows the top, so its volume is its plan area times its thickness).
- `toposolid_range`, `toposolid_volume`, `toposolid_slabs` (the 3D view's slabs).
- `toposolid_contours`: at each multiple of `interval` between its top's lowest and highest, the segments where the top
  crosses that height (at most `MAX_CONTOURS`, 1,000 levels, and `MAX_CONTOUR_SEGMENTS`, 2,000,000 segments in all). A corner
  exactly at a height counts as above it.

The triangulation is the floor shape editor's (`triangulation::constrained`), not a second TIN engine.

## Where it shows

- **Plans**, on its own level: its boundary, its contour lines, labels and folding lines in their subcategories, and its type's
  top material's surface pattern (a sub-division's spot shows the sub-division's) —
  a named fill pattern or a built-in one — laid over the whole top in one frame, from `pattern_origin` and turned by
  `pattern_angle` (degrees counter-clockwise), so the pattern runs unbroken over a fold. `contours {id}` gives the lines as
  data.
- **Under what stands on it**: a plan draws the ground's surface (its material, its analysis colours) in a pass of its
  own under every element (`pass::GROUND`), so a wall, a floor or a column over the ground is never covered by it,
  whatever the cut plane.
- **Plans of other levels**: one whose view range sees it under its cut plane draws it as its own does (seen from above,
  or in the underlay). One whose cut plane passes through it cuts the ground over that plane, as Revit does: that part
  filled as what a plan cuts is, in its top layer's cut pattern, its edge the line where the top comes through the plane,
  and no contour drawn over it; the rest is seen from above. Its own level's plan draws it whole, whatever its height,
  so a site plan keeps its contours.
- **Sections**: where the line crosses it, each of its slabs gives its piece, between its bottom's line and its top's
  there (exact: a slab stands between two planes; read a hair beside the line, so a line drawn along a fold of the top
  is no special case). The cut is filled layer by layer in its type's materials' cut patterns, a thin line between each
  two (`render::ground_layers`): the layers lie down from the ground's own top, each as thick as its type says, so a
  piece an excavation or a sub-division cut out of the ground shows the layers it lies in; under a variable layer, or
  over a flat bottom, the layers under the one that takes up the height lie up from the level underside. The patterns
  are laid in the view's frame, so a hatch runs on unbroken across the top's folds. A coarse view fills the cut as one.
- **Elevations**, and what a section sees beyond its line: the ground's mesh in the view's picture, its silhouette its
  top's. No line stands between two pieces of one top: a side of a slab that another stands against, as high, is not
  drawn (`topo::ground_mesh`).
- **3D**: one mesh of its top's pieces, each a slab down to the plane under it (less the shafts through it), shaded smooth
  or by facet as its Smooth Shading says, its contours and Folding Lines drawn on it. Each layer of its type shows in its
  own material: the finish on the top only, and on the sides the layers one under another as thick as they are (the
  finish does not run down the side), a variable layer taking up what is left. The top has its type's finish material's texture, on the plan's
  axes turned by the same angle from the same origin: a paving meets itself at a fold, and turns as the plan's pattern does.
- **Schedules**: category `toposolid`: Name, Level, Area, Volume, Thickness.
- **IFC**: an `IfcGeographicElement` with `.TERRAIN.` and the object type `TERRAIN`, a closed faceted Brep, in the
  level's storey, with its quantities (`BaseQuantities`: IFC names no set for a geographic element, and no
  `Pset_GeographicElementCommon` exists, so none is written). IFC2x3 has no geographic element: there it is an
  `IfcBuildingElementProxy` of object type `TERRAIN`. Read back, either is a toposolid again, of its thickness, and so
  is another tool's `IfcSlab` `.BASESLAB.` whose body is a closed solid with a top that lies side by side in plan; an
  open surface is a toposurface ([IFC exchange](ifc-exchange.md#terrain)).
- **File**: `FORMAT` 21 brought it; 22 its sub-divisions, labels, Contour Display and Smooth Shading, and the rest of the Site tab's (the notes at `FORMAT` in `model.rs`). 21 was the next release's (0.12 writes and reads 20, and would answer a toposolid with a serde error rather than "saved by a newer BIMCraft").
- **Visibility/Graphics and Object Styles**: the `toposolid` category.

## Not yet

The [roadmap](../../ROADMAP.md#site-tab-next-steps) holds the rest of Revit's Toposolid and the Site tab's next tools.

- **The rest of the type**: the coarse-scale fill pattern and colour, a structural material, and the function.
- **A variable layer's layers drawn**: a section fills a toposolid's cut as one, so the layers over and under its
  variable one are not drawn as lines there yet (the plan's WP9).
- **Its area**: `area_m2` is its boundary's plan area. There is no area of its 3D top, so a schedule has no sloped
  figure beside the plan one to choose between.
- **A coarse fill of its own**: no type has a coarse-scale fill pattern yet, so a coarse view fills its cut as any cut.
- **Contours in 3D only**: an elevation and a section's far side show no contour lines.
- **Parking and a slab edge** on the ground.
