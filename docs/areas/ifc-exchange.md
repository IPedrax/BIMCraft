# IFC exchange: grids

Native grid lines go to IFC with their names and endpoints in the project's millimetres. Two or more lines form one
`IfcGrid`, placed in and contained by the building, since the datums span storeys. Each line is one `IfcGridAxis` with a
two-dimensional `IfcPolyline` and `SameSense = true`. Lines parallel to the first, including those drawn in reverse,
form U; the rest form V. The grid's `Axis` representation also draws their curves for readers.

IFC4 requires nonempty U and V lists and exclusive membership of an axis in those lists. If all lines are parallel,
the last real axis forms V and the others form U; `PredefinedType = IRREGULAR` promises no rectangular arrangement.
A lone line cannot form a valid `IfcGrid` without another axis. It is instead an `IfcAnnotation` with its native name
and GlobalId, an `Axis` curve representation and `ObjectType = BIMCraft_GridAxis`. BIMCraft restores that annotation as
a native grid. Other IFC readers can display its curve, but will identify it as an annotation, not an `IfcGrid`.
No extra axes are invented. A project without grids writes neither grid products nor this fallback annotation.

Grid styles are not written: a grid's type, its line pattern, pen, colour and bubble text are BIMCraft's, and IFC carries
the geometry and names alone (`IfcGridAxis`). Reading a file creates native grids without a style, in the default type.

Import reads external `IfcGrid` U, V and W axes, transforms their curves through the grid's placement and respects
`SameSense`. A shared axis reference within one grid is read once; the same reference placed by different grids is
read separately. Distinct axis entities are kept even when their geometry coincides. Ordinary annotations are not
treated as native grids.

The command-level save/open regressions are `crates/core/tests/ifc_grids.rs`. CI validates the sample, the representative
axes in `ci/ifc-coverage.txt`, a lone-axis annotation and an all-parallel grid with IfcOpenShell 0.8.5 and EXPRESS rules,
then builds every represented product's shape (`ci/validate_ifc.py`). This adds no native file fields or migration.

## Ports

Every routed run's ends and every component's connector of a carrier are `IfcDistributionPort`s nested in their product, and
two that meet are joined by an `IfcRelConnectsPorts`; a fitting read back knows the runs it joins by them:
[routing](routing.md#exchange-ports).

## Family forms from their recipe

IFC4 and IFC4.3 write a component's forms from their recipe where its pieces have exact solids (`family::exact`,
`ifc/exact.rs`), and as closed face sets otherwise, as before. `ExactKernel` builds the triangles exactly as `MeshKernel`
does (bit for bit) and carries beside each piece:

- an Extrusion as an `IfcExtrudedAreaSolid` for each outline of its sketch, a Revolve as an `IfcRevolvedAreaSolid` (its axis an `IfcAxis1Placement` in
  the profile's plane, its angle in radians, its placement the sketch plane turned to its `from`);
- a Sweep as one of the two for each line and arc of its path (`family/exact/sweeps.rs`, below);
- a profile of lines, arcs and circles as an `IfcArbitraryClosedProfileDef` (an `IfcArbitraryProfileDefWithVoids` with
  holes): a loop of lines an `IfcPolyline`, one with arcs an `IfcCompositeCurve` of polylines and `IfcTrimmedCurve`s on an
  `IfcCircle`, trimmed by parameter, a clockwise arc with `SenseAgreement` false, a whole circle two halves. The arcs are
  found again from the loops the sketch solver returns: each chord is matched to the sketch line it was cut from, and the
  chords of one arc are joined back into it;
- a void through an extrusion along it (both ends at or past its caps, its loop inside the outline and clear of it and of
  the other holes by more than `TOL`) as a hole of the profile; any other cut by an exact form (a void part way or at an
  angle, a revolved void, Cut Geometry, Join) as an `IfcBooleanResult` `.DIFFERENCE.`, in the order the build cuts. A cut
  that takes nothing away from the triangles is left out.

A Sweep's solids stand side by side, touching where they meet. A line's is an extrusion square to the path, an arc's a
revolve about the arc's centre, true to the arc where the triangles follow its chords. At a corner of two lines each
extrusion runs on past the plane that halves the corner, the plane the triangles are mitred on, and is cut by it: an
`IfcBooleanClippingResult` of the extrusion and an `IfcHalfSpaceSolid` on an `IfcPlane` whose normal points at what is taken
(`AgreementFlag` false). The open ends of a path, and a joint along one tangent, are square and take no cut. The profile may
be the Sweep's own lines or a profile family's, its offset, angle and flip applied to its lines and arcs. All of a Sweep is
exact or none is; it is its triangles where

- its path is of legs (`sweep.path`, which may leave its plane), or has an ellipse or a spline;
- an arc meets its neighbour at an angle (more than a micron out at the profile's edge);
- the profile reaches an arc's centre, or leaves a line under 0.01 mm on the inside of its corners;
- it runs into itself, or two parts of it that aren't neighbours come within `TOL`;
- it would take more than 64 solids (the lines and arcs of its path times the loops of its profile);
- a cut takes one of its solids away whole, or so nearly that no point tried on its surface is left (`Exact::left`): readers
  differ on a difference that leaves nothing.

A cut goes to each of the Sweep's solids it may reach. A void Sweep cuts as its own solids, one difference after another,
corners cut and all.

A nested family's pieces carry their exact solids into their host: each instance's solids are placed by its origin and
axes in the host, as its triangles are (`Family::solids_metered`, `nested::nested_solids`), through every level of
nesting, its type's values and a family type parameter's choice included, whether the nested family is shared or not.
One instance builds both ways in one pass of the same code, so the pieces, their order and the build errors are those of
`pieces_at`. An instance whose axes aren't square (a reference line's face that leans off the plane the line is drawn on)
keeps its triangles only. An array's items of a nested family each have their solids.

The body's representation type is `SweptSolid` when nothing is cut, `Clipping` when every solid is and by planes alone
(a mitred Sweep), `CSG` when every solid is cut by either, else `SolidModel`, each difference then held by an
`IfcCsgSolid`. A piece has no exact solid when it is a Blend, a Swept Blend, a Sweep of the kinds above, Model by Code,
a mesh, an array's item of a form or an adaptive family's, is cut by one of those or by a nested family's void, or has a profile the solver's loops don't map back onto its
lines. Where some pieces have one and each other is one closed shell, the body is a `SolidModel`: the exact solids (each
difference in an `IfcCsgSolid`) beside an `IfcFacetedBrep` of one `IfcClosedShell` for each other piece, its triangles
facing out (`Step::solid_bodies`), as IFC4 takes no tessellated item in a body of solids. Where one of them isn't one
closed shell (open, in several parts, or with corners part way along another triangle's edge: each edge must be two
triangles'), the whole body is face sets. So it is where those pieces have many triangles (`worth_breps`): a B-rep takes
about five times a face set's bytes for the same triangle (some 140 for 28), so past 128 triangles in a body, four times
the rest may be no more than the triangles its exact solids stand in for. A plain box with a dense mesh or a long swept
blend on it stays face sets, of the size it was. A mirrored copy is written on a reflected place, a revolve turning the
other way round its axis, so the solid is the mirror image. A shared nested part, written as an element of its own that
its host aggregates, takes its solids the same way.

Doors and windows of a family follow the same rule, in a wall and in a curtain wall's cell, their nested parts
(hardware, frames) included: exact pieces, flipped as the opening is (a flip of the hand or the facing alone is a mirror
image), beside closed B-reps of the others where they are few, or every piece as face sets. A slanted door or window in
a slanted wall stays face sets (it leans at each height, which no placement carries); a vertical one in a slanted wall
is exact, moved across to where the wall has leant halfway up it. An industrial project door stays face sets. A family's
voids that cut the wall are the opening's body as swept solids where each is one in an upright wall; face sets where the
wall leans or any void isn't an extrusion or a revolve (a Sweep's cut corners don't go in a body of swept solids). Only
the family's own voids cut the wall, not its nested families'. A curtain wall's mitred mullion (its plan swept up) and a
panel or mullion a shaped wall's region cuts (its face and holes swept across the wall) are `IfcExtrudedAreaSolid`s.
Face-hosted voids and Cut Geometry openings, shafts and slab openings are written as before. IFC2x3 is written as
before. `ifc::exact::faceted` runs an export with face sets only, which the tests compare against.

The import reads these solids back (an extrusion's arcs as arcs) and cuts a difference's second operand from its first
(`import/shapes.rs`, `cut`) where both are closed solids within what `csg` cuts; else it keeps the first. A body that
comes in as a component is cut by a plain half space too (`clipped`: by a box past its plane); a wall, slab, door or
other body read for its sizes keeps the first of a clipping, as before, and so does any body clipped by a bounded half
space. It knows a copy of a type (or its mirror image) by its triangles to the bit, as before, and failing that, among
the types of the same name only, by two checks together (`import.rs`, `like_type`):

- their moments: the same materials and, form by form, volume, surface area, centre, second moments and box within
  0.01 mm. These can't tell every two shapes apart (a solid with four-fold symmetry from its mirror image, holes on a
  square's corners from as many on its axes), so
- every corner, edge middle and triangle centre of each form lies within 0.01 mm of the other's surface, both ways.

A copy whose faces it cut into other triangles, or in another order (a mirrored copy's), is so one type. Where both the
copy and its mirror image fit (a type that is its own mirror image), the way whose triangles are the type's to 0.01 mm is
kept, else the copy as it is: a mirrored copy cut into the mirror image of the type's triangles comes back mirrored. A copy
cut into triangles too far off the type's surface (a curved face cut otherwise) stays a type of its own, as before.

## Terrain

A toposolid and a toposurface are written as `IfcGeographicElement` with `PredefinedType` `.TERRAIN.` and the object
type `TERRAIN` (`ifc::TERRAIN`): a toposolid a closed `IfcFacetedBrep` in its level's storey, a toposurface an open
`IfcTriangulatedFaceSet` (`Closed` false) in the lowest storey, since it stands on no level. Each carries an
`IfcElementQuantity` named `BaseQuantities` (area; for a toposolid also its thickness, perimeter and volume): IFC names
no quantity set for a geographic element. No `Pset_GeographicElementCommon` is written, because IFC has none.

**IFC2x3 TC1 has no `IfcGeographicElement`** (the table made from the two schemas, `ifc/v2x3/table.rs`, turns it into
a proxy). There terrain is an `IfcBuildingElementProxy` whose object type is `TERRAIN`, a toposurface's body an
`IfcShellBasedSurfaceModel` of one `IfcOpenShell`. IFC4.3 takes the IFC4 entities as they are.

Read (`import.rs`, `terrain`): an `IfcGeographicElement` that is `.TERRAIN.` or of object type `TERRAIN`, an
`IfcBuildingElementProxy` of that object type, and an `IfcSlab` `.BASESLAB.`, as other tools write the ground.

- A **closed solid** whose faces turned up (normal z over 0.1) lie side by side in plan is a toposolid: its outline its
  top's, its shape points the top's corners, its type one as thick as the body is on average (its volume over its
  top's area, or its material layers' sum), named by the entity's type or `Imported - <t>mm`.
- An **open surface** is a toposurface of its faces that are not upright, kept as they came (a slab is never one).
- A top that folds over itself in plan, or a body with no face turned up, comes in as it did before (a generic
  element; a slab as a floor), and the import's `skipped` says why ("read as a generic element, not as terrain: its
  top folds over itself in plan").

A sub-division's curbs (a path's kerbs) are one product: an `IfcBuildingElementProxy` of object type `Kerb`, a closed
face set for each straight stretch, with its length in `BaseQuantities`. IFC4.3 has `IfcKerb`; IFC4 and IFC2x3 have
none, so every schema takes the proxy. They are not read back as curbs.

Checked with IfcOpenShell 0.8.4 (`ci/validate_ifc.py`, EXPRESS rules on): a toposolid and a toposurface in IFC4,
IFC2x3 and IFC4.3 give 0 problems, and both shapes build to their boxes; a site with two kerbed paths and two terraces
gives 0 problems in IFC4.

## Framing members

A materialized framing member (`Element::FramingMember`, category `structuralframing`) is written from its axis and section:
its width axis is the profile's x, its depth axis the profile's y, and the box is swept from `start` to `end`. A stud, king,
jack, cripple, plate, sill, header or block is an `IfcMember` with PredefinedType `STUD`, `PLATE` or `MEMBER`; a joist, rim or
trimmer is an `IfcBeam` with `JOIST`; a rafter or a ridge is an `IfcBeam` with `BEAM`, its ObjectType `Rafter` or `Ridge`
(IFC4 has no `RAFTER`). Its Name and ObjectType are its role and its Tag is its key, so a reader comes back to the same
member. Its GlobalId is made from its host's (or its system's) GUID and its key, and stays while the member does. It is
contained in its level's storey, aggregated to its host where the host is written (`IfcRelAggregates`, as a framed wall's
computed members are), carries its material and its `Qto_MemberBaseQuantities` or `Qto_BeamBaseQuantities` (Length, Width,
Depth, Volume and GrossWeight where its density gives a mass). A `FramingSystem` is not a product of its own: the members are
connected to the host by their aggregation, not by a group.

A computed framing that the wall, floor or roof still has is written as before; a plugin that materializes it should `unframe`
the host, since the core does not guess which of the two is the one to export. IfcOpenShell reads both.

## Wall reveals

Each reveal that cuts its wall (`Wall::reveals`) is an `IfcOpeningElement` of predefined type `RECESS`, its object type too, so
IFC2x3, which has only the object type, says the same. It voids its wall through `IfcRelVoidsElement`; its body is the groove's
own closed mesh, its GlobalId the reveal's GUID. One that can't be cut writes nothing.

## Wall sweeps

Each of a wall's sweeps (`Wall::sweeps`) is a product of its own, never part of the wall's body, as Revit writes a wall sweep
(`ifc/coverings.rs`). By default it is an `IfcCovering` of predefined type `MOLDING` (IFC4 added it; IFC2x3 writes
`USERDEFINED` with the object type `MOLDING`, `v2x3.rs`), where Revit's default is an `IfcBuildingElementProxy`: IFC defines a
covering as an element fully dependent on the one it covers, and lists moldings among them. It covers its wall through
`IfcRelCoversBldgElements` in IFC4 and IFC2x3, one relation per wall, and stands in the wall's storey. IFC4.3 deprecates that
relation, so there the wall aggregates its sweeps (`IfcRelAggregates`, the one that holds its framing members and bars too), which
stand in no storey of their own. A profile
family's Export to IFC As (`family {ifc: {class, predefined?, object_type?}}`, as Revit's IfcExportAs) writes its sweeps as
that class instead, covering nothing and contained in the storey.

A sweep's GlobalId is its own GUID, so taking another sweep off the wall changes none. Its Name is `Profile : Type`, its Tag its
id. Its body is the pieces the 3D view draws (`sweeps::built_each`), each a closed triangulated face set (IFC2x3's faceted
B-rep), placed in its storey's axes: the mitres, returns and the cuts a door or window makes are in it, and a sweep that can't
be built writes nothing. Sweeps of one profile type share one `IfcCoveringType` named after it. Its material is its own, else
the wall's look the 3D view gives it. `Pset_CoveringCommon` holds Reference (`Profile : Type`) and, in a phased project, the
wall's Status; `BIMCraft_WallSweep` holds Profile, Type, Host (the wall's GlobalId), Face, Height (Along when vertical),
Offset, Flip, Vertical, StartOffset and EndOffset; `BIMCraft_CoveringQuantities` holds Length, CrossSectionArea (m²) and
NetVolume (m³), the length being the volume over the section, along the section's middle (`Qto_CoveringBaseQuantities` has
only widths and areas). A molding round a house is one product per wall, as BIMCraft's sweep is a wall's.

An import reads a covering that isn't a ceiling as a generic component of its class, also where IFC4.3 makes it its host's
part ([IFC import](ifc-import.md#classes)): the profile family isn't in the file, so a sweep doesn't come back as a sweep.

## Fascias

A roof's fascias (`Roof::fascias`) go out as a wall's sweeps do, through the same writer (`Step::sweeps` in
`ifc/coverings.rs`, with `roof_fascias` in place of `wall_sweeps`): each fascia one product, whichever eaves it runs along,
its body a closed face set for each piece the 3D view draws (`fascia::built_each`): its runs along the eaves, its boards up
the gables with their end cuts, and its level feet and returns, mitres included; a fascia with nothing built writes nothing. IFC's covering types have no value for a fascia, so it is an `IfcCovering` of
predefined type `USERDEFINED` with the object type `FASCIA` (`CLADDING` would file it with wall cladding), its Name and
its `IfcCoveringType`'s its fascia type's (`types.fascia`), the type of none defined. Its GlobalId is its own GUID, its Tag its Mark, else its id. It
covers its roof (`IfcRelCoversBldgElements`; aggregated into the roof in IFC4.3) and stands in the roof's storey.
`BIMCraft_Fascia` holds Profile and Type (the profile family and its type the fascia type carries), Host, Edges (the footprint's edge numbers), At, Horizontal, Vertical, Flip, UpsideDown
and Angle (in the file's plane angle unit, the radian), with RakeCut (and RakeCutOffset, of a horizontal cut) where it climbs a
gable, and Gable (`return`) and ReturnLength (where one is given) of a level return; its quantities are as a wall sweep's but for Length, which is the
fascia's own (`fascia::length`, Revit's Length: along its origin, out to its mitres, as the `fascia` command and
Properties give it), and its profile's Export to IFC As is as a wall sweep's. Revit writes a fascia through
its generic exporter, a proxy by default. It comes back from IFC as a generic component, as a wall's sweep does.
