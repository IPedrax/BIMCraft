# Section markers by phase, names by their plan

To show a renovation properly, the same cut is duplicated per phase, in plans
named for each stage: Section 1 - Casa-Atual, Section 1 - Casa-Demolicao,
Section 1 - Casa-Reforma. The section views themselves work, each showing its
phase, and a cut still shows the whole section, across levels as it always
has. What did not work was the marker in plan — all the markers landed on top
of each other in every plan view — and the name: it was manual renaming, and
renaming a plan renamed none of its sections.

## Why it happened

A section already had a phase — it is a view, with the same graphics a plan
has — but nothing read it for the marker: sections and elevations showed on
every plan, unconditionally. And a new cut inherited nothing from the plan it
was drawn in: it was born naming no phase (showing the project's last), named
just "Section 1", and tied to nothing, so no rename could reach it.

The name is the plan's, not the phase's: a phase can be changed later just to
organise the plans, and a name taken from it would go stale. The behaviour
mirrors the ceiling plan, which is born with its plan's name, follows a rename
of the plan until it is renamed itself, and comes with a duplicated plan under
the copy's name.

## The behaviour

- **A section or elevation set to a phase shows its marker only in plans of
  that phase** — the phase the plan shows, declared or its last. One naming
  no phase shows on every plan, as it always has, so existing projects look
  as they do now. Ceiling plans, details and sheets inherit the rule from
  the plan drawing; there is no separate rule for a viewport. The tie to the
  plan of creation does not narrow the cut: the section view shows the whole
  section, as before.
- **Creation ties the cut to the plan it is made in.** The `section` and
  `elevation` commands take `view`, the plan of origin (`Section::origin`, as
  an annotation names its view). The member is named for that plan —
  "Section 1 - Casa-Atual", the number free for that plan alone, so the same
  cut in two plans keeps its number — unless a name is given. From a plan
  naming a phase it also inherits that phase and its phase filter; the phase
  is then the section's own, changed in its properties without renaming it.
  With no `view`, it is born as before, tied to none.
- **Renaming a plan renames its tied sections** whose names are still the
  generated ones, in the same step. A name written by hand is never touched,
  and a generated name that would collide keeps its name. Renaming a phase
  renames no section.
- **Duplicating asks nothing.** A duplicated section takes the next of its
  plan's names. A duplicated plan copies the sections and elevations tied to
  it, tied to the copy and named for it — a dependent view copies none, as it
  shows its parent's.
- **The plan going leaves its sections standing**, tied to none, name and
  phase kept — unlike a ceiling plan, a section is a view of its own, with
  annotation of its own, and does not go with its plan.
- Elevations take the same behaviour, being the same element and drawing
  path. The view's name and the marker's are one name, as before.

File format 59 (`Section::origin`); a file of 58 opens with its sections
untied, keeping the names they have. Nothing changes inside the section
views: they already resolve openings and compositions by their own phase.

Known limit: the snap on a section's line stays live in a plan where its
marker is hidden — the phase rule is one of drawing (and of framing, which
reserves no room for a hidden marker), not of invisibility.
