# Scope boxes

A scope box, as Revit's: a named rectangle in plan, standing between two heights. Grids, levels and views can be put on a
box, and they follow it. The code is in `crates/core/src/scope_box.rs`, its engine tests in `scope_box_tests.rs`, its 3D
handles in `handles.rs`, and its grips in the window in `crates/ui-egui/src/scope_box.rs`.

## The element

`Element::ScopeBox` holds these fields:

- `name`: unique among the scope boxes; a new box is `Scope Box N` unless named.
- `outline`: always a rectangle, its four corners kept counter-clockwise (`keep` winds it). It may be turned to any angle.
- `bottom` and `top`: elevations in mm.
- `hidden_in` and `shown_in`: views, held by GUID.

A box is always a rectangle, so that its faces stand square and plumb: the sections and elevations on a box stand on its
faces, and a sketched outline could make faces that no view can stand square to. So there is no sketch: `scope_box` takes
`min`, `max` and a `rotation` about the middle, and refuses `outline` and `sketch`, and `edit_boundary` refuses a box. The
outline is changed in every other way: an edge moved (`scope_box_edge`, a grip, Align), or the box moved, turned, mirrored,
scaled or copied. A box's default heights run from 1000 mm under the lowest level to 4000 mm over the highest (`BELOW`,
`ABOVE`).

`ScopeBox::turn` is the box's angle, edge 0's direction brought into (-45°, 45°]: the angle that stands the box upright.
`elements` gives it as `turn`, and Properties shows it as Rotation.

`Model::check` calls `scope_box::check`, which checks:

- the box itself: its name, four corners (finite and within `MAX_COORD`), each corner square within 0.01 mm
  (`is_rectangle`), its area, and that its top is above its bottom;
- that each view in `hidden_in` and `shown_in` is a view, and no view is in both;
- what is on a box: a level must stand between the box's heights, a grid must cross the box, and a section or an elevation
  must look square to the box's sides (`fits`, which the Properties drop-down uses to offer only the boxes a view fits).

A nonzero offset on a datum with no box is an error. ScopeBox is in `check_changed`'s `shared` list, so a change to one
checks the whole model, because the rules span the box and what follows it.

## What follows a box

The references are GUIDs, listed in `visit_refs!`:

| Element | Field | What it takes from the box |
|---|---|---|
| Grid | `scope_box`, `start_offset`, `end_offset` | Its `start` and `end` are where its line first enters the outline and last leaves it (`ScopeBox::chord`). The start is moved `start_offset` back, the end `end_offset` on. A positive offset reaches past the boundary, a negative one stops inside it. |
| Level | `scope_box`, `start_offset`, `end_offset` | Its `extent` is the box's plan bounds, its south-west corner `start_offset` out and its north-east corner `end_offset` out. |
| Level | `view_scope_box` | Its own floor plan's `crop`, the box exactly, in the plan's turned frame (below). |
| PlanView | `scope_box` | The same. |
| Section, Elevation | `scope_box` | Its `start` and `end` cover as much of its line as the box spans, and its crop is the box's heights (`section_frame`). A box turned turns it with it, about the box's middle, so it stays square to the box. |
| View3D | `scope_box` | Its section box, the box's bounds and heights. |

The datums keep their extents as they always have. `scope_box::keep` rewrites them after every undoable command, in
`Session::execute`, before `elevation::keep`. So everything that reads a grid's ends or a level's extent stays right:
snapping, sections, the 3D view, IFC. The pass only looks at:

- elements that changed and follow a box, and
- what points at a box that changed (`lookup.referrers`).

It never walks every element. A section the command changed itself isn't turned again with its box.

When a box is deleted, what followed it is released: the references are cleared, a datum's offsets go back to 0 and the
extents stay where they were. Both delete paths do this (`delete_indexed` through referrers, and `delete_from_scratch`).

### A plan turned with its box

A plan on a turned box turns on screen by `-turn`, so the box stands upright (`scope_box::crop_turn`, which
`render::view_angle` asks before True North). Its crop is held in that turned frame: `l.crop` is `bounds_turned`, the box's
bounds turned back, and `render::Crop` (`lo`, `hi`, `turn`) is what the drawing crops to, tests points against (`inside`),
clips lines by (`clip`) and outlines (`corners`, in model terms). A plan that isn't on a box keeps its axis-aligned crop.

## Commands

- `scope_box {min, max, rotation?; name?, bottom?, top?}` makes a box. It returns `id`, `name` and `bounds`.
- `scope_box_edge {id, edge, offset | to}` moves edge `edge` (from corner `edge` to the next) square to itself. The edges
  on either side keep their lines, so the box stays a rectangle, turned or not.
- `align {id, reference, line}` with a box's edge as `line` moves that edge alone to the reference.
- `modify {ids, scope_box: id | null, start_offset, end_offset}` puts a grid or a level on a box, or takes it off. For views
  it is `scope_box`, and a level's own plan uses `view_scope_box`. `modify {id, bottom, top}` sets its heights;
  `modify {outline}` takes another rectangle.
- `modify {id: view, crop_visible}` shows or hides a plan's, a section's or an elevation's crop region (Crop Region Visible,
  on by default and left out of a file while on).
- `elements` gives a box's `bounds`, `area_m2`, `turn`, its numbered `edges` (`{edge, from, to, length}`) and `followed_by`.

## Drawing

- **Plans** draw a box in violet, dash-dot (`render::SCOPE_BOX`), with its name above the corner highest on screen. A plan
  draws it while the plan's cut is between the box's heights, unless `hidden_in` names the view; `shown_in` names views that
  draw it anyway. Visibility/Graphics' Scope Boxes category (an annotation category) hides every box. A box can be picked,
  and snapping finds its corners and midpoints. Its edges are alignment lines.
- **Sections** draw a box as a rectangle, as far as the section's line crosses it and between the box's heights. A grid on
  a box is drawn as tall as the box.
- **3D views** draw a box's twelve edges only, never a solid (`view3d::scope_boxes`, `box_marks`), as the levels' planes are
  drawn: clipped to the section box, hidden behind what's in front, on both the processor and the graphics card
  (`marks_cut`). An edge is too fine and dashed to click on its pixels, so a click or a hover within the pick distance of
  one picks the box (`view3d::box_at`), unless the surface the picture shows there stands in front of it. Their colour, weight and pattern are the Scope Boxes category's projection line in the view's
  Visibility/Graphics (`Look::projection_line`, `box_style`): violet and dash-dot unless it says otherwise; hidden there, they
  aren't drawn.

## The desktop

- **View > Create > Scope Box** draws a box with two corners, then selects it. In a turned plan the box is upright on screen,
  turned back as far as the plan.
- When a box is selected in a plan, its grips show: corner squares, whose drag moves the two edges that meet there, and
  edge-middle circles, whose drag runs `scope_box_edge {to}`. Either way it stays a rectangle. Both snap as a drawn point
  does, never to the box itself.
- When a box is selected in a 3D view, an arrow stands on each of its six faces (`handles::of`, `handles::arrow`): a side's
  drag runs `scope_box_edge`, the top's and bottom's `modify {top}` and `modify {bottom}`, with the box shown as it would
  stand meanwhile (`handles::preview`).
- **Properties** shows the box's name, bottom, top, area, rotation and what follows it. A grid or a level shows a Scope Box
  drop-down, with Start Offset and End Offset once it is on a box. A plan, a section, an elevation or a 3D view shows its
  Scope Box, and a plan, a section or an elevation its Crop Region Visible. Taking a datum off its box resets its offsets.
- A view on a box shows the box's crop region with no grips, since the box sets it; with Crop Region Visible off, no region
  is shown.

## Files

A file holds the fields only when they are set, so a project without scope boxes is written as before. No `FORMAT` bump
was needed: an older version leaves the box and the fields out (`left_out`) and keeps the extents as stored.

## Not done yet

- A 3D view's section box on a turned scope box is the box's axis-aligned bounds.
- A turned plan's underlay and callouts aren't cropped in its turned frame.
- Box-select in 3D doesn't take scope boxes.
- Dimensions to a box's edges.
