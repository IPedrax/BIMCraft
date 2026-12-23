# The starter library

What a new project starts with, for a project that lacks it, and the user's own project files read the same way. The engine is
`crates/core/src/starters.rs` (its pictures `starters/picture.rs`), the command `starters`, the window
`crates/ui-egui/src/starter_library.rs` (Manage > Starter Library, and Insert).

## One place for a tool's starters

A tool puts its starter types and families in `Model::new_in`, and nowhere else. `starters::own` is that new project, with the
starter title blocks (`title_starters.rs`) as families of a type for each paper, so what a tool adds there is in the library
with no list to add it to, and a project from before the tool gets it from the library. A tool needs no `<tool>_starters`
command and no button of its own; its first click on a project without a type may call `starters::add` for its category.

A library is a `Model` (`starters::Library`): its families, system types and materials are offered, its elements are not. A
project (`.bimc`) or a template (`.bimt`) of the user's is one as it stands: to add a window to the library is to load it into
that file and save it. There is no format of its own.

## `starters {category?, names?, path?, existing?}`

With neither `category` nor `names` it lists the library by category and changes nothing. What the project has of each entry
(`have`) is `no`, `same`, `partly` (the family, less some of its types), `differs` (the same entry, changed here or in the
library since) or `other` (another entry of that name). An entry is known by its GUID, then by its name; BIMCraft's own library
is made afresh each time, so its entries are known by name alone. Two are the `same` when they read alike without their GUIDs and
part ids, and a family is told by the types both have, so one whose spare types were purged is `partly`, not changed.

With `category` or `names` it brings those in, with what they need:

- What an entry needs is read off `Model::lib_refs_mut` with the entry alone in a bare model: the materials of a type's layers, its
  profile family, a material's picture and patterns. A new kind of reference that follows renames is carried whole.
- It comes in through Insert from File's own path (`insert::insert_entries`, which takes the entries wanted), with its GUIDs, its
  project parameters' values and what this version can't carry said in `left_out`.
- What the project has is never written over: it is `skipped`, or with `existing: rename` the library's comes in beside it as
  `name 2` where the two differ. A family the project has less some of its types gets those types.
- A type that needs a family the project has otherwise (another profile family of that name, with other parameters) is refused,
  naming it; with `rename` that family comes in beside too.
- A type may so come to use a board or a material of the project's own that differs from the library's. `uses_yours` lists each,
  and the window says it after Add. Naming both with `rename` brings the library's in with the type.

It is one undo step, and none when there was nothing to bring in.

BIMCraft's own library is in the project's language. A project whose language was changed after it was made has its starters under
their old names, so the library shows them as not there: they are not matched across languages.

The symbol sets (`symbol_set`) are not in it: they are plan symbols of a standard, loaded a whole set at a time. Fill
patterns and filled region types aren't entries of their own either: a pattern comes in with the material that uses it.

## The window

Categories at the left with a count each; at the right the entries of one, each with its picture, its name and its types or its
thickness. Search goes through every category. An entry the project has keeps its row, says In project and can't be ticked. Add
to Project brings the ticked ones in as one step and leaves the window open; a double click brings in one. One the project has
otherwise says Different in project, and comes in beside the project's; its row then says what it is called here. A category in
weak ink has nothing the project lacks. While searching, the counts are of what is found, and a click on a category goes to its
hits. The list at the top left is the library shown: BIMCraft,
the user's files, and Add Library…. The files are kept in the settings (`libraries`).

Opened from Load Family's place (placing a component) or from Select Title Block, it starts on that category, closes after Add
and hands what was added to the tool.

A thing's picture stands on the canvas's colour, as in the 3D view; a title block's is white paper in any look.

Nothing is worked out per frame: the entries, their categories and counts are worked out when the window opens and when the project changes, a file is read once on
a thread of its own (and again after it was saved), and a picture is drawn once, on a thread. Add hands the library read to the
command (`Session::ready`), so a big file isn't read twice.

## Beside Favorites and the Asset Manager

Favorites (`favorites.rs`) keep single materials and families picked out of projects, in one file of the user's; they hold no
system types, so no wall, fascia or railing type, and nothing a new project starts with. The Asset Manager's `.bima` files carry
materials, patterns, line styles and pictures, not families or types. The three overlap in materials and families. A library is
the one of them that is a project: opened, drawn in and saved as one, and shared by an office as one file.

Tests: `crates/core/src/starters_tests.rs` and `crates/ui-egui/src/tests/starter_library.rs`.
