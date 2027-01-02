# Assets: the Asset Manager and `.bima` files

The Asset Manager (Insert > Asset Manager, `crates/ui-egui/src/asset_manager.rs`, painted by `asset_manager/rows.rs`) is one
window on what a project draws and builds with: its families and types, and its materials, fill types (filled region types), fill
patterns, line patterns, line styles and pictures, each with where it is used. The latter six go out to a `.bima` file and come
back in from one. Families, types and materials come in from a library, which is BIMCraft's own or a project of the user's
([the starter library](starter-library.md)). The window only shows what the core answers and runs its commands.

## The window

Its source is picked at the top left: This Project, BIMCraft, the user's files, and Add Library…. The files are kept in the
settings (`libraries`). Under it are the categories with a count each, families and types under Content and what a project draws
with under Graphics; in the middle the entries of one, each with its picture, its name and its types or its thickness; at the right
the details of the one picked. Search goes through every category. While searching, the counts are of what is found, and a click on
a category goes to its hits.

- **This Project**: a row says how often the entry is used, the details say by what. Those a `.bima` holds can be ticked, to export
  or delete; families and types can't yet. Import, Export and Delete are at the foot.
- **A library**: an entry the project has says In project and can't be ticked. Add to Project brings the ticked ones in as one step
  and leaves the window open; a double click brings in one. One the project has otherwise says Different in project, and comes in
  beside the project's; its row then says what it is called here. A category in weak ink has nothing the project lacks. The details
  say what comes in with the entry picked, and what it would use of the project's own that differs.

Opened from Insert it shows the source shown last since the start, This Project at first; the Materials window's foot opens it on the
project's materials. Opened from Load Family's place (placing a component), it starts on the library
shown last, at that category, closes after Add and hands what was added to the tool.

A thing's picture stands on the canvas's colour, as in the 3D view; a title block's is white paper in any look.

Nothing is worked out per frame: the entries, their categories and counts are worked out when the window opens and when the project
changes, what an entry brings when it is picked, a file is read once on a thread of its own (and again after it was saved), and a
picture is drawn once, on a thread. Add hands the library read to the command (`Session::ready`), so a big file isn't read twice.

## What uses an asset (`assets`)

`assets.rs` answers `assets {kind?}`: a row for each asset with its library `id` and `guid` (`library.rs`), `uses` and
`used_by`. Users are found as Purge Unused counts them (`names.rs`, the one list of what names what), each by who holds the name:

- an element (`{kind: element, id, category}`): a detail line its style, a filled region its type, a face painted its material;
- a type (`{kind: type, category, name, what}`): a wall, floor, roof, ceiling, toposolid or ramp type's layer, a run, stair, ramp,
  framing or fascia type's material, a railing type's rail, a curtain panel's or mullion's material;
- a family, a material (its picture and its cut and surface fill patterns), a fill type (its patterns), a line style (its
  line pattern), a grid type (its line pattern), a view template's overrides, a group type's members, a phase
  override, a schedule's style, any other library entry (`{kind: entry, entry, name}`), a project setting (`{kind: project, name}`).

`delete_assets {<kind>: [names], …}` takes assets out (the Asset Manager's Delete, on the checked ones or the one picked): refused,
naming up to three users, for one something uses that isn't among those named, so a line style and its own pattern go
together. One undo step. Each type's own command with `delete` (`line_style`, `filled_region_type`, `text_type`, …) ends its checks
with the same list (`unused` in `commands.rs`), so a family's symbol or a view's overrides keep what they are drawn in there too.

Families and types are listed too (`assets::LISTED`), each with its `category`, a family with its `types`. What names one is
read off the same list (`names.rs`), and a test holds the rows against `Model::lib_refs_mut`. `export_assets` and
`delete_assets` don't take them.

A picture also says its `size` in px and its `label`, the name it came in with. A picture lives in `Model::images`, keyed by
`img-<hash>` of its PNG (`texture::Picture::id`), so the same pixels are one picture.

## The `.bima` file (`bima.rs`)

`files::ASSETS` (`bima`). It's a zip, written and read by `bimc::zip_files` and `bimc::unzip_files`, the same in-house zip as
a project's: `assets.json` (deflated) and `images/<id>.png` or `images/<id>.jpg` (stored), each picture's file byte for byte, as
the project holds it. A picture that came in as a JPEG is held as that JPEG (`texture::Picture::import_at`), so it stays as
small as it was and going out and back loses nothing.

`assets.json` is `{format, materials, fill_types, fill_patterns, line_patterns, line_styles, pictures}`: each kind by name,
an asset as `{guid, value}` with its value as a project file writes it, a picture as `{guid, name, file}`.

- `export_assets {path, <kind>: [names] | true, …}` writes the chosen assets, or with none chosen all of them, and what they
  need: a material's fill patterns and picture, a fill type's patterns, a line style's line pattern (`bima::closure`).
- `import_assets {path, <kind>?, existing?}` brings pictures in first, then fill and line patterns, then what names them,
  each name the project has handled as `existing` says. `skip` keeps the project's, and what came with it uses that one.
  `replace` puts the file's in its place. `rename` brings it in as `name 2`, and what came with it is renamed to follow
  (`rename_refs`). A new asset keeps the file's GUID when the project has no entry of that GUID (`keep_guid`).
- It's read kindly. An asset this version can't deserialize, or a picture whose file is missing or broken, is `left_out`
  with why, and the rest comes in. A newer `format` is refused. So is a file past `MAX_FILE` (64 MiB) or with more than
  `MAX_ASSETS` of one kind, a zip past 64 entries, or an entry whose checksum fails. Pictures are held to
  `texture::MAX_BYTES` and the project's `MAX_IMAGES` (`Model::check`).

Tests: `crates/core/src/assets_tests.rs` (users, round trip with GUIDs and pixels, skip, replace, rename, hostile files) and
`crates/ui-egui/src/tests/asset_manager.rs` (`asset_library.rs` for a library).
