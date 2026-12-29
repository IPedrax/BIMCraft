# LandXML

LandXML 1.2 is the civil exchange format (its schema is public, landxml.org). BIMCraft reads its surfaces as
[toposurfaces](site.md#toposurfaces) and writes the project's terrain as surfaces. The code is `site/landxml.rs`; the
tests, each on a file written in the test, are `landxml_tests.rs` and, for the window, `ui-egui/src/tests/toposurface.rs`.

## What is read

`landxml_import {file | text, surfaces?, position?, at?, acquire?, level?, as?, type?, simplify?}`:

- **Units**: `<Units>`'s `linearUnit`: millimeter, centimeter, meter, kilometer, inch, foot, USSurveyFoot, mile (and
  `elevationUnit` where it differs). The US survey foot is 1200/3937 m, a definition, so 3937 of them are 1200 m to the
  last digit. A file that names none is read in metres, and the reply says so. Lengths are kept to the millionth of a
  millimetre, so 8.000062 m is 8000.062 mm, not that and a float's last digit.
- **A surface's definition**: `<Pnts><P id>` is **northing, easting, elevation**; ids may be any, in any order.
  `<Faces><F>` names three of them; a face marked `i="1"` (invisible) is left out and counted (`invisible`), and so is one
  with no area in plan (`flat`). The faces are kept exactly: their order, their corners, their turn.
- **Breaklines** (`<SourceData><Breaklines><Breakline><PntList3D>`): kept where their vertices are points of the
  surface, as runs of those points; a vertex that is no point of it is left out.
- **A surface with no faces** is triangulated from its `<Contours>` (`<Contour elev><PntList2D>`, northing and easting in
  pairs), its breaklines and its `<DataPoints>`: contours and breaklines run along triangles' edges
  (`site/surface.rs`, 260,000 points at most). `made_from` says which: `tin`, `contours` or `points`.
- **CgPoints**: counted (`cg_points`). A file with no surface and three or more of them with a height gives one surface
  of them, triangulated.
- **The coordinate system** (`<CoordinateSystem>`'s `name`, `epsgCode`, `ogcWktCode`): told in the reply, never
  reprojected.
- **Everything else** (alignments, parcels, pipe networks, a surface's boundaries and watersheds) is not read:
  `left_out` counts it by element name.

`landxml_info {file | text}` tells the same of a file and changes nothing: what the window's box lists.

## Where it lands

All the surfaces of one import are placed together, as a points file is ([Create from Import](site.md#create-from-import),
`site/import.rs::place`): `position` `center` (the default: their middle on `at`, the origin unless given, their lowest
point on `level`), `origin` (the file's coordinates the project's, moved by `at`), or `shared` (the file's coordinates
the site's; `acquire` first sets the site from the file, so it lands on the origin).

`as`: `toposurface` (the default), kept as it came; or `toposolid`, ground to edit made from each
(`toposolid_from_toposurface`, with `type` and `simplify`), the toposurface not kept.

## A hostile file

- Its size is held to what the machine has free (`memory.rs`, about twelve times its size while it is read), or
  256 MiB where nothing measures that.
- 64 surfaces an import, 500,000 points a surface.
- A face naming a point the surface has not is refused with the face's index; a number that is none, by what it is.
- A document type is refused: the reader (`roxmltree`) takes none, so no entity is declared and none expands, inside
  the file or out of it. A test holds it.
- Faces lying over each other in plan are refused, by the surface's name.

## What is written

`landxml_export {path, ids?, shared?}`: a LandXML 1.2 file in metres, to the micron.

- A **toposurface** goes out as it is: its points in their order as `<P id>` 1, 2, 3…, its faces in theirs (each
  written counter-clockwise from above, as the format's are), its breaklines as source data. In and out again, points
  and faces are the same.
- A **toposolid** goes out as its ground: its top, with its sub-divisions' tops where they lie on it. A sub-division is
  part of its toposolid's surface, never one of its own.
- A **floor**, when named in `ids`: its top, triangulated.
- Without `ids`: every toposurface and every toposolid.
- Coordinates are the site's shared ones (`shared`, true unless told), with `<CoordinateSystem>` when the site has a
  CRS (`epsgCode` for `EPSG:…`); else the project's own.

## In the window

- **Site > Model Site > Import Toposurface > From LandXML…**: a box with the file (Browse…), the level, the file's
  surfaces each with a tick and what it holds, the file's units, coordinate system and what of it is not read,
  Positioning (as Create from Import), and Create as: Toposurface or Toposolid. What comes in is selected and the view
  fits it; what was not read is said in the status bar.
- **File > Export > LandXML…**: the toposurfaces and toposolids selected, or all of them.

## Not yet

- Reprojecting between coordinate systems.
- Alignments, parcels and pipe networks.
- A surface's outer boundary clipping what is triangulated from contours.
- Writing contours.
