# The Rune UI

BIMCraft's desktop is `crates/ui-rune`, drawn by [Rune](https://github.com/anomalyco/rune), a pre-release native Rust UI framework,
and it is the only one: the user ruled on 2026-12-04 that Rune is the default and only UI ("The ruling of 2026-12-04", the last section
here), and the egui window (`crates/ui-egui`, 317 files and 172,000 lines with its tests, with `BimApp` in `lib.rs` as its hub, and the
app `apps/bimcraft`) was removed from the tree that day. It is in git history, in the last commit before the one that deleted it. This
file began as the plan to replace egui, and it keeps that plan's measurements and the dated paragraph of each round, so most lines
below still name egui and the binary `bimcraft-rune` (the name until the ruling, `bimcraft` now): read them as what Rune was measured
against and ported from. The BIMCraft and Rev profiles are one app with a shared look. Notes for working in the crate:
[crates/ui-rune/CLAUDE.md](../../crates/ui-rune/CLAUDE.md).

Why: egui is immediate mode and repaints the whole interface when the pointer moves, which pins a CPU on a machine with no graphics
card (PR 628 measured 1.78 of 2 cores on a Windows VM on WARP). Rune keeps a retained tree and redraws what changed.

## What is built (stages 0 and 1, the first slices of 2, 3 and 4)

A window of the sample house that works end to end, small on purpose:

| Module | What it does | Tests |
|---|---|---|
| `app.rs`, `app/tests.rs` | the state and what its handlers do; the only place that meets the core (`render::draw`, `Drawing::pick`, `Session::execute` for every change: `delete`, `undo`, `redo`, `modify`, `open`, `save`) | 31, no window |
| `ui/` | the plan canvas, the top bar (Open and Save through the system's file dialogs, Undo, Redo), the Tools palette or the ribbon, Properties (a `rune_kit::TextInput` for each field the core may take a `modify` of), the browser of levels, the status bar, as functions of `App` | 17, Rune's headless `Runtime` (dialogs answered by the test) |
| `project.rs`, `profile.rs` | where a project comes from (`--sample`, `--highrise`, a file through `open`), and the two profiles of one app: BIMCraft's palette, Rev's ribbon | 2 |
| `camera.rs` | pan, zoom and Zoom In Region in the core's `View`, hostile numbers refused | 6 |
| `select.rs` | what a click or a box does to the selection: Ctrl adds, Shift takes away, a plain pick replaces; a box left to right takes what it holds, right to left what it touches (stage 3, slice 1) | 3 |
| `paint.rs`, `paint/snap.rs` | a `Drawing` as Rune shapes: strokes, polygons, dashes split, lettering through `text::triangles`, colours in linear light, the box being dragged; and what a pick shows: the points picked, the guides, the glyph of the snap | 7, 6 |
| `snapping.rs` | where a point picked at the pointer lands: the core's `snap::snap` and `AlignmentGuideService` with the pixel reach (10 and 6), the guide held a little longer (12 px to leave, 8 to enter), the name of what it is on (stage 3, slice 4) | 6 |
| `tools.rs` | the table of tools both profiles draw (the seed of the shared registry below) | 2 |
| `tooling.rs`, `app/tooling.rs`, `ui/draw_bar.rs`, `paint/preview.rs` | the plan tools as data: the points picked become a command through `Session::execute` (the Draw shapes through the core's `draw.rs`, the Place tools, Move, Copy, Rotate, Mirror, Split, Trim to Corner, Align, Offset), Enter, Backspace, a preview of the next click ([plan tools](rune-ui-tools.md)) | in the area doc |
| `context.rs`, `grips.rs`, `tempdim.rs` and their `app/` and `ui/` parts | the right-click menu, grips on a selected wall, run or grid, and temporary dimensions: **copies of egui's logic**, to be folded into the core when egui adopts them | in the area doc |
| `forms.rs`, `finder.rs`, `typeprops.rs`, `settings.rs`, `app/dialogs.rs`, `ui/dialog.rs` and kin | the generic command form from every command's params doc (all 282), Find (Ctrl+K), Type Properties, `settings.json` shared with egui and the Settings dialog ([dialogs](rune-ui-dialogs.md)) | in the area doc |
| `props/`, `app/properties.rs`, `ui/properties/` | the Properties palette: egui's rows table as data, groups that fold, units, a type selector, several elements at once, the plan's own view ([properties](rune-ui-properties.md)) | in the area doc |
| `props/plain.rs`, `status.rs` | the first plain rows and editable fields from `element_json` and what a typed value becomes (Type Properties and the generic form still read them); the status line | 3, 3 |
| `views.rs`, `worker.rs`, `section.rs`, `sched.rs`, `paper.rs`, `orbit.rs`, `export.rs` and their `app/` and `ui/` parts | the views beyond the plan: the Project Browser's every view, sections and elevations, schedules, sheets and the 3D view made on a thread of their own or as a grid, and PDF and PNG export through the core's `export` command ([views](rune-ui-views.md)) | in the area doc |
| `lang.rs` | `t`, `tf`, `tc` over the catalogs egui reads (`translations/ui/*.po`), English fallback | 3 |
| `software.rs` | `--software`: tells the window `CpuFirst::Only` (see "Choosing the CPU renderer") | 1 |
| `tests/layout.rs` | no source file passes 1,200 lines | 1 |

`props.rs`, `status.rs` and `tools.rs` stay in this crate, though the root rule is that what any front end needs belongs in the core:
they are a hundred lines each and nothing in egui could use them yet. Each moves to the core, as a pull request of its own, the first
time egui adopts it (see "what stays shared").

The pointer moves over the plan without rebuilding it: the drawing is one element kept by `memo` while the drawing is the same, the
pointer only changes the small hover layer, and a drag or a wheel draws again through the core. Every change (Delete, Undo, Redo) is
`Session::execute`; the UI reads `session.model` and never edits it (a test deletes an element through the Delete button and
brings it back through Undo). Not drawn yet, and counted rather than drawn wrong (`Painted::skipped`): pictures (`Prim::Image`).
Strokes are round-capped and round-joined where egui and the core's own painter mitre the corners of thick lines.

## One workspace or two

Rune's README asks for `[patch.crates-io]` forks of winit, sctk-adwaita, parley_engine, wgpu-hal, naga and three accesskit crates in
the workspace root, and cargo applies a patch to every crate of the workspace. eframe 0.38 builds on stock winit and wgpu, so one
workspace would build one of the two UIs wrong.

**Chosen: `crates/ui-rune` is a workspace of its own**, excluded from the root (`exclude` in the root `Cargo.toml`), with its own
`Cargo.lock` and a pinned toolchain (Rune's, 1.99.1, in `rust-toolchain.toml`). It depends on `bimcraft-core` and `bimcraft-i18n` by
path, and nothing depends on it. Against the other option, a branch that drops egui: that one cannot merge to main while egui ships,
and it forks every outside contribution to the UI. The cost of a workspace of its own is that `cargo test --workspace` does not reach
it, so `.github/workflows/rune-ui.yml` runs fmt, clippy and tests on Linux, Windows and macOS (a path filter: this crate, the core,
the i18n crate, the catalogs, the root `Cargo.toml`), and a second lockfile has to be kept (`cargo generate-lockfile` inside the folder).
With egui gone (2026-12-04) the reason is gone too and joining the root workspace would work (one lock, the patch table in the root
manifest, one toolchain pin and `rust-version`); it is not done, and the release jobs build this folder on its own with `--locked`.

Checked: the manifest test (`only_the_desktop_app_can_reach_the_network`) reads every `crates/*/Cargo.toml` and passes with this one
(no `ureq`, `rustls`, `reqwest` or `hyper` line, and no crate of the core, the apps or the CLI depends on this one). Beyond the test,
`cargo tree -i` finds none of `ureq`, `reqwest`, `hyper`, `rustls`, `native-tls`, `openssl`, `h2` or `curl` anywhere in the 492 packages
of the Rune graph: Rune brings no HTTP client. Licences: 484 of the packages are MIT, Apache-2.0, Zlib, BSD or Unicode-3.0 (or their
combinations; counted at the first pin); `r-efi` offers LGPL beside MIT and Apache-2.0. Rune's `ogg-audio` default feature is left off because it
brings MPL-2.0 audio decoders on macOS and BIMCraft plays no sound, and so is `hunspell`, which brings `spellbook` (MPL-2.0; at the first pin Rune
compiled it for the web only, at the second it is out of the lock), with `png` (the web's) and `wayland-csd-title`. `NOTICE` carries
Rune's MIT notice and Inter's (OFL) with its text in `assets/fonts/inter/OFL.txt`, and every package carries that file as
`fonts/inter/OFL.txt`, as it carries the Plex ones.

Rune is pinned to revision `3c25119c6f618f3bf4f4e14584fffc564087eed5` of `dev` (2026-12-01; it was `80cfdbc1a` of 2026-11-24 until the bump of
this date, which took 907 commits and 732 changelog entries and needed no change of the crate's `ui/` beyond `software.rs`, one CI cycle). It never
rewrites `dev`. It has no API promise (25 library crates, and the unreleased changelog holds more than 1,900 entries), takes issues and no
pull requests, and changes daily. Bumping it is one revision in every `rev` of `Cargo.toml` (the crate's `CLAUDE.md`) and a rebuilt lockfile.

## What costs what with no graphics card

The question that started this: egui repaints the whole interface when the pointer moves. Measured on GitHub's runners, which have no
graphics card (Linux: 4 vCPUs, an X server in Xvfb, Mesa's lavapipe as the only Vulkan device; Windows: 4 vCPUs, a 1024x768 desktop, the
Basic Render Driver, which is WARP, and egui's own note on that desktop says "No graphics card found: drawing in software, frame rate
limited"), by `.github/workflows/rune-ui.yml` (jobs `build-*`, `measure` and `measure-windows`; `ci/measure-all.sh`, `ci/measure-ui.sh`,
`ci/measure-ui.ps1`; artifacts `measurements` and `measurements-windows`). The local machine has a card and no software Vulkan, and
builds nothing, so none of it was done here.

**Method.** Each UI starts in a 1280x800 window (the Windows desktop is smaller, so the right-hand column is off screen there; the pointer
stays on the plan), settles for 12 seconds (45 for the tower), and sits idle for 10. Then the pointer moves round an ellipse over the plan
(1,500 moves, about 55 a second; `xdotool` on Linux, `SetCursorPos` on Windows), the wheel turns (200 notches, ten in and ten out, about
30 a second) and the plan is dragged once round a circle (1,000 moves, the middle button for egui, which pans with it, the left for Rune).
The process's CPU time (user and system, every thread, so the software rasterizer's threads too) is read over each stretch and divided by
the events. Every UI ran twice, one after the other; a table gives the range of the two. Idle is 0.00 cores for every UI, egui included.
*Cores* is CPU seconds a second (4 is the machine); the other columns are CPU milliseconds an event, the nearest thing to a frame's cost
that the same method gives both toolkits. Rune is `bimcraft-rune` of this branch: the top bar, a Tools palette of 36 rows (the BIMCraft
profile) or a ribbon (Rev's), the plan, Properties, the levels of the browser and the status bar. egui is `bimcraft` as it is on this
branch's base (ec8b641df) and as main has it since 73aceeae8, the join of PR 628 (frames paced by their cost on a software adapter, one
in flight).

**Linux, the sample house** (12,500 instances in the plan):

| UI | pointer: cores | pointer: CPU ms a move | wheel: ms a notch | drag: ms a move | memory MB |
|---|---|---|---|---|---|
| egui, base of this branch (ec8b641df) | 2.499 to 2.714 | 42.61 to 45.09 | 388.5 to 413.8 | 49.55 to 52.45 | 476 to 495 |
| egui, main since PR 628's join (`BIMCRAFT_SOFTWARE=1`) | 1.23 to 1.362 | 21.05 to 23.32 | 219 to 233.5 | 27.64 to 29.68 | 461 to 480 |
| Rune on lavapipe (its default) | 2.616 to 2.794 | 43.08 to 46.18 | 72.1 to 72.55 | 25.18 to 26.45 | 265 to 267 |
| Rune on its CPU renderer | 0.178 | 2.89 | 42.45 | 22.16 to 22.2 | 91 |
| Rune on its CPU renderer, Rev's ribbon | 0.115 to 0.117 | 1.9 to 1.91 | 40.3 to 40.45 | 21.51 to 21.61 | 91 |
| Rune on lavapipe, Rev's ribbon | 2.601 to 2.773 | 42.77 to 46.06 | 69.2 to 69.25 | 25.04 to 25.8 | 263 |
| Rune on lavapipe, the plan as an image | 3.324 to 3.536 | 55.15 to 58.65 | 102.15 to 104.1 | 28.06 to 29.14 | 259 to 260 |
| Rune on its CPU renderer, the plan as an image | 0.169 to 0.173 | 2.77 to 2.85 | 79.75 to 80.05 | 27.7 to 27.73 | 90 |

**Linux, a big project**: three storeys of the annotated reference tower, saved by `bimcraft-cli` and opened by both (about 30,000
elements; the plan of a level is the dense picture the Rune window shows):

| UI | pointer: cores | pointer: CPU ms a move | wheel: ms a notch | drag: ms a move | memory MB |
|---|---|---|---|---|---|
| egui, base of this branch | 2.068 to 2.081 | 34.65 to 34.81 | 334.1 to 334.15 | 44.83 to 45.74 | 3365 to 3627 |
| egui, main since PR 628's join | 0.995 to 1.025 | 16.61 to 16.96 | 200.85 to 208.35 | 28.41 to 28.66 | 3350 to 3528 |
| Rune on lavapipe | 1.899 to 1.922 | 31.33 to 31.71 | 136.1 to 136.3 | 16.47 to 16.49 | 1352 to 1354 |
| Rune on its CPU renderer | 0.959 to 0.961 | 15.55 to 15.62 | 131.45 to 131.6 | 16.4 to 16.46 | 662 to 663 |

**Windows, the sample house**:

| UI | pointer: cores | pointer: CPU ms a move | wheel: ms a notch | drag: ms a move | memory MB |
|---|---|---|---|---|---|
| egui, main since PR 628's join (it finds the missing card itself) | 3.198 to 3.328 | 102.15 to 107.04 | 76.95 to 85.47 | 58.61 to 62.95 | 179 to 194 |
| the same with `BIMCRAFT_SOFTWARE=1` | 3.3 to 3.324 | 106.43 to 106.95 | 81.02 to 81.56 | 61.17 to 62.83 | 178 to 179 |
| Rune on WARP (its default) | 1.374 to 1.41 | 38.57 to 39 | 83.2 to 84.69 | 58.69 to 58.88 | 390 to 405 |
| Rune on its CPU renderer | 0.1 to 0.151 | 2.99 to 4.29 | 48.36 to 60.78 | 33.28 to 33.83 | 62 to 64 |
| Rune on its CPU renderer, Rev's ribbon | 0.086 to 0.12 | 2.57 to 3.61 | 50.94 to 63.52 | 32.91 to 35 | 62 to 63 |

**Windows, the tower**:

| UI | pointer: cores | pointer: CPU ms a move | wheel: ms a notch | drag: ms a move | memory MB |
|---|---|---|---|---|---|
| egui, main since PR 628's join | 3.109 to 3.176 | 90.09 to 92.55 | 74.22 to 76.33 | 34.22 to 36.52 | 4220 to 4453 |
| Rune on WARP | 3.305 to 3.357 | 95.32 to 97.47 | 130.31 to 130.47 | 102.33 to 103.75 | 4724 to 4926 |
| Rune on its CPU renderer | 0.985 to 0.998 | 27.04 to 27.5 | 47.81 to 48.05 | 42.41 to 42.58 | 978 to 995 |

**What it says.**

- **A pointer moving over the plan, the case of PR 628**: Rune on its CPU renderer costs 3 to 4.5 ms of CPU a move on the house on Linux
  (0.18 cores in the last run) against egui's 43 to 45 (2.5 to 2.7) and 21 to 23 with PR 628's join (1.2 to 1.4): a tenth to a fifteenth of
  egui's, and a fifth to an eighth of the join's. On Windows, 3 to 4 ms (0.1 to 0.15 cores) against egui's 102 to 107 ms (3.2 to 3.3 cores of
  4) with the join and 106 with the variable forced: **a twenty-fifth to a thirty-fifth, on a machine whose adapter is the one that started
  this**. PR 628's join does not make egui cheap per move there.
- **At the first pin (`80cfdbc1a`), Rune's default path is only as cheap as the adapter lets it be** (the bump of 2026-12-01 changed that: see "The default path after the bump"). It hands the window to the GPU as soon as a device exists. On
  lavapipe that costs 43 to 46 ms a move (2.6 to 2.8 cores), about egui's; on WARP 39 ms (1.4 cores) against egui's 105, which is 2.7 times
  less but ten times the CPU renderer's. What is cheap is Rune's CPU renderer, which repaints the tiles that changed (here the hover layer
  and the status text), not the window.
- **A denser chrome costs the CPU renderer nothing**: with Rev's ribbon (a tab's 13 tools and the 10 of Modify, each a button with its icon and name)
  over the same window it is 1.9 ms a move on Linux and 2.6 to 3.6 on Windows; the GPU path stays where it was.
- **A big plan is where Rune's lead narrows**: on the tower the CPU renderer costs 15.6 ms a move on Linux (1.0 cores) against egui's 35
  and 17 with the join, and 27 ms on Windows against 90 to 93. One cost in this crate grows with the plan, the hover pick, which walks
  every primitive of the drawing (`Drawing::pick`, the core's, which egui calls the same way); it was not isolated here. A spatial index in
  the core would serve both UIs. Rune on the GPU path with the tower is 31 ms on Linux and 95 to 97 on Windows (3.3 cores).
- **Memory**: Rune on its CPU renderer 91 MB on the house and 660 MB on the tower, against egui's 460 to 495 and 3.4 to 3.6 GB; on Windows
  62 MB and 1 GB against 180 to 195 MB and 4.2 to 4.5 GB, and Rune on WARP with the tower 4.7 to 4.9 GB.
- **The plan as the core's own raster in one image** (`BIMCRAFT_RUNE_PLAN=pixels`, `render::raster`) is no better: the same 3 ms of hover
  on the CPU renderer, 55 to 59 ms on lavapipe, and on the CPU renderer a wheel notch 1.9 times dearer than as shapes. The shapes stay.
- **The wheel and a drag**: Rune 42 ms a notch on the CPU renderer (72 on lavapipe), egui 389 to 414 (219 to 233 with the join); a drag
  22 ms a move, egui 50 to 52 (28 to 30). Not to be taken at face value: a drag costs the same 22 ms in every Rune variant, which points at
  the one thing they share, the core's `render::draw` of the plan, run once per event on the UI thread. That is a naive loop; egui avoids
  it by moving the last drawing and asking a worker for the exact one. Rune's answer is `live_offset`, `live_scale` and `tx.live_only()`, a
  camera that skips the view, the diff and the layout (its own bench: 13.7 ms a frame down to 2.0 at 6,000 elements); stage 3 does the same.
- **The live camera, measured (stage 3, slice 3, run 45525844245 at 3dcf6079b; two runs each, the pan now with the middle button as egui's).**
  `App::glide` moves the last drawing through `live_offset` and `live_scale` and has the core draw it exactly 150 ms after the camera
  stops. CPU time a wheel notch / a pan step, before (the same code with the core drawing again each time) and after:

  | | wheel, before | wheel, after | pan, before | pan, after |
  |---|---:|---:|---:|---:|
  | Windows, WARP, CPU renderer, house | 48 to 61 | 1.8 to 2.6 | 33 | 12.6 to 13.4 |
  | Windows, CPU renderer, tower | 48 | 52 to 67 | 42.5 | 39 |
  | Windows, default GPU path, house | 83 to 85 | 87 to 93 | 59 | 80 to 81 |
  | Linux, lavapipe, CPU renderer, house | 42 | 95 | 22 | 11.8 to 11.9 |
  | Linux, CPU renderer, tower | 131 | 85 to 97 | 16.4 | 21.8 to 22.1 |
  | Linux, lavapipe GPU path, house | 72 | 298 to 307 | 25 to 26 | 30.8 |
  | Linux, lavapipe GPU path, tower | 136 | 283 to 297 | 16.5 | 26 |

  The pointer over the plan (2.8 ms a move on the CPU renderer) and the idle cost did not move. So the live camera is a large win where it
  was meant for, a Windows machine with no card on the CPU renderer over a plan of the house's size (a wheel notch a twenty-fifth, a
  pan step two fifths), level over the tower there, and mixed or worse on Linux and on any software-GPU path, where Rune seems to draw
  a scaled subtree again in full each frame (the cost sits in the live frames, not in the core). I have not profiled why. The window
  therefore opened in `CameraMode::Live` on Windows and `Exact` elsewhere; since 2026-12-08 it opens in `Live` everywhere
  (`BIMCRAFT_RUNE_CAMERA=exact` keeps the old path): Linux now draws through GL, where the software-Vulkan caveat does not apply, and the
  wheel eases to its target over 0.12 s instead of jumping. To be measured again when Rune's Linux CPU renderer is released. A real card,
  which composites a scaled layer for nothing, was not measured.

  Two more runs say how far to trust the table. The Windows house, `Live` again (runs 45532642548 and 45538998003): a wheel notch 2.8 to
  3.4 and then 4.2 to 5.6 ms, a pan step 13.6 and then 18.1 to 18.4 against 33 for `Exact`: the runners differ by a third, the win does not.
  And a trap on Linux: with `Exact` still on, but the layers inside the wrapper element bound to the live offset and scale at rest (run
  45532642548), the house's wheel notch cost 80 to 84 ms against 42 and its pan step 17 against 22, so the wrapper alone, doing nothing,
  changes the cost on that renderer in both directions (not profiled). `Exact` therefore has no wrapper; the layers are the canvas's own
  children, as before, and every Linux number came back to the commit before the live camera's (run 45538998003: house wheel notch 43,
  pan 22.2, pointer 2.8 to 3.0 ms; tower 133 and 16.5).
- **Frame cost, by each toolkit's own clock.** egui's `--bench` (frames forced as if the user kept moving, on the real window): a median
  frame of 22 to 29 ms idle and zoomed, 33 ms panned, on two different runners; with the join of PR 628, 48 to 82 ms, because it paces
  on cost (14 to 15 frames a second panned or zoomed against 31 to 32: PR 628 buys its CPU with frame rate). Rune headless on lavapipe
  (`--script`, CPU time of update, build and submit): a hover frame at a median of 42 to 65 ms over at least four runs of the same binary, and a zoom
  scene that leaves 832 instances in view costs 44 to 67 ms too, so the GPU path's cost on a software adapter is a floor per frame and not
  a function of the content. One full-window repaint on the CPU renderer (1280x800 at 2x, 12,516 instances) is 19.5 ms of CPU, and 44 of its
  4,096,000 pixels differ from the GPU's frame, by 9 of 255 at most.
- **Repeatability**: the two runs of a variant agree within 10% in one run. Across the runs of 2026-11-24 the same variant moved by 8% for
  the others and from 2.9 to 4.5 ms for Rune's CPU renderer (the runners differ), so the ratios above are the finding, not the third
  digit.

**The default path after the bump** (pin `3c25119c6`, 2026-12-01; the same two legs and the same ten-storey tower settled for 120 s as the baseline run
46558449520 at the first pin; two runs of the new pin, 46656174577 and 46671610042, two rounds each, so four samples against two; the ranges
are across all of them). The question was whether Rune's default path, with no environment variable, now costs what its CPU path costs.
CPU milliseconds a pointer move, and the process's memory:

| | path | first pin: ms a move | first pin: MB | after the bump: ms a move | after the bump: MB |
|---|---|---|---|---|---|
| Linux (lavapipe), the house | default (no variable) | 47.1 to 49.8 | 273 to 274 | 4.4 to 4.8 | 215 |
| | `RUNE_CPU_FIRST=only` | 3.9 to 4.1 | 101 | 4.5 to 4.8 | 104 to 105 |
| | `--software` | (started again with the variable) | | 4.6 to 5.1 | 104 |
| Linux, the tower | default | 26.0 to 26.1 | 1,533 to 1,535 | 15.7 to 16.0 | 1,169 to 1,200 |
| | `RUNE_CPU_FIRST=only` | 15.8 | 879 to 1,107 | 15.7 to 16.0 | 1,057 to 1,073 |
| Windows (WARP), the house | default | 31.1 to 60.9 | 629 to 742 | 1.9 to 5.8 | 72 to 76 |
| | `RUNE_CPU_FIRST=only` | 4.8 to 5.1 | 71 to 72 | 5.2 to 6.0 | 73 to 75 |
| | `--software` | (a child process, not measured) | | 2.5 to 5.8 | 74 to 75 |
| Windows, the tower | default | 91.7 to 93.4 | 6,258 to 6,552 | 26.8 to 27.5 | 1,128 to 1,202 |
| | `RUNE_CPU_FIRST=only` | 27.1 to 27.2 | 1,062 to 1,112 | 26.8 to 27.2 | 1,140 to 1,202 |

egui with PR 628's join, for scale, did not change (the same binary): 21 to 23 ms on the Linux house, 15.4 to 16.5 on the tower; 102 to 107 on
the Windows house, 92 to 95 on the tower.

- **Yes: on both systems the default path now costs what the CPU path costs.** The Linux tower went from 26 ms to 15.7 to 16.0, the house from 47 to
  4.4 to 4.8, and the Windows tower from 92 ms and 6.3 to 6.5 GB (the WARP device) to 27 ms and 1.1 to 1.2 GB. The wheel (Linux house 65 to 69 ms a notch on
  either path, against 151 to 158 on the default path before) and the drag (16.9 ms against 17.8 on the default path) follow. Windows' house
  numbers swing from 1.9 to 6.0 ms between samples of the same binary on the same path (a hosted runner), so they say only that the two paths
  are the same.
- **`--software` is the same path as the variable**: 104 MB on Linux, as the variable's leg, against the default's 215 (the leg is new: it could not be measured when
  it started the program again).
- **What is not the same yet: Linux memory.** Under `Auto` Rune still makes the lavapipe device in the background after the first frame and only
  declines to hand over to it, so the default path holds 215 MB on the house against 104 for `CpuFirst::Only` (the tower: 1,169 to 1,200 MB
  against 1,057 to 1,073). On Windows there is no such gap (72 to 76 against 73 to 75 MB). The CPU cost while that device is made, at the start, was
  not measured (every leg is read after the settle).
- **Worse, or not shown to be better:** the CPU path's own house numbers read a little higher after the bump: the pointer move on Linux 4.5 to 4.8 ms
  against 3.9 to 4.1 (the Rev ribbon, 3.1 to 3.7 against 2.8 to 2.9), on Windows 5.2 to 6.0 against 4.8 to 5.1, and the Windows tower's memory 1,140 to
  1,202 MB against 1,062 to 1,112. That is 10 to 18% on one stretch, the size of a runner's run-to-run range here (the section above found 2.9 to 4.5 ms for the
  same binary), so it is not shown to be a regression, and the tower's cost, the wheel and the drag are level.
- Not measurable on a runner: a machine with a real graphics card (the default path hands over to it as before), macOS, and dansity's VM.

**What could not be measured here, and bears on the answer.**

1. **dansity's own Windows VM.** A GitHub Windows runner is the same class of machine (no card, WARP, 4 vCPUs) and egui itself says so, but
   it is not that VM: `bimcraft-rune --software` on it is the check that settles the case, and the artifact `bimcraft-rune-windows` of
   the run is the binary to give them.
2. **A chrome as dense as egui's.** egui here is the whole app (Tools, Inspector, Navigator, view bar, status bar); Rune's window now has
   a top bar, a palette or a ribbon, Properties, a browser and a status bar (about 150 elements). It costs the CPU renderer nothing, but
   the Family Editor's panels and the dialogs are not in it.
3. **A real card, macOS and the rest.** The hundred-storey tower is off this list: 1,200,101 elements (run 46696338894 on the pin of
   2026-12-01, settle 300 s, two rounds that agree). Linux: Rune's default path costs 15.6 ms a move and 3.4 to 3.5 GB, and so does its CPU
   path; egui costs 35 ms and 5.3 to 5.5 GB (with PR 628's join, 17 ms and 5.4 to 5.6 GB). Windows (WARP): Rune's default path costs 26 ms and
   2.4 to 2.5 GB, and so does its CPU path; egui costs 94 to 95 ms and 4.4 to 4.5 GB. At the first pin Rune's default path on Windows took 96 ms
   and 6.6 to 6.8 GB on the same tower (run 46645596502), so the guess that the tower would not fit a 16 GB runner was wrong: memory grows from
   about 1 GB at ten storeys to 2.4 GB at a hundred on Windows, and the cost of a move does not grow. A real card was not used by
   either UI. macOS (Metal, no software path), a screen reader in use, and the CJK fallback with no CJK font installed were not measured.
4. **Pan and zoom as a finished UI would have them** (above).

**Choosing the CPU renderer.** At the first pin Rune read `RUNE_CPU_FIRST` from the environment only, and a program cannot set its own
variable without `unsafe` (`std::env::set_var` is, in edition 2024), which this workspace forbids; so `--software` started the program again
with the variable set (`exec` on Unix, a child on Windows), and Rune's default path took lavapipe or WARP like any GPU. That was issue
[anomalyco/rune#2068](https://github.com/anomalyco/rune/issues/2068), filed 2026-11-24 and closed 2026-11-25 by three upstream changes, which the
pin of 2026-12-01 (`3c25119c6`) holds: `App::cpu_first(CpuFirst::Only)` and `WindowSpec::cpu_first` (#2099, `Auto` by default, `RUNE_CPU_FIRST`
still overrides the builder), a Windows rule that a machine whose only adapters are software ones (WARP) stays on the CPU painter under `Auto`
(#2130), and the Linux half (#2150: under `Auto` the background GPU is still made after the first frame, but when its adapter is
`DeviceType::Cpu`, lavapipe or llvmpipe, the window stays on the CPU painter and hands over only for a frame that needs a GPU-only feature).
`software.rs` is now `CpuFirst::Only` on the `App`, for `--software` and `BIMCRAFT_SOFTWARE=1`, with no second start; the default (`Auto`)
needs no flag on those machines. A pinned `WGPU_ADAPTER_NAME`, `RUNE_CPU_FIRST=0` or `CpuFirst::Off` opts out of the rule.

## GL on Linux (2026-12-08)

Rune's wgpu on Linux compiles the Vulkan backend only (at the pinned revision, `crates/rune-gpu/Cargo.toml` enables `wgpu`'s `vulkan`
for Linux and `gles` for Android alone). On a machine with no Vulkan adapter — the Fermi Quadro 600 of discussion #751, where Mesa
offers OpenGL 4.3 through `NVC1` — Rune therefore had no GPU path and drew with its CPU painter, while the 0.12.0 egui build used
OpenGL.

`crates/ui-rune/Cargo.toml` now carries a Linux-only direct dependency on the same `wgpu ~30.0.1` with the `gles` feature. Nothing in
this crate calls wgpu: Cargo unifies features across the graph, so Rune's own `wgpu` is built with `gles` too, and Rune's
`wgpu_instance()` (`rune/src/render/device.rs`, `Backends::all()`) enumerates the GL adapter. Rune's adapter picker
(`rune-gpu/src/pick.rs`) takes it where no Vulkan adapter is usable.

To force the GL adapter, name it the way `glxinfo -B` prints it: `WGPU_ADAPTER_NAME=NVC1`; `WGPU_POWER_PREF=low` or `high` steers
the choice too. `--software` (or `BIMCRAFT_SOFTWARE=1`) still forces Rune's CPU painter and is unchanged.

Status: the dependency was added on 2026-12-08; `cargo check` compiles it, and on the Fermi machine Rune ran on the GL
backend: `WGPU_ADAPTER_NAME=NVC1` logs `GPU "NVC1" (wgpu; Gl, Other)` and a headless snapshot of the sample house renders 14,683
instances; the unforced snapshot is byte-identical, and the window's process holds EGL/gallium and `/dev/dri/renderD128`, so the
default path is GL too. What is not measured is the dense-plan cost (wheel, pan, hover) and the adapter choice on a machine where
Vulkan works. Another driver may still refuse a pipeline: the springs use a storage buffer (`rune-gpu/src/springs.rs`), and storage
buffers, formats, `DUAL_SOURCE_BLENDING`, `IMMEDIATES` and limits vary by driver. If device or pipeline creation fails, the fix
belongs upstream — a Rune `gl`/`gles` feature or a supported fallback — not here, and the CPU painter remains. The other risk
is adapter preference: on a machine where Vulkan works, GL must not silently replace it; check the chosen adapter on such a machine
before treating this as a default.

## Vector zoom and the base margin (2026-12-09, `a60e2a7`)

Rune was bumped to `f9281c3` (PR [anomalyco/rune#4643](https://github.com/anomalyco/rune/pull/4643), issue #4550), which adds
opt-in screen-unit scaling under `live_scale`/`scale`. The plan's `world` element uses `live_scale` (Layer scaling): positions,
stroke widths, filled shapes and lettering all shrink or grow by the same factor, exactly as the settled `render::draw` will, so
the zoom is smooth and the settle has no size step. `ScreenScale::ALL` (`live_scale_screen`) was tried first and removed on
2026-12-09: it held stroke widths and text elements at 1× screen size, but the plan's lettering is filled vector glyphs
(`Prim::Text`'s fallback and `Drawing::text`'s strokes), so text scaled with the plan while linework stayed constant; on zoom-out
lines remained legible and text shrank away. `Exact` is unchanged.

The plan's base is drawn with `paint::base_margin` (`BASE_MARGIN = 0.5` of the canvas each side) and pinned at `(-m, -m)`
while `Live`; the canvas clips it. A zoom-out or pan within that margin brings in content that is already in the layer, so it
no longer appears in a jump when the exact drawing replaces it. `Exact` keeps `paint::base` and no margin.

A drawing kept from a zoomed-in camera covers only the canvas plus that margin, so a reverse zoom past it used to show empty
edges until `SETTLE`. `zoom_smooth` now draws the goal view at once when the goal reaches farther than the layer (`942bc0f`):
the move animates toward that drawing, its content is there from the crossing on, and `settle_if_still` only clears the live
transform when the camera is already the drawing. The core is drawn once at the crossing, not per frame. A long pan still waits
for the settle redraw beyond the margin; tiles are the next step.

Verified on the Fermi machine (debug build, GL): eight wheel notches in, a settle, then twelve out — the frame before the
reverse move settles and the settled one agree (whole plan, lettering and strokes in proportion); six notches out alone also
agree, and a text note placed just outside the right edge (inside the 0.5 margin) comes in and scales with it. Not measured yet:
the cost of the 4× base on dense plans and the release wheel/pan numbers. Content brought in by a long pan still appears only
with the settle redraw; tiles are the next step if that matters.

## The unknowns

Read from Rune's sources and docs at the pinned revision; what a run on the CI machines showed is marked (run).

**Docking panels.** `rune-kit` has `SplitView` (a sidebar and an inspector, resizable by their edge, collapsible, widths in a
`PaneState` the app keeps and saves), `Sidebar`, `Toolbar`, `Page` and `TabStrip` (tabs that open and close on springs, reorder by
drag, tear out, close with a middle click). It has no docking of palettes into any edge and no floating palettes inside the window.
A floating palette is a second OS window (`App::window`, with its own state, sharing the one GPU device). So `dock.rs` (1,557 lines,
palettes that dock to an edge or float) is rebuilt over `SplitView`, `TabStrip` and `El::on_drag`, with the layout as data (a
`DockLayout` in the core, saved in `settings.json`, which both UIs read).

**Tables.** `rune_kit::Table` is virtualised (100,000 rows scroll at 0.4 ms a frame, 3.4 ms when rows mount, on Apple silicon, by
Rune's own figures, not checked here), keeps selection, sort and column widths in a `TableState`, resizes columns by their header
edge, and exposes `grid`, `row`, `columnheader` and `gridcell` to screen readers. Cells are elements, so an editable cell is a
`TextInput` in the cell. No frozen columns, grouping or cell selection: BIMCraft's schedules (`schedule::Table` is already in the core)
need frozen headings and grouped rows, built over `Table`'s row hook. `Tree` and `FileTree` (50,000 files at 0.4 ms) are the Project
Browser's base.

**Rich text input.** `TextEdit::rich()` holds marks (bold, italic, underline, strike, code, link, colour), block attributes (bullets,
numbers, quotes, code), inline pills, HTML paste and export, undo with a history across a restart, IME for fields and for an editor an
app draws itself (`ime_cursor`, `App::on_ime`), and `allow_marks` to keep a field to what its store holds. That covers a dialog's text
field and the Assistant's composer. The note a person writes on the plan is the core's own layout (`text.rs`: font, size, runs), which
Rune's marks do not hold (no size or family per run), so notes keep the core's run model and use Rune for the caret, selection and IME
of an editor drawn on the canvas.

**A ribbon of the density BIMCraft needs.** There is none in the kit. It has `Button` in five `ControlSize`s (Mini to ExtraLarge),
`IconButton`, `SegmentedControl`, `Menu`, `Popover`, `Select`, `Tooltip` and `Keybind`, and Taffy's flexbox, which folds a panel when
its row runs out of room better than egui's immediate layout does. The ribbon (`ribbon.rs`, 827 lines) is built from those, from a
table of tabs, panels and buttons that lives in the core and that both UIs draw (see below). Not measured: the density of a full
Revit-style ribbon at 1x on a small laptop.

**Fonts.** Rune embeds Inter (Regular, Medium, SemiBold, OFL) and takes `AppSpec::fonts` and `AppSpec::families` to replace it, so the
window can stay in IBM Plex Sans and Mono as the egui app is (the two files are in `assets/fonts`). A character the app's fonts lack is
asked of the platform's own fallback when it is first laid out (fontconfig in process on Linux, DirectWrite on Windows, CoreText on
macOS; no folder is walked and no process is started), so Chinese needs no font search of ours (egui's `lang/font.rs`, 228 lines,
does one). Vietnamese and Polish are Latin Extended: Inter and Plex carry them. A text type that names a system font
(`TextStyle::family(Family::Named("Arial"))`) loads the installed face on first use and falls back to the sans slot when it is not
there; BIMCraft's notes on the plan do not depend on it, since the core reads the fonts and draws their outlines itself. (run) On the runner, with `fonts-noto-cjk` installed, `LC_ALL=zh_CN.UTF-8`
draws 墙, 门, 窗, 属性, 删除, 撤销 and 重做 in the palette and Properties through the system fallback, beside Inter's Latin where the
catalog has no Chinese ("Curtain Wall"); `vi_VN` draws the stacked Vietnamese marks (Cột kết cấu, Ống luồn dây, Thuộc tính) in Inter;
`pl_PL` draws ł, ś and ó (Właściwości, Ściana, Usuń). Not tried: no CJK font installed, Korean and Japanese, right to left.

**Window, file dialogs, language.** The window is winit's (patched), with a title, a size, a minimum size and, on macOS, `Chrome` for a
full-size titlebar. `tx.resize_window` and `WindowOptions::position` set size and place; Wayland can neither see nor set a window's
position (winit's own limit, egui has it too), and the frame Rune remembers across launches (`rune_mac::remember_frame`) is macOS
only, so size and position keep going in `settings.json` as `window.rs` does now. File dialogs are the `native-file-dialog` feature
(not enabled yet): `rfd` on Windows and macOS, and on Linux Rune calls the XDG desktop portal's FileChooser itself over zbus and
returns an error when the desktop has no portal, where egui's `rfd` falls back to GTK; the asks are `tx.open_file`, `tx.save_file` and
`tx.open_folder` with a callback, and a headless run answers them from a script (`Runtime::resolve_file_dialog`), which makes Open and
Save testable. The system language stays `sys-locale` through `lang.rs`; Rune has its own catalog crate (`rune-i18n`, ICU4X) that
BIMCraft does not need. Rune's web target (WebGPU, experimental, `WEB.md`) is not a goal: BIMCraft is a desktop app.

**Windows and macOS builds.** Rune's README: on Windows the MSVC toolchain needs only the Visual Studio C++ build tools; the GNU
toolchain also needs MinGW-w64's binutils for `dlltool`. On macOS the default Metal backend is Rune's own (objc2), with shader libraries
checked in (Xcode's Metal toolchain only to rebuild them). On Linux the `-dev` packages of `libxkbcommon` and `libwayland` at build
time, `libxkbcommon-x11-0` to open a window, and a software Vulkan driver (Mesa's lavapipe) on a machine with no card. The `check` jobs
of `rune-ui.yml` build and test this crate on `ubuntu-24.04`, `windows-latest` and `macos-15` (run): fmt, `clippy -D warnings`, 35 unit tests and the layout guard pass on all three (34 and the guard on the commit the
measurement ran on, before `software.rs`). Times with the build cache warm: Linux clippy 45 s and tests 6 min, Windows 1 and 8 min,
macOS 2 and 11 min; Linux with no cache, the Rune graph and the core included: clippy 2 min 16 s, the test build 8 min 30 s.

**What else the read turned up.** Rune is not GPU-only: it has a CPU renderer (`render::cpu_boot`, `CpuPainter`, tiles of 64x32, only the
tiles whose inputs changed repainted, one comparison of the instance list for a frame that changed nothing) that draws a window's first
frame before any GPU exists and keeps it live; a GPU that cannot be made leaves the window on the CPU (three tries, 30 seconds apart),
and `RUNE_CPU_FIRST=only` never starts the GPU. That landed on Windows on 2026-11-12 and on Linux on 2026-11-24, in `dev`, unreleased; since 2026-11-25 an app asks for it (`App::cpu_first`) and a machine whose only adapter is a software one gets it by default ("Choosing the CPU renderer").
Its README says it is 'not measured on a real GPU or a real desktop'. Accessibility is AccessKit on all three systems (UI Automation,
NSAccessibility, AT-SPI), the same family egui's `accesskit` feature uses, and `Runtime::accessibility_json` makes the tree testable.

## The modules, and the order

This is the plan as it stood while egui shipped. Its parity rule and its five extractions "to main as a pull request that touches
`crates/ui-egui` as little as it can" are overtaken: nothing waits for egui to adopt anything, and a piece that both windows needed now
moves into the core only when it earns it.

The target layout of `crates/ui-rune/src`, so the next hundred modules have a place and no file becomes the next `lib.rs`:

```
app.rs            the hub, small: App holds one slice per area, no widget, no toolkit
app/<slice>.rs    a slice owns its state and its handlers: project, canvas, selection, panels, dialogs, docks, settings
canvas/           camera, paint, pick, grips, tools/<family>.rs (one file per family of tools)
ui/shell/         window, dock (SplitView, TabStrip), status bar, ribbon and the Tools palette
ui/panels/        Properties, Project Browser, palettes        ui/dialogs/   one file per dialog
ui/forms/         the form widgets the core's schemas are drawn with      ui/tables/   schedules and lists
ui/view3d/        the 3D view         ui/icons/   the icons, painted from the core's description
```

A test keeps it: no file under `crates/ui-rune/src` passes 1,200 lines (`tests/layout.rs`), as the root `CLAUDE.md` is held to 3,000
words.

**What egui's modules become**, with their size (lines, the tests aside; the tests are 55,800 of the 172,700 and are written again
against Rune's `Runtime`, scenario by scenario, as each area arrives):

| egui | Lines | Rune |
|---|---|---|
| `lib.rs` (`BimApp`: ribbon, menus, tools, tabs, files) | 8,000 | split into `app/` slices and `ui/shell/` |
| `canvas.rs`, `retained.rs`, `motion.rs`, `guide_refs.rs`, `draw.rs`, grips, zoom, minimap | 11,600 | `canvas/`; `retained.rs` and `motion.rs` are egui painter work (kept triangles, a motion mesh) and are not ported: `memo` and shape layers do their job |
| `ribbon.rs`, `dock.rs`, `style.rs`, `titlebar.rs`, `icons.rs`, `popup.rs`, `window.rs`, `settings.rs`, `shortcuts.rs`, `profile.rs`, `start.rs`, `find.rs`, `context.rs` | 12,500 | `ui/shell/`, `style/` (the Rev and BIMCraft profiles as tokens), the shared tables below |
| `properties.rs`, `browser.rs`, `footer.rs`, `filter.rs` | 6,400 | `ui/panels/` over `Table`, `Tree` and the core's forms |
| the manage dialogs (Building Codes, Parameters, Coordinates, Graphics, Materials, Line Weights, Object Styles, Standards, Templates, Phasing, Links, Type Properties and the rest) | 18,200 | `ui/dialogs/` from form schemas the core builds |
| the 3D view (`orbit.rs`, `gpu.rs`, `triad.rs`, `fly.rs`, `spacemouse.rs`, `section_box.rs`, `camera.rs`) | 8,900 | `ui/view3d/`: first the core's software picture as `rune::Pixels` (no GPU needed, as today's fallback), then a mesh pass through Rune's `Compositor` |
| sections, sheets, underlays, view range, schedules on screen, title blocks | 4,200 | `canvas/` and `ui/tables/`; the two workers move to the core |
| export, print sets, the Publisher | 2,900 | `ui/dialogs/` over the core's export registry |
| the Family Editor and adaptive families | 23,600 | last: the biggest single area, drawn on the same canvas |
| the Assistant, Co-Work, the updater banner | 2,400 | `ui/panels/`; the three network crates stay as they are, and this crate depends on them (ruled 2026-11-30) |
| PyAddins, Plugins, the Markdown subset of a report, Run Script | 3,700 | `ui/dialogs/`; `markdown.rs` is pure and moves to the core |

**What stays shared in the core, because both UIs need it.** Each of these is extracted first, in a pull request of its own to main
that touches `crates/ui-egui` as little as it can (the egui side adopts it when it is ready, and a contributor's change to the old
copy keeps merging until then):

1. **The tool and command registry**: tabs, panels and buttons with their command ids, icon ids, Revit shortcuts and the BIMCraft and Rev
   profiles, as data. Both UIs draw the same table, and one test fails when a command has an entry in one UI and not the other, which
   is how the parity rule is kept by a machine and not by memory. It is the most valuable piece and the one the 4,187 lines of
   `shortcuts.rs` and the ribbon's code are part of.
2. **Form schemas** for the dialogs and Properties (a field is a name, a kind, a value in millimetres or a choice, a unit, a rule;
   `Units::length` and `Units::parse` apply in the core): the 18,000 lines of dialogs stop being written twice.
3. **The icons as shared SVGs.** The egui catalog embeds the 16 px and 32 px drawings from `crates/ui-egui/assets/icons`;
   the 32 px ones are drawn in named colours that stand for the accent and its greys ([the desktop](desktop.md)).
4. **Tool state machines** (what a click, a move or a key does in the Wall tool, the sketch, the Dimension tool, with their previews
   and the command they end in), now mixed into `canvas.rs` with egui events; the core already has the shapes (`draw.rs`, `snap.rs`,
   `alignment.rs`) and gets the machines.
5. **The context menu** (`Action`, `context_items`, `act`), **the workers** (`view_worker.rs`, `section_worker.rs`, `opening.rs`, the
   export threads), **settings and window geometry** as data, **the Properties rows and the Project Browser tree as data**, and the pure
   part of **`lang`** (`Lang`, `t`, `tf`, `tc`: today beside egui's CJK font code).

**The order.**

| Stage | What | Done when |
|---|---|---|
| 0 and 1 (this branch) | the spike, the measurements, the first window, the layout and its guard | the numbers are in this file and CI is green |
| 2 (first slice built, see "Where stage 2 stands") | the shell: `settings.json` and the window's geometry, the two profiles as tokens, open and save (`native-file-dialog`, a big file read on a worker with Cancel), docking and tabs, the Project Browser, editable Properties through `modify`, undo and redo, the shared tool registry drawn as the ribbon and the Tools palette | a person can open a project, look at any level, change a parameter and save it |
| 3 | the plan canvas: selection (box, Tab, filters), grips, snapping and its guides, temporary dimensions, the Draw and Modify tools by family, the context menu, sections and elevations, zoom regions | the tests of `tests/guides.rs` and the tool tests replayed on Rune |
| 4 | the dialogs and managers, most used first: Type Properties, Settings, Materials, Parameters, Visibility/Graphics, Phasing | each from a form schema |
| 5 | the 3D view, sheets and schedules on screen, export and print | the sample house exports and prints from Rune |
| 6 | the Family Editor, the MEP and structure tabs, Co-Work, the Assistant, PyAddins, Plugins, Building Codes | parity: the registry test passes with no entry missing |

**Stage 3 so far.** Slice 1, selection, is built (`select.rs`, `App::sweep`, `release`, `step`, `escape`, the box layer in
`ui/plan.rs`): a click replaces the selection, Ctrl adds and Shift takes away (read as `tx.mods()`); a drag with nothing in hand draws a
box, solid and blue left to right (what it holds), dashed and green right to left (what it touches), through the core's `Drawing::in_box`;
Tab and Shift+Tab step through `Drawing::pick_all` at the pointer and a click takes the one Tab reached; Escape puts the tool down, then
clears the selection. The middle button pans (`El::pointer_buttons`), as in egui, so the primary drag no longer does, except while a tool is
in hand (a placeholder until the tools take the button). Slice 2, the zoom commands, is written too: Zoom to Fit, Zoom In and Out about the middle, Zoom In Region (armed from the top bar, one box, drawn as a
window whichever way it goes, a click leaves it armed, Escape disarms it) and Previous Pan/Zoom (twenty steps of what the commands left, as in egui's
`zoom.rs`; the wheel and a pan are no steps). Their Revit shortcuts (ZF, ZR, ZO, ZP) wait for the shared registry. Slice 3, the live camera, is the
answer to the naive wheel and drag of "What costs what", and its measurement there is mixed: a wheel notch or a pan moves the last drawing through
`live_offset` and `live_scale` (`App::glide`; hover and picks map the pointer back into the drawing), and the core draws it exactly once the camera has been
still for 150 ms (`ui::poll`) or a click, a box or a command needs it. It is the default everywhere since 2026-12-08 (`CameraMode`;
`BIMCRAFT_RUNE_CAMERA=exact` keeps the old path), and the wheel eases the scale to its target over 0.12 s rather than jumping. Rune's `Live` is a lock-free 128-bit atomic and asserts that the CPU has them, so the
crate would stop at start on one that does not (x86_64 before 2007, riscv64); Rune's own platforms have them. Slice 4, snapping, is built
(`snapping.rs`, `paint/snap.rs`, `App::landing`, `picked`, `pick_point`): with a tool in hand the pointer lands as egui's does, through the core's
`snap::snap` (what the plan has there, an angle step from the last point picked, else the nearest 10 mm) and the temporary alignment guides
(`AlignmentGuideService`), and the plan shows the glyph of the snap, its name beside it, the guide it follows (a dashed run, and a blue square on the
reference it lines up with) and the points picked so far with the segment on to the pointer. A click with a tool in hand picks the landing point
(at most `MAX_POINTS`); Shift, read at each pointer move, keeps the step horizontal or vertical; Escape gives up the points, then the tool, then the
selection. The tools do not take the points yet, so they are only the chain the plan shows. The layer is there only while a tool is in hand, so the
plan's elements, which the measurements were made on, are as they were with none. **Not in the slice, from egui's canvas:** the lines of an underlay,
a camera's eye, a sketch's lines, the background grid, Tab's wall face, the marks a rest on a point leaves, the wall the chain began on and the grids
near the cursor as guide sources (the guides come from the points picked and, with `Snaps::guides_from_whole_model`, from the whole plan), the
glyph's refined look, the badge, and Manage > Snaps (the switches are `Snapper::snaps`, all on). A Shift pressed without the pointer moving is read
at the next move. Not measured: what a snap costs per pointer move on the tower, with or without a card (the core's `Scene::of` runs for each).
Not in the slices: the Filter dialog (stage 4), grips, temporary dimensions, the Draw and Modify tools, the context menu, sections. The tools and grips
lean on the tool state machines, which are still inside egui's `canvas.rs` (extraction 4 above), so they wait on that pull request.

**The first merge of parallel work (2026-11-25).** Four sessions worked from the same tip on branches of their own, one area each, and CI ran only
on finished pieces. The plan tools, the dialogs and the properties palette were merged first, and the views after them (see below). The first merge was three small conflicts: the module lists, the window's layers (the right-click menu is wrapped by `rune_kit::root` only while it
is open; a dialog's scrim and panel are absolute children of the root, so nothing wraps the plan), and the palette (the properties file replaced the
dialogs session's own Edit Type button, and `App::edit_type` now opens the dialogs' Type Properties). What each area leaves out is in its own
document: the tools lack Array, Scale, the Options Bar and the Fillet, Pick Lines, Pick Faces and Tangent End Arc shapes; the dialogs lack docking and
tabs (a `SplitView` would wrap the plan, which doubled Linux's wheel cost, so it needs a measurement first), the Materials and Parameters dialogs and
the window's maximized state; the palette lacks egui's extra panels (layer picture, stair and ramp flights, parameters, electrical, title block,
phasing, camera, underlay), and its buttons for View Range, View Template, Visibility/Graphics and Background Grids say the dialog is not in this
window yet (`App::seam`). A field commits on Enter only: the kit gives no focus loss. Assistant, Co-Work and the updater were not started at this stage: they
need `ureq`, and the root rule on the network said which crates may. The user ruled on 2026-11-30 that this crate may depend on the three, and the
manifest test lists it among the desktop's. Round 5 ported them (see "Round 5 merged" below).

**The views merged (2026-11-26).** `IPedrax-Test/Rune-GUI-views` joined after its own check was green. It had four conflicts, all of the kind both sides were right about: `lib.rs` starts from the settings and then from `BIMCRAFT_RUNE_VIEW`; the top bar keeps Find and Settings and adds the PDF and PNG buttons; `ui/mod.rs` lists every module and its poll keeps the window-size save and the views' answer; `app.rs` keeps the dialogs' and settings' modules with the views' and `refresh` makes the palette and the temporary dimensions, then follows the view. The right-click menu now wraps the canvas of the view shown, not the plan only; it opens from the plan and `open_view` closes it. A read of the combination found two seams, both fixed with a test or a line: with nothing selected the palette shows a floor plan's own properties only while a floor plan is on screen (`refresh_panel` reads the view, not the last level), and the schedule's table follows the theme. Not checked: a tool left in hand when a section, sheet, schedule or 3D view is opened stays highlighted in the palette; the snap is cleared by `leave`, and these canvases do not read it, but no test says so.

**Round 3 merged (2026-11-29).** Three branches, each green alone, joined on a throwaway branch (`IPedrax-Test/Rune-GUI-merge-r3`) before Rune-GUI took them: the dialogs (Coordinates, Classification, Title Blocks, the Publisher's sets, the Start dialog), the views (the clipboard, underlay, groups, the work plane, the two-letter shortcuts) and the properties (the tools' leftovers and five discipline dialogs). The seven and eleven conflicts were all lists both sides had added to (modules, the fields of `Dialogs`, the dialog layers, Find's hits, the module map), so each kept both; Escape now gives up a waiting paste first and then what is typed. A read of the combination, before any run, found what no branch had alone: views and properties each gave `App` a field called `typed` (the letters of a shortcut waiting, and the length and angle typed at a point), so the shortcut's is now `letters`, and the merge had dropped a `cfg(test)` from `reading_tests`. It also found that the typed shortcuts RF, QT, BL and CU opened the generic form where Find opens a dialog of its own; they open the dialogs now (`app/keys.rs`, with a test). The throwaway's Rune UI run (46281504806) was green on all three systems. Three small seams are left, none tested: a typed length keeps showing in the status bar after another view opens (`open_view` clears the points picked, not the length), opening or replacing a project leaves a waiting paste and a typed length, and Find lists two rows called Materials (the library manager, first, and the Quantities page). The paste's `choose` dialog does not close the others either, which only matters with none open.

**Round 4 merged (2026-11-30).** Three more branches, each green alone, joined on a throwaway branch (`IPedrax-Test/Rune-GUI-merge-r4`) before Rune-GUI took them: the dialogs (Snaps, Filter on the selection, Technical Standards, Manage Links, the first slice of Building Codes, the Start dialog's template list, Browse on a form's file field), the views (perspective, a camera view's own camera, the hover tint, the section box with its grips, handles on a wall or column, a schedule sorted by its headers, a view or a note dragged on a sheet, WF, HL, SD, EH and VH) and the properties (Ramp Type, Run Script, the Markdown report dialog, the PyAddins Player, Plugins, Reinforcement Detail). The dialogs were a fast-forward; the views conflicted only in the crate's `CLAUDE.md` map and the properties in the two discipline files (`Kind` has 17 variants now and `Host` has both sets of methods), and each kept both sides. A read of the combination found what no conflict marker showed: a test of the dialogs' Find rows called `ranked` with the two arguments it had before the properties added the plugins' list, and the `pub mod` list of `discipline.rs` was out of order for rustfmt. The throwaway's first run (46435284357) failed on those two; after the fix its Rune UI run (46437214298) was green on all three systems. Seams left, none tested: typing PY, DD, RS, BC or CK does not open the new dialogs (DD opens the generic form, PY says it is not in this window yet, and Find lists two rows called DD); `ui/schedule/tests.rs` is declared nowhere, so its tests have never run here; `discipline_tick` puts its dialog back over one that a tick opened; and with a dialog open the shortcuts and Escape cannot reach the plan or the 3D grips.

**Round 5 merged (2026-11-30).** Five branches, each green alone, joined on a throwaway branch (`IPedrax-Test/Rune-GUI-merge-r5`) before Rune-GUI took them: the dialogs (a typed PY, RS, BC, CK or DD opens its dialog and Find lists each once, Map System, Fill Pattern Lines, Reload From in Manage Links, Building Codes slices 2, 3, 5 and 6), the views (Temporary Hide and Isolate, Fly Mode, the camera view's camera written back, Move in a section, and the schedule tests that no `mod` had declared, which run now), the properties (the reading and paste seams, DD shows its result, the plugins' ribbon tabs and panels, the PyAddins pages and per-script buttons, the Pipe Fitting, Equipment, Wire, Lightning Protection and Data tools, the Reinforcement and Circuits tabs, the audit of the discipline tabs), the network rule (`IPedrax-Test/Rune-GUI-network`: the manifest test lists this crate among the desktop's and the manifest carries the updater, the assistant and Co-Work) and, on it, the updater's banner and the Assistant's panel, and Co-Work. The dialogs were a fast-forward and the views merged clean; Co-Work conflicted with the views in twelve files, the properties with both in four and the Assistant in six, all of them lists whose two sides were kept, apart from the places where the two features meet: the 3D view and the section ask with Co-Work's tint and the views' hidden-for-now copy of the model together, `Orbit::follow_camera` is `fly_to`, and `ui::poll` runs the fly, Co-Work and camera blocks in turn. Reading the combination found what no marker showed: the Assistant and Co-Work each declared a `talked` in `ui::poll` (Rust accepts a second `let`, so the first would have been lost; the Assistant's is `chatted`), and `forget_old_project` had to take in what each branch had put beside it: the views' hidden-for-now state, the Assistant's chat and Co-Work's session, with a Co-Work join calling it too (the review found the join keeping all three). Seams left, none tested: the Assistant's tools and a script's requests run on the local session and not through Co-Work's funnel, so a guest's are refused (the funnel's test cannot see them); a camera view's write-back is a history step, which Co-Work's join guard counts as a change; `open_path` settles once with the old hidden-for-now state before it forgets it; Restart and install does not ask to save first; files cannot be dropped on the Assistant's panel; the shared AI chat of Co-Work is not joined yet (both halves are in this tree now); and, as before, with a dialog open the shortcuts and Escape cannot reach the plan or the 3D grips.

**Round 6 merged (2026-12-01).** Three branches, each green alone on three systems and each a fast-forward of Rune-GUI 3c4c8b7be, joined on a throwaway branch (`IPedrax-Test/Rune-GUI-merge-r6`) before Rune-GUI took them: the dialogs (drawn cells: the Coordinates dial and world map and the Fill Patterns preview; grid snapping in Manage Snaps; Building Codes' rule forms; Restart and install asking to save first; files dropped on the Assistant's panel), the properties (the palette's rows from the project's data, the curtain module drawn, previews of runs and components, Reinforce keeping what was typed for the next host of its kind, a dialog that does not outlive its project) and the views (the shared AI chat joined to Co-Work; the ways around the funnel, a script's requests and the Assistant's tools, relayed by the host's pump as egui does; the camera kept as a step named Camera that the join guard does not count; `open_path` through `exec`; shortcuts and Escape left to a dialog that is open, as egui does). The views and the dialogs joined clean and the properties met the dialogs in three files, all kept on both sides: `paint.rs` takes the documented `pub rgb8`, `ui/discipline.rs` both import lists, `dialog_tests.rs` both new tests. Scans of the combination (a method, field, variant, `mod` or `let` in `ui::poll` defined twice; a signature one branch changed that another calls) found nothing. Left, each in its area's doc: the level and window grips and Linked 3D View of the views; the properties' layers picture, floor slope presets, opening picker and sketch rows; the Coordinates map and Restart and install, which only state-level tests have exercised, never a real window. The Compositor pass and docking still wait for a measurement run.

## The ruling of 2026-12-04: Rune is the default and only UI

The plan above set three gates before Rune could become the default: a run on a machine with no graphics card that shows it cheaper than
egui on a big project, a run on dansity's own Windows VM, and a person using it for a day of real work. On 2026-12-04 the user was asked
how far to take the launch (Rune on main as an option, as the default, or the last round on its branch only) and ruled to finish
what was left for Rune and make it the default and the only desktop UI on main that day, for Rune's launch. That is the go-on ruling of
the gates, made by the maintainer.

**Measured before the ruling.** The no-card run, on GitHub's Linux and Windows runners (WARP), against egui with PR 628's join, on the
sample house, the three-storey tower and the hundred-storey tower (1.2 million elements); a chrome as dense as egui's (ribbon, palette,
browser, hundred-storey tower); and the upstream issue ([anomalyco/rune#2068](https://github.com/anomalyco/rune/issues/2068), filed
2026-11-24, closed 2026-11-25 by `App::cpu_first` and the software-adapter rules, which the pin of 2026-12-01 holds). On those runners
the default path costs what the CPU painter costs ("The default path after the bump").

**Skipped by the ruling, and not done.** No run on dansity's Windows VM: the Windows gate was met on a GitHub runner, which is the same
class of machine and not that VM. Nobody has used this build for a day of real work. Say so in any release note that claims more.

**What the ruling changed in the tree.** `crates/ui-egui` and `apps/bimcraft` are deleted. The Rune binary is `bimcraft`
(`[[bin]] name = "bimcraft"`), and the release builds it from `crates/ui-rune` in every package ([packaging](packaging.md)). What the
egui `main` did that Rune's did not was added first, in pieces: the front door (`cli.rs`, `identity.rs`, `main.rs`: `--version`
exactly `bimcraft <version>`, `--help`, `--finish-update`, the icon, the app id, the memory meter), the guard of the user's work (close,
macOS Quit, Open With and drops ask first; autosave, recovery copies, the swap banner), the agents' door (`--control`, Settings >
Agents, `bimcraft-cli mcp --connect`), Revit and DWG in the window (`bimcraft-rvt`, `bimcraft-dwg`), and the packages.

**What egui had and Rune does not.** Each area's "Not done" paragraph in [the plan tools](rune-ui-tools.md), [the dialogs](rune-ui-dialogs.md),
[the properties](rune-ui-properties.md) and [the views](rune-ui-views.md) is the list of what it left out, and the ruling accepted
them. Beyond those, on purpose or not yet built:

- **Startup**: no startup log (`bimcraft.log`) and no graphics ladder with a crash mark. Rune retries a failed card and then draws on its
  CPU painter, and a driver that kills the process leaves nothing for the next start to learn from.
- **Flags**: `--tower` and `--bench` are known and refused in words (`bimcraft-cli run --cmd 'tower {"annotation":true}' --save
  tower.bimc` makes the project; Rune's `--script` replaces the frame timer). An unknown option is an error with exit code 2 (egui's was 1).
- **Settings and input**: no way to rebind a shortcut and no shortcut profiles (the Keyboard Shortcuts list is read-only; [shortcuts](shortcuts.md)
  describes egui's editor), no 3D mouse, no Settings > Files autosave row (`autosave_minutes` in `settings.json` is read), and no Co-Work host
  question at close when guests are in.
- **Files**: a Revit family or template (`.rfa`, `.rte`, `.rft`) is refused in words, as egui did (it read `.rvt` only). Open With on
  macOS and the Dock, Linux's `%U` and a drag from a file manager are written against Rune's `on_open_files` and never run on a real window.
- **Classification**: Ask the Agent, the AI step of the Classification Manager, is not built; Copy Brief and Paste Answer, and the CLI and
  MCP route, still work ([classification](classification.md#the-ai-step)).
- **The 3D view** has no graphics-card path (the `Compositor` pass waits for a measurement run), and docking and tabs are not built.

**What no run has proved.** A GUI start from any package (no job opens one), Flatpak's GUI and portals, an Intel macOS slice, Linux on
`ubuntu-22.04` and on arm64, `+crt-static` on Windows, and the update from an installed 0.12.0 to this build on each system. The gate
every installed copy applies is `bimcraft --version`, asserted by the release jobs. **riscv64 is not packaged**: Rune asserts lock-free
128-bit atomics when `Live::new` runs in `App::new`, so a board without them stops at start (inferred, never run); the APT index keeps
riscv64 only for the old versions it still lists. macOS stays at 11 (Rune's own bundles ask for 13, but its library falls back to wgpu
below that; read in its changelog, never run).

**What stays open.**

1. **A pre-release dependency with no API promise.** Rune is `0.0.1`, pinned by hash to a revision of `dev`; it changes daily, takes no pull
   requests and one company writes it. A bump is one revision in every `rev` of `Cargo.toml` and a rebuilt lock, plus whatever its API
   changed; the crate keeps Rune out of `app.rs`, `camera.rs`, `paint.rs`, `props.rs`, `status.rs` and `lang.rs` (the logic, tested without a
   window) so a bump touches `ui/` only. With egui deleted there is no second front end in the tree to fall back on: the old one is in git
   history, and Iced, the fallback this plan named, was never measured.
2. **One workspace or two**: two, as chosen above. The join with the root is possible now and optional.
3. **The version** in `crates/ui-rune/Cargo.toml` and its `Cargo.lock` is a literal that follows the root's `[workspace.package]` version:
   a root bump alone fails `tests/entry.rs`, and the release's `--locked` builds.

## Taken back on 2026-12-07

egui is the app again, and this crate is built beside it, not shipped. A build of main, from the ruling above, had lost the view tabs,
the print dialog and the publisher, most of Find's views, making a pattern from drawn lines, the start page, the View Templates editor,
outline sketching for floors, ceilings, roofs and shafts, shortcut rebinding and the speed work written for egui's canvas. Rune takes
egui's place when it has all of that and a run on a real machine says so.
