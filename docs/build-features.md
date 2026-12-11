# Building the core without its IO layers

`bimcraft-core` carries the model, the command engine, the drawing code and every file format. A front end that only
needs the model and the commands (an embedding, a headless tool, a test fixture) need not compile PDF, JPEG XL, the
map projections or the XML readers. Cargo features in `crates/core/Cargo.toml` leave those layers out.

The full build is the default: nothing changes for the desktop app, the tests, or the release packages.

## The features

| Feature | What it adds | Default |
|---|---|---|
| `model` | The building model, ids, geometry, the library | yes |
| `engine` | `Session` and the command catalog, on the model | yes |
| `render` | Plans, sections, sheets and their pictures | yes |
| `pdf` | Printing sheets (`krilla`) and reading placed PDFs (`hayro`) | yes |
| `ifc` | IFC4 export and import | yes |
| `dxf` | DXF drawings read and written | yes |
| `xlsx` | ODS, ODT and BCF (`quick-xml`); `.xlsx` itself needs no extra crate | yes |
| `jpegxl` | JPEG XL export (`zune-jpegxl`) | yes |
| `proj` | WGS84 and EPSG projections (`proj4rs`) | yes |

`default` is every feature, so `cargo build` is unchanged.

## A minimal build

```sh
cargo check -p bimcraft-core --no-default-features --features model,engine
cargo build -p bimcraft-cli --no-default-features --features model,engine
./target/debug/bimcraft-cli commands
```

The minimal graph has no `krilla`, `hayro`, `jxl-oxide`, `zune-jpegxl`, `proj4rs` or `quick-xml`. `zip` and `flate2`
stay: they read and write the project itself (`.bimc`), and a build without them could not open a project.

The command catalog stays whole. A command whose layer is missing is still listed, and running it says which feature
it needs:

```text
reading PDF pages needs BIMCraft built with the `pdf` feature
```

That is deliberate: an agent gets an explanation, never `unknown command`.

## What each layer leaves out

- **`pdf` off**: `pdf` and `pdf_in` are not compiled. A project still opens: its placed PDF pages are kept as the JSON
  they came in as, and the pictures already stored in `images` are drawn instead. Writing a sheet as PDF and reading a
  PDF's pages say which feature they need.
- **`jpegxl` off**: the `.jxl` export is not listed; PNG and JPEG are unchanged.
- **`proj` off**: `crs::lookup`, `to_wgs84` and `from_wgs84` return an error naming the feature. The EPSG definitions
  (`crs-definitions`) stay, so codes and names still parse.
- **`xlsx` off**: the ODS catalogue, ODT templates and BCF reading are not in the catalog. `.xlsx` reading and writing
  stay: that module writes its XML itself and only needs `zip` and `flate2`.

## Feature unification

Cargo unifies features across a build: one dependency asking for `bimcraft-core`'s defaults turns every layer back on.
The CLI and the plugin crates therefore say `default-features = false` and forward the layers they need:

```toml
# apps/bimcraft-cli
default = ["rvt", "dwg", "model", "engine", "pdf", "ifc", "dxf", "xlsx", "render", "jpegxl", "proj"]
model = ["bimcraft-core/model"]
engine = ["bimcraft-core/engine"]
```

`crates/plugin`, `pyaddins`, `rvt`, `cowork` and `assistant` ask only for `engine`; `crates/dwg` asks for `engine` and
`dxf`; `bimcraft-ui-egui` and the desktop keep the default. CI's **Minimal core** job builds the CLI with
`--no-default-features --features model,engine`, runs `bimcraft-cli commands`, and fails if the dependency tree holds a
forbidden crate.

## Phase B: the crate split

Phase B moves the code into `bimcraft-core-model`, `-engine`, `-render` and `-io`, with `bimcraft-core` as the facade
that re-exports the same paths. It is a series of steps, because the current modules reference each other in both
directions: `model` calls rendering and the engine, `fills` draws, `import` runs commands, and so on. A split has to
break those cycles before a module can move.

The first crate is in place: **`crates/core-model`** (`bimcraft-core-model`), with:

| Module | What it holds |
|---|---|
| `categories` | Category names made singular (`walls` → `wall`) |
| `codec` | Base64 |
| `colour` | A colour as `#rrggbb` or `[r, g, b]` |
| `crs` | EPSG codes, names and (feature `proj`) WGS84 projections |
| `geom` | Plan points, rings and faces, `unit3`, box union and the file coordinate limit |
| `ids` | `Id`, `Guid`, `FIRST_ID`, `LINKED` and the SplitMix64 `mix` |
| `ifc_data` | `SpatialGuids`, `Origin`, the IFC GlobalId codec and property-set names |
| `params` | The capped `bad(cmd, reason)` error wording |
| `shared` | Copy-on-write definitions (`Shared`, `Identity`) |
| `skeleton` | The straight skeleton roofs by footprint are made from |
| `units` | A project's units, display units, signs, rounding, `micron` and the sheet density |
| `world` | The offline world map |

The second crate is **`crates/core-io`** (`bimcraft-core-io`), with:

| Module | What it holds |
|---|---|
| `files` | The extensions of BIMCraft's files (`.bimc`, `.bimb`, `.bimt`, `.bimf`, …) |
| `xlsx` | A one-sheet workbook, read and written |
| `odt` | ODT templates: reading, filling and publishing a document set (feature `odt`) |

`ods` and `bcf` stay in `bimcraft-core` for now: `ods` builds a catalogue from the model, and `bcf` runs in a `Session`.

`bimcraft-core` depends on them and re-exports the modules, so `bimcraft_core::geom::P2` and
`bimcraft_core::units::Units` are unchanged. `crate::ids` keeps its `Elements` container and revision journal in the
core and re-exports the id and GUID types from `core-model`. The sign types and `rounded`/`signed` used to live in
`dims`; they are in `units` now, and `dims` re-exports them. `model.rs` now reads its IFC data, DXF box union and file
coordinate limit, sheet density and the `category`/`micron` helpers from `core-model`; `ifc`, `dxf`, `sheet` and
`commands` re-export those names, so their callers are unchanged. The pure helpers `base64`, `colour`, `unit3`,
`hundredth` and `bad` moved too, and the `elevation`/`project_info` command handlers moved into `commands/`, leaving
those modules engine-free outside their tests.

The command handlers have been split out of the domain modules: `groups`, `framing`, `clash`, `standard_colors`,
`relevel`, `timber`, `rooms`, `constraints`, `elevation`, `project_info`, `classification`, `parameters`, `codes` and
`schedule` no longer name `Session` outside their tests. The element JSON and its helpers live in `model_json.rs`, and
`schedule` reads `element_json_with` from there. Only the engine/IO service modules still reference `Session`:
`shortcuts`, `sample/tower`, `sample/highrise`, `progress`, `codes/diff_demand` and `autosave`.

What still has to move, in order:

1. `model` and the domain modules into `core-model`, once the rendering types they store are split out (`PlaneView`'s
   text types, `View3D`'s display data and the 3D solids it asks for, `graphics` data, textures, `pdf_in`'s `PdfDoc`,
   `dxf`'s types, and the shared `export` types).
2. The tests inside those modules: they use `Session`, so they move to `crates/core`/`core-domain-tests`, or
   `core-model` takes a dev-dependency on `bimcraft-core` if Cargo allows that cycle.
3. `render`, `view3d`, `font`, `texture`, `paint`, `sheet` and `pdf` into `core-render`, once the model no longer owns
   their types.
4. `engine`, `commands`, `snap` and `schedule` into `core-engine`, once model code stops calling `Session`.
5. `bimc`, `ifc`, `import`, `export`, `dxf`, `xlsx`, `step` and `bcf` into `core-io`.

Until those moves land, `ifc`, `dxf` and `render` are declared as layer markers, but do not turn their modules off.

`bimcraft-core` never depends on `bimcraft-rvt`: the Revit reader is Apache-2.0 only, behind the CLI's and the desktop's
`rvt` feature (`docs/rvt-provenance.md`). The core's feature list has no `rvt`; a reader crate would be a consumer, not
a layer of the core.
