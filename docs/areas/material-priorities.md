# Material priorities

Elements that overlap cut each other by what they are made of, as Archicad's building materials do: concrete runs through
brick, a wall's core stands on the slab while its finish passes the slab's edge or stops at it. A project turns it on; off,
each element is whole but for what Join Geometry says. The code is `crates/core/src/priority.rs`.

## The number

A material's `priority` is 0 (the weakest) to 999. The `material` command sets one, `material_priorities {set}` several, and
Manage > Materials has a slider and a field for it. A material that says nothing counts as 500, and so does a layer of no material or
a wall, floor, roof or ceiling type of no layers; a column, a beam or a footing of no material counts as 900, since it carries
(`priority::UNSET`, `CARRIES`). The starter library's have theirs (`priority::STARTER`): what carries is stronger than what fills, what
fills than what finishes. They are a place to start, not a standard's numbers.

`material_priorities {on: true}`, or **Priority-based intersections** in the Materials window's footer, turns the cutting on for the project. A project from
before format 46 has it off and its materials say nothing: turned on the first time, the starter's materials that have no
priority are given their own, and its structural column and footing types that name no material are given one: metal for a
steel section, concrete for a type named so and for a footing. Nothing in an existing project changes until then.

Column, structural column and footing types have a `material`, as beams' have: the `type` command and Edit Type set it, and the 3D
view, schedules and IFC show it.

While a project has it on, Edit Type and a floor's Instance Composition show how strong each layer's material is in a Priority
column, to read (`typeprops::priority_label`); a column's, a beam's or a footing's type has it as a row under Material. The
window is as much wider as the column. A ramp's or a toposolid's layers show theirs too, though those cut nothing.

Whichever tool changes one, it is the project's (`Material::priority`, `Model::material_priorities`): saved, undone, sent to
Co-Work's guests, copied with a duplicated material.

## Who keeps what

A skin is a layer of a compound element, or the whole of an element with none. Where two elements' skins overlap, one keeps the
volume and the other loses it. The first of these that tells them apart decides:

1. the higher priority;
2. the kind of element: column, beam, footing, floor, wall, roof, ceiling;
3. the GUID, the lower one.

It is one order over all the skins of the project, so every point has one owner, whatever order the elements were made in.
A pair joined by hand (`join_geometry`) keeps that join's order: it is the exception to the rule.

Taking part: walls, floors, roofs, ceilings, columns of both kinds, beams, footings. Not: curtain walls and their panels,
doors, windows, components, stairs, railings, the ground, pipes and ducts, and shapes that came in from a file.

## IFC

Bodies are exported whole, as elements joined with Join Geometry are. A layer's priority goes out as
`IfcMaterialLayer.Priority`, which IFC4 counts out of 100, when the project uses them.
