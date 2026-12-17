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
