# IFC import: bodies, colours, classes

An IFC file becomes a project by File > Open, is shown in one by Insert > Link Model, or has its elements brought into the
project open by Insert > Import IFC (`insert`, as Insert from File). A whole-file insert brings the library even when no
new elements come in. It reuses levels of exactly the same name and elevation only when the source level has default settings,
no viewport on a sheet or primary plan of its own, and a GUID not already here. The file's project information stays behind
where the project has its own. What `import::ifc` reads of an element's body and look, beside what [families](families.md) says of the generic components
it makes and [looking at the result](looking-at-results.md) of checking an import. Each element is measured from its body, so
how a file builds a body is what decides whether it comes in.

## Bodies

`Reader::faces` reads a representation item as faces in its own coordinates: an extruded profile (tapered as its first
profile), a disk swept along a curve (polygonal or not), a faceted B-rep, a shell or face set, a triangulated or polygonal
face set, a mapped item, a box, a boolean result's first operand (and its second, a union's). `import/shapes.rs` reads the
rest that BIMCraft builds:

- **Turned** (`IfcRevolvedAreaSolid`, tapered as its first profile): the profile turned about its axis in 32 steps a turn,
  its holes cut in convex pieces as an extrusion's. A positive angle turns it as the right hand turns
  about the axis (about y, from z toward x), as IFC4.3 says: clockwise, looking along the axis. IfcOpenShell does the same
  where the file gives its plane angle unit; without one it reads the angle otherwise, so check with a file that has it.
- **Swept along a curve** (`IfcFixedReferenceSweptAreaSolid`, `IfcSurfaceCurveSweptAreaSolid` on a plane): the profile square
  to the curve, its x toward the fixed direction or the plane's normal, as ISO 10303-42 lays a swept area. Along a polyline
  each segment's ring is mitred at the bends, and a bend that turns back on itself ends one piece; along a curve drawn as
  chords (a circle, an ellipse, an arc of one, a B-spline) each ring is square to the curve where it is. Start and end
  parameters are read on a polyline or an indexed polycurve of lines (a segment is a parameter of 1), a circle or ellipse
  (its angle), or a trimmed curve where they are its trims; any other is left out, saying so. A sweep on a surface that
  isn't a plane is left out, saying so.
- **Advanced B-reps** (`IfcAdvancedBrep`, with voids, and an `IfcAdvancedFace` in a surface model): each face on its
  surface, a plane, a cylinder, a sphere, a surface of revolution or of linear extrusion; its edges as lines, circles and
  ellipses between their vertices, or the curve they follow (polylines, trimmed curves, B-splines). An edge a loop goes
  along both ways is a seam and parts the loop. A flat face of one loop is that loop; any other is a constrained Delaunay
  triangulation (`triangulation.rs`) in a plane its parameters lie flat in: a turned surface's angle and length along its
  meridian as polar coordinates (so a band round the axis is a ring), with points a fifteenth of a turn apart inside a
  curved face, and each triangle turned the way the surface's normal is, times the face's sense. A face on a B-spline
  surface, or on one not listed (a torus, an offset surface), a face round the end of its axis (a cone's tip, a sphere's
  pole) and one that won't triangulate leave the whole B-rep out, saying which.
- **B-spline curves** (`IfcBSplineCurveWithKnots`, rational or not) as 12 points a knot span, the control points of a curve
  of degree 1, wherever a curve is read: profiles, directrices, edges. One whose knots don't fit its control points is none.
- **Reinforcing bars** (`IfcReinforcingBar`): a bar of one radius whose body is a disk swept along a polyline, a disk behind
  an `IfcMappedItem`, or a circle extruded straight, each piece starting where the last ended, is one line. Disks of several
  radii, disks that do not meet end to end, and a body of several separate bars make no one line: the bar is left out, and
  the import's `skipped` messages say so.
- **Bent pipes, ducts and cables**: one swept round a bent line, read as a bar's is (`Reader::sweep`), comes in as a run for
  each of its straights (`straights`), since a run is one straight. The first keeps the product's GlobalId, and a fitting
  joined to the product joins the straight with an end nearest its port. A floor heating loop so comes in as as many runs as
  it has straights, where it was one box round the whole loop before.

An item builds at most `shapes::MAX_FACES` (a family mesh's `MAX_TRIANGLES`) faces; past them it builds none. A curved face
takes at most `MAX_ROUND` points round it and `MAX_INSIDE` inside. Why an item built nothing, or less than it holds, is
`Reader::give_up`'s, kept by item (`Reader::unread`): a product left out as having no body says it after `it has no body
BIMCraft can read: `, and one that came in without part of its body has its own note, `part of its body was left out, …`.

A roof's body is read by `Reader::body_out`: each item whose faces close a body (their vector areas sum to nothing) and
whose signed volume is negative is wound inside out, so its faces are turned the other way before its top and underside are
told apart. A mesh that does not close is read as the file winds it.

A ceiling whose underside slopes comes in as its edges' slopes (`ceiling_from`): each edge of the outline that lies at the
underside's lowest, and from which it rises square to the edge, slopes; the height where it goes level is `flat_at`. What that
makes is worked out (`Model::ceiling_shape`) and has to be the file's underside, to a millimetre or so, or the ceiling is left
out and the reason listed. A level top over a sloped underside still comes in as a level ceiling.

An unfilled `IfcOpeningElement` or `IfcOpeningStandardCase` related to a wall by `IfcRelVoidsElement` comes in as a void
on that wall's face. The opening follows its wall and keeps the depth and outline of its body. A door or window related
by `IfcRelFillsElement` still cuts its own opening once. The wall is rebuilt from its axis and extents, so a hole already
present in the source wall mesh needs the same opening relationship.

For these cuts the reader accepts solid extrusions of a rectangle, circle, ellipse or closed outline, blocks, and closed
triangle meshes, simple polygonal face sets and faceted B-reps. A preview box or the first operand of a Boolean operation
could remove too much material. The reader lists unsupported shapes, incomplete solids and openings that cannot cut
their wall in `skipped`, with the opening's STEP number.

An `IfcOpeningElement` through a slab, a covering or a roof comes in as a shaft over its body's height, which cuts every floor,
ceiling and roof it passes through. When its host is a roof (an `IfcRoof`, a roof slab, or a part of an `IfcRoof`), the shaft
reaches no higher or lower than that roof and its parts, because an exporter's opening often runs on past the roof it voids,
and the shaft would take a hole out of the roof above it (a dormer's).

## Shared shapes

A body an `IfcMappedItem` maps (as Tekla writes every bolt and Revit a type's geometry) is read once in its
`IfcRepresentationMap`'s frame (`map_frame`), so copies of one shape, moved, turned or lying down, are one type of one family.
Copies are told apart to a tenth of a millimetre and a thousandth of a degree (`identity`), as Tekla writes copies a few
hundredths apart; the type keeps the first copy's values exactly. A copy that doesn't stand upright keeps its 3D orientation as
the component's `tilt` ([families](families.md)); an upright one gets its turn as `angle`.

Inside a mapped body, a straight extrusion of a circle or a profile of lines and arcs comes in as the form it is
(`exact_form`): its profile on a plane, from and to, meshed only where it is drawn, as a family drawn by hand is. An arc
(`IfcTrimmedCurve`) stays an arc, a line with a turn; an arc too small for the family's chords comes in as chords of its own,
and a side under a millimetre joins its neighbours. Forms square to one direction share one reference plane through the
family's origin, how far along it each stands kept in its from and to, so a family doesn't gather a plane for each copy. Any
other item (a B-rep, a face set) stays a mesh. A family that is full goes on in `Name (2)` ([families](families.md)).

On a steel model of 39,739 bolts (#264) this brings every bolt in, against 1,366 before. The 3D view has about 28 times
the triangles to draw (45 M), building its scene in about 25 s and rotating at about 12 frames a second, as #423 measured
it; holding each copy as a placement in the scene is left for later. Export still writes each component as a mesh of its own, no `IfcMappedItem`.

## Colours

A material takes the colour a file shades it in: a surface style of its name, else its `IfcMaterialDefinitionRepresentation`'s
(`material_colours`; how see-through, from a shading's or rendering's second argument). What a component's forms are made of
comes from how its body is styled (`looks`, `Reader::looked_items`), each look a form of its own:

- An `IfcStyledItem` names an item and its styles, a surface style straight (IFC4) or through an `IfcPresentationStyleAssignment`
  (IFC2x3). A style with a name makes the form of that material, coloured as above; one with none makes it of a material named
  for its colour (`Colour FF8000`, with `25%` after it where it is see-through), created in that colour.
- A style on an item inside a mapped representation (as Revit writes a type's geometry once and maps it) is that item's, and an
  item takes the style of the mapped item it is in where it has none of its own.
- An `IfcIndexedColourMap` on a triangulated or polygonal face set colours each face by its index into the map's
  `IfcColourRgbList` (from 1), a material for each colour; its `Opacity` read as its name says (1 opaque, none opaque, so 0.5
  is 50% see-through). A face it gives no colour (past its list, or an index past the colours) is the item's look; a map with a
  colour that isn't three numbers is not read at all.
- What nothing styles is the element's material, as it was.

Walls, floors, roofs and the other elements made of layers or of a type's material take their colour from those materials by
name alone: a styled item on their bodies doesn't colour them.

## Classes

A product comes in as BIMCraft's element where BIMCraft has one with its meaning, and as a generic component that remembers its
class where it hasn't ([families](families.md)); a class is never forced into an element of another meaning.

- **`IfcMember` as a beam.** A member that frames, its predefined type (else its type object's) a brace, strut, chord, collar,
  purlin, rafter, member or stiffening member, or none, comes in as a beam (`FRAMING`) where it runs along a line as a beam may
  (`run_in`, then `runs::check`: not standing, sloping at most 75°), measured as an `IfcBeam` is. One that is part of anything
  but the building's spaces or an `IfcElementAssembly` (a truss) stays out of it: a curtain wall's mullions and transoms, a
  roof's or a stair's parts. A mullion, a plate, a post, a stud, a stringer, a user's own type (its object type says what it
  is), one that stands or slopes past a beam's limit: generic, as before. A member that comes in as a beam goes back out as an
  `IfcBeam`.
- **A beam that is a slab's or a wall's part stays out.** An `IfcBeam` aggregated to an `IfcSlab` or an `IfcWall` is that
  element's framing (a framed floor's joists, rims, trimmers and headers, as BIMCraft writes them, `IfcBeam` `JOIST`): the
  floor comes back unframed and its beams are left out, as a framed wall's `IfcMember`s are. A framed roof's rafters, ridge
  and eave boards, headers and blocking (`IfcMember`s aggregated to its `IfcRoof`, as BIMCraft writes them) are its framing
  too: the roof comes back unframed, its shape from its own body, the members neither added to it nor brought in.
- **A covering that isn't a ceiling comes in generic.** A molding, a skirting board, a fascia: a generic component of
  `IfcCovering`, also where it is its host's part (IFC4.3 aggregates a wall's sweeps into it), since a covering is never its
  host's body. BIMCraft's own wall sweeps come back so, as the file holds no profile family to sweep again.
- **`IfcAirTerminal` stays generic.** BIMCraft's `Category::AirTerminal` is a lightning air terminal (a captor), written as a
  proxy of object type `LightningTerminal`; IFC's is a supply or extract grille or diffuser. Reading one as the other would put
  diffusers in the SPDA tab's category, so it stays a generic component of its class, as Revit's Air Terminals do
  (`crates/rvt` `generic.rs`).
- **No new categories for mechanical equipment, duct fittings or fire protection terminals.** A category of BIMCraft's goes
  out as one IFC class (`Category::ifc`), and these are many (`IfcPump`, `IfcFan`, `IfcBoiler`, `IfcTank`, `IfcChiller`…;
  `IfcDuctFitting` of its kinds; `IfcFireSuppressionTerminal`'s sprinklers and hydrants): a category would send each back out
  as one class, where the generic family sends it out as its own class, predefined type and object type. A category of its
  own would also need its place in Visibility/Graphics, Object Styles, the schedules' `OWN` table, the Family Editor's list, the
  discipline tabs, `lenient` and the translations; worth doing when BIMCraft has tools for those systems, not as an import's
  side effect.

## Authored wall location and attachments

BIMCraft exports a `BIMCraft_Wall` property set on each wall. `Location` names its native location line; the IFC Axis
representation lies on that line. `AttachTop` and `AttachBase`, when present, are the GlobalIds of the roof or floor the
wall follows. Reopening keeps those choices and the drawn endpoints, without extending them to nearby walls. A recognized
location with no attachment property means unattached, so geometric roof inference does not add a link.

A wall shorter than its neighbours are thick can stand wholly inside the corner they make, its joins leaving it a body only
over or under them. `Base` and `Top` (lengths over the wall's placement) are then its own base and top, written only where its
body stops short of them; the import takes a wall's height from its body and as far past it as they say, never less. A wall
its joins leave nothing of is written whole, its ends square, so its `Body` is never empty.

Walls without a recognized location still come in from the body's centre line and retain the existing join and roof
inference. A wall with no axis runs along its own x or its own y, whichever its body is longer along (x where they
tie), and is as thick as the body is across that. A missing axis, or a layer usage that reverses it, also keeps the
generic centre-line reconstruction. Attachment targets must have come in as roofs or floors; missing or other-kind targets
are ignored. The axis is read through the file's placements and length units, so the metadata does not introduce a second
coordinate system. Other native wall constraints (such as height and top offsets) continue to be inferred from geometry;
this set does not preserve all native parameters.
The native project schema and file format are unchanged.

## Ports and fittings

A fitting read (a component of a pipe, duct, cable tray or conduit fitting category) takes `fitting` with `auto` false, so the
solver leaves it alone, and its `joins` from the ports its product nests and the `IfcRelConnectsPorts` that join them; its
family takes a connector at each port where it has none: [routing](routing.md#exchange-ports).

## Georeference

Where a project lies on a map is `Model::georeference` (`model::Georeference`): a projected coordinate reference system by its
name (an EPSG code) and what else IFC says of it (a description, geodetic and vertical datums, map projection and zone), the map
point of the project's origin in mm (eastings, northings, height), the angle from the map's east to the project's x axis in
degrees, counterclockwise, and the scale, a distance on the map over the same in the project (1, or a grid's scale factor). The
model's own coordinates and drawings don't move with it.

- **Import** (`import::georeference`): the file's first `IfcMapConversion` (or IFC4X3's `IfcMapConversionScaled`, by its x
  factor) to an `IfcProjectedCRS` that has a name. Eastings, northings and height are in the CRS's map unit, else the project's
  length unit; the file's `Scale` takes the project's length unit to the map's, as IFC4 and IfcOpenShell's `geolocation` read it
  (a file in millimetres on a map in metres writes 0.001), so a millimetre project in metres keeps a scale of 1. Where the import
  brings a model at map coordinates near the origin (`Imported::moved`), the map point of the new origin is moved by the same,
  turned and scaled, so the georeference still puts every element where the file did. One that breaks `Georeference::check` is
  left out with a note, and the project opens without one. IFC2x3's `ePSet_MapConversion` is not read.
- **The site's placement** (`import::site_placement`): IFC places the site in the world (`IfcSite`'s placement is relative to
  nothing) and the building, its storeys and its products within it. Where the first site's placement moves or turns the model
  (upright), it is taken out of the geometry (`Reader::within`: every chain of placements starts from its inverse) and goes into
  the georeference instead, composed with the map conversion or the context's `TrueNorth`, so nothing moves on the map. This is
  how Revit exports with its coordinate base its shared coordinates (`CoordinateReference [CoordinateBase: Shared Coordinates]`
  in the header): the internal origin's eastings, northings and height on the site, its x axis turned by the angle from
  project north to true north, and no `IfcMapConversion` (buildingSMART's georeferencing levels call it LoGeoRef 30; a
  conversion is LoGeoRef 50). The model then comes in square to project north, at the storeys' own elevations, as it was drawn,
  where before it came in turned and its levels raised by the site's height. Revit writes the site's `RefLatitude` and
  `RefLongitude` from its own location, which is Boston unless someone set it; they are not read.
- **Export** (`ifc::export`): an `IfcProjectedCRS` in metres (`IfcSIUnit` METRE as its map unit) and an `IfcMapConversion` from
  the model context, eastings, northings and height in metres, the x axis as its cosine and sine, the scale times 0.001.
- **The command** `georeference` says it, sets it (a project with none takes one with `crs`; what isn't given keeps its value) and
  clears it; `Georeference::check` bounds it (`MAX_MAP`, 1e13 mm; a scale of 1e-6 to 1e6; one-line texts of `MAX_TEXT`), as
  `Model::check` does for a file.
- **The file**: an older BIMCraft leaves `georeference` out of a project and opens the rest (`lenient`), so it took no `FORMAT`
  step. The desktop doesn't show it yet.

## Property sets and classification

What another program says of an element in its property sets and classification references comes in as project parameters, and
goes back out where it came from (#223).

- **A set's name** (`ProjectParameter::sets`): each single value of a property set comes in as the parameter named for its
  property, which remembers, for each category, the set its values came in. Export writes a category's values in that set; one
  that names the element's own `Pset_*Common` goes in the one the export writes for it (with `LoadBearing` and `Status`), so an
  element never has two sets of a name. A category's values of a name come in one set, the first; the same property in another set
  on the same category is left out and listed. What the export writes itself (`ifc::own_property`: a common set's `LoadBearing`
  and `Status`, a device's poles, power factor and voltage) is the export's. Walls read `Pset_WallCommon.LoadBearing` into the Structural checkbox
  and retain its Yes/No project parameter for existing schedules. A set BIMCraft reads into fields of its own
  (`BIMCraft_*`, `RoomSeparation`, `Project Parameters`) isn't a parameter's (`ifc::foreign_set`). A property renamed to be a
  parameter's name (`Cargas (G2)`) goes to `Project Parameters`, since it couldn't go back by its own.
- **A type's sets** (`HasPropertySets` of the type object): its occurrences' values, unless they hold their own of the name.
- **Classification** (`ProjectParameter::classification`): an `IfcRelAssociatesClassification` to an
  `IfcClassificationReference` gives each related element (a type's occurrences, unless they have their own) the reference's
  code (IFC4's `Identification`, IFC2x3's `ItemReference`, else its name) as a text parameter named for the system, the
  `IfcClassification` at the top of the references (its name and edition). A system the classification tables know comes
  into the parameters they fill instead, `Uniclass Ss Number` with the reference's name in `Uniclass Ss Title`
  ([classification](classification.md#ifc)), remembering the system all the same. Export writes an `IfcClassification` for
  each such parameter and a reference for each code, associated with the elements holding it. Another system's reference
  name, and the system's source and location, aren't kept yet.
- **The command** `parameter` takes `sets` (a category's set, `null` back to `Project Parameters`) and `classification`
  (`{system, edition?}`, or `null`); `Model::check` holds both to what IFC can write.
- **The file**: an older BIMCraft leaves `sets` and `classification` out (`lenient`), and the values stay as plain parameters,
  so it took no `FORMAT` step. Other kinds of property (enumerated, bounded, list, table, complex) are not read yet.

## What a file holds: `ifc_survey`

`ifc_survey {path}` (`survey.rs`) reads an `.ifc` the way `open` does (the same memory budget, `step::parse_within`) and
answers with counts and the names the format writes, never a product's name, an id or a value, and no coordinate but a storey's
elevation and heights. It exists so that a file that must not leave the machine can still be described: its owner runs the
command and pastes the reply back, and what a structural program's files hold stops being a guess. The reply has:

- `schema`, `encoding` (`valid_utf8`, `non_ascii_bytes`: whether the text is UTF-8 or a Windows exporter's Latin-1) and `units`
  (the length, volume, mass and angle units, by the name the file gives them).
- `storeys`: for each, its `elevation` attribute, the height of its `placement_z` and the `lowest_product_z` of what it contains
  (a placement's height is the sum of the heights up its chain of placements, with no rotation taken into account), in the
  file's length unit, so a file that writes the elevation one way and the placements another shows both.
- `classes`: for each IFC class, its `count`, its `predefined` types, what its `bodies` are made of (the class of each item of a
  `Body` representation), `items` (products whose body has 1, 2 or 3 and more items) and how many are `contained` in a storey,
  `aggregated`, `nested` and `typed`.
- `property_sets` and `quantity_sets`: each set's name and `count`, the classes it is `on`, and for each property or quantity
  its name and the types it is written with, with counts.
- `relations`: each `IFCREL*` class with a count; and `left_out`, the rows a cap held back (500 rows a list, 200 members a set,
  and the whole reply under 256 KiB).

## Speed

A large file opens in seconds, not minutes, because nothing in the import goes over the whole file or the whole model once per
element. On a 150-storey tower's 306 MB interiors file (81,695 walls, 10,269 doors, about six million entities, 97,000
elements made) the import went from 316 s to 11 s from a local disk, with the same model and the same `skipped` list. The
rules that got it there:

- **The file is read on every core** (`step::on_every_core`). The DATA section is cut where a line ends in `;` and the next
  starts with `#`, each piece is read on its own, and the pieces are put together in order, so a number written twice keeps
  the later entity. A piece that doesn't end exactly where the next begins (a cut inside a string, a broken file) sends the
  whole file through the one-by-one reader, which says what's wrong as it always has. The hash that seeds the file's GUIDs
  runs beside it.
- **Classes from an index.** `from_step` lists the file's entities by class once (`by_class`); `named` reads from it, and the
  helpers that looked through the whole file for a few classes (`Links::read`, `looks`, `item_colours`, `material_colours`,
  `georeference`) are given only those classes' entities. The leftover products are found once, on every core.
- **Walls meet by a grid** (`Near`): each end looks only at the walls in the cells of plan and height round it, and at the
  ends within reach at any height, in the order of the walls, so it finds what looking at every wall finds (`meet_every`, the
  tests' twin). A tower's storeys stand over each other in plan, which is why the cells have a height.
- **What breaks a rule is left out in one pass** (`Model::element_errors`, on every core), then what is wrong between elements
  one thing at a time as `Model::check` says it. Checking the whole model again for each element left out took the 324 doors
  the tower's walls don't fit nearly three minutes.
- **Marks and room numbers count on** (`commands::Numbering`), each taken mark read once, rather than `next_number` going
  through every mark taken so far for each door.
- **Bodies are read ahead on every core** (`Reader::ahead`): a loop names the products it is about to read, and the first one
  not read yet has the next 2,048 read at once (their body items, frames and axes), each thread a reader of its own, what each
  couldn't read noted as reading them in order would have. The loop itself runs as it was written, so the model is the one
  reading them one by one makes (`bodies_read_ahead_on_every_core_make_the_model_reading_them_one_by_one_makes`). It halves
  the walls and the railings; each product's work is walking its chain of placements through millions of entities, which
  memory, not the cores, holds back.
- **The parsed file is let go on a thread of its own** (`from_step`): six million entities took a second to free.

The window opens, links (Link Model) or imports (Insert > Import IFC) an IFC file of 1 MB or more on a thread of its own
(`opening::IFC_IN_BACKGROUND`, `opening::Then`), and the box says what is
being read (`Reading the IFC file`, `Reading walls`, `Joining walls`, … `Checking the model`) with a bar where it is counted.
