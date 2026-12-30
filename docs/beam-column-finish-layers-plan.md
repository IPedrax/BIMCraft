# Beam and column finish layers by project phase

Implemented design for PR #1222. The case is a real renovation model: walls
gained a finish by phase and the beams and columns crossing the same facade
stayed bare, because they could not take finish layers at all.

## Design

- A **structural column** and a **beam** carry a composition snapshot per
  project phase on the instance, as floors and walls do: Demolish explicit per
  layer, inherited forward, consumers without a view reading the last phase,
  and no snapshot meaning exactly the bare member of before.
- The snapshot holds **finishes only**, per side. The section is the structure
  and no snapshot adjusts it. Each side's stack grows outward from the
  structural face, which stands where it was drawn.
- Sides are named in the element's own frame, as paint names a column's faces:
  a column's `left`/`right`/`front`/`back`; a beam's `left`/`right` by its
  start-to-end direction, `bottom`, its soffit, and `top`, the face over it —
  four sides, as a column has. The name is the identity: mirroring or
  redrawing a beam the other way does not move a finish to the other physical
  side.
- A face **held against a wall or a floor** in a phase is offered no finish
  there and setting one is refused, on every side alike: a beam's top against
  the floor over it is offered none and a top standing free is; a soffit held
  on a wall is offered none either. Demolish what holds it and the finish goes
  on in the phase the face stands free.
- Finishes of two sides of one member meet at the corner on the diagonal, with
  no overlap and no gap, whatever their thicknesses. A finish **stops at an
  obstacle** — a wall, a column, another beam, a floor — instead of running
  into it, meeting a neighbour member at its finished face.
- A layer marked **Demolish** stands in its snapshot's phase at its real
  thickness, drawn with the demolished override, and is gone from later
  phases without needing a snapshot there.
- A finish **laid in a phase is new work there** and existing after, read from
  that side's build-up before it: a layer the earlier build-up cannot answer
  for — added, or laid again after its like was demolished — is new in the
  phase its snapshot stands in. Where the build-up cannot tell (a finish
  replaced by one like it, no demolition marked), the designer marks the
  layer **New** in the dialog; the mark belongs to its phase and is not
  seeded into a later one. The new finish is painted by the phase filter in
  plan, section and 3D, as a new element is; a new project draws it solid red
  where a filter overrides it, and an existing project opens with no override
  for new work until its designer defines one.
- **Room area** is measured to the finished face (last phase, as a room has no
  phase of its own). **Quantities** keep the core's concrete volume apart: each
  finish layer is its own item per face in `quantities` (`finishes`), in
  `element_json`, and in a material takeoff (categories `structuralcolumn` and
  `beam`, rows carrying `side`).
- With material priorities on, the core and each finish layer take part
  separately: the core keeps its strength, a finish layer counts by its own
  material and never inherits the core's 900.
- The dialog follows the floor/wall one: Edit Type first and Edit Instance
  Composition after it, on the line below the label; icon in the title,
  Priority column where the project goes by priorities, Cancel/Apply at the
  right; phase and side chosen before the layer grid; "apply to all sides" as
  a convenience, skipping held sides. One sitting configures the phases and
  sides in any order — there is no right sequence — and the final **Apply**
  writes the phases edited, together; a phase merely looked at is not written,
  and removing a phase's snapshot is held until Apply like any other edit.
- The command is `member_composition` (`{id, phase?, side?, layers?, sides?,
  clear?}`), reading or setting one side or several in one phase.

## Scope of this version

Only a rectangular structural column and a rectangular beam take finishes. An
architectural column, a footing, a round section, a steel profile, a beam
turned about its own axis, an upright beam and a member still drawn in an
imported shape stay bare, and the dialog and command say why. These can be
revisited when a case needs them.

## Known limits

- IFC export still writes the member's core section and core `NetVolume`; the
  finish is not exported as geometry or as a covering yet.
- A beam finish that meets an obstacle covering only part of its width or
  height stops for that whole stretch (the band is one section carried along
  the beam), rather than notching around the partial obstacle.
- An inclined beam's finish is square to its axis, while its core is a prism
  with upright faces; on a steep beam the two can differ slightly at the
  interface. Level beams are exact.
- Room area reads the last phase, as rooms have no phase; a plan in an earlier
  phase draws the member of that phase but the room label follows the last.
