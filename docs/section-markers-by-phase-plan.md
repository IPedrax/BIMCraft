# Section markers by phase

To show a renovation properly, the same cut is duplicated per phase: Section 1
- Existing, Section 1 - Demolition, Section 1 - New Construction. The section
views themselves work, each showing its phase. What did not work was the
marker in plan: all three markers landed on top of each other in every plan
view, overlapping and unreadable.

## Why it happened

A section already had a phase — it is a view, with the same graphics a plan
has — but nothing read it for the marker: sections and elevations showed on
every plan, unconditionally. And a new cut inherited nothing from the plan it
was drawn in: it was born naming no phase (showing the project's last) and
named just "Section 1", the phase suffix being manual renaming.

## The behaviour

- **A section or elevation set to a phase shows its marker only in plans of
  that phase** — the phase the plan shows, declared or its last. One naming
  no phase shows on every plan, as it always has, so existing projects look
  as they do now. Ceiling plans, details and sheets inherit the rule from
  the plan drawing; there is no separate rule for a viewport.
- **Creation inherits the plan it is cut in.** The `section` and `elevation`
  commands take `view`, the plan of origin; from a plan naming a phase, the
  member inherits that phase and its phase filter, and is named for it —
  "Section 1 - Existing", the number free across phases — unless a name is
  given. From a plan naming no phase, or with no `view`, it is born as
  before.
- **Duplicating asks nothing.** The copy clones the phase; changing the
  copy's phase in its properties renames it for the new phase when its name
  is still the generated one (`Section 1`, `Section 1 - Demolition`,
  `Section 1 - Demolition Copy 1`). A name written by hand is never touched,
  and a generated name that would collide keeps its name and changes phase
  alone. Renaming a phase carries generated names with it.
- Elevations take the same behaviour, being the same element and drawing
  path. The view's name and the marker's are one name, as before.

Nothing changes inside the section views: they already resolve openings and
compositions by their own phase.
