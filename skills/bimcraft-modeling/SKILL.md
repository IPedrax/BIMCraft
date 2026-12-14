---
name: bimcraft-modeling
description: Find and use BIMCraft's non-obvious modeling capabilities through the command catalog: wall profiles, glazed gables, non-rectangular openings, shape editing and adaptive families. Use when a task mentions a feature that does not show up under the command name you guessed, or before concluding BIMCraft cannot do something.
---

# BIMCraft modeling cheat sheet

Do not conclude that a capability is missing because `list_commands` with a guessed word returns `[]`. The catalog is
searchable by the words of the task, and two read-only commands say what the program can do and which fields each element
accepts:

- `list_commands {"filter": "профиль"}` or `{"filter": "wall profile"}` searches ids, labels, menus, shortcuts, English and
  Russian keywords, task phrases and `see_also` links. `docs: true` also searches parameter text; `brief: true` keeps only
  id, label and menu.
- `capabilities` (optionally `topic`) lists task questions, the commands that answer them and the docs that explain them.
- `schema {"category": "wall"}` lists every writable field with kind, constraint and a concrete example; `schema
  {"command": "edit_profile"}` describes one command's parameters, limits, example, `since` and `see_also`.
- `bimcraft-cli commands --search "<words>"` and `bimcraft-cli schema wall` offer the same from a terminal.

## Non-obvious capabilities

- **Wall profile (revised shape in elevation):** `edit_profile {id, profile | sketch | reset}`. `profile` is an outline
  followed by any holes, loops of `[along, up]` mm measured from the wall's start and base. The wall must be straight,
  upright, not in a curtain wall's cell, and unattached unless it is a curtain wall. A triangular glazed gable 8400 × 2941
  attached to a roof: `profile: [[[0,0],[8400,0],[4200,2941]]]`. `modify {id, profile}` is the same operation.
- **Glazing / curtain wall with an arbitrary outline:** `glazing {points, height?, profile?, sketch?, ...}` creates a curtain
  wall of the project's curtain wall type (`Curtain Wall` by default) and applies a profile in one step:
  `glazing {"points": [[0,0],[8400,0]], "height": 2941, "profile": [[[0,0],[8400,0],[4200,2941]]]}`. Edit its parts with
  `curtain_part`, `curtain_grid`, `curtain_segment`, `curtain_parts` and `curtain_panel_wall`. A new curtain wall type is
  `type {category: "wall", name, curtain: {columns, rows, panel, mullion, ...}}`.
- **Non-rectangular opening:** `opening {id, profile | sketch | reset}` cuts a triangular or other opening in a wall by
  adding a hole loop inside the outline in the same profile; `shaft` cuts through floors, ceilings and roofs. `door` and
  `window` add family openings in a wall.
- **Shape editing (floors and flat roofs):** `edit_shape {id, points?, lines?}` sets point heights and split lines;
  `add_point`, `add_split_line`, `reset_shape` change one thing; `falls {id, drains, fall}` slopes a flat roof or floor to
  drains, e.g. `falls {"id": 100006, "drains": [[4000,3000]], "fall": 1.5}`. `schema {"category": "wall"}` shows the
  schema pattern; zoomed floors and roofs carry `shape`.
- **Adaptive families:** `adaptive_capture` records reference frames; `adaptive_place` places up to 1000 instances by
  frames in one undo step; `adaptive_move` moves one adaptive point; `adaptive_evaluate` reports placement, dependencies
  and diagnostics.

When a `modify` field is misspelled, the error names the nearest field ("did you mean `profile`?") and points at
`schema {category: "<category>"}`.
