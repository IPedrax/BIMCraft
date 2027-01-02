# Materials

Manage > Materials (`crates/ui-egui/src/materials.rs`) is the project's library in three columns. The left lists the materials,
with New (Custom or Standard Color), Duplicate, Delete, a search and a star on each. The middle is how the picked one looks: its surface and its cut
each switch between Pattern and Image. The
right is its cube and its parameters. Every change is a `material` command.

The window edits a draft: a `Session` of its own over the project's model (`Draft`), which it shows. **OK** runs the draft's commands on
the project as one undo step and then writes the stars to the favorites; **Cancel**, Escape and the corner's close button drop both.
OK takes in a value still being typed, and stays open when something is refused. When the project changes meanwhile (Co-Work), the
draft is made again over it. The Asset Manager works on the project itself, so its button waits until nothing is pending.

## Patterns

A material's surface and its cut each show a **foreground** over a **background** (`Material::surface`, `cut`, `surface_pattern`,
`cut_pattern`, `surface_color`, `cut_color`, `surface_background`, `cut_background`). A background is a `PatternLayer`: a pattern drawn
in code, or one of the project's fill patterns (`fill`), in its own colour. No colour means the drawing's ink, so a material
without the new fields draws as it always did. `render::material_surface` and `render::cut_layer` draw them, background first.
`Material::fills` and `fills_mut` are every fill pattern a material names: use them wherever a fill pattern's name is checked or renamed.
The drop-downs show each pattern through `render::pattern_swatch`.

A surface's pattern of lines, ready-made (`surface`: brick, crosshatch) or one of the project's fill patterns, shows on walls, roofs,
floors and ceilings in plans and in [elevations and sections](views-and-graphics.md#surface-patterns-in-elevations) alike. One that
isn't lines (solid, concrete, insulation) and an image fill show in plans only: the window's list says so on its row, and a warning
stands under the one chosen.

## Priority

`Material::priority` (0 to 999) says which of two overlapping elements keeps the volume, in a project that turns
[material priorities](material-priorities.md) on. The window's Intersections group sets it, the box after
Favorites… in the footer is the project's switch, and **Priority** over the list sorts the materials by it, the strongest first, with each one's number.

## What the selection is made of

Select elements, then open Manage > Materials: the materials they are made of have a dot and a tint in the list, the first of
them is picked and scrolled to, and pointing at one says how many of the selected elements hold it and which layers of which types it is.
The line over the list, `Of the selection: 4`, lists those alone when clicked. With nothing selected the window is as it was.

`crates/core/src/material_use.rs` works it out, and `materials_used {ids}` tells it to scripts and agents. It reads the one list of
names (`names.rs`) for what an element names and what its type names in turn: layers, sweeps, panels and mullions, paint. A
component, a door or a window is asked for the solids its own type builds instead, since its family also names what other types are
made of. A group is made of what its members are.

## Image fills

In place of both patterns, a surface or a cut may show a picture (`Material::surface_image`, `cut_image`; the `material` command's
`surface_image` and `cut_image`). An image fill is a `Texture` of kind `image`, a tile of it `size` mm across and up, turned and
moved as a texture is, and the project holds its picture in `Model::images` as a texture's. Its file is held to
`texture::FILL_MAX_BYTES` (8 MB) and kept at `FILL_MAX_SIDE` (512 px a side), smaller than a texture's, because a plan draws it
pixel by pixel: `render::image_fill` lays a `Prim::Image` over the ring's box on the view, clear outside the ring. A drawing's image
fills cover at most `render::MAX_IMAGE_FILL` pixels between them; past that, the rest fill in their picture's average colour, with a
note. Patterns show only at Fine detail and a cut image fill only where a layer is wide enough to hold a pattern; a section box's cap
fills in the picture's average colour. `Material::pictures` and `pictures_mut` are every picture a material names (its texture and
its image fills): use them wherever a picture is kept, copied or renamed.

The starter library's Gravel, Wood, Paving and Water have an image fill on their surfaces and the same picture as their
texture. Grass has its picture as its texture in 3D, and in plan its surface pattern is the Grass fill pattern
(`fills::GRASS`: tufts of two or three short strokes at 60°, `///`, in two sets on spacings that never line up, so they
read as scattered) in dark green (`GRASS_PEN`), as a site plan draws a lawn. Their pictures are in `crates/core/assets/materials`, 128 px JPEGs (18 KB in all) that `Picture::bundled` keeps as they are, so a new
project stays small. Water is 50% transparent (`WATER_TRANSPARENCY`). The sources and licences are in that folder's README and in NOTICE. Paving is CC BY 3.0 and must stay credited.

## How a picture lies on a surface

Nobody says how a texture is mapped: the 3D view tells it from the surface. A flat face takes its picture across its own plane
(`view3d::basis`). A curved one is looked at whole (`view3d/lay.rs`), and its picture rolled round it at its real size, one lay
(`Lay`) for all its facets:

| The surface | What tells it | Across | Up |
| --- | --- | --- | --- |
| Cylinder (a curved wall's side, a round column, a vault) | its normals are square to one axis, its corners on a circle | round it by its radius; along it where it lies | along its axis; round it where it lies |
| Cone (a curved wall that leans) | its normals make one angle with an axis | round it by its middle radius | up its slope |
| Sphere (a dome) | its corners are one distance from a point | round it by its radius | from its equator |
| Extrusion of another smooth outline (a box with rounded corners) | its normals are square to one axis | along the outline | along its axis |
| Anything else (a ring, a sweep round a bend) | none of these | as a flat face turned to the side each facet faces the most | the same |

- **Where it starts.** Up is counted from the project's zero, so a curved wall's courses are level with the straight wall's beside it.
  Round a curved wall the picture starts at the wall's middle, where its surface pattern in an elevation does (`fills/round.rs`).
  Round anything else it starts at the middle of what there is of it; all the way round, at its front, its seam behind. The size is
  never stretched to close on a seam. A placed component's curved surfaces are laid in its own axes, so its picture turns with it.
  An extrusion's widest flat lies as a flat face, and the rest goes on from there.
- **On a cone** only the middle height is true to size across: a brick is as much wider at the foot as the wall is. On a sphere
  bricks close up toward the pole.
- **What it costs.** It is worked out once, where an element's triangles are made, for its triangles that are textured *and* curved.
  A round side drawn as flat facets (a round column, a slab edge along an arc) counts, told by facets that turn a little from the
  next. An element with none is told by one look at them and holds nothing (`Span::laid`); an edit works out those it makes again, and
  keeps the others'. A card gets the lays once with the mesh (`gpu::Lay`, a vertex naming its own with `LAID`), never as the camera
  turns, and copies of a round component share their shape's.
- Known limits: a toposolid's top keeps the plan's axes; a stretched copy (a run's tube) with a texture is drawn of its own triangles.

### Align Material

One face can be told otherwise: where its picture and its surface pattern start, how far they are turned and how many times as big
they are. The two share it, so bricks lined up in an elevation are lined up in the 3D view. `align_material` `{id, at, normal?,
origin?, angle?, scale?}` tells a face, `reset: true` puts it back. In the window it is **Align Material** in the right click menu of
what is selected (`ui-egui/src/align_material.rs`), in plans, ceiling plans, sections, elevations and the 3D view: the face under the
cursor lights and a click takes it; then its point is dragged to where the material starts (a corner of the face draws it in, Alt
lets it by), and the end of the line from it turns the material (Shift by 15°) and, dragged longer or shorter, scales it. The Options
Bar takes both as numbers, and Reset. Finish (Enter) keeps it all as one undo step, Cancel (Esc) puts the face back.

To run a straight wall's bricks on round a curved one, start both faces at the corner they share.

- **Where it is kept** (`view3d/face_align.rs`): where a face's surface pattern always kept it, plus a scale: a wall's sides and a
  pitched roof's slopes in `surface_patterns` (`scale`), the top of a floor, a ceiling and a toposolid in `pattern_origin`,
  `pattern_angle` and `pattern_scale`. So Align, Rotate, Move and the padlock of patterns work on it too, and what they do shows in
  the 3D view. Any other face (a wall's end, a column's side, a slab's edge, a face of a component) is an entry of the element's
  `params` under `Material Alignment`: a point of the face, its normal, the start, the angle and the scale, in the element's own axes,
  so it moves, turns and copies with the element. The entry finds its face again by that point and normal: the nearest face that looks
  the same way. An element keeps 256 of them at most.
- **What it costs.** A face told nothing is laid as above, and nobody asks it anything: an element is looked at once (`told`) when its
  triangles are made, and only the faces it names are laid otherwise (`compose`), in the same `Span::laid`. An edit makes that one
  element again.
- **A picture at another size** looks up in the level of its pixels that suits the size it is drawn at (`Lay::scale`), in both painters.

Tests: `view3d/face_align_tests.rs`, `ui-egui/src/tests/align_material.rs`; for the lays, `view3d/lay_tests.rs`; `the_card_rolls_a_picture_round_a_curved_surface_as_the_processor_does`.

## Physical properties

Materials carry optional physical properties: `density` (kg/m³, `0..=30000`), `mass_per_m2` (kg/m², `0..=1000`, for sheet materials),
and `grade` (structural grade or strength class such as `C30/37`, `S355`, or `C24`). They are edited through the `material` command and
the Physical section of the Materials window, validated in `materials::check`, exposed on element schedules (`Weight`, `Material Density`,
`Material Grade`) and material takeoffs, and round-tripped in IFC4/IFC4X3 via `IFCMATERIALPROPERTIES` (`Pset_MaterialCommon.MassDensity`
and `BIMCraft_Material.Grade` / `MassPerArea`).

## Parameters

`material` is a category of project parameters (`PARAMETER_CATEGORIES`), with no types (`TYPELESS`). Every material also has the
parameters of `materials::BUILT_IN`: Mark, Description, Class, Keywords, Comments, Manufacturer, Model, Cost and URL. A project parameter
for materials can't take one of those names. Values live in `Material::parameters`, set through the `material` command's
`parameters`. `materials::check` holds them to what each parameter holds. `materials::tidy` leaves out what a file, a favorite or
an inserted material holds of a parameter this project hasn't.

## The cube

`materials::cube` draws the preview: the colour, texture and transparency the 3D view shows, as RGBA, by following each pixel's line
of sight through the cube. It takes any turn and tilt, and is held to `MAX_CUBE` pixels.

## Standard colours

`standard_colors.rs` holds the collections and the `standard_color` command. A colour makes a basic material: its colour, solid on
surfaces and where cut, named `RAL 3020 Traffic red`.

Only openly licensed data ships:

- **RAL Classic** (`ral.rs`): numbers, English names and CIELAB values from the BSD-3-Clause
  [Color](https://github.com/lehins/Color) library, licence in `NOTICE`, converted to sRGB here.
- **CSS named colours**: the W3C's CSS Color specification.

Every other standard is the user's to bring. `import` reads a CSV (`code, name, #rrggbb` or `code, name, r, g, b`) into
`standard_colors.json` beside their favorites, never into a project and never into a package, because those tables have owners:
W3Schools' terms forbid copying its colour tables, and NCS needs a commercial licence from NCS Colour AB. Don't add a collection
without a licence that allows it, and show each collection's source in the picker.
