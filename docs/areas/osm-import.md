# OpenStreetMap import

`import_osm` brings the buildings of an OpenStreetMap file into the project as masses standing at a level. The code is
`crates/core/src/osm.rs` (pure: reads files, finds buildings; no model, no I/O), `import_osm` in `commands.rs` (projects,
makes the masses) and `geo::Projector` (the active site's way between WGS84 and the plan); the tests are `osm.rs` and
`osm_import_tests.rs`. Buildings stand at their level, whatever the ground is (a [toposolid](site.md) is not read); the project's site must have a map system and
a place first (`location {name, crs, latitude, longitude}`, Manage > Location: [coordinates](coordinates.md)). Project north is the site's:
grid north unless the site is turned, so a building drawn along latitude and longitude lies a little turned in plan, by the grid's
convergence there.

Data (c) OpenStreetMap contributors, under the Open Database Licence (ODbL). The command's reply says so; keep it with anything
published from the data. An import that makes or updates a mass also keeps the credit in the project: the text project parameter
`Data Attribution`, declared for the project and set on its information (`project_info`), so it is saved with the file and exported
to IFC with the project's parameters. The credit is added after what the parameter says already, once (an import that finds
"OpenStreetMap contributors" there adds nothing), in the import's own undo step; with no room left in its 256 characters the import is
refused, saying so. No OSM data is kept in the repository: tests build their files from strings.

## What it reads

`osm::parse` takes the text and looks at its first character: `{` is Overpass JSON, `<` OSM XML.

- **Overpass JSON** (`[out:json]`): the `out geom;` form, whose ways and relation members carry their points, and the plain
  `out body; >; out skel qt;` form, whose ways name nodes (the nodes may come after the ways).
- **OSM XML**: the same two ways (nodes first and `nd ref`, or `nd` with `lat` and `lon` from `out geom`). Read with `roxmltree`
  (pure Rust, no unsafe), with DTDs refused and a limit on nodes.

Everything in a file is hostile: sizes are capped (`MAX_ELEMENTS`, `MAX_WAY_POINTS`, `MAX_BUILDINGS`, `MAX_RING_CHECK`), coordinates
off the Earth become "missing", tag text is cut to 256 characters, and a feature that cannot be a building is counted in the
reply, never a failure.

## Which buildings

A closed way tagged `building` (not `no`), or a `type=multipolygon` relation tagged `building`. A relation's outer ways are joined
end to end (either direction) into rings; its inner ways are courtyards; two outlines are two buildings (`relation/5`,
`relation/5#2`). `building:part` areas and `man_made=column` ways are buildings too (`parts`, true unless an agent says `parts: false`: a building is its parts; see Simple 3D Buildings below). Outlines must close, have three corners, enclose area and not
cross themselves (`Model::check` does not look for crossing in a mass; `osm.rs` does, up to 2,000 corners).

**Height**, mm: `height` (`12`, `12.5`, `12 m`, `12,5`, `40 ft`, `40'`, `40' 6"`), else `building:levels` times `level_height`
(3000), else `default_height` (6000; the reply counts how many took it). `min_height` or `building:min_level` times
`level_height` lifts a part off the ground.

## Simple 3D Buildings

The scheme at https://wiki.openstreetmap.org/wiki/Simple_3D_Buildings, as far as a basic building goes.

- **Parts are masses, wherever they lie, with no relation needed.** A feature tagged `building:part` is a part, even if it is also tagged
  `building` (a kiosk that is its own only part): it is never an outline and never left out. A part belongs to the outline its own
  interior point (a point certainly in it) lies in, found on a grid of cells, not pair by pair; a `type=building` relation, where there
  is one, also names parts that lie elsewhere (a bell tower beside the church) and gives parts with no name its name. Each part mass
  carries `OSM Part Of` (the outline's id) and `OSM Building` = its `building:part` value (`roof`, `corridor`, `column`; `part` for `yes`).
- **An outline is left out only when its parts cover it**: half of a 24 by 24 grid of places in it lie in a part that is a volume (columns
  and roof slabs are not its walls), or a relation names it the outline. Then the reply says `outlines_replaced`; otherwise
  `outlines_kept`, and the outline and its small parts are all masses.
- **`building:part=roof` is a roof, not a volume**: with no `min_height` it is a slab at the top (`roof:height` thick for a flat roof,
  else 100 mm), and for a pitched `roof:shape` a 100 mm slab at the eaves (`height` less `roof:height`) for `building_shell` to put the
  roof on; with a `min_height` it is the slab between the two, as mapped.
- **Columns**: a way tagged `man_made=column` (and a `building:part=column`) is a mass from `min_height` to `height`, thin as it may be
  (ten square centimetres, where other things need a tenth of a square metre). A node tagged `man_made=column` is not read.
- **Courtyards stay open**: a building or part with courtyards (a multipolygon with inner rings, such as a tower's slab with its
  opening) is cut into convex masses (`geom::split_holes`: the footprint is cut along the verticals through its corners and the
  trapezoids that make a convex piece are joined; the area is checked), each `way/1~1`, `way/1~2`, ... holding `OSM Cut Edges`
  (the edges the cut made, which `building_shell` leaves without walls). The reply counts `pieces` and the buildings cut (`pieces_of`);
  a building of more than 200 corners, or of more than 64 pieces, is filled as before (`courtyards_filled`). Importing again finds the
  pieces by those ids and takes away ones it no longer makes; `detail: ["relation/9"]` shells all its pieces.
- **Facade and roof**: `height` is the whole. `roof:height` is the roof's share; else, for a pitched `roof:shape`, `height` less
  `building:levels` times the level height; with no `height`, the storeys are the facade and `roof:height` (else `roof:levels`) comes on
  top. **The mass is the facade**; the roof's height, `roof:shape`, `roof:angle`, `roof:orientation`, `roof:direction`, the colours and
  materials are kept as the parameters `OSM Roof Height`, `OSM Roof Shape`, `OSM Roof Angle`, `OSM Roof Orientation`, `OSM Roof Direction`,
  `OSM Colour`, `OSM Material`, `OSM Roof Colour` and `OSM Roof Material`. A roof as tall as the building, or taller than what it
  stands on, is not believed.
- **The shell**: `building_shell` ([masses](massing.md#building-shell)) makes the outer walls, a floor at each storey and a roof by those
  tags, for the masses chosen (`detail` here, or Build Shell in the Site tab's Context panel on the desktop), painted in the colours they
  give ([roof shapes and colours](massing.md#roof-shapes-and-colours)). The masses themselves stay uncoloured.

## What it makes

A `Mass` for each building: its outline counter-clockwise in project mm (through `Projector`, built once for the whole import),
`height` = height - min_height, `base_offset` = `min_height`: it stands at `level`'s elevation (there is no ground model here; standing
the buildings on a toposolid is left to a follow-up). A Mass cannot have a courtyard, so a building with one is cut into masses that leave it open (`pieces`); one too big to cut is filled (`courtyards_filled`).

Each keeps the project parameters `OSM Id` (`way/123`), `OSM Building`, `OSM Name` and `OSM Levels` (text, declared for masses by
the command). **Importing again** updates a mass with the same `OSM Id` in place (same id and GUID, so walls made from it keep their
link; what you added to its parameters stays); `replace: false` makes new ones. Masses with other ids are never touched.

**Walls on request**: `detail: ["way/123", …]` (up to 1000) also runs `building_shell` on those masses (the reply's `detail` says what
was made, what was skipped because it has a shell already, and the notes). Everything else stays a mass: a district of thousands is one command, one model check, one undo step.

## Entrances, doors and exits

OSM maps them as tagged **nodes** on a building's outline: `entrance=yes|main|service|exit|emergency|home|staircase|...`, `door=hinged|
sliding|revolving|overhead|no`, `barrier=entrance`, with `width` and `height` (`entrance=no` and `door=no` are not entrances). The Overpass
query asks for them (`Layers.entrances`, with `parts`; `entrances: false` turns them off). Each is projected and given to the mass made by
the import whose outline edge is nearest, within 1.5 m (a column or a roof slab never gets one; a tie goes to the part, the smaller
outline) and **kept on the mass** in the text parameter `OSM Entrances`: `x,y,kind,width,height,door;...` in project mm, at most 256
characters. The reply counts `entrances` (placed), `entrances_by_kind`, `entrances_unplaced` (with `entrances_unplaced_list`, the first
20) and `entrances_dropped` (what did not fit the parameter). Bad numbers (`1e999`, `-1`, `tall`) leave the number out, not the entrance.
`building_shell` then cuts each into the wall nearest it as a door ([masses](massing.md#building-shell)).

## Where a building is mapped

Each mass keeps where its outline is mapped, in the text parameter `OSM Place` (`osm/place.rs`): three of its corners by their numbers, each
with its longitude and latitude. A mass moved, turned, mirrored or scaled after the import says by them where it came from; a mirror image's
corners, listed the other way round, are numbered again with it.

## Floor plans

`osm_floor_plans {ids}` (`commands/osm_plans.rs`; the pure part is `osm/indoor.rs`; tests `osm_plans_tests.rs`) makes what is mapped inside
the buildings chosen, by the Simple Indoor Tagging scheme (https://wiki.openstreetmap.org/wiki/Simple_Indoor_Tagging), building by building:
any mass that is a piece or a part of a building stands for the whole of it, up to 20 buildings a command (`geo::MAX_PLANNED`). The indoor data is a file's
(`path`, `data`), or fetched for the buildings' own box and ten metres round it (`geo::indoor_query`, [geofetch](geofetch.md#buildings)). The
box is where the building is mapped, and what is mapped in it is put where the building stands (`Building::stand`); one moved whose footprint was
changed too, or whose masses were moved apart, is refused. One imported before `OSM Place` was kept is taken to stand where it is mapped. A
building with nothing in it, which is most of them, is refused and nothing changes. All of it is one undo step, with the data's credit.

- **Storeys**: `level` and `repeat_on`, lists and ranges (`0;1`, `0-3`, `-2--1`), 0 the ground's. Each is a level at the building's level plus
  that many storeys, the project's own where one is there already (10 mm). A storey is `storey_height`, else what the building's shell
  has, else its height over `OSM Levels`, else 3000 mm. A new level is called what the `indoor=level` outline's `name` says, else `Level` and
  its `level:ref` (`Level LG`), else its count (the storey over the ground's is `Level 2`; the one under it, `Level -1`). What says no storey is
  on the ground's, and is counted.
- **The shell** (`shell`, true): `building_shell` first, for a building with none, so the outer walls, the floors and the roof are there.
- **Partitions** in `type`, else the project's thinnest wall type: round each `indoor=room`, along each `indoor=wall`, and round an
  `indoor=corridor` where no corridor or area is beside it. `indoor::lines` makes the edges one storey's plan has: corners within 20 mm are
  one, an edge is cut where another's corner lies on it, what two rooms share is one wall, and a wall runs on through what meets it.
  They stop under the slab. An edge along a wall that stands already is left to it, and one that ends at such a wall is brought to its middle
  (`indoor::beside`), whether the rooms are drawn up to the outline or a wall's thickness short of it.
  A third wall at a corner of two outer walls would break their join and leave the rooms open, so a partition that ends there has
  Allow Join off, and a short room separation line in the wall runs to where their centre lines cross (`indoor::closing`).
- **Room separation lines** where a corridor or an `indoor=area` opens on another.
- **Columns**: `indoor=column`, an outline (round when drawn as a circle) or a node (`width` or `diameter`, else 400 mm), to the centimetre.
- **Doors**: a node with `door` or `indoor=door` in the partition nearest it (400 mm), by its `width`, `height` and `door`, marked with its `ref`; with
  no `level`, on every storey it has a partition on. `door=no` is a passage: a notch in the wall's foot, so the wall still bounds the rooms.
  One on the outer wall is the shell's.
- **Windows** (`windows`, true): a node with `window` (not `no`, nor `skylight`, which is in a roof; one that is an entrance too is a door), as the
  OSM Simple 3D Editor maps them, on each of its storeys (the ground's where it says none), in the straight wall it is on (400 mm) that stands
  at its height: the building's outer walls, any wall that belongs to no other building, or a partition. By `window:width` (else `width`, else 1000 mm), `window:height` (else `height`,
  else half a storey) and `window:breast`, its sill over the storey's floor (else three tenths of a storey); it stops at the wall's top and stands
  50 mm off its ends. A `window:shape` or `window:top:shape` that isn't a rectangle is made one, with a note, and one that would overlap
  a door or another window is left out, with a note. A building with windows mapped and no rooms gets its levels, its shell and them.
- **Rooms**, one for each room, corridor and area on each storey: `name`, else what `room` says, else stairs or what it is; its number is
  its `ref` where no room has it. `OSM Room` keeps `room`, `OSM Id` the way.

All but levels and separation lines carry `OSM Floor Plan`, the building's id: a second run is refused, unless `replace` takes them away
first (your own changes to them too). Not made: stairs, elevators and ramps themselves (their rooms are), a window's shape, panes and material, floors with holes at
stairs, the `height` of a room or a wall, gaps between rooms drawn apart (each gets its wall), and curved walls (they come as straight pieces).

## Checking it

`bimcraft-cli run --cmd 'location {"name": "Internal", "crs": "EPSG:32723", "latitude": ..., "longitude": ...}' --cmd 'import_osm {"path": "block.json"}' --save /tmp/block.ifc` and `python
ci/validate_ifc.py /tmp/block.ifc`; masses export as `IfcBuildingElementProxy`. Look at the plan PNG (`--save x.png`).

Fetching a box from Overpass instead of a file is `fetch_osm` ([geofetch](geofetch.md)), which runs this import on what it fetches.

## Not yet

Doors mapped as ways, stairs from indoor data, windows a building's own tags describe (`window:count`), steps and ramps at entrances, which way a door swings, and moving the doors when the mass moves
(`update_by_face` leaves them). Roads, water and land use (a CAD-style drawing with layers is the likely route: the CAD import holds thousands of polylines as one
element with layer visibility); GeoJSON; and a shell for a whole district in one go (a pitched roof is laid out
again by every check after it, so thousands would slow every edit: a cache of roof faces would come first).
