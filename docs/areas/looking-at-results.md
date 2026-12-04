# How to look at the result of a change

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

- Desktop (`crates/ui-rune`, the only one since egui was removed on 2026-12-04; a workspace of its own, [the Rune UI](rune-ui.md)):
  `cargo build` in `crates/ui-rune` and then `target/debug/bimcraft --sample` need a display and Rust 1.99.1 (the folder's `rust-toolchain.toml`). After a UI
  change, look at a screenshot of the window in both themes, Dark and Light (Settings, or `"theme"` in `settings.json`), and in both
  profiles (`--rev`, `--bimcraft`). With no display, `bimcraft --snap out.png --size 1280x800` renders the window on whatever
  Vulkan the machine has (Mesa's lavapipe with no card: `mesa-vulkan-drivers`, and `libxkbcommon-x11-0` to open a window at all);
  `--tree out.json` dumps its elements and their accessibility tree, `--script s.json --frames N` drives it and prints the frame
  cost, and `LC_ALL=zh_CN.UTF-8` (or `vi_VN`, `pl_PL`) shows another language. Nothing compiles on the maintainer's machine, so
  `.github/workflows/rune-ui.yml` builds it and uploads those pictures as the `measurements` artifact (`gh run download RUN -n
  measurements`).
- The 3D view: Rune draws the core's software picture of the scene on a thread of its own and has no graphics-card path (that went
  with egui, so `gpu_speed` and `the_card_draws_what_the_processor_does` are gone; the core's `view3d/gpu.rs` mesh is no front
  end's now). Look at the 3D view with `--snap` after `BIMCRAFT_RUNE_VIEW=3d`, or with the `render` command below.
- Updates: the banner and Settings rows are drawn by tests that give an `App` an `Updater` on a `testing::Fake` network, made
  `.inline()` (its work on the calling thread) and `.target(Some(Target::Windows))` (a copy that can update itself), with
  `.handing_over(..)` standing in for the install (`crates/ui-rune/src/app/updater/tests.rs`). A live check of the real network code
  is a throwaway program in a scratch folder that calls `net::Ureq` and `check` against api.github.com; run it after touching
  `net.rs`, since a fake can't show what ureq or GitHub do (ureq's body limit once failed a real 8.9 MB download at its last
  byte, which only a real or a loopback server shows). The packaged build's own gate is `bimcraft --version`: it must print
  exactly `bimcraft <version>` ([updates](updates.md), [packaging](packaging.md)).
- Guides and snapping: after touching `alignment.rs` or `snap.rs`, run the core's tests (`cargo test -p bimcraft-core alignment
  snap`) and look at the plan with a tool in hand through `--snap` or `--script` (`crates/ui-rune/src/snapping.rs`, `paint/snap.rs`).
  The galleries of egui's `guide_refs.rs` (`BIMCRAFT_GUIDES_DUMP`) were removed with it.
- Plans: `bimcraft-cli run --sample --save /tmp/plan.png`, then read the PNG. After any drawing change, look at it. A level's
  reflected ceiling plan: `render {"view": "Level 1", "ceiling": true, "path": "/tmp/rcp.png"}`.
- 3D: `bimcraft-cli run --sample --cmd 'render {"view": "{3D}", "path": "/tmp/3d.png"}'` (`azimuth` and `elevation`
  turn it). After touching `view3d.rs`, look at it. Sections and elevations render by name the same way: `"view": "Section 1"`.
- A camera: `bimcraft-cli run --sample --cmd 'camera {"eye": [-5000, -4000, 1600], "target": [4000, 3000, 1200]}'
  --cmd 'camera {"view": "Camera 1", "lens": 50}' --cmd 'render {"view": "Camera 1", "path": "/tmp/camera.png"}'` makes,
  changes and looks through one (a `view` alone reads it back). In the window, make a camera, pick its mark on the plan and
  change Name, Eye, Target and Focal Length in Properties: the mark moves and the 3D tab, open on it, follows at once.
- Scale, detail level and style: `bimcraft-cli run --sample --cmd 'scale {"view": "Level 1", "scale": 100}' --cmd 'render {"view": "Level 1",
  "path": "/tmp/plan.png"}'` (annotation follows the scale at that picture's zoom, so the one that fits is not the one a sheet prints; a fit leaves room for it, `fit_by`,
  which finds the largest scale whose view and annotation both fit: render at 1 : 20 and 1 : 500 and look for what's cut at the edge),
  `detail {"view": "Level 1", "detail": "coarse"}`, and `visual_style {"style": "wireframe"}` then `render {"view": "{3D}", ...}`. After
  touching `Drawing::grow`, a layer or opening symbol's detail, or `Scene::wireframe`, look at them. In the desktop, the bar's menus in both themes.
- Schedules: `bimcraft-cli run --sample --cmd 'schedule {"category": "rooms"}'` returns its columns, rows and totals (and
  `available`, the fields there are); one placed on a sheet prints as a table: render the sheet and look at it.
- Callout: `detail_view {"parent": "Level 1", "region": [[0,0],[2000,1500]], "scale": 5}` makes a plan fragment,
  `render {"view": "D-01", "path": "/tmp/detail.png"}` draws it, and `render {"view": "Level 1"}` shows its mark on the
  parent. After touching `render::detail`, `render::detail_mark` or `render::section_geometry`, check that the fragment
  matches the parent when `region` changes, and that annotation stays where it is in the model.
- Sheets: `bimcraft-cli run --sample --save /tmp/sheets.pdf` prints every sheet; read them back with poppler (`pdfinfo`,
  `pdftoppm -png`) when it's installed. `render {"view": "A101"}` draws one sheet as a PNG.
- Glass: a wall whose layer is the Glass material (or a window), rendered in `{3D}` with a column behind it, shows the column through it;
  its IFC material style has a second argument in `IFCSURFACESTYLESHADING`.
- IFC: `bimcraft-cli run --sample --save /tmp/house.ifc`. After touching `ifc.rs`, validate with IfcOpenShell:
  `ifcopenshell.validate.validate(f, logger, express_rules=True)` (needs pytest installed), then build every product's shape
  with `ifcopenshell.geom.create_shape` and compare wall and roof volumes with a hand calculation. `python ci/validate_ifc.py x.ifc`
  does the first two, as CI's IFC job does on the sample and on `ci/ifc-coverage.txt` (add a line there for a new kind of element).
- Structure: after touching `runs.rs` or how a run, a footing or a structural column goes to IFC, export beams (level, sloped, round), footings, a strip
  footing, columns and a structural floor, validate with IfcOpenShell (`express_rules=True`), and compare each product's volume and bounding box
  with a hand calculation (a round section is a polygon in IfcOpenShell's tessellation: a fraction of a percent short). Read the material profile
  sets back (`ifcopenshell.util.element.get_type` and `get_material`: each beam, column and footing has an `IfcMaterialProfileSetUsage` of its type's
  set, with the cardinal point, and the set's profile is the type's width and depth, or half its width as a radius). Look at the plan, a
  section across a beam, and the 3D view in both themes.
- Discipline tabs (Plumbing, Electrical, SPDA, Data): after touching `fixtures.rs`, `runs::IFC`, `Category::ifc` or the run arm of `ifc.rs`, script
  one of every run category (sloped, upright, each justification, in a system) and one of every starter family, `--save` the IFC, validate it with
  IfcOpenShell (`express_rules=True`: 0 statements), build every product's shape and compare the runs' volumes and boxes with a hand calculation,
  check the `IfcSystem`s with the runs assigned to each and the proxies' object types, then read it back (`run x.ifc --cmd 'elements {"category": "pipe"}'`)
  as written, with its bodies turned into triangle meshes by IfcOpenShell, and with BIMCraft's `BIMCraft_Run` property sets taken out. Look at each
  tab, a run tool's preview, a fixture tool with its Type Selector open, Edit Type, a section across a pipe and a tray, and the 3D view with the
  walls hidden (`graphics {"view": "{3D}", "hide": ["wall"]}`), in both themes.
- IFC import: after touching `import.rs` or `step.rs`, open the sample's IFC (`run house.ifc --cmd 'elements {}'`) and
  compare it with the sample, then the same file with its bodies turned into triangle meshes by IfcOpenShell, and a
  building written with IfcOpenShell's API. Render what came in and look at it. For what has no element (generic components),
  write that building with coverings, a curtain wall's parts, terrain and the like, save it back and compare each product's
  class, predefined type, type object and box with IfcOpenShell (`ifcopenshell.util.element.get_type`, `geom.create_shape`). After touching how phases and design options
  cross (`ifc::PHASING`), do it with a phased sample too: `run --sample --script phased.txt --save p.ifc`, `convert p.ifc
  p.bimc`, and compare `phases`, `phase_filters`, `phase_overrides`, `option_sets` and each element's `params` with the project's.
