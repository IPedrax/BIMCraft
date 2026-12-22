# Irrigation

Irrigation, on a tab of its own beside Site, built on [routing](routing.md): pipes laid under the ground, drip lines that give water along
their length, sprinklers and valves. Its plan, in four steps, is I-1 to I-4: this page grows with each. What is here
is I-1, the categories and the pipes.

## The categories

- **Irrigation Pipe** (`irrigationpipe`, `Element::IrrigationPipe`): a run of its own category, Revit-style, that is a
  pipe to the routing engine (`routing::Carrier::of("irrigationpipe")` is `Pipe`). It takes pipes' segments, sizes,
  routing preferences and fittings, the solver joins it like any pipe, and a pipe and an irrigation pipe that meet are one
  network. Its own Visibility/Graphics and Object Styles row, schedule category (with Depth, Drip Rate and Flow) and
  classification words. IFC writes it as `IfcPipeSegment` of the predefined type USERDEFINED and the object type
  `IRRIGATION`.
- **Irrigation Sprinkler** (`irrigationsprinkler`, `family::Category::IrrigationSprinkler`): its kinds are `spray`,
  `rotor`, `impact`, `bubbler` and `drip_emitter`. IFC4 has no irrigation head: it writes one as an `IfcFlowTerminal` (a
  class with no predefined type) of the object type `IrrigationSprinkler`, which reads back as one. Its families and
  their arc and radius come in I-2.
- **Irrigation Valve** (`irrigationvalve`, `family::Category::IrrigationValve`): kinds `zone_valve` (ISOLATING),
  `master_valve` (SAFETYCUTOFF), `valve_box` (USERDEFINED), `quick_coupler` (DRAWOFFCOCK) and `backflow` (DOUBLECHECK),
  written as `IfcValve` of the object type `IrrigationValve`, so it reads back apart from a pipe accessory. A network goes
  through one, as through a pipe accessory (`Category::fitting_of`). Its families, valve boxes and zones come in I-3.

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
and `Rise` instance lengths (I-2 sets sprinklers on it).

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

## The desktop

The Irrigation tab holds **Irrigation Pipe** (IP; `site/irrigation.rs`). Its Options Bar adds **Follow Ground** (on by
default) and **Depth**: a pipe drawn over a toposolid follows it at that depth from its first click's ground; where no
ground lies under the first click, it is laid at the offset as a pipe is. The run tool's Size and the rest of its
Options Bar are a pipe's. It follows the ground in every view it is drawn in: a plan, a section or an elevation, and the 3D
view (`Draft::following`), by the plan line of the points clicked; two points straight over one another make a riser, at
the heights drawn. One started on another pipe goes on at that pipe's depth, whatever the Depth box says, so they meet.

Properties lists **Depth Below Ground** (blank: at its offsets, which freezes it), and a drip line's rate and flow. An
irrigation pipe has no slope arrow.

Its tests: `irrigation/tests.rs`, with an oracle that edits a garden at random and holds every kept thing (ports, tile index,
fittings, plan, scene, boxes) to the same made whole; `ui-egui/src/tests/irrigation.rs`.

## Not yet

- I-2: sprinkler families, head types, hosting on a toposolid or a floor, coverage, the irrigation symbols.
- I-3: sources (a pump's or a mains tap's connector), zone and master valves, valve boxes, zones, each line's count of
  sprinklers and its flow, the checks, sizing, colour coding.
- I-4: the sprinkler, valve and zone schedules, run times from the plants' water need, the Check dialog.
