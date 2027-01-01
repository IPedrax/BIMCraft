# Export

Every file the project is written out as, other than its own `.bimcraft`, goes through one engine: `crates/core/src/export/`.
The `export` command, `save` to an `.ifc` or a `.pdf`, and the desktop's File > Export… all call it, so a format added there
reaches every front end. An export, and a `.bimt` template, is a copy: it leaves the session with its own file and its unsaved
changes (`Session::dirty`). Only saving a project file (`.bimc`, `.bimcraft`, `.json`) sets the session's file and makes it clean.

## The engine (`bimcraft-core`)

- **A source and a format.** A source is a view (a plan, a section, an elevation, a 3D view), a sheet, a schedule, or the
  whole project (`Kind`). A format (`Format`, one file each in `export/formats/`) says what content it takes (`Takes`: a
  drawing on pages, a table, the model) in the order it prefers. `prepare` makes that content of the source once, and the
  writer knows nothing of views. `Registry` holds the built-in formats and any an app registers. The DWG writer is one: it
  is in `crates/dwg`, which the core may not depend on.
- **A job** (`Job`) is many items (a source's GUID and a format), a folder, a file name template, folders by format or not,
  combined files (a PDF of many sheets) and the options. `run` works through it on whatever thread calls it. It asks
  `Ctx::cancelled` between sources, pages and long writers' steps and tells `Ctx::progress` where it is. Each file is
  written whole or not at all (`write_file`: a temporary file beside it, then renamed, with the user's umask). A source that
  fails is reported, and the rest go on.
- **Pages** (`page.rs`). `PageSetup` holds the following:
  - paper (named, its own size, or the drawing's);
  - orientation;
  - margin;
  - scale (original, fit to page, or 1 : n);
  - a nine-way anchor;
  - colour, greyscale or black and white;
  - hairlines;
  - dpi;
  - a page range;
  - a region: two corners in the view's own coordinates (a plan's model mm, a section's along and up, a sheet's paper mm).

  A region is cut before any writer sees the drawing (`Paged::cropped`, `render::crop`): lines are cut at its edge, fills
  clipped to it, pictures cut to its pixels, and the view moved with it, so a DXF of a region is still in model millimetres.
  It holds for every drawing format, not only paged ones.

  `layout` lays a drawing on as many pages as it needs, and `Paged::place` is where a page puts it. The writers and the
  desktop's preview both use these two, so the preview is what the file holds.
- **File names** (`naming.rs`): templates with tokens (`{SheetNumber} - {SheetName}`, `{ViewName}`, `{Level}`, `{Scale}`,
  `{Format}`, `{Date}` and others: `ModelTokens::NAMES`). A `/` makes folders. Names are made safe for every system, and a
  file already there is numbered unless `overwrite` is set. Beside the built-in tokens, Project Information answers by
  the names Revit gives its fields (`{Project Number}`, `{Client Name}`, `{Project Status}`…) and every project parameter
  by its own name: the view's or sheet's value when it has one, else the project's (Project Information's); empty when not
  set. A job may add tokens of its own (`Job::tokens`): a publishing set's `{PrintSet}` and `{PublishSet}`.
  `export_formats` lists them all. Views and sheets hold no project parameters yet, so today a parameter's value is the
  project's.

| Family | Formats |
|---|---|
| Document | PDF through krilla (MIT/Apache): sheets in one file, pages laid out, PDF/A-1b, 2b, 2u, 3b or 4, version 1.4 to 2.0, vector or raster pages, cut marks, title, author, subject, creator and producer |
| Vector | SVG, its shapes in groups by element: `<g data-category="wall" data-id="100401">` |
| Raster | PNG, JPEG (jpeg-encoder), JPEG XL (zune-jpegxl, lossless only: the only lossy encoder in Rust is AGPL) |
| Line | DXF (AC1018, written here), DWG (experimental: the DXF through acadrust, [CAD import](cad-import.md#dwg)) |
| Model | IFC4, IFC4.3 (IFC4X3_ADD2), IFC2x3 (TC1), glTF, OBJ (metres, y up, vertex colours), STL (binary, mm); U3D planned |
| Schedule | CSV, XLSX, ODS |
| Coordination | BCF 2.1 and 3.0 (a 3D view's camera, a snapshot, the selected elements and the hidden ones) |

An SVG's groups keep the order things are painted in, so an element drawn in several goes has several of them. `data-category`
is the name the DXF puts on the layer, `data-id` the element's id; on a sheet they are of the element a viewport shows. What is of
no element is in no group.

A 3D view is a picture, which a line drawing doesn't hold: DXF and DWG refuse it and say what to export it as; on a sheet
it is left out of the sheet's lines.

## Coordination

Manage > Inquiry > Coordination has a category-pair clash check and a BCF issue browser. Enter comma-separated category
names, such as `beam` and `pipe, duct`, run the check and click a result to locate the two elements in 3D. Include linked models
to check host against links and separate link placements against each other. A linked file's internal pairs and nested links
are left out. Exclusions accept link names, stored paths or link GUIDs. The report lists which links took part, links that
could not be brought in, and elements with open or otherwise unusable geometry.

After Join Geometry, the two faces along a seam can have different subdivisions. For the closure check, opposite
traversals cancel over their common length. A gap or inconsistent winding still causes the geometry to be skipped.
The check uses the original triangles to measure the overlap.

The check sweeps the elements' bounds, then intersects their closed tessellated solids with the core's solid cutter. Contact
without overlap is ignored. If a cut extends beyond either solid or reports an impossible volume, the check retries with the
faces near their common bounds. This keeps a tight bend elsewhere in a swept rail from creating a clash at the end of a stair.
The retry uses the same work budget. A second invalid result is reported as an error with the element IDs.
Curves are tested at the resolution of the 3D geometry. When two elements intersect at several
solid parts, one result records the largest overlap and its centre. Report coordinates are model millimetres and volumes
are in cubic millimetres.

- `clash {"a":["beam"],"b":["pipe","duct"],"links":true,"exclude":["Existing"]}` reads the model and reports pairs
  and link participation. Results include GUIDs from the original project or source link.
- `clash_export` takes the same check settings and a `path`. It writes one topic and a camera per pair without changing
  the project. Version `"2.1"` is the default. Pass `"3.0"` for BCF 3.0.
- `export` with format `bcf` or `bcf3` writes an existing 3D view as a topic with its snapshot and camera.
- `bcf_read {"path":"review.bcfzip"}` lists topic details and viewpoints. `bcf_view {"path":"review.bcfzip","topic":"<GUID>"}`
  creates a project 3D view and returns which selected components were found. Add `viewpoint` to choose a particular camera.

Viewpoint positions use the IFC internal origin. On opening a viewpoint, BIMCraft applies the camera, component selection
and host component visibility. It lists unknown or ambiguous component references. Camera roll, linked visibility overrides,
clipping planes, colours and issue editing are outside the current viewer.

The tests are in `export_tests.rs` (through the commands) and in each format's file, through what it writes. In a DXF the paper behind a tag, a dimension's text, a view's head or a masking region, and inside a note's hollow arrowhead, is a WIPEOUT (`line.rs`'s `MASKS`), so it
hides what is under it in a CAD program too, an imported drawing's lines among it; the file asks for no frame round one. A DXF is read
back with `dxf.rs`, a JPEG XL is decoded pixel for pixel, and a zip is opened. Outside the tests, the DXF was checked with
ezdxf's audit, IFC4.3 and IFC2x3 with IfcOpenShell (CI validates `coverage-4x3.ifc`, `house-2x3.ifc` and
`coverage-2x3.ifc`), and ODS by opening it in LibreOffice.

- **OpenDocument spreadsheets** (`ods.rs`): a schedule as one.
- **IFC2x3** (`ifc/v2x3.rs`) is the IFC4 writer's file turned as it is written: `Step::add` passes each entity through
  `v2x3::downgrade`, so an element kind added to the writer goes out in IFC2x3 with no code of its own. `v2x3/table.rs`
  (made by `ci/ifc2x3_table.py` from the two schemas IfcOpenShell carries; run it again when the writer names a new
  entity) says, for each entity, the IFC2x3 class it is, how many attributes that has, whether it has an owner history
  (every rooted entity must, there: one for the file, by Project Information's author) and the values its enumerations
  take. A class only IFC4 has is its nearest IFC2x3 supertype: a pipe segment is an `IfcFlowSegment` whose
  `IfcPipeSegmentType` still says what it is, furniture an `IfcFurnishingElement`, a chimney a proxy; an element short of
  what its IFC2x3 class requires is a proxy too. A door's and a window's type are an `IfcDoorStyle` and an
  `IfcWindowStyle`; a roof's and a footing's have no type object. A distribution board is an
  `IfcElectricDistributionPoint`, its predefined type its `DistributionPointFunction`, typed by an
  `IfcDistributionElementType` (IFC2x3 has no board type), and `Pset_ElectricalDeviceCommon` names the current and the
  voltage `NominalCurrent` and `NominalVoltage` there (`RatedCurrent` and `RatedVoltage` in IFC4 and IFC4.3; import reads
  either). What differs in kind the writer does where it asks
  `Schema::Ifc2x3`: triangles are a faceted B-rep (no face sets), several materials an `IfcMaterialList`, a beam's,
  column's or footing's material its own (no profile sets), a styled item's styles in an
  `IfcPresentationStyleAssignment`, a see-through colour an `IfcSurfaceStyleRendering`, a swept disk with its ends, and
  the map conversion and its CRS the project's `ePSet_MapConversion` and `ePSet_ProjectedCRS` with the same values, as
  buildingSMART's guide to georeferencing has them and IfcOpenShell reads them. Checked with IfcOpenShell's schema and
  rule validation, a shape built for every product and each shape's extent the same as the IFC4 file's; the file reads
  back through `import.rs`. Not yet opened in Revit or another program that reads only IFC2x3.
- **IFC4.3** writes IFC4's entities as they are, but for the attributes 4.3 added (a point list's tags, a virtual
  element's type) and a distribution board: IFC4.3 deprecates `IfcElectricDistributionBoard` for `IfcDistributionBoard`
  and its type, of the same attributes, which `Step::add` writes; import reads it as a board.
- **Where the model lies on a map** goes out once, whatever the schema: the active site's map conversion from the file's
  origin (`ifc_origin`), as [coordinates](coordinates.md#ifc-one-map-conversion) has it: an `IfcMapConversion` in IFC4 and
  IFC4.3, the `ePSet_MapConversion` and `ePSet_ProjectedCRS` property sets on the project in IFC2x3 (`Step::map_conversion`).

- **PDF** (`pdf.rs`) is written with krilla, the library Typst writes its PDFs with. `pdf::Settings` (the `export`
  command's `pdf`) picks an archive standard, which krilla checks as it writes: a file that wouldn't be PDF/A is refused with
  the reasons, not written. PDF/A-1 has nothing see-through, so a picture's clear pixels are laid on white there. Raster
  pages are the pictures the PNG writer makes, at the page setup's dpi. Cut marks (`document::cut_marks`) are hairlines in
  the margin, along each edge of the printable area that meets another page of a tiled drawing. The `a` levels (tagged) are
  not offered: a drawing has no reading order to tag.
  `creator` and `producer` in the same `pdf` object set the document's Creator and Producer in both Info and XMP
  (PDF/A-4 and ordinary PDF 2.0 have XMP only). Left out or `null`, they stay `BIMCraft` and `BIMCraft <version>`;
  an empty or whitespace-only string omits the entry; any other string is used as given. These options also belong to
  a publishing entry's `options.pdf` and are saved only when set.

  **Links between pages** (`export/links.rs`). In a file that holds several views, the head of a section's, an elevation's or
  a callout's mark is a link to the view it opens: to that view on its sheet or, when the sheet isn't in the file, to its own
  page; a reference callout's, to the drafting view it refers to. The reader's window comes to the view itself, not to the
  paper's corner. A mark whose view isn't in the file is no link. `prepare` notes with the drawing which of its elements open a
  view and which views it prints (`Links`), since a writer knows nothing of views. Where a head stands is read off its
  primitives (`links::heads`), whatever its type or its annotation family draws; the section's line between its heads and the
  outline of a callout's fragment stay free. A link is laid on the page as the drawing is (`Paged::place`), so it holds for pages
  fitted, tiled, cut to a region or made pictures, and nothing is drawn for it: the file prints as it did.

  **Vector projected edges** (`pdf.vector_projected_edges` in `export`) traces the visible edges of sections and elevations
  placed on sheets as vector lines, details of them too (`render::section_trace`). The lines families draw over their solids
  (model lines and the symbols of `family/elevation.rs`) are lines as well, the surface patterns stay the drawing's own, and a
  view longer than the largest picture is traced in the parts its picture is drawn in. The viewport's title, the sheet type's
  title block and 3D views are as in any PDF. It starts unchecked, is disabled for raster PDF, and isn't saved in a publishing set.
  With it on, the PDF can differ from the PNG; a sheet on screen always shows these lines (`sheet::draw_on_screen`). The
  picture's pixels say which edges show, and `view3d/projected_lines.rs` puts each on the edge itself: a side of either
  surface, where the two planes meet, or where the cut goes through them. A sampled gap to another element reads as an outline; a coplanar
  joint with no surface change is missing, and reveals under about 0.2 mm on paper can disappear. Pens come from the
  category of the surface in front; subcategories need passing through to the tracer once forms can name them (#472). A
  viewport too busy to trace stops its sheet's export with an error that names it.

  For example, from the CLI:

  ```sh
  bimcraft-cli run --sample --cmd \
    'export {"format":"pdf","view":"Level 1","path":"plan.pdf","pdf":{"creator":"Drawing tool","producer":""}}'
  ```

- **Pages** (`page::Pages`) are all of them, a range (`[first, last]`), or a typed list (`"1, 3, 5-7"`); a page past the last is
  left out. A drawing no larger than its paper is one page whatever the margin: the margin takes its edge, as a printer's
  border does, rather than tiling an A3 sheet onto four A3 pages.
- **Print sets** (`printset.rs`, the `print_set` command) are Revit's View/Sheet Sets: a named list of views and sheets, any
  kind and any mix, in the order they print. A set is a library entry (`Kind::PrintSet`, `Model::print_sets`): a unique name,
  an id and a GUID; it holds its views by GUID, and a view deleted leaves every set it was in (the engine prunes them after
  each command). `export` with `print_set` writes its views, one PDF of them all at `path`.

- **Publishing sets** (`publish.rs`, the `publish_set` and `publish` commands) are the Publisher's presets, ProSheets'
  profiles laid out as Archicad's publisher sets: a named set (a library entry, `Kind::PublishSet`,
  `Model::publish_sets`) with a destination folder, an overwrite flag and folders; a folder holds print sets, each with
  the format it is written as, its file name template, one combined file's name (PDF) and the format's `Options`. A
  print set is in a folder once for each format (`PublishSet::check`). Each completed entry records its start, end and
  elapsed time in the project for the next publish estimate. An entry names its print set (its GUID in a file,
  `Model::lib_refs_mut`), so a rename is followed, and a print set deleted leaves every folder (the engine prunes after
  each command). The destination is beside the project's file unless absolute (`PublishSet::root`); `publish` takes
  another as `folder`. `publish::run` is one `export::Job` for each entry, in order, with the steps of the whole set told
  to `Ctx::progress`; an entry that can't be written (nothing its format takes, a token no project has) is reported and
  the rest go on. A set overwrites what it wrote before unless told not to. Tests: `publish_tests.rs`.

## The desktop (`crates/ui-egui/src/export/`)

- **File > Export** holds Export…, Publisher… and Print Set…, and nothing else: the exports that saved at once with the
  defaults are gone.
- **File > Export > Export…** (Ctrl+P) opens the dialog on what the window shows. Its **Destination** is a file or a
  printer: the printers are listed on a thread (`print.rs`: CUPS's `lpstat` on Linux and macOS, PowerShell on Windows). A
  printer prints PDF: Print writes it, as an export does, in a folder of its own, hands it to the spooler (`lp`, with the
  copies and a paper name CUPS knows) and removes it. On Windows it goes through the PDF reader's PrintTo, untested so far.
- **Extents** are all the view shows, or a custom region. Draw region… steps the dialog aside (`Tool::ExportRegion`), the
  view takes two corners (plans in `canvas.rs`, sections in `section.rs`, sheets in `paper.rs`) with a rubber band, and the
  dialog comes back with them; Esc brings it back unchanged. A drawing of no pages (SVG, DXF, DWG) gets the colour and
  hairline settings too. That is the plan, section, sheet or
  schedule, or the active 3D view; a model format from a view that isn't 3D writes the whole project. The format list is
  grouped by family. Formats the source can't be written as are greyed out, and so are planned ones. Experimental ones
  say so.
- **Of**: what the window shows, every sheet (PDF), or a print set, picked by name, with Print Sets… beside it. A set to a
  format that doesn't combine writes a file each, named after the file asked for and the view.
- **The page** is set as a print dialog sets it, a paper of its own size among the papers, a 5 mm margin to start with, with
  the preview beside it. Subtle gray rules separate the form's choices. A PDF's Content (vector or raster) and Draw cut marks
  sit under the colours; its document settings
  (archive, version, title, author, subject, creator, producer) are in the PDF Settings… window under the preview.
  Creator and Producer each have a Default checkbox; uncheck it to enter a value, or leave the field blank to omit that
  entry. Pages are all, a range, or Custom, a list typed. The preview draws every page, numbers each in light grey when
  there are several, greys those outside the range and draws the drawing on each with `canvas::paint`, in the colours
  and lines the setup asks for (`formats::styled`). The preview's drawing is made on a thread of its own and kept while
  the source, the project and the effective Vector projected edges setting stay the same. Its pictures (`render::Prim::Image`, including a sheet's 3D viewport and
  section/elevation pictures) are drawn from the same `Drawing` as the export through `canvas::load_pictures`, uploaded
  once per display setup and kept until the source, model, region, colours or hairlines change or the dialog closes.
  Under the form, the dialog says how many pages it makes, their size and the scale.
- **Export…** asks for the file in the system's dialog, then writes it with `worker.rs`. The job runs on a thread of its
  own, on a snapshot of the project, so editing goes on. The status bar shows a progress bar with Cancel Export.
  `poll_export` puts what was written, what wasn't and why, and whether it was cancelled in the status box. The folder the
  files went to (`Status.folders`, the job's folder or the publishing set's root) is a link there: a click opens it in the
  system's file manager; a printed job's note drops the link because its temporary folder is removed after printing. The file's name
  is the one given, its braces doubled so they aren't tokens. A picture of several pages writes a file a page beside it.
  Each format's settings are kept for the next export while the window is open.
- **Print Sets** (`printsets.rs`; File > Export > Print Set…, the Export dialog's button, or the Publisher) is Revit's View/Sheet Set window: Name
  picks a set, the list checks its views and sheets (Show: Sheets, Views; a search; Check All, Check None), and Save, Save
  As…, Revert, Rename… and Delete each run `print_set`. In the **Project Browser** Ctrl picks views one by one and Shift a
  run of them; the right-click menu makes a print set of those picked, or of a group's views, asking its name, and has
  Expand All and Collapse All. Several views picked show in Properties: of one kind, the parameters they share (blank
  where they differ, a change made to all); of several, Multiple Categories and how many of each.
- **The Publisher** (`publisher.rs`; File > Export > Publisher…, View tab, or Project Browser menu) lists the project's publishing sets on the left (New…,
  Duplicate…, Rename…, Delete, Revert changes, Import… and Export…) and shows the one picked on the right: its destination (Browse…, or typed; empty
  is asked for at Publish), Overwrite existing files, and its folders. Each folder is a separate rounded card with a corner
  X to delete it. A folder has a name (a `/` nests it; none is the destination itself), Add Print Set,
  and a row for each print set: the print set (New Print Set…
  opens Print Sets on a set not made yet, and the row takes the set made), the format (grouped by family; one the print
  set holds nothing for, or one the folder already has for that print set, is greyed), a sample of the file name, File
  Names…, Settings… and Remove. The sample file name sits on a separate line below these controls, truncated to the card's
  width with its full name on hover. File Names… puts a template together: tokens in three groups (views and sheets, Project
  Information, project parameters) are added by a click with the separator between them, the template can be typed, a
  sample shows what it makes, and a format that combines can be one file with its own name. Settings… is the Export
  dialog's form for that format (`export::format_options`, and a PDF's document settings); Cancel puts them back. The
  set is a working copy until Save; Publish saves what changed and writes the set on the export's thread
  (`worker::Work::Publish`), with its bar, Cancel Export and note. Completed entries retain their start and end times,
  and the dialog shows their combined reexport estimate beside the print set and file counts. XML transfer includes the
  publishing sets and their referenced print sets; views match by GUID or, in another project, by unique title. Tests: `tests/publisher.rs`.
- Tests: `tests/export.rs`. They cover the dialog on a plan and a PDF written while the project is edited (and the dialog no
  taller than its form), a cancelled job (a gate holds the thread until Cancel is pressed), the format list and an IFC of the
  whole project, a region drawn in the plan and the DXF it makes, printing to a fake spooler (`print::Fake`), and a PDF/A-2b
  with cut marks. `tests/printsets.rs` covers picking in the browser with Ctrl and Shift, a set made from its menu, the
  Print Sets window, a set exported as one PDF, and a list of pages.

## Still to come

- The Publisher: a tree of nested folders (a folder's name takes a `/` today),
  a set sent to a printer, folder names from tokens, a page preview in an entry's settings, and sheets picked by a
  parameter's value rather than by print set.
- Project parameters on views and sheets, so a file name can take a sheet's own value.
- U3D and 3D PDF.
- DWG and DXF export setups as Revit's: layers, colours, linetypes, lineweights, real hatch patterns rather than exploded
  lines and solid fills, text, coordinates, paper space (the ROADMAP's row).
- Project-information tokens in file names, from the project parameters.

## Tables and legends on printed sheets

A sheet's PDF and SVG include its tables, legends and note blocks as the sheet
drawing does: their rules, lettering, merged cells and a legend's samples. They
are annotation of the sheet, so they take the same line weights and print at
paper size; a table drawn in a plan scales with that view's annotation. A table
is one element in the export, so its lines can be put on its own layer.
