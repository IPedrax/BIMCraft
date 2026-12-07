# Scope boxes

A scope box, as Revit's: a named outline in plan, standing between two heights. Grids, levels and views can be put on a box,
and they follow it. The code is in `crates/core/src/scope_box.rs`, its engine tests in `scope_box_tests.rs`, and its grips in
the window in `crates/ui-egui/src/scope_box.rs`.

## The element

`Element::ScopeBox` holds these fields:

- `name`: unique among the scope boxes; a new box is `Scope Box N` unless named.
- `outline`: any simple ring of 3 to `MAX_POINTS` corners, kept counter-clockwise (`keep` winds it). It can be a
  rectangle, an L, or any other shape.
- `bottom` and `top`: elevations in mm.
- `hidden_in` and `shown_in`: views, held by GUID.

A box made with `min` and `max` is a rectangle, turned `rotation` degrees about its middle. A box made from a `sketch` is the
sketch solved into one ring. A box's default heights run from 1000 mm under the lowest level to 4000 mm over the highest
(`BELOW`, `ABOVE`).

`Model::check` calls `scope_box::check`, which checks:

- the box itself: its name, its corners (finite and within `MAX_COORD`), its area, that its ring is simple (`site::check`)
  and that its top is above its bottom;
- that each view in `hidden_in` and `shown_in` is a view, and no view is in both;
- what is on a box: a level must stand between the box's heights, and a grid must cross the box.

A nonzero offset on a datum with no box is an error. ScopeBox is in `check_changed`'s `shared` list, so a change to one
checks the whole model, because the rules span the box and what follows it.

## What follows a box

The references are GUIDs, listed in `visit_refs!`:

| Element | Field | What it takes from the box |
|---|---|---|
| Grid | `scope_box`, `start_offset`, `end_offset` | Its `start` and `end` are where its line first enters the outline and last leaves it (`ScopeBox::chord`). The start is moved `start_offset` back, the end `end_offset` on. A positive offset reaches past the boundary, a negative one stops inside it. |
| Level | `scope_box`, `start_offset`, `end_offset` | Its `extent` is the box's plan bounds, its south-west corner `start_offset` out and its north-east corner `end_offset` out. |
| Level | `view_scope_box` | Its own floor plan's `crop`, the box's bounds. |
| PlanView | `scope_box` | Its `crop`, the box's bounds. |
| Section, Elevation | `scope_box` | Its `start` and `end` cover as much of its line as the box spans, and its crop is the box's heights (`section_frame`). |
| View3D | `scope_box` | Its section box, the box's bounds and heights. |

The datums keep their extents as they always have. `scope_box::keep` rewrites them after every undoable command, in
`Session::execute`, before `elevation::keep`. So everything that reads a grid's ends or a level's extent stays right:
snapping, sections, the 3D view, IFC. The pass only looks at:

- elements that changed and follow a box, and
- what points at a box that changed (`lookup.referrers`).

It never walks every element.

A box that is moved, rotated, mirrored, scaled, copied, edited with `modify {outline, bottom, top}`, given a new edge with
`scope_box_edge`, or redrawn with `edit_boundary` takes what is on it along, in every view at once. The same box can crop
any number of views, and duplicating a view keeps its box.

When a box is deleted, what followed it is released: the references are cleared, a datum's offsets go back to 0 and the
extents stay where they were. Both delete paths do this (`delete_indexed` through referrers, and `delete_from_scratch`).

## Commands

- `scope_box {outline | sketch | min, max, rotation?; name?, bottom?, top?}` makes a box. It returns `id`, `name` and
  `bounds`.
- `scope_box_edge {id, edge, offset | to}` moves edge `edge` (from corner `edge` to the next) square to itself. The edges
  on either side keep their lines, so a rectangle stays a rectangle, turned or not.
- `modify {ids, scope_box: id | null, start_offset, end_offset}` puts a grid or a level on a box, or takes it off. For views
  it is `scope_box`, and a level's own plan uses `view_scope_box`.
- `elements` gives a box's `bounds`, `area_m2`, its numbered `edges` (`{edge, from, to, length}`) and `followed_by`.

## Drawing

- **Plans** draw a box in violet, dash-dot (`render::SCOPE_BOX`), with its name above its northernmost corner. A plan draws
  it while the plan's cut is between the box's heights, unless `hidden_in` names the view; `shown_in` names views that draw
  it anyway. Visibility/Graphics' Scope Boxes category (an annotation category) hides every box. A box can be picked, and
  snapping finds its corners and midpoints. Its edges are alignment lines.
- **Sections** draw a box as a rectangle, as far as the section's line crosses it and between the box's heights. A grid on
  a box is drawn as tall as the box.

## The desktop

- **View > Create > Scope Box** draws a box with two corners in a plan, then selects it.
- When a box is selected, its grips show: corner squares, whose drag runs `modify {outline}`, and edge-middle circles,
  whose drag runs `scope_box_edge {to}`. Both snap as a drawn point does, never to the box itself.
- **Edit Boundary** redraws a box in sketch mode, so a rectangle can become an L.
- **Properties** shows the box's name, bottom, top, area and what follows it. A grid or a level shows a Scope Box
  drop-down, with Start Offset and End Offset once it is on a box. A plan, a section, an elevation or a 3D view shows its
  Scope Box. Taking a datum off its box resets its offsets.

## Files

A file holds the fields only when they are set, so a project without scope boxes is written as before. No `FORMAT` bump
was needed: an older version leaves the box and the fields out (`left_out`) and keeps the extents as stored.

## Not done yet

- Boxes drawn in 3D views.
- A turned box crops a plan to its axis-aligned bounds, not to the turned outline.
- Dimensions to a box's edges.
