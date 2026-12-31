# Masses

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

A mass (`Mass`, category `mass`) is a footprint (`Mass::footprint`: counter-clockwise whichever way `boundary` runs) extruded from
`base_offset` over `level` up to `top_level` or `height`, as a shaft is, with `params`. A `top` outline runs the same way round as the footprint.
`Mass::top_ring` returns the original top corners in counter-clockwise order. The `mass` command drops a `top` identical to the
footprint and accepts `lean` to make the top by moving the footprint sideways.

**Pairing the outlines.** Equal corner counts pair by index as drawn. With different counts, the first counter-clockwise corners
pair. Walk both outlines from there, including the closing edge. At each corner on either outline, split the opposite edge at
the same fraction of its perimeter. For example, a corner a quarter of the way round a 20 m top pairs with the point 8 m along
a 32 m footprint. Each original corner survives. The splits are temporary and the two ends of the mass keep the original lists.
To change how a blend twists, change which corner comes first on one outline. Mirroring keeps the same starting pair.
The original outlines need distinct consecutive points and the combined section must fit the usual `MAX_POINTS` limit.

`Model::mass_outline(ms, z)` takes the section at a height. Each pair of points travels in a straight line between the two
outlines (`massing::ring_at`). Floors, the `massfloor` and `mass` schedules, gross floor area, plans and snaps use that section.
Since the pairing stays fixed, each coordinate is linear in height and the signed area is quadratic. Simpson's rule on three
sections still gives the exact volume over any interval within the mass (`Model::mass_volume`). `massing::loft_problem` checks
winding and collapse for both the model and IFC import. For a blend with different counts it checks the quadratic's interior
minimum, including between sample heights. It also checks for a corner meeting a non-adjacent edge during the blend.
A crossed section can have positive signed area. Equal counts keep the existing checks at sixteenths.

A plan dashes the outline at its cut height where the plane passes through it (`Model::mass_cut_by`); a section outlines
where its line cuts it and never fills it in poché (`section` leaves masses out of `cuts`; a straight one's stretches come from
`view3d::crossings`, a lofted one's lines from `massing::section_lines`, the cut of its skin of triangles, joined end to end); 3D draws
a straight one as a slab and a lofted one as `massing::tris`, a closed skin turned out. Flat sides need two triangles. Twisting
sides use up to `massing::STRIPS` strips up the height. On a blend with different counts the caps meet every split and all sides
share the same strip heights to keep the skin closed. A twisted skin in 3D and IFC approximates the curved surface. A mass is
see-through by `graphics::MASS_TRANSPARENCY` unless the view's graphics say otherwise (`Look::with` starts a mass's override there, so a
project with masses never takes its plain shortcut). Show Mass (`show_mass`, MH) is `graphics {hide|show: [mass]}` on one view.
`Model::mass_slices` is the levels it crosses, from its base up to, not including, its top, each with how far the mass goes up from
there: `mass_floors` and the rows of the `massfloor` schedule (`schedule::sources`; a `Row` carries the schedule's category, not its
element's) come from it.
What a mass makes remembers it, under reserved names in `params` as phases and paint are held (`massing.rs`; no project or family
parameter may take them, `Model::check` holds each to a real mass and a level or a face of the right kind, `delete` takes off the marks
naming a mass that goes, and a copy or a split piece loses its own). `mass_floors` leaves `Mass Floor`, `{mass, level}`, on its floors,
so a second run finds them by it, gives them the mass's outline at their level (and the type, if one is given), makes none again, lists
as `stale` the ones on levels the mass no longer crosses and deletes those only with `prune`. `wall_by_face`, `floor_by_face` and
`roof_by_face` build their element by running `wall`, `floor` and `roof` with the face's parameters, so those commands' checks stay the
one place, and leave `Mass Face`, `{mass, face}`: an edge number (numbered from the first point, counter-clockwise) for a wall, `"top"`
for a floor or a roof. A wall needs a plumb face over the whole original footprint edge, including any points inserted inside
it (`massing::plumb`). The splits never introduce new face numbers. Floors and roofs lie on the original top outline.
`update_by_face` (UF) rebuilds the geometry of the
ones asked for, a mass's, or all of them (`massing::follow`: a wall's ends, level, offset and height or top level; a floor's or roof's
boundary, level and offset; a roof's eaves keep its overhang past the mass's top outline; the type, a roof's slope and the rest stay)
and refuses the lot, naming each, when a face is gone or too small for a roof's overhang. A failed update changes no element or undo step. A mass
mirrored in place runs its outline round the other way, so `relocate` renumbers the faces its walls hold (`massing::mirrored`). Nothing
else ties them to the mass, and IFC carries no mark: what comes back from a file is ordinary. `commands::category` reads `mass` and
`masses` as `mass` (it trims every trailing `s`, which would make `ma`). IFC writes a mass as an `IFCBUILDINGELEMENTPROXY` of object type
`Mass`, its footprint swept up; a lofted one is a closed `IFCTRIANGULATEDFACESET` with a `BIMCraft_Mass` property set (`ifc::LOFT`) whose
`Loft` holds the two original ordered outlines as JSON. Import checks them against the caps before reading family proxies. For
different corner counts it compares corners in cyclic order, allowing subdivisions along straight edges, then restores the
original point lists so the pairing can be computed again. A mass whose
outline changes from base to top with no such set is left out and listed. The desktop's Massing tab has the Mass tool (`Tool::Mass`:
corners clicked, Enter or the first corner again finishes, `finish_mass`), Show Mass (the button is pressed while the view shows
masses) and, for each selected mass, the Model by Face buttons, which run the face commands, and Update to Face; a mass's Properties
hold its levels and offsets and `Top Outline`, its corners as `x, y` parted by `;`, blank for none.

## Building shell

`building_shell {ids, storeys?, storey_height?, walls?, floors?, roof?, doors?, shape?, angle?, height?, orientation?}` (`commands.rs`, the pure
roof planning in `shell.rs`) makes, for each mass chosen (up to 1000 a command, one check, one undo step): a wall on each plumb edge
(`wall_by_face`); **a floor at the base and over each storey** on the mass's own level at `base_offset + k x rise` (the storeys: `storeys`,
else the mass's `OSM Levels`, else its height over `storey_height`, 3000; `rise` is `storey_height`, else the facade's height over their
number), each marked `Mass Face` = `{mass, face: {storey: k, rise}}` so `update_by_face` re-places it (`massing::Face::Storey`); and a
**roof** on top of the walls: `shape` (else `OSM Roof Shape`) flat, hipped, pyramidal (a hip on a square), gabled or one of the
folded shapes ([below](#roof-shapes-and-colours)); any other value is a flat roof and is said in the reply's `notes`. The slope is `angle` (else `OSM Roof Angle`), else what makes the roof `height` mm tall
(`OSM Roof Height`: the roof is laid out once at 45 degrees and its peak, proportional to the slope's tangent, gives the slope; cut to 75
degrees, said), else 30. A gabled roof stands the footprint's two edges across its ridge upright (the ridge runs along the smallest
enclosing rectangle's longer side, or across it with `orientation: "across"`); a footprint that is not near a rectangle (under 80% of
its rectangle) or has no edge across the ridge at each end gets a hipped roof, said. A footprint of more than 256 corners gets a flat
roof. **A gabled roof's upright ends** reach into its gable: the walls on the edges it stands upright get `attach_top` to that roof, so
their tops follow its underside to the ridge. **Doors** (`doors`, true, with walls): each entry of the mass's `OSM Entrances`
([OSM import](osm-import.md#entrances-doors-and-exits)) is cut into the wall nearest it (within 300 mm) with `door {wall, offset}`, of
the project's door type nearest the entrance's `width` (else 900, main 1000; a note when it is over 100 mm off, and a sliding type for
`door=sliding` or `revolving` when the project has one), its `Mark` the kind (`main`, `exit`, `emergency`, `service`), and the project
parameters `OSM Entrance` and `OSM Door`. None where the facade is lower than the door, where no wall is near (a cut edge, a part with no
walls) or where a door stands already: each is a note. The reply's `doors` counts them. A mass that has walls, floors or a roof made by face already is skipped (`skipped` in the reply), so a second run never doubles.

### Roof shapes and colours

`shell/fold.rs` makes the shapes that are no hip or gable: a flat roof folded by points and split lines (`Roof::shape`), so its creases can be
edited as any shaped roof's. The proportions are BIMCraft's own, since the tags give none.

- **skillion**: one plane over any footprint, down the way `OSM Roof Direction` says (`SW`, or degrees from true north, by the site's place on
  Earth), squared to the building when it is within 10 degrees of it (22.5 for a point of the compass). With none it falls across the
  building, said. 10 degrees steep when neither an angle nor a height is given.
- **gambrel**, **saltbox**, **round**: a profile along the ridge, which lies as a gabled roof's does, or square to `OSM Roof Direction`. A round
  roof is an arc of a circle in 12 flat pieces, of an ellipse where it is taller than half its width.
- **mansard**: the hipped roof of the footprint, its slopes broken 30% of the way in and 70% of the way up.
- **dome**, **onion**: the footprint drawn in toward its middle in up to 6 rings. An onion's bulge past its walls is not made, said.
- **half-hipped** is a pitched roof, not a folded one: a gabled one whose ends slope too, from half way up (`Roof::plate_offsets`).

A folded shape is a flat roof, said, where the footprint does not take it: a dome whose middle does not see every corner, a piece of a building
cut round its courtyard (`OSM Cut Edges`), over 256 corners. The walls under an edge the roof rises over follow it (`attach_top`). When
`update_by_face` moves, turns, mirrors or scales the roof in plan, its folds go with it, at their heights; when the footprint changes its
shape, what lies in the new one stays (`refold`). A mass mirrored lists its folded roof's outline the other way round there and then
(`massing::mirrored`), since a rectangle's corners alone don't tell a mirror image from a turn.

**Colours** (`colours`, true): `OSM Colour` is painted on the outer faces of the walls and `OSM Roof Colour` on the roof's top
([paint](materials.md)): a CSS colour name (`CSS darkred`) or hex (`OSM #cc8844`), each a material added to the library once. With no colour,
`OSM Material` and `OSM Roof Material` paint the library's material of that name, if it has one. The reply's `painted` counts the elements.
