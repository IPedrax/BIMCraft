# Routing

What pipes, ducts, cable trays and conduits share: the sizes they come in, the systems they belong to, the routing
preference a type carries, and the ports where they meet. It is the engine that fittings (elbows, tees, wyes, crosses,
transitions, caps, taps) are placed with, after every command, and that auto-routing will search with. The code is
`crates/core/src/routing/`. Pipes, ducts, trays and conduits stay `Run`s (`model.rs`); routing is what they have in common.

The plan, its packages and what is still to come: `~/BIMCraft-flash/plans/routing-execution-plan.md` (R-1 to R-9, then
irrigation on top: [irrigation](irrigation.md), whose irrigation pipes are pipes of a category of their own,
`Carrier::of("irrigationpipe")` being `Pipe`).

## Carriers

`routing::Carrier` is one of `pipe`, `duct`, `cabletray` and `conduit`, the run categories that route. Each has a discipline
whose code defines its segments and systems: plumbing for pipes, mechanical for ducts, electrical for trays and conduits (as
Revit's Mechanical and Electrical Settings hold them). Beams, wires and the other runs don't route.

## Segments and systems: in the Building Codes window

A **segment** is a material and class of run with the sizes it comes in (`routing::Segment`):

- a round one lists rows of a nominal size (`dn`) with its inside and outside diameters (`inner`, `outer`) and a label;
- a rectangular one (a duct, a tray) lists the widths and depths it is made in, any of the one by any of the other;
- it may say its roughness, its Hazen-Williams coefficient, and, for PE or PEX, that it is `flexible`: the least radius it
  bends round, over its outside diameter, so the solver bends it without a fitting.

A **system** (`routing::SystemDef`) is a name with its classification (`cold`, `waste`, `irrigation`, `supply_air`,
`power`… the carrier's list, `Carrier::classifications`), an abbreviation and a colour. A run's `system` names one; an old
file's free text is still read as it was.

Both are **sections of the building codes**, catalogues of entries by name (see [building codes](building-codes.md#catalogues-routings-segments-and-systems)):
the chosen code adds its own to BIMCraft's, a project changes or adds one with `building_code`, and the Building Codes
window edits them like any rule, with their sources. Plumbing > **Pipe Settings** and Electrical > **Cable Tray & Conduit
Settings** open the window on them. `Model::segments(carrier)` and `Model::systems(carrier)` read them, kept until the
codes change.

In the window a catalogue has its own bar: a name typed and **Add Segment** (or **Add System**) makes a new entry, blank
for a segment (round for a pipe or conduit, else in the shape of the one picked) and of the carrier's first classification
for a system; **Duplicate** copies the one picked under the name typed or the next free one ("PE 100 SDR 11 2"), **Rename**
and **Delete** act on it. An entry a code holds that the project deletes is null among the project's rules, so it stays away,
and is listed under the table with **Restore**; one only the project had is simply gone (`ui-egui/src/codes/catalog.rs`). A
segment's row shows "9 sizes, 20–110" or "8 widths × 5 depths" and opens its table, its lists of plain values side by side
as columns; a carrier's systems are one table of name, classification, abbreviation and a colour picker. Any rule named
`colour` in the window is a colour picker.

Cold water (`water_size`) is sized in a segment too: the plumbing code's Cold Water names it (`segment`, picked from the
round pipe segments; PVC soldável by default), and its sizes, roughness and fittings' equivalent lengths
(`Segment::equivalent_lengths`, a row per `dn`) are the segment's. In earlier builds Cold Water held them itself; `migrate`
leaves a project's old changes to them behind.

What BIMCraft ships, each row with its source (the numbers are data, never code):

| Section | Code file | Segments |
|---|---|---|
| `pipe_segments` | `plumbing/iso-pipes.json` | PE 100 SDR 11 and SDR 17 (ISO 4427), copper R250 (EN 1057), steel medium series (EN 10255), PVC soldável (NBR 5648, with its fittings' equivalent lengths), PVC-U SN4 sewer DN 110 to 400 (EN 1401-1) |
| `pipe_systems` | `plumbing/generic.json` | cold and hot water, return, sanitary, vent, storm, gas, fire, irrigation, hydronic |
| `duct_segments` | `mechanical/en-ducts.json` | galvanised steel round (EN 1506) and rectangular (EN 1505) |
| `duct_systems` | `mechanical/generic.json` | supply, return, exhaust and outside air |
| `cable_tray_segments` | `electrical/generic.json` | ladder and perforated trays (makers' practice, forgiving) |
| `conduit_segments` | `electrical/nbr-5410.json` | rigid PVC, threaded and solvent-weld (the Wavin sheet `conduit_fill` cites) |
| `cable_tray_systems`, `conduit_systems` | `electrical/generic.json` | power, lighting, data, control, emergency |

### Systems and their colours

A run's **system is its type's** (`RunType::system`, FORMAT 36): a pipe, duct, cable tray or conduit type names one of its
carrier's systems in the codes, in Type Properties > System Type or `type {category, name, system}`, and its runs are of it
(`Model::run_system`). Setting it takes any system of their own off the type's runs. `pipe {system}` and an import may still
name a run's own, kept only where it isn't its type's; Properties has no row for it. A fitting is of the first of its runs'
system that names one.

They are **drawn in the system's colour**: lines and hatches in plans and sections, their solids in 3D
(`Model::system_colour`). The colour is laid under everything a view says, so Visibility/Graphics, a filter, an element's
override and a halftone win (`render::system_colours` runs before `Look::dress`). Where a view draws lines alone,
hidden line, wireframe and what a section sees past its line, their edges take it too (`Tri::edge`); shaded, edges stay dark. Slope arrows and insulation keep their own
colour, and a system without a `colour` leaves its runs as their material has them.

## Sizes and routing preferences

A run type may carry a **routing preference** (`RunType::routing`, `routing::RoutingPreference`), as a Revit pipe type does:
the segments its runs take sizes from, each over a range of nominal sizes (`{segment, min?, max?}`), and the groups of
fitting rules (elbow, junction, cross, transition, union, cap, tap), each tried in order, the first that fits winning. A
run of such a type has a **size of its own** (`Run::size`): a nominal size (`{dn}`) or `{width, depth}`. FORMAT 22 holds it.

- `type {category: pipe, name, routing: {segments: [{segment: "PE 100 SDR 11"}]}}` makes one; a new routed type's own
  `width` is its first segment's smallest size. `routing: null` takes it away.
- `pipe`, `duct`, `cable_tray` and `conduit` take `size` (a number is a nominal size); `modify {id, size}` changes it, and
  null gives the run back its type's.
- A size no segment of the type lists is refused, and the error lists those it does. Two round segments over one size are
  refused (`overlap`), as is a segment the codes don't define.
- `Model::run_section(run, type)` is a run's section: its size's outside diameter (and its inside one) from the segment, else
  the type's, as before. `runs::Geom::of` reads it, so plans, 3D, IFC, schedules and quantities draw what the run is.
  `Model::run_type_reach(type)` is the largest a run of the type may be, for searches round it.

A type without a preference keeps today's meaning, one size, `width` its outside diameter, so every old file and import
reads the same.

**Every type starts with the standard fittings.** The types a new project has, and each one `type` makes, carry a preference
with every standard fitting of the carrier for its shape (`starters::standard`), over no segment where the type is one size.
`routing: "standard"` gives them to a type that has none, loading the families it needs, as the Standard Fittings button of
Routing Preferences does; `routing: null` makes or leaves a type without. A project opened from a file keeps its types as
they are.

### Insulation

A pipe or a duct type may be **insulated** (`RunType::insulation`): a thickness (up to 1,000 mm) and a material of the library, in
Type Properties or `type {insulation: {thickness, material?}}`, null for none. It is a shell round the run and round its
fittings, as thick as the thickest of a fitting's runs (`routing/shape.rs`): see-through in 3D without a material, else the
material's; a faint line each side in plan wherever the run is drawn double. It has a subcategory of its own to hide
(`pipeinsulation`, `ductinsulation`), and schedules have Insulation Thickness and Insulation Material. The run's size, its
fittings and its clashes with other things are the bare run's.

## Ports and dirty joints: every edit costs what is near it

Routing runs after every command (R-4 places fittings there), so it never walks the model:

- `Model::ports()` (`routing::ports::Ports`) holds every port, a routed run's end with the direction out of it and a
  component's connector of a carrier (a fitting's, an accessory's, a fixture's: `End::Connector(i)`, the way it faces),
  by cell of a millimetre grid in buckets behind `Arc`s, and each element's own by chunk of ids. It is kept with the model
  in `derived.rs`, keyed by the elements' state and the identities of the types, the codes and the families (a family's
  connectors are its components' ports), and a command's copy brings its parent's up to date by the ids it touched
  (`Ports::updated`). A level among them, or other types, codes or families, makes it again. Under `cfg(test)` every one
  is held to the ports made of every element.
- `routing::ports::dirty(before, after)` is the joints an edit touched: those at the ports, before and after, of what it
  changed, each once, with the ports there now. None when it can't say (types, codes or levels changed, or more than
  `MAX_DIRTY` joints), and what reads it then works over everything. `all_joints(m)` is the whole model's, what a whole
  solve starts from and what tests hold `dirty` to.
- `dirty_joints_cost_the_same_however_big_the_building` counts the work of moving one pipe among 100 and among 2,000: the
  same, and the ports are never made again.

## Shaped connectors and the fitting categories

A family's connector (`family::Connector`) may be a `duct`'s, a `tray`'s (a cable tray's) or a `conduit`'s as well as a
`pipe`'s; `ConnectorKind::carrier` says whose run it joins. A duct's or a tray's has a `shape`: `round` (the default,
sized by `size`, its diameter), `rect` or `oval` (sized by `width` and `depth`, numbers or formulas as `size` is); a
pipe's and a conduit's are round and take no shape. Each needs `at` and `direction`, as a pipe's does.

A routed connector's section (`ConnectorValues::section`, `family/connector_section.rs`) is the outline of what joins
it, at its full size in the plane square to its `direction`. Its width lies level across that direction and its depth
square to both, so it is up for a connector facing level. A connector facing straight up or down has its width along the
family's x. An oval is a flat oval: two half circles of the smaller side, joined by straights. The Family Editor draws the
outline with the connector's symbol and arrow in every view: a plan shows a level connector's as a line of its width across
the arrow, and {3D} shows the whole section. The fitting solver lines a run's section up with it the same way.

A connector's `domain` must suit its kind (`Domain::of`): a pipe's `cold`, `hot`, `waste`, `vent`, `storm`, `gas`,
`irrigation`, `fire` or `recirculation`; a duct's `supply_air`, `return_air`, `exhaust_air` or `outside_air`; a tray's or
a conduit's `power`, `data` or `control`; any of them `other`. A pipe's and a duct's needs one, unless it is a fitting's
or an accessory's of that carrier (`Category::fitting_of`), which takes its run's; a tray's and a conduit's may go
without, since a tray carries power and data side by side.

The categories are `pipefitting`, `pipeaccessory`, `ductfitting`, `ductaccessory`, `cabletrayfitting` and
`conduitfitting`. Each is a row of Object Styles and Visibility/Graphics, and a category in the Family Editor. They go to
IFC4 as:

| Category | IFC class | Kinds and their predefined types |
|---|---|---|
| Pipe fitting, duct fitting | `IfcPipeFitting`, `IfcDuctFitting` | `bend` BEND, `tee` `wye` `cross` `tap` JUNCTION, `transition` TRANSITION, `coupling` CONNECTOR, `cap` EXIT |
| Duct accessory | `IfcDamper` | (none) |
| Cable tray fitting | `IfcCableCarrierFitting` | `bend` BEND, `tee` `wye` TEE, `cross` CROSS, `transition` REDUCER |
| Conduit fitting | `IfcCableCarrierFitting`, object type `ConduitFitting` | as a tray's; USERDEFINED without a kind |

IFC4 has no class of its own for a conduit's fittings, so the object type tells them from a tray's on the way back. Where
two kinds share a predefined type, reading it back gives the first (a wye comes back a tee). Revit's Duct Fittings, Duct
Accessories, Cable Tray Fittings and Conduit Fittings come in as these categories (`crates/rvt/src/generic.rs`). File
format 22 holds them; a build that reads up to 21 refuses such a file as newer.

## The routing graph

`routing::graph::graph(m, carrier, system, level, tolerance)` is one carrier's network: its runs' ends and the
connectors of that carrier on components within `tolerance` are one node; a node on a run's length splits it into two
edges, not two elements; a fitting's or an accessory's connectors of the carrier are joined through it; a fixture's are
not. A node holds what meets there: a run's end or side, a connector with its domain and its section (a round one's
`size`, a rectangular or oval one's `width` and `depth`). A fitting that names the runs it joins (`FittingOf::joins`)
stands at their joint, where their lines meet (`fitting::node_of`): its connectors that join a run are that one node,
since they sit at the runs' cut ends, part-way along their lines, and would otherwise make a second way round the joint
and read as `joined_mid_run`; its open connectors stay nodes of their own. A tap's node is its branch's end on the main's
side, which the fitting joins, so no warning is given there. One carrier never joins another, even at the same point. The
`network` command (`network.rs`) answers with it, pipes' unless `carrier` names another; a run's end and piece are named
by its category (`pipe`, `duct`, `cabletray`, `conduit`) in the reply. Its caps (`MAX_POINTS`, `MAX_CELLS`) are the
pipe network's, as before. The graph is worked out on request and never stored; the solver (R-4) works from the ports
index at the joints an edit touched, never from the whole graph.

## The fitting contract

A fitting family promises the solver what it is with `Family::routing`, a `routing::FittingRole` (`routing/contract.rs`).
It names:
- `carrier`: `pipe`, `duct`, `cabletray` or `conduit`;
- `part`: `elbow`, `tee`, `wye`, `cross`, `transition`, `union`, `cap` or `tap`;
- `orientation`: on a cable tray's elbow only, `horizontal`, `vertical_inside` or `vertical_outside`;
- `angle` and `angle_range`: on an elbow and a wye, the parameter the bend or the branch is set by, and the angles it takes;
- `sizes`: for each connector, the parameters its run's size is set into (`[diameter]`, or `[width, depth]`).

The `family` command takes it as `routing` (null takes it away). FORMAT 32.

The connector convention:
- The family's origin is the joint's point, where its runs' lines meet.
- Each connector stands on the line out of that point the way it faces. Its distance along that line is the fitting's
  take-off for that run.
- Connector 1 is the inlet, facing −x.
- An elbow's connector 2 turns from +x toward +y by its angle. A tray's vertical bend turns toward +z (inside) or −z
  (outside).
- A tee's connectors face −x, +x and +y. A wye's third turns from +x toward +y by its angle.
- A cross's face −x, +x, +y and −y. A transition's and a union's face −x and +x. A cap has the one, facing −x.
- A tap has one, facing +y, with its origin on the side of the run it is cut into.

`Family::check` holds a family to its contract by working it out at two sizes and two angles (`connector_values_seeded`
sets the parameters). A family that breaks it is refused, saying what to fix. For example: "connector 2 of an elbow should
turn by `Angle` from +x toward +y; at 26.25° it turns 90°: make its direction depend on `Angle`".

What the check requires:
- the family's category is the carrier's fitting category;
- its `kind` is the part's (`bend` for an elbow, `coupling` for a union);
- it has as many connectors as the part, each of the carrier's kind;
- each named parameter is an instance length (or an angle) that no formula or dimension drives;
- each connector faces within 0.5° of the convention, stands within 0.5 mm of its line, and comes to the size set.

A routing preference's rule names only a family that keeps the contract, of its carrier, in its part's group (`junction`
for tees and wyes).

## The built-in fittings

`routing/starters.rs` generates them, and a new project starts with them in its language (`family::library`). Each keeps
the contract, which `every_built_in_fitting_keeps_the_contract` checks. Every fitting is BIMCraft's own drawing: sweeps,
extrusions and blends driven by its parameters.

| Carrier | Families | Sizes |
|---|---|---|
| Pipe (PVC) | Elbow (`Radius Ratio` 1.5), Tee, Wye, Cross, Reducer, Coupling, Cap, Saddle Tap | `Nominal Diameter`, `Branch Diameter`, `Nominal Diameter 2` |
| Round duct | Elbow (`Radius Ratio` 1.5), Tee, Wye, Cross, Reducer, Cap, Tap (its collar sunk to the main's circle) | `Diameter`, `Branch Diameter`, `Diameter 2` |
| Rectangular duct | Elbow (types 1.5 W and 1.0 W, from the mechanical code), Square Throat Elbow (with turning vanes), Tee, Cross, Transition, Rectangular to Round Transition, Cap, Tap | `Width`, `Depth`, `Branch Width`, `Branch Depth`, `Width 2`, `Depth 2` |
| Cable tray | Horizontal, Vertical Inside and Vertical Outside Bends (types R300, R600, R900, the electrical code's radii), Tee, Cross, Reducer | `Width`, `Depth`, … |
| Conduit (PVC) | Elbow (its `Radius` set from the electrical code's conduit bends), Coupling | `Nominal Diameter` |

- An elbow's centre line turns by `Angle` on an arc of radius R, so it takes off R·tan(Angle / 2) along each run. A pipe's
  elbow adds a socket past each end.
- A pipe's and a conduit's body is a socket's wall bigger than its run. A duct's and a tray's is its run's section.
- Each fitting draws a single-line symbol in plan: an elbow's centre-line arc, a tee's centre lines with a tick across the
  branch, a transition's little triangle, a cap's or a coupling's bar. The symbol shows at Coarse, and at Medium for pipe
  and conduit. The body shows at every detail level, so a coarse 3D view keeps it. Hiding the body in a coarse plan comes
  with the plan display package.
- A cable tray or conduit coupling's kind is `coupling`, which IFC4's cable carrier fittings write as NOTDEFINED.

## Names kept apart

`Category::AirTerminal` is the lightning protection air terminal. HVAC diffusers, when they come, are
`Category::Diffuser` (IFC `IfcAirTerminal`): don't reuse the name.

## The solver

`routing/solve.rs` places fittings at joints; `routing/fitting.rs` is what a placed fitting holds. A fitting is a
component (A1): `Component::fitting` (`routing::FittingOf`) names the run each of its connectors joins (`joins`, by GUID,
none where a connector is open), whether the solver placed it (`auto`) and whether its family and type were chosen by
hand (`kept_type`). A run stores nothing new. FORMAT 33.

**Classify.** At each joint, by the directions out of it and the runs' sections:

- one end: open, nothing; a cap `cap_open_ends` put there is kept until another run meets it;
- two ends in line (under 0.5°): nothing when they are one size, a transition when not; at an angle, an elbow set to the
  turn, unless the segment is `flexible` and bends round that angle over the shorter run (on its least radius: `flexible`
  × its outside diameter);
- three ends, two in line: a tee where the third is square to them, else a wye whose angle range holds it; with none in
  line, a warning;
- four ends in two lines square to each other: a cross; anything else, a warning;
- a run's end on another run's side, whichever of the two was drawn last: that run is split there (A11), it keeps its start and a new run of the same type,
  size, system and values goes on from the branch; then it is a tee's joint. Where the main's type prefers taps
  (`preferred_junction: tap`), a tap on the main's side and the main stays whole.

**Select.** The routing preference of the type of the joint's largest run (then its lowest GUID). Its rules of the part's
group are tried in order: the first whose size range holds the largest nominal size, whose family keeps the contract of
the carrier and the part, whose connectors' shapes are the runs' (round or not), whose angle range holds the angle, and
whose orientation (a tray's horizontal, inside or outside bend) is the bend's. A type without a preference, or a group
with no rule, keeps the mitre, as before; a group whose rules none fit warns. A preference's `angles` (none: any) warns of
a turn its elbows don't come in. A turn past every elbow's range (over 90° for the built-ins, 93° for a pipe's, which turns a little past square onto a drain that falls) warns rather than taking two
elbows.

**Place.** The family's origin at the joint, its connector 1 facing back along its inlet run (x = −d₀), its y toward the
bend or the branch, its z = x × y. The size parameters the contract names are set to the runs' sections (a round run's
outside diameter, so the body wraps it), the angle parameter to the turn. Where z is up the component stands upright,
turned by `angle`; where z is down it is mirrored; else it is tilted (`Component::tilt`). A rectangular duct turning up
or down lies on its side, its width parameter its duct's depth, so the duct's width stays level. A tray's bend off its
level run: up is a vertical inside bend, down a vertical outside one. The type is the rule's, else the family's first:
the sizes are instance values, so no type is made per size (Revit's are type values).

**Trim.** A run's line still runs to its joints (A2): `fitting::cuts(m, id)` is how far its start and end are cut back,
its fitting's connector there taken onto its line, found through the lookup's referrers. The plan outline, the 3D tube and
prism, IFC's swept body and `element_json`'s `length` read the cut ends (`fitting::drawn`, `cut_length`; `centre_line_length`
is the line's where they differ); a fitted end ends square at its connector and joins nothing as a run, so the fitting's
body fills the joint (#603). Schedules and quantities still measure the line (the plan display package changes them).

**Doesn't fit.** A fitting whose take-off leaves less than 1 mm of a run, alone or with the fitting the run's other end
wants (the joint whose sorted ends come later gives way), isn't placed: the joint keeps its mitre and warns, "the elbow at
(2000, 150, 0) needs 230 mm of pipe 100003; 0 mm are left past the elbow at its other end".

**After every command** (`solve::keep`, in the engine after `groups::keep`, for undoable commands): only when some run
type's preference names fittings. A fitting the command moved takes its runs' ends with it; a run moved takes the ends of
the runs its fittings joined it to, so they stretch to stay joined. Runs are split where branches end on them. Then the
joints the command touched are solved (the ports index's dirty joints, the joints at the far ends of their runs, whose fit
they decide, and the joints of the fittings it changed), within `MAX_JOINTS_PER_STEP`; a change of types, codes or
families solves them all. Under `cfg(test)` every command's result is held to `solve_all`: solving every joint again
changes nothing. The command's reply carries `fittings` (`placed`, `updated`, `removed`, `split`, `moved`, `warnings`)
when it did anything. A fitting deleted by hand comes back at the next solve of its joint: a run whose `join` is off takes
no fittings at its ends. Undo takes a command and its fittings back as one step.

**Left alone.** A joint where an imported run ends (a Revit or IFC run with its `ImportedShape`, A13), or where a fitting
not placed by the solver (`auto` false) or another component's connector (a fixture's) stands. Opening a project never
places fittings: `open` is no undoable command.

**Commands.**
- `fittings {carrier?, level?, system?, ids?, prune?, reapply?, imported?}` solves every joint in scope; twice changes
  nothing. `imported` drops the imported shape of the runs in scope so they are solved. Auto fittings at no joint are
  `stale`, taken away with `prune`. `reapply` is what every solve does.
- `fitting {id, upgrade | downgrade | type}`: Revit's + and −, an elbow to a tee open on the straight through its first run
  and a tee to a cross, back only from an open connector; `type` one of the family's types. Each sets `kept_type`.
- `cap_open_ends {carrier?, ids?}`: a cap on each open end in scope, once.

`Model::warnings` (so `inspect`) lists every joint that wants a fitting and has none, with why.

The starter run types of a new project carry preferences naming the built-in fittings: PVC Water, PVC Sewer, PE
Irrigation, Copper and Steel EN 10255 (pipes), Round Duct and Rectangular Duct, Ladder Tray, and PVC Conduit where the
codes define its segment. The older starter types (PVC 50 and so on) have none and keep their mitres.

## The pipe layer: slope, drainage fittings and sizing on the model

What pipes add to the shared engine (R-7): drains drawn falling, the plumbing code's rules for a drain's change of direction
and its least slope, and the plumbing sizing commands working on the pipes drawn.

**Drawing at a slope.** `pipe {points, slope, offset?}` draws each pipe falling `slope` per cent along its plan length, the
first from `offset`, each next one starting where the last ended (`end_offset` set); the drawing's way is downhill, a
negative slope rises. `slope` takes no `end_offset`, and only a pipe takes it. The reply names in `warnings` a pipe that
falls under the plumbing code's least slope.

**Re-grading.** `slope {ids, percent, from?}` (Revit's Slope on Modify | Pipes) re-grades connected pipes to fall
`percent` toward `from`, the anchor (one of them; none: the one with the lowest end), which keeps the height of its lower
end. Every pipe rises away from it at that slope, each starting where the one it meets ended (`routing/slope.rs`,
`regrade`); a pipe standing upright keeps its rise. Pipes are connected where their ends meet, so a branch rises away from
the drain it joins; what the anchor doesn't reach is named (`not_reached`). The solver places the fittings again after
the command: a tee on a falling main takes its inlet on the higher side (`solve::frames`), so a sanitary tee's sweep turns
with the flow.

**The least slope** is a section of the plumbing code, Least Pipe Slopes (`pipe_slopes`, `routing::dwv::PipeSlopes`):
rows of a system's classification, a range of nominal sizes and a least fall. NBR 8160's 2 % up to DN 75 and 1 % from
DN 100 for sewage and NBR 10844's 0.5 % for storm drains are in `plumbing/nbr.json`; IPC Table 704.1's ¼, ⅛ and 1/16 inch
per foot in `plumbing/ipc.json`. `slope::below_least` checks a horizontal pipe against it; `pipe {slope}`, `slope` and the
drain sizing commands report what falls short.

**Slope arrows.** A plan draws an arrow beside each horizontal pipe that falls, 10 mm on paper pointing down its fall, and
its slope in per cent (`render::pipe_slopes`, Revit's Spot Slope on a drain), in the pipes' subcategory Slope Arrows
(`pipeslope`), which Visibility/Graphics hides.

**Horizontal or vertical.** A pipe making less than the code's angle with the horizontal (`horizontal_under`, 45°, IPC
Section 202) is horizontal: a drain falling at 2 % is. A junction's flow goes from its branch into the run it joins; an
elbow's either way round.

**Drainage fittings by direction** (`fittings_by_orientation`, `routing::dwv::FittingsByOrientation`): rows of a
classification, `from` and `to` (horizontal or vertical), the parts allowed and the sharpest an allowed elbow may turn.
IPC Table 706.3 (`plumbing/ipc.json`): a sanitary tee (a `tee` on a drain) only from horizontal to vertical, wyes and
combination wyes every way. NBR 8160 4.2.3 (`plumbing/nbr.json`, the base code's): a horizontal stretch changes direction
with pieces of 45° at most, so a branch joins a horizontal drain by a wye and a horizontal drain turns with 45° elbows;
from horizontal to vertical and back, 90°. The solver skips a rule whose part the table refuses where a row speaks of the
joint; when nothing else fits it keeps the mitre and warns, naming what the code allows ("a waste pipe going from
horizontal to horizontal at (2000, 0, 0) takes a wye or an elbow of 45° at most by the plumbing code's fittings by
direction…"). A system without rows (cold water, a vent) is free of it.

**A rule's condition.** A fitting rule may carry `when` (`routing::When`, FORMAT 34): the domains it applies to (a system's
classification) and where the flow goes `from` and `to`. The starter "PVC Sewer" takes sizes from PVC esgoto (NBR 5688,
DN 40 to 150) and PVC-U sewer pipe (EN 1401-1) above, and its junctions are tried in this order: the 45° Pipe Wye (a branch
drawn at 45°), the Pipe Sanitary Tee `when: {from: horizontal, to: vertical}` (a branch dropping into a stack), the Pipe
Combination Wye (a 45° wye with a bend on its branch, which takes a square branch: its angle runs 50° to 90°), then the
plain tee, which the code refuses on a drain where it doesn't allow one. A tee's branch may come in up to 3° off square
(`solve::PITCH`), the pitch of a branch falling into a stack; an elbow's turn is held to the table's sharpest less that pitch, and a pipe's built-in elbow turns up to 93°, so a stack's foot turns onto a drain that falls.

**Sizing on the model** (`routing/sizing.rs`, `commands/pipe_layer.rs`). Given `system`, `water_size`, `drain_size`,
`vent_size` and `storm_size` size that system's pipes as a tree from where it starts: `from` (a pipe's open end or a
component's connector), else its open end that no fixture stands at, the highest for water and vents, the lowest for
drains. The tree is the routing graph of the system's pipes and the fittings and accessories placed by hand; the solver's
fittings are left out (they stand on the runs, whose lines already meet), and counted where the way turns through them. A
loop is reported and cut where it closes. Fixtures are the components of the plumbing and drain categories at its nodes,
by their family's `kind` (`wc`, `lav`…, the plumbing code's Fixtures); a kind it doesn't list is named and left out.

- `water_size {system, from?, method?, pressure?}`: each pipe's design flow from the fixtures beyond it, the smallest size
  of its type's segments (Cold Water's segment for a type without a routing preference) that keeps the speed, by its
  inside diameter. `critical` is the way to the farthest fixture: its length, the fittings the solver placed along it by
  kind (`elbow90`, `elbow45` by the elbow's angle; `tee_through`, `tee_side` by whether the way goes straight on; a wye or a
  cross counts as a tee), their equivalent lengths from the segment's table at the size of the pipe before them, the loss
  and, with `pressure`, the pressure left at the fixture after its rise.
- `drain_size {system, from?, floors?}`: each pipe's units from the fixtures beyond it, its role (a stack where it stands;
  a building drain where a stack is beyond it or it leaves the outlet; else a branch) and the code's DN at its own slope,
  never smaller than the fixtures' drains or the pipes flowing into it; then the smallest size of its segments that holds
  it. A bathroom on one branch gives the branch the units and DN `drain_size {fixtures}` gives it.
- `vent_size {system, from?, drain?, drain_from?}`: each vent's units are those passing the drain where its vents join it
  (the drain system named, or the only one its pipes meet); a standing vent is a vent stack (by the DN of the drain it
  serves and its length to the open end), a horizontal one a branch vent.
- `storm_size {system, from?, area? | flow?, rainfall?, gutter?, outlet?, material?}`: each pipe carries the roof drains
  beyond it, each `flow` L/min or the rain on `area` m²; a horizontal pipe by Manning at its own slope, a standing one as a
  downpipe by the charts (`gutter`, the charts' shallowest depth unless given).

Each replies `pipes`, a row for each (its id, what it carries, the size found), and `warnings`. `apply: true` sets each
pipe's `size` where its type's preference lists it (`applied`; `not_applied` with why: a type without a routing preference
is its own size); the solver's step after the command resizes the fittings, and one undo takes both back. The sizing
commands are undoable for that, and change nothing without `apply`.

## In plan: one line or two, rises and drops, crossings

How pipes, ducts, cable trays and conduits read in plan (R-5, `routing/display.rs`, drawn by `render::routed_runs`):

| | Coarse | Medium | Fine |
|---|---|---|---|
| Pipe, conduit | one line (its centre) | one line | both sides |
| Duct, cable tray | one line | both sides | both sides |

- **One line** is the run's centre line cut back to its fittings; **both sides** its outline, as before. Dashed over the cut
  plane. A routed run is drawn by the plan's own pass, apart from the walls' and beams' seen and overhead outlines; one
  the cut plane passes through and draws double is filled with the cut outlines.
- **Fittings.** A fitting whose runs are one line draws its single-line symbol (an elbow's arc, a tee's ticked centre lines,
  a transition's triangle, a cap's bar), in its category's subcategory Single-Line Symbols (`pipefittingsymbol`,
  `ductfittingsymbol`, `cabletrayfittingsymbol`, `conduitfittingsymbol`), and none of its body; where they are both sides, its
  body's outline and no symbol. The built-ins' symbols' visibility by detail level is the same table.
- **Centre lines.** Where a run draws both sides, its centre line is in its subcategory Center Line (`pipecenterline` and so
  on), hidden unless a view shows it.
- **Rise and drop.** A standing run whose foot is in the plan (from the view depth to the cut) and which goes up through the
  cut **rises**; one whose top is in the plan and which goes down past the view depth **drops**
  (`display::leaves`). The project's Rise/Drop setting (`routing_settings {rise_drop}`) draws a round run's circle with a dot
  where it rises and a cross where it drops, a rectangular one's box with one diagonal or two (`standard`), the circle or
  box alone (`outline`), or nothing (`none`), in the run's subcategory Rise / Drop (`piperisedrop`…). A mark is never smaller
  than `symbol` mm on paper (2.5). One passing through both ways, or standing wholly in the plan, is drawn as it is: its
  outline, or at one line a circle of the symbol's size.
- **Crossings.** Where one run passes under another in plan (their lines cross away from their ends, the lower's centre more
  than a millimetre under the upper's), the lower one is broken either side of the upper one's outline (its line where it is
  one line) by the project's `routing_settings {gap}`, 1.5 mm on paper. A view's `graphics {mep_hidden}` makes it dashed
  there (`dashed`) or drawn through (`none`); `gap` is the default, as Revit's MEP disciplines show hidden lines. The runs that
  may pass over are every routed run the plan sees, swept by their plan boxes, so a plan of thousands of pipes compares
  only those that overlap.
- **Sections** cut a fitting as any family form (every fitting category is cut) and a run at its cut ends: the 3D solids
  sections are made of are cut back already (R-4).

- **A fitting that leans** (an elbow before a falling pipe) is drawn as its own outline at mid height where it leans under about
  10 degrees, and as its silhouette seen from above past that (`Placement::tilted_outline`), never as the hull of its corners.
- **A slope arrow** beside a falling pipe is the pipe's to show: Properties > Slope Arrow, `slope_arrow: false`.

`routing_settings` is stored on the model (`Model::routing_settings`, left out of a file while it is the default); an older
build that doesn't know it lists it as left out and draws the defaults. A view's `mep_hidden` is its graphics', likewise.

### In 3D and in section

The body of a run follows the detail level too (`routing/shape.rs`), in the 3D view and where a section cuts it:

| | Coarse | Medium | Fine |
|---|---|---|---|
| Pipe, conduit | solid | solid | hollow, its bore the segment's inside diameter |
| Duct | solid | solid | hollow, four sheets |
| Cable tray | one line | a box | its shape: a ladder's sides and rungs (`rungs` mm apart, its segment's, in the codes), a trough's sides and bottom |

A tray's fittings are drawn alike: a line, a box, a trough. A pipe's, a duct's and a conduit's fittings are solid bodies at
every level. Round runs of one section and colour are still one mesh on the graphics card, drawn many times.
IFC writes the bodies it did before, a fitting by its Fine shape.

## Schedules of runs and fittings

- A pipe's, duct's, tray's or conduit's **Length** is its cut length, between the connectors of the fittings at its ends
  (`element_json`'s `length`); **Centre Line Length** is its line from joint to joint, what Length was before R-4. `Width`,
  `Depth` and `Diameter` are its own size's section (`Model::run_section`), no longer its type's.
- **Fittings are scheduled by carrier**, `pipefitting`, `ductfitting`, `cabletrayfitting` and `conduitfitting`, as Revit
  schedules Pipe Fittings apart from Duct Fittings: the components of that fitting category, by their family's. One schedule
  per carrier keeps each one's fields and filters its own, and the categories are the ones Visibility/Graphics and Object
  Styles already name. Their fields (`routing::fitting::described`, also in `element_json`):
  - **Part**, Elbow, Tee, Wye, Cross, Transition, Union, Cap or Tap, in the project's language;
  - **Size**, each connector's run's nominal size in order, once where all are one: `50 mm`, `400x200`, `75–50 mm`;
  - **Angle**, degrees, where its contract has an angle parameter;
  - **System**, of the first run it joins that has one; and **Carrier**.
- `quantities` counts concrete members only; a pipe's length is its schedule's.

## Exchange: ports

**IFC out** (`routing/exchange.rs`, written by `ifc::ports`). Each routed run's two ends, where it is drawn (cut back to its
fittings), and each component's connector of a carrier are an `IfcDistributionPort`, placed over its owner's storey with
its z axis the way out of its owner, nested in its product with one `IfcRelNests` each:
- `FlowDirection`: a run's start is a SINK and its end a SOURCE (the drawing's way, a drain's downhill); a connector's from its
  `flow`;
- `PredefinedType`: PIPE, DUCT, or CABLECARRIER for a tray's or a conduit's (IFC4's `IfcDistributionPortTypeEnum` has
  CABLECARRIER for the carriers, CABLE for the cables);
- `SystemType`: from what it carries, its run's system's classification or its connector's domain (cold DOMESTICCOLDWATER,
  waste SEWAGE, supply air VENTILATION, power ELECTRICAL…; `exchange::ifc_system`).

Two ports of one carrier and of different products within a millimetre are joined by one `IfcRelConnectsPorts`: a fitting's
connector and its run's cut end, two runs at a mitre, a fixture's connector and the run that ends on it. Fittings carry their
part's predefined type (R-2).

**IFC in** (`import.rs`). The ports each product nests (`IfcRelNests`, or IFC2x3's `IfcRelConnectsPortToElement`) and the
pairs the file joins are read. A fitting read (a component of a fitting category) gets `fitting` with `auto` false: the
solver leaves it and its joints alone; its `joins` are, port by port, the run its partner port is of. Its family, where it has
no connectors, takes one at each port of its first fitting, in the family's axes, so the network and the graph see it. A
fitting of a known class is still read as its shape; matching it to a built-in family whose take-off fits its ports is left
for later.

**Revit** (`crates/rvt`): pipe, duct, tray and conduit fittings come in as their categories with `fitting` (`auto` false) and
their shape, their connectors not read.

## Drawing in every view

A pipe, a duct, a cable tray and a conduit are drawn alike in a plan, a section or an elevation, and the 3D view.
`routing/draw.rs` works out what a click means and any front end asks it; the window's part is `route_draw.rs`.

- **Only centres.** While one of the four is drawn, a run and its fittings lend a point their ends, middle, centre line and
  connectors, never their sides (`Snaps::run_centres` in plan, `draw::centre_near` in the other views, which looks only at
  the carrier drawn). Every other tool still snaps to the sides.
- **Where it starts.** On a run or a connector of its carrier, a run starts at that one's height; elsewhere at the Offset box's.
- **A changed offset is a riser.** Where the Offset box has changed since the start, the next click makes a riser to the new
  offset, then the run on from it (`draw::path`); over the same point, the riser alone. Started on something at another height
  than the box says, it rises (or drops) to the box's at once, unless Inherit Elevation is on and the box is as it was.
- **In a section or an elevation** the run goes straight from click to click, up, down or along, as deep in the view as what
  it started on; started on nothing, on the view's own plane. A run that crosses the view's line is caught where the line
  cuts it. The Offset box says nothing there; Shift keeps the step level or upright, and a typed length works.
- **In the 3D view** it is drawn on the **active work plane**, whatever its angle, moved by the Offset box square to it, in
  the plan's angle steps and whole 10 mm. A riser is square to the plane. A plane seen edge-on is refused, saying so.
- The command is the carrier's own, with points in space: `pipe {points: [[x, y, z], …]}`, z the model's height.

## Connectors of a component

A component selected alone shows its connectors of the four carriers (`routing/offered.rs` says which; `ui-egui/src/connectors.rs`
marks them) in a plan, a section or an elevation, and the 3D view: a round mark on a short line out of it, an arrow in it the way
its water or air goes, its name beside it, and filled once something is joined there. The one under the pointer also says its size and
whether it is connected. Marks that would lie on each other are spread side by side.

- **Drawn from.** Press a mark and drag: a run of its carrier starts at the connector, at its height and of its size, and ends where
  it is let go; let go on the mark, the run is begun and a click ends it. The run tool stays on, its chain going on from there. An
  irrigation connector draws an irrigation pipe; a pipe's type is the one for the connector's domain, where a type says so.
- **Drawn to.** While a run is drawn, what the pointer is over shows its marks; a click on one is on its connector, and the run
  goes to that height with a riser where it needs one.
- A fitting's joints aren't marked: they are its runs'. A valve box shows its inlet and each of its valves' outlets, numbered
  ([irrigation](irrigation.md#valve-boxes)).

## The desktop: drawing with fittings

What a front end draws with is the core's (`routing/tools.rs`); the window (`crates/ui-egui/src/routing.rs`) only shows it
and runs commands (R-6).

- **The preview.** `tools::preview(model, command, params)` runs the draw tool's next command, with the solver step after
  it, on a copy of the model (a session of its own, sharing what it doesn't change) and returns the runs and fittings that
  differ, with the step's warnings. So the elbow drawn before the second click is the elbow the click places: the same
  command, the same solver. The window keeps the last preview for its model and its parameters, so a still pointer costs
  nothing; it never looks over the whole model for warnings (only the step's own).
- **The Options Bar** of Pipe (PI), Duct, Cable Tray (CT) and Conduit (CN) adds, after Justification and Offset:
  - **Size**, the sizes the type's routing preference lists (`tools::sizes`, at most 400; none for a type that is one size);
  - **Slope**, a pipe's fall in per cent (`pipe {slope}`);
  - **Inherit Elevation** and **Inherit Size**, which take the height (as the centre's, justified Centre) and the size of the
    run end or connector the first point lands on (`tools::inherited`);
  - **Tag on Placement**, which tags the runs a click makes (`tag {ids}`).
- **Connector snaps.** A component's connectors of a carrier are snap points of their own kind (`snap::Kind::Connector`,
  a ring with a cross), ranked with the ends, under the endpoint switch.
- **Grips.** A fitting selected alone shows Revit's `+` and `−` (`tools::grips`): an elbow's `+` on the outside of its bend, a
  tee's `+` across from its branch and its `−` on the branch's side while a connector is open, a cross's `−` while one is.
  A click runs `fitting {id, upgrade | downgrade}`.
- **Ducts** have the HVAC tab, the duct tool, its settings and Show Disconnects.
- **Show Disconnects** (Plumbing and HVAC tabs, and the Routing panel of a selection) marks each open end in the plan:
  `tools::open_ends`, ports no other port of the carrier meets, counting a fixture's connector only where its carrier has runs
  on the level.
- **The Routing panel** of Modify | Pipes (Ducts, Cable Trays, Conduits): Cap Open Ends (`cap_open_ends {ids}`), Reapply
  Type (`fittings {ids, reapply}`), Change Slope (`slope {ids, percent}`; the slope is typed in the Options Bar that floats over
  the view while pipes are selected, so the ribbon keeps its height), Routing Preferences
  for one run's type, Show Disconnects; and, for a component with a connector of a carrier, **Connect Into**: click a run
  and `connect` joins the connector into it.
- **Routing Preferences** (Type Properties > Segments and Fittings > Routing Preferences, or the panel): a tab for the
  segments and for each group of fittings, a row each in order of priority (pick a row's number, then Move Up, Move Down or
  Remove Row; Add Row takes the first family that keeps the contract for the group), each row's family, type and size range,
  and the Preferred Junction Type. OK runs `type {category, name, routing}`, so the model checks it as any command.
- **`connect`** (Connect Into) joins a component's connector into a run with new runs of the run's type, system and level:
  down (or up) and along onto its side where the connector faces up or down, along and then down where it faces sideways,
  landing where the run is nearest, a fitting's room from its ends. The solver fits the bend and the branch. Since R-8
  the way is `route`'s search round obstacles (its defaults, onto the run's side), and the straight drop and run only where
  the search finds none.

Left for later: drawing a chain's change of size as a transition in one go, the fittings a click would make drawn before it
in sections and in 3D (the runs are), the flip grip and a size
label on a selected fitting, and the rise of a branch when Connect Into's run lies higher than
the connector (it is drawn, and the solver joins what its rules allow).

## Auto-routing: `route` and Generate Layout

R-8. A way round what stands in it, found by A* on a grid (`routing/astar.rs`), and Revit's Generate Layout with an
obstacle-aware solution of our own (`routing/layout.rs`); the commands are `commands/route.rs`. What either finds is a list of
polylines, built (`apply`) as runs of the type with the chain code's rules, the solver fitting the bends, the tees (a branch
ending on a run's side splits it) and the transitions after the command, as for any drawn run.

**`route {from, to, carrier, type, size?, system?, clearance_mm?, penetrate?, elevation?, angles?, costs?, apply?}`**

- **Ports.** `{at: [x, y, z]}`; `{id, connector?}` of a component (its first connector of the carrier, carrying what the
  route's `system` carries where it has one); `{id, end: start|end}` of a run; and, for `to` only, `{id}` of a run, landed on
  across its side, a fitting's room from its ends (never along it). The type, size and system default to the runs met.
- **The space.** The box round both ends (a run's side: its point nearest the start), grown 3 m each way in plan, and in
  height 3 m, or to the elevation band where there is one. Its cells are as wide as the run's outside size and twice the
  clearance, at least 50 mm, rounded up to 10 mm, the start on a cell's centre. Past `MAX_ROUTE_CELLS` (4,000,000) it is refused,
  asking for an `elevation` band, a larger clearance or a nearer target. Memory is checked against `memory.rs`'s budget before
  the grid is made, and `progress.rs`'s Cancel stops the search every 4,096 steps (`MAX_EXPANSIONS` bounds it: 6,000,000).
- **Obstacles.** Each element's solids as rings in plan from one height to another (`view3d::plan_shapes`: a prism's or slab's
  outline, a box's, a form's box). Never crossed: columns, structural columns, footings, stairs, ramps, beams and strip
  footings, other runs (wires and cables aside), fittings and components (the route's own ends left out). They are grown by
  half the run's size and the clearance (plain A* treats a run as a point), and by half a cell more, so a route from cell
  centre to cell centre keeps the clearance however it passes. Walls are crossed at a cost unless `penetrate` leaves them out
  (`[]`); floors and roofs only where it names `floors`. A wall is entered where a cell's centre comes within half a cell of
  it, so nothing slips between centres uncounted; going along inside one costs four times its length.
- **The search.** A state is a cell and the way it was entered, so bends are counted; the moves are the six axes, and the
  four plan diagonals with `angles: [90, 45]`. The cost is length, `bend` per bend, `rise` per mm up or down on top of its
  length, `wall` per wall entered, and `band` per mm outside the elevation band (`costs`, mm of run each is worth; by
  default 300, 0.5, 1000 and 10: method settings, from no standard). The heuristic is the Manhattan distance (octile in plan
  with diagonals), so the route is the cheapest. The start's own cell and a run's size along its connector's way out are
  free (a connector stands against what it is of), its first move never goes back into it, and a move another way than it
  faces is a bend.
- **The polyline.** The path's corners, its first leg moved onto the start's exact point and its last onto the goal's (a run
  side's exact point), each leg keeping its way; a leg that would have to go both ways gets a jog at the start.
- **`elevation`**: `{min, max}` (mm, the model's heights) or `ceiling_void`, from the top of the ceiling over the start's
  level (over the start, else the highest) to the underside of the thickest floor of the level over it; refused, saying
  so, where there is no ceiling or no level over.
- **Drains.** A pipe whose system the plumbing code gives a least slope (`pipe_slopes`) is searched in plan at its start's
  height, then falls at that slope to the end, dropping first by what it has to spare; a fall the end can't take is refused,
  saying by how much it misses. The reply's `slope` is the least slope in per cent.
- **The reply**: `points`, `length`, `bends`, `cost`, `walls` crossed, `band` and `slope` where they apply, and with `apply`
  the built `runs` (and least-slope `warnings`).

**`generate_layout {ids, to?, carrier, type, size?, system?, solution, index?, inset_mm?, height?, …route's search keys, apply?}`**

Revit's three kinds at 90°, which don't avoid obstacles, and ours, which does. Each solution is its `segments` (polylines, a
main first where there is one), `length` and `bends`; `apply` builds solution `index` (0 by default). The mains stand at
`height`, by default `to`'s, else the lowest connector's.

- **network** (up to 6): a main along x or along y through the box round the connectors (and `to`), at its middle line or a
  quarter of its width either side (300 mm at least, so a row of fixtures still offers three), each connector dropped to the
  main's height and joined straight across to it.
- **perimeter** (up to 5): the box pulled in by `inset_mm` (300 by default; pushed out where it is narrower than two insets),
  as a loop of four sides and as each three, each connector joined to its nearest side.
- **intersections** (up to 8): the connectors in order by x or by y, either way, each joined to the next where a line out of
  it along one axis crosses a line out of the next along the other.
- **avoid** (1): a tree grown one connector at a time, the one nearest the tree first, each joined by `route`'s search onto
  any point of the tree (`Goal::Tree`), so a branch lands where the tree is nearest. The tree starts at `to` (a run's side,
  kept a fitting's room from its ends, or a point), else at the connector nearest the others' middle.

**The desktop.** Components selected that have a connector of a carrier offer **Generate Layout** in the Routing panel. It
opens a panel of its own, kept whole while the tab makes room: the kind of solution, the type and the system (the
connectors' first carrier's; its first system carrying what the first connector carries, and the type `routing::tools::type_for`
starts with for that), "Solution i of n" with Previous and Next, Settings (the inset and the mains' height), Finish
(`generate_layout {…, index, apply}`) and Cancel. The solution shown is drawn over the plan, its main thicker. The solutions
come from `routing::tools::layouts` (the command run on a copy); the window is `crates/ui-egui/src/generate_layout.rs`.

Left for later: Edit Layout (dragging the main), string pulling of a route's corners where 45° is allowed (its diagonals are
the grid's), obstacles' insulation, a route's linked models' elements as obstacles, the irrigation laterals on the ground
(S-11e).

## Ducts, trays and conduits

What the duct, cable tray and conduit layers add to the shared engine (R-9). Their rules are sections of the codes
(`routing/carriers.rs` reads them), so the numbers are data with their sources:

| Section | What it holds | Where the library has it |
|---|---|---|
| `mechanical.duct_fittings` | `elbow_ratios`, the centre-line radii over the width a rectangular duct's radius elbow is tried at, in order; `transition_angle`, the steepest a transition's side slopes from the axis | the generic mechanical code: SMACNA practice as owners' standards cite it (1.5, 1.0; 30°) |
| `electrical.cable_tray_bends` | `radii`, the radii tray bends come in | the generic electrical code: makers' practice under NEMA VE 1 (300, 600, 900 mm) |
| `electrical.conduit_bends` | rows of a trade size, its outside diameter and its least bend radius | the NEC, Chapter 9 Table 2 (one-shot and full-shoe benders) |

- **Elbows a rectangular duct falls back through.** The starter Rectangular Duct's elbow rules are built from
  `duct_fittings`: the radius elbow at each ratio, in order, each with `when: {fits: true}`, then the square-throat elbow
  with turning vanes. A rule with `fits` gives way to the next where its fitting's take-off would leave a run it joins less
  than the least stub (`MIN_STUB`), so a short leg takes a 1.0 W elbow, or a square throat, instead of a warning. The radius
  elbow's types are the library's ratios (`1.5 W`, `1.0 W`; `carriers::ratio_name`).
- **Transitions.** A duct's reducers and transitions (round to round, rectangular to rectangular, rectangular to round) are
  as long as their sides need to slope at the code's angle across the widest change of width or depth, with a collar past
  each end: their contract's `side_angle` names the parameter the solver sets from `transition_angle`. A round duct's type
  also takes the rectangular-to-round transition, whichever of the two runs leads the joint.
- **Taps.** With `preferred_junction: tap`, a branch on a main's side takes a tap and leaves the main whole (the solver's
  A11). A tap's contract may name its host's size (`host`): the round duct tap's `Main Diameter` sinks its collar to the
  main's circle, so its base lies on it with no flat flange standing off; a rectangular tap sits flat on the main's side.
- **Roll.** `Run::roll` (0, 90, 180 or 270°; `duct {roll}`, `cable_tray {roll}`, `modify {roll}`) turns a rectangular run on
  its side. `Model::run_section` swaps its width and depth where it lies on its side, so the plan, the 3D view, IFC and the
  fittings (which take their sizes from the section) all turn with it; its `size` stays what it was made in. `Model::check`
  refuses another angle, and a roll on a pipe or a conduit.
- **Tray bends by their plane.** A tray turning in a level plane takes a horizontal bend; turning up off a level run (at any
  slope), a vertical inside bend; down, a vertical outside one. A horizontal bend is never placed tilted (the solver's frames).
  Its type is one of the code's radii (`R300`, `R600`, `R900`).
- **A conduit landing on a tray.** A conduit's end on a tray's top, within its width and between its ends
  (`carriers::landing`, found through the walls index), takes no fitting. The conduit graph gives that node an `OnTray`
  joint and joins every conduit landing on one tray through it, so `network {carrier: conduit}` answers them as one network
  (its nodes say `{"cabletray": id, "on_top": true}`) and Show Disconnects (`tools::open_ends`) leaves those ends alone.
- **Conduit bends.** A conduit elbow's contract names its `radius`, which the solver sets to `conduit_bends`' radius for the
  conduit's outside diameter: the first row as big. A conduit past the largest row keeps the family's own.
- **Bent in the run.** A conduit type's preference with `bend_in_run: true` places no elbow: where two of its conduits meet
  at an angle (`carriers::bends`), each conduit's straight stops the code's radius × tan(θ/2) short of the corner, and it
  draws its half of the arc, in 3D as short tubes and in plan as its centre line (both sides where it draws two). Its
  `length` counts its half of the arc. Where the radius doesn't fit both conduits, the joint is a mitre, as before.
- **`carrier_fill`** reads the run's own section where its type has no clear section and nothing is measured: a conduit's
  inside diameter its segment lists for its size, a tray's width and depth (with an `enclosure` given).

Left for later: an eccentric (flat on top) transition, whose two runs' axes don't meet; a duct's roll at any angle; a
conduit landing on a tray written to IFC (`IfcRelConnectsElements`); and a bend in the run checked against the fitting at
its conduits' other ends.
