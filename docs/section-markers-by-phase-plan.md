# Section markers by phase

To show a renovation properly, the same cut is duplicated per phase — one
section view for Existing, one for Demolition, one for New Construction. The
section views themselves work, each showing its phase. What did not work was
the marker in plan: all the markers landed on top of each other in every plan
view, overlapping and unreadable, and on a sheet every viewport carried every
phase's marks.

## Why it happened

A section already had a phase — it is a view, with the same graphics a plan
has — but nothing read it for the marker: sections and elevations showed on
every plan, unconditionally.

## The behaviour

- **A section or elevation set to a phase shows its marker only in plans of
  that phase** — the phase the plan shows, declared or its last. One naming
  no phase shows on every plan, as it always has, so existing projects look
  as they do now. Ceiling plans, details and sheets inherit the rule from
  the plan drawing; there is no separate rule for a viewport, so on a sheet
  all the marks appear, each in its own phase's viewport.
- **Nothing ties a section to a view name or to a phase.** Name and phase
  are the user's, set by hand: a cut is born "Section 1", naming no phase,
  and marks every plan until the user declares its phase. Changing a
  section's phase, duplicating it, or renaming a phase renames nothing — a
  phase can be reorganised later to arrange the plans, and the name must
  not chase it. What the system guarantees is only the marker rule above:
  declare a section's phase, or change it, and its marker moves to that
  phase's plans.
- **A project without phase control is unchanged.** No phase declared on
  views or sections, every cut marks the same plan, as today; the rule
  filters only when a phase is declared on both sides.
- **No mandatory order.** Cuts can be made at any point of the project:
  cuts first and views duplicated after, or views duplicated first and cuts
  after, behave the same. Duplicating asks nothing; the copy clones the
  phase, and setting the copy to another phase moves its marker to that
  phase's plans.
- Elevations take the same behaviour, being the same element and drawing
  path. The view's name and the marker's are one name, as before.

Nothing changes inside the section views: they already resolve openings and
compositions by their own phase, and a section set to a phase presents that
phase's data.
