# Irrigation

Irrigation, on a tab of its own beside Site, built on [routing](routing.md): pipes laid under the ground, drip lines that give water along
their length, sprinklers and valves. Its plan, in four steps, is I-1 to I-4: this page grows with each. What is here
is I-1, the categories and the pipes, I-2, the sprinklers, I-3, the sources, the valves and the zones, and I-4, the schedules and
the run times.

## The categories

- **Irrigation Pipe** (`irrigationpipe`, `Element::IrrigationPipe`): a run of its own category, Revit-style, that is a
  pipe to the routing engine (`routing::Carrier::of("irrigationpipe")` is `Pipe`). It takes pipes' segments, sizes,
  routing preferences and fittings, the solver joins it like any pipe, and a pipe and an irrigation pipe that meet are one
  network. Its own Visibility/Graphics and Object Styles row, schedule category (with Depth, Drip Rate and Flow) and
  classification words. IFC writes it as `IfcPipeSegment` of the predefined type USERDEFINED and the object type
  `IRRIGATION`.
- **Irrigation Sprinkler** (`irrigationsprinkler`, `family::Category::IrrigationSprinkler`): its kinds are `spray`,
  `rotor`, `impact`, `bubbler` and `drip_emitter`. IFC4 has no irrigation head: it writes one as an `IfcFlowTerminal` (a
  class with no predefined type) of the object type `IrrigationSprinkler`, which reads back as one. Its families, their
  arc and radius: [Sprinklers](#sprinklers).
- **Irrigation Valve** (`irrigationvalve`, `family::Category::IrrigationValve`): kinds `zone_valve` (ISOLATING),
  `master_valve` (SAFETYCUTOFF), `valve_box` (USERDEFINED), `quick_coupler` (DRAWOFFCOCK) and `backflow` (DOUBLECHECK),
  written as `IfcValve` of the object type `IrrigationValve`, so it reads back apart from a pipe accessory. A network goes
  through one, as through a pipe accessory (`Category::fitting_of`). Its families, valve boxes and zones: [Valves and zones](#sources-valves-and-zones).

The command is `irrigation_pipe` (shortcut IP), as `pipe` lays pipes: a chain of points, a type, a size, a system.

### Starter types and fittings

A new project has, in the irrigation pipe category ([`routing::starters::run_types`]):

- **PE Irrigation**: the PE 100 SDR 11 segment (ISO 4427) with the irrigation fittings. The pipe category's PE type is
  now **PE Water**.
- **PVC Irrigation Main**: PVC soldável (NBR 5648) with a pipe's fittings.
- **Drip Line 16 mm** and **Drip Line 20 mm**: one for each row of the irrigation code's `drip_lines` (below), of the
  `PE Drip Tubing` segment (`plumbing/iso-pipes.json`, makers' practice, flexible).

The irrigation fittings are BIMCraft's own drawings in `routing/starters.rs`, keeping the fitting contract: **Insert
Elbow** (short radius, ratio 1.0), **Insert Tee**, **Irrigation End Cap** and **Irrigation Saddle Tap**. **Swing Joint
Riser** keeps no contract, so the solver never places one: it goes from a lateral's side up to a sprinkler, its `Offset`
and `Rise` instance lengths.

## Following the ground

`Run::follow` (`irrigation::Follow {host, depth}`) lays an irrigation pipe (or a pipe) under the top of toposolid `host`:
`depth` mm from the ground down to the pipe's centre line, 0 to 5000, so pipes of any size at one depth meet (the cover
over a pipe is that less half its diameter). Only its plan line is stored; its heights are worked out
from the ground every time and never stored, so `offset` and `end_offset` are not read, and editing the ground moves it.

- **Its ends** (`follow::ends`) are the ground's height there less the depth: what `Model::run_geom`
  gives, so the ports index, the graph and the solver see the joints where they are.
- **Its body** (`follow::line`) breaks at every crossing of an edge of the ground's top (`site::ground::Ground::breaks`),
  so it follows the folds: the 3D view draws one tube along it, mitred at each fold, hollow at Fine and with its type's
  insulation (`routing::shape::tube_along`, along `follow::path`: the line cut back to its fittings); IFC writes a disk
  swept along each stretch (`IfcSweptDiskSolid`, one representation); and its length
  (`routing::fitting::cut_length`, `element_json`'s `length` and `centre_line_length`) runs along the ground.
- **Its joints** are on that line, not on the straight one between its ends: a port points along the first or the last
  stretch (`follow::ways`), a lateral's end on its side is found on it (`follow::place`), parts it there and takes a tee
  that lies on the slope, the network measures along it, and a pointer catches it where it lies. A tee where the ground
  folds has no two ends in line, and is warned of: move the lateral off the fold.
- **Its ground is kept** (`Derived::ground`) by the toposolids and the levels it is made of, as they are: every height
  of every pipe asks for it.
- **Kept after the ground moves.** A command that edits a toposolid touches no pipe: the ports index brought up to date by
  what changed (`Ports::updated`), the joints it dirtied (`routing::ports::dirty`) and the fittings the solver finds
  (`solve::keep`) all add the runs that follow the ground (`follow::followers`) whenever a toposolid changed or something
  was deleted, so their fittings move with the ground. So do the tile index of the runs (`walls::Index::updated`), the 3D
  scene brought up to date, a plan drawn again and the check of what an edit touched; its box (`bounds.rs`) is keyed by
  its line.
- **In plan** it shows as its ground does, however deep it lies under the view range's depth, until its ground stands over
  the range's top. The lookup keeps no heights for it, so a plan always asks (`derived::banding`).
  Its fittings show with it at any depth (`follow::fits`).
  Where two cross, the lower one is broken by their heights there, along the ground (`SeenRun::z`).
- **In a section** the ground's layers are painted over what the line cuts, so the pipes and fittings laid in it, cut there
  (of any carrier), are drawn again over them (`section_in`).
- **It points at its ground** (`Element::refs`): a copy or a group carries the pointer. The ground can't be deleted from
  under it: delete both, or freeze the pipe first.
- **Checked** (`follow::check`, from `Model::check`): the depth in range; the host a toposolid of the project; and the
  ground under every point of the line (each break and the middle of each stretch): "it leaves its ground at (x, y)".
- **Folds it can't take** (`follow::warnings`, in `inspect`'s warnings): where its line turns by more than its segment
  bends over the shorter stretch on either side (`Segment::flexible` times the outside diameter is the least radius), or
  at all for a rigid segment. Laying it across a sharper fold splits nothing: the warning says to split the pipe there,
  so a fitting takes the fold.
- **Freezing.** `modify {id, follow: null}` keeps it where it stands: its offsets become the heights it stood at.
  `modify {id, follow: {host, depth}}` lays it again; `modify {id, follow_depth}` changes the depth alone, null freezing
  it (`slope` refuses one that follows), and lays a pipe that follows nothing under the ground beneath its start.

The host may be given as an id or a GUID; it is stored as the GUID. `follow::host_at(m, q)` is the ground under a point,
a sub-division's own ground for one on a sub-division: what the desktop's tool follows.

## Drip lines

An irrigation pipe type with `drip` (`irrigation::Drip {flow_l_h_per_m, spacing_mm?, pressure_kpa?}`) is a drip line:
each metre of its runs gives that much water. A run's own `drip` (L/h a metre) overrides its type's; only a drip line
takes one. `element_json` gives a drip line's `drip_l_h_per_m` and `flow_l_min`: its cut length in metres times its
rate, over 60 (`drip::flow_l_min`).

A plan draws a drip line as one dotted line at every detail level, in the subcategory **Drip Line** (`dripline`), except
where the cut plane passes through it.

The rates of the starter drip lines are the irrigation code's (`plumbing/irrigation.json`, section `drip_lines`: a row's
segment and size, its emitters' flow and spacing, their pressure), never numbers in the code: a metre gives the emitters'
flow over their spacing (`DripLine::rate`). They are makers' practice, unchecked against a document. A project makes its
own with `type {category: irrigationpipe, name, width, round: true, drip: {flow_l_h_per_m}}`.

## Sprinklers

A sprinkler is a component of an Irrigation Sprinkler family with a `Radius` and an `Arc` (`irrigation/head.rs`, which looks
its parameters up by their English names, as a plant's are).

- **Its instance parameters**: `Radius` (mm; 0 is its type's greatest), `Arc` (degrees), `Start Angle` (degrees
  counter-clockwise from the component's x; the arc goes on counter-clockwise, and a mirrored one's runs the other way),
  `Nozzle Flow` (L/min; 0 takes the type's) and `Popup Height`.
- **Its type parameters**: `Minimum Radius` and `Maximum Radius`, `Minimum Arc` and `Maximum Arc`, `Flow at Minimum Radius` and
  `Flow at Maximum Radius` (a full circle's), `Operating Pressure` and `Connection Size`.
- **Its flow** (`Head::flow_l_min`) goes by the square of its throw between the type's two flows, and in proportion to its arc,
  so heads of one type give water at one rate whatever they are set to. `element_json` has `kind`, `radius`, `arc`,
  `start_angle`, `flow_l_min`, `precip_mm_h` (its flow over its arc's share of the square of its throw: heads set head to head) and `pressure_kpa`.
- **Checked** (`head::check_component`, from `Model::check`): a throw or an arc outside the type's range is refused, naming it.

The starter families (`irrigation/starters.rs`) are Spray Sprinkler, Rotor Sprinkler, Impact Sprinkler, Bubbler and Drip
Emitter, with a type for each row of the irrigation code's `sprinkler_heads`, whose notes say where its numbers are from; no
maker's table is copied. Each is work plane-based, its body in the ground and its nozzle over it, and takes one irrigation
pipe at the bottom of the body.

`sprinkler {at, kind?, family?, type?, radius?, arc?, start_angle?, flow?, popup?, host?}` (SK) places one. It stands on the top
of the toposolid or the floor under it ([hosting](families.md#where-the-code-lives)) and follows it when that is edited; where
nothing lies under it, it stands on the level.

### Coverage

`coverage {on? | boundary?, ids?}` (`irrigation/coverage.rs`) says how well heads water a toposolid, a floor, a planting area or
a boundary: the area covered, the dry patches (a point in each and its area), whether each head's throw reaches another (head to
head), and the water over the whole, mm an hour. It is read on a grid of at most 40,000 points, no finer than 50 mm, which the
reply gives as `read_every_mm`; a patch of under four points is left out. A throw is a flat sector: slopes, wind and walls in
its way are not counted.

### Symbols

A plan draws a head, and a valve, by its kind at a size on paper (`irrigation/symbol.rs`; the sizes are the irrigation code's
`irrigation_symbols`), unless its family has symbols of its own. The shapes are BIMCraft's own:

| Kind | Symbol |
|---|---|
| `spray` | the part of a circle it waters, with a dot at the head |
| `rotor` | a circle with a solid arrowhead, the way its arc faces |
| `impact` | a circle crossed |
| `bubbler` | a square with a dot |
| `drip_emitter` | a dot |
| `zone_valve` | a bow tie in a circle, a stub at its inlet and an arrow out at its outlet |
| `master_valve` | a bow tie in a square, one half solid, with the same stub and arrow |
| `valve_box` | a box with a numbered column for each valve in it, at a size of its own ([valve boxes](#valve-boxes)) |
| `quick_coupler` | a triangle |
| `backflow` | a rectangle with an arrow the way the water goes, a stub on each side |

A valve's symbol is larger on paper than the valve, so its connectors lie inside it. A pipe tool over the symbol lands on the
connector of the side it is on (`symbol::connector_under`, through `snap`), which is what the stubs are for.

There is no one standard: cities and makers each print their own legend. What the kinds have in common was read from
[Vancouver's park standard drawings](https://vancouver.ca/files/cov/park-development-standard-drawings-9-00-irrigation.pdf),
[San Diego's standard drawings](https://www.sandiego.gov/sites/default/files/legacy/publicworks/pdf/edocref/stddraw06/06irrigation.pdf),
[Caltrans's plans manual](https://dot.ca.gov/-/media/dot-media/programs/design/documents/cadd/ppm-text-ch2-sect2-22-a11y.pdf) and
[Rain Bird's note on irrigation plans](https://rainbird.com/sites/default/files/media/documents/2018-08/SpecNews_IrrigationDesignTip_IrrigationPlan.pdf).

A head's throw is drawn to scale round its symbol in the subcategory **Throw** (`irrigationthrow`), and a hatch over what it
wets in **Coverage** (`irrigationcoverage`), hidden unless a view shows it. All heads' hatches lie on one lattice, so where two
overlap they darken.

## Sources, valves and zones

What water goes where is worked out on the pipes' graph and never stored (`irrigation/zones.rs`, `Model::irrigation()`, kept
until the elements, types, codes or families change).

- **A source** is a component with a pipe connector whose flow is `out`, of the irrigation or the cold water domain
  (`zones::is_source`): the starter **Irrigation Pump** (`IfcPump`) and **Mains Tap**, or a family of the project's. What it
  gives is its instance parameters `Available Flow` (L/min) and `Available Pressure` (kPa); 0 is not said, and what needs it
  isn't checked.
- **The valves** (`starters::valves`), DN 20 to 63: **Zone Valve**, **Master Valve**, **Backflow Preventer**, with an inlet and an outlet;
  **Valve Box** ([below](#valve-boxes)); **Quick Coupler**. Each stands on the ground with its connectors `Pipe Depth`
  straight under it, so on a slope it stays on its pipe.
- **`valve {at, kind?, zone?, size?, depth?, angle?, reversed?}`** (VI) places one. On an irrigation pipe, one that water goes through
  parts it: the pipe's own part ends at its inlet and a second begins at its outlet, it takes the pipe's size and depth, and it
  faces the way its source sends the water, or the way the pipe was drawn; `reversed` turns it round. A run a command parts drags
  nothing it was joined to (`solve::follow_moved`).
- **What stands over a pipe is joined to it** by a swing joint (`irrigation/stands.rs`): a head, a quick coupler, a valve box or a
  source whose connector is within 50 mm of the pipe's wall in plan and 1.5 m in height. The graph and Show Disconnects take it as
  standing at its foot on the pipe, the nearest one's. Nothing is stored and no pipe is parted, so a head stays joined while the
  ground moves and is not when it is moved off. The joint itself is neither drawn nor counted yet.
- **A zone** is what is fed through a zone valve, up to the next; its name is the valve's `Zone`, else `Zone` and the valve's
  id. A master valve's are the zone valves after it. Zone valves standing in a valve box, with no pipe at their inlets, take their water from
  the box's inlet, its manifold. Water is walked from every source at once, each place by its shortest way, and through a valve from
  inlet to outlet alone; what no source reaches is walked from its valves, so a zone drawn before its source has its heads.
- **What a pipe carries** (`element_json`'s `sprinklers`, `flow_l_min`, `zone`): in a zone, all the heads and drip lines after it.
  Before the valves, the greatest zone's after it, since zones water one at a time.

### Valve boxes

A valve box holds zone valves, numbered from 1 at its inlet's end (`irrigation/boxes.rs`). The valves are components of their own,
each with its zone, its size and its outlet; each says which box it is in and its number there (`Component::in_box`).

- **How many, how laid out, how deep** are the box's own instance parameters: `Valves` (0 to 100), `Branching` and `Box Depth`. Its
  type is only its size, `Length` and `Width`. `Valves` changed adds valves, or deletes the last ones with their zones; a valve placed in
  the box or taken out changes `Valves`. `boxes::keep` does both after every command, and puts each valve in its place.
- **In a row**, every outlet is out of one long side. **Branching**, they stand in pairs back to back on a manifold down the middle,
  the odd numbers out of that side and the even ones out of the other.
- **`valve {kind: "valve_box", zones: 3, branching?, box_depth?}`** places the box with that many, called the next free `Zone 1`,
  `Zone 2`…; `zones` also takes the names. Unless `type` says, the box is the smallest type they fit in.
- **Too small a box is a warning, not an error.** The valves stand closer together, and the project's warnings, Irrigation Check
  (`box_tight`), the reply and the Options Bar say what is short: its length, by the plumbing code's `irrigation_limits.valve_space_mm` for each
  valve or pair, its width, or its depth under its pipes.
- **A zone valve placed in a box**, or on its symbol, is the box's next, turned and as deep as the box says. One moved out of it by itself leaves it.
- **The box takes its valves along**: moved, turned, copied, pasted, resized or deleted, and the ends of the pipes joined to it and to
  them. A copy's zones get names of their own.
- **Loops.** Every valve is fed by the box's inlet; each zone's pipe is drawn from its own numbered outlet.
- **In plan** the box is a symbol with a size of its own (`symbol::Sign`): each valve has a column wide enough to read at the view's
  scale, however small the box. Where that is larger than the box, it is lettered "Not to scale". It is opaque and drawn over the
  pipes, and each valve's line ends over its real outlet, where its pipe comes out. Each valve is in its zone's colour.
- **In 3D** it is its real size: walls, a manifold and a lid; the yes/no parameter `Lid`, off, shows the valves inside. A project
  made before keeps the box family it has, whose type says how many valves each of its boxes has and which has no `Branching` or `Box Depth`.

**`irrigation_check`** (`irrigation/check.rs`) gives each zone's heads, drip line, flow and what its source gives, `max_sprinklers` (how
many of its heads, at their mean flow, the source can run at once), its fastest pipe and its worst head's pressure. Its faults: `over_source_flow`,
`no_source`, `empty_zone`, `mixed_heads` (sprays and rotors in one zone water at different rates), `low_pressure`, `too_fast`,
`unconnected`, `no_valve`, `master_feeds_sprinklers`, `zones_joined`, `backwards`, `box_tight`. Pressure falls by Hazen-Williams with
the segment's C and bore, and by the height climbed; what valves and fittings lose is not counted, and the reply says so.

**`irrigation_size {ids?, zone?, max_velocity?, apply?}`** gives each pipe the smallest size of its type that carries its flow within
the code's limit (`irrigation_limits`, 1.5 m/s: 5 ft/s in PVC, Texas A&M AgriLife); `apply` sets them and the fittings follow.

### In colours

`graphics {view, irrigation_colors: zone|valve|size|flow|system}` (`irrigation/colours.rs`) draws a view's pipes, their fittings, its
heads and its valves in a colour for each zone, for each valve they are after, for each size, or for each of five steps of flow, in 2D
and 3D. It lies under the view's Visibility/Graphics, filters and overrides, over the systems' colours. A pipe with none is grey.
`legend {view, at, kind: irrigation_colors}` lists them; it changes with the view's setting, and `refresh_table` lists the zones again
after an edit.

## Run times

**`irrigation_schedule {weekly_mm?, eto_mm_week?, soil?, days_per_week?, zone?}`** (`irrigation/runtime.rs`) says how long each zone
waters: `minutes_week` is the depth its ground needs in a week over the depth an hour of it gives. Nothing is stored.

- **What it wets** (`area_m2`): the ground its sprinklers throw over, once where throws overlap, and the planting areas its drip lines
  run through (the middle of any third of one in the area), read on a grid of at most 40,000 points. A drip line through no planting
  area waters ground of no known size: the zone has no run time, and `why` says so.
- **What it gives** (`precip_mm_h`): its flow over that ground.
- **What it needs** (`need_mm_week`, `need_by`): `given`, the `weekly_mm` asked for; else `plants`, the mean of what is planted
  there, weighed by the ground each takes: a plant's canopy, an area's share of its mix. A plant needs its own Water per Week, else its
  Water Need's share of the evapotranspiration; one that says neither is left out. Else `lawn`. A placed plant is in a zone when its
  place is; a planting area when a corner of it, or a sprinkler of the zone, is, or a drip line of the zone runs through it.
- **Cycles**, with a `soil`: ground takes in water no faster than its soil does, so each hour a zone waters only as long as gives that
  much. `cycles` is how many a day and how long each is.
- **The numbers** are the irrigation code's `irrigation_water`: the evapotranspiration (28 mm a week, a mild growing season's, unchecked:
  a project sets its climate's), a lawn's share (0.8, a cool-season lawn's), the plants' by water need (the middle of WUCOLS's ranges),
  and the soils' intake (University of California, citing the Soil Conservation Service). Its notes say where each is from.
- **Not counted**: rain, wind and uneven watering (the reply says so). A controller's program is the user's to round.

## Schedules

- **Irrigation Sprinklers** (`irrigationsprinkler`): Zone, Radius, Arc, Flow, Precipitation Rate, Pressure, Host.
- **Irrigation Valves** (`irrigationvalve`): Zone, Valve Box, Master Valve, Sprinklers, Flow.
- **Irrigation Pipes** (`irrigationpipe`): a pipe's fields, with Depth, Drip Rate, Flow, Sprinklers and Zone.
- **Irrigation Zones** (`irrigationzone`, a schedule's category alone): a row for each zone valve: Zone, Valve, Sprinklers, Drip Length,
  Flow, Area, Precipitation Rate, Water per Week, Run Time per Week (minutes, at the code's evapotranspiration), Water Need Total
  (litres a week), Valve Box, Master Valve, Source, Plants. A row picks its valve.

What can't be worked out is blank in them, not 0.

## The desktop

The Irrigation tab holds **Irrigation Pipe** (IP; `site/irrigation.rs`). Its Options Bar adds **Follow Ground** (on by
default) and **Depth**: a pipe drawn over a toposolid follows it at that depth from its first click's ground; where no
ground lies under the first click, it is laid at the offset as a pipe is. The run tool's Size and the rest of its
Options Bar are a pipe's. It follows the ground in every view it is drawn in: a plan, a section or an elevation, and the 3D
view (`Draft::following`), by the plan line of the points clicked; two points straight over one another make a riser, at
the heights drawn. One started on another pipe goes on at that pipe's depth, whatever the Depth box says, so they meet.

**Sprinkler** (SK) is the Component tool placing a head, its list holding every sprinkler type of the project. Its Options Bar has
the type, **Radius** (blank: the type's greatest), **Arc** (blank: the full circle) and **Start Angle**; Space turns the arc a
quarter turn. In a plan it stands on what is under the click, in the 3D view on the face clicked. **Show Coverage** hatches what
the heads water in the view on screen.

The **Zones** panel: **Water Source**, a list of the pumps and taps, placed with the Component tool; **Irrigation Valve** (VI), the
Component tool placing a valve through `valve`, its Options Bar the family, **Size** (As Its Pipe unless one is picked), **Zone** and
**Depth**, for a valve box also **Valves**, **Layout** (In a Row or Branching) and **Box Depth** (Size, To Hold Its Valves unless one is picked). A valve box selected has the same three there, with the size it is built at and what doesn't fit; **Irrigation Colors**, what the view on screen is coloured by, and its **Colors Legend**, placed by a click; and **Irrigation Check**
(`site/irrigation_check.rs`), a row for each zone with its sprinklers, its flow and what its source gives, its run time a week (in cycles, once a
soil is picked) and whether it passes, and the warnings under them. A zone clicked is selected, its valve, sprinklers and
pipes, and Show selects what a warning is about; both bring the view there: the plan or the 3D view on screen, from any other view the plan of
its level (`BimApp::go_to`). A valve selected shows its connectors, to draw its pipes from
([routing](routing.md#connectors-of-a-component)); **Zone Schedule** opens the project's schedule of its zones, made the first time.

Properties lists **Depth Below Ground** (blank: at its offsets, which freezes it), and a drip line's rate and flow. An
irrigation pipe has no slope arrow.

Its tests: `irrigation/tests.rs`, with an oracle that edits a garden at random and holds every kept thing (ports, tile index,
fittings, plan, scene, boxes) to the same made whole; `ui-egui/src/tests/irrigation.rs`.

## Not yet

- A sprinkler assigned to a valve without a pipe: a zone is what the pipes join.
- Grips on a sprinkler's arc, and a legend of the irrigation symbols.
- The swing joints under heads, drawn and counted; what valves and fittings lose of the pressure.
- A controller's programs: start times, and which zones water on which days.
