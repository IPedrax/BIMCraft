# Parts of building elements

Read when touching `crates/core/src/parts.rs`, `parts/*.rs`, or the `create_parts`, `part` and `parts` commands. Tests:
`parts_tests.rs` (the element, what goes with what, the file, its values by name) and `parts_quantity_tests.rs` (solids,
quantities, the commands).

A wall, a floor, a roof, a ceiling or a component can be taken apart into parts: elements of their own, one for each layer of
its type, or one for all of it where its type has no layers. Each says what it is made of. It is for the recording of historic
buildings, where a wall is its plasters and its masonry, each described and measured on its own. The host stays the element it
was: its type, joins, openings and drawings don't change, and no view draws a part.

## What a part holds

`Element::Part(BuildingPart)`, category `part`, saved in `elements` with an id and a GUID: its `host` by GUID, its `source`
(`Source::Layer` with the layer's GUID, or `Source::Whole`), a `material` where it isn't its layer's, `excluded`, and its
project parameters (`params`; `part` is one of `PARAMETER_CATEGORIES`). Never a shape: everything else is worked out from the
host as it stands, each time it is asked for (`parts/state.rs`), so nothing stored goes stale when the host moves, is
stretched, takes a door or has its type's layers changed.

What a survey says of a part (its period, its state, the work to do) goes in project parameters of parts.

`Model::check` asks (`parts::check`): a host that may have parts (`parts::refusal`: no hardscape, no wall in a curtain panel,
no shared nested instance, no member of a group, whose type places its members again without their parts), a layer named by a
real GUID, a material of the library, no two parts of the same thing, and at most `MAX_PARTS` parts of one element. A group in Edit Group can't be finished while a member has parts: it stays in Edit Group until its parts
are deleted or it is taken out of the group.

## Its solid and what it measures

`Model::part_pieces` gives closed pieces side by side in model coordinates, each triangle facing out, cut as the 3D view splits
an element into its layers (`view3d::layered_with_at`, which the tests hold it to):

- **A wall's layer** lies between the layer's two faces, with the ends the wall's joins give it, its base and top where what it
  is attached to puts them, its doors and windows out of it. A leaning wall, or one joined to a leaning wall, is cut from its
  lofted pieces (`walls::slant`).
- **A floor's, a roof's or a ceiling's layer** is its share from the top down, less the openings and the shafts through it.
  Over a variable layer, the layers above follow a shaped top and those below its level underside. At a two-cut eave,
  roof layers stop at the eave cut. A sloped ceiling's layers follow its underside up to the actual top of each piece,
  including where two slopes meet at different pitches.
- **A component's part** is its family's forms.
- What cuts the host's own solid cuts the part: a door's or a window's family's voids, those of a component on a face, a wall's
  reveals, Cut Geometry and Join Geometry, and not a shaft the floor leaves uncut (`Floor::shaft_exclusions`). Where they can't be cut (too many faces), an opening is its rectangle and a slab stays uncut, as
  in the host's own solid.

`Model::part_quantities` measures that solid. **Net volume** is what it holds. **Net area** is that of its main face, the one
it shows: a wall's layer inside its structure on the wall's interior face, any other on its exterior face; a ceiling's layer
under its structure on its underside; anything else on its top; a floor's, a roof's and a sloped ceiling's along its slope. With no structure layer, the thickest stands
for it. A wall's face is looked for where the layer's own face lies: under a ridge, or over a floor's edge, a wall is pieces
side by side across its thickness, and where they meet is no face. The face is marked before anything is cut (`solid::Piece`),
so what an opening or a niche takes is off it and the back of the niche isn't counted. A component's part has no area.
**Mass** is the material's density by the net volume, or a sheet's mass per m² by the net area, as a takeoff weighs a layer;
none where the material doesn't say, or for all of an element of several layers with no material of its own.

A part measures its own solid, so its numbers can differ from the host's `Area` and `Volume`, which are of the whole wall and
don't take off Join Geometry, a wall's reveals or the void of a family that cuts its opening itself.

## Conflicts

A part that can't be worked out any more is **in conflict**: it stays, with what was said of it, `Model::check` passes, and
`Model::part_quantities` (`conflict` in a listing, `Conflict` in a schedule) says why and what to do. It has no area, volume
or mass. The cases: the host's type has no layer of that GUID (another type, or a layer taken out), the layer has no
thickness, the wall became a curtain wall, nothing is left of the solid, or it is all of an element that has parts of its
layers too, which would be counted twice (an excluded part isn't counted, so it is no such case).

Editing a type's layers keeps each layer's GUID (`library::keep_layers`): a layer is the one that does the same in the same
material, wherever it stands, and else the one at its place. So a coat added, a plaster taken off or a type turned inside out
leaves the other layers' parts theirs. A layer changed for another at its place can't be told from one that was edited: it
keeps the GUID, so the part stays with what was said of it and in no conflict; clear it with `part` where it is another
layer. A layer given with its `guid` is that one. `part {id, layer: n}` says which
layer of the present type it is, and keeps what was said of it.

A floor whose layers change by phase (`Floor::compositions`) is measured as it stands in the project's last phase, as takeoffs
are, and its parts are of the layers it has then. Those are told by their GUIDs too: layers given to `floor_composition` without
a `guid` can't have parts, and a part of a layer that isn't among them is in conflict.

## What goes with what

A part has no place of its own: it moves with its host and is refused alone. It is deleted with its host, copied, mirrored and
pasted with it, and both halves of a split wall have the parts and their values. It is on its host's level, as high over it, and in its phase
and design option unless it says its own. Insert from File brings a part's host with it, but a host picked alone comes without
its parts, as a wall without its doors. Where the project has a type of that name of its own, the host takes it, and each part
is of the layer that does the same in the same material there (`parts::settle_layers`), or in conflict where there is none. A
linked project's parts are not brought.

## Commands and schedules

`create_parts {ids}` makes the parts elements lack; `part {id | ids, …}` sets `material`, `excluded` and `layer`;
`parts {host?, ids?, conflicts?}` lists them with all of the above. `modify`, `elements` and `delete` work on parts as on
any element. `part` is a category of schedules, filters and Filter on a selection ([schedules](schedules.md)). A schedule
leaves excluded parts out unless it filters by `Excluded`, and a part's row in conflict has no numbers; a group's total adds
the numbers there are. Grouped by a project parameter that says the work to do, with `Net Area` and `Net Volume`
totalled, it is the bill of quantities of the works. A multi-category schedule and a material takeoff count the elements, not their parts.

When a part is selected, `materials_used` reports its effective material. For an inherited material it also names the
host type and layer. A material set on the part applies only to that part.

## The file

Parts came with a format step of their own (`FORMAT`): an older build refuses the file, so none can drop them on save. A file
from before holds none and needs no conversion.

## Limits

- IFC export writes the whole host.
- Parts measure their host before [material priorities](material-priorities.md) resolve overlaps between elements.
  With priority-based intersections enabled, two hosts' parts can count the same volume.
- A layer is solid through its thickness: the studs of a framed structure layer, a wall's sweeps and a roof's fascias are in no
  part. A shape an element was imported with is not used; its type's layers are.
- A component's forms that overlap are counted twice, and one that isn't closed has no true volume.
- Each listing and schedule works every part out again.
