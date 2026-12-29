# HVAC: capacity and airflow

Ducts, their fittings and their routing are [routing](routing.md)'s, and the families that condition air are of the category
`mechanical` ([families](families.md)). This is the two kinds a family's parameter needs to say what
a unit does. Nothing here sizes anything: there is no load calculation and no duct sizing.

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
| Power | `IfcPowerMeasure` in the family's own set, in watts |
| Airflow | `IfcVolumetricFlowRateMeasure` in the family's own set, in m³/s |

Only a file that holds a power or an airflow, a shared nested family's included, declares the watt and m³/s. An occurrence's own value
stands over its type's, and what is read counts towards the values a project holds. Read back, both are parameters of their kind in the family that
comes in.

## Tests

`hvac_tests.rs` drives all of it through commands. After touching this area, validate the IFC (`ci/validate_ifc.py`).
