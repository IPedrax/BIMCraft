# The family library

`library/families` holds the families that ship with BIMCraft: doors, windows, furniture, kitchens, bathrooms, lighting,
columns, beams and the rest, one `.bimf` file each, in folders by what they are. They are files, not part of the program or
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
family as Load Family does (asking when the project has another of the name) and starts the tool that places it: Door, Window
or Component.

## Writing families

The files are written by `ci/family_library` and are not edited by hand:

```sh
python3 ci/family_library/build.py --cli target/release/bimcraft-cli --sheets /tmp/sheets ["Round Column" Seating …]
```

`kit.py` holds the materials, the prelude of Rhai functions and `family(...)`; the `f_*.py` files hold the families, each a
parametric Model by Code family. The build runs every type through the CLI, saves the file and draws a contact sheet (plan,
elevation and 3D). **Look at the sheet of every family you change.** The conventions:

- Furniture stands with its back on the x axis and its front toward -y; what stands free is centred on the origin.
- A door or window has z = 0 at the opening's foot and the exterior toward +y; its forms are hidden in plans and symbols
  draw them there.
- Each is of its own category: `categories.py` gives it by the folder or the family's name, with the fixture's `kind` or the
  IFC class where the category holds products of many. None is generic; the build and a test refuse it.
- What hangs above a plan's cut would leave the plan blank: draw it as a symbol, `high()` for a dashed outline.
- Edges show where faces turn by more than 20°, so a round thing needs 24 sides or more.
- The designs are ours: no family copies another program's library.
- People (`f_people.py`) are flat figures, their outlines in `people.json`, traced from pictures made with OpenAI's image
  generator for BIMCraft, of nobody who exists. A picture of a real person, or one whose licence forbids passing it on, isn't
  a source. A plan draws them from above: `drawn()` takes shapes, the topmost first, and hides what is under them.

Columns and beams of the library are of the Columns, Structural Columns and Beams categories, sharing those rows of
Visibility/Graphics with the project's own, and go to IFC as columns and beams; they are placed as components, not the Structure tab's members.
