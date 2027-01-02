# Planting

Plants on the site: a library of plants shipped with BIMCraft, the project's own plant databases, and the Planting
category, whose types take their parameters from a plant. Placing plants by a generic family that grows with age,
planting areas and the plant schedule are the next step ([roadmap](../../ROADMAP.md#site-tab-next-steps)).

## The plant library

`crates/core/data/plants/library.json.gz` is a library of the plants people grow, each with what a designer asks of
one: botanical name and synonyms, family, common names by language, habit, leaf, mature height, a tree's mature spread
and years to maturity where trees measured tell them, growth rate, water need,
the coldest it bears and its hardiness zone, the light and soil it takes, soil pH, foliage and flower colour, the months
it blooms, uses, and where it is native (`plants.rs`: `Library`, `Entry`).

- It is **data, made by a tool**: `tools/plants/collect.py` builds it from open sources only (USDA PLANTS, Kew's World
  Checklist of Vascular Plants, GBIF's Backbone Taxonomy, Wikidata, and for heights, spreads and ages AusTraits,
  UkrTrait, BROT, PalmTraits, Tallo, the Urban Tree Database, Berlin's tree register and one more), and
  `data/plants/SOURCES.md` says what each one's licence says and what was taken. The app never reaches those sources; the collector's
  [README](../../tools/plants/README.md) says how to run it again.
- **Every value names its source** in the entry's `sources`, by the field's name. A value no source gives is none:
  nothing is guessed. `plants::check` holds a library to that, and `plants::check_entry` any plant to ranges in order
  and in bounds and to the library's own words (`HABITS`, `LEAVES`, `RATES`, `WATER`, `LIGHT`, `REGIONS`).
- It is **read when first asked for** (`plants::library`, a `OnceLock`), never when a project opens: the
  `plants_on_demand` test makes, saves and opens a project and finds it still packed.
- A **hardiness zone** is worked out from the coldest a plant bears by the zones' definition, which is in the data
  (`hardiness_zones`), not in Rust.

What it holds today is in `tools/plants/REPORT.md`: 4,739 plants. 1,945 came with USDA's list; the
other 2,794 are plants gardens hold (by GBIF's living specimens) that another open source gives a height of. Each region
has 200 or more native to it: Temperate Asia 2,016, Northern America 1,871, Europe 1,766, Africa 1,139, Tropical Asia 855,
Australasia 765, Southern America 555, Pacific 200. What to know of it:

- **Only USDA's plants** have a growth rate, water need, light, soil, pH, colours and hardiness; the others have a height,
  a habit, where they are native and, many of them, months of bloom.
- **Mature spread** is there for 218 trees, shrubs and palms, and **years to maturity** for 27 trees, both worked out of trees
  measured one by one (the rules are in `SOURCES.md`). No open source read gives a spread for other plants.
- **Heights** are what floras say where the plant grows wild, so a garden's may differ; where a source gives one number,
  both ends of the range are it.
- **A value is of the plant's own species.** USDA's older name of nine entries is another species by Kew's checklist (the
  caper had the height of Hawaii's), so nothing of USDA's is in those; the report lists them. Six of them have **no mature
  height**, as no other source gives one: `mature_height` may be none, a search by height passes such a plant by, and it is
  drawn at its type's own Mature Height, or the family's Height where the type has none.
- **A crown's shape** is known of USDA's trees only. The other 440 have a default BIMCraft chose, and their `sources` say
  `default`: conical for a conifer, round for another, and by a short table in the collector for the stone pine, the
  Italian cypress and the cedar of Lebanon.
- Water in mm a week and toxicity to pets come from no source read and are none for every plant.

## A plant's GUID

A plant is known by a GUID **made of its accepted botanical name** (`plants::guid_of`: the name in lower case, hashed
into `Guid::seeded`), so the same plant has the same GUID in every release of the library and in every project. A test
pins one. When a release renames a species its GUID stays the old name's and the old name goes to `synonyms`.

## Two layers

As building codes have the shipped codes and the project's own, plants have:

- **the shipped library**, read-only;
- **the project's databases** (`Model::plant_databases`, `plants/database.rs`): plants a user brought in from a file,
  made, or copied from the library to change. Each plant holds its GUID, and has an id of the library's kind
  (`Kind::Plant`, named `database: botanical name`, counting down from 999999; a database is a `Kind::PlantDatabase`).
  A plant is in one database of a project, and a database's name is unique.

**A plant is found by its GUID in the project's databases first, then in the shipped library** (`Model::plant`), so the
project's word on a plant wins. When a type is linked to a plant of the library, that plant is copied into a database
named `Used from library` as it is then, so a file opened by another build, or with a later library, reads the same
values; the project holds only the plants it uses. Deleting that copy is allowed: the link falls back to the library's.

`plant_database {}` lists them; `plant_database {name, create | rename | remove | add | set | delete |
copy_from_library}` changes one. A plant that types link is not deleted (`Plant X is linked by types A, B: relink them
first`) unless the library holds it too. `set` changes a project plant, and every type linked to it follows.

`plant_search {query?, habit?, leaf?, water_need?, light?, uses?, region?, min_temp_c?, height?, source?, language?,
limit?, offset?}` searches both layers. The text's words are each looked for in every name of a plant (botanical,
synonyms, common names in every language) with case and Latin accents folded (`plants::fold`: `erable a sucre` finds
Érable à sucre). Names that start with the text come first.

## Files

`plant_database_import {path, name?, format?}` and `plant_database_export {path, name? | guids?, format?}` read and
write three formats (`plants/exchange.rs`). XML's attributes are CSV's columns: a plant is a flat record either way.
A list is its items joined by `;`, and lengths are millimetres.

XML, as building codes have it:

```xml
<plant-database name="Garden">
  <plant botanical="Rosa hortensis" habit="shrub" height_min="1000" height_max="1800" leaf="deciduous"
         light="full_sun;part_shade" bloom="6;7">
    <common lang="en">garden rose</common>
    <synonym>Rosa domestica</synonym>
    <source field="mature_height">our nursery</source>
  </plant>
</plant-database>
```

CSV, for spreadsheets: a header row, then a plant a row; `common_<language>` columns hold the names.

```csv
botanical,habit,height_min,height_max,light,common_en,common_de
Salvia prima,perennial,400,600,full_sun,"sage, first",Salbei
```

JSON, the library's own form: `{"name": "Herbs", "entries": [{"botanical": "Thymus noster", "habit": "groundcover",
"mature_height": [50, 100]}]}`, or a bare list of entries.

The columns are `guid`, `botanical`, `synonyms`, `family`, `habit`, `leaf`, `height_min`, `height_max`, `spread_min`,
`spread_max`, `years_to_mature`, `growth_rate`, `water_need`, `water_mm_week`, `min_temp_c`, `hardiness_zone`, `light`,
`soil`, `ph_min`, `ph_max`, `foliage_color`, `flower_color`, `bloom`, `uses`, `native`, `native_regions`, `invasive`,
`toxic_pets`, `popularity`.

- A plant named as one of the library is (by its accepted name or a synonym) **takes that plant's GUID**, so links to
  either are the same plant; the reply lists them (`matched_library`).
- The reply says what was read, each **refused row with its line** (no plant, in another database of the project,
  twice in the file), and what the file held that this version doesn't know (`left_out`: a column, an attribute, a key).
- Exporting `library` writes the whole shipped library, with its version and its sources' licences at the head of the
  file.

## The Planting category

`Category::Planting` is a family category (`planting` in Visibility/Graphics and Object Styles, with the subcategories
Canopy, Trunk and Plant Labels), and `Category::Site` is what stands on a site and is no building (a bench, a bollard):
it is drawn in Revit's Site category, with the base points.

**Every type of every planting family has the plant parameters** (`plants/params.rs`, `PARAMS`), whatever the family:

| Group | Parameters |
|---|---|
| Plant | Plant (the link), Botanical Name, Common Name (in the project's language, else English), Family, Habit, Leaf Retention |
| Dimensions | Mature Height, Mature Spread, Years to Maturity |
| Growth | Growth Rate, Water Need, Water per Week, Hardiness Zones, Minimum Temperature, Light, Soil, Soil pH |
| Appearance | Foliage Colour, Flower Colour, Bloom Months |
| Use | Uses, Native Regions, Toxic to Pets, Invasive In |
| Identity Data | Database Source |

- `type {category: "planting", family, name, plant}` **links** a type to a plant, by GUID or by botanical name (an
  accepted name, else a synonym, in the project's databases and then the library; a name two plants go by is refused).
  The type is made if the family has none of that name. `Family::plants` holds the link.
- **Linked**, the parameters its entry gives (`params::given`) are the plant's, read from it each time
  (`params::parameters`) and stored nowhere else, so they follow it when it changes; typing over them is refused, as
  they change in the Plant Database. What the entry leaves empty (a flower colour, bloom months, a toxicity it calls
  `unknown`) is typed for the type, as for one with no plant, and its rows are not marked `linked`; where the entry
  gives it later, the entry's shows. Sizes read what is typed there too (`generic::mature`).
- **Not linked**, they are empty and typed (`type {…, values: {botanical, habit, mature_height, …}}`), so a plant in no
  database still has its parameters. Linking replaces what was typed that the plant gives, and the reply lists it
  (`replaced`); what it leaves empty stays typed. `params::typed_value` reads a row's text as its value: a range as
  `8000, 12000` (or `8000-12000`, `6–7`, one number for both ends), a number, a list parted by commas.
- A component of a planting family tells them as `plant` in its JSON, and IFC writes them in the property set
  `BIMCraft_Planting`.

**IFC.** A planting component is an `IfcGeographicElement` of predefined type `USERDEFINED` and object type `Planting`
(IFC4 has no planting among a geographic element's types; IFC 4.3 adds `VEGETATION`, which is not used yet so one file
reads in both). A Site component is an `IfcFurniture` of no predefined type.

**Checked** (`database::check`, from `Model::check`): databases' names unique; each plant sound, with a GUID, in one
database; a planting type's link one a database or the library holds (`Type X links plant G, which no database holds:
relink it or import its database`); only planting families' types have plants.

## The plant family

A new project has one planting family, **Plant** (`plants/generic.rs`), with two types: **Generic Tree** (a round tree,
10 m by 8 m) and **Generic Shrub** (1.8 m). Every plant is a type of it. A type says how its plants look:

- **3D Model** (the parameter `Model`): one of fourteen shapes, each a canopy turned about a trunk where it has one:
  Round, Oval, Conical, Columnar, Weeping and Spreading Tree, Palm, Shrub, Climber, Perennial, Grass, Groundcover,
  Succulent, Vegetable. The family holds all fourteen; each form shows only when its type picks it (`Model Index`,
  given to the family from `Model` and typed by nobody). A section or an elevation shows the shape's silhouette, and
  plans leave the forms out and draw the symbol.
- **Plan Symbol**: one of fifteen, below.
- **Plan Line Style**: the line style the symbol's lines are drawn in; empty, Planting's own lines. A style the project
  no longer has draws as Planting's, and the drawing says so.
- `Foliage` and `Bark`, its materials; `Height` and `Spread`, its size where its plant gives none.

A new type is a duplicate in Type Properties, its model and symbol then picked from the lists, or one `plant` makes:

- **`plant {plant | habit, family?}`** makes a plant's type ready to place: in the plant family (loaded into a project
  that has none), named as the plant is, linked to it, with the 3D model and plan symbol of its habit
  (`generic::model_of`: a dwarf shrub is a shrub, bulbs, annuals, herbs, ferns and water plants are perennials) and
  a foliage material of its own in the entry's colour (a green by leaf retention where it gives none). Asked again it
  gives the same type. `habit` alone gives the type of no plant drawn with that model (Generic Tree for a round tree),
  made where there is none.
- **Linking a type of the plant family to a plant** (`type {category: planting, plant}`) gives it at once the 3D model
  and plan symbol of the plant's habit, and the reply says them in `shaped`. Linked again to the plant it has, nothing
  changes. Where its model or symbol was changed since, the reply's `suggested_model` names the plant's, and nothing
  is changed silently.
- **A family of the user's own** links a plant the same way. One whose size is two length parameters named `Height`
  and `Spread`, with no formula, grows as the plant family does (`generic::grows`); one that also has `Model` and
  `Plan Symbol` is drawn as it is (`generic::draws`).

### Growth

A placed plant is drawn at a size worked out each time and stored nowhere (`generic::shown`, `plants/growth.rs`):

- **Mature** is the middle of its plant's height range (the linked entry's, or the values typed for a type of no
  database), and with no plant the type's own `Height` and `Spread`. A spread its plant doesn't give (the shipped
  library gives it for some trees only) keeps the proportion the family's own type has.
- **`Age`** (years, an instance parameter; `component {…, age}`) puts it on the curve
  `size(age) = mature · s(age / years to maturity)`. `s` is a logistic curve from a sapling's 8 % at planting to 1 at
  maturity; its steepness is 4, 6 or 9 for a slow, a moderate or a fast grower. These four numbers are the drawing's
  choices, held in `growth.rs`, and no standard's.
- **Years to maturity** are the entry's where it gives them. The shipped library gives them for a few trees; for the
  rest they are estimated:
  mature height over the yearly growth of the plant's growth-rate class (`data/plants/growth.json`, with its source:
  the Arbor Day Foundation's classes). An element says so: `years_estimated`.
- **`Planted Height`** (mm; `component {…, planted_height}`) wins over an age: that height, the spread in proportion.
- **0 is not said** for both. With neither, the plant is mature.
- **Shapes are shared.** The size given to the family's formulas is rounded to a step (25 mm under a metre, 100 mm
  under five, 250 mm over: `generic::bucket`), and a shape's key is that size, not the age, so a thousand trees of a
  few ages are a few shapes (`Model::shape_key`, `Model::component_values`). An element tells the exact size
  (`shown_height`, `shown_spread`, `sized_by`).

### Plan symbols

A plant's symbol is drawn in code (`plants/symbol.rs`, `Model::plant_marks`), after the plan blocks landscape drawings
use (every one starts from a circle; deciduous, conifer, palm, broadleaf evergreen, shrub and groundcover kinds), and
sized to the plant's shown spread. Its fifteen kinds:

| Symbol | What it draws |
|---|---|
| Circle | a circle and a centre cross |
| Cloud | a scalloped canopy and the trunk |
| Branches | the scalloped canopy with branches forking out to it |
| Conifer | a many-pointed star, a rib to each point |
| Palm | fronds, each a leaf on its rib |
| Jagged | a leafy edge of short teeth |
| Rings | three rounds within each other |
| Spokes | a polygon with a spoke to each corner |
| Stipple | a round filled with dots |
| Leaves | a ring of pointed leaves round the middle |
| Shrub Mass | small bulges, and a second edge within |
| Tuft | blades out from the middle |
| Rosette | two rings of petals |
| Hatched | a round hatched across |
| Starburst | leaf strokes round an open edge |

What varies from plant to plant (a bulge, a branch's turn) is made from the plant's GUID, so a plant keeps its symbol
when moved, saved and opened, and no two are the same. The canopy is of the Canopy subcategory and the trunk and
branches of Trunk, so Visibility/Graphics hides or restyles each.

## Planting areas

`planting_area {boundary, mix | plant, density | spacing, seed?, host?, level?, offset?, name?}` plants a boundary
with a mix of planting types (`site/planting.rs`, `Element::PlantingArea`, category `planting`).

- **Its plants are not elements.** Where each stands is worked out from the area's boundary, density, seed and mix
  (`planting::places`): as many as its area times its density, placed at random with no two nearer than 0.7 of the
  mean spacing and none nearer the edge than half that (where the area has no room left for one, the roomiest
  place there is), each of a plant of the mix. The same project always gives the same places.
- **The mix** is `[{family, type?, share?, age?, planted_height?}]`, shares in percent, 100 together to within 0.01; shares left out split
  what the others leave. Each plant gets its share of the count to within one plant (largest remainders).
- **How old they stand.** `age` (years) or `planted_height` (mm, which wins) in the mix sizes that plant as a placed one's
  does, so one type may be there at several ages, each with its share; said of the area, it is every plant's whose mix says
  neither, and `planting_area {id, age: null}` makes them full grown again. Plans, 3D views, the schedule and Bake follow
  (`planting::one`, `planting::size`).
- **On a toposolid** (`host`) the plants stand on its top; else at `offset` over the level.
- **Drawn:** a plan draws the dashed edge and each plant's symbol (the simple one for every plant over 400 plants,
  and over 5,000 each plant's centre mark alone).
  A 3D view draws each plant as a shared copy of its type's shape, and over 2,000 plants one mass as tall as the
  plants.
- **Checked:** density 0.01 to 100 a m²; shares; a mix of planting families' types, each once at an age; and at most 50,000
  plants ("would hold N plants: lower its density or split it").
- **`planting_area {id, bake: true}`** makes the plants components in one model group and removes the area, for
  editing them one by one. Up to 10,000 at a time.
- A renamed family or type is followed; one in a mix cannot be deleted.

A hedge (`hedge`, [site](site.md#hedge)) is an element of the same kind, along a line: its plants worked out, drawn, counted
and exported as an area's are (`planting::Bed` is what both give the rest of the program). `scatter` makes single components.

**In IFC** an area is an `IfcGeographicElement` (`USERDEFINED`, object type `PlantingArea`) with its own GlobalId and the set
`BIMCraft_PlantingArea` (PlantCount, PlantsPerSquareMetre, AreaInSquareMetres), and each of its plants another, aggregated
under it, as a placed plant is written. A plant's GlobalId is made of the area's GUID and its place (`planting::seed_of`), so
it is the same in every export. A type's shape at an age is written once (`IfcRepresentationMap`) and each plant's is that,
placed (`IfcMappedItem`); its material and its `BIMCraft_Planting` set are said once of all of its share. IFC2x3 has them as
proxies, as it has a placed plant.

## Creepers

`creeper {boundary | sketch, plane?, type? | plant?, …}` (`site/creeper.rs`) covers an area of any plane with the
leaves of a climbing plant: a façade, a sloped roof, a level's plan. It is one element (`Element::Creeper`), under
Visibility/Graphics > Planting > **Creepers**, with the parameters every element has (Mark, Comments, a project's own) and its
plant's values. What it is of is its type's.

- **Where it lies.** Corners `[x, y, z]` say their own plane, facing the side they go round counter-clockwise from. Corners
  `[x, y]` and a `sketch` are in the coordinates of `plane` (`{level | points | surface | ref_plane | name, offset?}`, as
  `work_plane` takes one), of `level`, or else of the 3D view's work plane. `openings` are left bare. It keeps that plane: it does
  not follow the wall it was drawn on, and moves with its level.
- **Its type** (`CreeperType`, `types.creeper`; `type {category: creeper, name, plant?, density?, leaf_size?, seed?, leaves?,
  material?}`) holds its plant and its leaves, with the type parameters every type has (Type Mark, Description, Manufacturer…).
  A project's first creeper, or the tool's first use, brings `Hedera helix`, common ivy; it isn't in a new project, since a
  linked plant makes the whole library be read. `plant` on `creeper`, a plant of the databases, a planting family or its type,
  takes that plant's creeper type, made if there is none.
- **Its leaves** are worked out and never kept: the type's `density` a square metre (200 unless said, 1 to 2,000), each about
  `leaf_size` long (100 mm), spread evenly by the R2 sequence from `seed` and tilted 25 to 50° from the plane, hanging down
  where it is steep. One creeper has at most 100,000, which a type is held to as well; a view draws at most 20,000 of it, larger
  where there are more, so it looks as covered.
- **In 3D views** the type's `leaves` say how each is drawn: `simple`, a triangle, or `low_poly`, one of four leaves of the
  low-poly climber (`plants/lowpoly.rs`), in tones of the type's `material`, or of its plant's Foliage where it has none. A
  view's Plants set to None leaves them out; its Simple and Low Poly are the other plants'. Never outlined in Shaded.
- **In plan** its leaves are drawn as seen from above, within a dashed outline.
- **What it costs.** A leaf's shape is held once, in the scene and on the graphics card: one triangle, or eight low-poly
  shapes of two, which every creeper of one foliage shares. Each leaf is a copy of it (`creeper::copies`, a
  `ComponentInstance`): a place and three axes, 60 bytes on the card. Where the leaves grow is worked out once and kept with
  the model (`derived/creepers.rs`, `Model::creeper_leaves`) until that creeper, or its type's density, size or seed, is edited: plans, 3D views and edits of
  anything else find it there. Nothing cuts a creeper, so an edit of the wall under it doesn't make it again
  (`update::made_again`). `creeper_tests::what_a_creeper_costs` measures it.
- **Schedules** list creepers as a category of their own (Area, Leaves, Leaf Density, Leaf Size) and as a row of the planting
  schedule. **IFC** has an `IfcGeographicElement` with its leaves as a surface and its numbers in `BIMCraft_Creeper`.

To look at one: `CREEPER_PICTURES=<folder> cargo test -p bimcraft-core --lib creeper_tests::pictures -- --ignored`.

## Season

`graphics {view, season: 1..12 | null}` is the month a view's plants are drawn in (`Graphics::season`, `site/season.rs`). A
plant that blooms then, by its database entry or by what its type says where the entry gives nothing, has its canopy in its
flowers' colour: in 3D the triangles of its `Foliage` material (two parts flowers to one of leaves), and in a plan a pale round under its symbol, in the Canopy
subcategory. The rest stay as they are, and nothing of the model changes. A view's own colour override wins. Each canopy is a
part of its element in the 3D scene (`season::CANOPY` and its place in the mix), so a season changes colours alone.

## Shapes by detail level

A plant of the plant family is three shapes in a 3D view, by its detail level: 32 sides a turn at Fine, 16 at Medium and 8 at
Coarse (`generic::LIGHTER`, `Model::component_shown_pieces`). 3D views are Fine unless set, so they look as they did.
What is exported, measured, cut or drawn in a section is always the whole shape.

## Low-poly plants

`graphics {view, plants: "none" | "simple" | "low_poly" | null}` is how a 3D view draws its plants, planting areas and hedges
(`Graphics::plants`). It is each 3D view's own: a template can't hold it, and a view that is no 3D view is refused.

- **Simple**, as every view is until set: the plant family's own forms, with their lines.
- **Low Poly**: a shape of 200 to 800 flat facets for each of the fourteen models (`plants/lowpoly.rs`), drawn in code and
  original. It stands as tall and as wide as the plant is shown, in the colours of the type's Foliage and Bark materials and of
  its plant's flower; where a material still has the colour the family came with, in the model's own palette. A season tints its
  canopy as it does a simple plant's. A climber is a flat trellis along the plant's own x axis, so its angle lays it on a wall.
- **None** leaves them out of the picture.

A low-poly plant is never outlined in Shaded: no line between its facets, none round it, no silhouette, whatever the view's
Graphic Display Options say. What stands round it keeps its lines: `family::visibility::soft` marks its triangles, a plane with
`view3d::SOFT_PLANE` tells the pictures, and `line_between` (in `view3d.rs` and the same in the card's `gpu.wgsl`) draws a line
only where a hard thing is the nearer. **Hidden Line** draws its outer outline, as it would be blank paper without, and
**Wireframe** its facets. A selected plant is tinted as ever.

Only 3D views (and their sheets) draw it. Plans, sections, elevations, quantities and every export keep the simple shapes. A
plant with no such shape keeps its own look: another planting family than the plant family, or a plant a void cuts. A planting
area of more than 2,000 plants stays one mass, as it is in every 3D view.

To look at every model from five sides: `LOW_POLY_PICTURES=<folder> cargo test -p bimcraft-core --lib pictures_of_every_model -- --ignored`.

## The planting schedule

A schedule of category `planting` (`plants/schedule.rs`) has a row for each placed plant and, for each planting area,
a row for each plant of its mix that counts as many as the area holds of it, and for each hedge a row that counts its plants. Its fields are the plant's database
values (Botanical Name, Common Name, Plant Family, Habit, Growth Rate, Light, Soil pH…), each plant's own (Count, Age,
Planted Height, Shown Height, Shown Spread, Mature Height, Family, Type, Level), an area's (Area, Share, Density) and
**Water Need Total**, litres a week: the plant's millimetres a week over its canopy, or over its share of an area.

`schedule {template: "plant_list"}` makes the **Plant List**: Botanical Name, Common Name, Habit, Mature Height and
Count, grouped by botanical name.

## The window

Manage > Plant Database (PD; `plants.rs` of the desktop) lists both layers in one table that fills the dialog's height
and lays out only the rows in sight: the sources on the left in a narrow column (all, the library, each database, with
Import and Export), the search and the filters over the table in one row (habit, light, leaf, water, native region),
and the plant picked on the right, each value with its source on hover. A row is lit and picked as a whole, wherever
it is pointed at. Under the plant's soil, **Show a picture** (off until ticked) shows a picture found by the botanical
name, from Wikipedia or else DuckDuckGo, with a line saying it may not be of this plant
([geofetch](geofetch.md#a-plants-picture)). A library plant
is read-only, with Copy to Project to Edit; a project's is shown in a form of every field, which **Change Plant** gives it
(only what was typed over, whose source is dropped: it is from none now), and **Delete Plant** takes it out. **New Plant…**
(under the sources) opens the same form blank and **Duplicate…** filled as the picked plant is, for a cultivar; Add Plant puts
it in the database named. Its hardiness zone follows the coldest it bears, and a height left empty is one not known. Use for Type
gives the plant to a type of a planting family. Import and Export read and write the files above, and Sources and
licences shows `SOURCES.md`.

**Site > Landscape**'s Place Plant and Planting Area, stacked under Terrain Analysis, and Hedge, Season and Plants beside them (`site/planting.rs` of the desktop;
the tab has no width left for a panel of its own):

- **Place Plant** lists the project's plant types, each with its plant's botanical name, and **From Database…**,
  which opens the Plant Database: **Place Plant** there makes the picked plant's type in the generic family of its
  habit (`plant`) and starts placing it. The Options Bar has **Age (years)** and **Planted Height**; blank or 0 is
  full grown.
  A plant clicked onto a toposolid stands on its top, hosted, and follows it: in the 3D view on whatever slope is under the
  cursor, and in a plan of any level, where the plan's own level has no floor or roof there (Place on Toposolid on the
  Options Bar off, it stands on the level).
- **Hedge** sketches a line, planted as the Options Bar says: its plant, its **Spacing**, 1 to 3 **Rows**, **Stagger**, and
  the age or height of a plant that grows. It makes one hedge: selected, all of these are in Properties, and Modify > Hedge
  has **Edit Line** and **Bake**.
- **Creeper** (`site/creeper.rs` of the desktop) sketches an outline: in a plan on its level, in the 3D view on the work plane at
  any angle, in the plane's own axes. The Type Selector picks its type; the Options Bar has **From Database…**, a climber of the
  Plant Database whose type it then is, and in the 3D view **Pick Surface**, which takes the face clicked for the work plane while
  nothing is drawn yet. Placing a plant that climbs, from the project or the Plant Database, begins a creeper of its type instead
  of placing it at a point. **Edit Type** has its plant, its leaves (Simple or Low Poly), how many and how large they are, their
  seed and their material (`CreeperRows`); **Edit Boundary** edits its outline, in the 3D view facing it unless it lies level in the plan on screen.
- **Season** sets the month of the view on screen, or none.
- **Plants** sets how the 3D view on screen draws its plants: None, Simple or Low Poly ([above](#low-poly-plants)).
- **Planting Area** sketches a boundary (in a plan or the 3D view) planted with the plant type picked on the Options
  Bar (**Plant:**, the one Place Plant last placed until another is picked), at its **Density**; begun with a
  toposolid selected, its plants stand on that ground. Properties shows its Density, Count and Seed, and a **Plants**
  section: each plant of its mix with its type, its share (blank, an even split) and its age or height, **Add Plant**, **Apply Plants**,
  and **Bake**.
- **Type Properties** of a plant type picks its **3D Model** and **Plan Symbol** from lists, each entry with its
  picture (drawn from the same shapes and marks the views draw: `plant_pick.rs`), its **Plan Line Style** from the
  project's, and shows the type's plan and 3D side by side. Each list opens under its field as tiles, three to a row,
  all of them shown. Its **Plant** group has the plant's values, typed in their rows where the type has no plant and,
  linked, where its database gives none (the database's greyed, to change in the Plant Database); OK or Apply keeps
  them, and a value that isn't one stops them with what is wrong. **Link Plant…** (the Plant Database, set to give a
  plant to this type), **Unlink**, and, where the type's model or symbol is no longer those of how its plant grows,
  **Use** that model and its symbol.

## Not yet

- The type's own plan and 3D in the family editor show its first model: `Model Index` is given only to placed plants.
- The left of the dialog grouped by habit and then family.
- IFC 4.3's `VEGETATION`, and plants read back from IFC as planting.
