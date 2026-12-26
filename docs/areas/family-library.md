# The family library

`library/families` holds the families that ship with BIMCraft: doors, windows, furniture, kitchens, bathrooms, lighting,
heating, ventilation and air conditioning, drains, solar and wind power, columns, beams and the rest, one `.bimf` file each, in folders by what they are. They are files, not part of the program or
of a new project: nothing of them is loaded until one is inserted.

- **Where it is found** (`family_library::folder`): `BIMCRAFT_FAMILY_LIBRARY` when set, else `library/families` beside the
  program (Windows, the portable zip, macOS's command-line zip), `share/bimcraft` (Linux), the application's `Resources`
  (macOS), else the checkout's own. `packaging/env.sh`'s `copy_library` puts it in the packages.
- **What it holds** (`family_library::list`, the `family_library` command): each file's name, folder, category and types.
  A folder's name on disk is its name in the browser, so a user's own folder in `BIMCRAFT_FAMILY_LIBRARY` works the same way.
- **Materials.** A family's file may carry `materials`, the ones its parameters and its forms' code name; loading it adds those the project
  hasn't and never changes one it has.
- **Pictures** (`family_library::picture`, and `render` with `file` and `bare`): a family drawn from its file in a project of
  its own, in 3D, in plan or from the front.

## Insert Family

Insert > Insert Family (`crates/ui-egui/src/family_browser.rs`): the folders on the left, the families of the one picked on
the right as pictures (3D, Plan or Elevation), a search over the whole library, and the type to place. The pictures are drawn
on two threads of their own, the ones on show first, and kept while the program runs. Insert, or a double click, loads the
family as Load Family does (asking when the project has another of the name) and starts the tool that places it: Door, Window,
Column (a family of the Columns category, held between two levels) or Component.

**Load from File…** in the same window picks families of the user's own in the system's window, and **a `.bimf` file dropped on a
project** goes in the same way (`crates/ui-egui/src/family_files.rs`). One is loaded and placed next; several are only loaded, one after
another, each asking first where the project has it otherwise, and the status names those that went in and those that couldn't. They wait while a
dialog is open, and start no tool over a sketch. A title block or a profile is loaded and never placed. Dropped on the start page
or on a family's document, or opened from the system, a family still opens in a document of its own; over the Assistant, it is for
the message. On Linux under Wayland the window library (winit 0.30) hands no dropped files over: Load from File… is the way there.

## Writing families

The files are written by `ci/family_library` and are not edited by hand:

```sh
python3 ci/family_library/build.py --cli target/release/bimcraft-cli --sheets /tmp/sheets [--first] ["Round Column" Seating Bathroom/Baths …]
```

`kit.py` holds the materials, the prelude of Rhai functions and `family(...)`; the `f_*.py` files hold the families, each a
parametric Model by Code family. The build runs every type through the CLI, saves the file and draws a contact sheet (plan,
elevation, 3D, and 3D from the front and the back with an arrow at each connector: red a pipe, blue a duct, orange the rest). `--first`
draws only each family's first type. **Look at the sheet of every family you change.** A build writes new ids and GUIDs: commit only
the files of families you changed. The conventions:

- Furniture stands with its back on the x axis and its front toward -y; what stands free is centred on the origin.
- A door or window has z = 0 at the opening's foot and the exterior toward +y; its forms are hidden in plans and symbols
  draw them there.
- Each is of its own category: `categories.py` gives it by the folder or the family's name, with the fixture's `kind` or the
  IFC class where the category holds products of many. None is generic; the build and a test refuse it.
- What hangs above a plan's cut would leave the plan blank: draw it as a symbol, `high()` for a dashed outline.
- A plan paints a coded solid by the height of its top, as the outline of its upward faces, or their hull where they overlap. So a
  tilted thing is made in lengths, a hollow of nested bowls (`vessel`, `sink` in `kit.py`), and what lies down in a hollow, such as a
  bath's waste, is a symbol.
- Edges show where faces turn by more than 20°, so a round thing needs 24 sides or more.
- **Whatever joins a service has a connector where it joins**, of the service's kind (`connections.py`): `JOINS` by the family's name, or
  `joins=[…]` beside the family. `cold`, `hot`, `waste`, `pipe`, `heating` (a flow and a return), `refrigerant`, `duct`, `power`,
  `data`, `conduit` and `earth` each take a place, the way it faces, and a size. A pipe, a duct or a conduit gets a short stub reaching
  `back` into the object, so its connector is at the end of something seen; `back` 0 where the family's own shape ends there. A family
  has one power connector, whose voltage and load are its `Voltage` and `Load` parameters. What `every_family_of_the_library_loads_and_builds_each_of_its_types`
  refuses, for every type: a fixture, a drain, a machine or a light with none; one more than 3 mm off the object; one facing into it.
- A machine says what flows in it by its connector's domain: `hydronic_supply` and `hydronic_return` for heating, chilled, condenser and
  solar water, `outside_air`, `supply_air`, `return_air` and `exhaust_air` (a flue's too) for ducts.
- A floor drain stands 2 mm proud of z = 0, the finished floor, so a plan shows it over a floor; its body is below.
- The designs are ours: no family copies another program's library.
- People (`f_people.py`) are flat figures, their outlines in `people.json`, traced from pictures made with OpenAI's image
  generator for BIMCraft, of nobody who exists. A picture of a real person, or one whose licence forbids passing it on, isn't
  a source. A plan draws them from above: `drawn()` takes shapes, the topmost first, and hides what is under them.

Columns and beams of the library are of the Columns, Structural Columns and Beams categories, sharing those rows of
Visibility/Graphics with the project's own, and go to IFC as columns and beams. A decorative column (`column`) is placed by the Column tool and the `column` command, from its
level up to another, its `Height` worked out ([column families](families.md#column-families)). A structural column
(`structuralcolumn`) and a beam are placed as components, each as tall or as long as its own parameters say, not the Structure
tab's members. Loading a decorative column gives it the top level its file hasn't; loading it again finds it unchanged all the same
(`Family::before_levels_settled`).
