<p align="center">
  <img alt="BIMCraft" src="assets/app-icon/bimcraft.svg" width="128">
</p>

<h1 align="center">BIMCraft</h1>

<p align="center">
  <b>Building information modeling; an open-source, clean-room take on the Autodesk Revit workflow, rebuilt in pure Rust.</b>
</p>

<p align="center">
  Model a building the way Revit does: levels, walls, doors and windows, floors and ceilings, rooms, columns, stairs,
  ramps and railings, roofs and shafts that know about each other. Draw plans, sections, elevations and a 3D view from them, lay them out on sheets, and read and
  write IFC. Every action is a command, so agents can drive it as well as you can.<br>
  <i>By IPedrax.</i>
</p>

<p align="center">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-167A63?style=flat-square&logo=rust&logoColor=white">
  <img alt="IFC2x3 and IFC4 import and export" src="https://img.shields.io/badge/IFC-import%20%C2%B7%20export-1F9D7F?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-167A63?style=flat-square">
  <img alt="Agent-drivable over MCP" src="https://img.shields.io/badge/agents-MCP-1F9D7F?style=flat-square">
  <img alt="Status: early development" src="https://img.shields.io/badge/status-early%20development-f07a3a?style=flat-square">
</p>

<br>

<p align="center">
  <img src="https://github.com/user-attachments/assets/5d5dbb90-f4b8-47d2-afd4-a2df47f24708" alt="The BIMCraft desktop app on the sample house in 3D: an exterior wall selected, its layers in Properties, the Modify | Walls tab on the ribbon, the brick textured in courses, a timber door and a chair inside, and the Project Browser with its plans, elevations, sections, schedules and sheets" width="100%">
  <br><sub><b>The sample house in 3D</b> (<code>bimcraft --sample</code>): a wall selected, with its layers, its constraints and the roof it is attached to in Properties.</sub>
</p>

https://github.com/user-attachments/assets/46488109-fdc4-4ce5-a6bd-92b3b95af16c

<p align="center">
  <sub><b>BIMCraft in 34 seconds</b> (AI-generated voiceover; <a href="docs/video/showcase.mp4">download the mp4, 8.4 MB</a>): the sample house built from 58 lines of text, its plans, sections, sheets and 3D view, a wall moved with its doors and room areas following, IFC in and out, and an agent building a house over MCP.</sub>
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> ·
  <a href="#why-bimcraft">Why BIMCraft</a> ·
  <a href="#built-for-big-projects">Performance</a> ·
  <a href="#what-works-today">What works today</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#the-desktop-app">The desktop app</a> ·
  <a href="#drive-it-from-agents-mcp-and-the-cli">Agents, MCP and the CLI</a> ·
  <a href="#contribute">Contribute</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="#license-and-credits">License and credits</a>
</p>

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/looks.png" alt="A five-storey office building in the 3D view, split into four bands showing the Light, Dark, Midnight and Dracula looks of the window, with solar panels on the roofs and furnished floors"></td>
    <td width="50%"><img src="docs/images/screenshots/bimcraft-profile.png" alt="BIMCraft's own profile in dark mode: the Tools palette with a rail of icons on the left, the Inspector under it, the Navigator on the right, and a room box in 3D with its section box"></td>
  </tr>
  <tr>
    <td><sub><b>Your look.</b> Light, Dark, Midnight, Dracula and more, with your own accent and panel colours.</sub></td>
    <td><sub><b>Three profiles.</b> Choose BIMCraft's palettes, the Rev ribbon or the Archicad-style toolbox, Info Box and Navigator.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/edit-tools.png" alt="The ribbon in Edit Tools mode: every tool with a check box to keep or hide it, and Done at the right"></td>
    <td width="50%"><img src="docs/images/screenshots/room-floor-ceiling.png" alt="A room selected in 3D, its volume shown in blue, and Properties with its connected floor and ceiling, upper limit, area, perimeter and volume"></td>
  </tr>
  <tr>
    <td><sub><b>Edit Tools.</b> Hide the tools you never use; Find (Ctrl+K) still reaches them.</sub></td>
    <td><sub><b>Rooms that build.</b> A room makes its floor and ceiling and keeps them connected; area, perimeter and volume follow.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/curtain-wall-pattern.png" alt="The Edit Pattern dialog of a curtain wall: column and row sizes, fit and justification, borders and corner mullions, and a preview where a spandrel panel is picked"></td>
    <td width="50%"><img src="docs/images/screenshots/splines.png" alt="A plan with a control-point spline and its dashed control polygon selected, and a spline drawn through points beside it"></td>
  </tr>
  <tr>
    <td><sub><b>Curtain walls.</b> Grids, borders, corner mullions and panel types, picked right in the preview.</sub></td>
    <td><sub><b>Splines.</b> By control points or through points; cut them, or explode them into polylines.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/materials.png" alt="The Materials window on Brick: the library with favourites, the shading colour and transparency, surface and cut patterns, a texture with its tile size, a textured cube preview and product parameters"></td>
    <td width="50%"><img src="docs/images/screenshots/line-pattern-creator.png" alt="The Line Pattern Creator over a plan: a gas line pattern of waves, gaps and the word GAS, previewed along a curve"></td>
  </tr>
  <tr>
    <td><sub><b>Materials.</b> Patterns, textures, a live preview and product data, with favourites shared across projects.</sub></td>
    <td><sub><b>Line patterns.</b> Dashes, waves and text along a line, previewed on a curve.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/building-codes.png" alt="The Building Codes dialog on its Architectural tab with DIN 18065: stair rules for risers, treads, landings and winders, each with its value and its source in the code"></td>
    <td width="50%"><img src="docs/images/screenshots/electrical-settings.png" alt="The Building Codes dialog on its Electrical tab: distribution systems with their phases, wires, voltages and earthing, and the code's sections listed beside them"></td>
  </tr>
  <tr>
    <td><sub><b>Building codes.</b> A code for each discipline, from many countries; every rule shows its source, and you can amend it.</sub></td>
    <td><sub><b>Electrical settings.</b> Voltages, distribution systems and wire types come with the electrical code you pick.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/locations.png" alt="The Location dialog on its Locations tab: the internal location and two building sites, each with its east, north, elevation, angle to true north and scale"></td>
    <td width="50%"><img src="docs/images/screenshots/map-system.png" alt="The Location dialog's Map System tab: places matching 'lond' (London, Londrina, London Ontario, Londonderry), each with the EPSG coordinate systems it uses, the recommended one marked"></td>
  </tr>
  <tr>
    <td><sub><b>Locations.</b> One building on several sites, each with its own shared coordinates and true north.</sub></td>
    <td><sub><b>Map systems.</b> Search a place and pick its grid: UTM, State Plane or a national grid, by EPSG code.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screenshots/export.png" alt="The Export dialog for a plan to PDF: a custom region tiled over four A4 pages at 1 : 72, with paper, orientation, scale, placement, colour, hairlines and vector or raster content, and a preview of the pages"></td>
    <td width="50%"><img src="docs/images/screenshots/pyaddins.png" alt="The PyAddins tab and the Script Automation palette: a Change Wall Type script opened to its form, with From Type, To Type, Only Selected and Run Script"></td>
  </tr>
  <tr>
    <td><sub><b>Export.</b> Any view or sheet to PDF and more, tiled over pages, at any scale, with a preview.</sub></td>
    <td><sub><b>PyAddins.</b> Your Python scripts become forms and buttons; each run is one undo step.</sub></td>
  </tr>
</table>

## Why BIMCraft

- **The workflow you already know.** Revit's ribbon, Properties, Project Browser and two-letter shortcuts (WA, DR, MV, VV…), so
  there's nothing to relearn. Prefer a cleaner layout? Switch to BIMCraft's own profile.
- **A real building model.** Doors live in their walls, rooms find their walls, joined walls stay joined, and dimensions and tags
  follow what they measure. Every change is checked and can be undone.
- **Open by default.** IFC2x3, IFC4 and IFC4.3 in and out, Revit `.rvt` files read, DWG and DXF, PDF, OBJ and glTF.
- **Every discipline.** Architecture, structure with rebar, plumbing, electrical, lightning protection and data cabling, checked
  against building codes from many countries.
- **Made for AI.** Every tool is a command: agents drive it over MCP, the built-in Assistant works on your open project, and
  PyAddins and plugins add your own tools.
- **Work together.** Co-Work edits one model with your team, encrypted, peer to peer, with no server in between.
- **Fast at any size.** Native Rust on your graphics card; no Electron, no web view.
- **Free, for good.** MIT OR Apache-2.0. No account, no subscription, no lock-in. Windows, Linux and macOS.

## Built for big projects

BIMCraft stays responsive on a **100-storey, 1.2-million-element tower** and on projects with large IFC links. Try it yourself:
`bimcraft --tower` opens the reference tower, and `bimcraft --highrise` a 20-storey office.

| On the 100-storey tower | Before | Now |
|---|---:|---:|
| Move a column (a full, validated edit) | 21.5 s | **1.4 ms** |
| Draft on a storey after an edit: a frame of the wall tool | 66.7 ms | **16.7 ms** (60 fps) |
| Open a section or an elevation | 568 ms | **16.7 ms** |
| The plan redrawn after an edit | 118 ms | **19–28 ms** |
| A section brought up to date after an edit | 700 ms | **2.1 ms** |
| A new sheet in a set of 406 | 2.2 s | **12 ms** |

Release builds on a Ryzen 7 2700X desktop and an Apple M4 Pro; the full tables are in [docs/performance.md](docs/performance.md).

- **Edits cost what they touch, not the whole project.** Each command checks only what it changed and what depends on it, and
  undo is instant.
- **Views redraw from the draw before.** After an edit, plans, sections and elevations draw again only what the edit reached and keep
  the rest; the canvas keeps unchanged triangles on the graphics card.
- **3D on the graphics card, at any size.** A frame of the 20-storey office takes about 1 ms where the processor took 108; repeated components are drawn
  as instances, what the camera can't see is skipped, and picking is instant. No graphics card? It falls back to the processor.
- **IFC at full speed.** Files are parsed, read and checked on every core: a 306 MB tower IFC of six million entities opens in under
  15 s (it took 327 s), in the background, with a progress bar and Cancel.
- **Big links, no lag.** With four IFC links (140,300 elements), the views catch up with an edit in 3 to 8 ms instead of 3.5 s.
- **Fast and right.** Every cache and shortcut is tested against the full, slow computation it replaces, pixel for pixel.

## What works today

BIMCraft is in **early, fast development** (version 0.12). You can already model a complete building (walls, floors, roofs,
stairs, curtain walls, structure and MEP), document it with plans, sections, schedules and sheets, and exchange it as IFC, with
the desktop app, the CLI or an agent. Some things are missing, and some change from one version to the next.

- Everything it does, tool by tool: the wiki's [Features](https://github.com/IPedrax/BIMCraft/wiki/Features) page.
- The detailed status, area by area: [docs/status.md](docs/status.md).
- What comes next: [ROADMAP.md](ROADMAP.md).

## Quick start

BIMCraft needs Rust 1.95 or later (egui 0.38 and sysinfo 0.40; krilla, which writes PDF, 1.92).

```sh
git clone https://github.com/IPedrax/bimcraft
cd bimcraft
cargo run --release -p bimcraft -- --sample       # opens the sample house
```

Without a window:

```sh
cargo build --release
./target/release/bimcraft-cli run --sample --save house.bimc --save house.ifc --save plan.png
```

That builds the sample house and saves the project, an IFC4 file and the Level 1 plan:

<p align="center">
  <img src="docs/images/sample-plan.png" alt="Level 1 of the sample house: grey wall poché, door swings, windows, its furniture seen from above, room tags with areas, grid bubbles, dimensions, door and window tags, a spot elevation and a note, and the roof's edge dashed overhead" width="100%">
</p>

`--cmd 'render {"view": "{3D}", "path": "house-3d.png"}'` adds the 3D view (`azimuth` and `elevation` turn it);
`render {"view": "Section 1"}` draws the sample's section, `South` (or `North`, `East`, `West`) one of its elevations, and
`render {"view": "A102"}` one of its sheets. `--save sheets.pdf` prints every sheet, a page each.

A script is one command per line, `id {json params}`, with lengths in millimetres:

```text
wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "type": "Exterior - 300mm"}
door {"at": [2000, 0]}
window {"at": [8000, 3000]}
room {"point": [4000, 3000], "name": "Living"}
floor {}
roof {}
```

A script stops at its first failing line and names it. Through MCP, `script {"text": …, "atomic": true}` runs it all or nothing:
a line that fails takes back the lines before it, and one that goes through is a single undo step. With `"dry_run": true` it
is tried that way and taken back: the reply lists what it would make, change and remove, whether it would change anything else,
and the warnings the model would have, and the project and its history stay as they were. A dry run touches no file, so it
refuses a line that names one or would save, undo, redo or replace the project, and a `favorite` that does more than list the
user's favorites, which are kept in a file of their own; it only reads, so a read-only agent may use it.

Name a line with `@name = command {params}` to use its result later in the same script:

```text
@walls = wall {"points": [[0,0],[8000,0],[8000,6000]]}
door {"wall": "@walls.ids.1", "offset": 3000}
modify {"id": "$last", "mark": "Entry"}
```

`"@name"` and `"$last"` stand for the earlier result's `id`; `"$-2"` uses the second earlier command's result.
An explicit path reads a field or array item, as `"@walls.ids.1"` above or `"$last.id"`. Comments and blank lines do not
count as results. Names use ASCII letters, digits, `_` and `-`, and cannot be repeated within a script. A reference must
be a whole string value (including inside arrays and objects); strings are not interpolated. Double a leading `@` or `$`
to write it literally, as `"@@home"` or `"$$last"`. An unknown name, missing field or invalid relative count stops the script
at that line. Results and names are local to one script, including one CLI `--script` or `--cmd` argument.
Each line's expanded parameters have a 16 MiB accounting budget: 128 bytes per JSON value plus UTF-8 string and object-key
bytes, checked before copying referenced values. Expanded nesting is limited to 128 levels, including values returned by
plugin commands. These limits allow the existing 10,000-element ID lists; an over-budget line fails before its command runs.

```sh
bimcraft-cli run --script house.txt --save house.ifc
bimcraft-cli convert building.ifc building.bimc       # an IFC file from Revit or any BIM tool, as a project
bimcraft-cli info house.bimc                          # levels, counts, types and warnings
bimcraft-cli info building.rvt                        # a Revit file: release, last save, levels, elements by category
bimcraft-cli convert building.rvt building.ifc        # a Revit project, imported, then written as IFC4
bimcraft-cli convert house.bimc plan.svg
bimcraft-cli commands                                 # every command and its parameters
```

## The desktop app

The desktop app is a native window with everything in one place: plans, ceiling plans, sections, elevations, a 3D view you can
orbit and fly through, schedules and sheets, each in a tab you can float on a second screen. It is laid out as Revit is, with the
ribbon, the green Modify tab, the Options Bar, Properties and the Project Browser, or as BIMCraft's own profile. Pick a look
(light, dark and dark presets), hide the tools you never use, find any of them with **Find** (Ctrl+K), dock the palettes where
you like, and work in thirteen languages. Autosave keeps a recovery copy while you work, and every click runs the same command an
agent would, so it is checked and can be undone.

To see the Welcome house build itself whenever you launch BIMCraft, select **Show animated splashscreen at startup**
under **Settings → User Interface → Startup**. Click or press Escape to skip it.

The wiki shows you how, step by step:

- [Getting Started](https://github.com/IPedrax/BIMCraft/wiki/Getting-Started): draw your first house.
- [Desktop Tour](https://github.com/IPedrax/BIMCraft/wiki/Desktop-Tour): the window, the tools, selecting and drawing precisely.
- [Customizing the Desktop](https://github.com/IPedrax/BIMCraft/wiki/Customizing-the-Desktop): profiles, looks, tools and palettes.
- [Keyboard Shortcuts](https://github.com/IPedrax/BIMCraft/wiki/Keyboard-Shortcuts): Revit's two letters, and your own.
- Each tool has its own page: see the wiki's sidebar.

## Drive it from agents, MCP and the CLI

`bimcraft-cli mcp` serves the [Model Context Protocol](https://modelcontextprotocol.io) over stdio, on a model of its own.
Add it to Claude Code:

```sh
claude mcp add bimcraft -- /path/to/bimcraft-cli mcp
```

or to any MCP client's configuration:

```json
{ "mcpServers": { "bimcraft": { "command": "/path/to/bimcraft-cli", "args": ["mcp"] } } }
```

| Tool | What it does |
|---|---|
| `execute {command, params}` | Any command with JSON parameters |
| `script {text, atomic?, dry_run?}` | Several commands, one per line; `atomic`: all or nothing, one undo step; `dry_run`: what it would do, nothing kept |
| `list_commands {filter?, docs?, brief?, details?}` | Every command with its shortcut and its place in the menu; `filter` matches id, label, menu, shortcut, keywords or task phrases in English or Russian, `docs: true` searches parameter text too; `brief: true` keeps id, label and menu, `details: true` gives everything |
| `schema {category?, command?}` | Fields a category accepts in `modify` with types, limits and examples, or any command's parameters |
| `capabilities {topic?}` | The capability index: task questions, the commands that answer them and the docs that explain them |
| `inspect_model {part?}` | Levels, counts, warnings and undo history, and the names of the types, materials and families; `part: "types"` (or another) gives that list whole, `part: "all"` everything |
| `query_elements {category?, level?, field?, value?, host?, room?}` | Elements with derived values: wall length and height, room area, door position; a field's value finds what holds it, `host` the elements hosted in one, `room` the components standing in one |
| `schedule {name?, category?, fields?, filters?, sort?, grouped?}` | A schedule's columns, rows and totals; a new one, or one changed, as the command makes it |
| `render {view?, ceiling?, width?, height?, azimuth?, elevation?}` | A level's floor plan (or reflected ceiling plan), a section or elevation by name, a sheet by number, or with `view: "{3D}"` the 3D view, as a PNG the agent can look at |
| `new_model`, `new`, `open`, `save` | Projects. `new` starts an empty project on disk, `open` opens one (or imports `.ifc` and `.rvt`), `save` writes it or exports by extension (`.ifc`, `.glb`, `.pdf`, `.svg`, `.png`). `new` and `open` first save the current project to its own file when it has unsaved changes; one that has never been saved is refused unless `discard_current` is true |

A command that fails comes back as a tool error saying what to fix (`door: no wall at [4000, 3000] on Level 1`), and it
changes nothing.

### On the project you have open

Start the window with `--control PORT` (`0` for any free port) and an agent can work on the project in front of you instead of
a copy of its own: what it makes appears in the window, as an undo step you can take back, and is saved with Ctrl+S.

```sh
bimcraft --control 0                       # the window says the port; bridge.json beside the favorites holds it and a token
claude mcp add bimcraft -- /path/to/bimcraft-cli mcp --connect
```

`mcp --connect` takes the port from that file (or `--connect PORT` names it, which must be the window's). The port is on this
machine's own address only, a connection that does not say the token in its first line is dropped, and only the user can read
the file. The tools are the same: `save`, `new` and `open` work on files in the window too, and take absolute paths. `new` and
`open` first save your project to its own file when it has unsaved changes (a project that has never been saved is refused
unless `discard_current` is true), and generic `execute`/`script` still cannot replace it: only the three lifecycle tools can.
The window answers between its frames, so a long command holds the window as it would from a button.

File > Settings > Agents opens the same port without `--control` (and again at each start), on a port you choose or any free one,
and closes it. With **Allow agents to edit this project** off, an agent only reads your project: it inspects it, reads its schedules,
renders its views and exports it to new files (the sheets to PDF among them), and every change it asks for comes back as an error
that says so. With **Let agents move my view** on (it is off at first), an agent can also open a view, go to what it works on and select
it, so you can watch it work; it waits while you draw, drag or sketch. The view control bar shows the port: off, listening on its number, or how many agents are connected, and read-only.
An agent's own side can ask the same: `bimcraft-cli mcp --connect --read-only`, or `bimcraft-cli mcp --read-only house.bimc`
for a headless server that opens the file and then only reads it.

Every command, with its shortcut and parameters: `bimcraft-cli commands`, `list_commands` over MCP (`details: true`), or the wiki's
[All Commands](https://github.com/IPedrax/BIMCraft/wiki/All-Commands) page.

### Finding things

If a command does not come up by its name, search by the words of the task: `list_commands {"filter": "треугольный проём"}` or
`bimcraft-cli commands --search "glazed gable"` match ids, labels, menus, shortcuts, English and Russian keywords, task phrases
and `see_also` links; `docs: true` also searches parameter text. When a search returns `[]`, or you are not sure what the program
can do at all, ask `capabilities` for the questions it answers and `schema` for the fields a category or a command takes:
`schema {"category": "wall"}` lists `profile` with its constraint and triangular-gable example, and
`capabilities {"topic": "profile"}` names `edit_profile`, `opening` and `glazing`. The full index is in
[docs/capabilities.md](docs/capabilities.md), and the agent cheat sheet is [skills/bimcraft-modeling/SKILL.md](skills/bimcraft-modeling/SKILL.md).

## Contribute

**Contributors are welcome.** You don't need permission, and you don't need to be a Rust expert: most of BIMCraft is written by
people working with an AI coding agent, and you can do the same. Report a bug, suggest an idea, improve the wiki, translate, or
fix something and open a pull request.

The wiki's [Contributing](https://github.com/IPedrax/BIMCraft/wiki/Contributing) page takes you from a fresh clone to your first
pull request, with the rules every change follows. Questions and ideas go to
[Discussions](https://github.com/IPedrax/BIMCraft/discussions), bugs to [Issues](https://github.com/IPedrax/BIMCraft/issues).

## PyAddins: your own tools in Python

The **PyAddins** tab opens the **Script Automation** palette: every script in your PyAddins folder, each a row that opens to
a form of what it asks for and a Run button, and makes buttons on the tab of the ones you use most. A script is plain Python
that runs in your own Python (3.9 or newer; BIMCraft bundles none, and PyAddins > Python names another), in a process of its
own, so a script can't take the window down and Stop ends it at once:

```python
"""Walls in a row: the Player shows this line."""
from typing import Annotated
import bimcraft as bc

def main(level: bc.Level, count: Annotated[int, bc.Range(1, 20)] = 3, length: bc.Length = 4000):
    """count: how many walls"""
    with bc.batch():                              # together, all or nothing
        for i in range(count):
            bc.wall(points=[[0, i * 2000], [length, i * 2000]], level=level)
    return f"{count} walls"
```

Every command is a function, `main`'s typed parameters are the form (numbers, text, check boxes, lists, lengths in the
project's units, levels, library types, the selection), and the whole run is one undo step. Scripts live beside your settings,
never in a project file, so opening someone's project runs nothing. Agents write them too: the MCP server's `pyaddin_save`,
`pyaddin_run` and `pyaddin_button` write the folder, and the palette shows a script the moment it's saved;
[skills/bimcraft-pyaddins](skills/bimcraft-pyaddins/SKILL.md) is the skill for Claude Code or Codex, which
`bimcraft-cli skill install` (or PyAddins > Python > Install Skill) puts where they find it. More:
[PyAddins](docs/areas/pyaddins.md).

## Architecture

```text
crates/core            bimcraft-core: everything but the front ends; no UI
  geom.rs              points, rings, and the planar faces rooms are found from
  model.rs             the building model, and the rules checked after every command
  engine.rs            the session: commands, undo and redo, scripts
  commands.rs          the command set
  render.rs, font.rs   plans, reflected ceiling plans, sections and elevations as display lists drawn to SVG, PNG or a
                       canvas, cropped to their crop regions, in our own stroke lettering and materials' patterns
  view3d.rs            the 3D view: the model as solids, drawn with a depth buffer, shaded and edged; picking
  sheet.rs, pdf.rs     sheets: their types and title block families, the views on them at their scales, schedules as tables,
                       notes; PDF
  snap.rs              snapping: where a picked point lands (ends, middles, crossings, perpendiculars, angle guides) and the
                       ruler's numbers, so every front end agrees
  schedule.rs, ifc.rs  schedules: fields, calculated ones, filters, sorting, grouping and totals, and CSV or XLSX; IFC4 export
  walls.rs             walls' geometry: arcs, faces and layers by location line, joins at any angle, attachment; holes
                       cut in plan
  stairs.rs            stairs' and ramps' runs and landings, their walk lines, and the lines railings follow
  runs.rs              a straight run's geometry (a beam's, a strip footing's, a pipe's): its centre line, footprint, prism or tube, and its IFC class
  fixtures.rs          the fixtures a project starts with (sinks, showers, drains, fittings, valves, boards, luminaires, outlets), original drawings as families
  family.rs            families: parameters, formulas, types and forms swept or turned into solids, voids cut from them; doors and
                       windows hosted in walls; the library a project starts with
  csg.rs               a solid cut from a solid, for voids: binary space partitions, bounded in time and depth
  texture.rs, paint.rs textures (patterns drawn in code, PNG and JPEG pictures, laid at their real size), and paint on faces
  favorites.rs         the user's favorites: materials and families kept for every project
  graphics.rs          visibility and graphics: what a view hides and how it draws the rest, by category, element and
                       view filter; view templates; the look the drawing code asks
  phasing.rs           phases and design options: an element's status in a view's phase, phase filters, the options a view
                       shows, and the rules that keep both sound
  units.rs             project units: lengths and areas as drawings and the desktop show them, typed lengths read
  language.rs          a project's language: the words its drawings print, the names commands give
  step.rs, import.rs   ISO 10303-21 files read; IFC import, every element measured from its geometry
  import/shapes.rs     turned and swept solids, advanced B-reps and B-spline curves, read as faces
crates/plugin          bimcraft-plugin: the plugin folder and manifests, and the WASM sandbox of host ABI 1–5 (limits, permissions,
                       panels, search/lists, settings, the read-only script folder, describe, and for ABI 5 the network of the
                       hosts a plugin declares, its own storage and its installation id; the command bridge); the core only has
                       a session's registry of external commands
crates/plugin-sdk      bimcraft-plugin-sdk: the guest SDK a plugin is built with (export!, execute, note); one unsafe block at
                       the linear-memory ABI boundary
crates/pyaddins        bimcraft-pyaddins: the user's Python scripts, their forms and their runs (a process of the user's Python)
crates/rvt             bimcraft-rvt: the Revit file reader (Apache-2.0 only; the core never depends on it; see docs/rvt-provenance.md)
  container.rs, gzip.rs  a Compound File opened under limits, its gzip streams and stored pages inflated under caps
  info.rs, atom.rs, preview.rs, schema.rs  BasicFileInfo, the Atom entry, the preview PNG, Formats/Latest (classes with tags)
  elem_table.rs, inventory.rs  the ElementIds a file declares; its elements by category, and its levels
crates/update          bimcraft-update: the updater, which only the desktop app uses; the core, the CLI and MCP never depend on it
  lib.rs               a release read from GitHub's reply, its file for this kind of install chosen and downloaded into a folder of its own, checked
  net.rs               HTTPS to GitHub and its release CDN, redirects followed by hand
  prefs.rs             update.json, beside the favorites in the user's own configuration folder
  detect.rs            which kind of install this is (the Windows installer's copy, an AppImage, the macOS app) and what replaces it
  install.rs           the Windows hand-over: a copy of the app waits for it to exit, runs the installer, starts the app again
  appimage.rs          an AppImage replaced by the new file once the new file has run
  macos.rs             the macOS app replaced from the disk image: mounted, copied, verified, run, swapped in
  exec.rs              the programs an update runs, under a time limit, and the check of a new build's version
  updater.rs           the state the banner draws (idle, offered, downloading, ready, installing), worked on threads of their own
crates/ui-egui         bimcraft-ui-egui: the desktop front end, a thin shell over the session
  lib.rs               the window: Quick Access Toolbar, ribbon tabs, Options Bar, browser, view tabs, status bar, files
  canvas.rs            the plan: pan, zoom, the navigation bar, picking, the tools and their previews
  orbit.rs             the 3D view: orbit, pan, zoom, picking
  section.rs           sections and elevations: their picture and drawing, pan, zoom, picking
  paper.rs             sheets: their drawing at paper density, scaled as they zoom; views picked, dragged, opened
  properties.rs        Properties: the Type Selector, parameters through `modify`, Type Properties through `type`, the Materials window
  editor.rs            the Family Editor: a family's parameters, types, forms and symbols as text, a preview, `family` commands
  favorites.rs         the Favorites window and the swatches of textures
  structure.rs         the Structure tab: Column, Beam, Floor: Structural, Isolated and Wall Footing, their Options Bars and previews
  mep.rs               the Plumbing, Electrical, Lightning Protection and Data tabs and the one tool that places any tab's fixtures and devices
  footer.rs            the view control bar: Scale, Detail Level and Visual Style; Temporary Hide/Isolate and Reveal Hidden Elements
  graphics.rs          Visibility/Graphics, Filters, Hide in View
  templates.rs         View Templates and Assign View Template
  phasing.rs           Phasing, Design Options, the active option and the Phasing groups of Properties
  lang.rs              interface language selection and lookup in translations/ui/*.po; Chinese font support in lang/font.rs
  style.rs             a light and a dark palette and spacing
  icons.rs             the icons, drawn in code on a 24 px grid, with fewer details at small sizes
  updates.rs           the update banner under the Options Bar, and the File menu's update items
  assistant.rs         the Assistant palette (AI): provider, model, key and the chat, over crates/assistant
apps/bimcraft          the desktop app
apps/bimcraft-cli      run, info, convert, commands, and the MCP server
```

The rules come from CADCraft. Everything is a command, and the desktop, the CLI, scripts and MCP all reach the same ones.
Production code never panics: `unwrap`, `expect` and `panic!` are lint errors, `unsafe` is forbidden (the guest SDK's
single linear-memory ABI block is the one exception), every parameter is
treated as hostile, and a command that fails or panics leaves the model as it was. The core knows nothing of a UI; the egui
front end only reads the model and runs commands, so another front end can replace it. The canvas draws the same display list
the PNG and SVG exports do, and picks elements from it. Agent instructions are in [CLAUDE.md](CLAUDE.md).

## Roadmap

The way to 1.0 runs through modeling productivity, a full documentation set, families and content, and interoperability, to a
BIMCraft one person can run a real project in. Worksharing and more of each discipline come after. The order, the reasons for it
and what each release must do before it ships are in [ROADMAP.md](ROADMAP.md).

## Downloads

Get the latest version from the [releases page](https://github.com/IPedrax/BIMCraft/releases), with a `SHA256SUMS` of every file.

| System | Download |
|---|---|
| Windows (x64) | `.msi` installer, or a portable `.zip` |
| Linux (x86_64, aarch64) | AppImage, Flatpak, `.deb`, `.rpm`, Arch package or tarball; riscv64 as `.deb`, `.rpm` and tarball |
| macOS 11 or later (Apple silicon and Intel) | `.dmg`, and the CLI alone as a `.zip` |

The packages aren't code-signed yet: on Windows, SmartScreen asks first (More info, then Run anyway); on macOS, open System
Settings > Privacy & Security and click Open Anyway. The desktop app looks for a newer release when it starts, and updates itself
from the Windows installer, an AppImage or the macOS app; File > Check for updates at startup turns that off. Step by step, for
each system: the wiki's [Installing](https://github.com/IPedrax/BIMCraft/wiki/Installing) page. How the updater checks what it
downloads: [docs/areas/updates.md](docs/areas/updates.md).

## License and credits

BIMCraft is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (c) 2026 IPedrax and the BIMCraft contributors.

The one exception is the Revit file reader, [`crates/rvt`](crates/rvt), which holds code ported from
[rvt-rs](https://github.com/DrunkOnJava/rvt-rs) (Copyright 2026 Griffin Long) and is Apache-2.0 only: see its
[LICENSE](crates/rvt/LICENSE) and [NOTICE](crates/rvt/NOTICE). The desktop app and the command line take it through a Cargo
feature, `rvt`, which is on by default, so **a build that includes it is distributed under Apache-2.0**, and a build with
`--no-default-features` is MIT OR Apache-2.0 as before. How the reader is sourced, and what it may and may not use, is in
[docs/rvt-provenance.md](docs/rvt-provenance.md).

The core also reads LAZ and COPC point clouds through [laz](https://github.com/tmontaigu/laz-rs), which is Apache-2.0 only
and on by default, with `--no-default-features` on the apps too (see [NOTICE](NOTICE)).

BIMCraft's logo, its icons, its stroke lettering and its sample house are original work, drawn or built in code. The desktop's
interface is lettered in [IBM Plex](https://github.com/IBM/plex) Sans (its file says Copyright 2019 IBM Corp.) and Mono (Copyright
2017 IBM Corp.), under the SIL Open Font License 1.1, with Reserved Font Name "Plex": the licence is in [assets/fonts](assets/fonts)
and [NOTICE](NOTICE), and every package carries both. A PDF placed in a view is drawn by
[hayro](https://github.com/LaurenzV/hayro) (Apache-2.0 OR MIT), whose text in the standard fonts a PDF doesn't embed is drawn in
PDFium's Foxit fonts (BSD-3-Clause, Copyright 2014 PDFium Authors), built into the executables; their notice is in
[NOTICE](NOTICE). Its
architecture, its rules and its MCP design follow [CADCraft](https://github.com/storytold/cadcraft) (MIT OR Apache-2.0) by
the ArtCraft team, as its logo follows CADCraft's style.

<sub>Autodesk and Revit are trademarks or registered trademarks of Autodesk, Inc. in the United States and/or other countries. BIMCraft is an independent, open-source project and is not affiliated with, sponsored by or endorsed by Autodesk, Inc.; these names are used only to describe the workflow it follows. IFC is an open standard of buildingSMART International, published as ISO 16739.</sub>

<p align="center">
  <img alt="" src="assets/app-icon/bimcraft-64.png" width="28"><br>
  <sub>Made by IPedrax, in pure Rust.</sub>
</p>
