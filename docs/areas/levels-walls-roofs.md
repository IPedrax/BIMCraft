# Levels, walls, roofs, floors, ceilings, shafts, stairs

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

Levels have elevations, and each is a plane over its `extent` (`Model::level_extent`; without one, `Model::model_extent`):
sections and elevations draw a level over as much of its extent as they see, and the 3D view outlines it, depth-tested and
picked as the level; unselected, its two edges nearer the camera are left out. Its name goes on a `view3d::LevelHead`, an
unseen vertical plane past the right end of its far edges, where an elevation marker family will stand. The head is a size
in the model, not on paper as a plan's is: its lettering is a hundredth of the largest level plane's diagonal tall, at least
100 mm (`view3d::head_unit`), the same for every level and whatever the zoom, so it grows and shrinks with the model as the view
zooms, and a section box doesn't shrink it. Selected alone, a
level's ends in a section are grips (`Model::level_extent_along`) and so are its plane's edge middles in 3D
(`geom::edge_grips`, `Camera::on_plane`); both run `modify {extent}`.
A section or an elevation cropped shows its line's length and its crop's heights; uncropped, everything along its line
(`render::crop_region` is none, and there are no grips).
A level is also its plan: its view range (`Model::plan_range`)
cuts 1200 mm above it unless set, and its crop region bounds what the plan shows. Rooms find their walls at 1200 mm whatever
a plan cuts (`Model::bounding`). In a section or an elevation, points run along its line from its start, and up; on a sheet,
they're paper mm from its bottom left corner; notes and spot elevations live in those terms in their view.
A door or window placed `at` a point searches walls cut by the specified `level`'s plan. With no `level` (or `null`), it
searches levels from the lowest at or above elevation 0 upwards, then from the highest below 0 downwards, using the first
plan that cuts a wall there. A supplied `level` searches only that plan; an explicit `wall` remains authoritative.
A wall's `start` and `end` are on its location line: its centre line unless `location` says otherwise (`walls::faces`).
Its exterior is to the left of start to end, as in Revit, so walls drawn clockwise face out; a compound type lists its
layers from the exterior in, and a floor, roof or ceiling type from the top down (IFC import turns a wall round, or a slab's
layers over, by the way its layer set's usage stacks them). A layer's material is a name in the project's library
(`Model::materials`): its colour shades the layer in 3D, its cut pattern is a drafting pattern (`GAP` px apart on screen and
paper, where the layer is `PATTERN_ROOM` px wide), its surface pattern a model pattern (`MODULE` mm, its real size). A curved wall turns `arc` degrees, counter-clockwise positive (`walls::Axis`). Where walls meet,
their faces meet in mitred caps at any angle, and a wall ending on another stops at its face (`walls::cap`). Two ends meet when
their location lines' ends do, or when the lines across their ends cross (`walls::ends_meet`). A wall put on another of its
location lines keeps that line where it is and moves across it; with `keep: body` it stays where it is and its line moves across
it instead (the desktop's prompt for a curtain wall). Either way it keeps its joins, its corner's mitre straight from where the
faces cross outside to inside (through where the centre lines cross), and `move` keeps stretching what ends on it; plans, 3D,
sections and IFC all draw that outline (`walls::outline`, `walls::prisms`). A wall's `join` (on unless turned off, written in
a file only when it is off) says it joins at its ends, Revit's Allow Join: a wall refusing to join neither mitres against a
neighbour nor stretches with one whose end is dragged (`walls::arms` leaves it out of both; `relocate` passes it by), though
the centre lines that close rooms, separators and floor outlines still meet a plain neighbour's, and a
footing under such a wall stops at its face as if it were a wall too. The desktop's right-click menu offers Disallow Join and
Allow Join for the walls and runs selected (`context::Action`, a `modify {join}` command). A selected wall also exposes Allow Join
under Properties > Constraints, where turning it off disables joins at both ends of the wall.

Modify > Geometry > Join Geometry (JO) joins two walls, floors, roofs or ceilings that overlap or share a face.
Pick the element that keeps its volume first, then the element it cuts. Tab cycles through overlapping picks. The plan
shows the picks and the status bar reports the result. Inspect the cut in a section or 3D. A section omits the seam
where matching materials meet and draws it where they differ. Switch Join Order reverses the cut. Unjoin Geometry
removes the relationship. A curtain wall or a wall used as a curtain panel cannot be joined.
Changing a joined wall to a curtain type suspends the join and shows a warning. The join survives reopening and
Co-Work sync. Switching back to a plain wall restores it, unless you use Unjoin Geometry to remove it.

The commands `join_geometry`, `switch_join_order` and `unjoin_geometry` take `first` and `second` by id or GUID.
A join stores the cutting element's GUID in the other element's `joined_by`. A cycle is refused. Moving the elements
apart preserves the join and raises a warning. Bringing them together restores the cut. Copy or insert the pair together
to keep the join. IFC records the relationship with `IfcRelConnectsElements` and exports both bodies whole.
For a cut made by a family's voids see *Cut Geometry in the project* in [Families](families.md).

Where a wall joins one that stops lower (or starts higher), its end changes there (`walls::cap_heights`): up to the lower wall's
top the two mitre, and above it the taller wall's end is square, as far out as the corner reached (`walls::cap_at`), so it closes
the corner over the lower wall instead of showing its mitre's 45° face. `walls::prisms` parts a wall's end prisms at those
heights, a plan cuts its outline at its cut plane's height (`walls::outline_at`, `layer_geometry_at`), and IFC writes such a wall as
shells of its prisms.

A wall's `slant` (Revit's Cross-Section Slanted, Angle From Vertical; Properties' Angle From Vertical (°)) leans its faces that many
degrees from upright about its location line at its base, toward its exterior positive, up to `walls::MAX_SLANT` (60°) either way.
At each height its faces are moved across as it leans and widened by the slope (`walls::faces_at`), and everything that finds a
wall's ends takes the height (`arms`, `end_geometry`, `cap_with`), so slanted walls mitre with each other and with upright ones at
every height. Its solid is `walls/slant.rs`: pieces lofted between its outlines at their bottoms and tops, cut along it as an
upright wall's prisms are (an arc's chords, its openings' jambs) and up it at its openings and its joins' heights; each corner's
bottom and top follow what its base and top are attached to at the point it has leant to, so a curved slanted wall attached top
and bottom is a cone between a floor and a roof. The 3D view and sections draw those meshes, a compound wall's in its layers leaning with its faces: in 3D each
piece is cut by each layer's leaning solid (`slant::layer_slab`: between its two boundaries as they lean and widen at each height,
run on past the wall's ends, so mitred and moving ends keep every layer; an upright wall lofted beside a slanted one too), and a
section clips its cut between where the line crosses each boundary at its foot and its top (`render::leaning_layers`; a curved
wall's cones in bands of height). In 3D a curved one's faces are one
smooth surface across its pieces (`view3d::shared_faces`), shaded across them with no edge where one piece meets the next, as an
upright curved wall's are. A plan cuts the wall where it
has leant to at its cut plane and sees its foot below in projection (and the top of one that stops under the plane), but where the
cut covers it, and IFC writes them as face sets. A join a slanted wall takes part in is worked out one way at every height, so it
keeps its shape as it rises: its corner is where the walls' centre lines cross there, the same point for every wall at the node, a
face's crossing allowed twice the thickest wall's thickness from it; a corner that moves off the node farther than three times as far as the walls lean at their
tops and their thickness (walls nearly in line, leaning unlike, would meet in a spike metres long) is no corner, and each ends square
at its own end there, at every height alike. A wall ending on a slanted one is found ending on it at
their feet, and stops at its face, as far as that wall reaches, at every height. An upright wall joined at an end to a slanted one is
lofted too (`slant::lofted`), so its end follows the slanted wall's face up the wall as Revit's does, an edited profile's included
(each stretch between its edges' planes), and every lofted piece is held between its wall's own bottom and top corner by corner.
`wall_shape_tests` sweeps corners from 30° to 165° and T-junctions at many leans.

Doors and windows in a slanted wall cut it with upright jambs and a level sill and head, through its lean, whichever way they stand:
an opening whose family cuts with voids of its own leaves its rectangle to them, as in an upright wall, and the voids always lean
with the wall (`Model::host_lean`), so they cut the same hole either way (`slant::pieces`, `pieces_rect` where cutting fails); a plan
cuts the gap where the wall has leant to; IFC deepens the opening's void by the lean and leans a family's voids with the wall. How the
door or window itself stands is Revit's Orientation, an instance check box (`slanted`, Slanted with Wall in Properties): by default
Vertical, upright where the wall has leant to halfway up it, so its leaf or glass and a family's forms stand plumb across the leaning
wall; slanted, it stands where the wall has leant to at its sill and leans on with it (`Model::opening_frame`, `opening_lean`), staying
in the wall all the way up. In an upright wall the two are the same.

A straight, upright, unattached wall can have its shape in elevation edited (Revit's Edit Profile): `profile` holds loops of
`[along, up]` mm from its start and its base, the first its outline and the others holes, which `modify {id, profile}` sets and
`profile: []` resets. The catalog command is `edit_profile {id, profile | sketch | reset}`; `opening` cuts a non-rectangular
opening in a wall with the same profile, and `glazing` makes a curtain wall, optionally with one. `schema {category: "wall"}`
lists every writable field with its constraint and example, and `capabilities {topic: "profile"}` points at them. A glazed
triangular gable 8400 × 2941 from floor to ridge: `glazing {"points": [[0,0],[8400,0]], "height": 2941, "profile":
[[[0,0],[8400,0],[4200,2941]]]}`; the same `profile` set with `edit_profile` shapes an existing wall, and a second loop inside
it cuts a hole. An ordinary attached wall's profile is refused; a curtain wall may stay attached.
`Model::check` keeps the outline running from its start to its end and standing on its base, so it still joins
at its ends and its doors' sills are measured as before, and not crossing itself. `walls/profile.rs` cuts the wall at each corner of
the profile; between two cuts each stretch it covers is a prism from one edge's plane to another's, less its openings
(`profile::stack`), so 3D, sections and IFC take it as they take any wall, and a plan cuts it only where the profile reaches the cut
plane (`walls::plan_cut`). Its top for its openings and its height are the profile's (`walls::top_at`, `heights`). On the desktop it is Revit's
Edit Profile: Modify | Walls has a Mode panel (Edit Profile, and Reset Profile once the wall has one) for one such wall selected; beside it
the Modify Wall panel yields (`ribbon::yielding`), so a narrow ribbon lists Attach and Detach before it takes the Modify panel's tools. In a view that looks at the wall (a section or an elevation
whose line runs along it, or the 3D view) Edit Profile is sketch mode on the wall's face (`sketch::Of::Profile`): its outline and holes
are sketch lines in the wall's `[along, up]` frame on an upright `sketch3d::Surface::Profile`, which a section's camera shows as the 3D view's
does, so they can be deleted and the outline sketched again with the Draw panel, Modify's grips and Delete, as a floor's boundary is;
points snap as a plan's do, with Manage > Snaps' switches (`snap::among`): to the lines' ends, middles and crossings, the nearest
point of a line, the wall's base, its ends and the levels across it (`profile::traces`), and a curtain wall's grid lines, else to 10 mm; Shift keeps a step square.
A curtain wall's profile takes straight lines only (Line, Rectangle, the polygons and Polyline; the Draw panel hides the rest), since its
grid is cut along them, and it may be attached as well: [curtain walls](curtain-walls.md#shaped-profile-and-attached-top-and-base).
A floor's sketch on the 3D view's work plane snaps to its level's plan the same way. Finish Edit Mode solves the lines into one outline with holes and sets the profile (the
wall's own rectangle sets none), one undo step. A plan can't show the shape: there Go To View lists the sections and elevations along
the wall and the 3D view, and Open View opens the one picked in sketch mode (`crates/ui-egui/src/profile.rs`).

Upright walls, straight or curved, can carry sweeps (`walls/sweeps.rs`). `Wall::sweeps` holds each as
`{profile, type, face?: exterior|interior, height, offset?, flip?, material?}`, a profile family of the project
([families](families.md#profile-families)) of one of its types, carried along the face's line (`face_line`, cut where the
wall's caps cross it, so it follows its joins), its origin on the face `height` mm over the wall's base and `offset` mm out
from it, the profile's +x away from the wall and +y up, mirrored when `flip`. `wall_sweep {walls, …}` adds the same sweep
to each wall named, and `wall_sweep_remove {wall, sweep}` takes one off. A sweep's ends mitre with the same sweep on a wall
joined there (`walls::joined`): the same profile family and type, face, offset and flip, its origin at the same place (the
same height in the model, the two face lines meeting end to end). That is the only rule, as in Revit, and anything else is
cut square to the wall, butting or overlapping. A door or window whose hole (`walls::hole`) the sweep's origin line runs
through stops it, as Revit's Cut by Inserts: the sweep is built as a piece each side, each cut square at the jamb
(`sweeps::pieces`), and one whose origin passes above or below the hole runs on over it, all of its profile, even where the
rest of the profile (a hanging piece, a second loop) crosses the hole (`sweeps::origin_crosses`). The origin must run more
than `sweeps::OPENING_EDGE` (0.15 mm) inside the hole: set on its head, or a rounding error under it, the sweep runs on
whole. On the bottom edge it is cut when the profile stands up into the hole from there. A door's hole counts down to the
floor it opens onto (the highest level at or under its bottom, never under the wall's foot), whatever the door's sill, so a
baseboard always stops at a door, and a door high in a tall wall leaves the sweeps of the floors under it whole. A level or the wall's foot less than the sweep's own height under that floor, a subfloor's under the finish floor's, counts as the same floor for a sweep that stands on it and reaches over the floor; a band whose origin is lower runs on. The wall's real voids cut a sweep the same way, each in its own shape (`sweeps::voids`): those of a door's or window's family (which then leave its rectangle to them, an arched window cutting a band only as wide as its arch at the band's height), a face-hosted component's (a niche, a drain) and a cutter's from Cut Geometry. The origin line, `voids::INSET` (1 mm) inside the face, is followed through each void's closed mesh `OPENING_EDGE` over and under the origin, and the edge rule above holds: so a niche on the other face, which never reaches the line, leaves the sweep whole. A door with a void of its own still stops a baseboard: the strip from its floor up to where the void begins (a raised sill, a threshold left under the void) counts as its hole. A free end, one at the wall's start or end that
mitres with no other sweep, or a jamb, may return into the wall instead, as Revit's Modify Returns (`WallSweep::returns`,
`wall_sweep_returns`): the run stops short by the profile's depth (its greatest x) and a wedge of no length, mitred at 45°,
turns the profile back to the face, so the return stays within the end. A return turns in at its angle (`SweepReturns::angles`, 90° unless set; `angle` on `wall_sweep_returns` sets the ends
that call names): the run stops short by the depth over the angle's sine, so the profile turned and cut by the face ends where
the run would have; a run with no room for its returns stays square. `start_offset` and `end_offset` stop a sweep short of
the wall's start and end (`wall_sweep_extent`, Revit's drag of a sweep's end), measured along the face the sweep runs on
(`sweeps::run_length`), which a corner's join takes past the location line; its returns go with its ends, and only an
end at the wall's own end mitres. `wall_sweep` and `wall_sweep_extent` refuse offsets that leave the sweep no length; a wall
shortened under them after is no error, and the sweep isn't built until it fits again. In the same way `wall_sweep` and `wall_sweep_set` refuse a horizontal sweep whose profile misses the wall's height, wholly over its top or under its base (`sweeps::on_wall`: a cornice on the top or a band hanging under the base touches it), and a wall lowered or raised after leaves it unbuilt, never floating, until it is on the wall again. Both refuse a sweep where the wall has the same one in the same place (`WallSweep::doubles`: profile, type, face, offset, flip and height, or `along`, over some of the same length, whatever the material); a double from an older file stays, and can be moved or taken off. Wall: Sweep's click goes further, since a second one lands on the front of the first sweep: nearer than the profile is tall (`sweeps::lies_on`) it adds nothing and says so. `wall_sweep_set` changes a placed sweep as Revit's Wall Sweeps in Properties: its profile and type, Offset From Wall (`offset`), Offset From Level (`height`, or `along` of a vertical one), its face, flip and material, and its Comments and Mark, keeping its id and GUID. A vertical sweep (`vertical`, `along`: Revit's Vertical placement) runs up the face from the
wall's base to its top where the location line is `along` from the wall's start, the profile's +y the wall's own way, both
ends square (`sweeps::vertical`); it has no returns or offsets, never mitres, and isn't built while it stands past a
shortened wall's end, rather than refusing the edit; a door's or window's hole its origin line crosses, more than
`OPENING_EDGE` inside a jamb, stops it at the head and the sill. A void crosses it where a line up the face each side of the origin, `OPENING_EDGE` off it, is inside the void. On a wall whose profile is edited (Edit Profile) a sweep is built only where the outline covers its whole height
(`profile::spans_at_height`, the uncovered stretches gaps as openings are), and a vertical one where the outline covers it
up the wall (`profile::heights_at`). An end mitres only with a sweep that reaches the corner: one cut back from it, or
stopped short of it by an opening, leaves it free. Each sweep is a part of its wall (`HasPart`, listed as "wall sweep"),
with its own id and GUID, so a command names it by its index in `sweeps`, its id or its GUID. A wall's edits carry its
sweeps: Flip keeps each on its face, as far from the same end; Mirror makes the image of them; Split gives each part what
stands on it (the cut a join, so neither part is cut back or returns there; the offsets shared out along the face,
`sweeps::along_face`); Scale moves vertical sweeps and offsets as
far along.
On an arc, end offsets follow the finish radius. A jamb cuts the sweep along the radial line through its station
on the wall axis. A vertical sweep uses distance along that axis and stands in the tangent plane at that station.
The horizontal profile follows concentric circles. The profile must stay clear of the circle centre.
`forms::sweep_frames` joins successive profile rings using the wall's chord tolerance and caps only the two ends.
At a corner, the two runs share a mitre along the bisector of their right-hand normals at the joint. The 3D view draws each as a mesh of the wall's in its material's colour (else
the wall's), also on a wall another program drew (its imported shape stays the wall's: `imported::key` leaves sweeps
out), never split by the wall's layers (its pieces carry `visibility::SWEEP`, which `layers_of` leaves whole), and sections
cut the circular span by intersecting the section plane with the profile radii. Short transitions into mitres and
returns use their actual faces. A plan cuts the profile at the view height and draws the resulting circular bands
at the drawing tolerance. It draws a sweep at the cut plane in the cut pen, and one below the cut, down to the view depth, as what it covers seen from above, in the wall's
stage after the walls (`stage::SLANT`). `Model::check` (`sweeps::check`) refuses sweeps on slanted and curtain walls, a profile that isn't a profile family of the project, a type it hasn't or one with no outline, a material the
library hasn't, numbers past the model and more than `MAX_SWEEPS`. A wall's sweeps together make at most
`MAX_SWEEP_TRIANGLES` (a family's `MAX_TRIANGLES`): `wall_sweep` refuses one past it, and `sweeps::built` leaves out the
sweeps after it in a file that holds more. A profile family is never placed as a component (`Model::check`; the desktop's
Component tool and its type selector leave profiles out). A wall's sweeps name their profile family and material as library names (`Element::lib_refs_mut`),
so a rename follows. The [wall sweep schedule](schedules.md) reports developed length and nominal volume.
Selecting returns jamb by jamb, continuing through openings and sweeps on slanted walls remain open.
In IFC each sweep, on a straight or a curved wall, is a product of its own covering its wall ([IFC exchange](ifc-exchange.md#wall-sweeps)).
The desktop's Wall: Sweep tool in the Build panel places
one in a 3D view (`orbit/sweeps.rs`): the wall under the cursor shows the sweep a click adds, halftone, at the cursor's
height on the face it is on (`sweeps::preview`, the same mesh the wall will draw), with the profile and type picked in the
Options Bar (`sweeps::profiles`); a click runs `wall_sweep`. Horizontal or Vertical (`sweep_vertical`). In a section or an elevation (`section.rs`) it places on the face the
cursor's ray into the view meets first (`sweeps::wall_on_ray`), of the walls the view shows (the one the picture has under
the cursor, else any the view doesn't hide) and each face as far as it runs, shown and placed the same way. Modify Returns and
Add/Remove Walls work in the same views, and in plans ([the tools that pick by a view's camera](desktop.md#tools-that-pick-by-a-views-camera)). After the first click the
sweep's height in the model is held for the walls clicked after it, so their corners meet, until Restart Wall Sweep (Place
Wall Sweep's Placement panel, with Horizontal and Vertical). A click on a sweep in Modify selects it with its wall
(`walls/sweep_ends.rs`'s `which`; a vertical one where it stands up the face), lit alone, and brings Modify | Wall Sweeps (`orbit/sweep_edit.rs`): Add/Remove Walls runs
the same sweep along a wall clicked, at the same height, or takes it off a wall that has it; Modify Returns, with Return
Options in the Options Bar (Straight Cut or Return, and the Angle, as Revit's), marks the free end of the sweep nearest the cursor (`sweep_ends::ends`: each
piece's two ends, where they stand, which way they point out, whether they are free and returned; vertical sweeps have
none), the pointer the craft knife every cutting tool shows ([the pointer of a tool](desktop.md#the-pointer-of-a-tool)), and a click runs `wall_sweep_returns` for that end at the Angle; Esc
goes back to the sweep selected. A selected sweep's ends at the wall's start and end have grips in a 3D view, a section or an elevation; a drag along the wall runs
`wall_sweep_extent`, shortening or lengthening it, its return going with it; dragged past the other end it goes on past
it, as in Revit, and the sweep runs between the two, but the two ends never meet in one point (within 1.6 mm). Delete with
a sweep picked takes that sweep off, never the wall (`wall_sweep_remove`). While a sweep is in hand the Properties palette is its own, laid out as Revit's for a Wall Sweep (`sweep_properties`): the type selector (Wall Sweep over its "Family : Type"), Wall Sweeps (1) and Edit Type (its profile family's type), then Constraints (Offset From Wall, its wall's Level read only, Offset From Level or Distance Along Wall of a vertical one), Dimensions (Length, read only), Identity Data (Comments and Mark, `WallSweep::comments` and `mark`), Phasing (its wall's phases, read only) and Other (Face, Flip, Material, By Wall the wall's look); each change is one `wall_sweep_set`. In Modify the sweep under the pointer lights alone, over its wall, as Revit preselects it (`sweep_edit::hovered_sweep`); Tab goes on to the wall, and a click then takes the wall. In the 3D view the house and the navigation bar go under the Options Bar where it reaches over the house (`nav_corner`).

Upright walls also carry reveals, the grooves of a joint, a rustication line or a drip (`walls/sweeps/reveals.rs`). `Wall::reveals`
holds each as `{profile, type, face?, height | vertical + along, start_offset?, end_offset?, comments?, mark?}`: the same profile
families as sweeps, turned the other way, so what a sweep would stand out from the face (the profile's +x) a reveal presses into
the wall. What a profile has at -x cuts nothing, and one that doesn't reach its origin's line is refused, since it would be a
hollow nobody sees. `wall_reveal {walls, …}` cuts the same one in each wall named; with no `profile` it makes and uses the
starter family "Reveal" (`reveals::starter`: 3/4" square in a project in feet and inches, 20 mm in others), so the first click
works in an empty project. `wall_reveal_set` changes one and `wall_reveal_remove` fills it in.
The same reveal on two walls meeting at the same height mitres at the corner, inside and out; an end that joins nothing runs out
through the wall's end, and a corner the next wall's reveal doesn't meet is cut square. Openings need no rule: the door has
already taken the wall away, and the groove goes on past it. A vertical reveal runs from the wall's base to its top, an attached
top included. A reveal never stops a sweep: trim is set over a joint, so `sweeps::voids` doesn't read reveals. Curved walls take
them; slanted and curtain walls don't.
Reveals cut the wall's solid (`view3d::wall_solids`) after its openings' and niches' voids and in a step of their own, so a groove
that can't be cut costs the wall nothing else. The command tries the groove on the stretches the wall is drawn in
(`view3d::takes_from_target`, `walls::between_voids`), so a long wall of many arched windows takes it too. The command refuses one that takes nothing from the wall, and one that would cut it
in two with a reveal on its other face (`reveals::through`). A curved wall's cut is held to a number of faces (`csg`): 120° on a 6 m chord takes at least 13 square grooves, fewer with more corners in the profile, and the next is refused in the wall's words; a straight wall takes all 32 (`MAX_SWEEPS`). A wall changed after is never refused for its grooves: one that no
longer fits stays in the model uncut, and `check` warns of it (`reveals::warnings`). A curved wall's strips are cut one by
one, and each triangle keeps the curved face it came from (`MeshDetails::Curves`), layer by layer too, so the wall and the groove
still shade as one surface with no line at each strip. The groove turns where the wall's strips do, so one as deep as a
layer takes the whole of it. A section cuts what the solid is; a plan
shows only the vertical ones, at Medium and Fine (`render::plan_reveals`), since one along the wall would cut its outline or not
by a hair of the view's height. Each is a part of its wall ("wall reveal") with an id and a GUID, and Flip, Mirror, Split and
Scale carry it as they carry sweeps. Quantities stay the wall's nominal ones. In IFC each is a recess
([IFC exchange](ifc-exchange.md#wall-reveals)). Reveals that belong to a wall type, and an object style of their own, remain open.
The desktop's Wall: Reveal (`orbit/reveals.rs`) shows the strip a click would cut on the face under the cursor, in a 3D view, a
section or an elevation, and cuts it at one click; with several walls selected it cuts every one that can take it at once, and says which were left out and why (`reveals::refusal`). The height shows by the pointer and lands on a round step for the zoom, 1" to 1/8" in feet and inches (`reveals::step`).
The Options Bar has the profile and a typed Height; Horizontal, Vertical and Restart Wall Reveal are on the ribbon. A groove in
Modify lights and is picked ahead of its wall in the same views (Tab goes on to the wall), with its own Properties; Delete takes
it alone and leaves nothing selected, so that Delete again doesn't take the wall. The height the last one was cut at, which the
next ones keep, and one typed in the Options Bar end with the tool or at Restart (`RevealUi::finish`). On a wall
that has that groove already the next is at the cursor's height, so a second goes on it with no Restart; a click on the groove
itself is refused. The cursor's height snaps to a groove of another wall the view shows within a snap's reach (`reveals::level_with`), and the label by the pointer names that wall.
Started in a plan the tool says where it places, and it stays in hand when a 3D view, a section or an elevation is opened. While it
places, Properties shows the new reveal's profile. A wall's cut is kept while its solid and its grooves are the same
(`Derived::grooved`), so a view drawn again, or an edit elsewhere, cuts none again.

A roof by footprint can carry fascias along its level eaves (Revit's Roof: Fascia; `fascia.rs`). As in Revit, a fascia is of
a fascia type (`types.fascia`, `fascia::FasciaType`: `type {category: fascia, name, profile, profile_type, material?}`), which
holds the profile family's type it carries (the same profiles wall sweeps use) and its material; `Roof::fascias` holds each
fascia as `{type, edges, horizontal?, vertical?, at?: bottom|top, flip?, upside_down?, angle?, mark?}`, run along the
footprint's `edges`, numbered as `gables` numbers them. A run goes as far along its edge as the
eave's own slope reaches (`Model::eave_extents`), not always corner to corner, and what hangs along an eave measures from that
or from the edge's corners, knowing the two differ. Its origin sits on the roof's outer edge, plumb, at the underside of
its build-up there (`Model::eave_height`, the edge's own plate offset in it), or at its top with `at: top`, Revit's two edges
of an eave (`fascia::ORIGINS`); moved `horizontal` mm out from the edge and `vertical` mm up (each within
`MAX_FASCIA_OFFSET`), the profile's +x out from the roof and +y up, mirrored across y when `flip` (Revit's Flip About
Vertical Axis) and across x when `upside_down` (Flip About Horizontal Axis), and turned `angle` degrees about its origin
(Revit's Angle, -360 to 360); `mark` is Revit's Mark, and `fascia` and `fascia_modify` return its `length` along its origin
out to its mitres (`fascia::length`, Revit's Length). So a cornice drawn under its origin hangs under the deck and the deck
and its finish run over it, as when a roof type is the deck with its finish on top and the roof's lines are drawn to the
exterior face of stud. A roof by extrusion or a shaped flat
roof has none yet (`fascia::edge_kind`: an eave, a rake, or a shed's level high side; `not_an_eave` is what a gutter goes by). `fascia {roof, type?, edges?, …}` adds one, of the project's first type when `type` is left out (every level eave when `edges` is left
out, `"rakes"` every gable's sloping edge, `"all"` both), `fascia_modify` changes its edges (Revit's Add/Remove Segments), type, offsets, `at`, flips, angle or mark, and
`fascia_remove` takes it off; each is a part of its roof (`HasPart`, listed as "fascia") named by its index, its id or its
GUID. An eave takes the same fascia once (another type, or the same at another offset, is another fascia). After every
command, `fascia::keep` numbers a changed footprint's edges again (`fascia::remap_edges`, which gutters can use too): a
footprint with as many edges as before keeps the numbers where the command moved it (moved, turned, mirrored, a point
dragged), so a fascia travels with its edge; where the command gave the outline again (`edit_boundary`, `modify` with a
`boundary`), an edge keeps its number while the edge of that number still lies along it or none does, and else takes the
number of the edge along it now (the same outline given from another line); a footprint with another count gives each edge the new edges along it (both halves of one
cut in two), one that is gone is dropped, and a fascia left on none goes. A roof that follows its walls does so after that
step, so `roof_on` (`pick_walls.rs`) carries its fascias and gutters itself (`fascia::carried`, `gutter::carried`), each on
the edges made from the same sketch lines, whatever their numbers now. What names a roof's edge from another element goes
after that, by `pick_walls::edges_now`: a soffit's locks, a downspout, how the pattern on a slope lies and a pattern's lock to
one. Two runs
mitre where one ends and the other starts when they are the same fascia, the same type, offsets, `at`, flips and angle, and
their origins are at the same x, y and z, on one roof or on two (`fascia::meeting`, among the runs `fascia::partners` gathers
once for a fascia: the same fascias on roofs whose footprint's box touches its roof's, since a run ends at a footprint corner, its own roof's first, so two roofs sharing an edge or a corner each mitre round
their own and never with a run going back along the shared edge; a run whose mitres can't be swept is cut square rather
than lost): that is the only rule, as in Revit, with no join switch; anything else is cut square to the run. A fascia
never mitres with a wall sweep (the user's rule): each looks only at its own kind. A roof edited under a fascia so that an
edge is a gable now is no error: the fascia runs up it, and the reply says so (`fascias_on_rakes`). The 3D view draws each run as a mesh of
the roof's in its type's material's colour (else the roof's), also on a roof another program drew; a plan draws one it cuts
in the cut pen and one below the cut, down to the view depth, as what it covers, as a wall's sweeps. Fascias are Roofs >
Fascias (`rooffascia`), a subcategory a view shows or hides as Revit's (`Look::fascias_hidden`, the pieces packed as
`visibility::FASCIA`), and `schedule {category: fascia}` lists them, a row for each (type, length, mark, roof, level).
`Model::check` (`fascia::check`, `fascia::check_types`) refuses more than `MAX_FASCIAS`, offsets past the cap, an edge named
twice or none, a fascia type the project hasn't, and a fascia type whose profile isn't a profile family's type of the
project or whose material the library hasn't; a roof's fascias together make at most `MAX_FASCIA_TRIANGLES`. A rename of
the profile family or of the fascia type follows, and Purge keeps a fascia type a fascia uses and the profile it names. In
the desktop, Roof on the ribbon is one button, as Revit's: its kinds are under its name (Roof by Footprint, Roof by
Extrusion, Roof by Face, a rule, Roof: Fascia), with no button of its own for Roof by Extrusion, and the Build panel's list
and BIMCraft's Tools palette, which have no drop-down, list each as a row, Roof by Face after Roof by Extrusion. Roof:
Fascia works in a 3D view, a section or an elevation
(`orbit/fascias.rs`): the level eave nearest the cursor, within 10 pixels (`fascia::eave_at`), over both of the eave's lines
(its underside and its top, as Revit offers a roof edge's two), lights along the whole eave in the canvas's pre-selection
colour, as Revit lights what a click picks, with no halftone. The Type Selector picks the fascia type and Edit Type sets its
Profile and Material (Fascia Type Properties); the Options Bar has nothing of its own, as Revit's. A new project has two
fascia types, 1x6 and 1x8 (`fascia/starters.rs`: the profile family Fascia Board, 3/4 in thick, its origin at its top back
edge). A project without a fascia type (an older one, an import) is told so as the tool starts, not after a click: the
Options Bar then has Add 1x6 and 1x8 (`fascia_starters`), the first click makes a type of the first loaded profile, and Edit
Type makes one to open. The Type Selector and a placed fascia's Type also list the loaded profiles no fascia type carries,
under New type from a loaded profile; one picked makes its type, named `Family : Type`. The first click starts a
fascia of that type on that line and the clicks after it add their eaves to it on that roof, until Restart Fascia (the
Placement panel, as Revit's) starts another. So that neighbouring eaves meet at the corner, the tool keeps to the line that
fascia is on, and starts on the underside, unless the cursor is right on the other line (`fascia::eave_for`); a click on an eave that a fascia of that type has already lights it in the
error colour and takes it off. Revit's help says a restarted fascia doesn't mitre with others; in Revit 2027 it does when
its type and origin match, and BIMCraft follows Revit as tested. In Modify, a click on a fascia selects it with its roof
(`fascia::which`, the fascia whose triangles the pick lies within 5 mm of), as Revit's Modify | Fascias: the fascia is lit
alone, in the selection's tint, and its roof takes neither that tint nor the hover's (`BimApp::lit_in_3d`,
`paint_fascia_selected`), as a wall sweep picked is lit over its wall; its Properties
are its own (the fascia type, picked there, Edit Type, Vertical and Horizontal Profile Offset, Angle, Mark, and Length read
only), Delete takes the fascia and not the roof, the Profile panel's Flip About Horizontal Axis and Flip About Vertical
Axis turn it (Revit flips with arrows on the canvas, which BIMCraft doesn't draw yet), and Add/Remove Segments lights each
eave of its roof on the fascia's own line, a click adding the eave to it or taking it off (its last taken off, the fascia
goes); Esc ends it with the fascia still selected. Left out: a rake mitred with an eave, fascias on roofs by extrusion and on shaped roofs, segments on
another roof than the fascia's. In IFC each fascia is a product of its own covering its roof
([IFC exchange](ifc-exchange.md#fascias)).

Up a gable a fascia is a rake board (`fascia/rake.rs`). Its line is read from the roof's faces as built (`rake::Faces::lines`:
the sides of `roof_faces_by_edge`'s rings that lie on the edge, `roof_tops` for `at: top`), so it has the roof's pitches, one
stretch for each, and none where a roof this one joins hides the edge. The profile is held square to the slope, so a 1x8 keeps
its depth and `vertical` is measured square to it. At the peak, and at any other bend, two boards meet on the plane that halves
their angle (`peak_plane`): plumb where the pitches are equal. `rake_cut` cuts the lower ends (`lower_end`), one setting for
the fascia: `vertical` (the default) and `perpendicular` run on past the roof's corner to the face of the fascia on the eave
there (`eave_stand`: the largest x of its placed profile, or along the slope to the face of the one turned on a square cut;
nothing is stored, so it follows) and cover its end; `horizontal`
stops on a level plane and covers nothing. So a pediment is two roofs: the gable's, its rakes cut horizontal, and a small
one across its foot with the same fascia on its eave. The plane is that small roof's top at the corner (`landing`: another roof
over the corner, its top at the corner's height or up to the board's depth over it; `lands_on` in the reply), else the height of the line
at the corner, moved up by `rake_cut_offset` over either; it is found as the board is built, and a scene brought up to date
makes such boards again when a roof changes. A stretch the plane is at or over the top of isn't built and is counted in the
`note` (`held_under`). Under 3° a horizontal cut is made plumb, with a `note`. A shed's high side takes a level run, whose ends the boards up the
sides cover. A rake never mitres with an eave, `Fascia::same` leaves the cut out, and `length` counts a rake from cut to cut
along the slope. In the desktop a gable's edge lights up both its slopes and one click places both boards; a fascia with a rake
has an End Cut panel on Modify | Fascias, and End Cut and End Cut Offset in its Properties.

Along a gable a fascia also has level pieces (`fascia/level.rs`), runs like an eave's, so `meeting` mitres them round the
corner with the same fascia on the eave. On a roof with a two cut the underside is level at its foot, so a rake board there
runs level from the corner first and turns up where the slope begins (`foot`, cut with the board on the plane halfway between
the two); at the roof's top, with a horizontal cut and where the cut is as deep as the roof there is none. `gable: return`
(`GableRun::Return`) builds no board up the gable: the eave's fascia turns the corner at its own height and runs level to the
wall behind (`returns`), as the cornice of a half dormer does. `wall_ahead` finds the first finished wall face the line goes in
through, up to 600 mm past the edge, and the end is cut on its plane; `return_length` sets the length instead, and with no wall
it ends at the edge's end. Nothing of it is stored, so it follows the wall, and a scene brought up to date makes such roofs
again when a wall near them changes (`fascias_near` in `view3d/update.rs`; a horizontal cut's, when a roof near it does). A piece too short for its profile's joints is left out and counted in the `note`, never an error, so
the order of the clicks makes no difference. An edge with no eave's corner at either end is refused. In the desktop the Options
Bar of Roof: Fascia has Along a gable (Follows Roof, Level Return), the line lit being the one a click makes; a fascia on a
gable has Along a Gable in Properties, and Return Length (blank, to the wall, as its hint says) with a level return.

Gutters (Revit's Roof: Gutter; `gutter.rs`) run along a roof's level eaves as fascias do, from the same profile families.
As in Revit, a gutter is of a gutter type (`types.gutter`, `gutter::GutterType`: `type {category: gutter, name, profile,
profile_type, material?}`), which holds the profile family's type it carries and its material. A gutter hangs on the
horizontal edge given, as Revit hangs one on the edge clicked: `on: bottom` (the default), the roof's edge at the underside
of its build-up, the user's practice of fascia and gutter fixed under the deck; `top`, its edge at the top of its build-up;
or `fascia`, an edge of the fascia that runs along that eave, `corner` naming a corner of its placed outline
(`fascia::corners`; each corner is an edge along the eave), its outermost (the highest of those) when none. A gutter on a
fascia moves with the fascia's type, offsets, angle and flips. A command that sets `on`, `corner` or `edges` refuses a
fascia that isn't there or a corner it hasn't (`gutter::unhung`); a fascia edited later under a corner it no longer has
hangs the gutter on its outermost. As in Revit, a gutter on a fascia goes with it: `gutter::keep` takes it off each eave
a command left with no fascia (the fascia removed, or its segments) and deletes it when it is left on none, which
`fascia_remove` warns of. Offsets are
held to `gutter::MAX_OFFSET` (10 m) either way, and the same gutter twice along one eave is refused (it would lie in
itself). `Roof::gutters` holds each as `{type, edges, on?, corner?, horizontal?, vertical?, angle?, flip?, upside_down?,
mark?}`: `angle` from -360° to 360°, `flip` and `upside_down` Revit's flips about the vertical and horizontal axes, as a
fascia's. `gutter`, `gutter_modify` and `gutter_remove` work as the fascia's three (each gutter a part, "gutter", named by
its index, id or GUID); the first two return its `length` (`gutter::length`, along its eaves), and `elements` shows it on
each gutter. After every command `gutter::keep` numbers a changed footprint's edges again with `fascia::remap_edges`, as
`fascia::keep` does a fascia's, and a gutter left on none goes. Two gutter runs mitre only when they are the same gutter
(type, `on`, `corner`, offsets, angle and flips) and their origins meet at the same x, y and z (`gutter::meeting`, over
every roof's gutters worked out once a build): a gutter never mitres with a fascia or a wall sweep, and there is no join
switch, as in Revit. They draw, cut and are checked as fascias are (`gutter::check`, `gutter::check_types`, `MAX_GUTTERS`,
`MAX_GUTTER_TRIANGLES`). Gutters are Roofs > Gutters (`roofgutter`), a subcategory a view shows or hides as Revit's
(`Look::gutters_hidden`, the pieces packed as `visibility::GUTTER`), and `schedule {category: gutter}` lists them, a row for
each (type, length, mark, roof, level). In the desktop, Roof: Gutter is the row after Fascia under Roof
(`orbit/gutters.rs`), and works in the same views: the edge nearest the cursor (`gutter::host_at`), a roof's eave at its underside or top or any edge of
a fascia, lights along its whole length in the pre-selection colour, as Fascia's does, with no halftone. The Type Selector
picks the gutter type and Edit Type sets its Profile and Material (Gutter Type Properties); the Options Bar has nothing of
its own, as Revit's. The first click starts a gutter of that type on that edge and the clicks after add their eaves to it,
until Restart Gutter (the Placement panel); a click on an eave that a gutter of that type and edge has already lights it in
the error colour and takes it off. Each end that isn't mitred is closed by an end cap, a 2 mm plate inside the end of the run
(`gutter::CAP`) across what the placed profile holds water in (`gutter::trough`: filled up to the lower lip, only the largest
trough, and only where it is a fair share of the profile's height), so a profile drawn solid, or upside down, has none. There
is no setting for it. A new project has four gutter types in copper (`gutter/starters.rs`): Half Round 5 in, the first and so
the tool's default, Half Round 6 in, K-Style 5 in and K-Style 6 in. A project without them
takes them with `gutter_starters`, which the tool's first click runs where the project has no gutter type. A click on a placed gutter in one of these views picks it and
not its roof (`gutter::which`), as a fascia is picked: its Properties, the two flips, and
Delete, which takes it alone and leaves nothing selected. It lights under the pointer in place of its roof, and Tab goes on to
the roof. A note says how many downspouts went with a gutter. The tool
keeps to the edge the run hangs on (underside, top or fascia corner) from eave to eave, and starts on the underside, unless the
cursor is right on another (`gutter::host_for`). Left
out: gutters on model lines, soffits and sloped edges, and IFC.

Downspouts (`downspout.rs`) are elements of their own, `Element::Downspout`, hosted on a roof by its GUID: `downspout {roof,
at, type?, wall?, back?, level?, offset?, mark?}`. One keeps the place on the eave (`at`), its wall and its foot's level and offset;
`downspout::shape` works out the rest whenever it is drawn: out of the lowest of the gutter's trough (`gutter::outlet`), down
clear of the gutter and of the fascia and the roof's edge behind it, back through two 60° elbows (less where it goes back too little for two such bends, `turn`) to 25 mm off the wall's face, down it, and out
at the foot, whose mouth (`Shape::foot`) is the one point a drain could take on later. The wall is the one standing farthest
out behind the gutter, so the pipe clears a lower wall that stands proud; with none it runs straight down. Asked for in a corner's
overhang, past the wall's end, it is put before the wall's end instead (`onto_wall`), which the lit line shows before the click. How far back from the outlet the pipe runs,
centre to centre, is `back`: none until it's given, so it follows the wall, and then kept as typed, wall or no wall (a porch's
column), with a note where it runs into its wall. Properties shows it filled in (Distance Back from Gutter); cleared, it is
worked out again. After every command
`downspout::keep` carries it with its eave at its distance from the nearer end, slides one that was moved along the gutter
nearest, finds its wall again where its own is gone, and deletes it where its gutter is; the reply lists what happened in
`downspouts`, `{id, note}`; a pinned one stays, not drawn, until its eave has a gutter again. Copied with its house it is on
the copy's roof and wall; two can't be placed within a pipe's width of each other. On a slanted wall it drops plumb. It goes
with its roof when that is deleted, and stays out of groups. Its type (`types.downspout`)
is round or rectangular, a size and a material; a new project has Round 3 in. It draws in 3D, sections and plans, is a
category of its own with a schedule (type, level, length, mark), and exports as an IfcPipeSegment. In the desktop, Roof:
Downspout follows Gutter under Roof (`orbit/downspouts.rs`): in a 3D view, a section or an elevation the line it will run down lights where the cursor
is on a gutter, and a click places it. Left out: hangers and straps, conductor heads, any sizing or slope check, drains
beyond the foot, and trim or sweeps on the wall in its way.

A roof soffit (Revit's Roof: Soffit; `soffit.rs`) is an element of its own, as Revit's is, not a part of a roof: a slab
sketched under the eaves, of a layered soffit type (`types.soffit`, a floor type's thickness and layers; a new project has
`Soffit - 19mm`, a 3/4" board), on a level with a Height Offset From Level (`offset`, its underside, as Revit's: a 4" soffit at 10'-0" has its bottom face at 10'-0"). `soffit {sketch | loops |
boundary + openings, level?, type?, offset?, slope?, arrow?}` makes one: `sketch` is drawn lines, as a floor's; `loops` is
Revit's Pick Roof Edges and Pick Walls, each loop a list of picks (`{roof, edge}`, `{wall, face?}` with `face` a wall's
`exterior-finish` by default, `interior-finish` or a core face, or a drawn `[[x,y],[x,y]]`), each pick the line it lies on,
trimmed to meet the next (`soffit::lines_of_loops`), so the roof's edges and the walls' outer faces make a ring with the
house as its hole. Without `offset`, a soffit picked on a roof has its top at the underside of the first eave
picked (`soffit::eave_offset`), its underside its thickness lower, plumb (`soffit::under_eave`), so the board is under the
rafter tails; else it is at its level. It slopes as a floor does: `slope` degrees along a slope `arrow`, or a sketch line with `defines_slope`
and `slope`, made into an arrow from its middle square across it into the outline (`soffit::arrow_of`); its slab is its
thickness plumb over its underside, so thicker in plan by 1 / cos of the slope, and its slope is at most `MAX_SLOPE`, as a roof's.
As Revit locks only the lines Pick Roof Edges and Pick Walls make, a line is locked only when it was picked (each pick of
`loops` but a drawn line; with `sketch`, the lines `picked` names, by number or as `{line, roof, edge}` or `{line, wall,
face?}`) and lies along a roof's edge or a wall's face, not its centre line (`Soffit::locks`, `soffit::locks_of`). It is
locked to what it was picked on: the pick's roof edge or wall face, which the desktop sends; a line named by number only is
locked to the edge or face it lies on and covers most of, never to one that is only in line with it elsewhere (two wings'
eaves on one line); Edit Boundary keeps the locks of the lines it keeps (by their GUID)
and adds those `picked` names, and `modify {locks}` takes locks off, as Revit's padlock opens. After every command
(`soffit::keep`, from the engine) a locked line is moved onto where its host is now and its neighbours run on along
themselves to meet it again, so the soffit follows the roof and walls it was picked on; undo takes both back together. A
soffit locked to an eave goes up and down with that eave (`eave_rise`: the roof's offset, its level or its slope changed),
its height under the eave whatever it was: a typed height, or another type's thickness, doesn't unhook it. A
soffit moved or redrawn by the command keeps only the locks that still hold; one the command made (a copy, a paste) keeps
each lock that still lies along its host, takes the edge or face it lies along now (the roof copied with it), or lets go,
and is never pulled back to the original's roof. A wall flipped keeps the soffit on the side it was on: the lock names the
face now there. A host deleted leaves its line where it was, unlocked, and a roof whose
footprint is drawn again takes each lock to the edge its line still lies along (drawn from another corner, or the edge cut
in two), else with its edge to its new number (`fascia::remap_edges`), letting go where the edge is gone. On a roof that
followed its walls each lock goes with its edge, and where a round eave is drawn in another number of edges the sketch gets
as many lines on it (`soffit::divided_again`), so the soffit keeps the eave's shape. `elements` gives its `thickness`, `area_m2`, `perimeter_m` (its outline and openings) and `volume_m3`. `modify` changes its type, level,
offset, slope and arrow; `type {category: "soffit"}` makes a type; move, rotate, mirror, scale, Change Base Level, copy and
Insert from File take it; groups don't (it follows its hosts). A floor plan draws its outline in the cut pen where the cut
passes through it and seen below the cut, down to the view depth; a ceiling plan draws it over the cut up to the range's
top; the 3D view draws its slab in the ceiling colour; IFC writes an `IfcCovering` of `.USERDEFINED.` type `Soffit` with
its covering quantities; schedules list it as "soffit". In the desktop, Roof: Soffit (under Roof, after Roof: Fascia) opens
Create Soffit Boundary at once in a plan or a ceiling plan, on Pick Roof Edges where the project has a roof, with the Draw
panel, Pick Walls and Pick Roof Edges: the roof
edge nearest the pointer (`soffit::roof_edge_near`, any edge, eave or rake) lights along its whole length in the
pre-selection colour, a 6 px strip with a halo and no halftone, and a click puts a line on it; Finish sends the lines Pick
Walls and Pick Roof Edges made as `picked` (a line drawn along an edge is not locked, as in Revit). Boundary Line and Slope
Arrow head the Draw panel, as Revit's: Slope Arrow draws the sketch's arrow, tail then head, at the Options Bar's Slope, and
Finish sends it as `arrow` and `slope` (Edit Boundary as a `modify` after). The Options Bar has the Height Offset From Level,
which the first eave picked sets, the board under it, until a height is typed in that sketch (an eave picked at another height
says so; the next sketch starts at 0 again),
and the Type Selector the soffit types; Finish makes it, and Edit Boundary redraws it. A wall picked across
two roof edges that the eave between them already joins runs on to both, and they are cut there (`Sketch::close_on_roof`), so
one eave's strip closes without trims. Finish says so when the soffit is outside the plan's view range
(`render::soffit_in_range`), as most over the cut are. Started in a 3D view or a section, the tool says in the error box to open a plan. Revit's sketch padlocks: the line
just picked and each line selected that lies along a roof's edge or a wall's face shows a padlock beside its middle, shut
when locked (Pick Roof Edges' and Pick Walls' lines come in shut while the Options Bar's Lock is on; a drawn line comes in
open), and what it lies along drawn dashed (`soffit::reference_of`); a click opens or shuts it, Finish locks the shut ones,
and Edit Boundary sends `picked` and `unlocked`. Left out: Room Bounding, Join Geometry with walls and roofs, a lock on a curved wall or a curved line, and picking in
the 3D view.

At a square corner of two compound walls, one core runs through and the other stops on it (`walls/compound.rs`). It takes
two walls and nothing else joined there, ending at the same point square to each other, straight, on their centre lines,
unattached, with the same base and top; each type three layers, finish, structure and finish, each with a material and a
thickness and none variable; on each face of the corner the same finish material in both walls; each wall longer than twice
the thicker one's thickness; and no door or window within that thickness of the corner. Any other corner keeps the mitred
cap. The wall with the lower GUID runs through: its core reaches the far face of the other's, whose core stops at the near
face of it, and the finishes on each face meet on the diagonal, as in a mitred cap. By GUID, not id, since a GUID never
changes: a corner brought in by Insert from File, whose ids can come in the other way round, keeps the same core through.
A copy is new walls with new GUIDs, so a copied corner can run the other core through. Where the cores' materials differ the return draws a seam along its core's end; where they are the same the
core reads as one. The cap is then five points, a step round the core (`walls::cap`), and plans and sections draw each
layer to where it ends (`walls::layer_geometry`, `LayerGeometry::band`, `LayerGeometry::interfaces`).

A project measures room areas at the walls' finish faces or centre lines (`Model::room_area`), or, with `By Wall`, as each
wall's own `Wall::room_area` says (none: `Model::room_area_default`, the last centre/finish setting). A centre line is run
on or back to meet at joins (`walls::centre_line`); a finish wall's face is run on to the chosen boundary of the wall it
meets, so a mixed corner closes as one corner. A room separator (`roomseparator`, made by `room_separator` a line per segment) bounds rooms as a wall's centre line
would and nothing else: it is no edge of a floor, a ceiling or a roof (`Model::bounding_lines` takes it, `wall_lines` and
`face_lines` don't; an end drawn to a wall's face runs on to its centre line there, so the line splits rooms measured at
the centre lines too; a parallel continuation touching a straight wall's end cap joins across that cap to the centre line without
moving or tilting the drawn separator, while a gap or a line along a wall's side is left open; curved walls retain the
crossing rule, without the parallel-cap connection), it is drawn in plan only,
and it goes to IFC as an `IfcVirtualElement` of `ObjectType` `RoomSeparation`
with an `Axis` polyline on its storey, which the import reads back. The desktop's Room Separator, beside Room, lays one a
click from the point before until Esc. A room's height is Revit's: from `base_offset` over its level up to `limit_offset` over
its Upper Limit, `top_level` (none: Not Bounded, the offset then over its own level). A new room reaches 300 mm under the
level above (`ROOM_BELOW_ABOVE`), or with none above is Not Bounded and 2500 mm tall; a room read from a file without them is
Not Bounded, 2500 mm. `Model::room_span` and `room_height` give it, `elements` its `unbounded_height` and `volume_m3` (the area times that height, not cut by floors or roofs), and the IFC
space is swept that tall. A room's colour on plans (its type's, `RoomType::colour`, `Model::room_colour`) styles that solid in IFC as other elements' colours do: an
`IfcStyledItem` on the swept solid, its unnamed `IfcSurfaceStyle` shading in the colour (`IfcSurfaceStyleShading`, which IFC4's
rendering style extends; `Step::surface_style`, which a material's style shares), so a viewer shades the space in it. The import
reads it back from the colour the space's body is styled in (`import::item_colours`) as a room type of that colour (`Model::coloured_room_type`), so a round trip keeps it and a space
another program styled comes in filled in its colour; a room that isn't enclosed has no body, so no colour, in IFC. A frozen room (`frozen`, an instance parameter: `room {frozen}` or `modify {id, frozen}`) keeps the
boundary it has when frozen, every way it can be measured (`Room::kept`, given after the command that froze it by
`Model::keep_rooms`, which the engine calls after every command, and let go when it is thawed): `room_region_at` returns it
and the plan draws it without finding the level's lines, so the walls are never searched for it again, which saves the time
of many rooms; moved, rotated or mirrored, its boundary goes with it, and only a bounded room can be frozen. An `IfcSpace`
comes in frozen to its own footprint, the same both ways (`import::Reader::footprint`: the profile and voids of a body extruded
straight up, else the outline of its body's underside; voids under a square millimetre are dropped): the file's word for
where the room is, which the walls round it, or none in a room model, needn't agree with. Where the walls do agree (the loop
they make round its point, at their centre lines or their faces, has the footprint's area to within 0.5%, and no room before it
has that space), it keeps what the walls make both ways instead, since a file gives one measure (BIMCraft writes the project's)
and the walls give both. One whose footprint the model can't keep comes in unfrozen, found from the walls. A room has a type (`Room::type_name`, `types.room`, `RoomType`; a new
project's `Standard`, which a file from before format 20 is given by `Model::migrate`), and a room type may name a floor type and a
ceiling type (`type {category: room, floor, floor_offset, ceiling, ceiling_offset}`): each of its rooms then has a floor and a
ceiling of its own (`Room::floor`, `Room::ceiling`, a `Finish`: none, `Connected` to the element by its GUID, or `Disconnected`),
ordinary `Floor` and `Ceiling` elements, so plans, sections, the 3D view, schedules and IFC read them with no room found.
`rooms::follow`, which the engine calls after every undoable command, makes them when the room is bounded and keeps their
outline, level, type and offset the room's: the outline is the boundary at the walls' faces however the project measures rooms,
found only on the levels the command may have changed (`dirty_levels`; in tests the engine holds that to `follow_all`, every
level). Measured on the tower's ten storeys (104,081 elements, 195 rooms a storey, `--example room_finishes`, release): a
wall move takes 2.9 ms with no room type naming one and 42 ms with every room having both, the same whether rooms are measured at
wall centres or faces (the faces are the one boundary the step finds, so centres cost no second one); a text note takes 0.5 ms and
0.7 ms; naming both on the type of all 1,950 rooms makes 3,900 elements in 0.5 s. A room not enclosed keeps the ones it has as they are, a frozen room's stay as it was frozen, a copy of a room gets its
own, and a connected one moved is put back. While connected, `modify` of what the room gives and `edit_boundary` are refused with
what to do; `room_finish {id, part?, action: disconnect|regenerate}` lets one go, an ordinary floor or ceiling from then on, or
makes a new one for a room whose own was disconnected or deleted (a connected one deleted is let go the same way). `delete` of a
room takes its connected floor and ceiling unless `keep_finishes`; a type that no longer names one takes it out. `elements` gives
a connected floor's or ceiling's `room`. Walls and columns (and structural columns) bound
rooms while their Room Bounding is on (`Wall::room_bounding`, `Column::room_bounding`, on unless set; `Model::room_bounding`,
`bounding_columns`, `room_lines`): a column's outline either way rooms are measured, a free one an island. A wall's own
`room_area` (Properties' Area Measured At) says whether it measures at its centre line or its finish face when the project is
`By Wall`; in a project measuring every wall one way the row shows that way and cannot be changed, and the wall keeps its own
value for when the project measures by wall again. A wall with Room Bounding off
still bounds floors and roofs picked by their walls. Walls and columns bound a level's rooms where its
Computation Height (`Level::computation_height`, 1200 mm unless set) cuts them. Their room-boundary joins use only walls
that bound rooms at that height too, so a raised wall cannot change the room below it; physical wall joins still use
walls that overlap in height. Room separation lines bound them whatever
it is. Two rooms can't share a space (`Model::room_bound`, `Unbound`): the one placed first (the lower id) keeps it, the
other is unbounded, and `room` and `inspect` warn. A room can be placed where nothing encloses it: unbounded, it covers a
`UNBOUNDED_ROOM` square round its point (`Model::room_outline`), as Revit's. A plan labels it NOT ENCLOSED, or REDUNDANT where another
room has its space. Its reference, a cross from the point it was placed at out along the diagonals to its boundary
(`geom::ray_hit`), drawn as the room's own lines (a click on it picks the room), is the subcategory `roomreference` under
Rooms, off unless shown (`graphics {show: ["roomreference"]}`), beside `roomseparator`, the separation lines.
Subcategories are general (`graphics::SUBCATEGORIES`: a key, its category, a name, whether it is off unless shown):
a view holds them as categories, with `Override::shown` for the ones off unless shown, `Graphics::hides` answers for
them (a category hidden hides its subcategories; Site's three origins are subcategories too, see [coordinates](coordinates.md)), and Visibility/Graphics folds them under their category. In a 3D
view rooms are off until shown (`graphics::OFF_IN_3D`, `Graphics::shows_in_3d`; `graphics {view: "{3D}", show: [rooms]}`,
or ticked in its Visibility/Graphics), every new 3D view so; shown, each is drawn as below, fainter than a selected one,
and a selected room is seen whatever the view says: a see-through solid in the selection's colour from its bottom to its top
(`orbit::room_solid`, drawn over the picture, so it shows through walls). With `room_area {at: "finish"}` (`Model::room_area`, Revit's Area and
Volume Computations) room areas are measured at the walls' faces instead (`face_lines` and the separators), the floor inside them; the IFC space
takes that outline, and its `Qto_SpaceBaseQuantities` give both whichever is set: `GrossFloorArea` and `GrossPerimeter` at
the centre lines, `NetFloorArea` and `NetPerimeter` at the faces, `Height` (the room's Unbounded Height) and `GrossVolume` and `NetVolume`. Walls, slabs, doors and windows
carry theirs too (`ifc::wall_quantities`): a wall its `Length` on its axis, `Width`, `Height` and side and volume, gross and less the
doors and windows in it (each cut to its height; joins aside). An attached wall omits `Height`, as it varies; its gross/net
volumes integrate the same clipped prisms as its geometry (including joins), and its side areas are those volumes over its thickness
(none for a wall of a type the project lacks, which is 0 thick);
a level slab its `Width` (depth), `Perimeter` and area and volume less its openings, a sloped or shaped one its `Width` and volumes; a door or window
its `Width`, `Height`, `Perimeter` and `Area`. Ceilings carry `Qto_CoveringBaseQuantities`: their thickness (`Width`),
`GrossArea` and `NetArea` less their openings and intersecting shafts. Roofs carry `Qto_RoofBaseQuantities`: `GrossArea`
and `NetArea` along their planes (including shaped tops), and `ProjectedArea` in plan. Gross and projected areas exclude
courtyards, net also openings and intersecting shafts; extruded and joined roofs measure their actual faces. A roof whose faces
can't be found (`Model::roof_faces` fails: a gable edge its footprint doesn't have) writes no area quantities, rather than zeros.
Pad and strip footings carry `Qto_FootingBaseQuantities`: `Length`, `Width`, `Height`, `GrossVolume` and `NetVolume`
(equal until geometry cuts are supported); a strip also gives its `CrossSectionArea`. Lengths are mm, areas m² and volumes m³.
An attached top or base follows the roof's or floor's plane
over each part of the wall (a roof's slopes each over its own part of the plan); a mirrored wall runs back the other way.
A wall's top is `Model::own_top`, and 3D, sections, plans, IFC and what a wall is attached to all read it there (`walls::heights`
takes it, or what the wall is attached to): its `top_level`'s elevation plus its `top_offset` (file format 15, Revit's Top Offset,
mm, negative below the level), or its base plus its `height` when it has no top level, which an offset does not touch.
`Model::check` refuses a wall whose top does not come out above its base, saying how tall it comes out and by how much to raise it.
The Properties palette shows Top Offset under Top Constraint for a wall that has one.
A wall, a floor, a roof, a ceiling, a column, a structural column, a beam, a pipe, a duct or a cable tray may carry a **shape another program drew it in**
(`imported`, `ImportedShape`: triangles in the model's axes, mm, in parts by material, at most `MAX_IMPORTED_PARTS` parts and
`MAX_IMPORTED_TRIANGLES` triangles; the Revit import gives each its Revit geometry: a wall's corners and lean, a roof's and a
floor's slopes, a column's and a run's section). The 3D view draws that in place of the element's own geometry (`view3d::imported_solids`, each
part in its material's colour) while the element is the one it was drawn for: the shape holds a key (`imported::key`, FNV-1a over
the element's JSON without the shape and its parameters' values, its type, what it points at (its levels, what it is attached
to) and each door and window set in it, with their types), and once an edit changes any of them, the element is drawn from its
own geometry again. A tag or a dimension on it, or a value of a project parameter, changes nothing. Sections and elevations,
which cut the 3D scene, draw the shape too, cut in one piece (`view3d::layered_with` gives it no layers); plans and IFC draw the
element from its own geometry always. `Model::check` holds a shape to its caps, its corners finite within `MAX_COORD`, and its
materials to the library's (a rename carries through, and a material a shape is drawn in is in use).
A door or a window stands in its wall from its `sill` up its type's height (issue #215). Edit Type sets the default for new
instances (a family's `Sill Height`, or `Default Sill Height` for a project type); already placed instances keep their own height.
A door whose type does not specify a sill defaults to 0. `Model::check` keeps its width within the
wall's length, its sill at or over the wall's base and under its top all across it (`walls::top_at`, which a roof the wall is
attached to may raise; within `TOL` of the top is at it), and the openings in one wall apart; its head may rise past the top, as
Revit lets it. The wall is then cut up to its top, a notch open there: `walls::prisms` leaves no part over the opening, so 3D,
sections and elevations draw the notch, and the door or window at its full height, past the top. A plan cutting through the
wall opens it at the opening as ever; one cutting over the wall's top cuts neither, and sees the notch's sides across the wall
from above (`walls::notches`). IFC writes the opening's void at its full height (a boolean takes off only what is in the wall)
and the door or window at its own size, and the wall's net quantities take off only the part of each opening in the wall; the
IFC import brings such an opening in, and leaves out with a note naming the file's wall one whose sill is at or over its top.
When `door` or `window` explicitly names a `level` different from its host wall's level, placement starts at that level's
elevation (a window adds its supplied or type/family default sill). The command converts that absolute elevation to the
native `Opening::sill`, which remains relative to `Model::own_base` of the host; previews use the same builder. For example,
a level at 3400 mm and a window sill of 900 mm give a window at 4300 mm even in a wall starting at ground level.
A door's or a window's sill is above its level, whatever its wall's base is set to; with no level requested that is the
wall's (`Model::base_story`). In a wall that starts so far over its level that the sill is under its base, a `sill`
given is refused with the lowest the wall takes, and with none given the type's (a door's 0) is above the base. The
reply's `sill` is over its `level`. A wall's base moved on its level (`base_offset`) leaves its doors and windows where
they stand over their levels (`openings_kept`); one the wall no longer reaches there goes onto its base and no higher,
and one that stands on a base over its level comes down with it, as low as the level (`openings_with_base`). `move` with
a height takes the wall whole, its doors and windows with it. A supplied level is validated even with an explicit
`wall`. Existing host-fit checks and rollback still refuse a sill below the host base or at/above its top. A level given
another elevation takes the doors and windows on it along (`modify`): each goes up as far as its level, less what its
wall's base rose, and one the wall has no room for stays; the reply counts them (`openings_moved`) and names those left
(`openings_left`).
The level asked for is kept (`Opening::level`) where it isn't the one the opening stands on, so an upper floor's door in a wall two stories
tall is on its own floor: `Model::level_of` answers it, and schedules, Tag All, filters and IFC's storeys follow. None means
the one it stands on (below). `Opening::sill` stays above the wall's base whatever the level; what people
read and type (`elements`, schedules, Properties, `modify`) is above the opening's level: `Model::sill_height` is the only
place that turns one into the other. `modify` with `level` alone changes the floor it counts on, not where it stands. A wall
put a level up takes its openings' own levels up as far, or leaves them where they stand when no level is there; deleting the
level does too; a tag may stand in a plan of either level.

Select one native roof by extrusion and use **Edit Profile**. The desktop opens 3D facing the roof's upright reference
plane: local X is distance along `extrusion.line`, local Y is height above its reference level plus offset. The profile
describes the roof's underside; thickness and layers still come from its type. Extrusion Start and End remain independent
instance properties, sweeping perpendicular to that plane. The footprint's Slope field is hidden on extrusion instances:
their pitch comes from the profile's segment rise/run.

The draft reuses sketch lines, selection, joined endpoint grips, Delete and local Undo. Line/Polyline draw straight
segments; Split, Trim/Extend, Offset and Vertex use the existing sketch operations. A selected line also exposes its start
and end Along/Height coordinates in project length units. The shared `snap::among` resolves draft geometry and angle
constraints in those local coordinates, without treating world-plan geometry as profile geometry. Model-edge picking,
curved profiles and general sketch Move/Copy/Mirror are not added. Existing 3D Align reports its limitation.

`sketch::extrusion_profile` orders straight segments drawn in either direction into one open chain. It refuses gaps,
branches, overlaps, closed/curved shapes and vertical segments. Finish sends only `extrusion.profile` to existing `modify`;
`Model::check` remains the authority on bounds and extrusion validity, and a refusal leaves both model and history intact.
Successful Finish is one model Undo step and reselects the roof; Cancel drops the draft and reselects it. No new file
format, roof geometry engine, CLI command or MCP mutation path is introduced. Save/reopen, hosts, layers and exports
continue to read the same roof data.

Tests: `sketch::tests::extrusion_profile_*` covers ordering, invalid topology, shared modify, identity, attached-wall
heights and reopen/history; `tests/sketch3d.rs` covers contextual activation, Finish/Cancel and real grip/numeric editing
of a rotated/offset roof in both desktop profiles. `BIMCRAFT_EXTRUSION_DUMP` requests optional graphics captures.

The **Floor**, **Ceiling**, **Roof** and **Shaft** tools and Boundary Line open one empty contour sketch: a floor, a
ceiling, a roof, a shaft and a Framing System are all drawn and finished by the same code
(`crates/ui-egui/src/contour.rs`). The Roof tool no longer roofs the plan's walls on a click; `roof {level}` without a sketch
stays a scripting command. While the contour is drawn, each tool keeps its own Options Bar: Height Offset for a ceiling,
Slope, Overhang and Gable for a roof, Top Constraint and Height for a shaft; Finish reads them again. A courtyard or an
opening is a loop inside the outline. Nested loops make one element for each region: the outer element keeps its holes and an
island inside one becomes another element, as an island inside a floor's opening becomes another floor. Edit Boundary does
the same: the largest region stays the edited element and each island becomes another element, all in one model Undo step.
Finish makes one element for one region; Cancel changes nothing.

A roof by footprint is the straight skeleton of its outline and its `courtyards` (`skeleton::faces`: the outline
counter-clockwise, the courtyards clockwise, the roof to the left of every edge): each edge moves in at speed 1, a gable's at
0, and its slope rises from it, reaching the roof's base `overhang` in from its eaves; a courtyard's edges number on after
the outline's, and every ring keeps its numbers whichever way round it runs, so `gables` stay put through a mirror.
At creation, an explicit `boundary` or `sketch` is the wall line: `overhang` (0 by default) moves the eaves outward and
into each courtyard, preserving edge numbers and sketch slopes. A ring that collapses is refused. The stored boundary
and Edit Boundary are the resulting eaves, so finishing an unchanged sketch does not apply the overhang again.
`Roof::slopes` (file format 15) gives each edge a slope of its own, in degrees, numbered as `gables` are: 0 is the roof's `slope`,
and an empty list, every edge. `Model::roof_faces` then moves an edge in at the run over the rise of its slope, scaled so the
shallowest moves at 1 (every edge at one slope still moves at exactly 1), so edges of different slopes reach the same height
together and the slopes meet along their hips; the eaves stay level, the roof's base `overhang` in from them lowered by the roof's
`slope`, whatever the edges' own. A gable stays upright whatever its slope, and a flat roof (`slope` 0) keeps its `slopes` as it keeps
its `gables`, unused. `Model::check` refuses a list of the wrong length, saying how many edges there are, and a slope outside 0
to 75°, saying which edge. A sketch line may carry a `slope` (`SketchLine::slope`; the Slope row of Properties, with lines of a
roof's sketch picked, sets it): the roof keeps it as the `slopes` of the edges along that line (`sketch::along`), never in its
`sketch`, which `sketch::check` refuses to hold one. `edit_boundary` keeps the slope of an edge that stays or that a new
line cuts in two (an edge lying along an old one), the lines' own `slope` (0 sets the roof's) winning over it, and without
`slope` on the lines it keeps what the edges had; `edit_boundary` without a sketch gives the lines with the slope their edges share.
A roof sketch line also takes `defines_slope`: false makes its edges upright, true slopes them. The selected line's
Properties checkbox changes this draft until Finish; selecting several lines applies it and a common pitch together.
The checkbox is indeterminate when definitions differ; the pitch says Varies for different stored overrides (blank/zero inherits).
Unselected lines keep their settings; selecting alone adds no history. The shared `roof` / `edit_boundary` commands resolve it into
the existing `gables` list and clear automatic `gable` when explicit choices are supplied. Reading the boundary returns
the effective choice, including automatic gables. These line properties are command/draft data only, not new saved fields.
A selected pitched footprint roof also offers **Edit roof pitches** in Properties. `roof_edges.rs` keeps a transient
selection of source-edge indices and a draft `slopes` array. Numbered physical eaves are picked in plan or 3D;
selected eaves and their plane perimeters are outlined, with a count, a Selected pitch field and a Selected plate offset field (in the project's units). Ctrl/Command
adds/removes an edge and Shift removes one. Pending edits remain listed when selection changes. Apply sends one
existing `modify` with the `slopes` and `plate_offsets` that changed; Cancel/Escape discards the draft. Default slope and shared underside eave datum are
unchanged, though plane thickness, intersections and attached geometry still follow their normal rules. The drawing
updates on Apply. Undo/Redo waits until Apply/Cancel; changing tools, leaving plan/3D, external selection or a changed
model ends the draft. The mode's Defines Slope checkbox turns the picked edges' slopes off or on (`gables` in the same `modify`), an edge
without a slope being picked where the roof's surface ends along it; boundary geometry remains in Edit Boundary.

An edge without a slope is said one way, by the roof's `gables`: it stays where it is in the skeleton and raises no plane, and what it
looks like is what the slopes that meet it make of it: a gable's end where two meet there, a level edge where one runs along it, as a
shed's high edge. A pitched roof with one slope goes to IFC as a `SHED_ROOF`. With a roof selected, Shape Editing's **No Slope** and
**Defines Slope** set the edge clicked, whose own pitch is kept. A roof's footprint or Edit Boundary sketch has the same two in its Roof
Edges panel (`sketch/roof.rs`): with lines picked they set those at once, else each line clicked. A line that raises a slope has a small
triangle at its middle, its apex into the roof; the marks are the sketch's alone, and a flat roof's sketch has none. Edit Boundary on a
roof opens in Modify. The one straight line picked shows its length and its distance to the nearest parallel line on each side as
temporary dimensions: a number typed moves its far end along it, or the whole line square to itself, the joined lines following, as one
step of the sketch's undo, and a change that would break the loop is taken back and explained.
`Model::roof_faces_by_edge` carries each source edge through winding normalization and joined-face clipping; dropping
those indices produces the existing `roof_faces` geometry. Edges without a slope, flat and extrusion roofs supply no
sloping footprint face. The mode outlines source face perimeters, not opening/shaft cutouts, and overlays them through other
geometry for explicit selection. It does not offer ridge/valley dragging or face-interior picking.

The roof tools' Slope box, the selected roof's Slope field and its sketch-line Slope field accept degrees, positive rise:run / rise/run
(`6:12`, `6/12`, `1/2`), or positive percentages (`50%`, `12.5%`), storing degrees. They
display degrees, or `8:12` in an imperial project where the pitch is exactly that, to a quarter in 12 (`roof_pitch_text`).
Percentage means 100 × rise/run: `50%` equals `6:12`, and `100%` equals 45°. The existing 75° limit still applies.
Blank (or bare zero) inherits only on an edge; bare zero on
the roof makes it flat. A pitched roof still needs at least one slope-defining edge: Finish refuses an all-upright
draft without changing the model. Project-wide slope formats and extrusion-profile editing are separate features.

The overall inspector reports common effective pitch or Varies, excluding upright edges. An edit involving individual
pitches opens a per-edit choice: keep those explicit pitches and change the inherited ones, or apply the new pitch to all
defining edges. `Model::roof_with_pitch` builds both candidates; inheritance markers and upright-edge pitches are retained.
The preview uses the same `roof_eave_height` datum as `roof_faces`, shows its before/after elevation and signed movement
in project units, and keeps the base level/offset unchanged. Apply is one command; Cancel and a stale preview apply nothing.
Zero still makes the roof flat with its edge settings retained but unused. This choice/warning is an intentional product
adaptation, not a claim of the same dialog in native Revit.

`modify` shares this contract with CLI/MCP: changing `slope` when individual pitches are involved requires
`roof_slope_mode: "inherited" | "all"`. If it moves the eave, the command refuses without mutation/history and gives the
signed delta in mm; `allow_eave_change: true` explicitly accepts it. The choice flags are command-only. `all` cannot be
combined with a separate `slopes` array. Inherited-only roofs retain direct overall editing. No stored datum or file-format
change is introduced; the existing eave/overhang semantics are preserved and made explicit before the edit.
**Rafter Cut and Fascia Depth.** In the desktop both are rows of a roof's Properties under Construction, as Revit has them: Rafter Cut a
drop-down (Plumb Cut, Two Cut - Plumb, Two Cut - Square), Fascia Depth typed, and grey on a plumb cut, which has none. Choosing a two
cut there for a roof whose depth is 0 starts it at `fascia::first_depth`: its fascia's height, else half its thickness. A two cut keeps the depth the roof
has, and a typed or commanded 0 is a knife-edge eave. As Revit's, a footprint roof's `rafter_cut` says how its eaves end (`RafterCut`, format
22): `plumb`, the default, a face standing plumb the roof's whole thickness; `two_cut_plumb`, a plumb face `fascia_depth` mm
tall down from the eave's top, then a level cut in to the underside; `two_cut_square`, a face square to the slope
`fascia_depth` mm deep, then a level cut in from its foot. Each sloping edge is cut, courtyards' too, never a gable. The
depth is kept as typed and built as at most the roof's thickness measured that way (Revit clamps it the same; checked in
Revit 2027), and a plumb cut keeps it unused. `Model::check` refuses a depth that isn't finite or lies outside 0 to
`MAX_COORD`, and a two cut on an extruded roof. A depth of 0 ends a two cut's eave in a knife edge, level with its top, as
Revit 2027 draws it (checked). `Model::roof_eave_cuts` gives each slope's cut
planes; `roof_prisms`, the roof as built, splits each eave's pieces there, each from the highest of the underside and the
cuts up to its top, so a depth past the thickness cuts no more than all of it. `roof_layer_prisms` keeps the uncut slabs
whose layers run parallel: framing, a framed roof's section layers and `roof_slabs` (IFC still writes plumb eaves) read it.
The 3D view, quantities and what attaches under the roof read the cut prisms. A cut piece keeps its layers: the 3D view
(`layers_of`, through `slope_under`) and a section band it by the layers of the uncut slab it came from, parallel to the
slope's underside, so the structure stands on the level cut and the finish and substrate keep their thickness. A fascia hangs from the
eave as it is cut (`fascia::eave_origin`, which anything else along an eave reads too): its bottom origin at the foot of the
plumb face, or of the square face with its profile turned square to the slope; its top origin at the eave's top. So a roof
switched to a two cut takes its fascias with it, where Revit fails them on Two Cut - Plumb.

**Plate Offset From Base.** `Roof::plate_offsets` (format 22), as Revit's Plate Offset From Base, gives each edge of a
footprint mm over the roof's eave datum, numbered as `gables` are: that eave stands so much higher (or lower), its slope
rising from there, and `Model::eave_height(r, edge)` says where (what a fascia or gutter on that eave hangs from). Revit
shows it on a Pick Walls footprint line, and as Offset From Roof Base on a drawn one; BimCraft takes it on any edge. An
edge raised D over the lowest is the same plane as its eave moved out D over its slope at the lowest, so
`Model::skeleton_over_moved` (which #918's mitred tops share) takes one weighted skeleton of the footprint with each edge
so moved, and `roof_faces` cuts each face back to the footprint (piece by piece where that isn't convex, the pieces joined
again by `geom::joined`, so a slope is one face to what draws and frames it); with every eave alike nothing moves and the roof is as
before. An eave then
ends where its own slope does: at an outside corner a lower slope beside it wraps under its end, and beside an inside corner
the raised slope runs on past its line, over the start of the lower eave. `Model::eave_extents` gives each eave's stretch of its
edge, which fascias run along, and a two cut is made only along it (`EaveCut::within`).
A footprint that would fold over itself (an eave raised out past a short edge beside it) is refused, saying so.
`edit_boundary` keeps each offset with its edge, as it keeps slopes. `Model::check` refuses a list of the wrong length
and an offset that isn't finite within ±`MAX_COORD`.

**Rafter or Truss.** `Roof::rafter_or_truss` (format 22), as Revit's Rafter or Truss, says where the plate height (the
roof's level and offset, and an edge's plate offset) is measured on an edge picked on a wall: a roof's sketch lines take
`picked` (`{wall, face, offset}`, the offset its overhang out from the face), as a floor's do (`pick_walls.rs`). `truss`
puts the plate height where the underside meets the wall's outside face, `rafter` its inside face; the core's faces where
the line was picked on the core (Revit's Extend into wall (to core)), else the finish's. The user checked this in Revit 2027:
a truss crosses the base height at the exterior face, a rafter at the interior. `Model::roof_bearing(r, edge)` says how far
in from the eave that face is, and the eave stands that run at its slope lower (`edge_plate`, the one rule `eave_height` and
the faces share), so the moved-edge skeleton above builds it. The faces are read in plan, along the wall's own run and
not cut by its joins (`walls::face_line_plan`), since the joins need the walls' heights and a wall attached to the roof
takes its top from the roof: walls attached to the roof picked on them stop under it, as in Revit. Left out, on a line drawn by hand, a curved or skewed face, or
a line no longer on its face, the edge bears at the eave datum. A roof's picked lines follow their walls after each
command, as a floor's do (`pick_walls::follow`): a wall moved, flipped or given another type moves its eave, the overhang
kept out from the face (the user checked both in Revit 2027), and each edge's slope, plate offset, gable, fascias and gutters stay
with the edge made from the same line (`roof_on`, `edges_from`): a round wall's eave may be drawn in another number of edges
at its new radius, which numbers every edge after it again. A roof's Overhang given over a sketch with picked lines becomes their offsets, and
the straight lines drawn between them move out with them, each away from the roof whichever face it was picked on
(`pick_walls::push_out`). In the desktop, Finish on a roof sent with Pick Walls lines sends their picks, Edit Boundary opens
with them, and Properties has Rafter or Truss (None: at the eave). A new roof whose every line is picked with one Overhang has
its base height at its walls: Finish makes it a `truss`, so its eaves hang the overhang's fall lower and still follow. No edge
bears on a curved wall's face, so with one among them its `offset` is lowered by that fall instead.

## Sloped ceilings

`Ceiling::slopes` (file format 42) gives each edge of a ceiling's boundary a slope in degrees, edge i from point i to the
next: 0, that edge doesn't slope and the wall there runs up to the ceiling, as under a gable; empty, the ceiling is level and
its file is what it was. `Ceiling::flat_at` is where the slopes stop: its underside is level at that height over the level.
`offset` is the underside along the sloped edges. A room's own ceiling stays level until `room_finish` lets it go.

`ceilings.rs` works it out (`Model::ceiling_shape`): the undersides are a pitched roof's faces over a roof of the ceiling's
outline that is never kept (`roof_faces_by_edge`), an edge without a slope its gable, and the tops meet where their planes cross
(`roof_tops_of`), the thickness square to each slope. One sloped edge asks no skeleton, which refuses some rooms for it: it is
a plane from that edge up, level at `offset` where the room turns back behind it; so are several edges in one line at one slope
(a shed's, on both sides of a bay). A ceiling has no upright faces, so slopes that stand apart in height along an edge they
share (`widest_step`) are refused, naming the edges they rise from: a jog in a wall that slopes makes them. Where the wall jogs
into the room, a chimney breast's own edge is left upright; where it jogs out, the boundary is drawn straight across the bay and
the bay has a ceiling of its own. `flat_at` then cuts each face where it gets
there. Where several slopes leave part of a room none of them reaches, the command is refused and nothing changes. The shape is
kept (`Derived::ceiling`) by what it is made of, its heights over `offset`, and shared by the model's copies: a pan, a turned
camera or a level moved works nothing out again.

`Model::ceiling_prisms` is what every reader takes: the 3D view, sections, areas (along the slope) and volumes, the headroom
over a stair, the faces components stand on and cut, and IFC, whose body is then a shell round each piece as a roof's is
(`Model::ceiling_slabs`). `ceiling_under` is the plane of its underside over a point and `ceiling_heights` its lowest and highest.
The reflected ceiling plan draws the ridges, hips and valleys and the edges of the flat top (`Shape::creases`), its material's pattern and no tile grid (`elements` says `grid_drawn: false`, Properties Tile Grid Drawn),
shows a ceiling that starts under its cut plane but rises over it, and a spot slope placed there reads the underside.

Slopes go with their edges: through a move, a turn, a mirror (which turns the boundary round) and a copy; `edit_boundary` keeps
them on the edges that stay or are cut in two, and a sketch line's `slope` sets those along it (0 stops them sloping); `modify`
with a new `boundary` and no `slopes` does the same. `modify {slopes: 30}` slopes every edge and `[]` makes it level again.

In the desktop, Edit Slopes (`crates/ui-egui/src/ceilingslopes.rs`; Shape Editing with a ceiling selected, and its right-click
menu; Finish or Esc leaves it)
opens the reflected ceiling plan if another view is up. A click on an edge slopes it as the Options Bar says; one that slopes
already is picked, its slope there to change, and clicked again it stops. Slope takes degrees, a pitch (`6/12`) or a percent.
Slope All Edges makes a hip, Make Level takes every slope off, Flat Top At is `flat_at`, and Peak Height reads how high it gets.

Over the walls (`floor_outline`, which `roof_footprint` grows by the overhang), a loop of them standing free inside the outer
ones, joined to none of them and with no room in it, is a courtyard, open through the floor and the roof; one joined to them,
or with a room in it, is rooms, and both run over it.
`floor_outline_faces` (the `floor` command's `outline` and `outline_offset`, and Walls' Outline in the desktop's floor
sketch) runs the outline along a face of each wall instead: `interior-...` is the side the floor is on and `exterior-...` the
other, and `-finish` is the finish face while `-core` is the structural core's (`walls::core_faces`), which a wall type with
no structural layer has not, and asks for a finish face instead. `-core` is what the desktop picks first, as Revit's Pick
Walls does with Extend into wall (to core); `centre` (with an offset too) is the wall's centre line, and no offset along it
is still `floor_outline`'s joined outline, so a project from before this change keeps its floor. A centre-line Outline Offset
goes toward the floor inside the loop by default, on every wall whatever way it was drawn; Space turns it to the outside, and
again inside. Walls' Outline on the desktop
opens the Options Bar instead of putting lines in at once: it chooses the line the outline follows (Wall Centre Line,
Interior Face or Exterior Face), the wall component that face is (Finish or Core), an Outline Offset from it and DRAW, which
puts the outline in the sketch as another one: DRAW adds a contour, it does not replace the ones already there, and one whose
lines are exactly those of a contour already in the sketch is refused with a message instead of drawn twice. If a core face is
asked for and a wall has no structural layer, the outline follows that wall's finish face and the status says so; the
`floor {outline: "*core"}` command still refuses such a wall by name. A corner of
the contour follows the lines of its two walls on to where they cross (a square corner, never a 45° cut) whatever the
offset. Individual Pick Walls lines of the same Offset are joined the same way at the corners they share, including the
closing corner of a loop. Walls' Outline takes the Modify arrow: a wall
clicked is picked or unpicked, and a box drawn round walls picks them as a box does in Modify (left to right what it
encloses, right to left what it crosses). DRAW follows just the picked walls; with none picked it follows every wall of the
level. The panel stays open after DRAW, so the line or the walls can be changed and drawn again; Esc clears the walls
picked, the Modify arrow keeps the mode on, and another tool, Finish or Cancel leaves it (choosing a Draw tool puts that
tool on instead). `sketch {"wall": ..., "face": ..., "offset": ...}` gives one wall's face line for MCP and scripts, using
the same line, face names and finish fallback as the UI. Pick Walls and Walls' Outline take an Offset as well, and an
`outline_offset`: a positive one moves the line away from the wall, through its thickness, and a negative one toward its
inside. The line Pick Walls places in a
floor's sketch remembers its wall, face and offset (`picked`), and keeps it after Finish: while Pick Walls is on, the line the click would
place is previewed on the face under the pointer, and Space flips it to the other face of its wall. Typing in the Offset field, Space flips it
too, but in feet and inches a space inside a length (`1' 6"`, `6 1/2`) is typed (`space_typed`) and a second one flips. Lines
picked on different faces, one wall's outside and the next one's inside, still run on to each other at the corner. Selecting the line in
Modify shows the wall, Extend
into wall (to core) and Offset, and Flip (or a double click) puts it on the other side of the wall. A line changed by hand
(a grip, a trim, a fillet, an offset or a split) off its wall's face stops following its wall; one only run on or cut back
along the face keeps it. A floor's picked line stays on its wall after Finish, as Revit's does (#680, `pick_walls.rs`): a
command that moves, turns, flips or retypes a wall (or edits its type's layers) puts each line picked on it back on the face
it names, the face worked out again from the wall's layers (so a core face stays on the studs when the siding gets thicker),
and the lines it meets at its ends run on along themselves to meet it again (`pick_walls::fit`); the floor's outline is solved
again in the same undo step, and a wall that would leave the floor no outline refuses the command, naming the floor. A flipped
wall keeps the floor on the same side: the line takes the face of the same kind on that side, as Revit 2027 does. A floor
moved, or its sketch edited, off its walls lets them go; one moved with them keeps them. A floor pasted or copied
(Copy, a mirrored or a turned copy) without its walls lets them go too, and one copied with them follows the copies, never
the originals (`duplicate` in `commands.rs`, `clipboard.rs`). A wall a locked or equal dimension moves is followed as well,
since the floors follow after the locks (`constraints::keep`). A wall deleted leaves its line where
it was, drawn, and the reply's `warning` says so. Edit Boundary opens with the picked lines picked again, so the Options Bar's
core and Offset still apply to them. In a command a sketch line takes `picked: {wall: id | GUID, face, offset?}`, and a line
given by `picked` alone is that face's line, joined to its neighbours: `floor {sketch: [{picked: {wall: 100001, face:
"exterior-core"}}, …]}` is Pick Walls for agents. A roof's lines keep `picked` too (above); a ceiling's or a shaft's
sketch refuses it.
A roof's `join` runs it into another: it ends where it meets that one's top, as a dormer's roof does, or a cricket's, a small gable
roof behind a chimney. A canopy can run into a wing that runs into the main roof. In either order, each roof ends at the
slopes left after its host's own join. A roof cannot join itself, directly or through other roofs. A chain can have up to
32 successive joins (33 roofs). The limit applies to each path, so several wings can still share the same main roof.
In the window it is Join Roofs and Unjoin Roofs on the ribbon's Modify Roof panel (`Tool::JoinRoofs`,
`BimApp::join_roof_to`), with one roof selected: click the roof it runs into, in a plan (by its edge or anywhere over it) or the 3D view.
`Model::roof_join_refusal` says why a roof can't be joined, and the tool lights only those that can.
`Model::roof_faces` are its slopes, each the loops round it in plan (a slope can close round a courtyard whose far side is a
gable) with the plane of its underside, trimmed where it `join`s another; `Model::roof_pieces` are those less their holes
and its `openings`, convex where cut. Each slope is its type's thickness square to it, so a steeper one is thicker plumb: where slopes of different
pitches meet, their tops meet along other lines than their undersides do, and a slope cut plumb over its underside's line stood
a spike over a ridge or a hip and left a notch in a valley (issue 918). `Model::roof_tops` is the roof's top where its slopes
rise unlike: the same slopes over the footprint with each edge moved out by its rise over its slope, which is where each top
reaches the eave line, so a straight skeleton of its own; `Model::roof_prisms` cuts each piece under the top where it is, so
the slopes are mitred, each piece from its own underside up to the top over it. A roof of one slope, a shaped or
an extruded one, or one whose moved footprint folds over itself (a thick roof past a short edge beside a reflex corner) or has no skeleton is cut plumb as before. A floor sketch of nested loops makes a floor for each region `sketch::solve` finds: the
outer one with its holes, and a region inside a hole (an island) as another floor. A floor's top is at its level plus `offset`,
or with a slope arrow, there at the arrow's tail and rising `slope` degrees toward its head (`Model::floor_top`); it's its
type's thickness across the slope, so plumb it's thicker. Its `openings` are holes inside it, apart, and `Model::floor_slabs`
what's left, convex where cut. A floor's `shape` (IDEAS MOD-16, [design](../shape-editing.md)) folds its top into planes:
points `z` mm above (negative, below) where the top would be without them, and split lines it folds along, each a part
with an id and a GUID (`ShapePoint`, `SplitLine`). `Model::shape_planes` triangulates its outline, openings, points and
lines (`triangulation::constrained`), lifts each corner by the point there (a corner with none stays at 0) and merges
neighbours in one plane; `Model::floor_faces` are those planes in convex pieces, or the unshaped top, and `floor_slabs`,
the 3D view, sections and the element's details take them. In IFC a shaped slab is one closed `IfcFacetedBrep`
(`Model::shape_solid`: its top's planes, the same planes under them, plumb sides round its outline and openings, each
corner written once), and a sloped or shaped slab gives `GrossVolume` and `NetVolume`, its plan through its depth plumb;
every floor's details give `volume_m3`, what's left of it in plan (shafts too) through that depth. A shaped floor is its type's thickness plumb, so its planes meet
underneath too, and has no slope arrow (`Model::check`, `shape_ok`, refuses one, and points outside the outline or in an
opening, points within a millimetre of each other, a split line's end that is no point and no corner, and lines that
cross). A wall attached to one follows `Model::shape_triangles`, its top over the whole outline as if its openings were
closed, as a slope arrow's plane runs on over them. Plans draw each plane's edges as thin as the outline. `edit_shape`
gives the shape anew or says what it is, `add_point`, `add_split_line` and `reset_shape` change it a piece at a time (an
end of a line that is no point becomes one, at the height the top has there), `edit_boundary` keeps what stays inside the
new outline and its openings, cuts a split line where it leaves them, and gives each new end and each new corner a point at
the height the top had there, so a hole cut through a shaped top leaves it as it was round the hole; it names what it
`dropped`, `cut` and `added`. Moves and mirrors take the shape along, and snaps find its points. A flat roof by
footprint (`slope` 0, no extrusion, joining none) takes a shape too (`Roof::shape`, `Roof::unshapeable` says why another
can't): the commands, checks and both views' tools see its top as a floor's (`Model::shapeable`, `Model::roof_as_floor`:
its footprint, its courtyards and openings as openings, at its top), and `roof_faces` lays each plane's underside its
thickness below, plumb (`roof_rise`), so its slabs, IFC, sections and the walls attached under it follow its falls; plans
draw its creases thin. Under its type's variable layer a shaped roof's underside stays level at its base
(`Model::roof_under`, `roof_prisms`), as a floor's does: its layers in 3D and sections share `Variable::bounds` through
`Model::variable_under`, walls attached under it stop at that underside, IFC writes it as one closed faceted Brep
(`Model::roof_solid`), and `Model::check` refuses a point that leaves the layer thinner than nothing. `falls` (`falls.rs`) gives a floor or a flat roof its shape from its drains and the least fall:
catchments nearest each drain, ridges between them at the top's height, valleys from each drain to its catchment's corners,
each drain as deep as the fall takes its farthest corner; round an opening the valleys turn at its corners, which lie on
the drain's cone, and ridges drawn part the top first. A slab or flat roof whose top isn't one plane comes in from IFC
shaped (`import::shaped_top`), its variable layer marked by its `Description` or, under a level underside, guessed
(`import::guess_variable`); and a spot slope (`Spot::slope`) reads a floor's or roof's fall in a plan. A layer of a floor or roof type may be `variable` (one a type at most; never a wall's or a ceiling's): under a
shaped floor of that type, the underside stays level where the unshaped floor's was (`Model::floor_under`), the layers
above the variable one follow the top, those below it stay level, and the variable one takes up the difference
(`Variable::bounds`, which the 3D view's layers and sections share). Its pieces are then prisms from that level underside
(`Model::floor_prisms`), its volume is less where its top falls (`Model::floor_volume`, `model::volume` for IFC), a wall
attached under it stops at the level underside, and `Model::check` refuses a point that would leave the variable layer
thinner than nothing, saying by how much to raise it. Reinforcement arms a shaped floor only when a variable layer lies
over all its structure: the bars keep to the layers under it, as on a level floor that thick. Without one it refuses,
saying why. In the desktop, a floor selected shows Shape Editing in its contextual tab: Slope Arrow, Modify Sub Elements (a point, a corner or an edge's two ends,
`Floor::shape_pick`, to the Options Bar's Elevation), Add Point (a
click on the top, at the Options Bar's Elevation, above the unshaped top or, with Absolute, above the level; empty, the
top's height there), Add Split Line (two clicks, snapping to points, corners and edges) and Reset Shape, each a command.
While one is on, each point's height is labelled beside it (`Model::shape_labels`); under Modify Sub Elements a point's
grip drags it in plan at its height, its split lines with it (`Shape::moved`), in one `edit_shape`. In the 3D view the
same tools work on the floor's top: each point's and corner's grip drags its height up or down, and clicks land on the top
(`view3d::shape_handles`, `on_floor_top`, `shape_pick_3d`); both views run `shape.rs`. While a grip is held, either
view draws the creases its release will leave (`Model::shape_creases` of the floor with the shape it would have). Type Properties ticks a floor's or a roof's variable layer. A ceiling's `offset` is its underside; its `openings` are holes as a floor's
are, and `Model::ceiling_slabs` what's left. A shaft cuts each floor,
ceiling and roof its span reaches into over its outline, all the way through (`Model::less_shafts`). A stair or a ramp
is runs and landings laid out from its start (`stairs::stair`, `stairs::ramp`): a landing after `at` risers (a ramp's, `at`
mm up), as deep as the runs are wide, the next run turning by its `turn`; a railing on one follows its walk line moved out to
its side (`stairs::railing`), so it goes wherever its host goes. A railing may follow more hosts (`hosts`, `railing_hosts`; the desktop's Edit
Hosts, picked as Edit Group picks members): stairs, ramps, floors, roofs and toposolids; its line in plan stays (Edit Path
redraws it, `sketch::open_path`), and its heights are those of the first host under each point (`railings::follow`), so one
railing runs up a stair and on along the floor it comes to. Its line is cut where what is under it changes
(`Ground::stretches`: each step, landing, floor or nothing, the change found by halving): over steps (a run's treads, a
winder, a spiral's or a curved flight's) its nosing line, from each step's front edge at its top to the next's
(`railings::nosed`), so a curved or spiral stair's line climbs as one smooth slope; a landing level; a floor at its
slope. The line is each part's own straight line, and where a flight starts a riser above its landing (`transition` `continuous`) the higher line runs on at its slope
over the lower part until it meets that part's line, higher there than it need be by at most the step (the type's
`extra`, 200 mm, the most it allows) and within a going and a half; where it would not meet (an inner corner's flight
running beside the other) a joining slope steeper than the lower line meets it instead (`railings::envelope`). A
`gooseneck` runs level to the step and goes straight up or down there, the higher side running on over the lower by
`extension`; `separate` ends each rail there. `raised` takes the rail level over the landing as high as the
upper flight has it (`railings::levels`), running on into that flight as far as the corner, the easing and the cap there need,
and drops it straight to the lower flight just before the landing, so no stretch both turns in plan and climbs. Only the rail the
balusters go up to and those over it take that line: a rail under them keeps the landing's own height and steps at the flight. For
a pipe handrail that must stay as high over the landing as over the steps, use `gooseneck` with the rail's `bend`.

Each rail says how it meets the posts (`at_posts`). `over` runs on over them, a post coming up to its underside. `stops` ends it in
the middle of the post where it would turn or step (`railings::ended_at_posts`): a flight's straight on its slope, a landing's level
at the landing's own height, the newel that goes up to it running past the highest end by its `past` (60 mm); at a corner with no
post the rail is mitred, at a step with none it ends there. `beside` runs on past them by its `offset`, a post coming up to its top.
Its changes of slope are its `fitting`: `eased` makes each a curved fitting (`path::eased`: an easing 3.5 times the rail's depth in
radius, or its `bend`, the turn to level 1.5 times, smaller where they don't fit), and posts and balusters go up to the curve;
`mitred` is the same line sharp, or rounded by its `bend`; `usual` is eased where the rail is raised over landings, else mitred. A
rail over the posts with a `cap` widens to a round cap that wide over each post it is level on (`railings/cap.rs`): the rail's own
section turned about the post, one shape kept for the type. An end on a slope with a post is made level as far as its cap and
easing reach; a post along a flight, or at a step, has no cap. In IFC a rail with caps is written as face sets.

A rail that turns straight back on itself, round a well as narrow as nothing, ends square there
(`path::MITRE`): a mitre would run off the building. Two flights across each other, one less than the headroom over the other, are
warned of (`stairs::crowded`; `flights_overlap` and `warnings` in the stair's facts, "Flights overlap by" in the desktop in
place of "Inside the rules"). Past a stair's flights, landings and winders the stair is no host; over a
floor, a roof or a toposolid it is their top as the 3D view has it (`view3d::top_solids`: slopes, shape points and survey
points). Posts and balusters on the host stand on the tread, landing or surface under them (`railings::Ground`), or one
moved past a stair's side on the tread the railing's line is over there; lifted by a `bottom_offset`, they stand that far
over the railing's line, as a rail that high does, so a bottom rail and the balusters on it meet at every tread. A post
stands at the railing's start and end (unless `skip_ends`), at corners of 30 degrees or more (less is a curve drawn in
pieces), where each landing starts, turns and ends (unless `skip_landings`; one only on a landing too short for both, at
its corner), on each flight's first and last step with `flight_ends`, and with `steps` on every so many steps, the count
starting again after each post; between, off the steps it lines up with, at most `spacing` apart. A panel's bottom follows
the nosing line, not the rail's (which runs higher where it joins two heights). A type has one usual kind of
post, and others with places of their own (`PostPart.stands`: `start`, `end`, `landings`, `corners`; `railings/posts.rs`), a
bigger newel at a stair's foot say: each place is one kind's, the usual one stands wherever no other does and alone has a
spacing, and of two that would run into each other the one at the railing's start or end stays,
else the one listed first. A post taken out or moved by hand stays so when another kind takes its place (`railings::hand::carried`);
its height, material and values wait for its own kind. Balusters are
spread evenly in each bay, or their spacing apart from its start, centre or end (`justify`), moved by `shift`, or one only
(`single`), or `per_tread` to a tread. Edit Railing asks which as one choice, Space by (Distance, Number per tread, One in each bay;
`SpaceBy`), and shows only the rows of the one picked. Edit Railing draws the type being made across its top, from the
engine itself (`railings/sample.rs`: the type's parts on a sample stair of two flights and a landing, in a scratch model with
the project's families and materials): the railing on a level floor, on the stair and its landing at the same scale, and
its section at a larger one of its own. The drawings are kept and made again only when the type being made or the project
changes (`railingtype/drawn.rs`), so each change shows at once and a redraw builds nothing; a click on a part in any of them picks
it, as its row in the list does. The section is labelled Section · Full, the whole height; its menu's Detail leaves the
longest plain stretch out at a break line so the rails show larger, offered only where a third of the height or more has
nothing in it, and the choice is the desktop's, kept from one railing to the next (`railing_section_detail`). Under the
drawings the parts are listed by kind, each kind with its Add button, and the picked part's settings stand in two columns:
the common ones, and the rest folded under headings that say their value. The drawings shrink before the window outgrows the
screen. A usual post's start and end families are shown as posts of their own, standing at the start and the end. A railing's `flip` mirrors every offset. In plan each part is drawn as it covers the floor, those under the cut
plane in the type's visible line style; over it only the rails, in its hidden one, and each rail filled white over what
is under it, as its `plan` says on the level below, its own
and the level above (the stair's ways). Each rail is solved, then swept (`railings/path.rs`): the solver keeps the points where the line
turns or changes slope (within 0.5 mm), lowers each sloped stretch so the section's top stays at its height, and rounds
each bend by an arc tangent to both stretches, `corner` in plan and `bend` in slope (0: sharp); the sweeper makes each
stretch a straight prism of the section, level across (unturned up an upright stretch), cut on the plane halving each bend
(`path::stretches`), so a bend that turns in plan and in slope at once is a clean mitre, each side closed on it. A new project has three railing types (`model::starter_railings`): Railing - 1000mm, the plain one a railing takes
when none is named; Stick Railing - 1000mm, a top rail, a rail 150 up with balusters standing on it and a post every third
tread; and Panel Railing - 1000mm, glass between the same posts; both of RAL 7035 Light grey, a material of their own. A railing type stacks its parts (`railings.rs`, the desktop's Edit Railing):
named rails, each a rectangle, a circle or a profile family's type (`profile`: {family, type}, Revit's rail Profile), its top
`height` over the line and `offset` to its left; posts on the host at the
ends, the corners and at most `spacing` apart; balusters between the posts, from the host or a rail's top up to a rail's
underside or the railing's top; and a panel in each bay. A post or a baluster may be shaped by a family of category
`baluster` ("Balusters and Newels", `PostPart.family`: {family, type}, `railings/uprights.rs`): it stands on the family's
origin, its x along the railing, and the railing sets the family's `Height` parameter to the height each one has there, so
the family's formulas say what stretches (a square end) and what keeps its size (a turning). Its width and depth are what
the family builds. The posts at a railing's start and end may be of other families (`start_family`, `end_family`): the
newels at the foot and the head of a stair. On a slope it stands where the line is lowest under it and goes up to where it is highest over it, so
neither end leaves a gap; what is over is inside the rail. Each height is built once and kept (`Derived::shape`), up to
`MAX_HEIGHTS` in one railing. What doesn't fit is said (`railings::fit`, `warnings` in the replies of `railing` and of the
element): a height the family can't be built at (that one is drawn plain), a family without a `Height` that ends over or
under, or a top that may come out through a sloped rail (a true cut there is still to do). IFC has each as a face set of its
own shape. Balusters may instead stand so many on each tread (`PostPart.per_tread`, `railings::on_treads`): spread evenly along
the flight, the first one's face over the riser's, each tread the same; on landings and off the stair they keep their
spacing. Between the last on a tread and a post no farther off than they are apart (and a baluster's own width, where the post takes the
next one's place), none is added; farther off, the gap is filled as on the treads. A railing's line down a stair's side is
50 mm in from its edge, so balusters meant to stand over an open stringer take
an `offset` outward: 31 mm centres them on one 38 mm thick. The newel at a stair's foot stands on the floor, its back to the first riser and the rails run on to
it, or on the first tread: the railing's `newel_seat` (`railings/seat.rs`). Those at landings stand on them, or run down below them
by the railing's `landing_drop`. Balusters of a family on one tread are of different heights: they `grow` at the `bottom`, built as
high as the shortest with the foot of each run down the rest, so their turnings step up with the rail, or at the `top` as the family's
`Height` has it, their turnings level with each other. Over a closed stringer the line of a railing with `over_stringer` (each
new one; one of an older file stays where it was) runs along the middle of the board (`stairs::railing_inset`). A rail runs on, level, `extend_start` and `extend_end` past the
railing's ends (`path::extended`). A profiled rail (`railings::profiled`, `profile_section`) is its profile's outlines swept:
the profile's x across, to the left of the railing's line, its y up, and its origin at the rail's `height` on the rail's line
(plus its `offset`), as Revit sweeps a rail's profile (its stock profiles hang from their origin, so their top is the
height). The railing type's `height` is the top of its highest rail as placed. The outlines' box is the rail's width and depth, so balusters and panels that
go up to it meet its underside, and the plan and IFC draw it (IFC as boxes along it, as every rail is for now). A flipped
railing mirrors the profile. Holes in a profile are left out (a rail is closed). The sweep closes the ends of a section that
isn't convex by ears (`geom::triangulate`), a convex one's by a fan. The profile must be the project's, a profile family,
and of that type, or the type is refused; renaming the family or its type follows into the rail, and Purge keeps it. Its `height` is worked out, the top of its highest rail; a type
without parts is the older one rail and balusters (`railings::stack`). A rail says what it is for (`RailPart::role`: guard, handrail, both or neither; IFC has a guard as GUARDRAIL), so a commercial
railing is two systems in one: a guard with its posts and infill, and a handrail `beside` them at its own height. A handrail
standing off the guard, or along a wall, is carried by brackets (`RailPart::bracket`, `railings/brackets.rs`): an arm under it,
turned up into it, at each post or `spacing` apart, with a plate on a wall `reach` away. A railing a wall
carries stands as far in from the stair's edge whatever stringer is under it (`stairs::railing_inset`). They are parts of the rail they carry
(`Part::bracket`), so a rail left out takes its brackets along. A handrail runs on past its stair (`RailPart::run_on`,
`railings/ends.rs`): level past the top riser, so many treads at the slope past the bottom one, then into its wall, back into
the guard's last post, or down to the floor. One along a line of its own ends where it was drawn. `run_on: "code"` in the `type` command, and "Set to Building Code" in Edit
Railing, fill it from the building code's `handrails` section (`codes/handrails.rs`); the type keeps the numbers, so a project
changes them and drawing a railing never reads the code. `railing` with `wall_type` gives each side of a stair the type it is
due in one step: `wall_type` where a wall runs along the side, `type` where it is open (`railings/sides.rs`); a type with a
handrail is flipped on the right side, so the handrail is over the steps on both. `middle_type` puts a handrail up the middle of
each flight (`Railing::middle`) where the code's `reach` leaves some of the width out of reach. A railing up a multistorey
stair is one element from the foot to the top on the side of the stair's well: `stairs::along_side` takes it round the well at each
floor (`floor_turn`), the floor there a landing to it (`with_floors`). On the side people cross at the floors there is one for each
storey (`Railing::storey`, `sides::by_storey`); a stair that grows a storey gets one there (`sides::risen`), and one whose storey is
gone waits, drawn nowhere. `Railing::close_top` takes the well's railing on round the opening at the top floor, its handrail ending
with the stair (`stairs::closing`). `ramp` and `stair` take `railings: {type, wall_type, …}` and make them in the same step. On a ramp a
handrail runs on level at both ends, and a curb along the open edge is a rail as high as it is deep, standing on the ramp. A panel is a
sheet or welded wires (`PanelPart::mesh`, `railings/mesh.rs`): plumb ones counted from where the bay begins, the others along the
panel's bottom; 3D and IFC have each wire, a plan the sheet they stand in (`Piece::Mesh`). The types for public buildings
(`railings/starters.rs`: guards of pickets, glass, mesh and perforated panels, a pipe railing, handrails for a wall, the middle of a wide stair and a ramp)
are offered by the starter library and not put in new projects. A plan shows what the railing has in the storeys its level sees (`railings::between`). Each part of a railing is the `index`th of its type's
part along it (`PartAt`: a rail's pieces, a post's or a baluster's places, a panel's bays), and the railing may change one
apart from its type (`Railing::parts`, `railing_part`; in the desktop, Tab over the selected railing picks one, Delete
leaves it out): left out of the pattern, a post's or a baluster's height, a rail run on further, its own material, its own
values of parameters (`railings::edited`). A change is kept with its place, not its number (`RailingPartEdit::place`,
`railings/hand.rs`): the tread or landing it is on, or the railing's line, and how far along that. The part nearest there has
it, so it stays when the type's spacing changes; where no part is near, the change is kept and waits. A post may be moved along
(`moved`), taken out or added (`added`, `railing_part`'s `add`; in the desktop, Add Post Here in the right-click menu) one at a
time: `build` puts these in before it lays out bays, balusters and rails, so they are spaced again between the posts there are.
A landing may
be joined apart from the type too (`Railing::junctions`, `railing_junction`, `railings/junction.rs`; Landings in Properties):
another `transition`, another `fitting`. The railing's line is its type's but from half way along the flight before that landing
to half way along the one after, where it is the line the type would make joined that way (`junction::spliced`). A host taken
off a railing takes what was changed by hand on it along (`Railing::drop_hosts`). On a railing with a
line of its own, a change stays where it stood when the line is redrawn or turned round (`railings::redrawn`). No two posts stand in
one place and none past the railing's ends (`railings::check_posts`). A change whose part is gone waits, listed as `waiting`, until
its part is back or `forget_waiting` lets it go. A file from before 50 has each change given the place of the part its number named (`railings::place_edits`). Each kind is a category of its own, a subcategory of Railings in
Visibility/Graphics and Object Styles (`railingrail`, `railingpost`, `railingbaluster`, `railingpanel`; their solids tagged
by `graphics::railing_tag`), and project parameters may be for them: an instance's value on the railing's part, a type's on
its type's part. IFC has the railing as an `IfcRailing` made of its parts (`railings::ifc_class`): a rail an `IfcRailing`
HANDRAIL, a post an `IfcMember` POST, a baluster an `IfcMember` BALUSTER, a panel an `IfcPlate` INFILLPANEL; an import
takes the parts with the railing. A ramp may instead be drawn along a line (`path`, `RampSeg`:
each stretch a flight at its own `slope` or a flat `landing`, straight or an `arc`), climbing as high as its flights rise;
two flights meeting at a corner are mitred, and where a flight meets a landing the flight ends square at the inside corner
and the landing takes the corner (`ramps::along`). Or it is sketched (`sketch`): its two sides, and run lines (style
`ramp run`, `model::RAMP_RUN`) across them: its start and its end (those across the sides' ends, the first drawn its start)
and two round each landing, its flights sharing its height as they are long (`ramps::sketched`). `flipped` makes any ramp
climb the other way. `ramps::pieces` is every ramp's flights and landings with their sides and heights, which the plan, the 3D
view (a strip of planes between the sides) and a railing on a drawn or sketched ramp (`ramps::side`) follow; `ramps::with_slope`
is a drawn flight given a new slope, as long as it must be to climb what it did, what comes after moving with its end. In
the window the Ramp tool draws Straight, Arc or Circular (round a centre until it reaches its top), Flight or Landing, each
flight at the Options Bar's slope when it was clicked; Sketch is the ramp's sketch mode (Boundary and Run lines); a selected
ramp's flights are picked by Tab or a click, and Properties lists them with their slopes. A drawn ramp's `line` is the line
its path runs along (its left edge, its middle or its right edge). A ramp's type (`types.ramp`, `RampType`; none for one solid
to its level, as ramps were) is `solid` to its level, or a slab of its `layers` (`thickness` in all) under its slope, each layer
as thick square to it, in its material's colour; in plan it shows as a stair type says (`plan` below, same and above, line
styles, fill, the walk line's head and foot, the break mark across a flight the cut plane passes, `Piece::split`). The window
types and shows a slope in percent, degrees or as a grade (1:x), the Options Bar's choice, and a selected ramp's Properties
have all three, linked (`ramps::with_all_slopes`). A stair's `start` is on its location line
(`line`: its left edge, its middle or its right edge, and `offset` from it; `Stair::foot` is the middle of its first riser), so
the line stays when the width changes. A turn is straight on, back beside the run, or any angle from 5 to 135 degrees (the runs then share the turn's inside
corner). A landing has a `length` of its own (0: as deep as the stair is wide), and a turn may
wind instead (`winders` treads fanned round the turn's inside corner, `stairs::wind`; they are `Layout::pads` too, the last
`Layout::winders` of a turn's). With `balance`, the winders run that many treads into the flight on each side and all of the
turn's steps are equal along the walk line and the inside string (`stairs::balanced`), so none comes to a point. A `multistorey` stair with a top level several levels up is the stair of its first storey (`Model::flight`, `stairs::first`)
standing again on each level on the way (`Model::storeys`, `stairs::storeys`; `stairs::stair` is all of them), each storey with
its own count of risers. A stair's `extend_below` (Extend Below Base in Properties) takes what carries it, its slab, stringers, carriage,
post or, with no type, its solid, that far below each floor it stands on, to the slab under a finish: by the first step at least,
which goes down whole where the underside is already higher; its steps and risers stay. A stair's type (`Model::types.stair`, `StairType`; none for a stair solid to its level) is what it is built of: `stairs::parts`
gives its solids, a slab of the type's `waist` under the steps or treads, risers and stringers standing free. A stair with a `sketch` is drawn by hand: a line for each riser and no runs (`stairs::sketched`), each tread the ground to the
next riser or its own outline; `stair_sketch` (`stairs::as_sketch`) makes one of a stair made by runs and turns. A stair with a `spiral` (`radius` to its middle line, signed for the side its centre is on, and `sweep`) has no runs: its
treads are pieces of a ring (`stairs::spiral`), all of them `Layout::pads`. A stair type's `construction` (`Construction`: monolithic, stringers, a centre
stringer or treads fixed in a wall; none, read from its sizes by `StairType::built`) says what carries its treads, and
`landing_stringers` runs a stringed stair's stringers round its landings' free edges; `stairs::parts_tagged` names each solid's
part, and `stairs::solids` the same as they are built (`stairs::Shape`: a prism, or a mesh for what no prism is), which the 3D
view and IFC read. Each side of a stringed stair is its own (`left_stringer`, `right_stringer`, `StringerSide`): closed, the
treads between the boards; open, cut under the treads, the risers mitred to it; or none, the treads running to the edge. A
stair's `swap_stringers` has them the other way round, so one type does for both hands, and mirroring or flipping a stair
sets it, so the side that was open stays open. Past an open side a tread stands out `nosing_return`, its nosing (in its
`finish_profile`) carried round that end and run back as far past the riser over it, with the `nosing_cove` under it
(`stairs/treads.rs`). Winders and curved flights have the open side but no returns yet: their treads end flush. Between closed
stringers a type's `pan` makes its treads and landings pans of steel sheet that thick, filled level (`fill_material`), with
`tread_thickness` the pan and its fill together and the riser a plate leaning out by the `nosing`; `stringer_web` and
`stringer_flange` make its stringers channels, toes out, their depth square to the slope (`stairs/pan.rs`, kept with the shaped treads;
the fill has a role of its own, `Role::Fill`, so 3D, sections and IFC give it its material). In Type Properties a steel pan stair is a Construction
of its own, Steel Pan on Stringers (`stairtype.rs`): it shows the pan's, the plate's and the channels' rows and the Fill Material,
leaves out the rows a pan has nothing for, and OK sends `construction` stringers with the sides closed and those sizes at 0; another
Construction sends `pan` 0. A type's `strip_width` puts a contrast strip on every tread's and landing's front edge, `strip_setback` back from it, or with
`strip_ends` on each flight's first and last step only (`stairs/strip.rs`): a thin solid (`Role::Strip`) of its `strip_material`,
stopped between closed stringers, which plans draw as its two lines and IFC gives as a covering.
The dialog's Contrast Strip group holds the strip's width and, once it has one, its setback, material and the first-and-last-
step tick box. Number Stairs is in the Circulation panel's list and the Tools palette (`BimApp::number_stairs`); Dimension
Stair is on Modify | Stairs and in a selected stair's right-click menu, in a plan, a section or an elevation
(`BimApp::dimension_stair`); and a dimension's Properties have Show Steps where `stairs::measure::countable` says it has
steps to count.
`stairs::landing_stringers` leaves out the
stretch of a landing's edge a flight meets, and mitres corners. A landing over
an open side has its stringer under it, and the nosing and the cove go on round its edge there in one piece with the front the
flight climbs onto, as far as the next flight (`stairs/trim.rs`, `fronts`; the cove where `landing_stringers` gives it a board
to stand against). The nosing and the cove may each be drawn by a profile family (`nosing_profile`, `cove_profile`), carried along the
same lines with their corners mitred (`trim::along`): both origins are on the riser's finished face, the nosing's at the tread's
top and the cove's at its underside, and both are drawn to the right. A drawn nosing is everything past that face, a solid of its
own, and its family's `Thickness` parameter, where it has one, is set to the tread's (or its cover's), so one profile does for
every type. How far they reach sets the sizes the rules, the plans and the railings read (`trim::sized`, after any command that
changed a family or a type). `nosing_material` and `cove_material` are theirs, the tread's and the riser's with none
(`Solid::material`); a nosing with a material is a piece of its own with no profile drawn too. In IFC
each that has its own material is an `IfcCovering .MOLDING.` of the stair's, with that material. A section draws the structure, the finishes, the nosings and the
coves apart, each in its material's cut pattern with a thin line round it (`render::stair_pieces`), but in coarse detail. A solid's part (`graphics::StairPart`: runs, risers, landings, supports, finishes, headroom), which a view's stair subcategories hide and
override (Visibility/Graphics, `graphics::STAIR_SUBS`; Headroom, `stairs::clearance`, off until shown). A finish's front edge
takes the type's `finish_profile` (`stairs::profiled`); its plan symbol, its `arrow`, `walk_start`, `cut_mark` and
`walk_rounded`; a plan view may show every stair its own way (`stair_display`, `Graphics::stairs`): in the desktop, one Stair
Display row of a plan's Properties opens a dialog of By Type and the three levels' ways (`stairdisplay.rs`). A view template
holds it too (`template {stairs}`, taken `from` a plan) and controls it as a setting of its own (`controls`' `stairs`,
`Group::Stairs`, plans only, apart from its categories): a plan following it shows its stairs as it says and greys its row,
and View Templates has the template's own Stair Display row. A stair's plan edges are
references a dimension measures to (`Face::Edge`, `stairs::reference_edges`). Its flights' feet, heads and clear sides and the
place its headroom is least are references by name (`Face::Stair`, `stairs/measure.rs`), which hold as risers come and go and
which a section or an elevation measures too. A dimension with `steps` reads what lies between two of them, `12 risers at
6 7/8" = 6' 10 1/2"`, or treads in plan, and only the length where the steps aren't of one size; a size that doesn't
make the total as shown has one more decimal, or `±` in fractions of an inch; a count too long for its flight
breaks onto two lines, then three, level beside a height, then leaves its length out (`render/dimensions.rs`, `numbers`). `stair_dimensions` places them
all in a plan, a section or an elevation, and never one the view has. IFC writes a stair's flights, landings, stringers
(`IfcMember .STRINGER.`) and finishes as its type builds them, with `Pset_StairCommon`, `Pset_StairFlightCommon`, the flights'
lengths and `BIMCraft_Stair` (the stair and its type as JSON), which an import makes a stair again. `stair_numbers` numbers the stairs, `Stair 1`,
`Stair 2`, from the lowest up and in reading order; the number is the stair's Mark, so tags read it, and once stairs have
numbers a new one gets the next, and so does a copy (`numbers::copied`, after every command) and each instance's of a group, the
Mark varying by group instance (`stairs/numbers.rs`). `stair_storeys` makes a
multistorey stair a stair for each storey; `stair_sketch {back}` makes a converted stair the stair it was (`Stair::unsketched`).
A project's **building code** is the rules its stairs are held to (the codes, their sources, a project's own, XML, and the
rule that every check is fast and spatial: [building codes](building-codes.md)): a new stair starts with its riser, going and
landing length, `landings: "auto"` places the landings due, and `stair_check` (and `code_check`, `code_findings` on a stair)
lists what a stair is outside of, with the number and the fix.
`flip` on a stair makes it climb the other way over the same ground (`stairs::flipped`). A stair's grips, where they are and
what a drag of one makes of the stair, are `stairs::grips` and `stairs::dragged`; the desktop's `stairgrips.rs` draws them on
the plan and runs `modify` on release.
`stairs::headroom` finds the floors standing over a stair's steps with less than the code's headroom, which `stair_check` reports
and `stair_opening` cuts open with a shaft through each (`stairs::united` is the outline round the steps). `stair_solve` (`codes::solve`) proposes the stairs nearest one that fit the rules, least change first, and makes one with `apply`.
Nothing is ever refused for breaking a rule: winders under a
code without them are built and reported. The desktop's is Manage > Building Codes (`ui-egui/src/codes.rs`), apart from
Technical Standards, which is about drafting. Where stairs are going, and why: [an advanced stair
tool](../stair-tool-plan.md). `modify` merges into fields that are objects (JSON Merge Patch), so `{"view_range": {"cut": 1500}}` keeps the rest; an element's own field can't be
called `category`, the tag every element carries.

Sketches (`sketch.rs`) are how an outline is drawn, the one solver everything with an outline and holes uses: floors,
ceilings, roofs by footprint, shafts and filled regions now, topography next. A sketch is `SketchLine`s, straight or
arcs (a point `through`), in any order, either way round; `sketch::solve` cuts arcs into chords no more than 5° round,
welds ends within `sketch::JOIN` (0.001 mm, the shortest line there is), and closes a corner a hand left open: two ends of
different lines within `sketch::CLOSE` (1 mm) of each other, with no other end that near either, meet where their lines
would, run on (half way between, where they run the same way or would meet further off); three or more ends that near
are left as they are, which to join to which not guessed. The lines keep what was drawn; only the loop closes. Then it
names every problem at once with the lines it's about, what to fix first first
(`Problem::rank`: a line too short or out of range; two lines crossing, or one ending part way along another; two along
each other; three or more at a point; an end no other meets; a loop with no area), and otherwise walks the loops and nests
them by how many others each is inside: even, an outline (counter-clockwise), odd, a hole (clockwise) of the innermost loop
round it, so an island in a hole is an outline again. `solve_one` wants one outline (a floor's, a roof's). The element
keeps the sketch it was drawn or last edited by (`sketch` on floors, ceilings, roofs and shafts; empty when it was made
over the walls or read from a file): each line is a part with an id and a GUID of its own (`HasPart`, listed in
`parts_now` by the element's GUID), going with the element when it moves and new on a copy; part ids are not given
again once a line is gone, for as long as the project is open (the library remembers the lowest it has held; a file holds the
ids in use, so one a line had before it was deleted and the file saved may be given again after the file is reopened). Commands take `sketch` (lines `[[x,y],[x,y]]`, arcs `[[x,y],[x,y],[x,y]]`, or
`{start, end, through?, id?}`) in place of `boundary` and its holes; `edit_boundary` without one gives the lines to edit
(the kept sketch while it still draws the outline, `sketch::draws`, else the outline's edges as new lines) and with one
redraws it, a line sent back with its `id` keeping it (keeping a roof's gables on edges that stay); the `sketch` command
solves without making anything. Messages name a line by its id, or its place in the list while it has none. A boundary
given as points is cleaned (a repeated point dropped, and one within a millimetre of the last), and every outline a command
makes or changes, whichever command (`floor`, `modify`, `edit_boundary`, `move`…), is judged as the sketch of its edges
(`Model::check_edits`, asked by the engine after each command but Insert from File): a floor's, ceiling's or roof's boundary,
an opening or a courtyard, a shaft's boundary, that crosses itself or lies along itself, has an edge ending part way along
another, or a spike or keyhole slit, is refused, saying which edges and where, and what to do: redraw it with `edit_boundary`; give
`boundary` or `sketch` (with the walls that touch at a corner named only when it was taken from walls), or simple `openings` or
`courtyards` for one of those rings, for one a command was making;
redraw the mass whose outline it is, for one made by face or by `mass_floors` (a mass itself may still have a bow tie outline,
a spike or a corner touching an edge, so the message says the outline isn't simple, not that it crosses itself);
and, for a roof's opening, which `edit_boundary` does not edit, give `modify` a simple `openings`, and from `dormer` change the
dormer's width, height or position. That is a change from the base, which let
`modify` and the commands that weren't given points set such an outline. `Model::check` doesn't judge the whole project by
it: a file, an IFC import or a Revit import with a keyhole outline still opens, and what leaves its outline alone (`modify`
of its offset, `delete`, `edit_boundary` with a sketch that is simple) still works, and so does what moves, copies, turns or mirrors
it, which makes it no worse (a copy is judged against the elements the command was given, so a new floor drawn with a bow tie
the file also holds is refused); what changes its shape is asked to redraw it first. One line that crosses itself (a closed polyline round a bow tie, a spline with a loop) is found as two lines
crossing are, and a sketch is refused at once past 200,000 straight pieces (a circle is up to 8,193 of them), or when its
pieces lie so close together that telling which cross would take six million steps.

The desktop's sketch mode (`crates/ui-egui/src/sketch.rs`) holds the lines until Finish Edit Mode, which solves them
first and says what's wrong for whoever drew it (`sketch::friendly`: what to fix, kind by kind, where, in the project's
units, and the lines by id) with those lines in the error colour; solved, it runs the command. Draw has every shape of
the Draw panel (`draw.rs`; lines, rectangles, polygons, circles, the arcs, Fillet Arc on two sketch lines, splines, ellipses,
polylines, Pick Lines: see [views and graphics](views-and-graphics.md)) and Pick Walls (a line along each wall's location
line, an arc along an arc wall, or on the face the pointer is on and its core or finish, out by the Options Bar's
Offset); a sketch line is any curve, so a circle or an ellipse is a loop of its own. Walls' Outline asks on the Options
Bar where its outline runs and which walls it follows, and puts it in the sketch on DRAW. Modify picks
sketch lines (a click, a window box from the left, a crossing box from the right), a picked line's handles (its corners, a
spline's points, a circle's centre) are grips that take every one joined there with them, and Delete removes them; Ctrl+Z takes back a line; the plan's snaps take the
sketch's own ends, middles, crossings and curves as well as visible view-specific detail (`snap::in_sketch`). Floor, Ceiling, Roof and Shaft each start a new one (Boundary
Line, Sketch Ceiling); Edit Boundary redraws one selected. The Mode panel (Finish, Cancel; Edit Boundary) stands at the
ribbon's right end.

What the line tools hold to, and don't (`curves.rs`, `draw.rs`, `sketch.rs`). A curve is drawn as chords none further than `FLAT`
(0.25 mm) from it: a polyline's arcs, a circle, a spline and a fitted spline (a span of a spline is cut by the greatest
second derivative on it, so a ten metre arch is hundreds of chords), up to `MAX_DRAWN` extra points in all; a polyline whose
arcs would take more is refused, and a circle past about 3.4 km of radius (`MAX_DRAWN` chords stray `FLAT` from it there) is drawn coarser than `FLAT` rather than in more, 0.37 mm off at 5 km and 2 mm off at 27 km.
An arc, a circle or an ellipse reaches no further than `MAX_COORD` from the origin, as a wall's arc must; a spline lies inside
its control points, and a fitted spline is held to its points only, a cubic through them straying a little past. A curve's
start and end are the points it was given. Offset moves a polyline's lines along themselves and its arcs about their own
centres and makes each corner where the moved sides cross; it gives nothing where a side would vanish or turn round, or a
corner is so sharp its mitre would be 50 offsets long, and it does not trim a fold it makes in a concave shape (Revit's
does); an ellipse or a spline offsets to a fitted spline within 0.05 mm. Fillet on walls keeps their doors and windows
where they stand and refuses to cut one off, but does not stretch a third wall that ended on the corner. A detail line with
no style gets Thin Lines by the project's name, else the English one, else the thin black solid style. Of the line tools,
Revit has default shortcuts for Trim/Extend to Corner (TR), Offset (OF), Fillet (FL), Split (SL) and Detail Line (DL), which
`corner`, `offset`, `fillet`, `split` and `detail_line` have; it has none for Trim/Extend to a boundary, vertices, Convert
Spline, Edit Boundary, line patterns and styles or fill patterns, which have none here. Explode Polyline is EX, ours (PX is
the desktop's Plumbing Fixture).

## Dormer cuts

`dormer_cut {roof, dormer, walls, edges?}` opens a main roof under a dormer modeled with ordinary walls and an ordinary roof
(`dormer_cut.rs`). The hole is the part of `roof` that lies where the dormer roof's underside is over the main roof's top, so up the
slope it ends along the lines the two roofs meet in, clipped by a face of each wall in `walls`: `{wall, face, core?, offset?}`,
`face` `inside` or `outside` the dormer (or `exterior-finish` and the rest, as stored), `offset` mm past that face. The faces run on
until they meet. `edges` names edges of the main roof the hole runs out through, notching the eave (a wall dormer), or `{edge,
offset}` to stop short of one; a fascia and a gutter on such an edge
stop each side of the notch (`past_notches`), the gutter closed by its end caps, and a downspout hung there goes to the nearer end. It goes plumb through the roof. A hole with a
side nothing bounds is refused, naming the side, and so are a wall no side of the hole lies along, the two roofs the wrong way
round (`roof` wholly under `dormer`) and a second cut of the same roofs at the same walls. The dormer's roof is joined to the main roof if it isn't yet (`join: false` leaves it).
The built-in `dormer` command is a different thing: it makes its own walls and roof and a fixed opening.

The cut is an element (category `dormercut`, id and GUID) holding both roofs, its walls and edges by GUID, and the outline it last
made; the roof it opens keeps the outlines of all its cuts, joined where they touch, in `Roof::dormer_cuts`. Whatever reads a roof's
openings (its faces, solids, framing, quantities, IFC, the 3D mesh) goes through `Roof::holes()`. `dormer_cut::keep` works a cut out
again after a command that touched one of its roofs, its walls or a level, and never otherwise: turning a view or an edit elsewhere
solves nothing (`SOLVED` counts them in a test). An edit that leaves a cut nothing to cut, or a side of its hole open that was
closed (the front wall dragged back past the hole's peak), is refused, naming the cut and what stops it. A wall flipped keeps the hole on the side of the dormer it was
picked on: `keep` turns its stored face over where the wall's side toward the dormer changed (`inner_faces`). The dormer's roof is parted
along the main roof's slopes only, never along the hole, so a plan draws it as without the cut. Deleting either roof or the last of its walls deletes the cut; deleting one of several walls keeps the rest. Copying or mirroring
the dormer's roof and walls together copies its cut, tied to the copies.

In the window, Dormer Cut (`crates/ui-egui/src/dormercut.rs`) is under Dormer: the button's name opens its drop-down. What a click
would take, in a plan or the 3D view, and what the picks make is `dormer_cut/pick.rs`: the two roofs (either order), then every side: walls on the side clicked, the
sloped lines the roofs meet in, the eave. Such a line is the dormer roof's underside on the main roof's top, hidden inside the
dormer's roof, so a click on the valley that shows, a roof's thickness out, takes it too (`Picking::valleys`). Space turns the next
wall alone to its other side. Nothing is picked for the user. The engine always ends the hole where the roofs meet; the
window asks for those lines to be clicked too, as it does for the walls. Finish and Cancel are the ribbon's Mode panel, or the Options Bar's
first two where the ribbon doesn't show them, as a sketch's (`mode_panel`, `mode_chips`). A cut is selected in 3D by its outline, or from its
roofs' and walls' contextual tab.

What it doesn't do: a wall dormer moved up the roof keeps its notch out to the eave, in front of a front wall that isn't one of its
picks; deleting a cheek opens that side without a word; a slanted wall bounds the hole by its face at its base; a cut can't be put in a group; a plan draws no
hole inside a roof, as it draws no roof opening. A notch it does draw: the eave is broken there, with the notch's sides out to where the
dormer's roof is over them (`broken_edge`, `notch_sides`).

## Framing members

A wall, floor or roof whose framing is worked out by `frame` holds no member of its own (`framing.rs`); a plugin that needs
them as model elements calls `framing_members`, which makes `Element::FramingMember`s (category `structuralframing`) with a
`role`, a `key`, a section, a material and a host. A `FramingSystem` (category `framingsystem`) lays beams of a beam type, or owns them and remembers the
rule they were generated by. The members follow their host in the model and in IFC, and the computed `framing` of the wall
stays what it is until the plugin takes it off with `unframe`; see [structure and MEP](structure-and-mep.md#framing-members)
for their fields, checks, views and the `delete` cascade.

A level says whether it is a floor of the building (`Level.building_story`, true unless told otherwise; `level {building_story:
false}` for a top of plate or a window head). What a door or a window stands on is worked out, never stored: the highest
building story at or below it (`Model::opening_stands_on`, a window by its sill, a door by half its height), never one below its
wall's own. An element holds a level (`Opening.level`) only where one was given that its height doesn't come to; `level: null`
goes back to the one it stands on. A level that isn't a story still takes elements put on it by name.
