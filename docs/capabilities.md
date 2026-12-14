# Capabilities

The capability index answers "what can BIMCraft do?" for questions asked in task words. `capabilities` returns
the same rows as JSON, and the catalog search (`list_commands`) finds the commands by their keywords, phrases
and `see_also` links.

## profile

How do I cut a non-rectangular hole or shape a wall, such as a triangular gable with a glazed fronton?

- Commands: `edit_profile`, `opening`, `glazing`, `modify`
- Docs: `docs/areas/levels-walls-roofs.md`

## glazing

How do I glaze a triangular gable or another arbitrary outline with a curtain wall?

- Commands: `glazing`, `edit_profile`, `wall`, `curtain_part`, `curtain_grid`, `curtain_segment`, `curtain_panel_wall`, `type`
- Docs: `docs/areas/curtain-walls.md`, `docs/areas/levels-walls-roofs.md`

## opening

How do I cut a triangular or other non-rectangular opening in a wall, floor or roof?

- Commands: `opening`, `edit_profile`, `shaft`, `door`, `window`, `edit_boundary`
- Docs: `docs/areas/levels-walls-roofs.md`

## shape-editing

How do I slope a flat floor or roof to drains, add points or split lines, or reset its shape?

- Commands: `edit_shape`, `add_point`, `add_split_line`, `reset_shape`, `falls`
- Docs: `docs/shape-editing.md`, `docs/areas/levels-walls-roofs.md`

## curtain-walls

How do I edit curtain wall panels, mullions, grids and segments?

- Commands: `curtain_part`, `curtain_grid`, `curtain_segment`, `curtain_parts`, `curtain_panel_wall`, `glazing`
- Docs: `docs/areas/curtain-walls.md`

## adaptive-families

How do I place and move adaptive components by their points?

- Commands: `adaptive_capture`, `adaptive_place`, `adaptive_move`, `adaptive_evaluate`, `family`
- Docs: `docs/areas/adaptive-families.md`

## Anchor scenario (ТЗ-082): a glazed triangular gable

1. `list_commands {"filter": "треугольный фронтон"}` or `{"filter": "glazing"}` finds `edit_profile` and `glazing`.
2. `schema {"category": "glazing"}` lists the curtain wall's fields, including `profile` with the triangular example.
3. `glazing {"points": [[0,0],[8400,0]], "height": 2941, "profile": [[[0,0],[8400,0],[4200,2941]]]}` makes the
   glazed gable directly; `edit_profile` sets the same profile on an existing plain or curtain wall, and
   `opening` cuts a triangular hole with a second loop in the same `profile`.
