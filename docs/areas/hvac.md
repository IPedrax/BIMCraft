# HVAC: hangers, capacity and airflow

Ducts, their fittings and their routing are [routing](routing.md)'s, and the families that condition air are of the category
`mechanical` ([families](families.md)). This is what else the HVAC tab works with: what services hang by, and the two kinds a
family's parameter needs to say what a unit does. Nothing here sizes anything: there is no load calculation, no duct sizing and no
check of a hanger's load or spacing, since those are a standard's.

## Hangers

`hanger {ids}` (HG) puts hangers on ducts, pipes, conduits, trays and cables, at points (`at`), as many as `count` or no wider apart
than `spacing`, and on units, a rod at each corner. A hanger is a component of the category `hanger` that remembers what it holds and
where (`Component::hangs`, by the host's GUID); its place, its rod and its size are worked out from that and never typed. The
starters are a trapeze (what a duct, a tray or several lie on), a clevis (a pipe's) and a rod (a unit's corner). A project made before
them gets the one it needs with its first hanger.

What supports one, in `hangers.rs`:

1. Go straight up from the hanger's point.
2. A **floor** or a **roof** whose underside is over that point supports it, unless an opening or a shaft is there; so does a **beam**
   whose footprint holds the point. A ceiling, a wall, a column or another service never does.
3. Of those whose underside is at or over the top of what hangs, the lowest is the support.
4. The rod runs up to it from the underside of what a trapeze carries, or from the top of what a clevis or a rod holds.

What is carried includes its insulation: a trapeze goes under it and is as wide as it. The support is sought from the bare run's top, so
insulation squeezed under a slab doesn't lose it.

`Rod Length`, `Supported`, `Width` and `Height` are set after each command that changes the hanger, its host or what is over it
(`Model::unsettled_hangers`, found from what the command touched and never by a scan; tests hold it to working all of them out). With no
support the hanger stays, `Supported` is no, `Rod Length` is taken away, and the reply and the project's warnings name it.

A hanger moves and turns with its host and is deleted with it. Copied with it, it holds the copy; copied alone, it holds the same host
where it lands. When routing parts a run at a branch, each hanger goes on holding the piece that carries its point. Phases and design
options aren't weighed: a slab of another option supports. A plan draws hangers over its cut plane, as it does their runs.

The desktop's Hanger is on the HVAC tab: in a plan it lights what it would hold, under whatever is drawn over it, and a click hangs it.

## Capacity and airflow

A family parameter may be of the kind `power`, in watts, or `airflow`, in m³/h, in commands and files whatever the project shows. A
metric project shows kW and m³/h, an imperial one Btu/h and cfm (`Units::power`, `Units::airflow`). Typed, `kW`, `W`, `Btu/h`, `TR`
and `FRT` are read for the one, and `m³/h`, `l/s` and `cfm` for the other. A schedule totals them, its heading saying the unit (W and
m³/h in the `schedule` command's reply and its `metric` files, which tell what is stored), and a tag says it with the number, one its
family draws too (`family::said_as`). A `{label}` in a model family's own symbols says kW and m³/h with no unit whatever the project's,
as it says areas in m². The Rune window's Family Types takes what is stored, W and m³/h, as it takes lengths in mm. A formula sees the watts and the m³/h as plain numbers, and a project parameter made from one is a
Number.

A shared parameter file's `HVAC_COOLING_LOAD`, `HVAC_POWER` and `HVAC_AIR_FLOW` come in as these kinds.

## IFC

| Element | Written as |
|---|---|
| Hanger | `IfcDiscreteAccessory` `USERDEFINED`, object type `Hanger`, its parameters in `BIMCraft_FamilyParameters` |
| Power | `IfcPowerMeasure` in the family's own set, in watts |
| Airflow | `IfcVolumetricFlowRateMeasure` in the family's own set, in m³/s |

Only a file that holds a power or an airflow, a shared nested family's included, declares the watt and m³/s. An occurrence's own value
stands over its type's, and what is read counts towards the values a project holds. Read back, both are parameters of their kind in the
family that comes in, and a hanger is of its category with its shape. What IFC has no place for is lost: what it held, so its rod no
longer follows.

## Tests

`hanger_tests.rs` and `hvac_tests.rs` drive all of it through commands. After touching this area, validate the IFC (`ci/validate_ifc.py`) and look at a
plan, a section and the 3D view of a hung duct.
