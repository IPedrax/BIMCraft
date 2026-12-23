//! The building model: levels, grids, walls, floors, ceilings, shafts, masses, doors, windows, rooms,
//! columns, stairs, ramps, railings and roofs, the types they use, the dimensions, tags, text notes and spot elevations annotating
//! views, the sections, elevations, schedules and 3D views looking at it, and the sheets its views
//! are placed on. Lengths are millimetres, x east, y north, z up; each level has an elevation. In
//! a section or an elevation, millimetres along its line from its start, and up; on a sheet,
//! millimetres of paper from its bottom left corner.

use bimcraft_i18n::{msg, ui_msg};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::cad::{Cad, Colors};
use crate::cloud::Cloud;
use crate::family::{Family, Piece};
pub use crate::fills::FilledRegion;
use crate::fills::{self, FillPattern, FilledRegionType};
use crate::geom::{self, P2, Region};
use crate::graphics::{self, Graphics, ViewFilter, ViewTemplate};
pub use crate::groups::{DetailGroup, ModelGroup, RepeatingDetail};
pub use crate::hosting::{FaceRole, HostRef, Hosted, ReferencePlane};
use crate::language::Language;
pub use crate::lines::DetailLine;
use crate::lines::{self, LinePattern, LineStyle};
use crate::phasing::{self, OptionSet, PhaseFilter, Status};
pub use crate::profiles::Profile;
use crate::shared::Shared;
use crate::texture::{Kind, MAX_IMAGES, Picture, Texture};
use crate::units::Units;
use crate::walls;

pub use crate::ids::{Changed, Elements, FIRST_ID, Guid, Id, Key};

#[cfg(test)]
thread_local! {
    /// How many times a door's or a window's placed pieces were built ([`Model::opening_pieces`]), for a test to count.
    pub(crate) static PLACED_OPENING_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A line in plan, through two points.
pub type Line = (P2, P2);

/// The least a section box runs on each axis, mm.
pub const MIN_SECTION_BOX: f64 = 10.0;

/// Height of a plan view's cut plane above its level, unless its view range says otherwise; rooms
/// find the walls that bound them at this height.
pub const CUT_HEIGHT: f64 = 1200.0;
/// A text note's capitals, on paper, unless told otherwise: mm.
pub const NOTE_SIZE: f64 = 2.5;
/// Wall ends closer than this join, in mm.
pub const TOL: f64 = 1.0;
/// The starter framed wall types' lap siding, mm: their outside finish.
const SIDING: f64 = 20.0;
/// Coordinates and lengths beyond 1000 km are refused.
pub const MAX_COORD: f64 = 1e9;
/// Height of a wall or room with no level above it.
pub const DEFAULT_HEIGHT: f64 = 3000.0;
/// A stair's tallest riser, its treads' depth and its width, unless told otherwise, in mm.
pub const RISER: f64 = 180.0;
pub const TREAD: f64 = 280.0;
pub const STAIR_WIDTH: f64 = 1000.0;
/// How far a railing on a stair or a ramp runs in from its edge, mm.
pub const RAILING_INSET: f64 = 50.0;
/// Balusters one railing may have.
pub const MAX_BALUSTERS: f64 = 10_000.0;
/// Risers a stair (each storey of a multistorey one) may have.
pub const MAX_RISERS: u32 = 200;
/// Names, marks and numbers longer than this are refused.
pub const MAX_TEXT: usize = 256;
/// Points one command or floor outline may carry.
pub const MAX_POINTS: usize = 10_000;
/// The most elements Join Geometry may cut one with (`joined_by`): more is a hostile file, and would make the check slow.
pub const MAX_JOINS: usize = 100;
/// Height of a reflected ceiling plan's cut plane above its level: it looks up from there.
pub const CEILING_CUT: f64 = 2300.0;
/// Height of a ceiling's underside above its level, unless told otherwise.
pub const CEILING_HEIGHT: f64 = 2600.0;
/// The steepest slope a floor or a roof may have, degrees.
pub const MAX_SLOPE: f64 = 75.0;
/// The version of the project file this build writes, and the newest it reads. 22: a viewport may be turned on its
/// sheet (`angle`, degrees counter-clockwise about its `at`); a build that reads up to 20 would leave `angle` out as a
/// field it doesn't know and draw the view straight, not say "saved by a newer BIMCraft". Nothing in a file of 21
/// changes, its viewports all being at 0°. 19: a schedule may be of sheets, the
/// sheet list (`of: "sheet"`, as the Room or Level Schedule is); nothing in a file of 18 changes, but a build that reads
/// up to 18 holds `sheet` as a category schedules aren't of, and would draw its sheet list with no columns, not say
/// "saved by a newer BIMCraft". 18: a beam's or a structural column's type may
/// have a steel section (`profile`), which a build that reads up to 17 would leave out as a field it doesn't know, drawing and
/// scheduling the member as the solid rectangle or circle round its section; a family's connector may be a `pipe`,
/// `data` or `earthing` one, with no `system` (a pipe's `domain`, `flow`, `size`), and any may have a place (`at`, `direction`);
/// the starter fixtures and fittings have them; a project may hold title blocks of its own (`title_blocks`, library entries of
/// kind `title-block`; one may give the paper rectangle views are placed in by default, `drawing_area`, and draw the
/// sheet's border itself, `template_border`) and its values of their fields (`title_values`), and a sheet may name one
/// (`title_block`) and hold its values of its fields (`fields`), or name `none` to have no title block at all (no border,
/// title box or folding marks); a viewport may keep a scale of its own as its view's changes (`follow_scale: false`,
/// written only then); a wall or a run may refuse to join its neighbours (`join: false`, written only then); a dimension
/// may measure to the line across a column, square to its angle (`across`); a door's type or family may open as a gate
/// (`operation`: `sectional` or `roller`); a project may hold property lines (the `propertyline` category, a row of
/// `graphics::MODEL` that views' graphics and Object Styles may name); it may pin elements where they are (`pinned`, their
/// GUIDs); an elevation may keep the line it looks at (`reference`) and stand its mark apart from its line (`mark`); a
/// project's language may be Polish (`pl`) or Vietnamese (`vi`); a distribution board may hold its electrical data (a component's `panel`: its
/// distribution system, mains, slots and the board that supplies it); and a project may hold circuits (the `circuit`
/// category, each on its board's slots from its `number`), panel schedules (`panelschedule`) and demand factors by
/// classification (`demand_factors`). Nothing in a file of 17 changes, but a build that reads up to 17 would answer such a
/// connector, dimension, operation, property line, circuit or panel schedule, or Polish or Vietnamese, with a serde error ("unknown
/// variant", "missing field `system`") and graphics or a style of `propertyline` as a category it doesn't have, would leave
/// the title blocks and a viewport's `follow_scale` out as fields it doesn't know, drawing every sheet with the built-in
/// title box, and would silently drop `join: false` and join the element again, and the pins, letting what was pinned move,
/// and would drop an elevation's reference and mark, drawing the mark back on its line, and would leave a board's `panel`
/// and the `demand_factors` out as fields it doesn't know, a board's supply tree with them, not say "saved by a newer
/// BIMCraft". 18 also holds the Family Editor's families and what places them in a project, which a build that reads up to
/// 17 would leave out as fields it doesn't know, drawing a family without them or failing to build it and losing them on
/// saving, or refuse on opening ("unknown variant", "isn't a category views draw"), not say "saved by a newer BIMCraft"; a
/// file of 17 is brought up to 18 by [`Model::migrate`]:
///
/// - Family parameters: text, whole numbers, areas, volumes, URLs and family types, grouped (`group`), shared (`shared`, a
///   GUID) or reporting (`reporting`); a family type parameter names its category (`of`).
/// - Reference planes and lines (F2): a family has reference planes (its three datums and its own, `planes`) and reference
///   lines (`lines`), and a form is drawn on a `host`, one of them, where it named a `plane` (`xy`, `xz` or `yz`). A form on
///   `xz` swept along +y and its host, Center (Front/Back), has its normal toward -y, so such a form's `from` and `to` are
///   read negated and swapped.
/// - Sketches (F5): a form is drawn by its `sketch`, lines and arcs on its host plane, each with an id and a GUID, a revolve's
///   axis one of them; its `profile`, `circle` and `axis` are read as such lines and no longer written.
/// - Blends and sweeps (F6): a form may be a Blend (`top`, its top's sketch), a Sweep (`sweep.profile`, its `sketch` the
///   path) or a Swept Blend (`sweep.profile` and `sweep.end`), and twist (`twist`).
/// - Constraints (F7): a family's `dimensions`, with labels, locks, EQ and Align's locks, solved as a type flexes. They may
///   measure to its forms' sketch lines, their ends, circles' and arcs' centres, and to its reference lines' faces, starts and
///   ends and the forms drawn on them; measure a circle's or an arc's radius or diameter; and be angular, between reference
///   lines, reference planes and straight sketch lines, the reference lines turning and moving with them.
/// - Pivots (F7d): a reference line or a reference plane may carry a `pivot`, a point it is pinned to and turns about, its
///   swing an Angle parameter or a number of its own, within limits.
/// - Nested families (T6a): a family may nest families (`nested`, each its whole definition) and place their instances
///   (`nested_instances`).
/// - Visibility (F8): a family's forms, symbols and nested instances may carry Visibility Settings (`visibility`): the views
///   they are drawn in by the way those look, and their detail level.
/// - Void cuts (F10d): a void's `cuts` says whether it cuts the family's forms, the wall or both, and a door's or a window's
///   void cuts its wall wherever it reaches into it, whatever its place in the family's list.
/// - Subcategories: a view's graphics, a view template and the object styles may name `dooropening` and `windowopening`
///   (Doors > Opening, Windows > Opening), and a family's symbol the subcategory it is drawn in (`subcategory`).
/// - Adaptive families: a family may be adaptive (`adaptive`: its points, lines and forms), and a component may hold its
///   adaptive points' frames (`adaptive`).
/// - Work planes and hosts (T4, T16): the project has reference planes (`refplane`); a work plane-based component may be
///   hosted on one (`host`), its `at` and `offset` following the plane and its family's axes tilted with it, or on a face of a
///   wall, a floor, a ceiling or a roof (`host` `{"face": {"element", "face"}}`, Place on Face), its `uv` that face's own.
///
/// 22: a sheet or a view may hold a table, a legend or a note block (the `table` category, its
/// `kind` saying which), which a build that reads up to 21 doesn't know and would refuse. Nothing
/// in a file of 21 changes. 17: a schedule may list several categories
/// (`multicategory`, with `categories`) and a project's language may be Italian (`it`); nothing in a file of 16 changes, but a
/// build that reads up to 16 would refuse either on opening (no schedule of that category, an unknown variant), not say
/// "saved by a newer BIMCraft". 16: a 3D view may hold dimensions (the
/// `dimension3d` category), which a build that reads up to 15 doesn't know and would refuse, and Align may leave a lock,
/// which it would read as a dimension of nothing; nothing in a file of 15 changes. 15: a roof may have a slope for each edge of its
/// footprint (`slopes`) and a wall a top offset from its top constraint (`top_offset`); nothing in a file of 14 changes, but a
/// build that reads up to 14 would leave either out as a field it doesn't know, drawing the roof at one slope and the wall short
/// of its offset, not "saved by a newer BIMCraft". 14: a view's graphics, a view template and the
/// object styles may name the categories of family components (`lighting`, `outlet`, `switch`…, `graphics::COMPONENTS`) as well as
/// `component`, which names them all, and a new project starts with three view templates (Electrical Power, Lighting and Ceiling)
/// that do; nothing in a file of 13 changes, but a build that reads up to 13 would refuse one of 14 on opening ("isn't a category
/// views draw"), not say "saved by a newer BIMCraft". 13: a floor or a flat roof may have a shape
/// (`shape`: points and split lines on its top, parts), a floor's or roof's type a `variable` layer, and a spot a `slope`;
/// nothing in a file of 12 changes, but a build that reads up to 12 would answer a spot slope or a variable layer with a
/// serde error and leave a shape out as a field it doesn't know, drawing the floor flat, not "saved by a newer BIMCraft".
/// 12: a project's language may be German (`de`) or
/// Dutch (`nl`), a wall may bound no rooms (`room_bounding: false`, written only then) and a family holds `connectors` (an
/// electrical device's load, a switch); nothing in a file of 11 changes, but a build that reads up to 11 would answer one of 12
/// with a serde error ("unknown variant") or, for such a wall, leave the setting out and bound rooms by it again, and for such a
/// family drop the connectors and place the device as a load of zero, not "saved by a newer BIMCraft". 11: a project's language may be Swedish,
/// Czech or French (`sv`, `cs`, `fr`); nothing in a file of 10 changes, but a build that reads up to 10 would answer one of
/// 11 with a serde error ("unknown variant"), not "saved by a newer BIMCraft". 8: text types (`text_types`, library
/// entries of kind `text-type`); a note names its type, which holds its size, and may override parts of its formatting
/// (`override_format`, `runs`): a note of 7 has a `size`, which reading it gives a type of. 7: a project holds CAD drawings (`cads`,
/// library entries of kind `Cad`) and imports place them; nothing in a file of 6 changes, but a build that reads up to 6 would
/// answer one of 7 with a serde error, not "saved by a newer BIMCraft". 6: a project holds detailing (library kinds
/// `line-pattern`, `line-style`, `fill-pattern`, `filled-region-type` and `detail-group`; the elements `line`, `region`,
/// `detailgroup` and `repeatingdetail`; sketch parts; the model keys `line_styles`, `fill_patterns` and `region_types`);
/// nothing in a file of 5 changes, but a build that reads up to 5 would answer one of 6 with a serde error ("isn't a kind of
/// library entry", "unknown variant"), not "saved by a newer BIMCraft". 5: a project holds scans (`clouds`, library
/// entries of kind `Cloud`) and point clouds place them; nothing in a file of 4 changes, but a build that reads up to 4 would
/// answer one of 5 with a serde error, not "saved by a newer BIMCraft". 4: a line weight is a pen (0 to 16), not
/// pixels of a sheet's drawing. 3: a type's layers and a family's forms and
/// symbols hold ids and GUIDs; a family's types and parameters are library entries, and what uses them names them by GUID.
/// 2: the library has ids and GUIDs too
/// (`library`), and what names a library entry holds its GUID. 1: elements have GUIDs, ids six digits, and what points at
/// an element holds its GUID. None (0): a file from before.
/// 20 (0.12's, which every change since 19 shares; the Family Editor's unreleased builds wrote 20 to 32 too, and a file of
/// theirs stamped 20 opens as one of 0.12's, 21 and up as newer): rooms have types (`types.room`), which may name a floor type and a ceiling type, and a room holds the floor and the
/// ceiling made for it (`floor`, `ceiling`); a build that reads up to 19 would lose the links and leave the finishes behind. And
/// project parameters may be of kinds 19 doesn't know (`integer`, `area`, `volume`, `angle`), a type's (`scope`, `type_values`),
/// from a `.bimparams` dictionary (`dictionaries`), grouped under a heading of the project's own, and the project's information
/// is an element that title blocks read; a build that reads up to 19 would answer such a kind with a serde error. And a column
/// holds a `top_offset` and the roof or floor its top and its base are attached to (`attach_top`, `attach_base`), as a wall's are;
/// a build that reads up to 19 would leave them out of a file and stand the column at its own level, not "saved by a newer BIMCraft".
/// And a project has a Project Base Point, a Survey Point and named sites beside its georeference (`coordinates`), and a
/// georeference needs no coordinate reference system (`crs` may be left out); a build that reads up to 19 would refuse such a
/// georeference and lose where the project stands; and it would read spot coordinates (a spot's `coordinate`, `type`, `origin`,
/// `leader`, `shoulder` and `end`) and a level's `elevation_base` as spot elevations from the Project Base Point. A file of 19
/// needs no step: its georeference is the active site, both points at the internal origin.
/// 21 (the next release's, which every change since 0.12 shares): stairs have types (`types.stair`), a building code holds
/// them to rules (the project's `codes`: the code it chose for each of five disciplines, the amendments over it, the rules it
/// changed and its own codes; #386's `building_code`, `stair_rules` and `building_codes` are read into it, never written), and
/// a stair is drawn along a `path`, as
/// a `spiral` or by hand (`sketch`, `unsketched`), by a location `line` and `offset`, from a `base_offset` to a `top_offset`,
/// `multistorey`, with its landings' edges moved (`edges`) and its landings turned 5 to 135 degrees, of a `length` and a
/// `width` of their own, or made of `winders` and `balance`d. A dimension may measure to a stair's edge (`{"edge": n}`), and a
/// view's graphics, a view template and the object styles may name a stair's subcategories (`stairrun` to `stairheadroom`)
/// and say how stairs show in a plan (`stairs`), which a view template controls as a setting of its own (`stairs` among its
/// `controls`). A build that reads up to 20 would refuse the edge ("unknown variant"), the
/// subcategories ("isn't a category views draw") and the turned landing, and leave the rest out as fields it doesn't know,
/// drawing such a stair straight, solid, shifted or a storey high, not say "saved by a newer BIMCraft". A file of 20 needs
/// no step but the stair types a project starts with, which [`Model::migrate`] gives a file without any. And model groups
/// (`model_groups`, library entries of kind `model-group`, and the `modelgroup` category) and detail groups whose members are
/// elements of their own (a group's `members`, each a slot of its type's member and the element that is it); a build that
/// reads up to 20 would leave the members out as a field it doesn't know and draw each detail group's type over its own
/// elements, twice over, and leave model groups out, not say "saved by a newer BIMCraft"; a file of 20 gets its detail
/// groups' members made after it is read (`Model::place_old_groups`).
/// And a wall's type may be a curtain wall's (`curtain`, its pattern), with curtain panel, mullion and corner mullion types
/// (`curtain_panel`, `mullion`, `corner_mullion`), and a wall may hold its curtain wall's edits (`curtain`: manual grids,
/// segments, panels and mullions changed) or stand in place of one's panel (`panel_of`); a build that reads up to 20 would read
/// a curtain wall as a solid wall and drop its edits, not say "saved by a newer BIMCraft". A file of 20 gets the starter
/// panels, mullions and corner mullions.
/// And a project holds classification tables and what their parameters take codes from (`classification`, library entries
/// of kind `classification`); a build that reads up to 20 would answer one with a serde error ("isn't a kind of library
/// entry"), not "saved by a newer BIMCraft". A file of 20 needs no step for them: it holds no tables.
/// And a project's `codes` hold the electrical demand's methods too, each utility's or country's an amendment or a code of the
/// electrical discipline; a build that reads up to 20 would leave `codes` out as a field it doesn't know, and `demand` and
/// `building_demand` would ask for a method again.
/// And a PDF publishing entry may set or omit its Creator and Producer (`creator`, `producer`, written only then); a build
/// that reads up to 20 would leave them out as fields it doesn't know, list them as left out and write its own.
/// And a note's leader takes a kind (`leader_kind`: two segments or curved); a build that reads up to 20 would leave it out
/// and draw the leader straight.
/// And a component may lie tilted on no plane (`tilt`, its family's x and z in the model), as an imported bolt through a brace
/// does; a build that reads up to 20 would leave it out without a word and stand the component up.
/// And a plan, a section or an elevation may show another view under or over it (`underlay` on a level, a plan view or a
/// section); a build that reads up to 20 would leave it out as a field it doesn't know, and draw the view without it. A file
/// of 20 has none.
/// And a family's insertion point is where the reference planes that define its origin cross (`defines_origin`), and it holds
/// the origin its instances were placed against (`placed_origin`, left out while it is the datums'): a door's or a window's
/// `offset` and `sill` are where that point stands, the middle and the bottom as before while the datums define it. A build that
/// reads up to 20 places every family by its datums and leaves `placed_origin` out as a field it doesn't know, so a file saved
/// with a moved origin shows its instances shifted from where they were drawn, and such a door or window moved along and up its
/// wall. A file of 20 needs no step: it holds no record, which is the datums, so its instances stay where they were drawn.
/// And a dimension may belong to a section or an elevation (its `view` and `level` both that view), measured between levels,
/// grids and the view's detail lines in its drawing plane; a build that reads up to 20 would resolve its references in plan or
/// drop it. A file of 20 needs no step: it holds none.
/// And the site's ground may be a toposolid (`toposolid`, with types in `types.toposolid`, which a file of 20 is given:
/// `Generic - 300mm`); a build that reads up to 20 would answer one with a serde error, not "saved by a newer BIMCraft".
/// And a grid has a type (`type`), and a project holds grid types (`grid_types`, library entries of kind `grid-type`); a grid of
/// 20 has none, and reading it as 21 gives it the type the standards name; a build that reads up to 20 would leave both out as
/// fields it doesn't know and draw every grid in the one line it had, not say "saved by a newer BIMCraft".
/// 21 also: a wall may be framed (`framing`, the name of a framing type, held by its GUID) and a project holds framing types
/// (`types.framing`, library entries of kind `type:framing`); nothing in a file of 20 changes, but a build that reads up to
/// 20 would leave a wall's `framing` and the project's framing types out of a file, unframing its walls without a word, not
/// "saved by a newer BIMCraft".
/// 21 also: a floor's `framing` and `framing_angle` (its joists worked out as a wall's studs are), and a framing type's `rim`,
/// `lap`, `bridging`, `trimmers` and `under_partitions`; 21 isn't released, so it holds them with the walls'. And a roof's
/// `framing` (its rafters worked out as a floor's joists are) and a framing type's `ridge`, held with them. And a wall's
/// `framing_edits` (its members edited one by one) and a layer's `framed` (the structure layer its type's members stand in),
/// held with them too: a build that reads up to 20 knows no framing to edit.
/// And a ramp may be drawn along a line (`path`), sketched (`sketch`, its run lines styled `ramp run`) or `flipped`; a build that
/// reads up to 20 would leave those out and lay it as one straight run. A file of 20 needs no step: it holds none.
/// 21 also: a curtain wall may have a profile and be attached at its top or base, and a pattern may be turned (`angle`) or
/// staggered (its rows' or its columns' `offsets`); curtain walls are 21's, so a file of 20 holds none of them.
/// 21 also: a section or an elevation may start seeing `near` mm past its line (`Section::near`, its near clip), as `depth` is
/// where it stops; a build that reads up to 20 would leave `near` out as a field it doesn't know and draw what it cuts away, not
/// say "saved by a newer BIMCraft". A file of 20 needs no step for it: without `near` a view starts at its line.
/// 21 also: a plan's annotation (a dimension, a tag, a note, a spot, a detail line, a filled region) may be in its reflected ceiling
/// plan (`ceiling`); a build that reads up to 20 would leave it out and draw it in the floor plan, as issue 681 found. A
/// section's or an elevation's dimension may measure to what the view sees edge on of a wall, a floor, a ceiling, a column, a
/// door or a window, its top and bottom new faces (`Face::Top`, `Face::Bottom`); a build that reads up to 20 would drop it. A file
/// of 20 needs no step: it holds none of them.
/// 21 also holds true-north arrows in plans. Older project files have none.
/// 21 also: a material's `density` (kg/m³) and `mass_per_m2` (kg/m², for a sheet), which a material takeoff weighs it by, and a
/// schedule's `takeoff` spec (a schedule of `takeoff`, counting layers rather than elements). A file of 20 holds neither, and
/// its materials are weighed by the densities their names say; a build that reads up to 20 would leave a takeoff out as a field
/// it doesn't know, not "saved by a newer BIMCraft".
/// 21 also: a component family's symbol may be a `fill` (filled solid or with a fill `pattern`), and any symbol may draw in a
/// `color` of its own; a build that reads up to 20 would leave `color` out as a field it doesn't know, drawing the symbol in
/// the element's colour, and refuse a component's fill. A file of 20 needs no step: it holds neither.
/// 21 also: a family may define subcategories of its own (`subcategories`), merged into the project's (`subcategories`), and
/// carry line patterns of its own (`line_patterns`), which its subcategories name; an object style may hold a `color` and a
/// `pattern`, one of the project's line patterns by name. These fields default to empty or absent in a file of 20.
/// 21 also: a family's solid form may name the subcategory it is drawn in (`subcategory`), as a symbol may. A file of 20
/// needs no step because its forms name none.
/// 22: a sheet's title block is a title block family placed on it (an `annotation` of a family of the `title_block`
/// category, at the paper's origin), and its paper that family type's; a sheet may hold values of project parameters
/// (`params`), which may be for sheets and title blocks. The project's own title blocks (`title_blocks`), their project
/// values (`title_values`) and a sheet's `title_block` and `fields` are gone: a file of 21 holding them has each title
/// block turned into a family of that name and placed on the sheets that named it, the built-in one into the Default Title
/// Block (`Model::migrate`). A build that reads up to 21 would draw its built-in title box over the family's.
/// 22 also: a wall may measure rooms at its own centre line or finish face (`Wall::room_area`), and a project may measure
/// each wall as it says (`RoomArea::Wall`) with the last uniform setting in `Model::room_area_default`; a build that reads up
/// to 21 would refuse `By Wall` and leave the wall's field out. A file of 21 needs the step in `Model::migrate`.
/// 22 also: a family may be a profile family (`category: profile`, its `profile` lines), a family's Sweep may take its profile
/// from one it nests (`sweep.family`), and a wall may carry sweeps of one (`Wall::sweeps`); a build that reads up to 21 would
/// refuse the category and leave the others out as fields it doesn't know. A file of 21 needs no step: it holds none.
/// 22 also: a wall may have reveals (`Wall::reveals`), grooves cut by the same profiles; an earlier reader of 22 lists them as left
/// out and shows the wall whole.
/// 22 also: families can hold straight model lines (`model_lines`). A dimension can measure to a line
/// (`{"model_line": guid}`) or to an end (with `point`). Readers through 21 refuse a file of 22 as newer.
/// An earlier reader of 22 lists `model_lines` as left out and loses them on save. It refuses a file with
/// a dimension referencing a model line because the reference accepts no unknown keys. Existing families
/// without model lines need no migration for this feature.
/// 22 also: a host can select a nested family and type with a family type parameter. A nested instance's
/// `label` names that parameter. The choice can be a default, a type or component value, or a formula.
/// Readers through 21 refuse a file of 22 as newer. Earlier readers of 22 refuse a family type parameter
/// with a non-null value or a formula. A labelled instance supplies a value. Families without choices or
/// labels need no migration for this feature. Shared nested elements are derived on opening the project.
/// 22 also: family forms may store `paint` by face key and material. A placed component's `face_paint`
/// names the form, a path through nested instances when needed, the face key and the material. Empty
/// lists are omitted. Readers through 21 refuse a file of 22 as newer. Earlier readers of 22 list the
/// paint fields as left out, draw the unpainted geometry and lose the paint on save.
/// 22 also: a wall, floor, ceiling, roof or component may name components whose voids cut it (`void_cuts`).
/// Walls, floors, ceilings and roofs may name the elements that cut them in Join Geometry (`joined_by`).
/// Readers through 21 refuse a file of 22 as newer. Earlier readers of 22 list both fields as left out,
/// show the affected elements without the explicit cuts and joins, and lose the relationships on save.
/// 22 also: solid family forms may name cutting forms by GUID in `cut_by`, `uncut_by` and `joined_by`.
/// Older families retain the order rule in which a void that cuts forms cuts the preceding solids.
/// Readers through 21 refuse a file of 22 as newer. Earlier project readers of 22 list these fields as
/// left out and apply only the order rule. Saving in those builds loses the explicit relationships.
/// See `family::cutting` for validation and cutter order.
/// 22 also: a viewport's title styling belongs to its viewport type (`viewport_types`, library entries of kind
/// `viewport-type`, a project starting with `Title and Scale`): `title_visible`, `title_scale_visible`, `title_rule_visible`,
/// `title_rule_extra`, `title_alignment`, `title_margin`, `title_format`, `title_text`; hidden, its automatic
/// scale line hidden on its own, its rule line hidden or made wider than the name, the name and its scale placed at the
/// rule's left end, centre or right end, spaced, lettered in its own title format
/// (`title_format`; a file naming a project text type in `title_type` copies that type into it when read) or built-in
/// lettering and written as a template of `{Parameter}` values of its view (`{View Name}` by default). A type's `title_source` picks the
/// standard title or an annotation family (`title_family`: its family, type, paper offset and parameter bindings to the
/// view's title values). A viewport names its type (`type`) and keeps its title's position (`title_offset`: paper mm moved
/// from its base place; written on the viewport, not the type). A file from before viewport types held those styling fields
/// on each viewport; `Model::migrate` moves them into types made from them (sharing one where equal, `Viewport Title` or the
/// default) and keeps the viewport's `title_offset` on the viewport; a `title_offset` inside a `viewport_types` entry from
/// an earlier build becomes each of its viewports' own. An earlier
/// build of 22 would
/// refuse a file with `viewport_types` or a viewport's `type` (unknown fields) and draw older viewports as before. No file
/// of 21 needs a step.
/// 22 also: a text type may have letter spacing (`letter_spacing`, mm on paper); a file of 21 needs no step: without it a
/// text type draws as it always did, and `Model::migrate` has no step for it. An earlier build of 22 would refuse the
/// field ("unknown field `letter_spacing`") rather than say "saved by a newer BIMCraft".
/// 22 also: a 3D view may be an oblique parallel projection (military or cavalier); nothing in a file of 21 changes, and
/// `Model::migrate` has no step for it.
/// 22 also: Russian (`ru`) is a project language. A build that reads up to 21 refuses a file of 22 as newer, and an earlier
/// build of 22 cannot deserialize `ru`. A file of 21 needs no step: it holds no Russian.
/// 22 also: Ukrainian (`uk`) is a project language. A build that reads up to 21 refuses a file of 22 as newer, and an earlier
/// build of 22 cannot deserialize `uk`. A file of 21 needs no step: it holds no Ukrainian.
/// 22 also: a door or window may fill a curtain wall's panel (`Opening.cell`), the wall keeps the cells its panels leave in
/// `CurtainEdits.openings`, and a curtain wall type has a typical panel (`CurtainLayout.default_panel`). A build that reads up
/// to 21 refuses a file of 22 as newer, and an earlier build of 22 would leave them out, standing the door in the curtain wall
/// as a wall-hosted opening it cannot cut; a file of 21 holds none of them, and needs no step.
/// 22 also: a mullion type may be shaped by a profile family (`MullionProfile::Family`, `{kind: "family", family, type}`). A
/// build that reads up to 21 refuses a file of 22 as newer, and an earlier build of 22 lists such a type as left out (and its
/// walls' mullions with it). A file of 21 needs no step: its mullions are all rectangles.
/// 22 also: a railing type's rail may be shaped by a profile family (`RailPart.profile`, `{family, type}`). A build that
/// reads up to 21 refuses a file of 22 as newer, and an earlier build of 22 lists such a type as left out (and its railings
/// with it). A file of 21 needs no step: its rails are all rectangles and circles.
/// 22 also: a family's form may be made by its code (`Form::code`, Model by Code: `family::code`), its shapes worked out
/// from the family's parameters whenever it is built. A build that reads up to 21 refuses a file of 22 as newer, and an earlier
/// build of 22 would leave the code out and refuse the form, which then has nothing to make it of; a file of 21 holds none,
/// and needs no step.
/// 22 also: the Site tab's toposolids, toposurfaces and plants. A toposolid may be a sub-division of another (`Toposolid::host`),
/// lying on its host's top and cutting into it, hold contour labels (`labels`) and Smooth Shading (`smooth`), have holes through
/// it (`openings`), name what excavates it (`excavated_by`, and `dug_open` and `filled_under` for what is dug open or filled
/// under), be graded from another (`graded_from`) with a level bottom (`flat_bottom`), or be a path (`path`) with curbs
/// (`curbs`) or a terrace (`flat_top`); a toposolid type has its contour display (`FloorType::contours`) and where its contours
/// count from (`contour_datum`). A project may hold toposurfaces (the `toposurface` category: terrain brought in from other
/// software, kept as it came), a floor may be open to the sky (`Floor::exterior`), a view may show where stormwater runs
/// (`Graphics::flow`), families may be of the planting and site categories, a planting family's type may link a plant
/// (`Family::plants`), and a project may hold plant databases (`Model::plant_databases`). A build that reads up to 21 refuses
/// a file of 22 as newer, and an earlier build of 22 would leave each of them out (or refuse the field), draw the ground whole,
/// uncut and without its plants, and lose them on save; a file of 21 holds none of them and needs no step.
/// 22 also: a tag may lie vertical or along what it names (`Tag.orientation`, issue 873). An earlier build of 22 refuses a tag
/// with the field (tags deny unknown fields); a file without it holds level tags, as before, and needs no step.
/// 22 also: a floor's and a roof's framing members may carry marks (`Floor::framing_edits`, `Roof::framing_edits`, mark-only
/// `MemberEdit`s), and a framing tag may say where on its member it points (`Tag::attach`). A build that reads up to 21 refuses a file of 22 as newer; an earlier reader of 22 lists these fields as
/// left out and loses them on save. A file of 21 holds none of them, and `Model::migrate` has no step for them.
/// 22 also: a framing type may name its members' `species` and `grade`, and a header rule its `size`. A build that reads up
/// to 21 refuses a file of 22 as newer; an earlier reader of 22 refuses a framing type with them (its fields are strict) where
/// it reads the type, or lists them as left out. A file of 21 holds none of them, and needs no step.
/// 22 also: a roof may hold its `rafter_cut` (Revit's Rafter Cut: `two_cut_plumb` or `two_cut_square`) and its
/// `fascia_depth`. An earlier reader of 22 leaves them out (`lenient.rs`), building plumb eaves; a file of 21 holds none.
/// 22 also: a roof may hold `plate_offsets` (Revit's Plate Offset From Base, one per edge). An earlier reader of 22
/// leaves them out, building every eave at the datum; a file of 21 holds none.
/// 22 also: a roof may hold `rafter_or_truss` (Revit's Rafter or Truss), and its sketch lines may be `picked` on walls. An
/// earlier reader of 22 leaves the first out and refuses the second (a floor's lines alone took picks), building eaves at the
/// datum; a file of 21 holds neither.
/// 22 also: a dimension may measure to a wall's core faces and core centre line (`core-left`, `core-right`, `core-centre`) and to
/// its layers' boundaries by layer GUID (`layer`, `layer-inside`). A build that reads up to 21 refuses a file of 22 as newer, and
/// an earlier build of 22 leaves such a dimension out (an unknown `face`); a file of 21 holds none, and needs no step.
/// 22 also: a pipe, duct, cable tray or conduit may have a size of its own (`Run::size`), from the segments its type's routing
/// preference (`RunType::routing`) takes sizes from. A build that reads up to 21 refuses a file of 22 as newer, and an earlier build
/// of 22 would leave both out and draw every run of the type at the type's one size; a file of 21 holds neither, and needs no step.
/// 22 also: a family's connector may be a duct's, a cable tray's or a conduit's (`ConnectorKind`), shaped round, rectangular or
/// oval (`Connector::shape`, `width`, `depth`), of the new domains (`Domain`: air, irrigation, fire, power, data …), and a family
/// may be of the duct fitting, duct accessory, cable tray fitting and conduit fitting categories. A build that reads up to 21
/// refuses a file of 22 as newer, and an earlier build of 22 would leave those connectors and families out and lose them on save;
/// a file of 21 holds none, and needs no step.
/// 22 also: a floor's sketch line may be `picked` on a wall's face (`{wall, face, offset}`), which it follows. An earlier build
/// of 22 leaves `picked` out, and its floor stays where it is; a file of 21 holds none, and needs no step.
/// 22 also: sheets have types (`types.sheet`), and a sheet's title block is its type's: a sheet names its `type`, which says the
/// title block family type (`title_block`) placed on its sheets. A sheet has no `size` or `orientation`: its paper is its title
/// block's, and a sheet with none is as big as what is on it. A sheet holds its built-in parameters (`created_by`,
/// `approved_by`, `revision`, `date`, `scale_override`). A file whose sheets name no type gets a sheet type for each title block
/// they have (`sheet::types_of_22`); the old title blocks of 21 and older are left out, and their sheets have none. A build that
/// reads up to 21 refuses a file of 22 as newer; an earlier build of 22 would refuse a sheet with no `size`.
/// 22 also: a family's Filled or Masking Region is a sketch, as a drafting filled region's is: a symbol's `fill` holds `sketch`,
/// its lines (arcs and circles kept, each a part with an id and a GUID), not `rings` of points; a dimension to a region's edge
/// names the region's sketch `line` by its GUID, not a `ring` and an `edge`. Reading an older file turns each ring into the
/// straight lines round it (`family::Fill`'s `FillIn`), as a `.bimf` of any age is read; an earlier build of 22 would refuse a
/// fill with no `rings`.
/// 22 also: a view's detail elements (detail items, detail lines, filled regions, repeating details) may hold an `order`
/// (`arrange`, `draw_order.rs`), left out of a file at 0. An earlier reader of 22 lists it as left out and draws them as
/// it always has; a file without it needs no step.
/// 22 also: a fitting family may carry its contract with the solver (`Family::routing`), and new projects start with the
/// built-in fittings that keep it. A build that reads up to 21 refuses a file of 22 as newer, and an earlier build of 22
/// would drop the contract on save, and the solver would never choose that family again. A file of 21 holds none, and needs
/// no step.
/// 22 also: a component may be a fitting placed between runs (`Component::fitting`, `routing::FittingOf`: the run each of
/// its connectors joins), and runs end at its connectors. An earlier build of 22 would leave that out, draw each run to its
/// joint's point through its fitting, and lose the fittings' links on save; a file of 21 holds none, and needs no step.
/// 22 also: a routing preference's fitting rule may say when it applies (`FittingRule::when`: the system's classification
/// and where the flow goes from and to), so a drain's sanitary tee is chosen only where a branch drops into a stack. An
/// earlier build of 22 would leave `when` out and place a sanitary tee at every junction it fits; a file of 21 holds none,
/// and needs no step.
/// 22 also: a run may be turned on its side (`Run::roll`), a fitting rule may apply only where its fitting fits
/// (`When::fits`), a conduit's preference may bend in the run (`RoutingPreference::bend_in_run`), and a fitting's contract
/// may name its host's size and its radius (`FittingRole::host`, `radius`). An earlier build of 22 would draw a rolled duct
/// upright, try a radius elbow where it doesn't fit, and lose those on save; a file of 21 holds none, and needs no step.
/// 22 also: a pipe, duct, cable tray or conduit type names the system its runs are of (`RunType::system`), which a run
/// without one of its own takes, and a pipe's or a duct's type its insulation (`RunType::insulation`); a pipe may hide its
/// slope arrow (`Run::slope_arrow`); a routing preference may name no segments, its type then one size; a tray's segment may
/// say how far apart its rungs are (`Segment::rungs`). An earlier build of 22 would lose the systems, and what is worked
/// out by them, on save. A file of 21 needs no step: its runs keep the systems they name.
/// 22 also: a table annotation may be a graphic schedule (`kind: "graphicschedule"`, `graphic: "elevation"`), drawing each
/// door or window type's front elevation in its first column, and a graphic legend (`category: "graphiclegend"`) is one
/// door's or window's front elevation placed in a drafting view. An earlier build of 22 would refuse the table or element as
/// an unknown variant or field; a file of 21 holds none, and needs no step.
/// 22 also: an aligned or linear dimension may reference an element's midpoint (`midpoint`). An earlier build of 22 leaves
/// such a dimension out (an unknown reference); a file of 21 holds none, and needs no step.
/// 22 also: a level type says which ends of its line have a head (`LevelType::heads`), and a section, an elevation or a callout
/// of one may turn a level's on or off and jog it (`level_heads`). An earlier build of 22 leaves them out and draws each head at
/// the right; a file of 21 holds none, and needs no step.
/// 22 also: a view may say what of its annotation shows past its crop region (`annotation_crop` on a level, a plan view, a
/// section, an elevation and a detail). An earlier build of 22 lists it as left out and draws the view's annotation as it did; a file
/// without it draws as before and needs no step.
/// 23 (provisional): a family parameter may hold multiline text, an image or a currency amount (`multilinetext`, `image` and
/// `currency`), and a standalone family file may carry the pictures its image parameters name (`images`, left out when empty).
/// A build that reads up to 22 refuses a file of 23 as newer, where it would otherwise fail on a parameter kind it doesn't
/// know. A file of 22 holds none of them and needs no step.
/// 23 also: areas. A project holds area sets and area types (`Model::area_sets`, `Model::area_types`), areas and area lines (the
/// `area` and `arealine` categories), area plans (`PlanView::area_set`), and a schedule may total each group of rows
/// (`Sort::footer`) and leave its grand total out (`Schedule::no_grand_total`). A build that reads up to 22 refuses a file of 23
/// as newer, where it would have left the areas out and lost them on save. A file of 22 needs no step: it holds none of them, and
/// opens with the sets and types a new project starts with.
pub const FORMAT: u32 = 23;
/// How far past the model a level reaches without an extent of its own, mm.
pub const LEVEL_PAST: f64 = 1000.0;

/// A level, and its floor plan: what the plan sees (its view range), and the part of it the plan
/// shows (its crop region, corners south-west then north-east; all of it without one). As a datum
/// it is a horizontal plane over its `extent`, corners south-west then north-east (without one, the
/// model's, [`LEVEL_PAST`] past it): sections and elevations draw it where they see that, and the 3D
/// view its outline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub name: String,
    pub elevation: f64,
    /// Its label's type (`elevation_types`); none, the type by default.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default)]
    pub view_range: ViewRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[P2; 2]>,
    /// Whether its crop region is drawn over it, its grips with it (Revit's Crop Region Visible): shown unless turned off.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub crop_visible: bool,
    /// What of its annotation shows past its crop region, or whatever the region cuts; none, as its kind of view has it
    /// ([`crate::annotation_crop`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_crop: Option<crate::annotation_crop::AnnotationCrop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<[P2; 2]>,
    /// What its plan hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    /// Whether its plan shows what the default 3D view's section box keeps, while it's on: the box's heights as its view
    /// range and its sides as its crop.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub section_box: bool,
    /// Revit's Computation Height: how far above it (mm) its rooms find the walls that bound them. Room separation lines
    /// bound them whatever it is.
    #[serde(default = "computation_height", skip_serializing_if = "is_computation_height")]
    pub computation_height: f64,
    /// What its elevation is shown from: the Project Base Point or the Survey Point. It is stored internal.
    #[serde(default, skip_serializing_if = "crate::coordinates::Origin::is_default")]
    pub elevation_base: crate::coordinates::Origin,
    /// What it shows under it, as Archicad's Trace & Reference ([`crate::underlay`]): kept while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<crate::underlay::Underlay>,
    /// The scope box it follows ([`crate::scope_box`]): its extent the box's plan bounds, `start_offset` and
    /// `end_offset` mm past them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<Guid>,
    /// How far its south-west corner reaches past its scope box's boundary, mm (inside it, negative).
    #[serde(default, skip_serializing_if = "crate::scope_box::is_zero")]
    pub start_offset: f64,
    /// How far its north-east corner reaches past its scope box's boundary, mm (inside it, negative).
    #[serde(default, skip_serializing_if = "crate::scope_box::is_zero")]
    pub end_offset: f64,
    /// The scope box its plan is cropped to: its crop the box's plan bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_scope_box: Option<Guid>,
}

fn computation_height() -> f64 {
    CUT_HEIGHT
}

fn is_computation_height(x: &f64) -> bool {
    *x == CUT_HEIGHT
}

impl Level {
    pub fn new(name: impl Into<String>, elevation: f64) -> Level {
        Level {
            name: name.into(),
            elevation,
            type_name: None,
            view_range: ViewRange::default(),
            crop: None,
            crop_visible: true,
            annotation_crop: None,
            extent: None,
            graphics: Graphics::default(),
            section_box: false,
            computation_height: CUT_HEIGHT,
            elevation_base: Default::default(),
            underlay: None,
            scope_box: None,
            start_offset: 0.0,
            end_offset: 0.0,
            view_scope_box: None,
        }
    }
}

pub use crate::view_range::{PlanRange, ViewRange};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub name: String,
    #[serde(rename = "type", default)]
    pub type_name: String,
    pub start: P2,
    pub end: P2,
    /// The scope box it follows ([`crate::scope_box`]): its ends where its line crosses the box, `start_offset` and
    /// `end_offset` mm past them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<Guid>,
    /// How far its start reaches past its scope box's boundary, mm (inside it, negative).
    #[serde(default, skip_serializing_if = "crate::scope_box::is_zero")]
    pub start_offset: f64,
    /// How far its end reaches past its scope box's boundary, mm (inside it, negative).
    #[serde(default, skip_serializing_if = "crate::scope_box::is_zero")]
    pub end_offset: f64,
}

/// A room separation line, as Revit's: on `level`, from `start` to `end`. It bounds rooms as a wall
/// does (two rooms in one open space, a living room and its corridor) and is nothing else: no
/// solid, no cut, no area of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomSeparator {
    pub level: Guid,
    pub start: P2,
    pub end: P2,
}

/// A named, simple closed property boundary in a level's plan. Points exclude the repeated closing corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyLine {
    #[serde(default)]
    pub name: String,
    pub level: Guid,
    pub points: Vec<P2>,
}

/// One plant of a planting area's mix: a planting family's type, and the share of the area's plants that are of it, %.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantShare {
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub share: f64,
}

/// A planting area: a boundary in a level's plan planted with a mix of plants at a density. Its plants are not kept:
/// where each stands is worked out from `seed` ([`crate::site::planting::places`]), and they are drawn and counted from
/// that. Points exclude the repeated closing corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantingArea {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub level: Guid,
    pub boundary: Vec<P2>,
    /// The toposolid its plants stand on; none, they stand `offset` over its level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    /// How far its plants stand over their ground, or over its level, mm.
    #[serde(default)]
    pub offset: f64,
    pub mix: Vec<PlantShare>,
    /// Plants a square metre.
    pub density: f64,
    #[serde(default)]
    pub seed: u64,
}

/// A solid topographic element, Revit's Toposolid: a boundary on a level, a thickness under its top, and a top shaped by
/// elevation points and split lines as a floor's is. `shape`'s points are above the flat top (`level` plus `offset`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Toposolid {
    /// Its type: the layers it is made of, and so how thick it is (`Types::toposolid`).
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    /// Its outline in plan, counter-clockwise; concave fine.
    pub boundary: Vec<P2>,
    /// Holes through it: each a ring in plan inside its boundary, clear of it and of the others, as a floor's openings
    /// are. A closed loop split off it leaves one (`split_toposolid`), and its sketch's inner loops are them. A
    /// sub-division has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    /// How far its flat top is over its level, mm.
    #[serde(default)]
    pub offset: f64,
    /// Points and split lines on its top, a floor's (`Floor::shape`).
    #[serde(default, skip_serializing_if = "Shape::is_empty")]
    pub shape: Shape,
    /// The mm between the contour lines plans draw; 0 for none.
    #[serde(default = "contour_interval")]
    pub interval: f64,
    /// Where its top's model pattern starts, and how far it's turned, degrees: Revit's aligned and rotated pattern.
    #[serde(default, skip_serializing_if = "crate::fills::at_origin")]
    pub pattern_origin: P2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pattern_angle: f64,
    #[serde(default)]
    pub name: String,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The toposolid it is a sub-division of (Revit's Sub-Divide): its `boundary` lies inside its host's, apart from its
    /// host's other sub-divisions; it has no `shape` of its own, its top being its host's raised by `offset` (Revit's
    /// Sub-divide Offset, below it when negative), and its `level` is its host's. Its host is cut under it
    /// ([`crate::site::topo`]); it goes with its host. None, a toposolid of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    /// Its contour labels (Revit's Label Contours): each a line across its contours, an elevation written where it
    /// crosses one. Parts, with ids and GUIDs of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<ContourLabel>,
    /// Smooth Shading: the 3D view shades its top as one smooth surface across its facets, and no view draws its Folding
    /// Lines; off, its facets show, and its folds are Folding Lines where a view shows them. Its own, so one toposolid can
    /// be an earth ramp with its breaks shown and the next smooth ground; a link brings it with the toposolid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
    /// What excavates it (Revit's Excavate): floors, roofs, other toposolids and components whose solids are cut out of
    /// its own, and out of its sub-divisions' ([`crate::site::excavate`]). In no order. A sub-division has none: what cuts
    /// its toposolid cuts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excavated_by: Vec<Guid>,
    /// Those of `excavated_by` that dig it open: the ground over them goes too, from their undersides up to the air, as a
    /// pit is dug. The others cut their own solids out and leave the ground over them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dug_open: Vec<Guid>,
    /// Those of `excavated_by` it is filled under: where one stands over the ground, ground is brought in up to its
    /// underside.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filled_under: Vec<Guid>,
    /// The existing toposolid this proposed one was graded from (Revit's Graded Region): that one is demolished in the
    /// phase this one is made in, and Cut and Fill are worked out between the two ([`crate::site::cutfill`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graded_from: Option<Guid>,
    /// Its bottom's height, mm in the project's z, when it is level instead of following its top: the solid runs from
    /// there up to its top, and where the top comes nearer than its type's thickness the bottom drops to keep that much.
    /// None, the bottom follows the top (or lies level under a variable layer). A sub-division has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_bottom: Option<f64>,
    /// A sub-division drawn as a path: its centreline, its width and how its top falls across
    /// ([`crate::site::path`]). Its `boundary` is worked out from them by the commands that set them, and kept. None, an
    /// area with an outline of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<crate::site::path::PathSpec>,
    /// Curbs along edges of a sub-division's outline (a paved area's; a path's own are its `path`'s).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curbs: Vec<crate::site::path::EdgeCurb>,
    /// A sub-division's top made level at this height, mm in the project's z, in place of following its toposolid's: a
    /// terrace or a pad. The ground over it is taken away and the ground under it filled up to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_top: Option<f64>,
}

fn contour_interval() -> f64 {
    1000.0
}

/// A line across a toposolid's contours, labelling each it crosses with its elevation (Revit's Label Contours). The
/// labels read uphill, their tops towards higher ground, unless `right_reading`, when they read from the view's bottom or
/// right as Revit's do. A part of its toposolid, with an id and a GUID of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContourLabel {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub a: P2,
    pub b: P2,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub right_reading: bool,
}

/// A row of a toposolid type's Contour Display (Revit's): contour lines from `start` to `stop` (mm, the project's z),
/// every `interval` from `start`, or the one at `start` when `single`, drawn in subcategory `sub`; a row not `on` draws
/// none. Where two rows draw a line at one height, the first wins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContourRange {
    pub start: f64,
    pub stop: f64,
    #[serde(default)]
    pub interval: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single: bool,
    #[serde(default)]
    pub sub: ContourSub,
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub on: bool,
}

/// The subcategory of the toposolid's a contour line draws in: Primary Contours or Secondary Contours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContourSub {
    #[default]
    Primary,
    Secondary,
}

impl ContourSub {
    /// Its key among the subcategories (`graphics::SUBCATEGORIES`).
    pub fn key(self) -> &'static str {
        match self {
            ContourSub::Primary => "toposolidprimary",
            ContourSub::Secondary => "toposolidsecondary",
        }
    }

    /// Its key among a toposurface's subcategories.
    pub fn surface_key(self) -> &'static str {
        match self {
            ContourSub::Primary => "toposurfaceprimary",
            ContourSub::Secondary => "toposurfacesecondary",
        }
    }
}

/// A reinforcing bar: a round bar of `diameter` mm bent along `path` (mm: x east, y north, z over `level`), of steel `grade`. It
/// reinforces `host`, a beam, a column, a footing or a floor, and goes with it; a hoop is a bar whose last point is its first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rebar {
    pub level: Guid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    pub path: Vec<[f64; 3]>,
    pub diameter: f64,
    #[serde(default = "default_grade")]
    pub grade: String,
    /// The part of the host's reinforcement it belongs to (`bottom`, `stirrup`, `mesh x`): what `reinforce` made it for, and
    /// replaces when it reinforces the host again. Empty for a bar drawn by hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub layer: String,
}

fn default_grade() -> String {
    crate::rebar::GRADE.into()
}

/// A wall: its location line from `start` to `end`, straight or, turning `arc` degrees, an arc;
/// which line of the wall that is (its `location`); its exterior side to the left of start to end,
/// as Revit's, so walls drawn clockwise face out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wall {
    #[serde(rename = "type")]
    pub type_name: String,
    /// Base level.
    pub level: Guid,
    /// Ends of the location line.
    pub start: P2,
    pub end: P2,
    /// Top constraint: a level, or none for an unconnected wall `height` tall.
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub base_offset: f64,
    /// Revit's Top Offset: with a `top_level`, its top is that level plus this many mm (below it, negative). An unconnected wall
    /// has none: it stands `height` tall.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top_offset: f64,
    /// How far it turns from its start to its end, degrees counter-clockwise: 0 straight, 180 a
    /// half circle bulging to its right.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f64,
    #[serde(default, skip_serializing_if = "is_centre")]
    pub location: Location,
    /// The roof or floor its top follows, from below, instead of its top constraint; and the one its
    /// base stands on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_top: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_base: Option<Guid>,
    /// Whether it bounds rooms (Revit's Room Bounding): on unless turned off, as for a low wall or a balustrade a room
    /// runs past.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub room_bounding: bool,
    /// How this wall measures a room when the project measures rooms by wall; none: follow
    /// [`Model::room_area_default`]. Ignored while the project measures rooms uniformly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_area: Option<WallArea>,
    /// Whether it joins its neighbours at its ends (Revit's Allow Join): on unless turned off, so its corners mitre and
    /// its ends stretch with what they meet; an unjoined wall's ends stay square and follow no one.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub join: bool,
    /// Revit's Cross-Section Slanted, Angle From Vertical: how far its faces lean from upright, degrees, toward its exterior
    /// (its left) positive, its interior negative; 0 upright. It leans about its location line at its base.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slant: f64,
    /// Revit's Edit Profile: a straight, upright wall's shape in elevation in place of the rectangle from its base to its top.
    /// Loops of `[along, up]` mm, along its location line from its start and up from its base; the first is its outline and any
    /// others are holes in it. Empty, the rectangle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<Vec<P2>>,
    /// A curtain wall's edits, apart from its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain: Option<crate::curtain::CurtainEdits>,
    /// The curtain wall and cell it stands in place of a panel in: kept fitted to that, it joins nothing and bounds no room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_of: Option<crate::curtain::PanelOf>,
    /// Its framing members edited by hand ([`crate::framing::edit`]): each by its key, given another size or left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub framing_edits: Vec<crate::framing::edit::MemberEdit>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The components whose voids cut it, as Cut Geometry made them (T23): each one cuts while its family is set to
    /// Cut with Voids When Loaded and a void of it reaches the wall, and is kept, cutting nothing, while it doesn't.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub void_cuts: Vec<Guid>,
    /// The walls, floors, roofs and ceilings that cut it, as Join Geometry made them (T23): each takes its own solids out of
    /// this one's where they meet, and is kept, cutting nothing, after an edit parts them (`Model::warnings` says so).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined_by: Vec<Guid>,
    /// The shape another program drew it in (a Revit wall's own geometry: its corners, its lean, the outline it was edited to, the
    /// holes its doors and windows cut), drawn in 3D in place of its layers while it is the wall it was drawn for
    /// ([`crate::imported`]); once it is edited, or a door in it is, it is drawn from its layers again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
    /// Its sweeps (Revit's Wall Sweep): profile families' cross-sections carried along its faces ([`crate::walls::sweeps`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sweeps: Vec<crate::walls::sweeps::WallSweep>,
    /// Its reveals: grooves the same profile families cut along its faces ([`crate::walls::sweeps::reveals`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reveals: Vec<crate::walls::sweeps::reveals::WallReveal>,
}

/// An element's shape as another program drew it: its triangles in the model's axes, mm, by the material each is in, and the key
/// ([`crate::imported::key`]) of the element it was drawn for. A wall, a floor, a roof, a ceiling and a column may carry one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedShape {
    pub key: u64,
    pub parts: Vec<ImportedPart>,
}

/// The triangles of an imported shape in one material (none: the element's own colour).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedPart {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    pub tris: Arc<Vec<[[f64; 3]; 3]>>,
}

/// The materials an element's imported shape ([`Element::imported`]) is drawn in.
fn shape_materials(e: &Element) -> impl Iterator<Item = &str> {
    e.imported().into_iter().flat_map(|s| s.parts.iter()).map(|p| p.material.as_str()).filter(|m| !m.is_empty())
}

/// The most parts an imported shape has, and the most triangles in all.
pub const MAX_IMPORTED_PARTS: usize = 64;
pub const MAX_IMPORTED_TRIANGLES: usize = 200_000;

/// A room's Limit Offset unless it says: its top 2500 mm over its own level.
pub const ROOM_LIMIT_OFFSET: f64 = 2500.0;
/// Where the level above bounds a new room: its top this far over it (under it, being negative).
pub const ROOM_BELOW_ABOVE: f64 = -300.0;
/// The side of the square an unbounded room covers round its point, mm.
pub const UNBOUNDED_ROOM: f64 = 1000.0;

/// Why a room has no boundary: no loop of walls and separation lines closes round its point, or a room placed before it
/// (this one) has the space it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unbound {
    NotEnclosed,
    Shared(Id),
}

/// The square an unbounded room covers round its point `p`, [`UNBOUNDED_ROOM`] mm a side, counter-clockwise.
pub fn unbounded_square(p: P2) -> Vec<P2> {
    let h = UNBOUNDED_ROOM / 2.0;
    let P2(x, y) = p;
    vec![P2(x - h, y - h), P2(x + h, y - h), P2(x + h, y + h), P2(x - h, y + h)]
}

/// Whether `p` lies in region `g`: inside its outer ring, in none of its islands.
pub fn region_holds(g: &Region, p: P2) -> bool {
    geom::contains(&g.outer, p) && !g.holes.iter().any(|h| geom::contains(h, p))
}

fn room_limit_offset() -> f64 {
    ROOM_LIMIT_OFFSET
}

fn is_room_limit_offset(x: &f64) -> bool {
    *x == ROOM_LIMIT_OFFSET
}

fn is_yes(b: &bool) -> bool {
    *b
}

fn is_default<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

fn is_zero_u32(x: &u32) -> bool {
    *x == 0
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// The default gap between a viewport's turned frame and its title, mm on paper.
pub const TITLE_MARGIN: f64 = 12.0;

/// How many mm wider than its name the line under a viewport's title is by default.
pub const TITLE_RULE_EXTRA: f64 = 10.0;

/// What a viewport title says until it is given a template of its own: its view's name.
pub const DEFAULT_TITLE_TEXT: &str = "{View Name}";

fn is_origin(p: &P2) -> bool {
    *p == P2(0.0, 0.0)
}

fn is_preserve(c: &Colors) -> bool {
    *c == Colors::Preserve
}

fn is_centre(l: &Location) -> bool {
    *l == Location::Centre
}

/// The line of a wall its ends lie on, as Revit's location line: its centre, its core's centre, or
/// a face, of its finish or of its core, on its exterior or its interior side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Location {
    #[default]
    #[serde(alias = "center")]
    Centre,
    #[serde(alias = "core-center")]
    CoreCentre,
    ExteriorFinish,
    InteriorFinish,
    ExteriorCore,
    InteriorCore,
}

impl Location {
    pub const ALL: [Location; 6] = [
        Location::Centre,
        Location::CoreCentre,
        Location::ExteriorFinish,
        Location::InteriorFinish,
        Location::ExteriorCore,
        Location::InteriorCore,
    ];

    /// Its name in commands and files.
    pub fn name(self) -> &'static str {
        match self {
            Location::Centre => "centre",
            Location::CoreCentre => "core-centre",
            Location::ExteriorFinish => "exterior-finish",
            Location::InteriorFinish => "interior-finish",
            Location::ExteriorCore => "exterior-core",
            Location::InteriorCore => "interior-core",
        }
    }

    /// As a menu names it.
    pub fn label(self) -> &'static str {
        match self {
            Location::Centre => ui_msg!("Wall Centreline"),
            Location::CoreCentre => ui_msg!("Core Centreline"),
            Location::ExteriorFinish => ui_msg!("Finish Face: Exterior"),
            Location::InteriorFinish => ui_msg!("Finish Face: Interior"),
            Location::ExteriorCore => ui_msg!("Core Face: Exterior"),
            Location::InteriorCore => ui_msg!("Core Face: Interior"),
        }
    }

    pub fn from_name(name: &str) -> Option<Location> {
        let n = name.trim().to_ascii_lowercase().replace("center", "centre");
        Location::ALL.into_iter().find(|l| l.name() == n)
    }
}

/// What a layer of a wall does: carries it (structure, its core), backs another (substrate),
/// insulates (thermal), seals it (a membrane, which may be as thin as nothing), or finishes a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Function {
    #[default]
    Structure,
    Substrate,
    Thermal,
    Membrane,
    Finish,
}

impl Function {
    /// Every function, as the layer editor lists them.
    pub const ALL: [Function; 5] = [Function::Structure, Function::Substrate, Function::Thermal, Function::Membrane, Function::Finish];
}

/// A layer of a compound type: of a wall, from its exterior in; of a floor, a roof or a ceiling,
/// from its top down. Its material is one of the project's library's, or none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// Its id and GUID, as an element's: given when it's made, kept while it stays where it is in its list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    #[serde(default)]
    pub function: Function,
    #[serde(default)]
    pub material: String,
    pub thickness: f64,
    /// A floor's or a roof's layer that takes up a shaped top's falls (IDEAS MOD-16): its `thickness` where the top is
    /// where it would be without its shape, more or less elsewhere, the layers above it following the top and those below
    /// it the level underside. One a type at most.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub variable: bool,
    /// A structure layer the type's framing members stand in ([`crate::framing::framed_layer`]), where it has several: one a
    /// type at most. None marked, the thickest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub framed: bool,
}

/// Where a layer of a type is variable: its index, and how thick the layers above it and below it are, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variable {
    pub index: usize,
    pub above: f64,
    pub thickness: f64,
    pub below: f64,
}

impl Variable {
    /// The variable layer of `layers`, if one is.
    pub fn of(layers: &[Layer]) -> Option<Variable> {
        let index = layers.iter().position(|l| l.variable)?;
        let sum = |ls: &[Layer]| ls.iter().map(|l| l.thickness).sum::<f64>();
        Some(Variable {
            index,
            above: sum(layers.get(..index)?),
            thickness: layers.get(index)?.thickness,
            below: sum(layers.get(index + 1..)?),
        })
    }

    /// From the top down, mm, where each layer of `layers` starts and the last ends, through `depth` there: the layers
    /// above the variable one from the top, those below it from the bottom, the variable one between.
    pub fn bounds(v: Option<Variable>, layers: &[Layer], depth: f64) -> Vec<f64> {
        let total: f64 = layers.iter().map(|l| l.thickness).sum();
        let mut out = Vec::with_capacity(layers.len() + 1);
        let mut above = 0.0;
        for (k, l) in layers.iter().enumerate() {
            out.push(match v {
                Some(v) if k > v.index => depth - (total - above),
                _ if total > 0.0 && v.is_none() => depth * above / total,
                _ => above,
            });
            above += l.thickness;
        }
        out.push(depth);
        out
    }
}

/// Layers a type may have.
pub const MAX_LAYERS: usize = 32;

/// How see-through the starter library's glass is, percent.
pub const GLASS_TRANSPARENCY: u8 = 70;
/// And its water.
pub const WATER_TRANSPARENCY: u8 = 50;

/// The dark green the starter Grass material's surface pattern is drawn in.
pub const GRASS_PEN: [u8; 3] = [0, 100, 0];

/// A material of the project's library: its colour in shaded views, the patterns its cut shows in plans and sections, and the
/// ones its surfaces show where a plan looks down on a floor or a ceiling plan up at a ceiling: each a foreground over a
/// background, as Revit's. Its parameters are in [`crate::materials`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub color: [u8; 3],
    #[serde(default)]
    pub cut: Pattern,
    #[serde(default)]
    pub surface: Pattern,
    /// The project's fill patterns its cut and its surfaces show, by name, as Revit's materials: over `cut` and `surface`
    /// when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_pattern: Option<String>,
    /// The colours its cut's and its surfaces' foreground patterns are drawn in; none, the drawing's own ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_color: Option<[u8; 3]>,
    /// What its cut and its surfaces show behind their foreground patterns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_background: Option<PatternLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_background: Option<PatternLayer>,
    /// A picture its cut and its surfaces show in plans and sections in place of their patterns, foreground and background: a tile
    /// of it its size in the building, turned and moved as a texture is (of kind `image`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_image: Option<Texture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_image: Option<Texture>,
    /// What its surfaces look like in the 3D view, over its colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<Texture>,
    /// How much of what lies behind its surfaces shows through them in the 3D view, percent: 0 (opaque) to 100.
    #[serde(default, skip_serializing_if = "is_clear")]
    pub transparency: u8,
    /// Its density, kg/m³, which a material takeoff weighs it by; 0, not known (and no mass).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub density: f64,
    /// For a sheet (a membrane, a housewrap), its mass per square metre, kg/m², which a takeoff weighs it by;
    /// 0, not a sheet given so, and its `density` weighs it by its volume.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mass_per_m2: f64,
    /// Its structural grade or strength class (for example "C30/37", "S355", "C24"); none when not specified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    /// Its values of the parameters every material has and of the project parameters for materials, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, serde_json::Value>,
}

/// A pattern behind a material's foreground: one drawn in code, or one of the project's fill patterns (`fill`, over it), in a
/// colour of its own (none, the drawing's ink).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternLayer {
    #[serde(default)]
    pub pattern: Pattern,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
}

fn is_clear(x: &u8) -> bool {
    *x == 0
}

impl Default for Material {
    fn default() -> Material {
        Material {
            color: [200, 200, 200],
            cut: Pattern::None,
            surface: Pattern::None,
            cut_pattern: None,
            surface_pattern: None,
            cut_color: None,
            surface_color: None,
            cut_background: None,
            surface_background: None,
            cut_image: None,
            surface_image: None,
            texture: None,
            transparency: 0,
            density: 0.0,
            mass_per_m2: 0.0,
            grade: None,
            parameters: BTreeMap::new(),
        }
    }
}

/// A drafting pattern, drawn in code: its lines a few pixels apart whatever the scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    #[default]
    None,
    Solid,
    Diagonal,
    Crosshatch,
    Horizontal,
    Vertical,
    Grid,
    Brick,
    Concrete,
    Insulation,
}

impl Pattern {
    pub const ALL: [Pattern; 10] = [
        Pattern::None,
        Pattern::Solid,
        Pattern::Diagonal,
        Pattern::Crosshatch,
        Pattern::Horizontal,
        Pattern::Vertical,
        Pattern::Grid,
        Pattern::Brick,
        Pattern::Concrete,
        Pattern::Insulation,
    ];
}

/// A slab under its top, along `boundary` (counter-clockwise), open through its `openings` (holes
/// inside it, apart): its top at its level, `offset` mm above it; with a slope arrow, from tail to
/// head in plan, the top there and rising `slope` degrees toward the head (falling, negative). It's
/// its type's thickness across its slope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Floor {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub boundary: Vec<P2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slope: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<[P2; 2]>,
    /// Carries load: a structural floor, as Revit's Floor: Structural makes one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub structural: bool,
    /// Open to the sky: a terrace, a paved yard, a deck. Rain falls on it, so stormwater is followed over its top
    /// ([`crate::site::flow`]) and not over the ground under it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exterior: bool,
    /// Where its top's model pattern starts, and how far it's turned, degrees: Revit's aligned and rotated pattern.
    #[serde(default, skip_serializing_if = "crate::fills::at_origin")]
    pub pattern_origin: P2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pattern_angle: f64,
    /// The sketch it was drawn or last edited by: its lines, each a part with an id and a GUID of its own. Empty when it
    /// was made another way (over the walls, from a file); Edit Boundary then starts from its outline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<crate::sketch::SketchLine>,
    /// Points and split lines on its top, which fold it into planes (falls to a drain, a ridge, a valley); none, it's flat
    /// or one slope.
    #[serde(default, skip_serializing_if = "Shape::is_empty")]
    pub shape: Shape,
    /// Its framing type (`types.framing`), whose joists, rims, trimmers and blocking are worked out from it
    /// ([`crate::framing::floor`]); none, it isn't framed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
    /// The way its joists run, degrees from +x; none, square to its outline's longest edge (spanning the short way).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing_angle: Option<f64>,
    /// Its framing members edited by hand ([`crate::framing::edit`]): each by its key, given a mark.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub framing_edits: Vec<crate::framing::edit::MemberEdit>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The walls, floors, roofs and ceilings that cut it, as Join Geometry made them (T23): each takes its own solids out of
    /// this one's where they meet, and is kept, cutting nothing, after an edit parts them (`Model::warnings` says so).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined_by: Vec<Guid>,
    /// Placed components whose authored host voids cut this occurrence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub void_cuts: Vec<Guid>,
    /// The shape another program drew it in ([`ImportedShape`]: a Revit element's own geometry), drawn in 3D in place of its own
    /// while it is the element it was drawn for; once it is edited, it is drawn from its own geometry again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
    /// What makes it a hardscape (paving: a path, a drive, a patio): its category is then `hardscape`, and its type one
    /// of the hardscape types ([`crate::site::hardscape`]). None, a floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardscape: Option<Hardscape>,
}

/// What a hardscape has that a floor has not: the ground it lies on, and the line it was drawn by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hardscape {
    /// The toposolid it lies on: its top is that ground's raised by `lift`, the ground is cut where it lies in it, and
    /// it is laid on the ground again after a command reshapes the ground. None, drawn free as a floor is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Guid>,
    /// Its Offset from Ground, mm: how far its top is over the ground's. 0 without a ground.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub lift: f64,
    /// Drawn by a centreline: the line, and how wide it is. Its outline is worked out from them by the commands that set
    /// them, and kept. Empty and 0, an outline of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub centreline: Vec<P2>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
}

/// A floor's top folded into planes: points raised or lowered on it, and split lines it folds along. Between them it's
/// triangles (`triangulation::constrained`), its outline's and its openings' corners at their height unless a point is
/// there, and neighbours in one plane are one piece (`Model::floor_faces`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<ShapePoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<SplitLine>,
}

impl Shape {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty()
    }

    /// The nearest of its points within `reach` of `q`, where a grip takes hold of one.
    pub fn point_near(&self, q: P2, reach: f64) -> Option<P2> {
        self.points.iter().map(|p| p.at).filter(|p| p.dist(q) <= reach).min_by(|a, b| a.dist(q).total_cmp(&b.dist(q)))
    }

    /// It with its point at `from` dragged to `to`, at the same height, the split lines ending there going with it; the
    /// same shape when no point is at `from`.
    pub fn moved(&self, from: P2, to: P2) -> Shape {
        let mut s = self.clone();
        if !s.points.iter().any(|p| p.at.dist(from) <= TOL) {
            return s;
        }
        let near = |q: P2| q.dist(from) <= TOL;
        for p in s.points.iter_mut().filter(|p| near(p.at)) {
            p.at = to;
        }
        for l in &mut s.lines {
            for end in [&mut l.a, &mut l.b] {
                if near(*end) {
                    *end = to;
                }
            }
        }
        s
    }

    /// It with its point at `at` given height `z`, or with a corner there, a new point at that height.
    pub fn raised(&self, at: P2, z: f64) -> Shape {
        let mut s = self.clone();
        match s.points.iter_mut().find(|p| p.at.dist(at) <= TOL) {
            Some(p) => p.z = z,
            None => s.points.push(ShapePoint { at, z, ..Default::default() }),
        }
        s
    }
}

impl Floor {
    /// What of its shape lies within `reach` of `q`, as Modify Sub Elements picks it: the nearest of its shape's points and
    /// its outline's and openings' corners; else both ends of the nearest edge, a split line's, the outline's or an
    /// opening's; else nothing.
    pub fn shape_pick(&self, q: P2, reach: f64) -> Vec<P2> {
        let rings = || std::iter::once(&self.boundary).chain(&self.openings);
        let corners = self.shape.points.iter().map(|p| p.at).chain(rings().flatten().copied());
        if let Some(c) = corners.filter(|c| c.dist(q) <= reach).min_by(|a, b| a.dist(q).total_cmp(&b.dist(q))) {
            return vec![c];
        }
        let edges = self.shape.lines.iter().map(|l| (l.a, l.b)).chain(rings().flat_map(|r| geom::ring_edges(r)));
        let off = |(a, b): &(P2, P2)| geom::dist_to_segment(q, *a, *b);
        edges.filter(|e| off(e) <= reach).min_by(|x, y| off(x).total_cmp(&off(y))).map_or_else(Vec::new, |(a, b)| vec![a, b])
    }
}

/// A point on a floor's top, `z` mm above (negative, below) where the top would be without its shape. A part, with an id
/// and a GUID of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapePoint {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub at: P2,
    pub z: f64,
}

/// A line a floor's top folds along, from `a` to `b`, each end one of its shape's points or a corner of its outline or an
/// opening. A part, with an id and a GUID of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitLine {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub a: P2,
    pub b: P2,
}

/// A closed solid: its corners, and each face as loops of indices into them, its outline first and then its holes,
/// counter-clockwise seen from outside.
pub type Polyhedron = (Vec<[f64; 3]>, Vec<Vec<Vec<usize>>>);

/// How much a closed solid holds, mm³: by the divergence theorem, each face's loops fanned into triangles, each with the
/// origin a tetrahedron, signed by the way it turns.
pub fn volume((corners, faces): &Polyhedron) -> f64 {
    let at = |i: &usize| corners.get(*i).copied().unwrap_or_default();
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    let six: f64 = faces
        .iter()
        .flatten()
        .filter_map(|l| {
            let first = at(l.first()?);
            Some(l.windows(2).skip(1).map(|w| det(first, at(&w[0]), at(&w[1]))).sum::<f64>())
        })
        .sum();
    six / 6.0
}

/// A planar element's areas, mm²: what its surface measures and what its openings take from it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Areas {
    pub net: f64,
    pub openings: f64,
}

/// What a planar element measures, mm² and mm³: its [`Areas`], its plan projection (`plan`, a
/// floor's or a roof's) and its net volume.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quantities {
    pub areas: Areas,
    pub plan: Option<f64>,
    pub volume: f64,
}

/// A shaped floor's top triangulated: the triangles, each corner lifted to its height, and each triangle's plane.
type ShapeMesh = (crate::triangulation::Triangulation, Vec<[f64; 3]>, Vec<walls::Plane>);

/// The most points a shape has, and the most split lines.
pub const MAX_SHAPE_POINTS: usize = 2_000;
/// The most points a toposolid's top has: a survey's, as Revit's 20,000 (`NativeToposolidMaxPointThreshold`), less room
/// for its boundary's corners within what a triangulation takes ([`crate::triangulation::MAX_CORNERS`]).
pub const MAX_TOPO_POINTS: usize = 19_000;
pub const MAX_SPLIT_LINES: usize = 2_000;
/// The least mm between a toposolid's contour lines, the most levels its contours cut, and the most segments they have.
pub const MIN_CONTOUR_INTERVAL: f64 = 10.0;
pub const MAX_CONTOURS: usize = 1_000;
pub const MAX_CONTOUR_SEGMENTS: usize = 20_000;

/// A ceiling along `boundary` (counter-clockwise), open through its `openings` (holes inside it,
/// apart), its underside `offset` mm above its level, its type's thickness over that.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ceiling {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub boundary: Vec<P2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    pub offset: f64,
    /// The sketch it was drawn or last edited by: its lines, each a part with an id and a GUID of its own. Empty when it
    /// was made another way (over the walls, from a file); Edit Boundary then starts from its outline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<crate::sketch::SketchLine>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The walls, floors, roofs and ceilings that cut it, as Join Geometry made them (T23): each takes its own solids out of
    /// this one's where they meet, and is kept, cutting nothing, after an edit parts them (`Model::warnings` says so).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined_by: Vec<Guid>,
    /// Placed components whose authored host voids cut this occurrence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub void_cuts: Vec<Guid>,
    /// The shape another program drew it in ([`ImportedShape`]: a Revit element's own geometry), drawn in 3D in place of its own
    /// while it is the element it was drawn for; once it is edited, it is drawn from its own geometry again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
}

/// A shaft opening: a hole along `boundary` through the floors, ceilings and roofs it passes
/// through, from `base_offset` above `level` up to `top_level`, or `height` mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shaft {
    pub level: Guid,
    pub boundary: Vec<P2>,
    /// Holes in the shaft, as a floor's openings: the slabs are not cut there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub base_offset: f64,
    /// The sketch it was drawn or last edited by: its lines, each a part with an id and a GUID of its own. Empty when it
    /// was made another way (over the walls, from a file); Edit Boundary then starts from its outline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<crate::sketch::SketchLine>,
}

/// A mass, Revit's conceptual building volume: `boundary` (counter-clockwise) extruded from `base_offset` above `level`
/// up to `top_level`, or `height` mm. Walls, floors and roofs are made from its faces; its floors, one for each level it
/// crosses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mass {
    #[serde(default)]
    pub name: String,
    pub level: Guid,
    pub boundary: Vec<P2>,
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub base_offset: f64,
    /// Its outline at the top, running the same way round as `boundary`. Equal counts pair by index, different counts
    /// by distance along the two outlines. A sloped mass moves its footprint sideways. None stands straight up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<Vec<P2>>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

impl Mass {
    /// Whether its top outline is not its footprint: it is lofted between the two.
    pub fn lofted(&self) -> bool {
        self.top.as_ref().is_some_and(|t| *t != self.boundary)
    }

    /// Its original top outline, counter-clockwise like [`Mass::footprint`], or the footprint when it stands straight up.
    /// The extra corners used to pair a blend belong only to the intermediate sections and the mesh.
    pub fn top_ring(&self) -> Vec<P2> {
        let mut ring = self.top.as_ref().unwrap_or(&self.boundary).clone();
        if geom::area(&self.boundary) < 0.0 {
            ring.reverse();
        }
        ring
    }

    /// Where its top face is: a level, and how far over it.
    pub fn top_face(&self) -> (Guid, f64) {
        self.top_level.map_or((self.level, self.base_offset + self.height), |t| (t, 0.0))
    }

    /// Its footprint, counter-clockwise whichever way round `boundary` was given.
    pub fn footprint(&self) -> Vec<P2> {
        let mut ring = self.boundary.clone();
        if geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        ring
    }
}

/// A door or window in a host wall, centred `offset` mm along it from the wall's start. Of a `family`
/// (a door's or a window's own, its `type` one of that family's) or, with none, of one of the project's
/// door or window types.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub host: Guid,
    pub offset: f64,
    /// Height of its bottom above the wall's base (0 for doors).
    #[serde(default)]
    pub sill: f64,
    #[serde(default)]
    pub mark: String,
    /// Swing (doors) or face (windows) to the wall's other side.
    #[serde(default)]
    pub flip_facing: bool,
    /// Hinge on the other jamb.
    #[serde(default)]
    pub flip_hand: bool,
    /// Revit's Orientation in a slanted wall: Slanted, leaning with the wall; else Vertical (the default), standing upright where
    /// the wall has leant to halfway up it. The wall is cut the same either way. Nothing changes in an upright wall.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slanted: bool,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The curtain wall cell it fills instead of a panel (ТЗ-082): its family takes the cell's clear size, and no panel is
    /// drawn there. Its host is the curtain wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<crate::curtain::PanelCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Room {
    /// Its room type, which says whether it has a floor and a ceiling of its own, of what types and how far from its level.
    #[serde(rename = "type", default = "room_type")]
    pub type_name: String,
    pub level: Guid,
    /// A point inside the room. The boundary is found from the walls around it, so it follows
    /// them when they move.
    pub point: P2,
    pub name: String,
    pub number: String,
    /// What a file from before format 20 holds, a colour of the room's own on plans: `Model::migrate` moves it to a room
    /// type (`RoomType::colour`), so a room of the project has none, and `Model::check` refuses one.
    #[serde(default, skip_serializing)]
    pub colour: Option<[u8; 3]>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// Revit's Base Offset: its bottom, this far above its level (mm).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub base_offset: f64,
    /// Revit's Upper Limit: the level its top is measured from; none, its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_level: Option<Guid>,
    /// Revit's Limit Offset: its top, this far above its upper limit (mm).
    #[serde(default = "room_limit_offset", skip_serializing_if = "is_room_limit_offset")]
    pub limit_offset: f64,
    /// Frozen, it keeps the boundary it had when frozen (`kept`) and the walls are never searched for it again: it keeps its
    /// size whatever the walls do, and a project of many rooms is drawn and scheduled without finding each one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen: bool,
    /// What a frozen room keeps, given it after the command that froze it (`Model::keep_rooms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
    /// The floor made for it, as its type says, which follows its boundary at the walls' faces (`Model::follow_rooms`).
    #[serde(default, skip_serializing_if = "Finish::is_none")]
    pub floor: Finish,
    /// The ceiling made for it, likewise.
    #[serde(default, skip_serializing_if = "Finish::is_none")]
    pub ceiling: Finish,
}

/// The floor or the ceiling a room's type asks for: none made yet (or none asked for), the one that follows the room, or
/// let go (Disconnect), which stays so until it is made again (Regenerate).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    #[default]
    None,
    Connected(Guid),
    Disconnected,
}

impl Finish {
    pub fn is_none(&self) -> bool {
        *self == Finish::None
    }

    /// The element that follows the room, while one does.
    pub fn connected(&self) -> Option<Guid> {
        match self {
            Finish::Connected(g) => Some(*g),
            _ => None,
        }
    }
}

/// Which of a room's finishes: its floor or its ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Floor,
    Ceiling,
}

impl Part {
    pub const BOTH: [Part; 2] = [Part::Floor, Part::Ceiling];

    pub fn name(self) -> &'static str {
        match self {
            Part::Floor => "floor",
            Part::Ceiling => "ceiling",
        }
    }
}

/// The room type a new project has, and the one a room read from a file without one is of: no floor, no ceiling.
pub const ROOM_TYPE: &str = "Standard";

fn room_type() -> String {
    ROOM_TYPE.into()
}

impl Room {
    /// A room at `point` on `level`, its height Revit's unless it says (up to [`ROOM_LIMIT_OFFSET`] over its level), not
    /// frozen.
    pub fn new(level: Guid, point: P2, name: impl Into<String>, number: impl Into<String>) -> Room {
        Room {
            type_name: ROOM_TYPE.into(),
            level,
            point,
            name: name.into(),
            number: number.into(),
            colour: None,
            params: BTreeMap::new(),
            base_offset: 0.0,
            top_level: None,
            limit_offset: ROOM_LIMIT_OFFSET,
            frozen: false,
            kept: None,
            floor: Finish::None,
            ceiling: Finish::None,
        }
    }

    /// Its floor or its ceiling.
    pub fn finish(&self, part: Part) -> Finish {
        match part {
            Part::Floor => self.floor,
            Part::Ceiling => self.ceiling,
        }
    }

    pub fn finish_mut(&mut self, part: Part) -> &mut Finish {
        match part {
            Part::Floor => &mut self.floor,
            Part::Ceiling => &mut self.ceiling,
        }
    }
}

/// A frozen room's boundary, measured every way the project may measure rooms (`room_area`): at the centre lines, at the
/// finish faces, and with each wall's own measurement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre: Option<Region>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Region>,
    /// The boundary with each wall's own measurement, taken when the room was frozen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each_wall: Option<Region>,
}

impl Kept {
    pub fn at(&self, at: RoomArea) -> Option<&Region> {
        match at {
            RoomArea::Centre => self.centre.as_ref(),
            RoomArea::Finish => self.finish.as_ref(),
            RoomArea::Wall => self.each_wall.as_ref(),
        }
    }

    /// Each of its rings moved by `f`; a mirror image turned back counter-clockwise, its holes clockwise.
    pub fn map(&mut self, f: impl Fn(P2) -> P2) {
        for g in self.centre.iter_mut().chain(self.finish.iter_mut()).chain(self.each_wall.iter_mut()) {
            g.outer.iter_mut().for_each(|q| *q = f(*q));
            if geom::area(&g.outer) < 0.0 {
                g.outer.reverse();
            }
            for h in &mut g.holes {
                h.iter_mut().for_each(|q| *q = f(*q));
                if geom::area(h) > 0.0 {
                    h.reverse();
                }
            }
        }
    }
}

/// Which of an element's lines a dimension measures to: a wall's centre line, its face on the
/// left or the right of its start-to-end direction, or its start or end; a column's centre line
/// along its angle, the line across it, its faces or its end caps; a door's or a window's centre,
/// or its jamb toward its wall's start or end. A grid has only its line. A component has its family's reference planes: its
/// centre lines, along and across it, and the others by GUID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    #[default]
    #[serde(alias = "center")]
    Centre,
    /// A column's centre line square to its angle: the one across it. New in file format 18.
    Across,
    Left,
    Right,
    Start,
    End,
    /// A stair's edge seen in plan, by its place in [`crate::stairs::reference_edges`]: a run's side or end, a riser, a
    /// landing's edge.
    Edge(u32),
    /// A component's reference plane, by its GUID in the component's family: one that stands upright and is a reference
    /// ([`Model::component_reference_lines`]). Its datums are its `Centre` (Center (Front/Back)) and `Across` (Center
    /// (Left/Right)), as a column's centre lines are. New in file format 21.
    Plane(Guid),
    /// The top and the bottom of what a section or an elevation sees edge on: a floor's or a ceiling's faces, a wall's top
    /// and base, a door's or a window's head and sill, a column's top and base. Only a section's or an elevation's
    /// dimension measures to them ([`crate::drawing_plane::reference`]). New in file format 21.
    Top,
    Bottom,
    /// A wall's structural core's face on its left (its exterior side) or its right: Revit's Faces of core. A wall whose type
    /// has no structure layer has no core, so its finish face is measured. New in file format 22.
    #[serde(rename = "core-left")]
    CoreLeft,
    #[serde(rename = "core-right")]
    CoreRight,
    /// The line half way through a wall's core: Revit's Center of core; the wall's centre line where it has no core. New in
    /// file format 22.
    #[serde(rename = "core-centre", alias = "core-center")]
    CoreCentre,
    /// The boundary on the exterior (left) side of a wall's layer, by the layer's GUID in the wall's type: the exterior face of
    /// its studs, say. New in file format 22.
    Layer(Guid),
    /// The boundary on the interior (right) side of a wall's layer, by its GUID: what a flipped wall's `layer` becomes. New in
    /// file format 22.
    #[serde(rename = "layer-inside")]
    LayerInside(Guid),
}

impl Face {
    /// The same line of a mirrored wall, which runs back the other way: its start and end swap
    /// (a door's or a window's jambs too), its exterior and interior faces stay its left and right.
    pub fn mirrored(self) -> Face {
        match self {
            Face::Start => Face::End,
            Face::End => Face::Start,
            other => other,
        }
    }

    /// The same line of a flipped wall, which runs the other way about the same line: its left and
    /// right swap, and its start and end.
    pub fn flipped(self) -> Face {
        match self {
            Face::Left => Face::Right,
            Face::Right => Face::Left,
            Face::CoreLeft => Face::CoreRight,
            Face::CoreRight => Face::CoreLeft,
            Face::Layer(g) => Face::LayerInside(g),
            Face::LayerInside(g) => Face::Layer(g),
            other => other.mirrored(),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Face::Centre => "centre line",
            Face::Across => "across line",
            Face::Left => "left face",
            Face::Right => "right face",
            Face::Start => "start",
            Face::End => "end",
            Face::Edge(_) => "edge",
            Face::Plane(_) => "reference plane",
            Face::Top => "top",
            Face::Bottom => "bottom",
            Face::CoreLeft => "left core face",
            Face::CoreRight => "right core face",
            Face::CoreCentre => "core centre line",
            Face::Layer(_) => "layer's exterior face",
            Face::LayerInside(_) => "layer's interior face",
        }
    }

    /// Whether it is one of a wall's lines across its thickness that only a wall has: its core's faces and centre line, and
    /// its layers' boundaries.
    pub fn of_layers(self) -> bool {
        matches!(self, Face::CoreLeft | Face::CoreRight | Face::CoreCentre | Face::Layer(_) | Face::LayerInside(_))
    }
}

/// A line a dimension measures to, or with `point`, its midpoint or an end: a wall's centre line's end, a face's
/// corner, a detail line's or a grid's end, a jamb's end at either face of its wall. With `link`, an element of a linked
/// model's: `id` is its GUID in the linked file, which never changes, and `link` the link, this project's element; it is
/// measured in the link's model and placed as the link stands ([`Model::link_map`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub id: Guid,
    #[serde(default)]
    pub face: Face,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<End>,
    /// The link whose model `id` is an element of. New in file format 21.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Guid>,
}

impl Reference {
    /// Element `id`'s line `face`.
    pub fn line(id: Guid, face: Face) -> Reference {
        Reference { id, face, point: None, link: None }
    }

    /// The same reference, as the linked model it names an element of sees it: without its `link`.
    pub fn own(self) -> Reference {
        Reference { link: None, ..self }
    }

    /// The element of this project it points at: its own, or for a linked model's, its link.
    pub fn target(&self) -> Guid {
        self.link.unwrap_or(self.id)
    }

    /// The same of a mirrored element, which runs back the other way ([`Face::mirrored`]): the end of a line along it
    /// swaps, and a line across it (a wall's end, any of an `opening`'s lines) still runs from its inside to its outside.
    pub fn mirrored(self, opening: bool) -> Reference {
        let along = !opening && matches!(self.face, Face::Centre | Face::Left | Face::Right);
        Reference { face: self.face.mirrored(), point: self.point.map(|p| if along { p.other() } else { p }), ..self }
    }

    /// The same of a mirrored column, which Mirror turns by its reflection (its angle's direction reflected, not run back
    /// the other way as a wall's is): its left and right faces swap, and the end of a line across it (`across`, a cap) swaps.
    pub fn mirrored_column(self) -> Reference {
        let face = match self.face {
            Face::Left => Face::Right,
            Face::Right => Face::Left,
            other => other,
        };
        let across = matches!(self.face, Face::Across | Face::Start | Face::End);
        Reference { face, point: self.point.map(|p| if across { p.other() } else { p }), ..self }
    }
}

/// A named point on a dimension reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Start,
    End,
    Midpoint,
}

impl End {
    pub fn other(self) -> End {
        match self {
            End::Start => End::End,
            End::End => End::Start,
            End::Midpoint => End::Midpoint,
        }
    }
}

/// How far a point, `from`, stands from a line `toward` it (a unit vector): see [`Model::clearances`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clearance {
    pub from: P2,
    pub toward: P2,
    pub distance: f64,
    pub to: Reference,
}

/// The nearest of `lines` from `at` going `toward` (a unit vector), as far as each runs; a line `at` stands on is no
/// distance away, so the next one counts.
fn nearest(lines: &[(Reference, Line)], at: P2, toward: P2) -> Option<Clearance> {
    lines
        .iter()
        .filter_map(|&(to, (a, b))| {
            let hit = geom::line_intersection(at, at + toward, a, b)?;
            let distance = (hit - at).dot(toward);
            (distance > TOL && geom::dist_to_segment(hit, a, b) <= 1e-6).then_some(Clearance { from: at, toward, distance, to })
        })
        .min_by(|x, y| x.distance.total_cmp(&y.distance))
}

/// A dimension in a level's plan. Aligned: the distances between parallel references, along a
/// line through `at` across them; between points, along the line through the first two; lines and points, square to the
/// lines. Linear: the same, its line horizontal or vertical as `orient` says (its lines square to it). Angular: the angle between two references that meet, on the
/// side of `at`, its arc through `at`. Radial: a round element's radius, its line toward `at`; diameter, across it through
/// its centre. Arc length: how long an arc is along it, its line an arc through `at` round the same centre. It
/// measures the model as it is, so it follows what it measures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dimension {
    pub level: Guid,
    /// The plan view of `level` it is in, when not the level's own plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Guid>,
    /// In its plan's reflected ceiling plan rather than its floor plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
    #[serde(default)]
    pub kind: DimKind,
    /// A linear dimension's: which way its line runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orient: Option<Orient>,
    pub refs: Vec<Reference>,
    pub at: P2,
    /// Its dimension type (`crate::dims`): how it draws and letters its numbers.
    #[serde(rename = "type", default)]
    pub type_name: String,
    /// Before and after each number, as Revit's Prefix and Suffix.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    /// Over and under its numbers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub above: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub below: String,
    /// What shows instead of each number, as Revit's Replace With Text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replace: String,
    /// Its segments show its type's equality text (EQ) instead of their lengths.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub equality: bool,
    /// Text of single segments' own, over the dimension's (Revit's Dimension Text on one segment).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<SegmentText>,
    /// Its segments are kept equal: what it measures to between its first and last moves to keep them so (`crate::constraints`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub equal: bool,
    /// Its segments locked at a length: what it measures to moves together to keep them so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<Lock>,
    /// The lock Align left: two references kept on one line (its one segment locked at 0), drawn on screen as a padlock where
    /// they meet and never on paper.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alignment: bool,
}

/// A dimension in a 3D view, as Revit's aligned dimension there: the distance between two points of the model, or square
/// from one to an edge (between two parallel edges, how far apart they are), its line through `at` (what it measures moved
/// square off it), drawn in `view` and on a sheet that holds the view (`crate::dims3d`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dimension3D {
    /// The 3D view that holds it.
    pub view: Guid,
    pub refs: [Ref3; 2],
    /// A point its line passes through, [x, y, z] mm.
    pub at: [f64; 3],
    /// Its dimension type (`crate::dims`), as a plan's dimensions have: how it draws and letters its number.
    #[serde(rename = "type", default)]
    pub type_name: String,
}

/// What a dimension in a 3D view measures to: a point of the model, [x, y, z] mm; on an edge, the edge's two ends too, which
/// it measures square to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ref3 {
    pub at: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<[[f64; 3]; 2]>,
}

/// A dimension's segment `segment` (counted as its values are) kept at `length` mm, Revit's padlock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub segment: usize,
    pub length: f64,
}

/// One segment's own text: what it shows in place of the dimension's where it says something. `segment` counts its numbers
/// as [`Model::dimension_labels`] gives them, from 0: west to east, or south to north.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentText {
    pub segment: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub above: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub below: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replace: String,
}

impl SegmentText {
    /// Its texts by name, as the dimension's are.
    pub fn fields(&self) -> [(&'static str, &String); 5] {
        [("prefix", &self.prefix), ("suffix", &self.suffix), ("above", &self.above), ("below", &self.below), ("replace", &self.replace)]
    }

    pub fn is_empty(&self) -> bool {
        self.fields().iter().all(|(_, t)| t.is_empty())
    }
}

impl Dimension {
    /// Segment `i`'s text `field` (prefix, suffix, above, below or replace): its own, else the dimension's.
    pub fn text(&self, i: usize, field: &str) -> &str {
        let own =
            self.texts.iter().find(|t| t.segment == i).and_then(|t| t.fields().into_iter().find(|(n, _)| *n == field)).map(|(_, t)| t);
        let whole = match field {
            "prefix" => &self.prefix,
            "suffix" => &self.suffix,
            "above" => &self.above,
            "below" => &self.below,
            _ => &self.replace,
        };
        own.filter(|t| !t.is_empty()).unwrap_or(whole)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimKind {
    #[default]
    Aligned,
    Linear,
    Angular,
    Radial,
    /// Across a round element, through its centre.
    Diameter,
    /// Along an arc: a curved wall's centre line or face, or a detail line's arc.
    ArcLength,
}

/// Which way a linear dimension's line runs: horizontal, measuring east and west, or vertical, north and south.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orient {
    Horizontal,
    Vertical,
}

impl Orient {
    /// The way it measures.
    pub fn along(self) -> P2 {
        match self {
            Orient::Horizontal => P2(1.0, 0.0),
            Orient::Vertical => P2(0.0, 1.0),
        }
    }

    /// How a dimension between `points` placed at `at` runs, as Archicad's and AutoCAD's do: past the points' east or
    /// west, vertical; past their north or south, horizontal; among them, aligned (None). Where they span no width, it
    /// can't be horizontal, nor vertical where they span no height.
    pub fn follow(points: &[P2], at: P2) -> Option<Orient> {
        let (lo, hi) = points.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
            (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
        });
        let (wide, tall) = (hi.0 - lo.0 > TOL, hi.1 - lo.1 > TOL);
        let (beside, over) = (at.0 < lo.0 || at.0 > hi.0, at.1 < lo.1 || at.1 > hi.1);
        match (wide, tall) {
            (true, false) => Some(Orient::Horizontal),
            (false, true) => Some(Orient::Vertical),
            _ if beside && !over => Some(Orient::Vertical),
            _ if over && !beside => Some(Orient::Horizontal),
            // Off a corner: the way it is farther out.
            _ if beside && over => {
                let dx = (lo.0 - at.0).max(at.0 - hi.0);
                let dy = (lo.1 - at.1).max(at.1 - hi.1);
                Some(if dx > dy { Orient::Vertical } else { Orient::Horizontal })
            }
            _ => None,
        }
    }
}

/// A text note in a view: a level's plan, a section, an elevation or a sheet. `at` is the top left
/// of its first line, in the view's own terms; lettered as its text type says (`crate::text`); turned
/// `angle` degrees counter-clockwise; with a leader to `leader`, straight, in two segments or curved as
/// `leader_kind` says. With `override_format`, its `runs`
/// make parts of it bold, italic or underlined, or not, whatever its type says; they stay when its type
/// changes. `size` is a note's from before text types, which a file's reading gives a type of that size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub view: Guid,
    /// In its plan's reflected ceiling plan rather than its floor plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
    pub at: P2,
    pub text: String,
    #[serde(rename = "type", default)]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default)]
    pub angle: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leader: Option<P2>,
    #[serde(default, skip_serializing_if = "LeaderKind::is_straight")]
    pub leader_kind: LeaderKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub override_format: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<crate::text::Run>,
}

/// An annotation family placed in a view: its type's symbols, in the family's millimetres, with the instance's values.
/// `view` is a sheet or a flat view (a plan, a ceiling plan, a section, an elevation or a detail view); `at` is in that
/// view's own terms: paper mm on a sheet, plan mm in a plan, along and up in a section or an elevation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    pub view: Guid,
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub at: P2,
    #[serde(default)]
    pub angle: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// Its place in its view's draw order among detail elements (`arrange`): higher draws over lower; 0, as placed.
    #[serde(default, skip_serializing_if = "crate::model::is_zero_order")]
    pub order: i32,
    /// A line-based detail item's second point: it runs from `at` to here, its family's `Length` the distance and its
    /// direction the line's (its `angle` stays 0). None for every other annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<P2>,
}

/// The shortest a line-based detail item may run between its two points, mm.
pub const MIN_DETAIL_LENGTH: f64 = 1.0;

impl Annotation {
    /// How long a line-based detail item runs, mm: the distance between its points; none for one placed by a point.
    pub fn length(&self) -> Option<f64> {
        self.end.map(|e| (e.0 - self.at.0).hypot(e.1 - self.at.1))
    }

    /// The degrees it is turned by, counter-clockwise: a line-based one's, its line's direction; another's, its `angle`.
    pub fn turn(&self) -> f64 {
        match self.end {
            Some(e) => (e.1 - self.at.1).atan2(e.0 - self.at.0).to_degrees(),
            None => self.angle,
        }
    }

    /// Its instance values as its family reads them: its own, and a line-based one's `Length`, the distance between its
    /// points, which is never stored.
    pub fn given(&self) -> std::borrow::Cow<'_, BTreeMap<String, serde_json::Value>> {
        match self.length() {
            Some(l) => {
                let mut p = self.params.clone();
                p.insert(crate::family::options::LENGTH.into(), serde_json::json!(l));
                std::borrow::Cow::Owned(p)
            }
            None => std::borrow::Cow::Borrowed(&self.params),
        }
    }
}

/// Whether a draw order is the one an element is placed with, and left out of a file.
pub fn is_zero_order(order: &i32) -> bool {
    *order == 0
}

/// How a note's leader reaches the point it names: straight from the note's side, in two segments (a shoulder level
/// with the note, its lettering's height long, then to the point), or as an arc bowing from that shoulder's corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderKind {
    #[default]
    Straight,
    TwoSegment,
    Curved,
}

impl LeaderKind {
    /// Its name in a command or a file.
    pub fn name(self) -> &'static str {
        match self {
            LeaderKind::Straight => "straight",
            LeaderKind::TwoSegment => "two_segment",
            LeaderKind::Curved => "curved",
        }
    }

    /// Whether it is left out of a file: straight, the default.
    fn is_straight(&self) -> bool {
        *self == LeaderKind::Straight
    }
}

/// A scan placed: the project's `cloud`, its middle at `at` in plan and `offset` mm over `level`, turned `angle` degrees
/// (counter-clockwise) about its middle. It holds no `params`: phases and paint don't reach it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointCloud {
    pub cloud: String,
    pub level: Guid,
    pub at: P2,
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub angle: f64,
    /// How much of what lies behind it shows through its points in the 3D view, percent: 0 (opaque) to 100. A view's own
    /// transparency for it (Visibility/Graphics) counts too, the more of the two.
    #[serde(default, skip_serializing_if = "is_clear")]
    pub transparency: u8,
    /// Whether any view shows it: off, no view draws it and nothing snaps to it, until it is on again.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub visible: bool,
}

/// A CAD drawing placed, Revit's import: the project's `cad`, its point `origin` (in its own units) on `at` on `level`, each of
/// its units `scale` mm, turned `angle` degrees (counter-clockwise) about `at`. With a `view`, only that plan shows it (Revit's
/// Current view only); without, every plan of its level does. `hidden` are layers it doesn't show in any view, and `colors`
/// says how it draws its colours. It holds no `params`: phases and paint don't reach it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CadImport {
    pub cad: String,
    pub level: Guid,
    pub at: P2,
    #[serde(default, skip_serializing_if = "is_origin")]
    pub origin: P2,
    pub scale: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Guid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "is_preserve")]
    pub colors: Colors,
}

/// A picture placed in a plan, as Revit's Insert > Image (and Link Image, with `path`), or a PDF's page as one, as Revit's
/// Insert > PDF: the project's `picture` (one of
/// `Model::images`) with its middle on `at` on `level`, `width` mm across and as tall as its pixels say. With a `view`, only
/// that plan shows it; without, every plan of its level does. It is drawn under the model, as a CAD import is. Linked, it
/// keeps the file it came from, which `reload_image` reads again; the project holds the picture, so it opens without it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedImage {
    pub picture: String,
    pub level: Guid,
    pub at: P2,
    pub width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The page of the PDF it is, from 1, when it's one: `reload_image` draws that page again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Drawn over the model rather than under it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub front: bool,
    /// Mirrored left to right, and top to bottom: what `mirror` about an upright or a level line makes of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_x: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_y: bool,
    /// A PDF's page snapped to: its lines' and shapes' edges, their ends and middles, as a CAD import's (`snap.rs`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub snaps: bool,
}

/// The widest an image placed may be, mm: 10 km.
pub const MAX_IMAGE_WIDTH: f64 = 1e7;

impl PlacedImage {
    /// Its PDF page's size on paper, mm, when it is one the project holds as a drawing.
    pub fn paper(&self, m: &Model) -> Option<[f64; 2]> {
        let d = m.pdfs.get(&self.picture)?.drawing();
        Some([d.size[0] * 25.4 / 72.0, d.size[1] * 25.4 / 72.0])
    }

    /// How tall it stands, mm: its width over its paper's aspect when it's a PDF's page (exact, so a drawing to scale lies
    /// true), else its picture's; none where the project doesn't hold its picture.
    pub fn height(&self, m: &Model) -> Option<f64> {
        let (w, h) = m.images.get(&self.picture)?.size();
        if let Some([pw, ph]) = m.pdfs.get(&self.picture).map(|d| d.drawing().size)
            && pw > 0.0
            && ph > 0.0
        {
            return Some(self.width * ph / pw);
        }
        (w > 0).then(|| self.width * h as f64 / w as f64)
    }

    /// Its corners, lower left and upper right, in plan.
    pub fn bounds(&self, m: &Model) -> Option<[P2; 2]> {
        let h = self.height(m)?;
        Some([P2(self.at.0 - self.width / 2.0, self.at.1 - h / 2.0), P2(self.at.0 + self.width / 2.0, self.at.1 + h / 2.0)])
    }
}

/// Where a placed drawing's point `p`, in its own units, is in plan, mm.
pub fn cad_place(ci: &CadImport) -> impl Fn(P2) -> P2 + use<> {
    let (sin, cos) = ci.angle.to_radians().sin_cos();
    let (at, origin, k) = (ci.at, ci.origin, ci.scale);
    move |p: P2| {
        let (x, y) = ((p.0 - origin.0) * k, (p.1 - origin.1) * k);
        P2(at.0 + x * cos - y * sin, at.1 + x * sin + y * cos)
    }
}

/// The point of a placed drawing, in its own units, at `q` in plan: [`cad_place`] undone.
pub fn cad_unplace(ci: &CadImport, q: P2) -> P2 {
    let (sin, cos) = ci.angle.to_radians().sin_cos();
    let (x, y) = (q.0 - ci.at.0, q.1 - ci.at.1);
    P2(ci.origin.0 + (x * cos + y * sin) / ci.scale, ci.origin.1 + (-x * sin + y * cos) / ci.scale)
}

/// The most layers an import may hide, and a drawing's mm to its unit at most and at least.
pub const MAX_HIDDEN: usize = 10_000;
pub const CAD_SCALE: std::ops::RangeInclusive<f64> = 1e-6..=1e7;

/// A spot elevation in a view: in a level's plan, the height of the top of `host` at `at`; in a
/// section or an elevation, of its point `at`, along and up. With `slope`, a spot slope: in a plan, how steeply the top of
/// `host` (a floor or a roof) falls at `at`, and which way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub view: Guid,
    /// In its plan's reflected ceiling plan rather than its floor plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
    pub at: P2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slope: bool,
    /// A spot coordinate: in a plan, the north and east of `at`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coordinate: bool,
    /// What it measures from: the Project Base Point or the Survey Point. A spot coordinate's type says, and this picks the
    /// type one from before types takes.
    #[serde(default, skip_serializing_if = "crate::coordinates::Origin::is_default")]
    pub origin: crate::coordinates::Origin,
    /// Its type: a spot coordinate's (`spots`) when `coordinate`, else a spot elevation's (`elevation_types`).
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// A spot coordinate's leader, from its point to `end`, and the shoulder its text stands on.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub leader: bool,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub shoulder: bool,
    /// Where its leader ends: else up and to the right of the point, 8 mm on paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<P2>,
}

impl Spot {
    /// A spot elevation in `view` at `at`, as a command makes one before it says more.
    pub fn new(view: Guid, at: P2) -> Spot {
        Spot {
            view,
            ceiling: false,
            at,
            host: None,
            slope: false,
            coordinate: false,
            origin: Default::default(),
            type_name: None,
            leader: true,
            shoulder: true,
            end: None,
        }
    }
}

/// A north arrow anchored in a plan. Its direction comes from the active project location.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NorthArrow {
    pub view: Guid,
    pub at: P2,
}

/// Another project shown in this one, a reference that can't be edited: Revit's linked model. The file stays where it is;
/// what it holds is read when the link is made, and again by `reload`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub name: String,
    /// The `.bimc` (or earlier `.bimcraft`) or `.ifc` it reads, as it was given: a relative one is relative to this project's file.
    pub path: String,
    /// Where its origin stands in this project, and how far it is turned about it, degrees. Its levels stand at their own
    /// elevations. By base points or shared coordinates, both are worked out each time it is drawn (`link::placement`).
    pub at: P2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// How it is placed: by hand (`at`, `angle`), base point on base point, or by shared coordinates.
    #[serde(default, skip_serializing_if = "crate::link::By::is_default")]
    pub by: crate::link::By,
    /// By shared coordinates, which of its locations it stands at: its active one where none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// By hand, how far it is raised, mm: where Reset Coordinates pinned one that stood higher by its coordinates.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub raised: f64,
    /// By base points or shared coordinates, where it stood when last worked out with its file loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<Placed>,
    /// Unloaded, as Manage Links unloads it: it stays where it stands and draws nothing, and opening the project doesn't
    /// read its file. `reload` loads it again. An older version leaves it out of a file and loads the link.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unloaded: bool,
}

/// Where a link stood when it was last worked out with its file loaded: its origin in plan, its turn, degrees, and how far it
/// is raised, mm. A link placed by base points or shared coordinates keeps it, so it can be pinned there with its file gone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    pub at: P2,
    pub angle: f64,
    pub raised: f64,
}

/// A schedule view: the elements of category `of` in rows, as the `schedule` command lists them:
/// its `fields` (its category's unless it chooses), of the elements its `filters` keep, sorted by
/// its `sort` fields (by its first unless it says) and, `grouped`, a row for each set of their values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub name: String,
    pub of: String,
    /// The schedule of category `of` every project has (`schedule::VIEWS`), once it has been made the project's own:
    /// renamed, or given fields, filters or a sort. Kept so a renamed built-in schedule stays its category's, and the
    /// browser lists it once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub standard: bool,
    /// A multi-category schedule's categories (`schedule::MULTI`): none, every built one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<crate::schedule::Field>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<crate::schedule::Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<crate::schedule::Sort>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grouped: bool,
    /// Its totals row left out, where its groups' own totals (`Sort::footer`) are what it is read for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_grand_total: bool,
    /// A material takeoff's view: what it counts and how it groups it, where `of` is `takeoff`. Its rows are
    /// worked out from the model each time it is drawn (`crate::takeoff`), so an edit changes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeoff: Option<crate::takeoff::Takeoff>,
    /// The text type its title, headings and cells are lettered in; the built-in single-stroke lettering without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    /// The pen its frame, rules and borders draw in; each rule's standard pen without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_pen: Option<crate::pen::Pen>,
    /// A line style of the project's drawing its frame, rules and borders; a rule's own `line_style` wins, and without
    /// either the legacy `border_pen` and standard rule pens apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_line_style: Option<String>,
    /// How wide its frame, rules and borders draw on paper, mm; over `border_pen` and the standard pens when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_weight_mm: Option<f64>,
    /// Whether a cell whose value is zero is left empty, as a parameter with no value is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_zero: bool,
    /// How its table is dressed: zone lettering and fills, title, row heights, padding, striping and lines.
    #[serde(default, skip_serializing_if = "crate::schedule::Appearance::is_empty")]
    pub appearance: crate::schedule::Appearance,
    /// Conditional cell formats, in order: a rule matching a field's value colours that field's cell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditional: Vec<crate::schedule::ConditionalFormat>,
    /// The word left of the summed fields in the totals row; the language's "Total" without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_label: Option<String>,
    /// A Graphic Schedule's content: a table of door or window types with their elevations, where `of` is `door` or
    /// `window`. It is a schedule view like any other: listed in the Project Browser and placed on a sheet with `place`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphic: Option<crate::table::GraphicSchedule>,
}

impl Schedule {
    /// The category it's of, as elements name theirs: `room`.
    pub fn category(&self) -> String {
        crate::commands::category(&self.of)
    }

    /// Whether this schedule view is a Graphic Schedule.
    pub fn is_graphic(&self) -> bool {
        self.graphic.is_some()
    }
}

/// A plan view of a level besides the level's own, as Revit's Duplicate View makes one: it looks at the same model through
/// its own view range, crop and graphics, and holds annotation of its own (a dimension, a tag, a note or a spot elevation says
/// which view it is in). A dependent view, `parent` set, follows its parent's view range and graphics (and so its scale and
/// detail) and has a crop of its own; it shows its parent's annotation as well as its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanView {
    pub level: Guid,
    pub name: String,
    /// The level's own plan, made an element when it is renamed: a dependent view of the level that shows its annotation,
    /// with a name of its own. `plan_views` leaves it out, so the browser lists it once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub primary: bool,
    /// A primary plan's kind: the level's reflected ceiling plan rather than its floor plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
    #[serde(default)]
    pub view_range: ViewRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[P2; 2]>,
    /// Whether its crop region is drawn over it, its grips with it (Revit's Crop Region Visible): shown unless turned off.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub crop_visible: bool,
    /// What of its annotation shows past its crop region, or whatever the region cuts; none, as its kind of view has it
    /// ([`crate::annotation_crop`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_crop: Option<crate::annotation_crop::AnnotationCrop>,
    /// What it hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Guid>,
    /// Whether its plan shows what the default 3D view's section box keeps, while it's on: the box's heights as its view
    /// range and its sides as its crop.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub section_box: bool,
    /// What it shows under it, as Archicad's Trace & Reference ([`crate::underlay`]): kept while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<crate::underlay::Underlay>,
    /// The scope box it is cropped to ([`crate::scope_box`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<Guid>,
    /// The area set it shows, which makes it an area plan ([`crate::areas`]): its level's areas and area lines of that set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_set: Option<String>,
}

/// A detail view: a fragment of a plan, section or elevation, drawn larger at its own scale, with annotation of its own.
/// Its `region` is in the parent view's coordinates: the south-west and north-east corners in a plan, or its distance along
/// the parent line from its start and its height in a section or an elevation. The fragment follows the model: annotation
/// on it is kept in the parent's coordinates and is drawn at this view's scale.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetailView {
    pub name: String,
    /// The view this is a fragment of.
    pub parent: Guid,
    /// The fragment, in the parent's coordinates, mm: its south-west and north-east corners in a plan, or its start along
    /// the line and its bottom, and its end and its top, in a section or an elevation.
    pub region: [P2; 2],
    /// The ends of its levels' lines it draws otherwise than their types say ([`crate::level_heads`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_heads: crate::level_heads::LevelHeads,
    /// The paper it stands for, 1 : `scale`.
    pub scale: f64,
    /// Its number on callouts and on its title (`У-03`), kept apart from its name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub number: String,
    /// Where its mark stands in the parent's coordinates; none, just outside the fragment's north-east corner. The leader
    /// runs from the mark to the fragment's boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<P2>,
    /// The view its mark opens instead of a fragment of its parent: a drafting view it refers to (Revit's Reference Other
    /// View). Such a callout is a mark only, with no drawing of its own; its name and number are the target's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Guid>,
    /// What it hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    /// What of its annotation shows past its region; none, as its kind of view has it ([`crate::annotation_crop`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_crop: Option<crate::annotation_crop::AnnotationCrop>,
}

/// A drafting view: a sheet of drawing of the project's own, in its own 2D coordinates (mm at 1 : 1), showing no model. Its
/// annotation (lines, filled regions, notes, dimensions, detail groups) points at it as it would at a plan, a section or a
/// callout; it goes on a sheet and prints as they do. A view a modelling detail hasn't yet replaced: `replace_view` puts a
/// callout in its place on the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftingView {
    pub name: String,
    /// The paper it stands for, 1 : `scale`; its coordinates are mm at 1 : 1.
    pub scale: f64,
    /// What it shows, mm in its own coordinates: its south-west and north-east corners. None: everything drawn, with a margin
    /// ([`crate::render::drafting_extent`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[P2; 2]>,
    /// Its number for reference callouts and its title (`DR-01`), kept apart from its name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub number: String,
    /// What it hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
}

impl DraftingView {
    /// The middle of what it shows, in its own coordinates: what a canvas opens on.
    pub fn middle(&self) -> P2 {
        match self.crop {
            Some([a, b]) => (a + b) * 0.5,
            None => P2(0.0, 0.0),
        }
    }
}

impl DetailView {
    /// The middle of its region, in the parent's coordinates.
    pub fn middle(&self) -> P2 {
        (self.region[0] + self.region[1]) * 0.5
    }

    /// What its mark says: its name, without the number the name starts with (`D-01 Corner` reads `Corner`; renamed, the new
    /// name reads as it is). A view named only by its number keeps it.
    pub fn label(&self) -> &str {
        let name = self.name.trim();
        let number = self.number.trim();
        if !number.is_empty()
            && let Some(rest) = name.strip_prefix(number)
        {
            let rest = rest.trim_start();
            if !rest.is_empty() {
                return rest;
            }
        }
        name
    }
}

/// An oblique parallel projection of a 3D view: military (plan at ±45°, height vertical) or cavalier (front true size,
/// depth at 45° full length).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Oblique {
    Military,
    Cavalier,
}

impl Oblique {
    /// Its name as the `axonometric` command and BCF reports spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            Oblique::Military => "military",
            Oblique::Cavalier => "cavalier",
        }
    }
}

/// The orthographic axonometric preset a 3D view was last set to: isometric or free angles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axonometric {
    Isometric,
    Free,
}

impl Axonometric {
    /// Its name as the `axonometric` command and the view house's menu spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            Axonometric::Isometric => "isometric",
            Axonometric::Free => "free",
        }
    }
}

/// A 3D view, seen from `azimuth` degrees round from east (counter-clockwise) and `elevation`
/// degrees up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View3D {
    pub name: String,
    pub azimuth: f64,
    pub elevation: f64,
    /// What it hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    /// The box it is cut to, as Revit's Section Box: kept, with its extents, when it's turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_box: Option<SectionBox>,
    /// Seen in perspective, as through a camera, rather than parallel (axonometric): kept, with its lens, when it's turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective: Option<Perspective>,
    /// Where the view's camera stands and what it looks at, when it was placed as Revit's Camera tool does (an eye and a
    /// target in the model). None for a view that is fitted over the model rather than through a camera of its own. Kept
    /// (though not framing the view) while an oblique or axonometric projection turns it, so its plan mark and a return to
    /// perspective keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<ViewCamera>,
    /// A placed parallel view's centre and vertical framing, in model millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_frame: Option<ParallelFrame>,
    /// Its Graphic Display Options: edges, silhouettes and ambient shadows.
    #[serde(default, skip_serializing_if = "crate::view3d::DisplayOptions::is_default")]
    pub display: crate::view3d::DisplayOptions,
    /// What it sketches on (`workplane.rs`): the lowest level when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_plane: Option<crate::workplane::WorkPlane>,
    /// What shows where the model doesn't: the canvas's paper, colours or a picture (`view3d::background`).
    #[serde(default, skip_serializing_if = "crate::view3d::background::Background::is_none")]
    pub background: crate::view3d::background::Background,
    /// The scope box it is cropped to: its section box the box ([`crate::scope_box`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<Guid>,
    /// The oblique parallel projection it is seen in (military or cavalier); none for an ordinary orthographic or
    /// perspective view. Ignored while the view is in perspective (`lens().is_some()`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique: Option<Oblique>,
    /// The oblique projection's angle, degrees from horizontal (45 unless set): the depth axis's direction for Cavalier,
    /// the plan's rotation for Military. Ignored unless `oblique` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique_angle: Option<f64>,
    /// The oblique projection's scale along its depth (Cavalier) or height (Military) axis (1 unless set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique_scale: Option<f64>,
    /// The orthographic axonometric preset last chosen: isometric or free angles, kept apart from `azimuth`/`elevation`
    /// when the two happen to coincide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axonometric: Option<Axonometric>,
}

/// A 3D view's camera: the model point its eye stands at, and the model point it looks at, in mm. The view is seen in
/// perspective through its lens, from `eye` toward `target`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewCamera {
    /// Where the camera's eye stands, [x, y, z] mm.
    pub eye: [f64; 3],
    /// What the camera looks at, [x, y, z] mm; never the eye itself.
    pub target: [f64; 3],
}

/// A 3D view's perspective: the focal length of the lens it is seen through, mm on a 35 mm camera (whose film is the
/// picture's width), while it is `on`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perspective {
    pub lens: f64,
    #[serde(default = "yes")]
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParallelFrame {
    pub target: [f64; 3],
    pub height: f64,
}

impl View3D {
    /// The lens it is seen through while it's in perspective; none while it's parallel.
    pub fn lens(&self) -> Option<f64> {
        self.perspective.filter(|p| p.on).map(|p| p.lens)
    }

    /// The oblique projection's angle in degrees, 45 unless set.
    pub fn oblique_angle(&self) -> f64 {
        self.oblique_angle.unwrap_or(crate::view3d::OBLIQUE_ANGLE)
    }

    /// The oblique projection's depth or height scale, 1 unless set.
    pub fn oblique_scale(&self) -> f64 {
        self.oblique_scale.unwrap_or(crate::view3d::OBLIQUE_SCALE)
    }

    /// The stored camera that frames the view now: in perspective, or in parallel while no oblique or axonometric
    /// projection turns the view instead. The camera itself is kept through those projections, so its mark stays on the
    /// plan and returning to perspective finds it in the same place.
    pub fn active_camera(&self) -> Option<ViewCamera> {
        let uses_camera = self.lens().is_some() || (self.oblique.is_none() && self.axonometric.is_none());
        self.camera.filter(|_| uses_camera)
    }

    /// The default 3D view, `{3D}`, as it is before anything changes it.
    pub fn default_view() -> View3D {
        View3D {
            name: "{3D}".into(),
            azimuth: crate::view3d::AZIMUTH,
            elevation: crate::view3d::ELEVATION,
            graphics: Graphics::default(),
            section_box: None,
            perspective: None,
            camera: None,
            parallel_frame: None,
            display: Default::default(),
            background: Default::default(),
            work_plane: None,
            scope_box: None,
            oblique: None,
            oblique_angle: None,
            oblique_scale: None,
            axonometric: None,
        }
    }
}

/// A 3D view's section box: six planes square to the axes, from `min` to `max` (mm), keeping what lies between them while it
/// is `on`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

/// A door's or window's tag, showing its mark in the plan of its wall's level, `offset` mm from
/// its centre: it goes where its door or window goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tag {
    pub host: Guid,
    /// The plan view of its host's level it is in, when not the level's own plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Guid>,
    /// In its plan's reflected ceiling plan rather than its floor plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
    pub offset: P2,
    /// A line from the tag to what it names.
    #[serde(default)]
    pub leader: bool,
    /// The field of its host it shows, by the name a schedule of its category gives it (`Type`, `Height`, a project parameter's);
    /// none for the category's usual one (`Tag::usual`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A framing tag (Revit's structural framing tag): the member of its host's framing it names, by its lasting key
    /// (`framing`'s `key`), its section read from it ([`crate::framing::tags`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
    /// A framing callout (Revit's beam system span tag): the line it is drawn on across its host's field of joists or rafters,
    /// from and to, in plan; it reads the members it crosses and the framing type's spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<[P2; 2]>,
    /// Where along its member a framing tag points (Revit's Tag Location: Start, Middle, End).
    #[serde(default, skip_serializing_if = "Attach::is_middle")]
    pub attach: Attach,
    /// How its lettering lies (Revit's Orientation): level or upright in its view, or along what it names.
    #[serde(default, skip_serializing_if = "TagOrientation::is_horizontal")]
    pub orientation: TagOrientation,
}

/// Where along its member a framing tag points: its start (the end its key's field starts from), its middle or its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attach {
    Start,
    #[default]
    Middle,
    End,
}

impl Attach {
    pub fn is_middle(&self) -> bool {
        *self == Attach::Middle
    }
}

/// How a tag's lettering lies: level in its view (the default), upright in it, or along what it names in the model (its host's
/// direction, or a framing tag's member's: Revit's Model and Rotate with Component). Whichever, it reads from the bottom or the right, never upside down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagOrientation {
    #[default]
    Horizontal,
    Vertical,
    Model,
}

impl TagOrientation {
    pub fn is_horizontal(&self) -> bool {
        *self == TagOrientation::Horizontal
    }
}

impl Tag {
    /// The field a tag of category `cat` shows unless it names one: a door's, window's or bar's mark, a room's name, else the type.
    pub fn usual(cat: &str) -> &'static str {
        match cat {
            "door" | "window" | "rebar" => msg!("Mark"),
            "room" => msg!("Name"),
            _ => msg!("Type"),
        }
    }
}

/// A column standing on `level` at `at`, its width along `angle` degrees (counter-clockwise from
/// east): up to `top_level`, or `height` mm tall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub at: P2,
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub base_offset: f64,
    /// How far above `top_level` its top is.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top_offset: f64,
    /// The roof or floor its top follows from below, as a wall's; a footing has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_top: Option<Guid>,
    /// The roof or floor its base stands on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_base: Option<Guid>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// Revit's Room Bounding: whether it bounds rooms (where it stands at its level's Computation Height). Off, rooms
    /// run through it.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub room_bounding: bool,
    /// The shape another program drew it in ([`ImportedShape`]: a Revit element's own geometry), drawn in 3D in place of its own
    /// while it is the element it was drawn for; once it is edited, it is drawn from its own geometry again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
}

/// Which line of a run's section its heights are: the top of it, its middle, or its bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Justify {
    Top,
    #[default]
    #[serde(alias = "center")]
    Centre,
    Bottom,
}

impl Justify {
    /// Its name, as a project file and IFC write it.
    pub fn word(self) -> &'static str {
        match self {
            Justify::Top => "top",
            Justify::Centre => "centre",
            Justify::Bottom => "bottom",
        }
    }

    /// The one `word` names, or `center`.
    pub fn parse(s: &str) -> Option<Justify> {
        match s {
            "top" => Some(Justify::Top),
            "centre" | "center" => Some(Justify::Centre),
            "bottom" => Some(Justify::Bottom),
            _ => None,
        }
    }
}

/// A straight run from `start` to `end` in plan, of a type (a section `width` across and `depth` deep, or round): a beam,
/// and what the other disciplines draw with it, a pipe, a conduit, a cable tray. Its `offset` mm over its `level` is the
/// height of its `justify` line at the start, and `end_offset` at the end (level when none): a sloped run has both, a
/// vertical one the same `start` and `end` and two heights. Its section is square to its axis. `system` names the system it
/// belongs to; schedules group by it. Under several categories, as an opening is a door or a window: `Element::Beam`,
/// `Element::Pipe` and the others `run_arm!` names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub start: P2,
    pub end: P2,
    #[serde(default)]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<f64>,
    /// Signed physical extension (mm) at the start end beyond its trimmed/mitred cap; positive extends outward,
    /// negative cuts back inward, leaving the analytical line (`start`..`end`) unchanged. Beams only.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start_extension: f64,
    /// Signed physical extension (mm) at the end beyond its trimmed/mitred cap; positive extends outward,
    /// negative cuts back inward, leaving the analytical line (`start`..`end`) unchanged. Beams only.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub end_extension: f64,
    #[serde(default)]
    pub justify: Justify,
    /// Whether it joins its neighbours at its ends (Revit's Allow Join): on unless turned off, so its ends mitre against
    /// the runs and walls they meet; an unjoined run's ends stay square and follow no one.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub join: bool,
    /// The system it is of, where it isn't its type's ([`Model::run_system`]): what an imported run or a command names. The type's
    /// (`RunType::system`) is where a project sets it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub system: String,
    /// Its size, where its type has a routing preference: one its segments list (`routing::Size`). None, the type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<crate::routing::preference::Size>,
    /// How far it is turned about its own axis, degrees, in quarter turns: a rectangular duct or tray at 90° lies on its
    /// side, its width standing where its depth was (`routing::carriers::on_side`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub roll: f64,
    /// A pipe's: whether plans draw its slope arrow where it falls (an instance parameter, Slope Arrow): on unless turned off.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub slope_arrow: bool,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The shape another program drew it in ([`ImportedShape`]: a Revit run's own geometry, its section and the ends its joins
    /// cut), drawn in 3D in place of its own while it is the run it was drawn for; once it is edited, it is drawn from its own
    /// geometry again. Only a beam, a pipe, a duct or a cable tray carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
}

/// A family's type placed: at `at` on `level`, `offset` mm up from it, turned `angle` degrees
/// (counter-clockwise from east) and, `mirrored`, flipped across its own x axis; `params`, its
/// instance parameters' values where they aren't the family's. Hosted on a reference plane (`host`), `level` is its
/// Schedule Level, `at` and `offset` follow the plane, and it may tilt with it (`Model::component_placement`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    /// Frames in component-local coordinates; None uses the definition test placement. A component whose frame comes from
    /// its adaptive points (this set, or its family adaptive: `Model::placed_by_points`) takes no `host`: `Model::check`
    /// refuses one, and `Model::component_placement` and `Model::settle_hosts` leave it as its points place it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive: Option<crate::adaptive::Placement>,
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub at: P2,
    #[serde(default)]
    pub angle: f64,
    #[serde(default)]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
    /// Where it lies tilted on no plane (a bolt through a brace, as an IFC file places it): the directions in the model of its
    /// family's x and z, before `angle` turns them about the vertical. None, it stands upright, or as its plane tilts it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<[[f64; 3]; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// What a work plane-based component stands on, where that isn't its level: its place on a reference plane, which its
    /// `at` and `offset` are worked out from (`crate::hosting`). None, it is on `level`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Hosted>,
    /// A distribution board's electrical data: its distribution system, its mains and slots and the board that supplies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<crate::electrical::Panel>,
    /// Placed components whose authored host voids cut this occurrence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub void_cuts: Vec<Guid>,
    /// Its single faces painted in the project, each by its form, the nested instances down to it and its face key
    /// ([`crate::paint::FacePaint`]); over its `params`' `Paint` `all`, its family's paint and its forms' materials.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub face_paint: Vec<crate::paint::FacePaint>,
    /// A fitting's runs: the run each of its connectors joins, in order, and whether the solver placed it
    /// (`routing::FittingOf`). None for a component that is no fitting, or a fitting nothing joins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fitting: Option<crate::routing::FittingOf>,
}

/// A stair from `level` up to `top_level` (or `height` mm), climbing from the middle of its first
/// riser at `start` toward `angle` degrees (counter-clockwise from east): as many risers as keep
/// each no higher than `riser`, a tread `tread` deep between each two; in one straight run, or in
/// runs with a landing between each two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stair {
    /// Its stair type; none (empty) for one solid down to its level, as stairs always were.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    pub level: Guid,
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    /// How far its foot stands below its level, and its top below its top level (negative, above it): a stair that
    /// stops short of the level it climbs to has a top offset, the height it does not climb.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub base_offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top_offset: f64,
    /// Drawn along a path: every tread `tread` deep, the whole stair through (on, as it starts); off, each flight's
    /// treads stretch or shrink inside the rules' range so it ends where it was drawn.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub lock_going: bool,
    /// Drawn by hand from a stair that was laid out (Convert to Sketch): what it was, for Convert Back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsketched: Option<Box<Unsketched>>,
    pub start: P2,
    pub angle: f64,
    pub width: f64,
    pub riser: f64,
    pub tread: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landings: Vec<Landing>,
    /// The line `start` is on: the stair's left edge, its middle or its right edge.
    #[serde(default, skip_serializing_if = "StairLine::is_centre")]
    pub line: StairLine,
    /// How far the stair stands to the left of that line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    /// A spiral: the stair winds about a centre, every tread a winder, and has no landings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spiral: Option<Spiral>,
    /// A stair drawn along a line: from `start`, segment after segment, each a flight of steps or a landing, straight
    /// or an arc. Such a stair has no `landings` of the other kind: its landings are the segments drawn as them, and
    /// the corners where its flights meet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<PathSeg>,
    /// A stair drawn by hand: each riser a line of its own, from its first riser up, and the tread after it the ground
    /// between it and the next (or an outline of its own). Such a stair has no landings: a landing is a deep tread.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<SketchStep>,
    /// Multistorey: it is the stair of its first storey, and stands again on every level it passes on its way to
    /// its top level, each storey with the risers its own height asks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multistorey: bool,
    /// Edges of its landings moved out (or in) from where its layout puts them: an edge no step stands on, of a landing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<LandingEdge>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// A landing between two runs of a stair or a ramp: after `at` risers of a stair, or `at` mm up a
/// ramp; then the next run goes on straight (`turn` 0), turned left (90) or right (-90), or back
/// beside the last, to its left (180) or its right (-180); or turned by any angle from 5 to 135 degrees, the two
/// runs then sharing the turn's inside corner. It's as deep as the runs are wide. A stair's turning
/// may wind instead: `winders` treads fanned round the inside corner of the turn, each a riser above the last,
/// where the flat landing would be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landing {
    pub at: f64,
    #[serde(default)]
    pub turn: f64,
    #[serde(default, skip_serializing_if = "no_winders")]
    pub winders: u32,
    /// How many treads of the flight on each side its winders run into (0: the winders fan round the corner's point).
    /// Balanced so, every tread of the turn has some depth at its narrow end.
    #[serde(default, skip_serializing_if = "no_winders")]
    pub balance: u32,
    /// How wide the run after it is; 0 for as wide as the run before it. Only after a landing that goes straight on,
    /// turns square or turns back.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    /// How deep it is along the run that climbs onto it; 0 for as deep as the runs are wide. A landing that turns
    /// left or right is no shorter than that, the next run leaving from its far end.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub length: f64,
}

/// A spiral stair's turning: `radius` from its centre to its middle line, the centre to the left of its first riser,
/// looking up (to the right when negative); and through how many degrees it turns in all, `sweep`, or 0 for treads as
/// deep on the middle line as the stair's `tread`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spiral {
    pub radius: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sweep: f64,
}

/// A segment of the line a stair is drawn along: on to the point `to`; a flight of steps, or with `landing` a landing;
/// straight, or with `arc` an arc turning through that many degrees (to the left, or with a minus to the right). Where
/// it is a flight met at a corner by the flight before it, `winders` treads go round that corner in place of a landing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSeg {
    pub to: P2,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub landing: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f64,
    #[serde(default, skip_serializing_if = "no_winders")]
    pub winders: u32,
    /// How wide this flight or landing is, where it is not as wide as the stair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

/// An edge of a landing moved square to itself: of the `landing`th landing of the stair's first storey, from its foot
/// up, the edge (or the edges in one line) facing `normal` degrees round from the way the stair starts off, moved `by`
/// outward (inward when negative). Only an edge no step stands on moves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandingEdge {
    pub landing: u32,
    pub normal: f64,
    pub by: f64,
}

/// What a stair was before it was converted to a sketch: its foot, its way, its landings, its path, its spiral and its
/// location line; Convert Back makes it that again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unsketched {
    pub start: P2,
    pub angle: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landings: Vec<Landing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<PathSeg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spiral: Option<Spiral>,
    #[serde(default)]
    pub line: StairLine,
    #[serde(default)]
    pub offset: f64,
}

/// A step of a stair drawn by hand: its `riser`, a line from its left end to its right end looking up the stair, and
/// the `outline` of the tread after it, when that is not just the ground between it and the next riser (a landing
/// round a corner).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchStep {
    pub riser: [P2; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<P2>,
}

impl SketchStep {
    /// The middle of its riser.
    pub fn mid(&self) -> P2 {
        (self.riser[0] + self.riser[1]) * 0.5
    }
}

/// The line a stair is drawn by, which stays where it is when the stair's width changes: its left edge, its middle or
/// its right edge, looking up it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StairLine {
    Left,
    #[default]
    #[serde(alias = "center")]
    Centre,
    Right,
}

impl StairLine {
    fn is_centre(&self) -> bool {
        *self == StairLine::Centre
    }
}

impl Stair {
    /// The middle of its first riser: `start` is on its location line, and the stair `offset` to the left of where
    /// the line puts it, looking up (to the right when negative).
    pub fn foot(&self) -> P2 {
        let half = match self.line {
            StairLine::Left => -self.width / 2.0,
            StairLine::Centre => 0.0,
            StairLine::Right => self.width / 2.0,
        };
        self.start + heading(self.angle).perp() * (half + self.offset)
    }
}

fn no_winders(n: &u32) -> bool {
    *n == 0
}

impl Landing {
    /// The risers its winders climb past the first of them, which is where a landing would be.
    pub fn wound(&self) -> u32 {
        self.winders.saturating_sub(1)
    }
}

/// A ramp from `level` up to `top_level` (or `height` mm), from the middle of its foot at `start`
/// toward `angle` degrees: rising at its slope, `slope` percent (rise over run), in one run or in
/// runs with a landing between each two. Solid down to its level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ramp {
    /// Its type: what it is built of and how plans draw it; none for a ramp solid to its level drawn as ramps always were.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    pub level: Guid,
    #[serde(default)]
    pub top_level: Option<Guid>,
    #[serde(default)]
    pub height: f64,
    pub start: P2,
    pub angle: f64,
    pub width: f64,
    pub slope: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landings: Vec<Landing>,
    /// Drawn along a line from `start`: each segment a flight or a landing, straight or an arc, each flight rising at its
    /// own slope. The ramp then climbs as high as its flights take it, and `landings` are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<RampSeg>,
    /// Sketched: its two sides (boundary lines) and its run lines ([`RAMP_RUN`] in their `style`), the first its start,
    /// the second its end, and each two more the two ends of a landing. It climbs from its start to its end, rising at
    /// one slope over its flights.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<crate::sketch::SketchLine>,
    /// It climbs the other way: its top where its foot was drawn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flipped: bool,
    /// The line its `path` is drawn along: its left edge, its middle or its right edge, looking up it as drawn.
    #[serde(default, skip_serializing_if = "StairLine::is_centre")]
    pub line: StairLine,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// What a ramp's sketch line holds in its `style` when it is a run line (its start, its end, a landing's end), not a side.
pub const RAMP_RUN: &str = "ramp run";

/// A segment of the line a ramp is drawn along: on to the point `to`; a flight, or with `landing` a flat landing; straight,
/// or with `arc` an arc turning through that many degrees (to the left, or with a minus to the right). A flight rises at
/// its own `slope` (percent), or the ramp's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RampSeg {
    pub to: P2,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub landing: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<f64>,
}

/// A side of a stair or a ramp, going up it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Left,
    Right,
}

/// A railing: along a side of a stair or a ramp, `host`, climbing with it; or along `path` on its
/// level, `base_offset` mm above it. Its rail is its type's height over what it runs along.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Railing {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<P2>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub base_offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    /// More hosts its heights follow: stairs, ramps and floors. Where its line passes over one (its `host` first, then
    /// these in order) it stands on that one's top; where over none, it keeps the height it had last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<Guid>,
    /// Mirrored across its line: each part's offset to the other side, so a handrail to the left of the line falls to its
    /// right (into the stair, not outside it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// Its parts changed by hand: one left out, a post's or a baluster's height, a rail's ends run on, another material,
    /// a part's own values of parameters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<RailingPartEdit>,
}

/// Which part of a railing: its `kind`, the type's part it is by `name` (none for a panel) and the `index`th of that part
/// along the railing, counting from its start (a rail's pieces where it stops at a step, a post's or a baluster's places,
/// a panel's bays).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartAt {
    pub kind: RailingPartKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub index: usize,
}

/// What kind of part of a railing: each is a category of its own (`railingrail`, …), as IFC has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RailingPartKind {
    #[default]
    Rail,
    Post,
    Baluster,
    Panel,
}

impl RailingPartKind {
    /// Its category.
    pub fn category(self) -> &'static str {
        match self {
            RailingPartKind::Rail => "railingrail",
            RailingPartKind::Post => "railingpost",
            RailingPartKind::Baluster => "railingbaluster",
            RailingPartKind::Panel => "railingpanel",
        }
    }
}

/// One part of a railing as changed by hand, apart from its type: `excluded` (deleted from the pattern), a post's or a
/// baluster's `height` from its bottom, a rail's ends run on `extend_start` and `extend_end` past what its type says,
/// `material` instead of its type's, and its values of the project's instance parameters for its category.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailingPartEdit {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub at: PartAt,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extend_start: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extend_end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

impl RailingPartEdit {
    /// Whether it changes nothing: what is kept of it once its last change is taken off.
    pub fn is_empty(&self) -> bool {
        !self.excluded
            && self.height.is_none()
            && self.extend_start == 0.0
            && self.extend_end == 0.0
            && self.material.is_none()
            && self.params.is_empty()
    }
}

impl crate::library::HasPart for RailingPartEdit {
    fn ident(&mut self) -> (&mut crate::ids::Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

/// A roof on `level`, its base `offset` mm above it. By its footprint: its eaves along `boundary`
/// and round its `courtyards` (holes in it), reaching its base `overhang` mm in from them; flat at
/// `slope` 0, else each edge sloping up at `slope` degrees, or at its own in `slopes` (edge i from point i to the next, the
/// courtyards' numbered on after the boundary's, as `gables` numbers them; 0, or none listed, for the roof's), hips and valleys
/// where slopes meet, but the edges in `gables` left upright whatever their slopes; `gable` leaves a rectangle's two short
/// ends upright. Or by its
/// `extrusion`. Holed through by `openings` in plan, and where it runs into the roof it `join`s,
/// it ends at that one's top.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roof {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundary: Vec<P2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub courtyards: Vec<Vec<P2>>,
    #[serde(default)]
    pub slope: f64,
    /// Degrees for each edge of its footprint, numbered as `gables` numbers them: 0 for an edge that takes the roof's `slope`.
    /// Empty: every edge does. Only a pitched roof by footprint uses them (a flat one keeps them, as it keeps its gables).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slopes: Vec<f64>,
    /// Revit's Plate Offset From Base for each edge of its footprint, mm, numbered as `gables` numbers them: its eave
    /// raised (or lowered) that far from the roof's eave datum, its slope rising from there. Empty: every edge at the datum.
    /// Only a pitched roof by footprint uses them (a flat one keeps them, unused).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plate_offsets: Vec<f64>,
    #[serde(default)]
    pub overhang: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gables: Vec<usize>,
    #[serde(default)]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<Extrusion>,
    /// The sketch it was drawn or last edited by: its lines, each a part with an id and a GUID of its own. Empty when it
    /// was made another way (over the walls, from a file); Edit Boundary then starts from its outline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<crate::sketch::SketchLine>,
    /// Points and split lines on its top, as a floor's (`Floor::shape`): only a flat roof by footprint has them, its
    /// underside following its top.
    #[serde(default, skip_serializing_if = "Shape::is_empty")]
    pub shape: Shape,
    /// Its framing type (`types.framing`), whose rafters, ridge boards, rims, trimmers and blocking are worked out from it
    /// ([`crate::framing::roof`]); none, it isn't framed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
    /// Its framing members edited by hand ([`crate::framing::edit`]): each by its key, given a mark.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub framing_edits: Vec<crate::framing::edit::MemberEdit>,
    /// How its eaves end, as Revit's Rafter Cut ([`RafterCut`]): plumb (the default) or a two cut.
    #[serde(default, skip_serializing_if = "RafterCut::is_plumb")]
    pub rafter_cut: RafterCut,
    /// Revit's Fascia Depth, mm: a two cut's face, measured plumb (Two Cut - Plumb) or square to the slope (Two Cut -
    /// Square). Kept as typed; built as at most the roof's thickness that way. A plumb cut keeps it, unused.
    #[serde(default, skip_serializing_if = "is_zero_mm")]
    pub fascia_depth: f64,
    /// Revit's Rafter or Truss ([`RafterOrTruss`]): on an edge picked on a wall (its sketch line's `picked`), the plate
    /// height is at the wall's inside or outside face, not at the eave. None: at the eave, as a roof drawn by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rafter_or_truss: Option<RafterOrTruss>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// The walls, floors, roofs and ceilings that cut it, as Join Geometry made them (T23): each takes its own solids out of
    /// this one's where they meet, and is kept, cutting nothing, after an edit parts them (`Model::warnings` says so).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined_by: Vec<Guid>,
    /// Placed components whose authored host voids cut this occurrence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub void_cuts: Vec<Guid>,
    /// The shape another program drew it in ([`ImportedShape`]: a Revit element's own geometry), drawn in 3D in place of its own
    /// while it is the element it was drawn for; once it is edited, it is drawn from its own geometry again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<ImportedShape>,
    /// Its fascias (Revit's Roof: Fascia): profile families carried along its level eaves ([`crate::fascia`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fascias: Vec<crate::fascia::Fascia>,
    /// Its gutters (Revit's Roof: Gutter): profile families hung off its fascias along its level eaves ([`crate::gutter`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gutters: Vec<crate::gutter::Gutter>,
}

impl Element {
    /// The sketch it keeps, when it's of a kind drawn by one: a floor's, a ceiling's, a roof's, a shaft's.
    pub fn sketch(&self) -> Option<&Vec<crate::sketch::SketchLine>> {
        match self {
            Element::Floor(f) => Some(&f.sketch),
            Element::Ceiling(c) => Some(&c.sketch),
            Element::Soffit(so) => Some(&so.sketch),
            Element::Roof(r) => Some(&r.sketch),
            Element::Shaft(sh) => Some(&sh.sketch),
            Element::FilledRegion(r) => Some(&r.sketch),
            Element::Ramp(r) => Some(&r.sketch),
            _ => None,
        }
    }

    /// Its shape, when it's of a kind that has one: a floor's or a roof's.
    pub fn shape(&self) -> Option<&Shape> {
        match self {
            Element::Floor(f) => Some(&f.shape),
            Element::Roof(r) => Some(&r.shape),
            Element::Toposolid(t) => Some(&t.shape),
            _ => None,
        }
    }

    pub fn shape_mut(&mut self) -> Option<&mut Shape> {
        match self {
            Element::Floor(f) => Some(&mut f.shape),
            Element::Roof(r) => Some(&mut r.shape),
            Element::Toposolid(t) => Some(&mut t.shape),
            _ => None,
        }
    }

    pub fn sketch_mut(&mut self) -> Option<&mut Vec<crate::sketch::SketchLine>> {
        match self {
            Element::Floor(f) => Some(&mut f.sketch),
            Element::Ceiling(c) => Some(&mut c.sketch),
            Element::Soffit(so) => Some(&mut so.sketch),
            Element::Roof(r) => Some(&mut r.sketch),
            Element::Shaft(sh) => Some(&mut sh.sketch),
            Element::FilledRegion(r) => Some(&mut r.sketch),
            Element::Ramp(r) => Some(&mut r.sketch),
            _ => None,
        }
    }
}

/// How a roof by footprint's eaves end, as Revit's Rafter Cut: `Plumb`, a face standing plumb the roof's whole thickness;
/// `TwoCutPlumb`, a plumb face `fascia_depth` tall from the eave's top, then level in under it to the underside;
/// `TwoCutSquare`, a face square to the slope `fascia_depth` deep, then level in from its foot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RafterCut {
    #[default]
    Plumb,
    TwoCutPlumb,
    TwoCutSquare,
}

/// Revit's Rafter or Truss: where a roof's plate height (its level, offset and an edge's plate offset) is measured on a
/// wall its edge was picked on. `Rafter`, at the wall's inside face; `Truss`, at its outside face: the finish faces, or the
/// core's where the line was picked on the core (Revit's "Extend into wall (to core)").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RafterOrTruss {
    Rafter,
    Truss,
}

impl RafterCut {
    pub fn is_plumb(&self) -> bool {
        *self == RafterCut::Plumb
    }
}

fn is_zero_mm(x: &f64) -> bool {
    *x == 0.0
}

/// Why one roof can't run into another ([`Model::roof_join_refusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoofJoinRefusal {
    /// One of the two isn't a roof.
    NotARoof,
    /// The two are one roof.
    Itself,
    /// The other runs into a third roof.
    HostJoined,
    /// Another roof runs into this one.
    HasJoined,
    /// One is nowhere over the other in plan.
    Apart,
}

impl Roof {
    /// Why it can't take a shape: only a flat roof by footprint, joining none, has its top folded by points and split
    /// lines. None when it can.
    pub fn unshapeable(&self) -> Option<&'static str> {
        if self.extrusion.is_some() {
            Some("an extruded roof takes its shape from its profile: only a flat roof by footprint takes points and split lines")
        } else if self.slope != 0.0 {
            Some(
                "a pitched roof's slopes come from its `slope`: only a flat roof takes points and split lines: `modify` its `slope` to 0, or `reset_shape`",
            )
        } else if self.join.is_some() {
            Some("a roof joining another ends at that one's top: only a flat roof joining none takes points and split lines")
        } else {
            None
        }
    }

    /// Its footprint's edges as `gables` numbers them: its boundary's, then each courtyard's.
    pub fn edges(&self) -> impl Iterator<Item = (P2, P2)> + '_ {
        geom::ring_edges(&self.boundary).chain(self.courtyards.iter().flat_map(|c| geom::ring_edges(c)))
    }

    /// The slope of each edge of its footprint, degrees, as `edges` numbers them: its own in `slopes`, else the roof's.
    pub fn edge_slopes(&self) -> Vec<f64> {
        (0..self.edges().count()).map(|i| self.slopes.get(i).copied().filter(|s| *s > 0.0).unwrap_or(self.slope)).collect()
    }
}

/// The effective pitches of a footprint roof's defining edges, excluding its upright gables.
pub struct RoofPitchSummary {
    /// None when those edges have different pitches.
    pub common: Option<f64>,
    /// At least one defining edge has an explicit pitch of its own.
    pub individual: bool,
}

/// An extrusion roof's shape: its underside's profile in the upright plane through `line`, points
/// `[along, up]` mm along it from its start and up from the roof's base, swept square to it from
/// `from` to `to` mm to its left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extrusion {
    pub line: [P2; 2],
    pub profile: Vec<P2>,
    #[serde(default)]
    pub from: f64,
    pub to: f64,
}

/// The most points a pitched roof's footprint has: where its slopes meet takes time to find.
pub const MAX_ROOF_POINTS: usize = 256;

/// One of a roof's slopes: the loops round it in plan (its outline counter-clockwise, then any
/// holes in it, clockwise), and the plane its underside lies in.
pub type Slope = (Vec<Vec<P2>>, walls::Plane);

/// How a two cut ends the eave of one of a roof's slopes (`Model::roof_eave_cuts`).
struct EaveCut {
    /// The slope's underside.
    under: walls::Plane,
    /// What it is cut to: the roof there starts at the highest of these and `under`.
    planes: Vec<walls::Plane>,
    /// Where it is cut, when not all over: on the side each arrow points to of the line across it through its point.
    within: Vec<(P2, P2)>,
    /// The slope's face in plan.
    face: Vec<Vec<P2>>,
}

/// A pitched footprint as its straight skeleton takes it (`Model::roof_footprint_skeleton`): its rings, the roof to the left
/// of every edge, and for each edge in turn its number in `Roof::edges`, tan of its slope and how fast it moves in.
struct Footprint {
    rings: Vec<Vec<P2>>,
    numbers: Vec<usize>,
    tans: Vec<f64>,
    speeds: Vec<f64>,
    /// How far each edge's eave lies over the roof's eave datum (`Roof::plate_offsets`): 0 for an upright one.
    plates: Vec<f64>,
    /// Whether its edges' Rafter or Truss bearings (`Model::roof_bearings`) were left out, the footprint they'd raise
    /// having no skeleton: its eaves are then at the datum and their plate offsets alone.
    held: bool,
}

/// Why a footprint with its edges moved out (`Model::skeleton_over_moved`) has no skeleton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moved {
    /// Two edges in one line move out by different distances: their places round the rings.
    InLine(usize, usize),
    /// The moved rings fold over themselves.
    Folds,
}

/// The way `angle` degrees (counter-clockwise from east) points.
pub fn heading(angle: f64) -> P2 {
    let a = angle.to_radians();
    P2(a.cos(), a.sin())
}

/// A section or an elevation: a vertical view along the line from `start` to `end`, looking to
/// its left. A section cuts the model at its line; an elevation's line lies outside the building,
/// looking at it. It sees from `near` mm past its line (its line without one) to `depth` mm past it,
/// or everything without a far clip; cropped, only from the height `crop[0]` up to `crop[1]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub name: String,
    /// The section or elevation type; none, the project's default.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// Its number (`1`, `А`); none, not numbered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The ends of its levels' lines it draws otherwise than their types say ([`crate::level_heads`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_heads: crate::level_heads::LevelHeads,
    pub start: P2,
    pub end: P2,
    /// Its near clip: how far past its line the band it sees starts, mm. None is 0, its line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<f64>,
    /// Its far clip: how far past its line the band it sees ends, mm. None sees everything.
    #[serde(default)]
    pub depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[f64; 2]>,
    /// Whether its crop region is drawn over it, its grips with it (Revit's Crop Region Visible): shown unless turned off.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub crop_visible: bool,
    /// What of its annotation shows past its crop region, or whatever the region cuts; none, as its kind of view has it
    /// ([`crate::annotation_crop`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_crop: Option<crate::annotation_crop::AnnotationCrop>,
    /// The line an elevation looks at, square to it from whichever side its mark stands on (`elevation.rs`): the edge it
    /// was placed on, kept as a line of its own, not a tie to what had the edge. One of FORMAT 18's, as `mark` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<[P2; 2]>,
    /// Where an elevation's mark stands in plan, apart from its line; none: at the line's middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<P2>,
    /// What it hides and how it draws the rest.
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    /// What it shows under it, as Archicad's Trace & Reference ([`crate::underlay`]): kept while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<crate::underlay::Underlay>,
    /// The scope box it is cropped to: its line as far as the box spans, its crop the box's heights ([`crate::scope_box`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<Guid>,
}

impl Section {
    /// The way it looks: square to its line, to the left.
    pub fn looking(&self) -> P2 {
        (self.end - self.start).unit().perp()
    }
}

/// The side of the building an elevation shows: North shows the north side, looking south.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    North,
    South,
    East,
    West,
}

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::North, Facing::South, Facing::East, Facing::West];

    pub fn name(self) -> &'static str {
        match self {
            Facing::North => msg!("North"),
            Facing::South => msg!("South"),
            Facing::East => msg!("East"),
            Facing::West => msg!("West"),
        }
    }

    /// A side by its name, in any language there is.
    pub fn parse(s: &str) -> Option<Facing> {
        Facing::ALL.into_iter().find(|f| Language::ALL.iter().any(|l| l.find(s, &[f.name()]).is_some()))
    }

    /// Out of the building, toward its side.
    fn out(self) -> P2 {
        match self {
            Facing::North => P2(0.0, 1.0),
            Facing::South => P2(0.0, -1.0),
            Facing::East => P2(1.0, 0.0),
            Facing::West => P2(-1.0, 0.0),
        }
    }
}

/// A sheet: views on paper. Its paper is its title block's, which its type ([`SheetType`]) says; a sheet whose type has none
/// is as big as what is on it ([`Model::sheet_paper`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub number: String,
    pub name: String,
    /// Its sheet type (`types.sheet`), held by its GUID in a file: the title block it is drawn with and the values of the
    /// type parameters for sheets.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    /// The built-in parameters every sheet has ([`SHEET_FIELDS`]), each text a title block's label can letter.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub approved_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    /// What its Scale says in place of its views' scale, when it says anything ([`crate::sheet::scale_text`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scale_override: String,
    /// Its values of project parameters for sheets, by name, as an element's are: what its title block's labels of them
    /// letter.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// What a file of FORMAT 22 or older says of its paper, its title block and its old title block's values: read so the file
    /// opens without them being called unknown, and never written. Its paper is now its title block's (`Model::migrate`).
    #[serde(default, skip_serializing)]
    pub size: Option<serde_json::Value>,
    #[serde(default, skip_serializing)]
    pub orientation: Option<serde_json::Value>,
    #[serde(default, skip_serializing)]
    pub title_block: Option<serde_json::Value>,
    #[serde(default, skip_serializing)]
    pub fields: Option<serde_json::Value>,
}

/// The built-in parameters of a sheet, as its Properties, a sheet list schedule and a title block's labels name them, and
/// the key each is under in a sheet's JSON: Revit's sheet parameters, with BIMCraft's Scale Override.
pub const SHEET_FIELDS: &[(&str, &str)] = &[
    (msg!("Sheet Number"), "number"),
    (msg!("Sheet Name"), "name"),
    (msg!("Scale"), "scale"),
    (msg!("Created By"), "created_by"),
    (msg!("Approved By"), "approved_by"),
    (msg!("Revision"), "revision"),
    (msg!("Date"), "date"),
    (msg!("Scale Override"), "scale_override"),
];

impl Sheet {
    /// Its built-in parameter of key `key` ([`SHEET_FIELDS`]) as typed: none for Scale, which is worked out, and an unknown key.
    pub fn field(&self, key: &str) -> Option<&str> {
        Some(match key {
            "number" => &self.number,
            "name" => &self.name,
            "created_by" => &self.created_by,
            "approved_by" => &self.approved_by,
            "revision" => &self.revision,
            "date" => &self.date,
            "scale_override" => &self.scale_override,
            _ => return None,
        })
    }
}

/// A sheet type: the title block its sheets are drawn with, a type of a title block family, or none. Project parameters for
/// sheets of type scope hold their values by it, as any type's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetType {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_block: Option<TitleBlockType>,
}

/// A type of a title block family: the family and the type, held by their GUIDs in a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleBlockType {
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
}

impl std::fmt::Display for TitleBlockType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.family, self.type_name)
    }
}

/// The sheet type a new project has, and a project that has none gets: no title block.
pub const SHEET_TYPE: &str = msg!("No Title Block");

/// Minimum custom paper side in mm. `Model::check` also asks a sheet's paper to hold its standard's title block inside its
/// margins (`SheetMargins::least_paper`): 210 mm wide, 211.75 under ANSI, unless it has none.
pub const MIN_PAPER: f64 = 100.0;
/// Maximum custom paper side in mm: the longest named side (ARCH E, 48 in).
pub const MAX_PAPER: f64 = 1219.2;

/// The ISO aliases also name their bare format in margins and folding marks.
pub(crate) fn paper_name(size: &str) -> String {
    let upper = size.trim().to_ascii_uppercase();
    let iso = upper.strip_prefix("ISO").map(str::trim_start).unwrap_or(&upper);
    if matches!(iso, "A0" | "A1" | "A2" | "A3" | "A4" | "B1" | "B2" | "B3" | "B4") { iso.into() } else { upper }
}

/// The named paper sizes, in the order the interface lists them: the ISO A and B series, the US architectural and
/// engineering sizes, and SUPER B.
pub const PAPER_SIZES: &[&str] = &[
    "A0", "A1", "A2", "A3", "A4", "B1", "B2", "B3", "B4", "ANSI A", "ANSI B", "ANSI C", "ANSI D", "ANSI E", "ARCH A", "ARCH B", "ARCH C",
    "ARCH D", "ARCH E", "ARCH E1", "ARCH E2", "ARCH E3", "SUPER B",
];

/// The named paper `size` names, if it names one: `A3` and `ISO a3` do, an alias such as `ARCHE1` or a custom
/// `width x height` does not.
pub fn named_paper(size: &str) -> Option<&'static str> {
    let name = paper_name(size);
    PAPER_SIZES.iter().copied().find(|paper| *paper == name.as_str())
}

/// Paper width and height in mm: named sizes are landscape; custom `widthxheight` keeps its order.
pub fn paper(size: &str) -> Option<P2> {
    match paper_name(size).as_str() {
        "A0" => Some(P2(1189.0, 841.0)),
        "A1" => Some(P2(841.0, 594.0)),
        "A2" => Some(P2(594.0, 420.0)),
        "A3" => Some(P2(420.0, 297.0)),
        "A4" => Some(P2(297.0, 210.0)),
        "B1" => Some(P2(1000.0, 707.0)),
        "B2" => Some(P2(707.0, 500.0)),
        "B3" => Some(P2(500.0, 353.0)),
        "B4" => Some(P2(353.0, 250.0)),
        // US Architectural sizes (landscape, mm)
        "ARCH A" | "ARCHA" => Some(P2(304.8, 228.6)),
        "ARCH B" | "ARCHB" => Some(P2(457.2, 304.8)),
        "ARCH C" | "ARCHC" => Some(P2(609.6, 457.2)),
        "ARCH D" | "ARCHD" => Some(P2(914.4, 609.6)),
        "ARCH E" | "ARCHE" => Some(P2(1219.2, 914.4)),
        "ARCH E1" | "ARCHE1" => Some(P2(1066.8, 762.0)),
        "ARCH E2" | "ARCHE2" => Some(P2(965.2, 660.4)),
        "ARCH E3" | "ARCHE3" => Some(P2(990.6, 685.8)),
        // ANSI Engineering sizes (landscape, mm)
        "ANSI A" | "ANSIA" | "LETTER" => Some(P2(279.4, 215.9)),
        "ANSI B" | "ANSIB" | "TABLOID" | "LEDGER" => Some(P2(431.8, 279.4)),
        "ANSI C" | "ANSIC" => Some(P2(558.8, 431.8)),
        "ANSI D" | "ANSID" => Some(P2(863.6, 558.8)),
        "ANSI E" | "ANSIE" => Some(P2(1117.6, 863.6)),
        "SUPER B" | "SUPERB" | "SUPER-B" => Some(P2(482.6, 330.2)),
        custom => {
            let (width, height) = custom.split_once(['X', '×'])?;
            let width: f64 = width.trim().parse().ok()?;
            let height: f64 = height.trim().parse().ok()?;
            ((MIN_PAPER..=MAX_PAPER).contains(&width) && (MIN_PAPER..=MAX_PAPER).contains(&height)).then_some(P2(width, height))
        }
    }
}

/// Where a viewport title's name and automatic scale sit on the line under the name: at its left end, centred on it or at its right end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleAlign {
    #[default]
    Left,
    #[serde(alias = "centre")]
    Center,
    Right,
}

impl TitleAlign {
    pub const ALL: [TitleAlign; 3] = [TitleAlign::Left, TitleAlign::Center, TitleAlign::Right];

    /// Its name, as a project file and a command write it.
    pub fn word(self) -> &'static str {
        match self {
            TitleAlign::Left => "left",
            TitleAlign::Center => "center",
            TitleAlign::Right => "right",
        }
    }

    /// The one `word` names; `centre` is accepted too.
    pub fn parse(s: &str) -> Option<TitleAlign> {
        match s {
            "left" => Some(TitleAlign::Left),
            "center" | "centre" => Some(TitleAlign::Center),
            "right" => Some(TitleAlign::Right),
            _ => None,
        }
    }
}

/// A view on a sheet: a level's plan, a section, an elevation, a schedule or a 3D view, its middle
/// `at` mm from the paper's bottom left corner, at 1 : `scale` (a schedule keeps its own size).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub sheet: Guid,
    pub view: Guid,
    /// Its viewport type, naming how its title shows and is lettered. Empty only in a file from before viewport types;
    /// [`Model::migrate`] names one from the title settings it held.
    #[serde(rename = "type", default)]
    pub type_name: String,
    pub at: P2,
    pub scale: f64,
    /// Degrees counter-clockwise about `at`, in `[0, 360)`: how far it is turned on its sheet. Written only when it
    /// isn't 0, one of FORMAT 21's.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// Whether it takes its view's scale as that changes, as a viewport placed without one does; one placed at a
    /// scale of its own (`place` with `scale`) keeps it, and `scale` leaves it where it is. Written only when off, one of
    /// FORMAT 18's.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub follow_scale: bool,
    /// A section's number on this sheet, if given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_number: Option<u64>,
    /// Paper mm added to the title's base place: +x right, +y up. Held by the viewport itself, so every viewport's
    /// title can sit where its sheet needs it; written only when not zero, one of FORMAT 22's.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub title_offset: P2,
}

/// `degrees` brought into `[0, 360)`, counter-clockwise: what a viewport's `angle` is kept as. A number that isn't
/// finite is returned as it is, for `Model::check` to refuse.
pub fn normalize_angle(degrees: f64) -> f64 {
    if !degrees.is_finite() {
        return degrees;
    }
    let a = degrees.rem_euclid(360.0);
    if a == 360.0 { 0.0 } else { a }
}

/// A pattern for the element of any run category, its run bound as `$r`: a tab adds its categories here, and every place
/// that treats runs alike takes them.
macro_rules! run_arm {
    ($r:pat) => {
        Element::Beam($r)
            | Element::StripFooting($r)
            | Element::Pipe($r)
            | Element::Duct($r)
            | Element::Conduit($r)
            | Element::CableTray($r)
            | Element::Wire($r)
            | Element::DownConductor($r)
            | Element::GroundConductor($r)
            | Element::Cable($r)
            | Element::Curb($r)
    };
}
pub(crate) use run_arm;

/// The references of `$e` (an element, by `&` or `&mut` as `$($m)?` says), each given to `$f`.
macro_rules! visit_refs {
    ($e:expr, $f:expr, $($m:tt)?) => {{
        let f: &mut dyn FnMut(& $($m)? Guid) = $f;
        match $e {
            // A view's graphics, as `views_graphics` gives them.
            Element::Level(Level { underlay, view_range, scope_box, view_scope_box, .. }) => {
                if let Some(u) = underlay { f(& $($m)? u.view) }
                if let Some(g) = scope_box { f(g) }
                if let Some(g) = view_scope_box { f(g) }
                // The levels its view range's planes are measured from.
                for b in [& $($m)? view_range.top_from, & $($m)? view_range.bottom_from, & $($m)? view_range.depth_from] {
                    if let crate::view_range::Base::Level(g) = b { f(g) }
                }
            }
            Element::Section(Section { underlay, scope_box, .. }) | Element::Elevation(Section { underlay, scope_box, .. }) => {
                if let Some(u) = underlay { f(& $($m)? u.view) }
                if let Some(g) = scope_box { f(g) }
            }
            Element::View3D(v) => {
                if let Some(g) = & $($m)? v.scope_box { f(g) }
                if let Some(wp) = & $($m)? v.work_plane {
                    if let Some(g) = & $($m)? wp.level {
                        f(g)
                    }
                    if let Some(g) = & $($m)? wp.ref_plane {
                        f(g)
                    }
                }
            }
            Element::PanelSchedule(ps) => f(& $($m)? ps.panel),
            Element::RebarDetail(rd) => f(& $($m)? rd.host),
            Element::Schedule(sc) => {
                if let Some(t) = & $($m)? sc.takeoff
                    && let Some(g) = & $($m)? t.level
                {
                    f(g)
                }
            }
            Element::Grid(g) => {
                if let Some(b) = & $($m)? g.scope_box { f(b) }
            }
            Element::ScopeBox(b) => {
                for g in & $($m)? b.hidden_in { f(g) }
                for g in & $($m)? b.shown_in { f(g) }
            }
            Element::RefPlane(_) | Element::Sheet(_) | Element::Link(_) | Element::ProjectInfo(_) | Element::Toposurface(_) | Element::DraftingView(_) => {}
            Element::PlanView(v) => {
                f(& $($m)? v.level);
                if let Some(g) = & $($m)? v.scope_box { f(g) }
                if let Some(g) = & $($m)? v.parent { f(g) }
                if let Some(u) = & $($m)? v.underlay { f(& $($m)? u.view) }
                for b in [& $($m)? v.view_range.top_from, & $($m)? v.view_range.bottom_from, & $($m)? v.view_range.depth_from] {
                    if let crate::view_range::Base::Level(g) = b { f(g) }
                }
            }
            Element::DetailView(v) => {
                f(& $($m)? v.parent);
                if let Some(g) = & $($m)? v.target { f(g) }
            }
            Element::Wall(w) => {
                f(& $($m)? w.level);
                if let Some(g) = & $($m)? w.top_level { f(g) }
                if let Some(g) = & $($m)? w.attach_top { f(g) }
                if let Some(g) = & $($m)? w.attach_base { f(g) }
                for g in & $($m)? w.void_cuts { f(g) }
                for g in & $($m)? w.joined_by { f(g) }
                if let Some(p) = & $($m)? w.panel_of { f(& $($m)? p.host) }
            }
            Element::Floor(Floor { level, joined_by, void_cuts, hardscape, sketch, .. }) => {
                f(level);
                for g in joined_by { f(g) }
                for g in void_cuts { f(g) }
                if let Some(h) = hardscape {
                    if let Some(g) = & $($m)? h.ground { f(g) }
                }
                // The walls its Pick Walls lines follow.
                for l in sketch {
                    if let Some(p) = & $($m)? l.picked { f(& $($m)? p.wall) }
                }
            }
            Element::Ceiling(Ceiling { level, joined_by, void_cuts, sketch, .. }) => {
                f(level);
                for g in joined_by { f(g) }
                for g in void_cuts { f(g) }
                // The walls its Pick Walls lines follow.
                for l in sketch {
                    if let Some(p) = & $($m)? l.picked { f(& $($m)? p.wall) }
                }
            }
            Element::Room(Room { level, top_level, floor, ceiling, .. }) => {
                f(level);
                if let Some(g) = top_level { f(g) }
                if let Finish::Connected(g) = floor { f(g) }
                if let Finish::Connected(g) = ceiling { f(g) }
            }
            Element::Shaft(Shaft { level, top_level, .. })
            | Element::Mass(Mass { level, top_level, .. })
            | Element::Stair(Stair { level, top_level, .. })
            | Element::Ramp(Ramp { level, top_level, .. }) => {
                f(level);
                if let Some(g) = top_level { f(g) }
            }
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
                f(& $($m)? c.level);
                if let Some(g) = & $($m)? c.top_level { f(g) }
                if let Some(g) = & $($m)? c.attach_top { f(g) }
                if let Some(g) = & $($m)? c.attach_base { f(g) }
            }
            Element::Door(o) | Element::Window(o) => f(& $($m)? o.host),
            Element::Dimension(d) => {
                f(& $($m)? d.level);
                if let Some(g) = & $($m)? d.view { f(g) }
                // A reference to a linked model's element points at its link: its `id` is the linked file's.
                for r in & $($m)? d.refs {
                    match & $($m)? r.link {
                        Some(link) => f(link),
                        None => f(& $($m)? r.id),
                    }
                }
            }
            Element::Tag(t) => {
                f(& $($m)? t.host);
                if let Some(g) = & $($m)? t.view { f(g) }
            }
            Element::Dimension3D(d) => f(& $($m)? d.view),
            Element::Viewport(v) => {
                f(& $($m)? v.sheet);
                f(& $($m)? v.view);
            }
            run_arm!(r) => f(& $($m)? r.level),
            Element::Nested(n) => {
                f(& $($m)? n.host);
                f(& $($m)? n.level);
            }
            Element::Component(c) => {
                f(& $($m)? c.level);
                for g in & $($m)? c.void_cuts { f(g) }
                if let Some(Hosted { host: HostRef::Plane(g) | HostRef::Face { element: g, .. }, .. }) = & $($m)? c.host { f(g) }
                if let Some(p) = & $($m)? c.panel
                    && let Some(g) = & $($m)? p.supply_from
                {
                    f(g)
                }
                if let Some(fit) = & $($m)? c.fitting {
                    for slot in & $($m)? fit.joins { if let Some(g) = slot { f(g) } }
                }
            }
            Element::Railing(r) => {
                f(& $($m)? r.level);
                if let Some(g) = & $($m)? r.host { f(g) }
                for g in & $($m)? r.hosts { f(g) }
            }
            Element::Roof(r) => {
                f(& $($m)? r.level);
                if let Some(g) = & $($m)? r.join { f(g) }
                for g in & $($m)? r.joined_by { f(g) }
                for g in & $($m)? r.void_cuts { f(g) }
                // The walls its Pick Walls lines follow.
                for l in & $($m)? r.sketch {
                    if let Some(p) = & $($m)? l.picked { f(& $($m)? p.wall) }
                }
            }
            Element::Text(n) => f(& $($m)? n.view),
            Element::Annotation(a) => f(& $($m)? a.view),
            Element::Table(t) => f(& $($m)? t.view),
            Element::GraphicLegend(g) => f(& $($m)? g.view),
            Element::NorthArrow(n) => f(& $($m)? n.view),
            Element::DetailLine(l) => f(& $($m)? l.view),
            Element::FilledRegion(r) => f(& $($m)? r.view),
            Element::DetailGroup(g) => {
                f(& $($m)? g.view);
                for s in & $($m)? g.members {
                    if !s.element.is_nil() { f(& $($m)? s.element) }
                }
            }
            Element::ModelGroup(g) => {
                f(& $($m)? g.level);
                for l in & $($m)? g.levels {
                    f(l)
                }
                for s in & $($m)? g.members {
                    if !s.element.is_nil() { f(& $($m)? s.element) }
                }
            }
            Element::RepeatingDetail(r) => f(& $($m)? r.view),
            Element::Array(a) => {
                if let Some(h) = & $($m)? a.host { f(h) }
                for g in & $($m)? a.members {
                    if !g.is_nil() { f(g) }
                }
            }
            Element::Spot(s) => {
                f(& $($m)? s.view);
                if let Some(g) = & $($m)? s.host { f(g) }
            }
            Element::PointCloud(pc) => f(& $($m)? pc.level),
            Element::CadImport(ci) => {
                f(& $($m)? ci.level);
                if let Some(g) = & $($m)? ci.view { f(g) }
            }
            Element::Image(im) => {
                f(& $($m)? im.level);
                if let Some(g) = & $($m)? im.view { f(g) }
            }
            Element::RoomSeparator(rs) => f(& $($m)? rs.level),
            Element::AreaLine(l) => {
                f(& $($m)? l.level);
                if let Some(p) = & $($m)? l.picked { f(& $($m)? p.wall) }
            }
            Element::Area(a) => f(& $($m)? a.level),
            Element::PropertyLine(pl) => f(& $($m)? pl.level),
            Element::PlantingArea(a) => {
                f(& $($m)? a.level);
                if let Some(h) = & $($m)? a.host {
                    f(h);
                }
            }
            Element::Toposolid(t) => {
                f(& $($m)? t.level);
                if let Some(h) = & $($m)? t.host {
                    f(h);
                }
                for g in & $($m)? t.excavated_by { f(g) }
                for g in & $($m)? t.dug_open { f(g) }
                for g in & $($m)? t.filled_under { f(g) }
                if let Some(g) = & $($m)? t.graded_from {
                    f(g);
                }
            }
            Element::Soffit(so) => {
                f(& $($m)? so.level);
                for k in & $($m)? so.locks { f(& $($m)? k.host) }
            }
            Element::Downspout(d) => {
                f(& $($m)? d.roof);
                f(& $($m)? d.level);
                if let Some(g) = & $($m)? d.wall { f(g) }
            }
            Element::Circuit(c) => {
                f(& $($m)? c.panel);
                for g in & $($m)? c.devices {
                    f(g)
                }
            }
            Element::Rebar(rb) => {
                f(& $($m)? rb.level);
                if let Some(g) = & $($m)? rb.host { f(g) }
            }
            Element::FramingMember(mb) => {
                if let Some(g) = & $($m)? mb.host { f(g) }
                if let Some(g) = & $($m)? mb.system { f(g) }
            }
            Element::FramingSystem(sys) => {
                if let Some(g) = & $($m)? sys.host { f(g) }
                for g in & $($m)? sys.members {
                    f(g)
                }
            }
        }
    }};
}

/// A framing system's type: its kind, the rule it starts from, and the section of each role's members, so switching an
/// existing system to another type changes what it is configured to build without moving its contour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FramingSystemType {
    pub kind: SystemKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framing_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// The section of each role's members (`stud`, `joist`, `rafter`…), by the role's name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sections: BTreeMap<String, MemberSection>,
}

impl Default for FramingSystemType {
    fn default() -> Self {
        FramingSystemType {
            kind: SystemKind::Manual,
            framing_type: None,
            spacing: None,
            thickness: None,
            depth: None,
            header_height: None,
            material: None,
            density: None,
            direction: None,
            sections: BTreeMap::new(),
        }
    }
}

impl FramingSystemType {
    /// The rule a system of this type starts from: the Framing Type it names, with this type's direction, and its old fields
    /// where a file still has them (one made before the Framing Type was required).
    pub fn rule(&self, m: &Model) -> FramingRule {
        let ft = self.framing_type.as_deref().and_then(|n| m.types.framing.get(n));
        FramingRule {
            framing_type: self.framing_type.clone().filter(|n| !n.is_empty()),
            spacing: ft.map(|t| t.spacing).or(self.spacing),
            thickness: ft.map(|t| t.thickness).or(self.thickness),
            depth: ft.map(|t| t.depth).or(self.depth),
            header_height: self.header_height,
            openings: None,
            direction: ft.and_then(|t| t.direction.clone()).or_else(|| self.direction.clone()),
            offset: None,
            length: None,
            material: ft.and_then(|t| t.material.clone()).or_else(|| self.material.clone()),
            density: self.density,
        }
    }
}

/// The section of one role's framing members, as its Framing System type sets it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MemberSection {
    pub width: f64,
    pub depth: f64,
    pub plies: u32,
    pub plies_axis: PliesAxis,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub material: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
}

impl Default for MemberSection {
    fn default() -> Self {
        MemberSection { width: 38.0, depth: 89.0, plies: 1, plies_axis: PliesAxis::Width, material: String::new(), density: None }
    }
}

/// A framing member: one piece of a wall's, a floor's or a roof's framing, placed in the model rather than worked out
/// from what it frames. Its axis runs from `start` to `end`; `width_axis` and `depth_axis` are unit directions square to
/// that axis and to each other, its section laid out along them. `plies` pieces stand side by side along `width_axis`, or
/// stacked along `depth_axis` when `plies_axis` is `depth`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FramingMember {
    /// Its key in its system: `stud/0`, `header/<guid>`… A key is one member's within its system, and stays with the
    /// member when a command changes it by key.
    pub key: String,
    pub role: crate::framing::Role,
    /// The wall, floor or roof it belongs to, where it belongs to one.
    #[serde(default)]
    pub host: Option<Guid>,
    /// The framing system it is in, where it is in one.
    #[serde(default)]
    pub system: Option<Guid>,
    /// The axis it runs along, mm.
    pub start: [f64; 3],
    pub end: [f64; 3],
    /// One ply's section, mm.
    pub width: f64,
    pub depth: f64,
    #[serde(default = "one_ply")]
    pub plies: u32,
    #[serde(default)]
    pub plies_axis: PliesAxis,
    /// The unit direction its width runs in, square to its axis.
    pub width_axis: [f64; 3],
    /// The unit direction its depth runs in, square to its axis and to `width_axis`.
    pub depth_axis: [f64; 3],
    /// A material of the project's library, usually `Timber`.
    #[serde(default)]
    pub material: String,
    /// Its density, kg/m³; none, so it has no mass.
    #[serde(default)]
    pub density: Option<f64>,
    /// Its values of the project's parameters.
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
}

fn one_ply() -> u32 {
    1
}

impl FramingMember {
    /// Its axis from `start` to `end`, as a vector.
    pub fn axis(&self) -> [f64; 3] {
        std::array::from_fn(|i| self.end[i] - self.start[i])
    }

    /// Its length along its axis, mm.
    pub fn length(&self) -> f64 {
        let a = self.axis();
        (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
    }

    /// Its full width across its plies, mm.
    pub fn full_width(&self) -> f64 {
        match self.plies_axis {
            PliesAxis::Width => self.width * f64::from(self.plies),
            PliesAxis::Depth => self.width,
        }
    }

    /// Its full depth across its plies, mm.
    pub fn full_depth(&self) -> f64 {
        match self.plies_axis {
            PliesAxis::Width => self.depth,
            PliesAxis::Depth => self.depth * f64::from(self.plies),
        }
    }

    /// Its volume, mm³.
    pub fn volume(&self) -> f64 {
        self.width * self.depth * f64::from(self.plies) * self.length()
    }

    /// Its mass, kg: its volume in m³ times its density; none without one.
    pub fn mass(&self) -> Option<f64> {
        self.density.map(|d| self.volume() / 1e9 * d)
    }

    /// Its section as a schedule shows it: `38 x 89`, or `2 x 38 x 184` for two plies.
    pub fn section(&self) -> String {
        let number = |x: f64| {
            let r = (x * 1000.0).round() / 1000.0 + 0.0;
            if r.fract() == 0.0 { format!("{r:.0}") } else { format!("{r}") }
        };
        match self.plies {
            1 => format!("{} x {}", number(self.width), number(self.depth)),
            n => format!("{n} x {} x {}", number(self.width), number(self.depth)),
        }
    }

    /// Its eight corners, the four at `start` then the four at `end`.
    pub fn corners(&self) -> [[f64; 3]; 8] {
        let (w, d) = (self.full_width() / 2.0, self.full_depth() / 2.0);
        let mut out = [[0.0; 3]; 8];
        for (i, at) in [self.start, self.end].into_iter().enumerate() {
            for (k, (sw, sd)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
                for j in 0..3 {
                    out[i * 4 + k][j] = at[j] + w * sw * self.width_axis[j] + d * sd * self.depth_axis[j];
                }
            }
        }
        out
    }

    /// A plane at height `z` cut through its box, in plan: a few points, counter-clockwise, or none where the plane misses
    /// it.
    pub fn cut_at(&self, z: f64) -> Vec<crate::geom::P2> {
        let c = self.corners();
        let edges = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
        let mut pts = Vec::new();
        for (a, b) in edges {
            let (p, q) = (c[a], c[b]);
            if (p[2] - z).abs() < TOL {
                pts.push(crate::geom::P2(p[0], p[1]));
            }
            if (p[2] < z) != (q[2] < z) {
                let t = (z - p[2]) / (q[2] - p[2]);
                pts.push(crate::geom::P2(p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t));
            }
        }
        crate::geom::hull(pts)
    }
}

/// Which way the plies of a framing member are laid: side by side along its width, or stacked along its depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PliesAxis {
    #[default]
    Width,
    Depth,
}

/// What a framing system is of: a wall, a floor's joists, a roof's rafters, or members placed by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SystemKind {
    Wall,
    Joists,
    Rafters,
    Manual,
}

impl SystemKind {
    pub const ALL: [SystemKind; 4] = [SystemKind::Wall, SystemKind::Joists, SystemKind::Rafters, SystemKind::Manual];

    pub fn name(self) -> &'static str {
        match self {
            SystemKind::Wall => "wall",
            SystemKind::Joists => "joists",
            SystemKind::Rafters => "rafters",
            SystemKind::Manual => "manual",
        }
    }

    pub fn parse(name: &str) -> Option<SystemKind> {
        SystemKind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// The rule a framing system was generated by: what a plugin asked for. The core keeps it as it is and never works it out
/// again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FramingRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framing_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_height: Option<f64>,
    /// The openings the framing was laid out round, as the plugin wrote them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openings: Option<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
}

/// A framing system: the owner of a set of framing members, on a wall, a floor or a roof, or along a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FramingSystem {
    pub name: String,
    /// Its type, one of the project's Framing System types; none, its settings stand as it has them.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    /// The wall, floor or roof it frames, if any.
    #[serde(default)]
    pub host: Option<Guid>,
    /// The axis of a system of beams, if any: its two ends in plan. A system has a host or a path, never both.
    #[serde(default)]
    pub path: Option<[crate::geom::P2; 2]>,
    /// Where a manual system stands in plan, for its dashed contour when it has no members; none, the project origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    /// Its editable box, once its grips are dragged; none, the box its host, path, members or `at` gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<[[f64; 3]; 2]>,
    /// Its own contour in plan, drawn by `edit_boundary` like a floor's; none, the contour its host, path, members or `at`
    /// gives. Any simple polygon, not only a rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<crate::geom::P2>>,
    /// Holes in its contour, as a floor's openings: no member is laid in them. Only with an `outline`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<crate::geom::P2>>,
    pub kind: SystemKind,
    #[serde(default)]
    pub rule: FramingRule,
    /// Its members, by GUID, as the members' own `system` fields say.
    #[serde(default)]
    pub members: Vec<Guid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "category", rename_all = "lowercase")]
#[allow(clippy::large_enum_variant)]
pub enum Element {
    Level(Level),
    Grid(Grid),
    /// A reference plane of the project, which work plane-based components are hosted on.
    #[serde(rename = "refplane")]
    RefPlane(ReferencePlane),
    Wall(Wall),
    Floor(Floor),
    Ceiling(Ceiling),
    Shaft(Shaft),
    Mass(Mass),
    /// A solid topographic element: the site's ground, on a level.
    Toposolid(Toposolid),
    /// A roof soffit (Revit's Roof: Soffit, category Roof Soffits): a sketched slab under a roof's eaves ([`crate::soffit`]).
    Soffit(crate::soffit::Soffit),
    /// A downspout: a pipe from a roof's gutter down to the ground ([`crate::downspout`]).
    Downspout(crate::downspout::Downspout),
    Door(Opening),
    Window(Opening),
    Room(Room),
    /// A room separation line: it bounds rooms and builds nothing.
    #[serde(rename = "roomseparator")]
    RoomSeparator(RoomSeparator),
    /// An area: what a loop of its set's area lines covers, named and totalled.
    Area(crate::areas::Area),
    /// An area line: it bounds the areas of its set and builds nothing.
    #[serde(rename = "arealine")]
    AreaLine(crate::areas::AreaLine),
    PropertyLine(PropertyLine),
    /// A planting area: a boundary planted with a mix of plants, each worked out and none kept.
    #[serde(rename = "plantingarea")]
    PlantingArea(PlantingArea),
    Dimension(Dimension),
    /// A dimension in a 3D view, between points or edges of the model.
    Dimension3D(Dimension3D),
    Tag(Tag),
    Section(Section),
    Elevation(Section),
    Sheet(Sheet),
    Viewport(Viewport),
    Column(Column),
    /// A column of the structure: the same shape as an architectural one, its own category and types.
    StructuralColumn(Column),
    /// An isolated (pad) footing: a column laid flat, its `height` its thickness.
    Footing(Column),
    Beam(Run),
    StripFooting(Run),
    Pipe(Run),
    Duct(Run),
    Conduit(Run),
    CableTray(Run),
    Wire(Run),
    DownConductor(Run),
    GroundConductor(Run),
    Cable(Run),
    /// A curb (a kerb): a run along the edge of paving or ground, its section a curb's shape (`profiles::Shape`), its
    /// top the height it was placed at.
    Curb(Run),
    /// A reinforcing bar in a concrete element, bent along its points.
    Rebar(Rebar),
    Component(Component),
    /// A shared nested instance of a component's family, an element of its own (T6b): worked out from its host after every
    /// command. Ordinary project files omit them. Central snapshots retain their IDs (`crate::nested_elements`).
    Nested(crate::nested_elements::NestedElement),
    Stair(Stair),
    Ramp(Ramp),
    Railing(Railing),
    Roof(Roof),
    Text(Note),
    /// An annotation family placed in a sheet or a flat view; of Revit's Annotation Symbols.
    Annotation(Annotation),
    /// A table, a legend or a numbered note block: an annotation of a sheet or a view.
    Table(crate::table::Table),
    /// One door's or window's front elevation placed in a drafting view.
    #[serde(rename = "graphiclegend")]
    GraphicLegend(crate::table::GraphicLegend),
    /// A detail line: drawn in one view, in a line style; of the Lines category, as Revit's.
    #[serde(rename = "line")]
    DetailLine(DetailLine),
    /// A filled region: a sketch's outlines in one view, filled as its type says; of Revit's Filled Region.
    #[serde(rename = "region")]
    FilledRegion(FilledRegion),
    /// A detail group placed in one view: its type's lines, regions and notes, moved and turned; of Revit's Detail Groups.
    #[serde(rename = "detailgroup")]
    DetailGroup(DetailGroup),
    /// A model group placed on a level: its members model elements, held to its type; of Revit's Model Groups.
    #[serde(rename = "modelgroup")]
    ModelGroup(ModelGroup),
    /// An array of groups ([`crate::array`]), as Revit's Group and Associate keeps one: its items are groups of one type.
    Array(crate::array::Array),
    /// A detail group repeated along a line in one view; of Revit's Repeating Detail.
    #[serde(rename = "repeatingdetail")]
    RepeatingDetail(RepeatingDetail),
    Spot(Spot),
    /// A terrain surface brought in from other software, kept as it came.
    Toposurface(crate::site::toposurface::Toposurface),
    #[serde(rename = "northarrow")]
    NorthArrow(NorthArrow),
    Schedule(Schedule),
    View3D(View3D),
    PlanView(PlanView),
    /// A detail view: a fragment of a plan, section or elevation, at its own scale (`detail_view`).
    #[serde(rename = "detail")]
    DetailView(DetailView),
    /// A drafting view: drawing of the project's own, in its own 2D coordinates, showing no model (`drafting_view`).
    #[serde(rename = "drafting")]
    DraftingView(DraftingView),
    Link(Link),
    /// A scan placed in the model.
    PointCloud(PointCloud),
    /// A CAD drawing placed in the model.
    CadImport(CadImport),
    /// A picture placed in a plan.
    Image(PlacedImage),
    /// An electrical circuit: devices on a distribution board, behind one breaker.
    Circuit(crate::electrical::Circuit),
    /// A distribution board's load schedule, a view of its own.
    PanelSchedule(crate::panel_schedule::PanelSchedule),
    /// A reinforced member's detail drawing, a view of its own that goes on a sheet: its bars' sets tagged, its sections and its
    /// steel list, drawn from the member and its bars as they are ([`crate::rebar_detail`]).
    RebarDetail(crate::rebar_detail::RebarDetail),
    /// The project's information (Revit's Project Information): one in a project at most.
    #[serde(rename = "project")]
    ProjectInfo(crate::project_info::ProjectInfo),
    /// A framing member: one stud, plate, joist or rafter placed in the model.
    #[serde(rename = "structuralframing")]
    FramingMember(FramingMember),
    /// A framing system: the owner of a set of framing members.
    #[serde(rename = "framingsystem")]
    FramingSystem(FramingSystem),
    /// A scope box ([`crate::scope_box`]): an outline in plan between two heights that grids, levels and views follow.
    ScopeBox(crate::scope_box::ScopeBox),
}

impl Element {
    /// Its own values of parameters: the project's, and a component's family's.
    pub fn params(&self) -> Option<&BTreeMap<String, serde_json::Value>> {
        match self {
            Element::Wall(Wall { params, .. })
            | Element::Floor(Floor { params, .. })
            | Element::Ceiling(Ceiling { params, .. })
            | Element::Roof(Roof { params, .. })
            | Element::Mass(Mass { params, .. })
            | Element::Toposolid(Toposolid { params, .. })
            | Element::Soffit(crate::soffit::Soffit { params, .. })
            | Element::Downspout(crate::downspout::Downspout { params, .. })
            | Element::Toposurface(crate::site::toposurface::Toposurface { params, .. })
            | Element::Door(Opening { params, .. })
            | Element::Window(Opening { params, .. })
            | Element::Room(Room { params, .. })
            | Element::Column(Column { params, .. })
            | Element::StructuralColumn(Column { params, .. })
            | Element::Footing(Column { params, .. })
            | run_arm!(Run { params, .. })
            | Element::Component(Component { params, .. })
            | Element::Annotation(Annotation { params, .. })
            | Element::Stair(Stair { params, .. })
            | Element::Ramp(Ramp { params, .. })
            | Element::Railing(Railing { params, .. })
            | Element::FramingMember(FramingMember { params, .. })
            | Element::Sheet(Sheet { params, .. })
            | Element::ProjectInfo(crate::project_info::ProjectInfo { params, .. }) => Some(params),
            // A shared nested instance's are its host's phases and design option, worked out from it: never changed on it.
            Element::Nested(crate::nested_elements::NestedElement { params, .. }) => Some(params),
            _ => None,
        }
    }

    /// The explicit cutters of an occurrence, or None for a category Cut Geometry cannot cut.
    pub fn void_cuts(&self) -> Option<&[Guid]> {
        match self {
            Element::Wall(Wall { void_cuts, .. })
            | Element::Floor(Floor { void_cuts, .. })
            | Element::Roof(Roof { void_cuts, .. })
            | Element::Ceiling(Ceiling { void_cuts, .. })
            | Element::Component(Component { void_cuts, .. }) => Some(void_cuts),
            _ => None,
        }
    }

    pub(crate) fn void_cuts_mut(&mut self) -> Option<&mut Vec<Guid>> {
        match self {
            Element::Wall(Wall { void_cuts, .. })
            | Element::Floor(Floor { void_cuts, .. })
            | Element::Roof(Roof { void_cuts, .. })
            | Element::Ceiling(Ceiling { void_cuts, .. })
            | Element::Component(Component { void_cuts, .. }) => Some(void_cuts),
            _ => None,
        }
    }

    /// The walls, floors, roofs and ceilings Join Geometry cuts it with (T23); none for another kind of element.
    pub fn joined_by(&self) -> &[Guid] {
        match self {
            Element::Wall(Wall { joined_by, .. })
            | Element::Floor(Floor { joined_by, .. })
            | Element::Ceiling(Ceiling { joined_by, .. })
            | Element::Roof(Roof { joined_by, .. }) => joined_by,
            _ => &[],
        }
    }

    /// [`Element::joined_by`], to change: none for an element Join Geometry doesn't join.
    pub fn joined_by_mut(&mut self) -> Option<&mut Vec<Guid>> {
        match self {
            Element::Wall(Wall { joined_by, .. })
            | Element::Floor(Floor { joined_by, .. })
            | Element::Ceiling(Ceiling { joined_by, .. })
            | Element::Roof(Roof { joined_by, .. }) => Some(joined_by),
            _ => None,
        }
    }

    /// Whether Join Geometry joins it: a wall, a floor, a roof or a ceiling.
    pub fn joinable(&self) -> bool {
        matches!(self, Element::Wall(_) | Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_))
    }

    /// Its own values of parameters, to change.
    pub fn params_mut(&mut self) -> Option<&mut BTreeMap<String, serde_json::Value>> {
        match self {
            Element::Wall(Wall { params, .. })
            | Element::Floor(Floor { params, .. })
            | Element::Ceiling(Ceiling { params, .. })
            | Element::Roof(Roof { params, .. })
            | Element::Mass(Mass { params, .. })
            | Element::Toposolid(Toposolid { params, .. })
            | Element::Soffit(crate::soffit::Soffit { params, .. })
            | Element::Downspout(crate::downspout::Downspout { params, .. })
            | Element::Toposurface(crate::site::toposurface::Toposurface { params, .. })
            | Element::Door(Opening { params, .. })
            | Element::Window(Opening { params, .. })
            | Element::Room(Room { params, .. })
            | Element::Column(Column { params, .. })
            | Element::StructuralColumn(Column { params, .. })
            | Element::Footing(Column { params, .. })
            | run_arm!(Run { params, .. })
            | Element::Component(Component { params, .. })
            | Element::Annotation(Annotation { params, .. })
            | Element::Stair(Stair { params, .. })
            | Element::Ramp(Ramp { params, .. })
            | Element::Railing(Railing { params, .. })
            | Element::FramingMember(FramingMember { params, .. })
            | Element::Sheet(Sheet { params, .. })
            | Element::ProjectInfo(crate::project_info::ProjectInfo { params, .. }) => Some(params),
            _ => None,
        }
    }

    /// Every element it points at, by GUID, each given to `f`, which may put another in its place: its levels, its
    /// host, what it measures or is attached to, its view, its sheet, the elements its graphics override, and the mass a
    /// mark in its `params` names.
    pub fn refs_mut(&mut self, f: &mut dyn FnMut(&mut Guid)) {
        visit_refs!(self, f, mut);
        if let Some(params) = self.params_mut() {
            crate::massing::refs_mut(params, f);
        }
        if let Some(heads) = crate::level_heads::of_element_mut(self) {
            *heads = std::mem::take(heads)
                .into_iter()
                .map(|(mut k, v)| {
                    f(&mut k);
                    (k, v)
                })
                .collect();
        }
        if let Some(g) = graphics::graphics_mut(self) {
            // Its keys: taken out, each given to `f`, and put back.
            g.elements = std::mem::take(&mut g.elements)
                .into_iter()
                .map(|(mut k, v)| {
                    f(&mut k);
                    (k, v)
                })
                .collect();
        }
    }

    /// The shape another program drew it in, where it is of a kind that may carry one and does ([`ImportedShape`]).
    pub fn imported(&self) -> Option<&ImportedShape> {
        match self {
            Element::Wall(w) => w.imported.as_ref(),
            Element::Floor(f) => f.imported.as_ref(),
            Element::Roof(r) => r.imported.as_ref(),
            Element::Ceiling(c) => c.imported.as_ref(),
            Element::Column(c) | Element::StructuralColumn(c) => c.imported.as_ref(),
            Element::Beam(r) | Element::Pipe(r) | Element::Duct(r) | Element::CableTray(r) => r.imported.as_ref(),
            _ => None,
        }
    }

    /// Where its imported shape is held, for a kind that may carry one: a wall, a floor, a roof, a ceiling, a column, a
    /// structural column, a beam, a pipe, a duct or a cable tray. None for any other kind.
    pub fn imported_mut(&mut self) -> Option<&mut Option<ImportedShape>> {
        match self {
            Element::Wall(w) => Some(&mut w.imported),
            Element::Floor(f) => Some(&mut f.imported),
            Element::Roof(r) => Some(&mut r.imported),
            Element::Ceiling(c) => Some(&mut c.imported),
            Element::Column(c) | Element::StructuralColumn(c) => Some(&mut c.imported),
            Element::Beam(r) | Element::Pipe(r) | Element::Duct(r) | Element::CableTray(r) => Some(&mut r.imported),
            _ => None,
        }
    }

    /// Every element it points at, by GUID, as [`Element::refs_mut`] gives them.
    pub fn refs(&self) -> Vec<Guid> {
        let mut out = Vec::new();
        let mut f = |g: &Guid| out.push(*g);
        visit_refs!(self, &mut f,);
        if let Some(params) = self.params() {
            out.extend(crate::massing::refs(params));
        }
        if let Some(g) = graphics::graphics_of_element(self) {
            out.extend(g.elements.keys());
        }
        if let Some(heads) = crate::level_heads::of_element(self) {
            out.extend(heads.keys());
        }
        out
    }

    /// Whether it points at any element of `set`: [`Element::refs`] without making the list.
    pub fn refers_to(&self, set: &BTreeSet<Guid>) -> bool {
        let mut hit = false;
        let mut f = |g: &Guid| hit = hit || set.contains(g);
        visit_refs!(self, &mut f,);
        hit || self.params().is_some_and(|p| crate::massing::refs(p).iter().any(|g| set.contains(g)))
            || graphics::graphics_of_element(self).is_some_and(|g| g.elements.keys().any(|k| set.contains(k)))
            || crate::level_heads::of_element(self).is_some_and(|h| h.keys().any(|k| set.contains(k)))
    }

    /// The family a component or a family's door or window is of, and its type.
    pub fn family(&self) -> Option<(&str, &str)> {
        match self {
            Element::Component(c) => Some((&c.family, &c.type_name)),
            Element::Nested(n) => Some((&n.family, &n.type_name)),
            Element::Annotation(a) => Some((&a.family, &a.type_name)),
            Element::Door(o) | Element::Window(o) => o.family.as_deref().map(|f| (f, o.type_name.as_str())),
            _ => None,
        }
    }

    /// The run a beam or a strip footing is, whatever its category.
    pub fn run(&self) -> Option<&Run> {
        match self {
            run_arm!(r) => Some(r),
            _ => None,
        }
    }

    /// A run of `category` as an element: a beam, a strip footing. None for a category that has no runs.
    pub fn of_run(category: &str, r: Run) -> Option<Element> {
        match category {
            "beam" => Some(Element::Beam(r)),
            "stripfooting" => Some(Element::StripFooting(r)),
            "pipe" => Some(Element::Pipe(r)),
            "duct" => Some(Element::Duct(r)),
            "conduit" => Some(Element::Conduit(r)),
            "cabletray" => Some(Element::CableTray(r)),
            "wire" => Some(Element::Wire(r)),
            "downconductor" => Some(Element::DownConductor(r)),
            "groundconductor" => Some(Element::GroundConductor(r)),
            "cable" => Some(Element::Cable(r)),
            "curb" => Some(Element::Curb(r)),
            _ => None,
        }
    }

    /// The run to change.
    pub fn run_mut(&mut self) -> Option<&mut Run> {
        match self {
            run_arm!(r) => Some(r),
            _ => None,
        }
    }

    /// The column an architectural column, a structural one or an isolated footing is, whatever its category.
    pub fn column(&self) -> Option<&Column> {
        match self {
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => Some(c),
            _ => None,
        }
    }

    /// The column to change.
    pub fn column_mut(&mut self) -> Option<&mut Column> {
        match self {
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => Some(c),
            _ => None,
        }
    }

    /// The kind of family a door or a window is of.
    pub fn hosted_category(&self) -> Option<crate::family::Category> {
        match self {
            Element::Door(_) => Some(crate::family::Category::Door),
            Element::Window(_) => Some(crate::family::Category::Window),
            _ => None,
        }
    }

    /// The name of its family, to change.
    pub fn family_mut(&mut self) -> Option<&mut String> {
        match self {
            Element::Component(c) => Some(&mut c.family),
            Element::Annotation(a) => Some(&mut a.family),
            Element::Door(o) | Element::Window(o) => o.family.as_mut(),
            _ => None,
        }
    }

    pub fn category(&self) -> &'static str {
        match self {
            Element::Text(_) => "text",
            Element::Annotation(_) => "annotation",
            Element::Table(_) => "table",
            Element::GraphicLegend(_) => "graphiclegend",
            Element::DetailLine(_) => "line",
            Element::FilledRegion(_) => "region",
            Element::DetailGroup(_) => "detailgroup",
            Element::ModelGroup(_) => "modelgroup",
            Element::Array(_) => "array",
            Element::RepeatingDetail(_) => "repeatingdetail",
            Element::Spot(sp) if sp.coordinate => "spotcoordinate",
            Element::Spot(_) => "spot",
            Element::NorthArrow(_) => "northarrow",
            Element::ScopeBox(_) => "scopebox",
            Element::Link(_) => "link",
            Element::PointCloud(_) => "pointcloud",
            Element::CadImport(_) => "cadimport",
            Element::Image(_) => "image",
            Element::ProjectInfo(_) => crate::project_info::CATEGORY,
            Element::Schedule(_) => "schedule",
            Element::View3D(_) => "view3d",
            Element::PlanView(_) => "planview",
            Element::DetailView(_) => "detail",
            Element::DraftingView(_) => "drafting",
            Element::Level(_) => "level",
            Element::Grid(_) => "grid",
            Element::RefPlane(_) => "refplane",
            Element::Wall(_) => "wall",
            Element::Floor(f) if f.hardscape.is_some() => "hardscape",
            Element::Floor(_) => "floor",
            Element::Ceiling(_) => "ceiling",
            Element::Shaft(_) => "shaft",
            Element::Mass(_) => "mass",
            Element::Toposolid(_) => "toposolid",
            Element::Soffit(_) => "soffit",
            Element::Downspout(_) => "downspout",
            Element::Toposurface(_) => "toposurface",
            Element::Door(_) => "door",
            Element::Window(_) => "window",
            Element::Room(_) => "room",
            Element::RoomSeparator(_) => "roomseparator",
            Element::Area(_) => "area",
            Element::AreaLine(_) => "arealine",
            Element::PropertyLine(_) => "propertyline",
            Element::PlantingArea(_) => "planting",
            Element::Rebar(_) => "rebar",
            Element::Dimension(_) => "dimension",
            Element::Dimension3D(_) => "dimension3d",
            Element::Tag(_) => "tag",
            Element::Circuit(_) => "circuit",
            Element::PanelSchedule(_) => "panelschedule",
            Element::RebarDetail(_) => "rebardetail",
            Element::Section(_) => "section",
            Element::Elevation(_) => "elevation",
            Element::Sheet(_) => "sheet",
            Element::Viewport(_) => "viewport",
            Element::Column(_) => "column",
            Element::StructuralColumn(_) => "structuralcolumn",
            Element::Footing(_) => "footing",
            Element::Beam(_) => "beam",
            Element::StripFooting(_) => "stripfooting",
            Element::Pipe(_) => "pipe",
            Element::Duct(_) => "duct",
            Element::Conduit(_) => "conduit",
            Element::CableTray(_) => "cabletray",
            Element::Wire(_) => "wire",
            Element::DownConductor(_) => "downconductor",
            Element::GroundConductor(_) => "groundconductor",
            Element::Cable(_) => "cable",
            Element::Curb(_) => "curb",
            // Scheduled, counted and tagged as the components are.
            Element::Component(_) | Element::Nested(_) => "component",
            Element::Stair(_) => "stair",
            Element::Ramp(_) => "ramp",
            Element::Railing(_) => "railing",
            Element::Roof(_) => "roof",
            Element::FramingMember(_) => "structuralframing",
            Element::FramingSystem(_) => "framingsystem",
        }
    }
}

/// A wall type: how thick its walls are and, a compound one, its layers from the exterior side in,
/// which make up that thickness. Its core runs from its first structure layer to its last (all of
/// it, without one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallType {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// A curtain wall's pattern: its panels and mullions make it up, and its `thickness` is theirs, worked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain: Option<crate::curtain::CurtainLayout>,
    /// Its framing type (`types.framing`): every wall of it is framed, its studs, plates and headers worked out from the wall
    /// ([`crate::framing`]) in the layer marked `framed`, which is kept as thick as the framing type's `depth`. None, not framed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
}

/// A floor type: how thick its floors are and, a compound one, its layers from the top down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorType {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// Its framing type (`types.framing`): every floor of it is framed, its joists, rims and trimmers worked out from the
    /// floor in the layer marked `framed`, else the thickest structure layer. None, not framed; a floor's own `framing` overrides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
    /// A toposolid type's Contour Display: the rows its toposolids draw contour lines by. None, each toposolid's own
    /// `interval`, in Primary Contours. A floor type has none (`Model::check`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<ContourRange>,
    /// Where a toposolid type's contours count their heights from: what its rows' heights and its interval's multiples
    /// are measured from, and what its labels print. The Internal Origin unless told.
    #[serde(default, skip_serializing_if = "ContourDatum::is_default")]
    pub contour_datum: ContourDatum,
    /// A hardscape type: one of the `hardscape` category's, which only hardscapes are of; a floor type otherwise. Both
    /// are kept together, so no two of them share a name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hardscape: bool,
}

/// Where a toposolid type's contours count their heights from: an origin, and `at` mm over it where the multiples start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContourDatum {
    #[serde(default)]
    pub origin: ContourOrigin,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub at: f64,
}

impl ContourDatum {
    pub fn is_default(&self) -> bool {
        *self == ContourDatum::default()
    }
}

/// What contour heights are measured from: the file's own zero (the default), the toposolid's level, the Project Base
/// Point, or the Survey Point (the active site's shared elevation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContourOrigin {
    #[default]
    Internal,
    Level,
    Base,
    Survey,
}

impl ContourOrigin {
    pub const ALL: [ContourOrigin; 4] = [ContourOrigin::Internal, ContourOrigin::Level, ContourOrigin::Base, ContourOrigin::Survey];
}

/// A room type: the floor and the ceiling its rooms have of their own, each a type of the project's and its distance from
/// the room's level (a floor's top, a ceiling's underside); without either, its rooms have none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomType {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub floor_offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<String>,
    #[serde(default = "ceiling_height", skip_serializing_if = "is_ceiling_height")]
    pub ceiling_offset: f64,
    /// The colour its rooms are filled with on plans, and their spaces' bodies styled in in IFC; none, no fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
}

impl Default for RoomType {
    /// No floor and no ceiling; one given it starts at the usual ceiling height.
    fn default() -> Self {
        RoomType { floor: None, floor_offset: 0.0, ceiling: None, ceiling_offset: CEILING_HEIGHT, colour: None }
    }
}

impl RoomType {
    /// The type of its floor or its ceiling, and how far from the level.
    pub fn finish(&self, part: Part) -> Option<(&str, f64)> {
        match part {
            Part::Floor => self.floor.as_deref().map(|t| (t, self.floor_offset)),
            Part::Ceiling => self.ceiling.as_deref().map(|t| (t, self.ceiling_offset)),
        }
    }

    /// Whether its rooms have a floor or a ceiling of their own.
    pub fn finishes(&self) -> bool {
        self.floor.is_some() || self.ceiling.is_some()
    }
}

fn ceiling_height() -> f64 {
    CEILING_HEIGHT
}

fn is_ceiling_height(x: &f64) -> bool {
    *x == CEILING_HEIGHT
}

/// A stair type: what a stair is built of. With a `waist`, a slab that thick under its steps, sloping with them, and
/// under its landings (a monolithic stair); with none, treads `tread_thickness` thick standing free, with risers
/// `riser_thickness` thick between them (0: open risers) and a stringer `stringer_width` by `stringer_depth` down each
/// side (0: none, the treads cantilevered). `nosing` is how far a tread reaches out over the one below. A stair of no type
/// is solid down to its level.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StairType {
    #[serde(default)]
    pub waist: f64,
    #[serde(default)]
    pub tread_thickness: f64,
    #[serde(default)]
    pub riser_thickness: f64,
    #[serde(default)]
    pub nosing: f64,
    #[serde(default)]
    pub stringer_width: f64,
    #[serde(default)]
    pub stringer_depth: f64,
    /// The dimension rules its stairs are held to, each a least and a most that is on or off: one that is on takes
    /// over from the project's building code for stairs of this type.
    #[serde(default, skip_serializing_if = "TypeRules::is_empty")]
    pub rules: TypeRules,
    /// How its stairs show in plan: on the level below them, on their own level and on the level above.
    #[serde(default, skip_serializing_if = "PlanShows::is_usual")]
    pub plan: PlanShows,
    /// Whether its plans number its treads, from the foot of each storey up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub numbers: bool,
    /// The line style of what shows of them in plan and of what is hidden, by name; none (or a style the project no
    /// longer has) for its Medium Lines and its Hidden Lines.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_visible: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_hidden: String,
    /// The fill pattern of the part of them shown in full lines, by name; none for no fill.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fill: String,
    /// A monolithic stair's step profile: square, or with its riser slanted back under the tread's front edge by
    /// `nosing`.
    #[serde(default, skip_serializing_if = "StepProfile::is_square")]
    pub profile: StepProfile,
    /// Whether its stairs begin with a tread level with the floor before their first riser (else, as they start, with
    /// the riser), and whether they end with a tread level with the floor above after their last riser.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_tread: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub end_tread: bool,
    /// A stringer down the middle under the treads (a carriage), `carriage_width` by `carriage_depth`; 0, none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub carriage_width: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub carriage_depth: f64,
    /// A spiral stair's post at its centre, this across; 0, none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub post: f64,
    /// What its structure is made of, by material name; none for the usual grey.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Finishes laid over the structure: a cover `tread_cover` thick on each tread and landing, standing out
    /// `cover_nosing` past the riser's cover at the front, and a cover `riser_cover` thick on each riser's face; past a
    /// side with no stringer, the tread's cover stands out `cover_side`. A riser is measured from finish to finish, so
    /// the structure sits `tread_cover` lower. Of `cover_material`, none for the structure's.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tread_cover: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub riser_cover: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover_nosing: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover_side: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover_material: String,
    /// What carries its treads: one slab, stringers down the sides, a stringer down the middle, or nothing (treads fixed
    /// in a wall). None, as a type made before it was a choice: read from its sizes (a `waist`, a slab; stringers' sizes,
    /// stringers; …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub construction: Option<Construction>,
    /// Whether a stair carried on stringers has them round its landings' free edges too, so a landing is framed as its
    /// flights are; else a landing stands on its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub landing_stringers: bool,
    /// The shape of the tread finish's front edge, seen from the side.
    #[serde(default, skip_serializing_if = "FinishProfile::is_square")]
    pub finish_profile: FinishProfile,
    /// In plan: the head at the top of the walk line, the mark at its foot, and the break mark where the cut plane
    /// passes.
    #[serde(default, skip_serializing_if = "ArrowHead::is_usual")]
    pub arrow: ArrowHead,
    #[serde(default, skip_serializing_if = "WalkStart::is_usual")]
    pub walk_start: WalkStart,
    #[serde(default, skip_serializing_if = "CutMark::is_usual")]
    pub cut_mark: CutMark,
    /// Whether the walk line rounds its corners at a landing, as Archicad's Rounded; else it turns them square.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub walk_rounded: bool,
}

/// What carries a stair's treads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Construction {
    /// One slab under the steps and landings, cast in place (`waist` thick, 150 if none is given).
    #[default]
    Monolithic,
    /// Treads between a stringer down each side (`stringer_width` by `stringer_depth`).
    Stringers,
    /// Treads on one stringer down the middle (`carriage_width` by `carriage_depth`).
    Carriage,
    /// Treads standing on their own, fixed in the wall beside them.
    Treads,
}

impl Construction {
    pub const ALL: [Construction; 4] = [Construction::Monolithic, Construction::Stringers, Construction::Carriage, Construction::Treads];
}

/// The front edge of a tread's finish, seen from the side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishProfile {
    /// Square.
    #[default]
    Square,
    /// Its top edge rounded, half the finish's thickness across.
    Rounded,
    /// Its top edge cut at 45°, half the finish's thickness.
    Chamfered,
    /// Round from top to bottom, a half circle as thick as the finish.
    Bullnose,
}

impl FinishProfile {
    pub const ALL: [FinishProfile; 4] = [FinishProfile::Square, FinishProfile::Rounded, FinishProfile::Chamfered, FinishProfile::Bullnose];
    pub fn is_square(&self) -> bool {
        *self == FinishProfile::Square
    }

    /// How far in from the front edge the profile is at height `f` of the finish, 0 at its underside and 1 at its top, as a
    /// share of the finish's thickness: 0 where the edge is square.
    pub fn inset(self, f: f64) -> f64 {
        let f = f.clamp(0.0, 1.0);
        match self {
            FinishProfile::Square => 0.0,
            FinishProfile::Rounded => {
                // A quarter circle of radius one half at the top.
                let y = (f - 0.5).max(0.0);
                0.5 - (0.25 - y * y).max(0.0).sqrt()
            }
            FinishProfile::Chamfered => (f - 0.5).max(0.0),
            FinishProfile::Bullnose => {
                let y = f - 0.5;
                0.5 - (0.25 - y * y).max(0.0).sqrt()
            }
        }
    }
}

/// The head at the top of a stair's walk line in plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrowHead {
    /// A filled triangle.
    #[default]
    Filled,
    /// Two strokes, open.
    Open,
    /// A triangle drawn in outline.
    Hollow,
    /// A stroke across the line's end.
    Tick,
    /// No head.
    None,
}

impl ArrowHead {
    pub const ALL: [ArrowHead; 5] = [ArrowHead::Filled, ArrowHead::Open, ArrowHead::Hollow, ArrowHead::Tick, ArrowHead::None];
    pub fn is_usual(&self) -> bool {
        *self == ArrowHead::Filled
    }
}

/// The mark at the foot of a stair's walk line in plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalkStart {
    /// Nothing.
    #[default]
    None,
    /// A filled dot.
    Dot,
    /// A small circle.
    Circle,
}

impl WalkStart {
    pub const ALL: [WalkStart; 3] = [WalkStart::None, WalkStart::Dot, WalkStart::Circle];
    pub fn is_usual(&self) -> bool {
        *self == WalkStart::None
    }
}

/// The mark across a stair in plan where the cut plane passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutMark {
    /// One slanted line with a zigzag in its middle.
    #[default]
    Zigzag,
    /// Two slanted lines, parallel, a little apart.
    Double,
    /// One straight slanted line.
    Straight,
    /// One slanted line with a curve in its middle.
    Wave,
}

impl CutMark {
    pub const ALL: [CutMark; 4] = [CutMark::Zigzag, CutMark::Double, CutMark::Straight, CutMark::Wave];
    pub fn is_usual(&self) -> bool {
        *self == CutMark::Zigzag
    }
}

impl StairType {
    /// What carries its treads: as it says, else as its sizes say.
    pub fn built(&self) -> Construction {
        self.construction.unwrap_or(if self.waist > 0.0 {
            Construction::Monolithic
        } else if self.stringer_width > 0.0 && self.stringer_depth > 0.0 {
            Construction::Stringers
        } else if self.carriage_width > 0.0 && self.carriage_depth > 0.0 {
            Construction::Carriage
        } else {
            Construction::Treads
        })
    }

    /// Whether it is one slab under its steps.
    pub fn monolithic(&self) -> bool {
        self.built() == Construction::Monolithic
    }

    /// How thick its slab is, square to the slope: its `waist`, 150 where a monolithic type gives none; 0, no slab.
    pub fn slab(&self) -> f64 {
        if !self.monolithic() {
            0.0
        } else if self.waist > 0.0 {
            self.waist
        } else {
            150.0
        }
    }

    /// How thick a free-standing tread is: its `tread_thickness`, 50 where it gives none.
    pub fn tread(&self) -> f64 {
        if self.tread_thickness > 0.0 { self.tread_thickness } else { 50.0 }
    }

    /// Its side stringers' width and depth, where it has them (50 by 300 where it gives no size).
    pub fn side_stringers(&self) -> Option<(f64, f64)> {
        let sized = self.stringer_width > 0.0 && self.stringer_depth > 0.0;
        (self.built() == Construction::Stringers).then_some(if sized { (self.stringer_width, self.stringer_depth) } else { (50.0, 300.0) })
    }

    /// Its stringer down the middle's width and depth, where it has one: a carriage's own (100 by 250 where it gives no
    /// size), or one under a stair on side stringers that sizes it.
    pub fn centre_stringer(&self) -> Option<(f64, f64)> {
        let sized = self.carriage_width > 0.0 && self.carriage_depth > 0.0;
        match self.built() {
            Construction::Carriage => Some(if sized { (self.carriage_width, self.carriage_depth) } else { (100.0, 250.0) }),
            Construction::Stringers if sized => Some((self.carriage_width, self.carriage_depth)),
            _ => None,
        }
    }
}

/// The profile of a monolithic stair's steps, seen from the side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepProfile {
    /// A riser straight up, the tread square on it.
    #[default]
    Square,
    /// The riser leaning back from the tread's front edge to its foot, `nosing` behind it.
    Slanted,
}

impl StepProfile {
    pub fn is_square(&self) -> bool {
        *self == StepProfile::Square
    }
}

/// A stair type's dimension rules: each a number where the rule is on, none where the project's building code decides
/// (or, for a rule no code has, nothing is asked). Lengths in mm; `ratio` is the tread over the riser, `sum` the tread and
/// the riser together, `pitch` the slope in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeRules {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riser_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riser_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sum_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sum_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk_offset_min: Option<f64>,
}

impl TypeRules {
    pub fn is_empty(&self) -> bool {
        *self == TypeRules::default()
    }

    /// Each rule that is on, by name.
    pub fn each(&self) -> [(&'static str, Option<f64>); 14] {
        [
            ("riser_min", self.riser_min),
            ("riser_max", self.riser_max),
            ("going_min", self.going_min),
            ("going_max", self.going_max),
            ("step_min", self.step_min),
            ("step_max", self.step_max),
            ("ratio_min", self.ratio_min),
            ("ratio_max", self.ratio_max),
            ("sum_min", self.sum_min),
            ("sum_max", self.sum_max),
            ("pitch_min", self.pitch_min),
            ("pitch_max", self.pitch_max),
            ("landing_min", self.landing_min),
            ("walk_offset_min", self.walk_offset_min),
        ]
    }
}

/// How a stair shows in a plan, each side of its break mark: what is under the mark and what is over it drawn in full
/// lines (visible), in hidden lines, or left out; with the mark or without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanShow {
    /// With the break mark: visible under it, hidden over it.
    #[default]
    BreakVisibleHidden,
    /// No break mark: all of it visible.
    NoBreakVisible,
    /// Under the break mark only, visible.
    BelowVisible,
    /// Over the break mark only, visible.
    AboveVisible,
    /// No break mark: all of it hidden.
    NoBreakHidden,
    /// Over the break mark only, hidden.
    AboveHidden,
    /// Under the break mark only, hidden.
    BelowHidden,
    /// With the break mark: all of it visible.
    BreakAllVisible,
    /// With the break mark: hidden under it, visible over it.
    BreakHiddenVisible,
    /// Not on that plan.
    NotShown,
}

/// How a part of a stair, under its break mark or over it, is drawn in plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanPart {
    /// In full lines (visible).
    Full,
    /// In hidden lines.
    Hidden,
    /// Left out.
    Out,
}

impl PlanShow {
    /// Every way, in the order Archicad's list has them, not shown last.
    pub const ALL: [PlanShow; 10] = [
        PlanShow::BreakVisibleHidden,
        PlanShow::NoBreakVisible,
        PlanShow::BelowVisible,
        PlanShow::AboveVisible,
        PlanShow::NoBreakHidden,
        PlanShow::AboveHidden,
        PlanShow::BelowHidden,
        PlanShow::BreakAllVisible,
        PlanShow::BreakHiddenVisible,
        PlanShow::NotShown,
    ];

    /// What it draws: what is under the break mark, what is over it, and whether the mark is drawn; none for not shown.
    pub fn look(self) -> Option<(PlanPart, PlanPart, bool)> {
        use PlanPart::{Full, Hidden, Out};
        Some(match self {
            PlanShow::BreakVisibleHidden => (Full, Hidden, true),
            PlanShow::NoBreakVisible => (Full, Full, false),
            PlanShow::BelowVisible => (Full, Out, true),
            PlanShow::AboveVisible => (Out, Full, true),
            PlanShow::NoBreakHidden => (Hidden, Hidden, false),
            PlanShow::AboveHidden => (Out, Hidden, true),
            PlanShow::BelowHidden => (Hidden, Out, true),
            PlanShow::BreakAllVisible => (Full, Full, true),
            PlanShow::BreakHiddenVisible => (Hidden, Full, true),
            PlanShow::NotShown => return None,
        })
    }
}

/// How a stair type's stairs show on the plan of the level below the one they stand on, of their own level, and of the
/// level they climb to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanShows {
    #[serde(default = "PlanShows::usual_below")]
    pub below: PlanShow,
    #[serde(default)]
    pub same: PlanShow,
    #[serde(default = "PlanShows::usual_above")]
    pub above: PlanShow,
}

impl Default for PlanShows {
    fn default() -> PlanShows {
        PlanShows { below: PlanShow::NotShown, same: PlanShow::BreakVisibleHidden, above: PlanShow::NoBreakVisible }
    }
}

impl PlanShows {
    fn usual_below() -> PlanShow {
        PlanShow::NotShown
    }

    fn usual_above() -> PlanShow {
        PlanShow::NoBreakVisible
    }

    pub fn is_usual(&self) -> bool {
        *self == PlanShows::default()
    }
}

/// The stair types a project starts with.
pub fn stair_types() -> BTreeMap<String, StairType> {
    let open = StairType { tread_thickness: 50.0, nosing: 20.0, ..StairType::default() };
    let built = |c: Construction| Some(c);
    BTreeMap::from([
        ("Monolithic 150mm".to_string(), StairType { waist: 150.0, construction: built(Construction::Monolithic), ..StairType::default() }),
        (
            "Stringers - Open Risers".to_string(),
            StairType { stringer_width: 50.0, stringer_depth: 300.0, construction: built(Construction::Stringers), ..open.clone() },
        ),
        (
            "Stringers - Closed Risers".to_string(),
            StairType {
                riser_thickness: 25.0,
                stringer_width: 50.0,
                stringer_depth: 300.0,
                construction: built(Construction::Stringers),
                ..open.clone()
            },
        ),
        (
            "Centre Stringer".to_string(),
            StairType { carriage_width: 120.0, carriage_depth: 250.0, construction: built(Construction::Carriage), ..open.clone() },
        ),
        (
            "Cantilevered Treads".to_string(),
            StairType { tread_thickness: 80.0, construction: built(Construction::Treads), ..StairType::default() },
        ),
    ])
}

/// A ramp type: what its ramps are built of and how plans draw them. `Solid` ones are solid down to their level, of
/// `material` (else its first layer's); the others a slab `thickness` thick under their top, of its `layers` from the top
/// down. In plan, as a stair type's: how they show on the level below, their own and the level above, the line styles of
/// what shows and what is hidden, the fill of what shows, the walk line's head and foot, and the break mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RampType {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solid: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    #[serde(default, skip_serializing_if = "PlanShows::is_usual")]
    pub plan: PlanShows,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_visible: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_hidden: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fill: String,
    #[serde(default, skip_serializing_if = "ArrowHead::is_usual")]
    pub arrow: ArrowHead,
    #[serde(default, skip_serializing_if = "WalkStart::is_usual")]
    pub walk_start: WalkStart,
    #[serde(default, skip_serializing_if = "CutMark::is_usual")]
    pub cut_mark: CutMark,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub walk_rounded: bool,
}

impl Default for RampType {
    fn default() -> RampType {
        RampType {
            thickness: 200.0,
            layers: Vec::new(),
            solid: false,
            material: String::new(),
            plan: PlanShows::default(),
            line_visible: String::new(),
            line_hidden: String::new(),
            fill: String::new(),
            arrow: ArrowHead::default(),
            walk_start: WalkStart::default(),
            cut_mark: CutMark::default(),
            walk_rounded: false,
        }
    }
}

/// The ramp type a new ramp gets when none is named.
pub const RAMP_TYPE: &str = "Ramp - 200mm";

/// The ramp types a project starts with: a slab 200 thick under the slope, and one solid to its level.
pub fn ramp_types() -> BTreeMap<String, RampType> {
    BTreeMap::from([
        (RAMP_TYPE.to_string(), RampType::default()),
        ("Ramp - Solid".to_string(), RampType { solid: true, ..RampType::default() }),
    ])
}

/// A railing type: its rails, its posts and balusters, and a panel between its posts (`railings.rs`). One with none of
/// these is the older kind: one 50 mm square rail `height` up and 20 mm balusters `spacing` apart (0: none). With rails,
/// `height` is worked out, the top of its highest rail, and kept so an older version draws a railing as high.
///
/// Its line is made of each part's straight line: a flight's over its nosings, a landing's level, a floor's at its slope.
/// Where its hosts' height jumps (a flight starting a riser above its landing) its rails connect as `transition` says:
/// joined, the higher line running on at its slope until it meets the lower (where the step is at most `extra`); else
/// the higher overhanging the lower by `extension`. Its plans show
/// it as `plan` says, in `line_visible` and `line_hidden` (none: Medium Lines and Hidden Lines).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailingType {
    pub height: f64,
    #[serde(default)]
    pub spacing: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rails: Vec<RailPart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub posts: Vec<PostPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<PanelPart>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub transition: Transition,
    #[serde(default = "RailingType::usual_extra", skip_serializing_if = "RailingType::is_usual_extra")]
    pub extra: f64,
    #[serde(default = "RailingType::usual_extension", skip_serializing_if = "RailingType::is_usual_extension")]
    pub extension: f64,
    #[serde(default = "railing_plan", skip_serializing_if = "is_railing_plan")]
    pub plan: PlanShows,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_visible: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_hidden: String,
}

/// How railings show in plan unless their type says otherwise: on their own level and the level above, as stairs do.
fn railing_plan() -> PlanShows {
    PlanShows::default()
}

fn is_railing_plan(p: &PlanShows) -> bool {
    *p == railing_plan()
}

impl RailingType {
    fn usual_extra() -> f64 {
        200.0
    }

    fn is_usual_extra(x: &f64) -> bool {
        *x == Self::usual_extra()
    }

    fn usual_extension() -> f64 {
        50.0
    }

    fn is_usual_extension(x: &f64) -> bool {
        *x == Self::usual_extension()
    }
}

/// The light grey of the starter railings, RAL 7035.
const RAILING_GREY: &str = "RAL 7035 Light grey";

/// The starter railings, in light grey steel: a stick railing (a top rail, a rail 150 up and balusters on it, a post every
/// third tread) and a glass panel railing between the same posts, each 1000 high.
fn starter_railings(m: &mut Model, language: Language) {
    let grey = [197, 199, 196];
    let paint = Material {
        color: grey,
        cut: Pattern::Solid,
        surface: Pattern::Solid,
        cut_color: Some(grey),
        surface_color: Some(grey),
        ..Material::default()
    };
    m.materials.entry(RAILING_GREY.into()).or_insert(paint);
    let rail = |name: &str, size: f64, height: f64, extend: f64| RailPart {
        name: name.into(),
        width: size,
        depth: size,
        height,
        extend_start: extend,
        extend_end: extend,
        material: RAILING_GREY.into(),
        ..RailPart::default()
    };
    let top = || rail("Top Rail", 50.0, 1000.0, 100.0);
    let post = || PostPart {
        name: "Post".into(),
        kind: PostKind::Post,
        width: 60.0,
        depth: 60.0,
        spacing: 1200.0,
        steps: 3,
        top: Some("Top Rail".into()),
        material: RAILING_GREY.into(),
        ..PostPart::default()
    };
    let baluster = PostPart {
        name: "Baluster".into(),
        kind: PostKind::Baluster,
        width: 20.0,
        depth: 20.0,
        spacing: 120.0,
        bottom_offset: 150.0,
        top: Some("Top Rail".into()),
        material: RAILING_GREY.into(),
        ..PostPart::default()
    };
    let stick = RailingType {
        height: 1000.0,
        spacing: 120.0,
        rails: vec![top(), rail("Rail", 40.0, 150.0, 0.0)],
        posts: vec![baluster, post()],
        ..RailingType::default()
    };
    let panel = PanelPart {
        thickness: 12.0,
        bottom: 100.0,
        top: Some("Top Rail".into()),
        top_gap: 20.0,
        side_gap: 20.0,
        material: language.word("Glass").into(),
        ..PanelPart::default()
    };
    let glass = RailingType {
        height: 1000.0,
        spacing: 120.0,
        rails: vec![top()],
        posts: vec![post()],
        panel: Some(panel),
        ..RailingType::default()
    };
    m.types.railing.insert("Stick Railing - 1000mm".into(), stick);
    m.types.railing.insert("Panel Railing - 1000mm".into(), glass);
}

impl Default for RailingType {
    fn default() -> RailingType {
        RailingType {
            height: 0.0,
            spacing: 0.0,
            rails: Vec::new(),
            posts: Vec::new(),
            panel: None,
            transition: Transition::default(),
            extra: RailingType::usual_extra(),
            extension: RailingType::usual_extension(),
            plan: railing_plan(),
            line_visible: String::new(),
            line_hidden: String::new(),
        }
    }
}

/// The section of a rail, a post or a baluster.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartShape {
    #[default]
    Rectangle,
    Circle,
}

/// A rail along a railing: `name`d, so posts and balusters can stand on it or go up to it; its section `width` across
/// and `depth` high (a circle's diameter is its width), or a profile family's (`profile`); its top `height` over what the
/// railing runs along, `offset` mm to the left of the railing's line, going along it; of `material` ("" for the railing's
/// grey).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailPart {
    pub name: String,
    #[serde(default)]
    pub shape: PartShape,
    /// A profile family's type shaping it, as Revit's rail Profile does, in place of `shape`, `width` and `depth`: the
    /// profile's origin at the rail's `height` on the rail's line, its x across (to the left of the railing's line), its y
    /// up, so a profile drawn hanging from its origin (as Revit's are) has its top at `height`; how wide and deep the outline
    /// reaches are the rail's width and depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<RailProfile>,
    #[serde(default)]
    pub width: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// The radius it is rounded by where its slope changes, and where it turns a corner in plan (0: sharp, mitred).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corner: f64,
    /// How far it runs on past the railing's start and past its end, level, the way the line goes there.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extend_start: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extend_end: f64,
    /// Its values of the project's type parameters for rails (`railingrail`), by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// The profile family a rail is shaped by, and its type of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailProfile {
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
}

/// How a railing's line goes from a landing up to a flight that starts a riser above it (or down from one): climbing to
/// it on a slope, or a gooseneck, level to the riser and then straight up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transition {
    /// Joined: climbing on a slope from one height to the other.
    #[default]
    #[serde(alias = "slope")]
    Continuous,
    /// Level to the step, straight up or down there.
    Gooseneck,
    /// Not joined: each rail ends there, the higher running on over the lower.
    Separate,
}

/// Where balusters stand in a bay: spread evenly over it, or their spacing apart from its start, round its middle or
/// from its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Placing {
    #[default]
    Spread,
    Start,
    Centre,
    End,
}

/// What an upright stands on: a post always on the host, a baluster wherever its `bottom` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PostKind {
    #[default]
    Post,
    Baluster,
}

/// Uprights along a railing. Posts stand on the host at its ends and corners and at most `spacing` apart between (0: at
/// ends and corners only); balusters stand between the posts (or along the whole railing, without posts), at most
/// `spacing` apart. Each from `bottom` (a rail's top, by name; none, the host) `bottom_offset` up, to `top` (a rail's
/// underside, by name; none, the railing's top) `top_offset` up; its section as a rail's, `offset` to the left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostPart {
    pub name: String,
    #[serde(default)]
    pub kind: PostKind,
    #[serde(default)]
    pub shape: PartShape,
    pub width: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: f64,
    #[serde(default)]
    pub spacing: f64,
    /// On a stair, a post on every `steps`th step instead (0: off), counted again from each post.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub steps: u32,
    /// No post at the railing's start and end (a post only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_ends: bool,
    /// No post where a landing starts, turns and ends (a post only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_landings: bool,
    /// A post on the first and last step of each flight too (a post only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flight_ends: bool,
    /// A baluster's place in each bay: how the row of them is placed, moved `shift` along; with `single`, one of them
    /// only, `shift` from the bay's start, its middle or its end (spread: its middle).
    #[serde(default, skip_serializing_if = "is_default")]
    pub justify: Placing,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shift: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bottom_offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top_offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Its values of the project's type parameters for its category (`railingpost` or `railingbaluster`), by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// A panel in each bay between posts (along the whole railing, without posts): `thickness` thick, `offset` to the left of
/// the line; from `bottom` mm over the host to `top` (a rail's underside, by name; none, the railing's top) less
/// `top_gap`, and `side_gap` in from each post's face.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelPart {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bottom: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top_gap: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub side_gap: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Its values of the project's type parameters for panels (`railingpanel`), by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// A ceiling type: how thick, and with `grid`, square tiles that wide, which its reflected ceiling
/// plan draws; a compound one, its layers from the top down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CeilingType {
    pub thickness: f64,
    #[serde(default)]
    pub grid: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
}

/// A column type: `width` by `depth`, or round, `width` across. A structural column's may have a steel section in that
/// box (`profiles.rs`), its width along the column's angle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnType {
    pub width: f64,
    pub depth: f64,
    #[serde(default)]
    pub round: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
}

/// A run's type: a section `width` across by `depth` deep, or round, `width` across; made of `material` (one of the
/// library's, or none). A beam's may have a steel section in that box (`profiles.rs`), its x across and its y up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunType {
    pub width: f64,
    pub depth: f64,
    #[serde(default)]
    pub round: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    /// Measured usable section, independently of the drawn outside dimensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_section: Option<crate::carrier_fill::ClearSection>,
    /// A curb type's Vertical Offset, mm: how far the top of a curb of it stands over the edge it is placed along
    /// (0, flush with it; under 0, sunk). No other run's type has one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub lift: f64,
    /// A pipe, duct, cable tray or conduit type's routing preference: the segments its runs take their sizes from, and the
    /// fittings that join them (`routing::preference`). None, the type is one size, `width` by `depth`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<crate::routing::RoutingPreference>,
    /// The system the runs of a pipe, duct, cable tray or conduit type are of, by name (the building codes' `pipe_systems` and
    /// so on): its colour is what they are drawn in ([`Model::run_colour`]). Empty, none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub system: String,
    /// A pipe or duct type's insulation, round every run of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation: Option<crate::routing::Insulation>,
}

/// The categories whose elements are runs, as `Element::run` returns them.
pub const RUN_CATEGORIES: [&str; 11] =
    ["beam", "stripfooting", "pipe", "duct", "conduit", "cabletray", "wire", "downconductor", "groundconductor", "cable", "curb"];

/// A roof type: how thick its roofs are across their slope and, a compound one, its layers from
/// the top down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofType {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// Its framing type (`types.framing`): every roof of it is framed, its rafters, ridge boards and trimmers worked out from
    /// the roof in the layer marked `framed`, else the thickest structure layer. None, not framed; a roof's own `framing` overrides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
}

/// A door or window type. `sill` is its default sill height; `operation`, how it opens, where it's said.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningType {
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub sill: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<Operation>,
}

/// How a door's or a window's leaves open, as IFC's door operation types name them; which jamb a
/// leaf is hinged on, or slides or folds toward, is the opening's `flip_hand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    /// One leaf, hinged on a jamb.
    Swing,
    /// Two leaves, each hinged on its jamb, meeting in the middle.
    DoubleSwing,
    /// A leaf sliding along the wall, past a fixed one or the wall itself: a porta de correr.
    Sliding,
    /// Two leaves sliding apart from the middle.
    DoubleSliding,
    /// Leaves folding toward a jamb.
    Folding,
    /// Nothing opens.
    Fixed,
    /// Hinged horizontal panels run up and overhead on tracks.
    Sectional,
    /// A curtain winds onto a coil above the opening.
    Roller,
}

/// What a door or a window can turn over: a swing door's hinge (`hand`) and the side it opens to (`facing`), a
/// window's face (`facing`). Computed from its operation, so it is no rule of the model's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flips {
    pub hand: bool,
    pub facing: bool,
}

impl Flips {
    /// Whether it can be flipped at all.
    pub fn any(self) -> bool {
        self.hand || self.facing
    }
}

impl Operation {
    pub const ALL: [Operation; 8] = [
        Operation::Swing,
        Operation::DoubleSwing,
        Operation::Sliding,
        Operation::DoubleSliding,
        Operation::Folding,
        Operation::Fixed,
        Operation::Sectional,
        Operation::Roller,
    ];

    /// Its name, as files and commands spell it.
    pub fn name(self) -> &'static str {
        match self {
            Operation::Swing => "swing",
            Operation::DoubleSwing => "double-swing",
            Operation::Sliding => "sliding",
            Operation::DoubleSliding => "double-sliding",
            Operation::Folding => "folding",
            Operation::Fixed => "fixed",
            Operation::Sectional => "sectional",
            Operation::Roller => "roller",
        }
    }

    /// Its name in English, as schedules head it; `Language::word` says it in another language.
    pub fn label(self) -> &'static str {
        match self {
            Operation::Swing => msg!("Swing"),
            Operation::DoubleSwing => msg!("Double Swing"),
            Operation::Sliding => msg!("Sliding"),
            Operation::DoubleSliding => msg!("Double Sliding"),
            Operation::Folding => msg!("Folding"),
            Operation::Fixed => msg!("Fixed"),
            Operation::Sectional => msg!("Sectional"),
            Operation::Roller => msg!("Roller"),
        }
    }

    pub fn parse(name: &str) -> Option<Operation> {
        Operation::ALL.into_iter().find(|o| o.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Project-owned industrial door types have generated panels and equipment.
    pub fn industrial(self) -> bool {
        matches!(self, Operation::Sectional | Operation::Roller)
    }

    /// IFC4 has no sectional-door enumeration, so the user-defined operation carries its meaning.
    pub fn ifc_door_user(self) -> Option<&'static str> {
        (self == Operation::Sectional).then_some("SECTIONAL")
    }

    /// A door's `IfcDoorTypeOperationEnum`, its leaf to the right with `right`; a door that says
    /// nothing swings, as BIMCraft's always have.
    pub fn ifc_door(op: Option<Operation>, right: bool) -> &'static str {
        let side = |left: &'static str, to_right: &'static str| if right { to_right } else { left };
        match op.unwrap_or(Operation::Swing) {
            Operation::Swing => side(".SINGLE_SWING_LEFT.", ".SINGLE_SWING_RIGHT."),
            Operation::DoubleSwing => ".DOUBLE_DOOR_SINGLE_SWING.",
            Operation::Sliding => side(".SLIDING_TO_LEFT.", ".SLIDING_TO_RIGHT."),
            Operation::DoubleSliding => ".DOUBLE_DOOR_SLIDING.",
            Operation::Folding => side(".FOLDING_TO_LEFT.", ".FOLDING_TO_RIGHT."),
            Operation::Fixed => ".NOTDEFINED.",
            Operation::Sectional => ".USERDEFINED.",
            Operation::Roller => ".ROLLINGUP.",
        }
    }

    /// A door's operation and whether its leaf is to the right, from `IfcDoorTypeOperationEnum` (IFC4) or
    /// `IfcDoorStyleOperationEnum` (IFC2x3), as the file spells it, with or without its dots.
    pub fn from_ifc_door(e: &str) -> Option<(Operation, bool)> {
        let e = e.trim_matches('.');
        let right = e.ends_with("RIGHT");
        let op = match e {
            "SINGLE_SWING_LEFT" | "SINGLE_SWING_RIGHT" | "SWING_FIXED_LEFT" | "SWING_FIXED_RIGHT" => Operation::Swing,
            "DOUBLE_SWING_LEFT" | "DOUBLE_SWING_RIGHT" => Operation::Swing,
            "DOUBLE_DOOR_SINGLE_SWING"
            | "DOUBLE_DOOR_DOUBLE_SWING"
            | "DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_LEFT"
            | "DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_RIGHT" => Operation::DoubleSwing,
            "SLIDING_TO_LEFT" | "SLIDING_TO_RIGHT" => Operation::Sliding,
            "DOUBLE_DOOR_SLIDING" => Operation::DoubleSliding,
            "FOLDING_TO_LEFT" | "FOLDING_TO_RIGHT" | "DOUBLE_DOOR_FOLDING" => Operation::Folding,
            "ROLLINGUP" => Operation::Roller,
            _ => return None,
        };
        Some((op, right))
    }

    /// Read an IFC4 custom operation as well as the standard operation enumeration.
    pub fn from_ifc_door_with_user(e: &str, user: Option<&str>) -> Option<(Operation, bool)> {
        if e.trim_matches('.') == "USERDEFINED" && user.is_some_and(|u| u.trim().eq_ignore_ascii_case("SECTIONAL")) {
            Some((Operation::Sectional, false))
        } else {
            Self::from_ifc_door(e)
        }
    }

    /// A window's `IfcWindowTypePartitioningEnum`: two panels side by side where two leaves meet, else one.
    pub fn ifc_window_partitioning(op: Option<Operation>) -> &'static str {
        match op {
            Some(Operation::DoubleSwing | Operation::Sliding | Operation::DoubleSliding) => ".DOUBLE_PANEL_VERTICAL.",
            _ => ".SINGLE_PANEL.",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Types {
    pub wall: BTreeMap<String, WallType>,
    pub floor: BTreeMap<String, FloorType>,
    pub door: BTreeMap<String, OpeningType>,
    pub window: BTreeMap<String, OpeningType>,
    #[serde(default)]
    pub column: BTreeMap<String, ColumnType>,
    #[serde(default)]
    pub roof: BTreeMap<String, RoofType>,
    #[serde(default)]
    pub ceiling: BTreeMap<String, CeilingType>,
    #[serde(default)]
    pub railing: BTreeMap<String, RailingType>,
    /// The toposolid types: the layers each is made of, and so how thick it is (its layers' total, as Revit's Default
    /// Thickness), from the top down.
    #[serde(default)]
    pub toposolid: BTreeMap<String, FloorType>,
    /// The roof soffit types: the layers each is made of, and so how thick it is, from the top down (Revit's Roof Soffit
    /// types' Structure).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub soffit: BTreeMap<String, FloorType>,
    /// Room types: what floor and ceiling a room has of its own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub room: BTreeMap<String, RoomType>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stair: BTreeMap<String, StairType>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ramp: BTreeMap<String, RampType>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub structural_column: BTreeMap<String, ColumnType>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub footing: BTreeMap<String, ColumnType>,
    /// The types of the runs, by category, then name: `runs["beam"]["Beam 200 x 500"]`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runs: BTreeMap<String, BTreeMap<String, RunType>>,
    /// The types of the Generic Panel system family, what fills a curtain wall's cells.
    #[serde(default)]
    pub curtain_panel: BTreeMap<String, crate::curtain::CurtainPanelType>,
    /// The types of the mullion system families, what runs along a curtain wall's grid lines.
    #[serde(default)]
    pub mullion: BTreeMap<String, crate::curtain::MullionType>,
    /// The types of the Corner Mullion system family, what stands where two curtain walls meet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub corner_mullion: BTreeMap<String, crate::curtain::MullionType>,
    /// Fascia types (Revit's Fascia system family): the profile each carries along a roof's eaves, and its material.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fascia: BTreeMap<String, crate::fascia::FasciaType>,
    /// Gutter types (Revit's Gutter system family): the profile each carries along a roof's eaves, and its material.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gutter: BTreeMap<String, crate::gutter::GutterType>,
    /// Downspout types: round or rectangular, their size and their material.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub downspout: BTreeMap<String, crate::downspout::DownspoutType>,
    /// Framing types: how a framed wall's studs, plates and headers go. A new project has none; `frame` makes one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub framing: BTreeMap<String, crate::framing::FramingType>,
    /// Framing System types: the kind, the rule and the section of each role's members.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub framing_system: BTreeMap<String, FramingSystemType>,
    /// Sheet types: the title block each draws its sheets with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sheet: BTreeMap<String, SheetType>,
}

/// What a project parameter holds: text, a number, a length (mm), or yes or no.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParameterKind {
    #[default]
    Text,
    Number,
    Length,
    YesNo,
    /// A whole number.
    Integer,
    /// In m², as a schedule's areas are.
    Area,
    /// In m³.
    Volume,
    /// In degrees.
    Angle,
}

/// Whose value a project parameter is: each element's, or its type's, which every element of the type reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Instance,
    Type,
}

impl Scope {
    fn is_instance(&self) -> bool {
        *self == Scope::Instance
    }
}

/// A project parameter, as Revit's Manage > Project Parameters makes one: a value of its kind each
/// element of its categories, or each of their types, may have of its own. There is no separate shared kind: any parameter has a GUID, and can be
/// scheduled and tagged; one from a dictionary says so in `dictionary`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectParameter {
    #[serde(default)]
    pub kind: ParameterKind,
    pub categories: Vec<String>,
    /// What it's for: Properties shows it as a tooltip.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The heading of Properties it shows under (one of Revit's groups, or the project's own); none for Project Parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<crate::family::Under>,
    /// Shown in Properties and not changed there; commands still can.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// Each element's, or its type's.
    #[serde(default, skip_serializing_if = "Scope::is_instance")]
    pub scope: Scope,
    /// Revit's Values can vary by group instance: a grouped element's value is its own in each group, set without Edit Group
    /// and never a change to the group. Off (Values are aligned per group type), it is its group type's, changed in Edit Group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vary_by_group: bool,
    /// A type parameter's values, by the GUID of the type (a library entry), so a type renamed keeps its value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub type_values: BTreeMap<Guid, serde_json::Value>,
    /// The dictionary it came from, which makes it shared; a name in memory, its GUID in a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<String>,
    /// Other parameters' GUIDs it has been said to be, or merged from: what a file holding one of them means here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub same_as: Vec<Guid>,
    /// The property set an IFC export writes each category's values in, by category: the set they came in from another
    /// program. A category it doesn't name writes them in the project's own, `Project Parameters`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sets: BTreeMap<String, String>,
    /// A classification system's codes, which IFC holds as classification references rather than properties: a text
    /// parameter whose value is an element's code in the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<Classification>,
}

/// A classification system, as IFC's `IfcClassification` names it: Uniclass, OmniClass, a national table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Classification {
    /// Its name.
    pub system: String,
    /// Its edition, where the file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
}

/// The most project parameters a project holds.
pub const MAX_PROJECT_PARAMETERS: usize = 4096;

/// The categories project parameters are for.
pub const PARAMETER_CATEGORIES: [&str; 38] = [
    "wall",
    "floor",
    "ceiling",
    "roof",
    "soffit",
    "downspout",
    "toposolid",
    "door",
    "window",
    "room",
    "column",
    "component",
    "stair",
    "ramp",
    "railing",
    "railingrail",
    "railingpost",
    "railingbaluster",
    "railingpanel",
    "mass",
    "structuralcolumn",
    "footing",
    "beam",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "cable",
    "curb",
    "hardscape",
    "project",
    "material",
    "sheet",
    "titleblock",
];

impl ProjectParameter {
    /// Whether `v` is a value it holds.
    pub fn holds(&self, v: &serde_json::Value) -> bool {
        match self.kind {
            ParameterKind::Text => v.as_str().is_some_and(|t| t.chars().count() <= MAX_TEXT),
            ParameterKind::Number | ParameterKind::Length | ParameterKind::Area | ParameterKind::Volume | ParameterKind::Angle => {
                v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD)
            }
            ParameterKind::Integer => v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD && x.fract() == 0.0),
            ParameterKind::YesNo => v.is_boolean(),
        }
    }

    /// Whether what it says of IFC is what a file can hold: a set for each of its categories at most, named as no set
    /// BIMCraft reads into fields of its own; a classification, a text parameter's in no set, with a system named.
    fn check_ifc(&self) -> Result<(), String> {
        let named = |what: &str, v: &str| -> Result<(), String> {
            if v.trim().is_empty() || v.trim() != v {
                return Err(format!("{what} needs a name, without spaces round it"));
            }
            if v.chars().count() > MAX_TEXT {
                return Err(format!("{what} is longer than {MAX_TEXT} characters"));
            }
            Ok(())
        };
        for (c, set) in &self.sets {
            if !self.categories.contains(c) {
                return Err(format!("it has a set for {c}s, which it isn't for"));
            }
            named(&format!("the set for {c}s"), set)?;
            if !crate::ifc::foreign_set(set) {
                return Err(format!("BIMCraft reads `{set}` into fields of its own; put {c}s' values in another set"));
            }
        }
        if let Some(cl) = &self.classification {
            if self.kind != ParameterKind::Text {
                return Err("a classification's codes are text".into());
            }
            if !self.sets.is_empty() {
                return Err("a classification's codes go in IFC as references, not in a property set".into());
            }
            named("its classification system", &cl.system)?;
            if let Some(e) = &cl.edition {
                named("its classification's edition", e)?;
            }
        }
        Ok(())
    }
}

/// Where a project measures its rooms' areas and perimeters (Revit's Area and Volume Computations).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomArea {
    /// At the walls' centre lines.
    #[default]
    Centre,
    /// At the walls' finish faces: the floor inside them.
    Finish,
    /// Each wall's own measurement, or [`Model::room_area_default`] where a wall has none.
    Wall,
}

/// How one wall bounds a room: at its centre line or at its finish face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallArea {
    #[default]
    Centre,
    Finish,
}

impl RoomArea {
    pub const ALL: [RoomArea; 3] = [RoomArea::Centre, RoomArea::Finish, RoomArea::Wall];

    pub fn name(self) -> &'static str {
        match self {
            RoomArea::Centre => "centre",
            RoomArea::Finish => "finish",
            RoomArea::Wall => "wall",
        }
    }

    pub fn parse(name: &str) -> Option<RoomArea> {
        RoomArea::ALL.into_iter().find(|a| a.name() == name)
    }

    /// As a menu names it (Revit's "At wall centerline" and "At wall finish", and ours "By Wall").
    pub fn label(self) -> &'static str {
        match self {
            RoomArea::Centre => ui_msg!("At wall centre line"),
            RoomArea::Finish => ui_msg!("At wall finish"),
            RoomArea::Wall => ui_msg!("By Wall"),
        }
    }

    /// The measurement every wall takes while the project isn't `By Wall`.
    pub fn uniform(self) -> Option<WallArea> {
        match self {
            RoomArea::Centre => Some(WallArea::Centre),
            RoomArea::Finish => Some(WallArea::Finish),
            RoomArea::Wall => None,
        }
    }

    fn is_default(&self) -> bool {
        *self == RoomArea::default()
    }
}

impl WallArea {
    pub const ALL: [WallArea; 2] = [WallArea::Centre, WallArea::Finish];

    pub fn name(self) -> &'static str {
        match self {
            WallArea::Centre => "centre",
            WallArea::Finish => "finish",
        }
    }

    pub fn parse(name: &str) -> Option<WallArea> {
        WallArea::ALL.into_iter().find(|a| a.name() == name)
    }

    /// As the wall's row in Properties names it.
    pub fn label(self) -> &'static str {
        match self {
            WallArea::Centre => ui_msg!("At wall centre line"),
            WallArea::Finish => ui_msg!("At wall finish"),
        }
    }
}

impl From<WallArea> for RoomArea {
    fn from(a: WallArea) -> RoomArea {
        match a {
            WallArea::Centre => RoomArea::Centre,
            WallArea::Finish => RoomArea::Finish,
        }
    }
}

/// The farthest a map point of the project's origin may be from the map's own, mm: ten million kilometres, past any projected
/// coordinate reference system's.
pub const MAX_MAP: f64 = 1.0e13;

/// Where the project lies on a map, as IFC's `IfcMapConversion` to a projected coordinate reference system: a point of the
/// project at (x, y, z) mm is on the map at `eastings + scale * (x cos r - y sin r)`, `northings + scale * (x sin r + y cos r)`,
/// `height + z`, r the `rotation`: the grid's scale is in plan only, heights stay true. It is the project's active site
/// (`coordinates.rs`): a site needs no coordinate reference system, any of its numbers makes one. A file keeps it as it is;
/// the drawings and the model's own coordinates don't move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Georeference {
    /// The map's coordinate reference system by its name, as IFC's `IfcProjectedCRS` names it (an EPSG code: `EPSG:31983`);
    /// empty, a local grid with none named.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub crs: String,
    /// What else IFC says of it, where the file did: a description, its geodetic and vertical datums, map projection and zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geodetic_datum: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_datum: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_projection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_zone: Option<String>,
    /// The map point of the project's origin, mm: its eastings, northings and height.
    #[serde(default)]
    pub eastings: f64,
    #[serde(default)]
    pub northings: f64,
    #[serde(default)]
    pub height: f64,
    /// How far the project's x axis is turned from the map's east, degrees counterclockwise.
    #[serde(default)]
    pub rotation: f64,
    /// A distance on the map over the same distance in the project, both in mm: 1, or the grid's scale factor.
    #[serde(default = "one")]
    pub scale: f64,
}

fn one() -> f64 {
    1.0
}

impl Default for Georeference {
    fn default() -> Georeference {
        crate::coordinates::NONE.clone()
    }
}

impl Georeference {
    /// What's wrong with it, if anything: its texts too long, a number not finite or out of range.
    pub fn check(&self) -> Result<(), String> {
        let texts = [
            ("crs", Some(&self.crs)),
            ("description", self.description.as_ref()),
            ("geodetic_datum", self.geodetic_datum.as_ref()),
            ("vertical_datum", self.vertical_datum.as_ref()),
            ("map_projection", self.map_projection.as_ref()),
            ("map_zone", self.map_zone.as_ref()),
        ];
        for (what, t) in texts {
            if t.is_some_and(|t| t.chars().count() > MAX_TEXT || t.contains(['\n', '\r'])) {
                return Err(format!("`{what}` is one line of up to {MAX_TEXT} characters"));
            }
        }
        for (what, v) in [("eastings", self.eastings), ("northings", self.northings), ("height", self.height)] {
            if !(v.is_finite() && v.abs() <= MAX_MAP) {
                return Err(format!("`{what}` must be a finite length within {MAX_MAP} mm of the map's origin, not {v}"));
            }
        }
        if !(self.rotation.is_finite() && self.rotation.abs() <= 360.0) {
            return Err(format!("`rotation` is degrees, -360 to 360, not {}", self.rotation));
        }
        if !(self.scale.is_finite() && (1e-6..=1e6).contains(&self.scale)) {
            return Err(format!(
                "`scale` is a distance on the map over the same in the project, above zero (1e-6 to 1e6), not {}",
                self.scale
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// Which version of the file this is: [`FORMAT`] when written; none, a file from before GUIDs.
    #[serde(default)]
    pub format: u32,
    pub name: String,
    /// Seeds the IFC GlobalIds, so every export of this model keeps them.
    pub uid: u64,
    /// How lengths and areas are shown and typed; the model itself is in millimetres.
    #[serde(default)]
    pub units: Units,
    /// How many places after the point lengths show in those units (`Units::decimals` says which are allowed); none, the
    /// fewest, which drawings have always shown. Inches and feet-inches show sixteenths and leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// The signs its drawings and fields write throughout the project; none, each kind of value keeps its own (spot
    /// elevations `+3.600` and `±0.000`, level labels and fields unsigned).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signs: Option<crate::dims::Signs>,
    /// How many places before the point lengths round to, in the project's units: 1 to the nearest 10, 2 to 100, 3 to 1000;
    /// none, not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounding: Option<u8>,
    /// The units each other kind of value is shown in; none, what its length units imply.
    #[serde(default, skip_serializing_if = "crate::units::DisplayUnits::is_default")]
    pub display: crate::units::DisplayUnits,
    /// What its drawings say, and the names commands give.
    #[serde(default)]
    pub language: Language,
    /// Where room areas are measured: at the walls' centre lines, or at their finish faces.
    #[serde(default, skip_serializing_if = "RoomArea::is_default")]
    pub room_area: RoomArea,
    /// The last centre/finish measurement the project itself set: what a wall without its own
    /// [`Wall::room_area`] follows in [`RoomArea::Wall`].
    #[serde(default)]
    pub room_area_default: WallArea,
    /// How far toward the paper halftone draws what it lightens, percent (1 to 100): Visibility/Graphics' Halftone, a link, and
    /// what a plan sees between its view range's bottom and its view depth (the underlay). Revit's Halftone/Underlay.
    #[serde(default = "crate::graphics::default_halftone", skip_serializing_if = "crate::graphics::is_default_halftone")]
    pub halftone: u8,
    pub next_id: Id,
    pub types: Shared<Types>,
    /// What layers are made of, by name.
    #[serde(default)]
    pub materials: Shared<BTreeMap<String, Material>>,
    /// The pictures its materials' textures are made of, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::texture::deserialize_images")]
    pub images: BTreeMap<String, Picture>,
    /// The PDFs' pages its images place, drawn as lines and fills: by the id of the picture of each in `images`, which an
    /// older version, leaving this out of a file, shows instead.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pdfs: BTreeMap<String, crate::pdf_in::PdfDoc>,
    /// The scans its point clouds place, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::cloud::deserialize_scans")]
    pub clouds: BTreeMap<String, Cloud>,
    /// The CAD drawings its imports place, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::cad::deserialize_cads")]
    pub cads: BTreeMap<String, Cad>,
    /// Its families, by name: what components place.
    #[serde(default)]
    pub families: Shared<BTreeMap<String, Family>>,
    /// Its project parameters, by name: values each element of their categories may have.
    #[serde(default)]
    pub parameters: BTreeMap<String, ProjectParameter>,
    /// The dictionaries its parameters came from, by name: where each was and the version it was at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dictionaries: BTreeMap<String, crate::parameters::DictionaryRef>,
    /// What the files imported call categories, each to one of ours or, none, left out: asked once.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameter_map: BTreeMap<String, Option<String>>,
    /// The classification tables it holds and the parameters they fill ([`crate::classification`]).
    #[serde(default, skip_serializing_if = "crate::classification::Classification::is_empty")]
    pub classification: crate::classification::Classification,
    /// Its view filters, by name: categories and rules that pick elements out for views to hide
    /// or draw another way.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub view_filters: BTreeMap<String, ViewFilter>,
    /// Its view templates, by name: settings views follow.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub view_templates: BTreeMap<String, ViewTemplate>,
    /// Its named schedule styles, by name: a table's appearance, conditional formats and fields' visual formatting, kept to
    /// dress schedules alike.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub schedule_styles: BTreeMap<String, crate::schedule::ScheduleStyle>,
    /// Its phases, in order: what an element is made in, and may be taken down in, a later one.
    #[serde(default = "phasing::default_phases", skip_serializing_if = "phasing::is_default_phases")]
    pub phases: Vec<String>,
    /// How a view's phase filter shows each status of what's in its phase, by name.
    #[serde(default = "phasing::default_filters", skip_serializing_if = "phasing::is_default_filters")]
    pub phase_filters: BTreeMap<String, PhaseFilter>,
    /// What each status is drawn as where a phase filter says overridden.
    #[serde(default = "phasing::default_overrides", skip_serializing_if = "phasing::is_default_overrides")]
    pub phase_overrides: BTreeMap<Status, graphics::Override>,
    /// Its sets of design options, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub option_sets: BTreeMap<String, OptionSet>,
    /// What its pens draw on paper (Manage > Line Weights), once set; until then, what a project in its units starts with
    /// ([`Model::line_weights`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_weights: Option<crate::pen::LineWeights>,
    /// What technical standard (NBR, ISO, ANSI, EU, JIS, or one of the project's) drawing conventions follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<crate::standards::StandardRef>,
    /// The technical standards of the project's own, by name: complete definitions that commands edit.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub standards: BTreeMap<String, crate::standards::StandardDefinition>,
    /// Whether the project adopts the standard's Dimension & Annotations: its dimension type, level head and spot elevation, with
    /// every dimension, level and spot elevation in it and no other such type given to one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adopt_dimension_types: bool,
    /// Its building codes: the code it chose for each discipline, the amendments over it and the rules it changed, its
    /// own codes, and its site's numbers (`codes.rs`, Manage > Building Codes).
    #[serde(default, skip_serializing_if = "crate::codes::Codes::is_empty")]
    pub codes: crate::shared::Shared<crate::codes::Codes>,
    /// The building code as #386's files named it, its rules changed and its own codes: read, and taken into `codes`
    /// by [`Model::migrate`]; never written.
    #[serde(default, skip_serializing)]
    pub building_code: Option<String>,
    #[serde(default, skip_serializing)]
    pub stair_rules: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing)]
    pub building_codes: Vec<crate::codes::BuildingCode>,
    /// The pens each model category draws in, cut and in projection (Manage > Object Styles), by category: only those it
    /// has set apart from what a project starts with ([`Model::object_style`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub object_styles: BTreeMap<String, crate::styles::ObjectStyle>,
    /// The subcategories its families brought, each of a family's category (Lighting Fixtures > Lens): merged in when a
    /// family is loaded or reloaded ([`Model::merge_subcategories`]), their styles among [`Model::object_styles`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subcategories: Vec<crate::subcategory::Subcategory>,
    /// Its line patterns, by name: graphic segments along a centerline, mm on paper.
    #[serde(default = "lines::default_patterns")]
    pub line_patterns: BTreeMap<String, LinePattern>,
    /// Its line styles, by name: a pen, a colour and a pattern, what detail lines draw in.
    #[serde(default = "lines::default_styles")]
    pub line_styles: BTreeMap<String, LineStyle>,
    /// Its fill patterns, by name: families of lines, drafting (mm on paper) or model (mm in the building); none, solid.
    #[serde(default = "fills::default_patterns")]
    pub fill_patterns: BTreeMap<String, FillPattern>,
    /// Its filled region types, by name: a foreground and a background pattern and their colours, masking or not.
    #[serde(default = "fills::default_region_types")]
    pub region_types: BTreeMap<String, FilledRegionType>,
    /// Its area sets, by name: the ways it measures the building, each with lines, areas and plans of its own.
    #[serde(default = "crate::areas::default_sets")]
    pub area_sets: BTreeMap<String, crate::areas::AreaSet>,
    /// Its area types, by name: the set, the fill colour and the total group of the areas of each.
    #[serde(default = "crate::areas::default_types")]
    pub area_types: BTreeMap<String, crate::areas::AreaType>,
    /// Its text types, by name: the font, size and lettering of the notes of each.
    #[serde(default = "crate::text::default_types")]
    pub text_types: BTreeMap<String, crate::text::TextType>,
    /// Its viewport types, by name: how each shows and letters a viewport's title, rule and automatic scale.
    #[serde(default = "crate::viewport::default_types")]
    pub viewport_types: BTreeMap<String, crate::viewport::ViewportType>,
    /// Its dimension types, by name: how the dimensions of each draw and letter their numbers.
    #[serde(default = "crate::dims::types")]
    pub dimension_types: BTreeMap<String, crate::dims::DimensionType>,
    /// Its spot coordinate types, by name: how the spot coordinates of each draw their leader and read their point.
    #[serde(default = "crate::spots::types")]
    pub spot_coordinate_types: BTreeMap<String, crate::spots::SpotCoordinateType>,
    /// Its spot elevation types, by name: the units, precision and marker of each spot elevation's label.
    #[serde(default = "crate::elevation_types::spot_types")]
    pub spot_elevation_types: BTreeMap<String, crate::elevation_types::SpotElevationType>,
    /// Its level types, by name: how each level's label reads its height and draws its marker.
    #[serde(default = "crate::elevation_types::level_types")]
    pub level_types: BTreeMap<String, crate::elevation_types::LevelType>,
    /// Its section types, by name: the marks, heading and numbering of each.
    #[serde(default = "crate::headings::section_types")]
    pub section_types: BTreeMap<String, crate::headings::SectionType>,
    /// Its elevation types, by name: the mark, heading and numbering of each.
    #[serde(default = "crate::headings::elevation_types")]
    pub elevation_types: BTreeMap<String, crate::headings::ElevationType>,
    /// Its grid types, by name: how the grids of each draw and letter their names in their bubbles.
    #[serde(default = "crate::grids::default_types")]
    pub grid_types: BTreeMap<String, crate::grids::GridType>,
    /// Its detail group types, by name: the members each one placed holds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub detail_groups: BTreeMap<String, crate::groups::GroupType>,
    /// Its model group types, by name: the members each one placed holds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_groups: BTreeMap<String, crate::groups::GroupType>,
    /// Read from a file of FORMAT 21 or older only, and never written: its own title blocks of the kind before title block
    /// families, by name, which a project no longer draws (`Model::migrate` leaves them out, FORMAT 22).
    #[serde(default, skip_serializing)]
    pub title_blocks: BTreeMap<String, serde_json::Value>,
    /// Read from a file of FORMAT 21 or older only, and never written: its values of its title blocks' project fields, by
    /// uppercase key, which `Model::migrate` makes the values of the families' parameters they become.
    #[serde(default, skip_serializing)]
    pub title_values: BTreeMap<String, String>,
    /// Its reinforcement presets, by name: the parameters `reinforce` takes for a kind of host, kept to arm others alike.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reinforcement: BTreeMap<String, crate::reinforce::Preset>,
    /// Its print sets, by name: the views and sheets printed or exported together.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub print_sets: BTreeMap<String, crate::printset::PrintSet>,
    /// Its publishing sets, by name: print sets in folders, each written as a format, published together.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub publish_sets: BTreeMap<String, crate::publish::PublishSet>,
    /// The view it opens on, as Revit's Starting View, and where that view was framed (`starting_view.rs`). None: the
    /// desktop opens on the lowest level's plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_view: Option<crate::starting_view::StartingView>,
    /// Its plant databases: plants a user brought in or copied from the shipped library to change, and those of the
    /// library its types link, kept as they were ([`crate::plants`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plant_databases: Vec<crate::plants::PlantDatabase>,
    /// How the Project Browser is organized: by parameters or in folders ([`crate::browser`]).
    #[serde(default, skip_serializing_if = "crate::browser::Organization::is_default")]
    pub browser: crate::browser::Organization,
    /// The browser organization schemes, by name: library entries.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub browser_schemes: BTreeMap<String, crate::browser::Scheme>,
    /// Its electrical voltages, by name, each with the band a device may read within.
    #[serde(default = "crate::electrical::voltages")]
    pub voltages: BTreeMap<String, crate::electrical::Voltage>,
    /// Its distribution systems, by name: phases, wires and the voltages each supplies.
    #[serde(default = "crate::electrical::distribution_systems")]
    pub distribution_systems: BTreeMap<String, crate::electrical::DistributionSystem>,
    /// Its wire types, by name: material, insulation, temperature and the ampacity of each section, mm².
    #[serde(default = "crate::electrical::wire_types")]
    pub wire_types: BTreeMap<String, crate::electrical::WireType>,
    /// Where it lies on a map, where a file or the `georeference` command says: an older BIMCraft leaves it out of a file and
    /// opens the rest, so it took no `FORMAT` step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub georeference: Option<Georeference>,
    /// The GlobalIds of the IFC project, site and building it was read from, which its IFC export writes back. A project of
    /// BIMCraft's own has none and its file leaves them out, so it took no `FORMAT` step.
    #[serde(default, skip_serializing_if = "crate::ifc::SpatialGuids::is_empty")]
    pub spatial_guids: crate::ifc::SpatialGuids,
    /// The elements pinned where they are, by GUID: commands that place, draw or delete them refuse them until `unpin`. One of
    /// FORMAT 18's: a build that reads up to 17 would leave it out of a file and let them move.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pinned: BTreeSet<Guid>,
    /// The factor that counts of the load of the circuits of a classification (above 0 up to 1), applied in a board's totals and
    /// its panel schedule on top of each circuit's own; a classification with none counts whole.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub demand_factors: BTreeMap<String, f64>,
    /// How its plans mark a run rising or dropping and break one passing under another (`routing_settings`).
    #[serde(default, skip_serializing_if = "crate::routing::display::RoutingSettings::is_default")]
    pub routing_settings: crate::routing::display::RoutingSettings,
    /// Where it stands in the world: its Project Base Point, its Survey Point and its locations.
    #[serde(default, skip_serializing_if = "crate::coordinates::Coordinates::is_default")]
    pub coordinates: crate::coordinates::Coordinates,
    pub elements: Elements,
    /// The ids and GUIDs of the library: its types, materials, pictures, families, parameters, view filters and
    /// templates, phases, phase filters and design options.
    #[serde(default)]
    pub library: crate::library::Library,
    /// What the links read, by their `path`: not in a file, which holds the path alone. A link with no entry here is
    /// not loaded, and draws nothing.
    #[serde(skip)]
    pub loaded: BTreeMap<String, Arc<Model>>,
    /// What its elements point at, looked up the other way (`Model::lookup`): no part of the model, never in a file.
    #[serde(skip)]
    pub derived: crate::derived::Derived,
    /// The building codes' sections in force, as the modules read them, kept until `codes` changes.
    #[serde(skip)]
    pub code_cache: crate::codes::Cache,
}

/// The title fields a viewport had before viewport types, and a viewport type had as a project text type's name in
/// `title_type`: read and moved into `ViewportType` when the file is read, never held by the viewport or the type as such.
/// `title_offset` is not here: it is the viewport instance's own field in current files and stayed on the viewport.
const LEGACY_VIEWPORT_TITLE_KEYS: [&str; 8] = [
    "title_visible",
    "title_scale_visible",
    "title_rule_visible",
    "title_rule_extra",
    "title_alignment",
    "title_margin",
    "title_type",
    "title_text",
];

/// Moves a project file's legacy title fields into its viewport types before it is read: per-viewport `title_visible`,
/// `title_scale_visible`, `title_rule_visible`, `title_rule_extra`, `title_alignment`, `title_margin`, `title_type` and
/// `title_text` become a `ViewportType` the viewport names in `type` (equal settings share one, else `Viewport Title` or
/// the starter set); a viewport type's `title_type` copies that project text type into `title_format`; a `title_offset`
/// on a viewport type from before it moved back to the viewport becomes each of its viewports' own.
/// A viewport without a `type` takes the default type.
fn migrate_legacy_viewport_titles(v: &mut serde_json::Value) {
    use serde_json::Value;
    let Some(obj) = v.as_object_mut() else { return };
    let text_types: BTreeMap<String, Value> = obj
        .get("text_types")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    // In a file a viewport names its type by the library entry's GUID: its name is what `viewport_types` is keyed by.
    let type_names: BTreeMap<String, String> = obj
        .get("library")
        .and_then(Value::as_object)
        .map(|lib| {
            lib.values()
                .filter_map(|e| {
                    let e = e.as_object()?;
                    if e.get("kind").and_then(Value::as_str) != Some("viewport-type") {
                        return None;
                    }
                    Some((e.get("guid")?.as_str()?.to_string(), e.get("name")?.as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut changed = false;
    let mut type_offsets: BTreeMap<String, P2> = BTreeMap::new();
    let mut types: BTreeMap<String, crate::viewport::ViewportType> = match obj.get("viewport_types") {
        Some(raw) => {
            let mut map = raw.as_object().cloned().unwrap_or_default();
            for (type_name, t) in map.iter_mut() {
                let Some(to) = t.as_object_mut() else { continue };
                if let Some(name) = to.remove("title_type") {
                    changed = true;
                    if to.get("title_format").is_none_or(Value::is_null) {
                        to.remove("title_format");
                        if let Some(tt) = name.as_str().and_then(|n| text_types.get(n)) {
                            to.insert("title_format".into(), tt.clone());
                        }
                    }
                }
                if let Some(off) = to.remove("title_offset") {
                    changed = true;
                    let offset = if off.is_null() { P2(0.0, 0.0) } else { serde_json::from_value::<P2>(off).unwrap_or(P2(0.0, 0.0)) };
                    type_offsets.insert(type_name.clone(), offset);
                }
            }
            let mut parsed = BTreeMap::new();
            for (name, mut value) in map {
                if value.as_object().is_some() {
                    for p in crate::lenient::unknown::<crate::viewport::ViewportType>(&value) {
                        crate::lenient::remove(&mut value, &p);
                    }
                }
                match serde_json::from_value::<crate::viewport::ViewportType>(value) {
                    Ok(t) => {
                        parsed.insert(name, t);
                    }
                    Err(_) => return,
                }
            }
            parsed
        }
        None => crate::viewport::default_types(),
    };
    if let Some(elements) = obj.get_mut("elements").and_then(Value::as_object_mut) {
        for e in elements.values_mut() {
            let Some(eo) = e.as_object_mut() else { continue };
            if eo.get("category").and_then(Value::as_str) != Some("viewport") {
                continue;
            }
            let current = eo.get("type").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
            let current_name = current.as_ref().map(|n| type_names.get(n).cloned().unwrap_or_else(|| n.clone()));
            // A type's offset from an earlier build becomes every viewport of that type its own, unless it has one.
            if let Some(offset) = current_name.as_ref().and_then(|n| type_offsets.get(n))
                && !eo.contains_key("title_offset")
                && *offset != P2(0.0, 0.0)
            {
                eo.insert("title_offset".into(), serde_json::json!([offset.0, offset.1]));
                changed = true;
            }
            let has_legacy = LEGACY_VIEWPORT_TITLE_KEYS.iter().any(|k| eo.contains_key(*k));
            if !has_legacy && current.is_some() {
                continue;
            }
            let mut wanted = current_name.as_ref().and_then(|n| types.get(n).cloned()).unwrap_or_default();
            if let Some(x) = eo.remove("title_visible")
                && let Some(b) = x.as_bool()
            {
                wanted.title_visible = b;
            }
            if let Some(x) = eo.remove("title_scale_visible")
                && let Some(b) = x.as_bool()
            {
                wanted.title_scale_visible = b;
            }
            if let Some(x) = eo.remove("title_rule_visible")
                && let Some(b) = x.as_bool()
            {
                wanted.title_rule_visible = b;
            }
            if let Some(x) = eo.remove("title_rule_extra")
                && let Some(n) = x.as_f64()
            {
                wanted.title_rule_extra = n;
            }
            if let Some(x) = eo.remove("title_alignment")
                && let Ok(a) = serde_json::from_value::<TitleAlign>(x)
            {
                wanted.title_alignment = a;
            }
            if let Some(x) = eo.remove("title_margin")
                && let Some(n) = x.as_f64()
            {
                wanted.title_margin = n;
            }
            if let Some(x) = eo.remove("title_type") {
                wanted.title_format = match x {
                    Value::Null => None,
                    Value::String(name) => {
                        text_types.get(&name).and_then(|tt| serde_json::from_value::<crate::text::TextType>(tt.clone()).ok())
                    }
                    _ => None,
                };
            }
            if let Some(x) = eo.remove("title_text")
                && let Some(s) = x.as_str()
            {
                wanted.title_text = s.to_string();
            }
            let name = if let Some((n, _)) = types.iter().find(|(_, t)| **t == wanted) {
                n.clone()
            } else if types.len() < crate::viewport::MAX_TYPES {
                let n = crate::viewport::fresh_name(&types, "Viewport Title");
                types.insert(n.clone(), wanted);
                n
            } else {
                crate::viewport::default_type(&types).map(String::from).unwrap_or_else(|| crate::viewport::DEFAULT_VIEWPORT.to_string())
            };
            eo.insert("type".into(), Value::String(name));
            changed = true;
        }
    }
    if changed && let Ok(t) = serde_json::to_value(&types) {
        obj.insert("viewport_types".into(), t);
    }
}

impl Model {
    /// What technical standard (NBR, ISO, ANSI, EU, JIS) drawing conventions follow: the project's own, else ISO. A project made
    /// before standards existed has none, and its sheets are not changed by guessing one from its language or units.
    ///
    /// A standard of the project's reports the built-in one it was based on; its own values are in
    /// [`Model::standard_definition`].
    pub fn standard(&self) -> crate::standards::TechnicalStandard {
        use crate::standards::{StandardRef, TechnicalStandard};
        let mut reference = self.standard.clone();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(StandardRef::Custom(name)) = reference {
            if !seen.insert(name.clone()) {
                return TechnicalStandard::Iso;
            }
            let Some(definition) = self.standards.get(&name) else { return TechnicalStandard::Iso };
            match &definition.base {
                Some(base) => {
                    if let Some(std) = base.builtin {
                        return std;
                    }
                    reference = base.custom.clone().map(StandardRef::Custom);
                }
                None => return TechnicalStandard::Iso,
            }
        }
        match reference {
            Some(StandardRef::Builtin(std)) => std,
            _ => TechnicalStandard::Iso,
        }
    }

    /// The complete definition of the standard the project follows: a built-in one from its cache, one of the project's, else
    /// ISO.
    pub fn standard_definition(&self) -> std::borrow::Cow<'_, crate::standards::StandardDefinition> {
        use crate::standards::StandardRef;
        match &self.standard {
            Some(StandardRef::Builtin(std)) => std::borrow::Cow::Borrowed(std.definition()),
            Some(StandardRef::Custom(name)) => match self.standards.get(name) {
                Some(definition) => std::borrow::Cow::Borrowed(definition),
                None => std::borrow::Cow::Borrowed(crate::standards::TechnicalStandard::Iso.definition()),
            },
            None => std::borrow::Cow::Borrowed(crate::standards::TechnicalStandard::Iso.definition()),
        }
    }

    /// The code of the built-in standard the project follows, or the name of its own; none when it follows none.
    pub fn standard_code(&self) -> Option<&str> {
        match &self.standard {
            Some(crate::standards::StandardRef::Builtin(std)) => Some(std.code()),
            Some(crate::standards::StandardRef::Custom(name)) => Some(name),
            None => None,
        }
    }

    /// Whether the project follows a built-in standard, whose pens, styles, sheets and types are read-only here.
    pub fn standard_locked(&self) -> bool {
        matches!(self.standard, Some(crate::standards::StandardRef::Builtin(_)))
    }

    /// The project's own standard it follows, if any, to be edited.
    pub fn custom_standard_mut(&mut self) -> Option<&mut crate::standards::StandardDefinition> {
        let crate::standards::StandardRef::Custom(name) = self.standard.as_ref()? else { return None };
        let name = name.clone();
        self.standards.get_mut(&name)
    }

    /// The margins and title block the standard the project follows gives sheet `size`.
    pub fn standard_margins(&self, size: &str) -> crate::standards::SheetMargins {
        let definition = self.standard_definition();
        let size = crate::model::paper_name(size);
        let margins = |wanted: &str| {
            let wanted_paper = crate::model::paper(wanted);
            definition
                .sheets
                .iter()
                .find(|(key, _)| {
                    crate::model::paper_name(key) == wanted || (wanted_paper.is_some() && crate::model::paper(key) == wanted_paper)
                })
                .map(|(_, margins)| *margins)
        };
        margins(&size).or_else(|| margins("A3")).unwrap_or_else(|| crate::standards::TechnicalStandard::Iso.sheet_margins(&size))
    }

    /// The name of the level type the standard adopts: its `Level Head`, else the first it owns.
    pub fn adopted_level_type_name(&self) -> Option<String> {
        self.standard_definition().adopted_level_head().map(|(name, _)| name.clone())
    }

    /// The name of the spot elevation type the standard adopts: its `Spot Elevation`, else the first it owns.
    pub fn adopted_spot_type_name(&self) -> Option<String> {
        self.standard_definition().adopted_spot_elevation().map(|(name, _)| name.clone())
    }

    /// The name of the section type the standard adopts: its `Section`, else the first it owns.
    pub fn adopted_section_type_name(&self) -> Option<String> {
        self.standard_definition().adopted_section_type().map(|(name, _)| name.clone())
    }

    /// The name of the elevation type the standard adopts: its `Elevation`, else the first it owns.
    pub fn adopted_elevation_type_name(&self) -> Option<String> {
        self.standard_definition().adopted_elevation_type().map(|(name, _)| name.clone())
    }

    /// The name of the text type the standard adopts, for annotations and dimensions.
    pub fn adopted_text_type_name(&self) -> Option<String> {
        self.standard_definition().adopted_text_type().map(|(name, _)| name.clone())
    }

    /// Why a label of type `actual` can't stand here, when the project adopts its standard's annotation types.
    pub fn adopted_annotation_error(&self, who: &str, what: &str, actual: &str, wanted: &str) -> String {
        format!(
            "{who} is of {what} `{actual}`; the project adopts the type of the technical standard `{}` (`{wanted}`): give it \
             `{wanted}`, change the standard, or turn Adopt Dimensions & Annotations off with \
             `standard {{\"adopt_dimension_types\": false}}`",
            self.standard().short_name()
        )
    }

    /// The name of the dimension type the standard the project follows owns.
    pub fn standard_dimension_type_name(&self) -> String {
        self.standard_definition().standard_dimension().0
    }

    /// The dimension type a new dimension of `kind` takes: the standard's own when the project adopts it, else the project's
    /// usual first type for that kind.
    pub fn dimension_type_for_new(&self, kind: crate::model::DimKind) -> String {
        if self.adopt_dimension_types {
            self.standard_dimension_type_name()
        } else {
            crate::dims::default_type(&self.dimension_types, kind).cloned().unwrap_or_default()
        }
    }

    /// Why a dimension of type `actual` can't stand here, when the project adopts its standard's dimension type.
    pub fn adopted_dimension_error(&self, who: &str, actual: &str) -> String {
        let wanted = self.standard_dimension_type_name();
        format!(
            "{who} is of dimension type `{actual}`; the project adopts the dimension type of the technical standard `{}` (`{wanted}`): \
             give it `{wanted}`, change the standard, or turn Adopt Dimensions & Annotations off with \
             `standard {{\"adopt_dimension_types\": false}}`",
            self.standard().short_name()
        )
    }

    /// Where the project's values differ from those of the standard it follows. Categories and types the standard doesn't name
    /// are not compared.
    pub fn standard_differs(&self) -> crate::standards::StandardDiffers {
        // A family's parts take ids and GUIDs when the library syncs them; they are not a difference of its drawing.
        fn same_family(a: &crate::family::Family, b: &crate::family::Family) -> bool {
            fn strip(value: &mut serde_json::Value) {
                match value {
                    serde_json::Value::Object(map) => {
                        map.remove("id");
                        map.remove("guid");
                        for value in map.values_mut() {
                            strip(value);
                        }
                    }
                    serde_json::Value::Array(items) => {
                        for item in items {
                            strip(item);
                        }
                    }
                    _ => {}
                }
            }
            let mut a = serde_json::to_value(a).unwrap_or_default();
            let mut b = serde_json::to_value(b).unwrap_or_default();
            strip(&mut a);
            strip(&mut b);
            a == b
        }
        let definition = self.standard_definition();
        let line_weights = self.line_weights().as_ref() != &definition.line_weights;
        let object_styles = definition.object_styles.iter().any(|(category, style)| self.object_style(category) != *style);
        let annotation_types = definition.level_heads.iter().any(|(name, t)| self.level_types.get(name) != Some(t))
            || definition.spot_elevations.iter().any(|(name, t)| self.spot_elevation_types.get(name) != Some(t));
        let section_types = definition.section_types.iter().any(|(name, t)| self.section_types.get(name) != Some(t));
        let elevation_types = definition.elevation_types.iter().any(|(name, t)| self.elevation_types.get(name) != Some(t));
        let text_types = definition.text_types.iter().any(|(name, t)| self.text_types.get(name) != Some(t));
        let annotation_families =
            definition.annotation_families.iter().any(|(name, f)| self.families.get(name).is_none_or(|mine| !same_family(mine, f)));
        crate::standards::StandardDiffers {
            line_weights,
            object_styles,
            annotation_types,
            section_types,
            elevation_types,
            text_types,
            annotation_families,
        }
    }

    /// Its line weights changed: a standard of the project's keeps them too, so switching away and back restores them.
    pub fn standard_line_weights_changed(&mut self) {
        let line_weights = self.line_weights().into_owned();
        if let Some(definition) = self.custom_standard_mut() {
            definition.line_weights = line_weights;
        }
    }

    /// Its object style of `category` changed, or went back to what a project starts with: a standard of the project's keeps
    /// the categories it owns; a category outside its definition stays the project's.
    pub fn standard_object_style_changed(&mut self, category: &str, style: Option<crate::styles::ObjectStyle>) {
        let owned = self.custom_standard_mut().is_some_and(|definition| definition.object_styles.contains_key(category));
        if !owned {
            return;
        }
        if let Some(definition) = self.custom_standard_mut() {
            match style {
                Some(style) => definition.object_styles.insert(category.to_string(), style),
                None => definition.object_styles.remove(category),
            };
        }
    }

    /// Its object styles went back to what a project starts with: a standard of the project's owns none now.
    pub fn standard_object_styles_reset(&mut self) {
        if let Some(definition) = self.custom_standard_mut() {
            definition.object_styles.clear();
        }
    }

    /// Its level type `name` changed, or went, as a standard of the project's keeps it.
    pub fn standard_level_type_changed(&mut self, name: &str, value: Option<&crate::elevation_types::LevelType>) {
        let Some(definition) = self.custom_standard_mut() else { return };
        match value {
            Some(value) => definition.level_heads.insert(name.to_string(), value.clone()),
            None => definition.level_heads.remove(name),
        };
    }

    /// Its spot elevation type `name` changed, or went, as a standard of the project's keeps it.
    pub fn standard_spot_type_changed(&mut self, name: &str, value: Option<&crate::elevation_types::SpotElevationType>) {
        let Some(definition) = self.custom_standard_mut() else { return };
        match value {
            Some(value) => definition.spot_elevations.insert(name.to_string(), value.clone()),
            None => definition.spot_elevations.remove(name),
        };
    }

    /// Its section type `name` changed, or went, as a standard of the project's keeps it.
    pub fn standard_section_type_changed(&mut self, name: &str, value: Option<&crate::headings::SectionType>) {
        let Some(definition) = self.custom_standard_mut() else { return };
        match value {
            Some(value) => definition.section_types.insert(name.to_string(), value.clone()),
            None => definition.section_types.remove(name),
        };
    }

    /// Its elevation type `name` changed, or went, as a standard of the project's keeps it.
    pub fn standard_elevation_type_changed(&mut self, name: &str, value: Option<&crate::headings::ElevationType>) {
        let Some(definition) = self.custom_standard_mut() else { return };
        match value {
            Some(value) => definition.elevation_types.insert(name.to_string(), value.clone()),
            None => definition.elevation_types.remove(name),
        };
    }

    /// Its text type `name` changed, or went, as a standard of the project's keeps it.
    pub fn standard_text_type_changed(&mut self, name: &str, value: Option<&crate::text::TextType>) {
        let Some(definition) = self.custom_standard_mut() else { return };
        match value {
            Some(value) => definition.text_types.insert(name.to_string(), value.clone()),
            None => definition.text_types.remove(name),
        };
    }

    /// A length rounded to the project's rounding, before the point: 1 to the nearest 10, 2 to 100, 3 to 1000 in its units.
    pub fn rounded_mm(&self, mm: f64) -> f64 {
        self.rounding.map_or(mm, |digits| self.units.round_before(mm, digits))
    }

    /// A length as the project shows it: in its units, to its decimals (`Units::length_to`), rounded as the project asks.
    pub fn length(&self, mm: f64) -> String {
        self.units.length_to(self.rounded_mm(mm), self.decimals)
    }

    /// An area in mm² as the project shows it, with its unit.
    pub fn area(&self, mm2: f64) -> (f64, &'static str) {
        self.display.area(self.units, mm2)
    }

    /// A volume in mm³ as the project shows it, with its unit.
    pub fn volume_shown(&self, mm3: f64) -> (f64, &'static str) {
        self.display.volume(self.units, mm3)
    }

    /// An angle in degrees as the project shows it, with its unit.
    pub fn angle(&self, degrees: f64) -> (f64, &'static str) {
        self.display.angle(degrees)
    }

    /// A slope in degrees as the project shows it (degrees or percent), with its unit.
    pub fn slope(&self, degrees: f64) -> (f64, &'static str) {
        self.display.slope(degrees)
    }

    /// A mass density in kg/m³ as the project shows it, with its unit.
    pub fn mass_density(&self, kg_m3: f64) -> (f64, &'static str) {
        self.display.mass_density(kg_m3)
    }

    /// A time in seconds as the project shows it, with its unit.
    pub fn time(&self, seconds: f64) -> (f64, &'static str) {
        self.display.time(seconds)
    }

    /// A speed in m/s as the project shows it, with its unit.
    pub fn speed(&self, m_s: f64) -> (f64, &'static str) {
        self.display.speed(m_s)
    }

    /// [`Model::length`] with its unit, as the desktop labels one (`Units::with_unit_to`).
    pub fn with_unit(&self, mm: f64) -> String {
        self.units.with_unit_to(self.rounded_mm(mm), self.decimals)
    }

    /// A length as a field to edit is filled, in the project's units and decimals (`Units::field_to`). When the project
    /// rounds it to another length, the field says the value itself in mm, so a field left alone keeps it.
    pub fn field(&self, mm: f64) -> String {
        let rounded = self.rounded_mm(mm);
        if rounded != mm { format!("{} mm", (mm * 1e3).round() / 1e3 + 0.0) } else { self.units.field_to(mm, self.decimals) }
    }

    /// The places after the point its lengths show: what `decimals` asks, else the fewest its units allow; none for inches and
    /// feet-inches, which show sixteenths.
    pub fn decimals_shown(&self) -> Option<u8> {
        let range = self.units.decimals()?;
        let fewest = self.units.fewest()?;
        Some(self.decimals.map_or(fewest, |d| d.clamp(*range.start(), *range.end())))
    }

    /// The signs a drawing label prints: the project's own, else the Length format's, `fallback` standing in for the
    /// signs that format leaves out, so a label keeps its own convention until the project sets one.
    pub fn drawing_signs(&self, fallback: crate::dims::Signs) -> crate::dims::Signs {
        match &self.signs {
            Some(signs) => signs.clone(),
            None => self.display.options(crate::units::Quantity::Length).signs(fallback),
        }
    }

    /// Adapt the project to the standard `reference` follows: sets the technical standard and optionally copies its line
    /// weights, object styles, annotation types and units into the project.
    pub fn apply_standard(
        &mut self,
        reference: crate::standards::StandardRef,
        line_weights: bool,
        object_styles: bool,
        units: bool,
        annotation_types: bool,
        dimension_types: bool,
    ) {
        self.standard = Some(reference);
        let definition = self.standard_definition().into_owned();
        let locked = self.standard_locked();
        self.adopt_dimension_types = dimension_types;
        if units {
            let was = self.units;
            if definition.default_units.imperial() && !self.units.imperial() {
                self.units = Units::FeetInches;
            } else if !definition.default_units.imperial() && self.units.imperial() {
                self.units = definition.default_units;
            }
            // The places of one unit are not another's.
            if self.units != was {
                self.decimals = None;
                self.rounding = None;
            }
        }
        if line_weights {
            self.line_weights = Some(definition.line_weights.clone());
        }
        if object_styles {
            for (category, style) in &definition.object_styles {
                // A line pattern the project hasn't got by name is drawn solid.
                let mut style = style.clone();
                style.pattern = style.pattern.filter(|p| self.line_patterns.contains_key(p));
                self.object_styles.insert(category.clone(), style);
            }
        }
        // Under a built-in standard a family of the project's with a different definition is kept, and the heading that
        // would draw it falls back to the built-in mark.
        let blocked: std::collections::BTreeSet<String> = if locked {
            definition
                .annotation_families
                .iter()
                .filter(|(name, family)| self.families.get(*name).is_some_and(|mine| mine != *family))
                .map(|(name, _)| name.clone())
                .collect()
        } else {
            std::collections::BTreeSet::new()
        };
        let heading = |h: &mut crate::headings::Heading| {
            if let Some(family) = &h.family
                && blocked.contains(&family.family)
            {
                h.family = None;
            }
        };
        if annotation_types {
            for (name, t) in &definition.level_heads {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.level_types.insert(name.clone(), t);
            }
            for (name, t) in &definition.spot_elevations {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.spot_elevation_types.insert(name.clone(), t);
            }
            for (name, t) in &definition.section_types {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.section_types.insert(name.clone(), t);
            }
            for (name, t) in &definition.elevation_types {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.elevation_types.insert(name.clone(), t);
            }
            for (name, t) in &definition.text_types {
                self.text_types.insert(name.clone(), t.clone());
            }
        } else {
            // The project keeps its own, but a type the standard owns must exist for it to own.
            for (name, t) in &definition.level_heads {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.level_types.entry(name.clone()).or_insert(t);
            }
            for (name, t) in &definition.spot_elevations {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.spot_elevation_types.entry(name.clone()).or_insert(t);
            }
            for (name, t) in &definition.section_types {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.section_types.entry(name.clone()).or_insert(t);
            }
            for (name, t) in &definition.elevation_types {
                let mut t = t.clone();
                heading(&mut t.heading);
                self.elevation_types.entry(name.clone()).or_insert(t);
            }
            for (name, t) in &definition.text_types {
                self.text_types.entry(name.clone()).or_insert_with(|| t.clone());
            }
        }
        // The annotation families the standard owns: under a built-in standard a family of the project's own with the same
        // name is never replaced; a standard of the project's owns its families and updates them.
        for (name, family) in &definition.annotation_families {
            if locked {
                self.families.entry(name.clone()).or_insert_with(|| family.clone());
            } else {
                self.families.insert(name.clone(), family.clone());
            }
        }
        if dimension_types {
            // The standard's dimension type becomes the project's, and every dimension already drawn takes it. Its adopted
            // level head and spot elevation do the same for their labels: the tab is one thing.
            let (name, dimension_type) = definition.standard_dimension();
            self.dimension_types.insert(name.clone(), dimension_type);
            let adopted_level = definition.adopted_level_head().map(|(name, t)| (name.clone(), t.clone()));
            let adopted_spot = definition.adopted_spot_elevation().map(|(name, t)| (name.clone(), t.clone()));
            let adopted_section = definition.adopted_section_type().map(|(name, t)| (name.clone(), t.clone()));
            let adopted_elevation = definition.adopted_elevation_type().map(|(name, t)| (name.clone(), t.clone()));
            if let Some((name, t)) = &adopted_level {
                self.level_types.insert(name.clone(), t.clone());
            }
            if let Some((name, t)) = &adopted_spot {
                self.spot_elevation_types.insert(name.clone(), t.clone());
            }
            if let Some((name, t)) = &adopted_section {
                self.section_types.insert(name.clone(), t.clone());
            }
            if let Some((name, t)) = &adopted_elevation {
                self.elevation_types.insert(name.clone(), t.clone());
            }
            for element in self.elements.values_mut() {
                match element {
                    Element::Dimension(dimension) => dimension.type_name = name.clone(),
                    Element::Dimension3D(dimension) => dimension.type_name = name.clone(),
                    Element::Level(level) => {
                        if let Some((name, _)) = &adopted_level {
                            level.type_name = Some(name.clone());
                        }
                    }
                    Element::Spot(spot) if !spot.coordinate => {
                        if let Some((name, _)) = &adopted_spot {
                            spot.type_name = Some(name.clone());
                        }
                    }
                    Element::Section(section) => {
                        if let Some((name, _)) = &adopted_section {
                            section.type_name = Some(name.clone());
                        }
                    }
                    Element::Elevation(section) => {
                        if let Some((name, _)) = &adopted_elevation {
                            section.type_name = Some(name.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// What its pens draw on paper: its own line weights, or those a project in its units starts with.
    pub fn line_weights(&self) -> std::borrow::Cow<'_, crate::pen::LineWeights> {
        match &self.line_weights {
            Some(lw) => std::borrow::Cow::Borrowed(lw),
            None => std::borrow::Cow::Owned(crate::pen::LineWeights::default_for(self.units)),
        }
    }

    /// An empty project with two levels and a few types to start from.
    pub fn new(name: &str) -> Model {
        Model::new_in(name, Language::English)
    }

    /// An empty project in `language`: its two levels named in it.
    pub fn new_in(name: &str, language: Language) -> Model {
        let standard = match language {
            Language::Portuguese => Some(crate::standards::StandardRef::Builtin(crate::standards::TechnicalStandard::Nbr)),
            Language::Ukrainian => Some(crate::standards::StandardRef::Builtin(crate::standards::TechnicalStandard::Ua)),
            _ => None,
        };
        let mut m = Model {
            format: FORMAT,
            name: name.into(),
            uid: fresh_uid(),
            units: Units::default(),
            decimals: None,
            signs: None,
            rounding: None,
            display: crate::units::DisplayUnits::default(),
            language,
            room_area: RoomArea::default(),
            room_area_default: WallArea::default(),
            halftone: crate::graphics::HALFTONE,
            next_id: FIRST_ID,
            types: Types::default().into(),
            materials: BTreeMap::new().into(),
            images: BTreeMap::new(),
            pdfs: BTreeMap::new(),
            clouds: BTreeMap::new(),
            cads: BTreeMap::new(),
            families: BTreeMap::new().into(),
            parameters: BTreeMap::new(),
            dictionaries: BTreeMap::new(),
            classification: Default::default(),
            parameter_map: BTreeMap::new(),
            view_filters: BTreeMap::new(),
            view_templates: graphics::starter_templates(language),
            schedule_styles: BTreeMap::new(),
            phases: phasing::phases(language),
            phase_filters: phasing::filters(language),
            phase_overrides: phasing::overrides(),
            option_sets: BTreeMap::new(),
            line_weights: None,
            standard,
            standards: BTreeMap::new(),
            adopt_dimension_types: false,
            codes: Default::default(),
            building_code: None,
            stair_rules: None,
            building_codes: Vec::new(),
            object_styles: BTreeMap::new(),
            subcategories: Vec::new(),
            line_patterns: lines::patterns(language),
            line_styles: lines::styles(language),
            fill_patterns: fills::patterns(language),
            region_types: fills::region_types(language),
            area_sets: crate::areas::sets(language),
            area_types: crate::areas::types(language),
            text_types: crate::text::types(language),
            viewport_types: crate::viewport::default_types(),
            dimension_types: crate::dims::types(),
            spot_coordinate_types: crate::spots::types(),
            spot_elevation_types: crate::elevation_types::spot_types(),
            level_types: crate::elevation_types::level_types(),
            section_types: crate::headings::section_types(),
            elevation_types: crate::headings::elevation_types(),
            grid_types: crate::grids::types(language),
            detail_groups: BTreeMap::new(),
            model_groups: BTreeMap::new(),
            title_blocks: BTreeMap::new(),
            title_values: BTreeMap::new(),
            pinned: BTreeSet::new(),
            reinforcement: BTreeMap::new(),
            print_sets: BTreeMap::new(),
            publish_sets: BTreeMap::new(),
            starting_view: None,
            plant_databases: Vec::new(),
            browser: Default::default(),
            browser_schemes: BTreeMap::new(),
            voltages: crate::electrical::voltages(),
            distribution_systems: crate::electrical::distribution_systems(),
            wire_types: crate::electrical::wire_types(),
            georeference: None,
            spatial_guids: Default::default(),
            demand_factors: BTreeMap::new(),
            routing_settings: Default::default(),
            coordinates: crate::coordinates::Coordinates::named(language.word(crate::coordinates::INTERNAL)),
            elements: Elements::new(),
            library: crate::library::Library::default(),
            loaded: BTreeMap::new(),
            derived: Default::default(),
            code_cache: Default::default(),
        };
        // A library to start from: each material its colour, its cut's pattern and its surface's, and the texture it has.
        for (name, color, cut, surface, texture) in [
            (msg!("Brick"), [178, 92, 70], Pattern::Brick, Pattern::Brick, Some(Kind::Brick)),
            ("Insulation", [232, 214, 140], Pattern::Insulation, Pattern::None, Some(Kind::Insulation)),
            (msg!("Concrete block"), [176, 176, 170], Pattern::Crosshatch, Pattern::None, Some(Kind::Block)),
            ("Plaster", [238, 234, 224], Pattern::None, Pattern::None, Some(Kind::Plaster)),
            ("Concrete", [188, 188, 182], Pattern::Concrete, Pattern::None, Some(Kind::Concrete)),
            (msg!("Screed"), [206, 200, 188], Pattern::Concrete, Pattern::None, Some(Kind::Concrete)),
            ("Timber", [196, 154, 102], Pattern::Diagonal, Pattern::Horizontal, Some(Kind::Boards)),
            (msg!("Gypsum board"), [242, 242, 238], Pattern::None, Pattern::None, None),
            (msg!("Ceramic tile"), [222, 220, 210], Pattern::Solid, Pattern::Grid, Some(Kind::Tile)),
            (msg!("Roof tiles"), [170, 86, 64], Pattern::Solid, Pattern::Horizontal, Some(Kind::Roof)),
            ("Membrane", [70, 70, 74], Pattern::Solid, Pattern::None, None),
            ("Fabric", [176, 160, 136], Pattern::None, Pattern::None, Some(Kind::Fabric)),
            ("Porcelain", [244, 244, 240], Pattern::None, Pattern::None, None),
            ("Glass", [166, 200, 228], Pattern::None, Pattern::None, None),
            ("Metal", [150, 152, 158], Pattern::Solid, Pattern::None, Some(Kind::Metal)),
            ("PVC", [226, 226, 214], Pattern::Solid, Pattern::None, None),
            (msg!("Copper"), [184, 115, 51], Pattern::Solid, Pattern::None, Some(Kind::Metal)),
            // What the generic plant families are made of (`crate::plants::generic`).
            (msg!("Foliage"), crate::plants::generic::FOLIAGE_COLOR, Pattern::None, Pattern::None, None),
            (msg!("Bark"), crate::plants::generic::BARK_COLOR, Pattern::None, Pattern::None, None),
        ] {
            let texture = texture.map(Texture::new);
            // Glass is the one that lets the building behind it show.
            let transparency = if name == "Glass" { GLASS_TRANSPARENCY } else { 0 };
            let mass = crate::takeoff::density_of(name);
            m.materials.insert(
                language.word(name).into(),
                Material {
                    color,
                    cut,
                    surface,
                    texture,
                    transparency,
                    density: mass.density,
                    mass_per_m2: mass.per_area,
                    ..Material::default()
                },
            );
        }
        // Ground and finishes shown by a picture: an image fill on their surfaces in plan, the same picture their texture in 3D,
        // each a tile `size` mm across and up (the pictures' sources are in `assets/materials/README.md` and NOTICE).
        for (name, file, bytes, color, cut, size) in [
            (msg!("Grass"), "grass", &include_bytes!("../assets/materials/grass.jpg")[..], [71, 85, 45], Pattern::None, [1000.0, 1000.0]),
            (
                msg!("Gravel"),
                "gravel",
                &include_bytes!("../assets/materials/gravel.jpg")[..],
                [106, 98, 70],
                Pattern::Concrete,
                [1000.0, 1000.0],
            ),
            (msg!("Wood"), "wood", &include_bytes!("../assets/materials/wood.jpg")[..], [154, 112, 66], Pattern::Diagonal, [600.0, 600.0]),
            (
                msg!("Paving"),
                "paving",
                &include_bytes!("../assets/materials/paving.jpg")[..],
                [134, 135, 131],
                Pattern::Concrete,
                [800.0, 512.0],
            ),
            (msg!("Water"), "water", &include_bytes!("../assets/materials/water.jpg")[..], [65, 175, 189], Pattern::None, [2000.0, 2000.0]),
            // Pine is the starter framing types' members; OSB and MDF sheathe and line them.
            (msg!("Pine"), "pine", &include_bytes!("../assets/materials/pine.jpg")[..], [218, 203, 167], Pattern::Diagonal, [600.0, 423.0]),
            (msg!("OSB"), "osb", &include_bytes!("../assets/materials/osb.jpg")[..], [225, 193, 139], Pattern::Diagonal, [600.0, 732.0]),
            (msg!("MDF"), "mdf", &include_bytes!("../assets/materials/mdf.jpg")[..], [216, 164, 127], Pattern::Diagonal, [600.0, 600.0]),
            // Lap siding, the framed wall types' outside: four boards of 175 mm showing to the picture.
            (
                msg!("Siding"),
                "siding",
                &include_bytes!("../assets/materials/siding.jpg")[..],
                [209, 198, 188],
                Pattern::Diagonal,
                [730.0, 700.0],
            ),
            (
                msg!("Marble"),
                "marble",
                &include_bytes!("../assets/materials/marble.jpg")[..],
                [225, 226, 230],
                Pattern::None,
                [1200.0, 692.0],
            ),
        ] {
            let Some(picture) = Picture::bundled(file, bytes) else { continue };
            let id = picture.id();
            m.images.insert(id.clone(), picture);
            let fill = Texture { size, ..Texture::new(Kind::Image) };
            let fill = Texture { image: id, ..fill };
            // Water lets what lies under it show, half and half.
            let transparency = if name == "Water" { WATER_TRANSPARENCY } else { 0 };
            let mass = crate::takeoff::density_of(name);
            // Grass is drawn in plan as its pattern of scattered tufts in dark green, as a site plan's lawn is; its picture
            // is its texture in 3D still.
            let grass = name == "Grass";
            let material = Material {
                color,
                cut,
                surface_pattern: grass.then(|| language.word(crate::fills::GRASS).to_string()),
                surface_color: grass.then_some(GRASS_PEN),
                surface_image: (!grass).then(|| fill.clone()),
                texture: Some(fill),
                transparency,
                density: mass.density,
                mass_per_m2: mass.per_area,
                ..Material::default()
            };
            m.materials.insert(language.word(name).into(), material);
        }
        m.families = crate::family::library(language).into();
        for (n, t) in [("Generic - 200mm", 200.0), ("Interior - 100mm", 100.0)] {
            m.types.wall.insert(n.into(), WallType { thickness: t, layers: Vec::new(), curtain: None, framing: None });
        }
        // An exterior wall's layers, outside in: brick, insulation, a block core, plaster.
        let layer = |function, material: &str, thickness| Layer {
            function,
            material: language.word(material).into(),
            thickness,
            ..Layer::default()
        };
        let layers = vec![
            layer(Function::Finish, "Brick", 100.0),
            layer(Function::Thermal, "Insulation", 50.0),
            layer(Function::Structure, "Concrete block", 140.0),
            layer(Function::Finish, "Plaster", 10.0),
        ];
        m.types.wall.insert("Exterior - 300mm".into(), WallType { thickness: 300.0, layers, curtain: None, framing: None });
        // Timber frame walls, siding outside, gypsum board each side of a stud layer of pine, framed: 89 mm of 2x4s, 160 of
        // KVH 60x160.
        let pine = language.word(msg!("Pine")).to_string();
        let rules =
            [("Timber Frame - 134mm", 89.0, crate::framing::DEFAULT_TYPE), ("Timber Frame - 205mm", 160.0, crate::framing::EUROPEAN_TYPE)];
        #[cfg(model_provider)]
        let rules = rules.into_iter().chain(crate::framing::provider::WALL_PRESETS.iter().copied());
        for (name, studs, framing) in rules {
            let layers = vec![
                layer(Function::Finish, msg!("Siding"), SIDING),
                layer(Function::Finish, msg!("Gypsum board"), 12.5),
                Layer { framed: true, ..layer(Function::Structure, msg!("Pine"), studs) },
                layer(Function::Finish, msg!("Gypsum board"), 12.5),
            ];
            let thickness = SIDING + studs + 25.0;
            m.types.wall.insert(name.into(), WallType { thickness, layers, curtain: None, framing: Some(framing.into()) });
        }
        // A framed exterior wall, outside in: siding on rigid insulation over OSB sheathing on 2x6 studs, gypsum board inside.
        let exterior = vec![
            layer(Function::Finish, msg!("Siding"), SIDING),
            layer(Function::Thermal, "Insulation", 50.0),
            layer(Function::Substrate, msg!("OSB"), 12.0),
            Layer { framed: true, ..layer(Function::Structure, msg!("Pine"), 140.0) },
            layer(Function::Finish, msg!("Gypsum board"), 13.0),
        ];
        let framing = Some(crate::framing::EXTERIOR_TYPE.into());
        m.types
            .wall
            .insert("Timber Frame Exterior - 235mm".into(), WallType { thickness: 235.0, layers: exterior, curtain: None, framing });
        // The framing types a new project starts with: North American 2x4s and 2x6s 16" on centre, and German KVH 60x160 at 625.
        m.types.framing.insert(crate::framing::DEFAULT_TYPE.into(), crate::framing::FramingType::american(Some(pine.clone())));
        m.types.framing.insert(crate::framing::EXTERIOR_TYPE.into(), crate::framing::FramingType::exterior(Some(pine.clone())));
        #[cfg(model_provider)]
        crate::framing::provider::seed(&mut m, &pine);
        m.types.framing.insert(crate::framing::EUROPEAN_TYPE.into(), crate::framing::FramingType::european(Some(pine)));
        m.types.floor.insert("Generic - 200mm".into(), FloorType { thickness: 200.0, layers: Vec::new(), ..Default::default() });
        // Hardscape: 75 mm of paving, a path's, a drive's or a patio's.
        m.types.floor.insert(
            "Paver - 75mm".into(),
            FloorType {
                thickness: 75.0,
                layers: vec![layer(Function::Finish, msg!("Paving"), 75.0)],
                hardscape: true,
                ..Default::default()
            },
        );
        // The ground a new project starts with: 10 mm of grass on gravel, the gravel variable, so the grass follows the
        // top and the gravel fills down to a level underside.
        let ground = vec![
            layer(Function::Finish, msg!("Grass"), 10.0),
            Layer { variable: true, ..layer(Function::Structure, msg!("Gravel"), 290.0) },
        ];
        // Its Contour Display: a line every metre, every fifth in Primary Contours, from 1 km under the origin to 9 km over it.
        let lines = |interval: f64, sub| ContourRange { start: -1_000_000.0, stop: 9_000_000.0, interval, single: false, sub, on: true };
        let contours = vec![lines(5000.0, ContourSub::Primary), lines(1000.0, ContourSub::Secondary)];
        m.types.toposolid.insert(
            "Generic - 300mm".into(),
            FloorType { hardscape: false, thickness: 300.0, layers: ground, framing: None, contours, contour_datum: Default::default() },
        );
        m.types.soffit.insert(crate::soffit::DEFAULT_TYPE.into(), crate::soffit::default_type());
        for (n, w) in [("Single 900 x 2100", 900.0), ("Single 800 x 2100", 800.0)] {
            m.types.door.insert(n.into(), OpeningType { width: w, height: 2100.0, sill: 0.0, operation: None });
        }
        for (n, w, h, s) in [("Fixed 1200 x 1500", 1200.0, 1500.0, 900.0), ("Fixed 600 x 900", 600.0, 900.0, 1100.0)] {
            m.types.window.insert(n.into(), OpeningType { width: w, height: h, sill: s, operation: None });
        }
        m.types.column.insert("Rectangular 400 x 400".into(), ColumnType { width: 400.0, depth: 400.0, round: false, profile: None });
        m.types.column.insert("Round 300".into(), ColumnType { width: 300.0, depth: 300.0, round: true, profile: None });
        // The structure's: concrete columns, footings, beams and strip footings.
        for (n, w, d, round) in [
            ("Concrete 300 x 300", 300.0, 300.0, false),
            ("Concrete 200 x 500", 200.0, 500.0, false),
            ("Concrete Round 400", 400.0, 400.0, true),
        ] {
            m.types.structural_column.insert(n.into(), ColumnType { width: w, depth: d, round, profile: None });
        }
        for (n, w) in [("Footing 1200 x 1200", 1200.0), ("Footing 1500 x 1500", 1500.0)] {
            m.types.footing.insert(n.into(), ColumnType { width: w, depth: w, round: false, profile: None });
        }
        let run = |width, depth, round, material: &str| RunType {
            routing: None,
            width,
            depth,
            round,
            material: language.word(material).into(),
            profile: None,
            clear_section: None,
            lift: 0.0,
            system: String::new(),
            insulation: None,
        };
        let beams = [
            ("Beam 200 x 500", run(200.0, 500.0, false, "Concrete")),
            ("Beam 150 x 400", run(150.0, 400.0, false, "Concrete")),
            ("Steel Tube 150", run(150.0, 150.0, true, "Metal")),
        ];
        m.types.runs.insert("beam".into(), beams.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        m.types.runs.insert("stripfooting".into(), BTreeMap::from([("Strip 600 x 300".to_string(), run(600.0, 300.0, false, "Concrete"))]));
        // The plumbing's: PVC for cold water and drains (outside diameters, mm) and copper for hot water.
        let pipes = [
            ("PVC 25", run(25.0, 25.0, true, "PVC")),
            ("PVC 50", run(50.0, 50.0, true, "PVC")),
            ("PVC 110", run(110.0, 110.0, true, "PVC")),
            ("Copper 22", run(22.0, 22.0, true, "Copper")),
        ];
        m.types.runs.insert("pipe".into(), pipes.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        // The electrical's: PVC and steel conduits (eletrodutos), perforated trays (eletrocalhas) and wires, by their outside size.
        let conduits = [
            ("PVC 20", run(20.0, 20.0, true, "PVC")),
            ("PVC 25", run(25.0, 25.0, true, "PVC")),
            ("PVC 32", run(32.0, 32.0, true, "PVC")),
            ("Steel 25", run(25.0, 25.0, true, "Metal")),
        ];
        m.types.runs.insert("conduit".into(), conduits.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let trays = [
            ("Perforated 100 x 50", run(100.0, 50.0, false, "Metal")),
            ("Perforated 200 x 50", run(200.0, 50.0, false, "Metal")),
            ("Perforated 300 x 100", run(300.0, 100.0, false, "Metal")),
        ];
        m.types.runs.insert("cabletray".into(), trays.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let ducts = [
            ("Rectangular 400 x 300", run(400.0, 300.0, false, "Metal")),
            ("Rectangular 600 x 400", run(600.0, 400.0, false, "Metal")),
            ("Round 300", run(300.0, 300.0, true, "Metal")),
        ];
        m.types.runs.insert("duct".into(), ducts.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let wires = [
            ("Wire 2.5", run(4.0, 4.0, true, "Copper")),
            ("Wire 4", run(5.0, 5.0, true, "Copper")),
            ("Wire 6", run(6.5, 6.5, true, "Copper")),
        ];
        // Lightning protection (NBR 5419): down conductors in steel, copper or flat steel strip, earthing conductors in bare copper.
        let down = [
            ("Steel 8", run(8.0, 8.0, true, "Metal")),
            ("Copper 8", run(8.0, 8.0, true, "Copper")),
            ("Flat 25 x 3", run(25.0, 3.0, false, "Metal")),
        ];
        m.types.runs.insert("downconductor".into(), down.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let ground = [("Copper 9", run(9.0, 9.0, true, "Copper")), ("Steel 8", run(8.0, 8.0, true, "Metal"))];
        m.types.runs.insert("groundconductor".into(), ground.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        // Data and voice cabling (NBR 14565): twisted pair by category, and an optical cable.
        let cables =
            [("Cat6", run(6.0, 6.0, true, "PVC")), ("Cat6A", run(7.5, 7.5, true, "PVC")), ("Optical 3", run(3.0, 3.0, true, "PVC"))];
        m.types.runs.insert("cable".into(), cables.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        // Curbs: a square one, a splayed one, a half battered one and a bullnosed one standing 100 over the paving they
        // edge, and a flush edging; each its section's width by its depth.
        let curb = |width: f64, depth: f64, lift: f64, shape: Option<(crate::profiles::Shape, f64, f64, f64)>| RunType {
            lift,
            profile: shape.map(|(shape, web, flange, radius)| Profile {
                shape,
                name: String::new(),
                web,
                flange,
                thickness: 0.0,
                radius,
                turned: false,
            }),
            ..run(width, depth, false, "Concrete")
        };
        let curbs = [
            ("Curb 150 x 300", curb(150.0, 300.0, 100.0, None)),
            ("Splayed 150 x 300", curb(150.0, 300.0, 100.0, Some((crate::profiles::Shape::Splayed, 75.0, 75.0, 0.0)))),
            ("Half Battered 125 x 255", curb(125.0, 255.0, 100.0, Some((crate::profiles::Shape::Battered, 15.0, 100.0, 0.0)))),
            ("Bullnose 125 x 255", curb(125.0, 255.0, 100.0, Some((crate::profiles::Shape::Bullnose, 0.0, 0.0, 20.0)))),
            ("Flush Edging 50 x 150", curb(50.0, 150.0, 0.0, None)),
        ];
        m.types.runs.insert("curb".into(), curbs.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        m.types.runs.insert("wire".into(), wires.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        // The electrical's: PVC and steel conduits (eletrodutos), perforated trays (eletrocalhas) and wires, by their outside size.
        let conduits = [
            ("PVC 20", run(20.0, 20.0, true, "PVC")),
            ("PVC 25", run(25.0, 25.0, true, "PVC")),
            ("PVC 32", run(32.0, 32.0, true, "PVC")),
            ("Steel 25", run(25.0, 25.0, true, "Metal")),
        ];
        m.types.runs.insert("conduit".into(), conduits.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let trays = [
            ("Perforated 100 x 50", run(100.0, 50.0, false, "Metal")),
            ("Perforated 200 x 50", run(200.0, 50.0, false, "Metal")),
            ("Perforated 300 x 100", run(300.0, 100.0, false, "Metal")),
        ];
        m.types.runs.insert("cabletray".into(), trays.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let ducts = [
            ("Rectangular 400 x 300", run(400.0, 300.0, false, "Metal")),
            ("Rectangular 600 x 400", run(600.0, 400.0, false, "Metal")),
            ("Round 300", run(300.0, 300.0, true, "Metal")),
        ];
        m.types.runs.insert("duct".into(), ducts.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        let wires = [
            ("Wire 2.5", run(4.0, 4.0, true, "Copper")),
            ("Wire 4", run(5.0, 5.0, true, "Copper")),
            ("Wire 6", run(6.5, 6.5, true, "Copper")),
        ];
        m.types.runs.insert("wire".into(), wires.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
        m.types.roof.insert("Generic - 300mm".into(), RoofType { thickness: 300.0, layers: Vec::new(), framing: None });
        m.types.ceiling.insert("Generic - 20mm".into(), CeilingType { thickness: 20.0, grid: 0.0, layers: Vec::new() });
        m.types.ceiling.insert("Tile 600 x 600".into(), CeilingType { thickness: 20.0, grid: 600.0, layers: Vec::new() });
        m.types.railing.insert("Railing - 1000mm".into(), RailingType { height: 1000.0, spacing: 120.0, ..RailingType::default() });
        starter_railings(&mut m, language);
        m.types.room.insert(ROOM_TYPE.into(), RoomType::default());
        m.types.sheet.insert(SHEET_TYPE.into(), SheetType::default());
        m.types.stair = stair_types();
        m.types.ramp = ramp_types();
        crate::curtain::starter_types(&mut m);
        // The routed pipes, ducts, trays and conduits: types whose routing preferences name the built-in fittings.
        for (category, name, t) in crate::routing::starters::run_types(&m, language) {
            m.types.runs.entry(category.to_string()).or_default().insert(name.to_string(), t);
        }
        crate::routing::starters::complete(&mut m);
        crate::fascia::starters::types(&mut m, language);
        crate::gutter::starters::types(&mut m, language);
        let downspout = crate::downspout::default_type(&m);
        m.types.downspout.insert(crate::downspout::DEFAULT_TYPE.into(), downspout);
        let level = language.word("Level");
        m.insert(Element::Level(Level::new(format!("{level} 1"), 0.0)));
        m.insert(Element::Level(Level::new(format!("{level} 2"), 3000.0)));
        m.sync_library();
        m
    }

    /// Every type that may have layers: its category, name, thickness and layers.
    pub fn layered_types(&self) -> impl Iterator<Item = (&'static str, &str, f64, &[Layer])> + '_ {
        let t = &self.types;
        let walls = t.wall.iter().map(|(n, x)| ("wall", n.as_str(), x.thickness, x.layers.as_slice()));
        let floors =
            t.floor.iter().map(|(n, x)| (if x.hardscape { "hardscape" } else { "floor" }, n.as_str(), x.thickness, x.layers.as_slice()));
        let roofs = t.roof.iter().map(|(n, x)| ("roof", n.as_str(), x.thickness, x.layers.as_slice()));
        let ceilings = t.ceiling.iter().map(|(n, x)| ("ceiling", n.as_str(), x.thickness, x.layers.as_slice()));
        let toposolids = t.toposolid.iter().map(|(n, x)| ("toposolid", n.as_str(), x.thickness, x.layers.as_slice()));
        let ramps = t.ramp.iter().map(|(n, x)| ("ramp", n.as_str(), x.thickness, x.layers.as_slice()));
        let soffits = t.soffit.iter().map(|(n, x)| ("soffit", n.as_str(), x.thickness, x.layers.as_slice()));
        walls.chain(floors).chain(roofs).chain(ceilings).chain(toposolids).chain(ramps).chain(soffits)
    }

    /// The layers of type `name` of `category`, a wall's from its exterior in, the others' from
    /// the top down; none for a type without layers.
    pub fn type_layers(&self, category: &str, name: &str) -> &[Layer] {
        // Floor types and hardscape types are kept together, no two of a name: either word finds one.
        let slab = |c: &str| matches!(c, "floor" | "hardscape");
        self.layered_types().find(|(c, n, ..)| (*c == category || (slab(c) && slab(category))) && *n == name).map_or(&[], |(.., l)| l)
    }

    /// Every type's layers, to change.
    pub fn layers_mut(&mut self) -> impl Iterator<Item = &mut Layer> {
        let Types { wall, floor, roof, ceiling, toposolid, ramp, soffit, .. } = &mut *self.types;
        (wall.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(floor.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(roof.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(ceiling.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(toposolid.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(ramp.values_mut().flat_map(|t| t.layers.iter_mut()))
            .chain(soffit.values_mut().flat_map(|t| t.layers.iter_mut()))
    }

    /// `base`'s materials and images put in this model's library, over its own of the same name: what a scratch project a
    /// family is previewed in holds, so the family looks as it would in `base`. Its own stay, since its starter families name
    /// them: a project in another language has other names for them (#609).
    pub fn preview_library(&mut self, base: &Model) {
        self.materials.extend(base.materials.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.images.extend(base.images.iter().map(|(k, v)| (k.clone(), v.clone())));
    }

    /// Every material the types' layers and railing parts name that the library hasn't, put in it: what a project
    /// from before the library, or a file from elsewhere, comes in with.
    pub fn adopt_materials(&mut self) {
        let mut named: Vec<String> = self.layered_types().flat_map(|(.., l)| l.iter().map(|l| l.material.clone())).collect();
        named.extend(self.families.values().flat_map(|f| f.materials()).map(String::from));
        named.extend(self.types.runs.values().flat_map(|t| t.values().map(|t| t.material.clone())));
        for t in self.types.railing.values() {
            named.extend(t.rails.iter().map(|r| r.material.clone()));
            named.extend(t.posts.iter().map(|p| p.material.clone()));
            named.extend(t.panel.iter().map(|p| p.material.clone()));
        }
        named.extend(self.elements.values().flat_map(|e| self.component_materials(e)).map(String::from));
        named.extend(self.elements.values().flat_map(shape_materials).map(String::from));
        for n in named.into_iter().filter(|n| !n.is_empty()) {
            self.materials.entry(n).or_default();
        }
    }

    /// The materials component `e` names itself, in its material parameters.
    fn component_materials<'a>(&self, e: &'a Element) -> Vec<&'a str> {
        let (Some((family, _)), Some(params)) = (e.family(), e.params()) else { return Vec::new() };
        let Some(f) = self.families.get(family) else { return Vec::new() };
        params.iter().filter(|(k, _)| f.material_parameter(k)).filter_map(|(_, v)| v.as_str()).collect()
    }

    /// What names material `name` besides the types' layers: a family, or a component of one.
    pub fn material_user(&self, name: &str) -> Option<String> {
        if let Some((n, _)) = self.families.iter().find(|(_, f)| f.materials().contains(&name)) {
            return Some(format!("family `{n}`"));
        }
        let painted = |e: &Element| {
            e.params().and_then(|p| p.get(crate::paint::KEY)?.as_object()).is_some_and(|o| o.values().any(|v| v.as_str() == Some(name)))
        };
        if let Some((id, e)) = self.elements.iter().find(|(_, e)| painted(e)) {
            return Some(format!("the paint of {} {id}", e.category()));
        }
        if let Some((id, e)) = self.elements.iter().find(|(_, e)| shape_materials(e).any(|m| m == name)) {
            return Some(format!("the imported shape of {} {id}", e.category()));
        }
        // A face of a component painted it.
        let on_a_face = |e: &Element| matches!(e, Element::Component(c) if c.face_paint.iter().any(|p| p.material == name));
        if let Some((id, _)) = self.elements.iter().find(|(_, e)| on_a_face(e)) {
            return Some(format!("the paint of a face of component {id}"));
        }
        self.elements.iter().find(|(_, e)| self.component_materials(e).contains(&name)).map(|(id, _)| format!("component {id}"))
    }

    /// Whether the families' shared parameters agree: a shared GUID is one name and one kind wherever a family holds it, and
    /// a name is one shared GUID, so a schedule's column of it is one parameter.
    fn check_shared_parameters(&self) -> Result<(), String> {
        let mut by_guid: BTreeMap<Guid, (&str, &crate::family::Parameter)> = BTreeMap::new();
        let mut by_name: BTreeMap<&str, (&str, Guid)> = BTreeMap::new();
        for (n, f) in &self.families {
            for p in &f.parameters {
                let Some(g) = p.shared else { continue };
                let who = format!("family `{n}`: parameter `{}` is shared as {g}", p.name);
                if let Some((other, q)) = by_guid.get(&g) {
                    if q.name != p.name {
                        return Err(format!("{who}, which family `{other}` calls `{}`; a shared parameter has one name", q.name));
                    }
                    if q.kind != p.kind {
                        return Err(format!("{who}, which family `{other}` holds as {}, not {}", q.kind.said(), p.kind.said()));
                    }
                }
                if let Some((other, h)) = by_name.get(p.name.as_str())
                    && *h != g
                {
                    return Err(format!("{who}, but family `{other}` shares `{}` as {h}: one name is one shared parameter", p.name));
                }
                by_guid.entry(g).or_insert((n, p));
                by_name.entry(p.name.as_str()).or_insert((n, g));
            }
        }
        Ok(())
    }

    /// Whether the values `params` give an element of family `name` are its instance parameters' own: what the
    /// element sets of the family are instance parameters, none worked out by a formula, materials in the library.
    fn family_values_ok(&self, who: &str, name: &str, f: &Family, params: &BTreeMap<String, serde_json::Value>) -> Result<(), String> {
        for (k, v) in params {
            let Some(p) = f.parameters.iter().find(|p| p.name == *k) else { continue };
            if !p.instance {
                return Err(format!("{who}: `{k}` is a type parameter of `{name}`; change it in its type, with `family`"));
            }
            if let Some(f) = p.driven() {
                return Err(format!(
                    "{who}: `{k}` is worked out by its formula `{f}`; change the formula in family `{name}`, or take it away to set `{k}`"
                ));
            }
            if p.reporting {
                return Err(format!("{who}: `{k}` is a reporting parameter: its dimension says what it is, and nothing sets it"));
            }
            if p.kind == crate::family::Kind::Image
                && let Some(id) = v.as_str()
                && !self.images.contains_key(id)
            {
                return Err(format!("{who}: image `{id}` is missing from the picture library"));
            }
            // A family type, a family it nests of its category (T24).
            f.choice_ok(p, v).map_err(|e| format!("{who}: {e}"))?;
            // A pivot's swing within its limits (F7d).
            if let crate::family::Val::Number(n) = crate::family::read(p, v).map_err(|e| format!("{who}: {e}"))? {
                f.pivot_value_ok(k, n).map_err(|e| format!("{who}: {e}"))?;
            }
            if let crate::family::Val::Text(m) = crate::family::read(p, v).map_err(|e| format!("{who}: {e}"))?
                && p.kind == crate::family::Kind::Material
                && !m.is_empty()
                && !self.materials.contains_key(&m)
            {
                return Err(format!("{who}: material `{m}` isn't in the library; add it with `material`"));
            }
        }
        Ok(())
    }

    /// Material `from`, renamed `to` in the families and their components.
    pub fn rename_material_in_families(&mut self, from: &str, to: &str) {
        for f in self.families.values_mut() {
            f.rename_material(from, to);
        }
        let Model { families, elements, .. } = self;
        for e in elements.values_mut() {
            // Paint of it, on any face.
            if let Some(serde_json::Value::Object(paint)) = e.params_mut().and_then(|p| p.get_mut(crate::paint::KEY)) {
                for v in paint.values_mut().filter(|v| v.as_str() == Some(from)) {
                    *v = serde_json::Value::String(to.into());
                }
            }
            // The parts of its imported shape drawn in it.
            for p in e.imported_mut().into_iter().flatten().flat_map(|s| s.parts.iter_mut()).filter(|p| p.material == from) {
                p.material = to.to_string();
            }
            if let Element::Component(c) = e {
                for p in c.face_paint.iter_mut().filter(|p| p.material == from) {
                    p.material = to.into();
                }
            }
            if let Some(f) = e.family().and_then(|(f, _)| families.get(f))
                && let Some(params) = e.params_mut()
            {
                for (k, v) in params.iter_mut() {
                    if f.material_parameter(k) && v.as_str() == Some(from) {
                        *v = serde_json::Value::String(to.into());
                    }
                }
            }
        }
    }

    /// Adaptive component `c`'s family evaluated on its frames (the family's test placement without frames of its own), in
    /// its own axes, unmirrored.
    pub fn component_adaptive_evaluation(&self, c: &Component) -> Result<crate::adaptive::Evaluation, String> {
        let family = self.families.get(&c.family).ok_or("Unknown family")?;
        let definition = family.adaptive.as_ref().ok_or("Family is not adaptive")?;
        let values = self.component_values(family, c)?;
        Ok(definition.evaluate(&values, c.adaptive.as_ref().unwrap_or(&definition.preview)))
    }

    /// Component `c`'s own axes in the project: at its point, up its level's elevation and its offset, turned by its angle.
    pub fn component_axes(&self, c: &Component) -> Result<crate::adaptive::Frame, String> {
        crate::adaptive::Frame::at([c.at.0, c.at.1, self.elevation(c.level) + c.offset]).transformed([0.; 3], [0., 0., c.angle])
    }

    /// Adaptive component `c`'s placement in its own axes, a frame for every adaptive point: its own, else the family's
    /// test placement's, else the point's in the family. None for a component of a family that isn't adaptive.
    pub fn adaptive_placement(&self, c: &Component) -> Option<crate::adaptive::Placement> {
        let d = self.families.get(&c.family)?.adaptive.as_ref()?;
        Some(d.completed(c.adaptive.as_ref().unwrap_or(&d.preview)))
    }

    /// Adaptive component `c`'s adaptive points in the project, by number: where its grips are and what a placement snaps to.
    pub fn adaptive_points(&self, c: &Component) -> Vec<(u32, crate::adaptive::Frame)> {
        let (Some(placement), Ok(axes)) = (self.adaptive_placement(c), self.component_axes(c)) else { return Vec::new() };
        placement.frames.iter().filter_map(|(n, f)| f.from_local(axes, c.mirrored).ok().map(|f| (*n, f))).collect()
    }

    /// What component `c`'s shape in its own axes is built from: its family, type, mirroring, and of its own values those its
    /// family evaluates, with its adaptive placement. Paint, phase, design-option and project parameters' values live in
    /// `params` too, but no form reads them ([`crate::family::Family::values`] reads its own parameters by name), so copies
    /// differing only in them, as an IFC's copies of one shape do, are built once.
    pub(crate) fn shape_key(&self, c: &Component) -> crate::component_geometry::Key {
        use crate::plants::generic::{AGE, HEIGHT, PLANTED_HEIGHT, SPREAD};
        let family = self.families.get(&c.family);
        // A plant's shape is its shown size's, in steps: plants of any age that come to one size share one shape.
        let grown = family.and_then(|f| crate::plants::generic::seeds(self, f, c));
        let sized = |name: &str| grown.is_some() && [AGE, HEIGHT, PLANTED_HEIGHT, SPREAD].contains(&name);
        let params = family.map(|family| {
            c.params
                .iter()
                .filter(|(name, _)| !sized(name) && family.parameters.iter().any(|p| p.name == **name))
                .collect::<BTreeMap<_, _>>()
        });
        let key = match &grown {
            Some(grown) => serde_json::to_string(&(&params, &c.adaptive, grown)),
            None => serde_json::to_string(&(&params, &c.adaptive)),
        };
        (c.family.clone(), c.type_name.clone(), c.mirrored, key.unwrap_or_default())
    }

    /// Component `c`'s values of its family `f`'s parameters: its type's, its own over them, and for a plant that grows
    /// its shown height and spread over both ([`crate::plants::generic::seeds`]).
    pub fn component_values(&self, f: &Family, c: &Component) -> Result<BTreeMap<String, crate::family::Val>, String> {
        match crate::plants::generic::seeds(self, f, c) {
            Some(seeds) => f.values_seeded(&c.type_name, &c.params, crate::family::DEFAULT_WALL, &seeds),
            None => f.values(&c.type_name, &c.params),
        }
    }

    /// Component `c`'s solids in its own axes, mirrored if it is: each visible form's triangles, its
    /// outline seen from above, from its bottom to its top over its base, what it's made of; none
    /// for one that doesn't build.
    pub fn component_local_pieces(&self, c: &Component) -> Vec<Piece> {
        let own = self.component_family_pieces(c);
        crate::project_geometry::cut_pieces(self, c, &own).ok().flatten().unwrap_or(own)
    }

    /// The shared family shape, before occurrence-specific project cuts.
    pub(crate) fn component_family_pieces(&self, c: &Component) -> Vec<Piece> {
        self.try_component_family_pieces(c).unwrap_or_default()
    }

    /// Build the shared family shape while preserving any build error.
    pub(crate) fn try_component_family_pieces(&self, c: &Component) -> Result<Vec<Piece>, String> {
        let f = self.families.get(&c.family).ok_or_else(|| format!("there's no family `{}`", c.family))?;
        let values = self.component_values(f, c)?;
        let pieces = f.pieces_at(&values, c.adaptive.as_ref())?;
        if !c.mirrored {
            return Ok(pieces);
        }
        // Mirrored, its y turns about its x, and so do its triangles' and outlines' windings.
        let flip = |p: [f64; 3]| [p[0], -p[1], p[2]];
        Ok(pieces
            .into_iter()
            .map(|pc| Piece {
                tris: pc.tris.iter().map(|[a, b, t]| [flip(*a), flip(*t), flip(*b)]).collect(),
                outline: pc.outline.iter().rev().map(|q| P2(q.0, -q.1)).collect(),
                holes: pc.holes.iter().map(|h| h.iter().rev().map(|q| P2(q.0, -q.1)).collect()).collect(),
                ..pc
            })
            .collect())
    }

    /// Component `c`'s plan marks in the model: its family's symbols in its own axes, mirrored if it is, turned and moved to
    /// where it stands. Each mark keeps its symbol's subcategory and colour when given. A label is lettered upright in the
    /// family's axes, so it turns (and mirrors) with the component.
    pub fn component_marks(&self, c: &Component) -> Vec<crate::family::Tagged> {
        self.component_marks_at(c, None)
    }

    /// [`Model::component_marks`] that a plan at detail level `detail` draws ([`crate::family::Family::marks_in`]).
    pub fn component_marks_in(&self, c: &Component, detail: crate::graphics::Detail) -> Vec<crate::family::Tagged> {
        self.component_marks_at(c, Some(detail))
    }

    /// A plant's plan symbol in the model ([`crate::plants::symbol`]): its type's `Plan Symbol` at its shown spread, each
    /// mark with the subcategory it is drawn in (its canopy's or its trunk's), what varies made from `seed` (its GUID).
    /// None for what is not drawn as the plant family is; empty for one tilted with its plane, which has no plan of its own.
    pub fn plant_marks(&self, c: &Component, seed: Guid) -> Option<Vec<crate::family::Tagged>> {
        use crate::plants::{generic, symbol};
        let f = self.families.get(&c.family).filter(|f| generic::draws(f))?;
        let shown = generic::shown(self, f, c)?;
        let placed = self.component_placement(c);
        if !placed.upright {
            return Some(Vec::new());
        }
        let trunk = generic::model_said(f, &c.type_name)
            .and_then(|(_, g)| g.trunk)
            .map_or(0.0, |(_, radius)| 2.0 * radius * generic::bucket(shown.height));
        let seed = (seed.as_u128() ^ (seed.as_u128() >> 64)) as u64;
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let place = |q: P2| {
            let p = placed.place([q.0, flip * q.1, 0.0]);
            P2(p[0], p[1])
        };
        let marks = symbol::marks(generic::plan_symbol(f, &c.type_name), generic::bucket(shown.spread), trunk, seed);
        Some(marks.into_iter().map(|(k, sub, color)| (k.map(place), sub, color)).collect())
    }

    fn component_marks_at(&self, c: &Component, detail: Option<crate::graphics::Detail>) -> Vec<crate::family::Tagged> {
        let Some(f) = self.families.get(&c.family) else { return Vec::new() };
        // A plant's symbol is drawn in code: here with no GUID to vary it by, which reaches as far.
        if let Some(marks) = self.plant_marks(c, Guid::default()) {
            return marks;
        }
        // Its own symbols, and those of the nested instances standing upright on its level planes.
        if f.symbols.is_empty() && f.nested_instances.is_empty() {
            return Vec::new();
        }
        // Tilted with its plane, it has no plan of its own to draw its symbols in.
        let placed = self.component_placement(c);
        if !placed.upright {
            return Vec::new();
        }
        // An offset the checks would refuse (a tool's preview isn't checked) moves nothing.
        let marks = self.component_values(f, c).and_then(|v| {
            let by = crate::family::symbol_offset(&v).unwrap_or(P2(0.0, 0.0));
            match detail {
                Some(d) => f.marks_in(&v, d),
                None => f.marks_tagged(&v),
            }
            .map(|m| (m, by))
        });
        let Ok((marks, by)) = marks else { return Vec::new() };
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        // Its Symbol Offset moves the symbols in its own axes before they are mirrored, turned and placed with it.
        let place = |q: P2| {
            let p = placed.place([q.0 + by.0, flip * (q.1 + by.1), 0.0]);
            P2(p[0], p[1])
        };
        marks.iter().map(|(k, sub, color)| (k.map(place), *sub, *color)).collect()
    }

    /// Where component `c`'s plan symbols have their origin, when its Symbol Offset ([`crate::family::SYMBOL_OFFSET_X`]) moves
    /// them off its point; none where it doesn't, or its family has no symbols to draw there.
    pub fn symbol_origin(&self, c: &Component) -> Option<P2> {
        let f = self.families.get(&c.family)?;
        let named = |n: &str| f.parameters.iter().any(|p| p.name == n);
        if f.symbols.is_empty() || !(named(crate::family::SYMBOL_OFFSET_X) || named(crate::family::SYMBOL_OFFSET_Y)) {
            return None;
        }
        let placed = self.component_placement(c);
        let by = self.component_values(f, c).ok().and_then(|v| crate::family::symbol_offset(&v).ok())?;
        if !placed.upright || by == P2(0.0, 0.0) {
            return None;
        }
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let p = placed.place([by.0, flip * by.1, 0.0]);
        Some(P2(p[0], p[1]))
    }

    /// Component `c`'s model lines (FE-15) in its own axes, mirrored if it is, every one with its Visibility Settings and
    /// subcategory key: kept with its shape's pieces ([`crate::derived::Derived::model_lines`]), so a plan drawn again, a
    /// scene and a section find them without solving its family again.
    pub(crate) fn component_local_model_lines(&self, c: &Component) -> Arc<Vec<crate::family::ModelLinePart>> {
        let Some(f) = self.families.get(&c.family).filter(|f| !f.model_lines.is_empty()) else { return Arc::default() };
        self.derived.model_lines(&self.families, &self.shape_key(c), || {
            let Ok(values) = self.component_values(f, c) else { return Vec::new() };
            let flip = |p: [f64; 3]| [p[0], if c.mirrored { -p[1] } else { p[1] }, p[2]];
            f.model_line_parts(&values).into_iter().map(|(ends, vis, sub)| (ends.map(flip), vis, sub)).collect()
        })
    }

    /// Why Join Geometry and Cut Geometry (T23) leave element `id` alone though it is a wall: a curtain wall (its type has a
    /// pattern), whose own solid is never drawn, only its panels and mullions, so what it cut out of another would be a block no
    /// one sees; or a wall standing in a curtain panel's place (`panel_of`), which is its curtain wall's. None for any other.
    pub fn curtain_refusal(&self, id: Id) -> Option<String> {
        let w = self.wall(id)?;
        if crate::curtain::pattern(self, w).is_some() {
            Some(format!("{} is a curtain wall: its panels and mullions are drawn, not a solid to join or cut", self.shown(id)))
        } else if w.panel_of.is_some() {
            Some(format!(
                "{} stands in a curtain wall's panel: it is part of that curtain wall, which can't be joined or cut",
                self.shown(id)
            ))
        } else {
            None
        }
    }

    /// Whether element `id` may be joined by Join Geometry: a wall, a floor, a roof or a ceiling, and no curtain wall or wall in
    /// a curtain panel's place ([`Model::curtain_refusal`]).
    pub fn joins_geometry(&self, id: Id) -> bool {
        self.elements.get(id).is_some_and(Element::joinable) && self.curtain_refusal(id).is_none()
    }

    /// Component `c`'s model lines (FE-15) in the model, at `detail` in a plan (`plan`) if it says: its family's for its
    /// values, mirrored if it is ([`Model::component_local_model_lines`]), then placed as its family's axes are
    /// ([`Model::component_placement`]).
    pub fn component_model_lines(
        &self,
        c: &Component,
        detail: Option<crate::graphics::Detail>,
        plan: bool,
    ) -> Vec<crate::family::TaggedModelLine> {
        let local = self.component_local_model_lines(c);
        if local.is_empty() {
            return Vec::new();
        }
        let placed = self.component_placement(c);
        local
            .iter()
            .filter(|(_, vis, _)| crate::family::model_line_shown(*vis, detail, plan))
            .map(|(ends, _, sub)| (ends.map(|p| placed.place(p)), *sub))
            .collect()
    }

    /// Component `c`'s model lines (FE-15) placed in the model, every one, with its Visibility Settings and subcategory key:
    /// what a section, an elevation and a 3D view draw, asking the settings by the way they look.
    pub fn component_model_line_parts(&self, c: &Component) -> Vec<crate::family::ModelLinePart> {
        let local = self.component_local_model_lines(c);
        if local.is_empty() {
            return Vec::new();
        }
        let placed = self.component_placement(c);
        local.iter().map(|(ends, vis, sub)| (ends.map(|p| placed.place(p)), *vis, *sub)).collect()
    }

    /// The lines dimensions measure to on component `c` in plan, as Revit's dimension a family instance: its family's
    /// reference planes that stand upright and are a reference (Strong, Weak, or one of the named sides and middles; not Not
    /// a Reference), each where it stands for the component's values ([`crate::family::Family::flexed`]), mirrored if it is,
    /// turned and moved to where it stands, as its symbols are. Its datums are its centre lines: Center (Front/Back), along
    /// it, its `Centre`, and Center (Left/Right), across it, its `Across`; every other plane is `Plane`, by its GUID. The weak
    /// ones come last, so where planes lie over each other the nearest taken is a strong or a named one, as Revit prefers.
    /// None for a component tilted off the plan or placed by adaptive points, or whose family doesn't work out.
    pub fn component_reference_lines(&self, c: &Component) -> Vec<(Face, Line)> {
        let Some(f) = self.families.get(&c.family) else { return Vec::new() };
        let placed = self.component_placement(c);
        if !placed.upright || self.placed_by_points(c) {
            return Vec::new();
        }
        let Ok(values) = self.component_values(f, c) else { return Vec::new() };
        let Ok(flexed) = f.flexed(&values) else { return Vec::new() };
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let place = |p: [f64; 3]| {
            let q = placed.place([p[0], flip * p[1], 0.0]);
            P2(q[0], q[1])
        };
        // Upright: the plane's up runs plumb, so plan sees it edge on, as its line.
        let upright = |u: [f64; 3]| u[2].abs() > 0.0 && u[0].hypot(u[1]) <= 1e-9 * u[2].abs();
        let mut lines: Vec<(bool, Face, Line)> = flexed
            .planes
            .iter()
            .filter(|pl| !pl.level && pl.reference != crate::family::Reference::NotAReference && upright(pl.up))
            .filter_map(|pl| {
                let face = match pl.guid {
                    g if g == crate::family::CENTER_FRONT_BACK => Face::Centre,
                    g if g == crate::family::CENTER_LEFT_RIGHT => Face::Across,
                    g if g.is_nil() => return None,
                    g => Face::Plane(g),
                };
                let (a, b) = (place(pl.start), place(pl.end));
                let weak = pl.reference == crate::family::Reference::Weak;
                (a.dist(b) > 1e-6 && a.is_finite() && b.is_finite()).then_some((weak, face, (a, b)))
            })
            .collect();
        // A stable sort: the family's own order stands within the strong ones and within the weak.
        lines.sort_by_key(|(weak, ..)| *weak);
        lines.into_iter().map(|(_, face, l)| (face, l)).collect()
    }

    /// Where component `c`'s room is found from: its family's room calculation point for its values, mirrored, turned and
    /// moved with it to where it stands (x, y and the height over the project's origin); its insertion point where its family
    /// has none, or the point doesn't work out.
    pub fn component_room_point(&self, c: &Component) -> [f64; 3] {
        let placed = self.component_placement(c);
        let local =
            self.families.get(&c.family).and_then(|f| self.component_values(f, c).ok().and_then(|v| f.room_point(&v).ok().flatten()));
        let Some([x, y, z]) = local else { return placed.insertion };
        placed.place([x, if c.mirrored { -y } else { y }, z])
    }

    /// Component `c`'s connectors, worked out for its type and values, with their place and the way they face in the
    /// model: mirrored if it is, then placed as its family's axes are ([`Model::component_placement`]), so one hosted on a
    /// tilted plane or a face carries them with it (a connector without a place has neither). None for a component whose
    /// family has none or doesn't work out.
    pub fn component_connectors(&self, c: &Component) -> Vec<crate::family::PlacedConnector> {
        let Some(f) = self.families.get(&c.family) else { return Vec::new() };
        let Ok(connectors) = f.connector_values(&c.type_name, &c.params) else { return Vec::new() };
        let placed = self.component_placement(c);
        let flip = |p: [f64; 3]| [p[0], if c.mirrored { -p[1] } else { p[1] }, p[2]];
        let [a, b, z] = placed.axes;
        let turn = |p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| p[0] * a[i] + p[1] * b[i] + p[2] * z[i]) };
        connectors
            .into_iter()
            .map(|k| {
                let at = k.at.map(|p| placed.place(flip(p)));
                let dir = k.direction.map(|d| turn(flip(d)));
                (k, at, dir)
            })
            .collect()
    }

    /// Component `c`'s solids in the model: its own, placed where it stands ([`Model::component_placement`]).
    pub fn component_pieces(&self, c: &Component) -> Vec<Piece> {
        let placed = self.component_placement(c);
        self.component_local_pieces(c).iter().map(|pc| placed.piece(pc)).collect()
    }

    /// Adds an element unchecked; the engine runs [`Model::check`] after every command.
    /// It's given the next id and a new GUID.
    pub fn insert(&mut self, e: Element) -> Id {
        let id = self.fresh_id();
        self.elements.insert(id, e);
        id
    }

    /// Every element's id has six digits or more, and what an element points at is an element of the project, by its GUID.
    /// The library's ids and GUIDs are those of what it has, no name is a GUID, and no id or GUID is two things'.
    fn check_ids(&self) -> Result<(), String> {
        self.check_ids_of(self.elements.iter().map(|(id, e)| (*id, e)), self.library_in_step())
    }

    /// The library's ids and GUIDs as [`Model::check_ids`] asks, whether it is `in_step`, and of the elements, those of
    /// `elements`.
    fn check_ids_of<'a>(&self, elements: impl Iterator<Item = (Id, &'a Element)>, in_step: bool) -> Result<(), String> {
        if !in_step {
            return Err("the library's ids and GUIDs are not those of what it has".into());
        }
        for (id, e) in self.library.entries() {
            if id < FIRST_ID {
                return Err(format!("{} `{}`: ids start at {FIRST_ID}", e.kind.label(), e.name));
            }
            if self.elements.contains_key(id) {
                return Err(format!("{} `{}` and element {id} have the same id", e.kind.label(), e.name));
            }
            if self.elements.contains_key(e.guid) {
                return Err(format!("{} `{}` has the GUID of element {}", e.kind.label(), e.name, self.shown(e.guid)));
            }
            if Guid::parse(&e.name).is_some_and(|g| g.pending().is_none()) {
                return Err(format!("{} `{}`: a name isn't a GUID; name it otherwise", e.kind.label(), e.name));
            }
        }
        for (id, e) in elements {
            if id < FIRST_ID {
                return Err(format!("element {id}: ids start at {FIRST_ID}"));
            }
            for g in e.refs() {
                match g.pending() {
                    Some(n) if self.elements.contains_key(n) => {
                        return Err(format!("{} {id} points at element {n} by its id, not its GUID", e.category()));
                    }
                    Some(n) => return Err(format!("{} {id} points at element {n}, which the project hasn't", e.category())),
                    None if !self.elements.contains_key(g) => {
                        return Err(format!("{} {id} points at {g}, which no element of the project is", e.category()));
                    }
                    None => {}
                }
            }
        }
        Ok(())
    }

    /// A project read from a file: from an older format, brought up to this one; from a newer, refused, saying so.
    pub fn from_json(text: &str) -> Result<Model, String> {
        Model::read(text).map(|(m, _)| m)
    }

    /// Read from a project file, with what this BIMCraft doesn't know of it left out: a field a newer one added, or a
    /// misspelled one. The fields left out come back as JSON pointers into the file (`/elements/100004/finish`). A file
    /// of a newer format is refused whole, since what changed may be more than a field.
    pub fn read(text: &str) -> Result<(Model, Vec<String>), String> {
        Model::read_within(text, &crate::memory::Budget::none())
    }

    /// [`Model::read`], stopped with an error, before it takes more, when the process has allocated past `budget`
    /// (`memory.rs`): the values, then each element, are checked as they are read.
    pub fn read_within(text: &str, budget: &crate::memory::Budget) -> Result<(Model, Vec<String>), String> {
        if let Some(read) = Model::read_on_every_core(text, budget)? {
            return Ok(read);
        }
        Model::read_whole(text, budget)
    }

    /// [`Model::read_within`] with the elements read on every core: each one strictly, and only one that fails that looked into
    /// for what this version doesn't know, as [`Model::read_whole`] looks into all of them. None where the file is one the
    /// whole read must take (from before pens, of a newer format, not an object, or with an element that fails even so), so its
    /// error, and what it leaves out, are what they always were. The other way is the oracle (`a_file_read_on_every_core_..`).
    pub(crate) fn read_on_every_core(text: &str, budget: &crate::memory::Budget) -> Result<Option<(Model, Vec<String>)>, String> {
        Self::read_parts(text, budget)?.map(|parts| Self::after_read(parts, budget)).transpose()
    }

    /// The budgeted project reader before migration or repairs. A same-build central
    /// checkpoint must restore the model exactly, even when a value looks like a legacy default.
    pub(crate) fn read_parts(text: &str, budget: &crate::memory::Budget) -> Result<Option<(Model, Vec<String>)>, String> {
        use crate::lenient;
        use rayon::prelude::*;
        use serde_json::Value;
        use serde_json::value::RawValue;
        // One pass over the text: the elements' map read into its entries' raw text, the rest of the top kept as raw text too.
        let Ok(TopLevel { rest: top, elements }) = serde_json::from_str::<TopLevel>(text) else { return Ok(None) };
        let format = match top.get("format") {
            None => 0,
            Some(raw) => match serde_json::from_str::<u64>(raw.get()) {
                Ok(f) => f,
                Err(_) => return Ok(None),
            },
        };
        if !(4..=u64::from(FORMAT)).contains(&format) {
            return Ok(None);
        }
        let Some(raw) = elements else { return Ok(None) };
        if let Some(raw_types) = top.get("viewport_types")
            && let Ok(v) = serde_json::from_str::<Value>(raw_types.get())
            && v.as_object().is_some_and(|m| {
                m.values().any(|t| t.as_object().is_some_and(|o| o.contains_key("title_type") || o.contains_key("title_offset")))
            })
        {
            return Ok(None);
        }
        let raw: Vec<(String, &RawValue)> = raw.into_iter().collect();
        /// An element as a file holds it: its id, its GUID if it has one, it, and the fields of it left out.
        type Read = (Id, Option<Guid>, Element, Vec<String>);
        let one = |(key, raw): &(String, &RawValue)| -> Option<Read> {
            let id: Id = key.parse().ok()?;
            let mut v: Value = serde_json::from_str(raw.get()).ok()?;
            let guid = match v.as_object_mut()?.remove("guid") {
                Some(g) => Some(Guid::deserialize(g).ok()?),
                None => None,
            };
            if v.get("category").and_then(Value::as_str) == Some("viewport") {
                let o = v.as_object()?;
                let legacy = LEGACY_VIEWPORT_TITLE_KEYS.iter().any(|k| o.contains_key(*k));
                let typed = o.get("type").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
                if legacy || !typed {
                    return None;
                }
            }
            // A component's face paint this version can't read is left out on its own, by `after_read`.
            crate::paint::unread_face_paint(&mut v);
            if let Ok(e) = Element::deserialize(&v) {
                return Some((id, guid, e, Vec::new()));
            }
            // What this version doesn't know of it, left out, as the whole read does.
            let mut bare = v.clone();
            let category = bare.as_object_mut().and_then(|o| o.remove("category"));
            let mut left = Vec::new();
            for p in lenient::element(category.as_ref().and_then(Value::as_str).unwrap_or(""), &bare) {
                lenient::remove(&mut v, &p);
                left.push(format!("/elements/{key}{p}"));
            }
            Some((id, guid, Element::deserialize(v).ok()?, left))
        };
        let mut items = Vec::with_capacity(raw.len());
        let mut left_out = Vec::new();
        if let Some(p) = budget.progress() {
            p.stage(ui_msg!("Reading elements"), raw.len() as u64);
        }
        // In batches, so the memory a read may take is checked as it goes, here, where the budget is.
        let mut unguided = false;
        for batch in raw.chunks(16_384) {
            budget.check()?;
            if let Some(p) = budget.progress() {
                p.step(batch.len() as u64);
            }
            let read: Option<Vec<Read>> = batch.par_iter().map(one).collect();
            let Some(read) = read else { return Ok(None) };
            for (id, guid, e, left) in read {
                unguided |= guid.is_none();
                items.push((id, guid.unwrap_or_default(), e));
                left_out.extend(left);
            }
        }
        drop(raw);
        // A file whose elements all have their GUIDs (every one since GUIDs) is put together at once; one without is the whole
        // read's, which gives each a GUID of its own.
        if unguided {
            return Ok(None);
        }
        let Some(elements) = crate::ids::Elements::of_read(items) else { return Ok(None) };
        let mut v = serde_json::Map::new();
        for (key, raw) in top {
            budget.check()?;
            v.insert(key, crate::memory::json(raw.get(), budget)?);
        }
        v.insert("elements".into(), Value::Object(serde_json::Map::new()));
        let mut v = Value::Object(v);
        if let Some(p) = budget.progress() {
            p.stage(ui_msg!("Bringing the project up to date"), 0);
        }
        let Ok(mut rest) = Model::read_rest(&mut v, left_out, budget) else { return Ok(None) };
        rest.0.elements = elements;
        Ok(Some(rest))
    }

    /// [`Model::read_within`] the way it always was: the whole file as JSON values, every element looked into.
    pub(crate) fn read_whole(text: &str, budget: &crate::memory::Budget) -> Result<(Model, Vec<String>), String> {
        use crate::lenient;
        use serde_json::Value;
        if let Some(p) = budget.progress() {
            p.stage(ui_msg!("Reading the project"), 0);
        }
        let mut v: Value = crate::memory::json(text, budget)?;
        let format = v.get("format").map_or(Some(0), Value::as_u64).ok_or("`format` must be a whole number")?;
        if format > u64::from(FORMAT) {
            return Err(format!(
                "it was saved by a newer BIMCraft (file format {format}; this one reads up to {FORMAT}): update BIMCraft to open it"
            ));
        }
        if format < 4 {
            pens_from_pixels(&mut v);
        }
        migrate_legacy_viewport_titles(&mut v);
        let mut left_out = Vec::new();
        // An element is an internally tagged enum, which serde reads whole: each is looked into as its category's struct.
        let mut elements = v.get_mut("elements").map_or(Value::Null, Value::take);
        if let Value::Object(es) = &mut elements {
            for (id, e) in es.iter_mut() {
                budget.check()?;
                crate::paint::unread_face_paint(e);
                let mut bare = e.clone();
                let category = bare.as_object_mut().and_then(|o| {
                    o.remove("guid");
                    o.remove("category")
                });
                for p in lenient::element(category.as_ref().and_then(Value::as_str).unwrap_or(""), &bare) {
                    lenient::remove(e, &p);
                    left_out.push(format!("/elements/{id}{p}"));
                }
            }
        }
        // Put back where it was (a file that isn't an object has none, and is refused below for what it is).
        if let Value::Object(o) = &mut v {
            o.insert("elements".into(), elements);
        }
        let read = Model::read_rest(&mut v, left_out, budget)?;
        Model::after_read(read, budget)
    }

    /// A model of what file `v` holds but its elements, kept as they are (the whole read's, or none, the elements being read on
    /// their own), with what is left out added to `left_out`.
    fn read_rest(
        v: &mut serde_json::Value,
        mut left_out: Vec<String>,
        budget: &crate::memory::Budget,
    ) -> Result<(Model, Vec<String>), String> {
        use crate::lenient;
        use serde_json::Value;
        // A detail group's members are elements too, held by their type, and are looked into the same way.
        for key in ["detail_groups", "model_groups"] {
            let Some(Value::Object(groups)) = v.get_mut(key) else { continue };
            for (name, group) in groups.iter_mut() {
                let Some(Value::Array(members)) = group.get_mut("members") else { continue };
                for (i, member) in members.iter_mut().enumerate() {
                    let Some(e) = member.get_mut("element") else { continue };
                    crate::paint::unread_face_paint(e);
                    let mut bare = e.clone();
                    let category = bare.as_object_mut().and_then(|o| o.remove("category"));
                    for p in lenient::element(category.as_ref().and_then(Value::as_str).unwrap_or(""), &bare) {
                        lenient::remove(e, &p);
                        left_out.push(format!("/{key}/{}/members/{i}/element{p}", lenient::escaped(name)));
                    }
                }
            }
        }
        // A family form's paint: an entry this version can't read (a face key or a field of a newer build's) is
        // left out on its own, by `after_read`, so it never keeps the project from opening.
        if let Some(Value::Object(families)) = v.get_mut("families") {
            families.values_mut().for_each(crate::family::unread_paint);
        }
        if v.is_object() {
            let elements = v.get_mut("elements").map_or(Value::Null, Value::take);
            v["elements"] = Value::Object(serde_json::Map::new());
            let found = lenient::unknown::<Model>(v);
            for p in found {
                lenient::remove(v, &p);
                left_out.push(p);
            }
            v["elements"] = elements;
        }
        budget.check()?;
        let m: Model = serde_json::from_value(v.take()).map_err(|e| e.to_string())?;
        budget.check()?;
        Ok((m, left_out))
    }

    /// Each detail group with no members (of a file from before FORMAT 21) given its members, made from its type. A file whose
    /// groups and repeating details would place more than [`crate::groups::MAX_PLACED`] members in one view is refused, as 0.12
    /// refused it, before any is made; `budget` stops one that would make too many in all.
    fn place_old_groups(&mut self, budget: &crate::memory::Budget) -> Result<(), String> {
        let placed: Vec<Id> =
            self.elements.iter().filter(|(_, e)| matches!(e, Element::DetailGroup(g) if g.members.is_empty())).map(|(id, _)| *id).collect();
        if placed.is_empty() {
            return Ok(());
        }
        // Counted first, as 0.12 drew them: a few bytes of a group would otherwise make its type's members whatever the view holds.
        let mut tally = BTreeMap::new();
        let size = |name: &str| self.detail_groups.get(name).map_or(0, |t| t.members.len());
        for (id, e) in self.elements.iter() {
            let (view, n) = match e {
                Element::DetailGroup(g) if g.members.is_empty() => (g.view, size(&g.type_name)),
                Element::DetailGroup(g) => (g.view, g.members.len()),
                Element::RepeatingDetail(r) => (r.view, size(&r.type_name).saturating_mul(r.count())),
                _ => continue,
            };
            placing(&format!("{} {id}", e.category()), &mut tally, view, n)?;
        }
        // Its type's members have their GUIDs, which its places in it are kept by: `names_from_file` gave them.
        for id in placed {
            budget.check()?;
            // One whose type is gone is said by the check.
            let _ = crate::groups::regenerate(self, id);
        }
        Ok(())
    }

    /// A model just read brought up to this version, with what can't stand in it left out.
    fn after_read((mut m, mut left_out): (Model, Vec<String>), budget: &crate::memory::Budget) -> Result<(Model, Vec<String>), String> {
        // An unknown rule or member edit can change the produced geometry. The normal
        // tolerant read would silently drop it on Save As. Both file readers pass here.
        if let Some(path) = left_out.iter().find(|p| {
            p.starts_with("/types/framing/")
                || ((p.starts_with("/elements/") || p.starts_with("/model_groups/") || p.starts_with("/detail_groups/"))
                    && p.contains("/framing_edits/"))
        }) {
            return Err(format!(
                "Unsupported framing data at {path}. Open this project with its matching model provider to preserve the member layout."
            ));
        }
        let was = m.format;
        m.migrate();
        m.names_from_file();
        // A detail group of a file of 20 had no members of its own, its type's being drawn in its place (FORMAT 21, with model
        // groups): its members are made, elements of its view where it drew them, once its type is named.
        if was <= 20 {
            m.place_old_groups(budget)?;
        }
        // A sheet that names no type (21 and older, and early builds of 22) is given the sheet type of the title block on it.
        if was <= 22 {
            crate::sheet::types_of_22(&mut m);
            m.sync_library();
        }
        // A family's dimension measuring to something it hasn't is left out, as what this version can't read is: a file is
        // read kindly, and a command that would leave one is refused.
        let materials: std::collections::BTreeSet<String> = m.materials.keys().cloned().collect();
        for (name, f) in m.families.iter_mut() {
            // Paint naming a face its form no longer has, or a material the library hasn't: left out, as a command
            // would have dropped it.
            if f.painted() {
                let gone = f.drop_paint(&|n| materials.contains(n));
                left_out.extend(gone.into_iter().map(|p| format!("/families/{}{p}", crate::lenient::escaped(name))));
            }
            let gone = f.dangling_dimensions();
            for i in gone.iter().rev() {
                f.dimensions.remove(*i);
                left_out.push(format!("/families/{}/dimensions/{i}", crate::lenient::escaped(name)));
            }
            // A pivot pinned to, or measured from, what the family hasn't: left out too (F7d).
            for g in f.dangling_pivots() {
                if let Some(i) = f.lines.iter().position(|l| l.guid == g) {
                    f.lines[i].pivot = None;
                    left_out.push(format!("/families/{}/lines/{i}/pivot", crate::lenient::escaped(name)));
                }
                if let Some(i) = f.planes.iter().position(|p| p.guid == g) {
                    f.planes[i].pivot = None;
                    left_out.push(format!("/families/{}/planes/{i}/pivot", crate::lenient::escaped(name)));
                }
            }
        }
        // A pin of an element this build left out (a newer one's kind) is dropped, and the rest of the file opens.
        // The instances inside a family's nested definitions, each by a GUID of its own (a file written by hand, or by a build
        // before they were given): what the elements of shared ones three levels down are named by (T6b).
        for f in m.families.values_mut() {
            f.give_inner_guids();
        }
        // A component's face paint naming a face its family hasn't, a material the file doesn't hold, or that this version
        // couldn't read: left out, each by its place in the list as the file had it.
        left_out.extend(m.drop_dead_face_paint_read());
        m.pinned.retain(|g| m.elements.id(*g).is_some());
        // A family's instances placed against an origin that isn't its own (a file of a build that placed every family by its
        // datums, whose family had a plane marked as defining the origin) stay where they were drawn (O1).
        m.settle_origins(None);
        // Each component's shared nested instances as elements of their own, which no file holds (T6b).
        m.sync_nested();
        Ok((m, left_out))
    }

    /// The building code as #386's files held it (its name, its stair rules changed, its own codes), taken into
    /// [`Model::codes`]: the architectural code, the stairs' changes, and the own codes, each architectural.
    fn codes_from_386(&mut self) {
        if self.building_code.is_none() && self.stair_rules.is_none() && self.building_codes.is_empty() {
            return;
        }
        let (code, rules, own) = (self.building_code.take(), self.stair_rules.take(), std::mem::take(&mut self.building_codes));
        let codes = &mut *self.codes;
        if let Some(code) = code {
            codes.architectural.code = Some(if code == "nbr" { "nbr-9050".into() } else { code });
        }
        for c in own {
            if !codes.own.iter().any(|o| o.code == c.code && o.discipline == c.discipline) {
                codes.own.push(c);
            }
        }
        if let Some(rules) = rules {
            // What #386 kept was every rule; the project's changes are those its code says otherwise.
            let base = crate::codes::layered(codes, crate::codes::Discipline::Architectural, "stairs").value;
            let changed: serde_json::Map<String, serde_json::Value> = rules
                .into_iter()
                .filter(|(k, v)| base.get(k).is_none_or(|b| b != v && b.as_f64().zip(v.as_f64()).is_none_or(|(x, y)| x != y)))
                .collect();
            if !changed.is_empty() {
                codes.architectural.changes.insert("stairs".into(), changed);
            }
        }
    }

    /// Cold Water's pipes, roughness and fittings, which a project could change before Routing (22 also), are its pipe segment's
    /// now (Pipe Segments): taken out of the project's changes and its own codes, so Cold Water reads as it does now.
    fn cold_water_from_29(&mut self) {
        const MOVED: [&str; 4] = ["pipes", "roughness", "fittings", "equivalent_lengths"];
        let codes = &mut *self.codes;
        if let Some(changes) = codes.plumbing.changes.get_mut("cold_water") {
            changes.retain(|k, _| !MOVED.contains(&k.as_str()));
        }
        codes.plumbing.changes.retain(|k, v| k != "cold_water" || !v.is_empty());
        for c in codes.own.iter_mut().filter(|c| c.discipline == crate::codes::Discipline::Plumbing) {
            if let Some(serde_json::Value::Object(o)) = c.sections.get_mut("cold_water") {
                o.retain(|k, _| !MOVED.contains(&k.as_str()));
            }
        }
    }

    /// Brought up to [`FORMAT`]. From before pens, see [`pens_from_pixels`]. From before GUIDs: each element was given one as it was read, what points at an element
    /// (its id, then) points at its GUID, and the ids move up to six digits, by as much as takes the first to [`FIRST_ID`]
    /// (`1` is `100000`, `7` is `100006`).
    pub fn migrate(&mut self) {
        // 21 to 22 (Ukrainian as a project's language) has no step: a file of 21 holds none.
        // 22 to 23 (multiline text, image and currency family parameters) has no step: a file of 22 holds none.
        self.codes_from_386();
        self.cold_water_from_29();
        // A material's patterns behind its foreground and its parameters need no step: a file without them has none. A file
        // may hold a value of a parameter it doesn't have, which is left out.
        crate::materials::tidy(self);
        // A project older than format 21 had no material weights. From 21 onward a
        // missing weight may have been cleared, so leave it unknown.
        if self.format < 21 {
            for (name, material) in self.materials.iter_mut() {
                if material.density == 0.0 && material.mass_per_m2 == 0.0 {
                    let mass = crate::takeoff::density_of(name);
                    (material.density, material.mass_per_m2) = (mass.density, mass.per_area);
                }
            }
        }
        // A file from before #502 keeps a utility's or a country's changed method among the project's changes: into its layer.
        if crate::codes::WHOLE.iter().any(|(d, k)| self.codes.choice(*d).changes.contains_key(*k)) {
            self.codes.methods_into_layers();
        }
        if self.format < 1 {
            self.resolve();
            if self.elements.keys().next().is_some_and(|&first| first < FIRST_ID) {
                let shift = FIRST_ID - 1;
                let low: Vec<Id> = self.elements.keys().copied().filter(|&id| id < FIRST_ID).collect();
                match self.elements.renumbered(|id| if id < FIRST_ID { id + shift } else { id }) {
                    Some(es) => {
                        self.elements = es;
                        self.next_id = self.next_id.saturating_add(shift);
                    }
                    // Some of the ids it would take are taken: those get new ones.
                    None => {
                        for old in low {
                            if let (Some(e), Some(g)) = (self.elements.get(old).cloned(), self.elements.guid(old)) {
                                self.elements.remove(old);
                                let id = self.fresh_id();
                                let _ = self.elements.insert_as(id, g, e);
                            }
                        }
                    }
                }
            }
        }
        self.next_id = self.next_id.max(FIRST_ID);
        // 20 to 21 (tables, legends and note blocks on sheets and views, a category 20 doesn't know and would refuse) has no
        // step: a file of 21 holds none.
        // 21 to 22 (a text type's letter spacing) has no step: a file of 21 holds none, and without it a text type draws as
        // it always did.
        // 20 to 21: a file from before stair types has none: it gets the ones a project starts with. Its stairs stay solid. The
        // rest of 21 (stairs along a path, spirals, sketches, multistorey, offsets, landing edges and turns, dimensions to a
        // stair's edge, its subcategories and plan display, the building code and its electrical methods) needs nothing of a
        // file of 20, which holds none.
        if self.types.stair.is_empty() {
            self.types.stair = stair_types();
        }
        // A file from before ramp types has none: it gets the ones a project starts with. Its ramps have none, and stay solid.
        if self.types.ramp.is_empty() {
            self.types.ramp = ramp_types();
        }
        // A file from before line styles leaves the patterns and styles out, so it has the English ones, whatever its
        // language: named in its language (a file that holds them has them by GUID, never equal to these).
        if self.language != Language::English
            && self.line_styles == lines::default_styles()
            && self.line_patterns == lines::default_patterns()
        {
            (self.line_styles, self.line_patterns) = (lines::styles(self.language), lines::patterns(self.language));
        }
        // A file from before grid types leaves them out, so it holds the English starter set, whatever its language.
        if self.language != Language::English && self.grid_types == crate::grids::default_types() {
            self.grid_types = crate::grids::types(self.language);
        }
        // 22 to 23: a file from before areas leaves its area sets and types out, so it holds the English starters, whatever its
        // language.
        if self.format < 23 && self.language != Language::English {
            (self.area_sets, self.area_types) = (crate::areas::sets(self.language), crate::areas::types(self.language));
        }
        // 4 to 5 (scans, and the point clouds that place them) has no step: a file of 4 holds none of it, or holds it as 5 does.
        // 5 to 6 (detailing: lines, regions, groups, repeating details, line and fill styles) has none either: a file of 5 holds
        // none of it, so reading it as 6 changes nothing.
        // 6 to 7 (CAD drawings, and the imports that place them) has none either.
        // A material's `transparency` (added within 8) has no step: a file without it reads as opaque, as it was.
        // 7 to 8: a note's size is its text type's. A note of a size gets a type of it.
        self.typed_notes();
        // A file from before viewport types held their title settings on each viewport: types are made from them on read.
        self.typed_viewports();
        // 8 to 9: freely ordered graphic line segments; existing dash/space/dot patterns need no conversion.
        // 9 to 10: a dimension may measure to a line's end (`point`) and run horizontal or vertical (`linear`), and has a
        // dimension type; one of 10 read by 9 would measure its points as lines. A dimension of 9 gets its kind's type.
        self.typed_dimensions();
        // 20 to 21: a grid has a type, and a project has grid types. A grid of 20 gets the default type, and a project
        // without grid types gets the starter set.
        self.typed_grids();
        // 10 to 11 (Swedish, Czech and French as a project's language) has no step: a file of 10 holds none of them.
        // 11 to 12 (German and Dutch as a project's language, a wall that bounds no rooms, a family's connectors) has no step either: a
        // file of 11 holds none. The electrical settings (voltages, distribution systems, wire types) have none within 11 or 12: a file
        // without them reads with the starter set, and one that has them is read by an older version with them left out.
        // 12 to 13 (a floor's or flat roof's shape, a variable layer, a spot slope) has none either: a file of 12 holds none.
        // 13 to 14 (the categories of family components, and the starter view templates) has no step: a file of 13 names
        // `component` for them all, which still does, and has the templates it was given: none, unless the user made them.
        // 14 to 15 (a roof's slope for each edge, a wall's top offset) has no step: the new fields default, to every edge at the
        // roof's `slope` and to a top at its level, which is what a file of 14 holds.
        // 15 to 16 (dimensions in 3D views, a category 15 doesn't know and would refuse; the locks Align leaves, which 15 would
        // read as dimensions of nothing) has no step: a file of 15 holds none.
        // 16 to 17 (multi-category schedules, Italian as a project's language) has none either: a file of 16 holds neither.
        // 17 to 18, for a type's steel section (`profile`), has none either: a file of 17 holds none, its types keeping the
        // plain rectangle or circle they had.
        // 17 to 18 (pipe, data and earthing connectors, a connector's place; title blocks of the project's own, with a
        // drawing area and a border of their own, their fields' values, and sheets with none; viewports that keep a scale
        // of their own; walls and runs that refuse to join; a dimension to the line across a column; sectional and roller
        // doors; property lines; pinned elements; an elevation's reference and mark; Polish or Vietnamese as a project's language; a
        // distribution board's `panel`; circuits, panel schedules and `demand_factors`) has none either: a file of 17's
        // connectors are a power or a switch one, each with its system, which 18 reads as they were; a file of 17 holds no
        // title blocks, its sheets keeping the built-in one, no `follow_scale`, so its viewports follow their views' scales
        // from then on, as one placed without a scale does, no `join`, which reads as joining, as it always did, none of
        // its dimensions measures `across`, none of its operations is a gate's, it holds no property line and names no
        // `propertyline` in its graphics or styles, nothing in it is pinned, its elevations have no reference and their
        // marks on their lines, its language isn't Polish or Vietnamese, none of its components has a `panel`, and it has no circuits,
        // panel schedules or `demand_factors`.
        // The Family Editor's part of 18, and what places its families, takes
        // one step, in this order (it leaves the rest of 18 alone: title blocks, `join` and `across` aren't a family's, and a
        // connector's `at` is in the family's axes, which the datums are whatever plane `defines_origin`, and it has no `host`
        // that 1 below would move).
        // 1. A form's `plane` becomes its `host`, a datum: `xy` Ref. Level and `yz` Center (Left/Right) as they were; `xz`
        //    Center (Front/Back), its `from` and `to` negated and swapped (a formula wrapped as `-(…)`), since it swept along
        //    +y and the datum's normal is -y, a revolve's angles as they were. Its `profile`, `circle` and `axis` become lines
        //    of its `sketch`, given their ids and GUIDs by the library's sync as any new part is, building the triangles they
        //    did. Reading the file does both, as it reads a command's shorthands (`Form`'s `FormIn`), whatever its format,
        //    and a family read without its datums is given them (`Family::planes`).
        // 2. Every family's datums are put first and its origin settled, whatever the file held (`Family::settle_planes`).
        // 3. A door's or a window's void cuts its wall wherever it reaches into it, whatever its place in the family's list,
        //    unless its `cuts` says `forms`. Before, only one that cut none of the solid forms listed before it cut the
        //    wall, in its own shape in place of the opening's rectangle (a rule only unreleased builds of the Family Editor
        //    had: 17 cut the wall with the opening's rectangle alone, and a file of 17 reads by it). Each void that rule didn't
        //    cut the wall with, though it reaches into it, says `forms`
        //    (`Family::pin_cuts`), so it cuts what it did. It runs after 2, as it did, the family flexed on its settled planes.
        //    A limit: one `cuts` is a void's for every type, and the old rule decided type by type. A void that overlapped a
        //    solid in any type, or by the default of an instance parameter that moves it, says `forms` for all of them, so a
        //    type whose void was clear of the solids and cut the wall with the old rule cuts it no more. That is the
        //    conservative side: the wall keeps the opening's rectangle, as 17 drew it, and one value per
        //    void can't hold both outcomes.
        // 18 to 19 (a schedule of sheets, the sheet list) has no step either: a file of 18 holds none.
        // The rest needs nothing of a file of 17, which holds none of it: an adaptive family and a component's
        // adaptive frames, a family parameter's group, shared GUID and reporting (each defaults to what a file of 17 means:
        // grouped by its kind, the family's own, set), Doors > Opening and Windows > Opening, the project's reference planes
        // and components hosted on them or on faces (a hosted component's `at` and `offset` are worked out from its host
        // whatever the file says), a family's dimensions of every kind, nested families, Blends and Sweeps (every form of 17
        // or 18 is an extrusion or a revolve, built as it was), pivots, and Visibility Settings (a part without them draws as it
        // did, `family::visibility`). An adaptive point's `"datum": "level" | "front_back" | "left_right"`, the name the
        // Family Editor's first adaptive points gave their work plane, is still read as the datum plane of the same frame
        // (`Host::World`'s `plane_or_datum`); a file of 17 holds no adaptive family, so it takes no part in this step.
        if self.format < 18 {
            self.families.values_mut().for_each(crate::family::Family::settle_planes);
            self.families.values_mut().for_each(crate::family::Family::pin_cuts);
        }
        // 20 to 21: a file of 20 or before has no toposolid type, the one a new toposolid is made of, which `default_type` names.
        if self.format < 21 {
            self.types.toposolid.entry("Generic - 300mm".into()).or_insert(FloorType {
                hardscape: false,
                thickness: 300.0,
                layers: Vec::new(),
                framing: None,
                contours: Vec::new(),
                contour_datum: Default::default(),
            });
        }
        // 20 to 21 (a viewport's `angle`) has no step: a file of 20 holds no turned viewport, so each is at 0°.
        self.settle_hosts(None);
        // 19 to 20: rooms have types. A file of 19 has none, so its rooms are of the starter one, with no floor or ceiling.
        if self.types.room.is_empty() {
            self.types.room.insert(ROOM_TYPE.into(), RoomType::default());
        }
        // And a room's colour on plans is its type's: each room that had one of its own goes on a type of that colour.
        let coloured: Vec<(Id, String, [u8; 3])> = self
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Room(r) => Some((*id, r.type_name.clone(), r.colour?)),
                _ => None,
            })
            .collect();
        for (id, like, colour) in coloured {
            let name = self.coloured_room_type(&like, colour);
            if let Some(Element::Room(r)) = self.elements.get_mut(id) {
                (r.type_name, r.colour) = (name, None);
            }
        }
        // A column's `top_offset`, `attach_top` and `attach_base` (FORMAT 20 too) need nothing of a file of 19, which holds none: its
        // columns keep the top they had, at their top level or their height.
        // The project parameters' kinds and settings and `.bimparams` dictionaries (FORMAT 20, with the rooms) need nothing of
        // a file of 19, which holds none of them. The project's information does: a title value under one of its keys
        // (CLIENT, PROJECT_NUMBER, …) moves onto it, and a title block's field of such a key, which every title block has
        // now, goes, its project default kept on the information where that says nothing.
        if self.format < 20 {
            let keys: Vec<String> = self.title_values.keys().filter(|k| crate::project_info::field_of_key(k).is_some()).cloned().collect();
            for key in keys {
                if let (Some(v), Some(field)) = (self.title_values.remove(&key), crate::project_info::field_of_key(&key))
                    && !v.trim().is_empty()
                {
                    self.set_info(field, v);
                }
            }
            let mut defaults = Vec::new();
            let fields = self.title_blocks.values().filter_map(|tb| tb.get("fields")?.as_array()).flatten();
            for f in fields {
                let text = |k: &str| f.get(k).and_then(serde_json::Value::as_str).unwrap_or("");
                if let Some(field) = crate::project_info::field_of_key(text("key"))
                    && text("scope") == "project"
                    && !text("default").trim().is_empty()
                {
                    defaults.push((field, text("default").to_string()));
                }
            }
            for (field, v) in defaults {
                if self.project_info().and_then(|(_, i)| i.get(field)).unwrap_or("").is_empty() {
                    self.set_info(field, v);
                }
            }
        }
        // A label an older build wrote put a space between two parts on a line, which its parts' suffixes now say
        // (`Label::settle`). Its `value` tells, as a `.bimf`'s does, which carries no format, so this needs none.
        let older = |l: &crate::family::Label| !l.parts.is_empty() && l.value != crate::family::Label::parts_value(&l.parts);
        if self.families.values().any(|f| f.symbols.iter().filter_map(|y| y.text.as_ref()).any(older)) {
            self.families.values_mut().for_each(crate::family::Family::settle_labels);
        }
        // 21 to 22: a family's region is a sketch of lines; reading an older file turns its `rings` into them (`family::Fill`),
        // whatever its format, so this needs no step. A dimension to a ring's edge was only made by builds from before any
        // release, and is left out as a reference this version doesn't know.
        // 21 to 22: a sheet's title block is its sheet type's, and its paper the title block's. The old title blocks of 21 and
        // older are left out, a change that breaks them: their sheets have none (`title_blocks` and `title_values` go). A
        // sheet's paper and title block of 22 are made its type in `after_read`, once names are names (`sheet_types_of_22`).
        if self.format < 22 {
            self.title_blocks.clear();
            self.title_values.clear();
        }
        // 20 to 21: a detail group's members are elements of its own. Its type names what its members are made of by name,
        // so they are made once the names are names again, after this (`Model::place_old_groups`, in `after_read`). Model
        // groups need nothing: a file of 20 has none.
        // 20 to 21: curtain walls, which 20 would read as solid walls. A file of 20 gets the starter panels, mullions and
        // corner mullions.
        if self.format < 21 {
            crate::curtain::starter_types(self);
            crate::curtain::corner_types(self);
        }
        // 20 to 21: classification tables and their bindings. A file of 20 holds none, so nothing to do.
        // 20 to 21: a PDF publishing entry's Creator and Producer. A file of 20 sets neither, so nothing to do.
        // 20 to 21: a component's `tilt`. A file of 20 needs nothing: its components all stand upright or on their plane.
        // 20 to 21: a view's underlay. It is a field that defaults to none, so a file of 20 needs nothing.
        // 20 to 21: a family's `placed_origin`, the origin its instances stand against. A file of 20 holds none, which is the datums,
        // so `settle_origins` on read makes it the family's origin and moves nothing: its instances stay where they were drawn.
        // 20 to 21: dimensions in sections and elevations. A file of 20 holds none, so nothing to do.
        // Project cuts and joins default to empty in files of 20.
        // 20 to 21: dimensions measuring to a component's reference planes (`Face::Plane`, and a component's `centre` and
        // `across`), and to a linked model's elements (`Reference::link`). A file of 20 holds none, so nothing to do.
        // 20 to 21: the building codes. `codes_from_386` above takes a file's `building_code`, `stair_rules` and `building_codes` into
        // `codes`; a file of 20 holds none of them, so nothing to do.
        // 20 to 21 (framed walls and framing types) has no step: a file of 20 holds none.
        // 20 to 21 (framing members and their systems) has no step: a file of 20 holds none.
        // 20 to 21 (a framing system's `holes`) has no step: a file of 20 holds none, which is empty.
        // 20 to 21 (a shaft's `openings`) has no step: a file of 20 holds none, which is empty.
        // `near` (a section's or an elevation's near clip), also 22's, has no step: without it a view starts at its line, as it did.
        // 20 to 21 (north arrows) has no step: a file of 20 holds none.
        // 21 to 22 (an oblique parallel projection, `View3D::oblique`) has no step: a file of 21 holds none.
        // 21 to 22: the project may measure each wall as it says (`By Wall`). A file of 21 measures every wall one way, so
        // its walls follow that way until one is given its own, and a frozen room keeps the boundary it had as the
        // boundary of each wall's way too.
        if self.format < 22 {
            let old = self.room_area;
            self.room_area_default = old.uniform().unwrap_or(WallArea::Centre);
            for e in self.elements.values_mut() {
                if let Element::Room(r) = e
                    && let Some(k) = &mut r.kept
                    && k.each_wall.is_none()
                {
                    k.each_wall = match old.uniform() {
                        Some(WallArea::Centre) => k.centre.clone(),
                        Some(WallArea::Finish) => k.finish.clone(),
                        None => k.finish.clone().or_else(|| k.centre.clone()),
                    };
                }
            }
        }
        // 21 to 22 (a door or window in a curtain panel, and a curtain wall type's typical panel) has no step: a file of 21
        // holds none, and `cell` and `default_panel` default to none.
        // 21 to 22 (Russian as a project language): no conversion. Existing names and the project's language stay as saved.
        // 21 to 22 (dimension midpoint references) has no step: existing references keep their names.
        self.format = FORMAT;
    }

    /// The room type that is as type `like` and fills its rooms in `colour` on plans: one the project has, or one made,
    /// named after `like` and the colour (`Standard #D6E5D2`).
    pub fn coloured_room_type(&mut self, like: &str, colour: [u8; 3]) -> String {
        let want = RoomType { colour: Some(colour), ..self.types.room.get(like).cloned().unwrap_or_default() };
        if let Some((name, _)) = self.types.room.iter().find(|(_, t)| **t == want) {
            return name.clone();
        }
        let [r, g, b] = colour;
        let base = format!("{like} #{r:02X}{g:02X}{b:02X}");
        let free = |n: &String| !self.types.room.contains_key(n);
        let name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}"))).find(free).unwrap_or(base);
        self.types.room.insert(name.clone(), want);
        name
    }

    /// The colour a room is filled with on plans, its type's; none, no fill.
    pub fn room_colour(&self, r: &Room) -> Option<[u8; 3]> {
        self.types.room.get(&r.type_name).and_then(|t| t.colour)
    }

    /// Each dimension from before dimension types given the one its kind starts in.
    fn typed_dimensions(&mut self) {
        let types = &self.dimension_types;
        let type_one = |d: &mut Dimension| {
            if d.type_name.is_empty() {
                d.type_name = crate::dims::default_type(types, d.kind).cloned().unwrap_or_default();
            }
        };
        for e in self.elements.values_mut() {
            if let Element::Dimension(d) = e {
                type_one(d);
            }
        }
        for g in self.detail_groups.values_mut() {
            for member in &mut g.members {
                if let Element::Dimension(d) = &mut member.element {
                    type_one(d);
                }
            }
        }
    }

    /// Each grid from before grid types given the type the project starts one in, and a project without grid types the
    /// starter set.
    fn typed_grids(&mut self) {
        if self.grid_types.is_empty() {
            self.grid_types = crate::grids::types(self.language);
        }
        // A file from before grid types holds none of the grid line patterns either: those its starter types draw in are
        // added. Its `grid_types` are filled from the starter set on reading, so it is the format that tells it apart. One
        // of the same name stays as it is.
        if self.format < 21 {
            for (name, pattern) in crate::lines::grid_patterns(self.language) {
                self.line_patterns.entry(name).or_insert(pattern);
            }
        }
        let wanted = crate::grids::default_type(&self.grid_types, self.language).cloned().unwrap_or_default();
        for e in self.elements.values_mut() {
            if let Element::Grid(g) = e
                && g.type_name.is_empty()
            {
                g.type_name = wanted.clone();
            }
        }
    }

    /// Each note from before text types (a `size`, or no type) given a text type of its size.
    fn typed_notes(&mut self) {
        let mut types = std::mem::take(&mut self.text_types);
        let mut type_one = |n: &mut Note| {
            if n.size.is_some() || n.type_name.is_empty() {
                n.type_name = crate::text::type_for_size(&mut types, n.size.take().unwrap_or(NOTE_SIZE));
            }
        };
        for e in self.elements.values_mut() {
            if let Element::Text(n) = e {
                type_one(n);
            }
        }
        for g in self.detail_groups.values_mut() {
            for member in &mut g.members {
                if let Element::Text(n) = &mut member.element {
                    type_one(n);
                }
            }
        }
        self.text_types = types;
    }

    /// Each viewport with no type named takes the project's default viewport type, or a first one.
    fn typed_viewports(&mut self) {
        if self.viewport_types.is_empty() {
            self.viewport_types = crate::viewport::default_types();
        }
        let Some(default_name) = crate::viewport::default_type(&self.viewport_types).map(String::from) else { return };
        for e in self.elements.values_mut() {
            let Element::Viewport(v) = e else { continue };
            if v.type_name.is_empty() {
                v.type_name = default_name.clone();
            }
        }
    }

    /// What points at an element by its id (as a command gives a reference, or a file from before GUIDs held it) points at
    /// its GUID. An id no element has is left as it is, for [`Model::check`] to name.
    pub fn resolve(&mut self) {
        self.resolve_in(None);
    }

    /// [`Model::resolve`] of a model made from `before`, which passed [`Model::check`], so held no id for a GUID: only what
    /// changed since (what a command changed, what an undo brought back) can hold one.
    pub(crate) fn resolve_changed(&mut self, before: &Model) {
        let among = match self.elements.touched() {
            Some(touched) => Some(touched),
            None => match self.changed_since(before) {
                Changed::Ids(ids) => Some(ids),
                Changed::All => None,
            },
        };
        self.resolve_in(among);
    }

    fn resolve_in(&mut self, among: Option<BTreeSet<Id>>) {
        let edits = |id: Id, e: &Element| {
            let values = e
                .family()
                .and_then(|(name, _)| self.families.get(name))
                .zip(e.params())
                .map_or_else(Vec::new, |(family, params)| family.normalize_overrides(params));
            (!values.is_empty() || e.refs().iter().any(|g| g.pending().is_some())).then_some((id, values))
        };
        let changes: Vec<_> = match among {
            Some(touched) => touched.into_iter().filter_map(|id| edits(id, self.elements.get(id)?)).collect(),
            None => self.elements.iter().filter_map(|(id, e)| edits(*id, e)).collect(),
        };
        for (id, values) in changes {
            let Some(mut e) = self.elements.get(id).cloned() else { continue };
            if !values.is_empty()
                && let Some(params) = e.params_mut()
            {
                params.extend(values);
            }
            e.refs_mut(&mut |g| {
                if let Some(guid) = g.pending().and_then(|i| self.elements.guid(i)) {
                    *g = guid;
                }
            });
            self.elements.insert(id, e);
        }
    }

    /// The next id, taken: past every element's, since a hand-edited file can carry a stale `next_id`.
    pub fn fresh_id(&mut self) -> Id {
        let mut id = self.next_id.max(FIRST_ID).max(self.elements.keys().next_back().map_or(FIRST_ID, |k| k + 1));
        // The library counts down from the top: past an id of its, on.
        while self.library.taken(id) {
            id += 1;
        }
        self.next_id = id + 1;
        id
    }

    /// Where element `id`'s model pattern starts (its `pattern_origin`) once its pattern line `line` lies on `reference`:
    /// the origin moved across by the gap between the two, which must run the same way (plan mm, a line by its two ends).
    /// What Align on a pattern asks of the model; set the answer with `modify`. A filled region, a floor or a toposolid has
    /// a pattern to align; the error says what else is wrong.
    pub fn align_pattern(&self, id: Id, reference: (P2, P2), line: (P2, P2)) -> Result<P2, String> {
        let origin = match self.elements.get(id) {
            Some(Element::FilledRegion(r)) => r.pattern_origin,
            Some(Element::Floor(f)) => f.pattern_origin,
            Some(Element::Toposolid(t)) => t.pattern_origin,
            Some(e) => {
                return Err(format!("{} {id} has no model pattern to align; a filled region, a floor or a toposolid has", e.category()));
            }
            None => return Err(format!("no element {id}")),
        };
        if [reference, line].iter().any(|(a, b)| !(a.is_finite() && b.is_finite()) || a.dist(*b) < TOL) {
            return Err("align: a line of no length, or no number, can't be aligned to".into());
        }
        if !crate::geom::parallel(reference.0, reference.1, line.0, line.1) {
            return Err("align: the lines aren't parallel".into());
        }
        let across = (reference.1 - reference.0).unit().perp();
        Ok(crate::commands::micron(origin + across * (reference.0 - line.0).dot(across)))
    }

    /// Element `k` as messages name it: its id, or, when the project hasn't it, what `k` is.
    pub fn shown(&self, k: impl Key) -> String {
        self.elements.id(k).map_or_else(|| k.to_string(), |id| id.to_string())
    }

    /// Whether `a` and `b`, ids or GUIDs, are the same element of the project.
    pub fn same(&self, a: impl Key, b: impl Key) -> bool {
        self.elements.id(a).is_some_and(|a| self.elements.id(b) == Some(a))
    }

    /// The elements that point at element `k`, by id, as [`Element::refs`] gives what each points at: the doors and windows
    /// in a wall, the walls attached to a roof or a floor, the dimensions and tags on it.
    pub fn referring(&self, k: impl Key) -> Vec<Id> {
        let Some(g) = self.elements.guid(k) else { return Vec::new() };
        // What points at it, as the lookup keeps it, in the order of their ids.
        let found: Vec<Id> = self.lookup().referrers(&g).collect();
        #[cfg(test)]
        assert_eq!(
            found,
            self.elements.iter().filter(|(_, e)| e.refs().contains(&g)).map(|(id, _)| *id).collect::<Vec<_>>(),
            "what points at an element, from the lookup, isn't every element that does"
        );
        found
    }

    /// The GUID of the element `k` finds; the nil GUID, which is no element's, when there's none.
    pub fn guid(&self, k: impl Key) -> Guid {
        self.elements.guid(k).unwrap_or_default()
    }

    /// Whether element `k` is pinned where it is (`pin`), so a command that places, draws or deletes it refuses it.
    pub fn is_pinned(&self, k: impl Key) -> bool {
        self.pinned.contains(&self.guid(k))
    }

    pub fn level(&self, id: impl Key) -> Option<&Level> {
        match self.elements.get(id) {
            Some(Element::Level(l)) => Some(l),
            _ => None,
        }
    }

    pub fn wall(&self, id: impl Key) -> Option<&Wall> {
        match self.elements.get(id) {
            Some(Element::Wall(w)) => Some(w),
            _ => None,
        }
    }

    /// The framing type wall `w` is framed with: its type's ([`WallType::framing`]); none, it isn't framed.
    pub fn wall_framing(&self, w: &Wall) -> Option<&String> {
        self.types.wall.get(&w.type_name)?.framing.as_ref()
    }

    /// The framing type a floor is framed with: its own, else its type's. A sloped or shaped floor can't be framed, so its
    /// type's framing doesn't reach it.
    pub fn floor_framing<'a>(&'a self, f: &'a Floor) -> Option<&'a String> {
        if let Some(name) = &f.framing {
            return Some(name);
        }
        if f.slope != 0.0 || !f.shape.is_empty() {
            return None;
        }
        self.types.floor.get(&f.type_name)?.framing.as_ref()
    }

    /// The framing type a roof is framed with: its own, else its type's. A roof by extrusion can't be framed, so its type's
    /// framing doesn't reach it.
    pub fn roof_framing<'a>(&'a self, r: &'a Roof) -> Option<&'a String> {
        if let Some(name) = &r.framing {
            return Some(name);
        }
        if r.extrusion.is_some() {
            return None;
        }
        self.types.roof.get(&r.type_name)?.framing.as_ref()
    }

    /// The run `k` finds: a beam, a strip footing, a pipe... whatever its category.
    pub fn run_of(&self, k: impl Key) -> Option<&Run> {
        self.elements.get(k)?.run()
    }

    /// The element that `id` is hosted in or on: a door's or a window's wall, a component's face's element or its reference
    /// plane, a reinforcing bar's beam, column, footing or floor, a railing's stair or ramp. None for one that stands on its
    /// level or on nothing.
    pub fn host_of(&self, id: impl Key) -> Option<Id> {
        let host = match self.elements.get(id)? {
            Element::Door(o) | Element::Window(o) => o.host,
            Element::Component(c) => c.host.map(|h| h.host.guid())?,
            Element::Rebar(rb) => rb.host?,
            Element::Railing(r) => r.host?,
            Element::FramingMember(mb) => mb.host?,
            Element::FramingSystem(sys) => sys.host?,
            _ => return None,
        };
        self.elements.id(host)
    }

    /// The rectangle level `id` stretches over in plan, south-west corner then north-east: its
    /// extent, else [`Model::model_extent`].
    pub fn level_extent(&self, id: impl Key) -> Option<[P2; 2]> {
        Some(self.level(id)?.extent.unwrap_or_else(|| self.model_extent()))
    }

    /// The box round every solid and placed scan, its min and max corners; none in an empty project.
    pub fn model_box(&self) -> Option<([f64; 3], [f64; 3])> {
        // Kept with the model until what it is made of changes: it makes every solid.
        self.derived.model_box(self, || {
            let clouds = self.elements.iter().filter_map(|(id, _)| self.cloud_box(*id)).flat_map(|(lo, hi)| [lo, hi]);
            let pts = crate::view3d::solids(self).iter().flat_map(|s| s.corners()).chain(clouds).collect::<Vec<_>>();
            let first = *pts.first()?;
            Some(
                pts.iter().fold((first, first), |(lo, hi), p| {
                    (std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i])))
                }),
            )
        })
    }

    /// What a level stretches over without an extent of its own: every solid, grid and CAD drawing in plan,
    /// [`LEVEL_PAST`] past them. Scans count only when those are absent (10 m each way of the origin in an empty project).
    pub fn model_extent(&self) -> [P2; 2] {
        self.model_extent_of(crate::view3d::solids(self).iter().flat_map(|s| s.corners()).map(|p| P2(p[0], p[1])))
    }

    /// [`Model::model_extent`], of `corners`, in plan: those of [`crate::view3d::solids`] of this model, or the points
    /// that may be farthest among them.
    pub(crate) fn model_extent_of(&self, corners: impl Iterator<Item = P2>) -> [P2; 2] {
        // The grids and drawings, in the order of their ids, from the lookup.
        let lookup = self.lookup();
        let others: BTreeSet<Id> = lookup.grids().chain(lookup.rare("cadimport")).collect();
        let mut pts = corners.chain(others.into_iter().flat_map(|id| match self.elements.get(id) {
            Some(Element::Grid(g)) => vec![g.start, g.end],
            Some(Element::CadImport(_)) => self.cad_box(id).map_or(Vec::new(), |b| b.to_vec()),
            _ => Vec::new(),
        }));
        // A site survey must not stretch a building's levels; a scan-only project still fits its scans.
        let first = pts.next();
        let scans = lookup
            .rare("pointcloud")
            .filter(|_| first.is_none())
            .filter_map(|id| self.cloud_box(id))
            .flat_map(|(lo, hi)| [P2(lo[0], lo[1]), P2(hi[0], hi[1])]);
        // Folded as they come, the first the start: no list of every corner of every mesh.
        let mut bounds: Option<(P2, P2)> = None;
        for q in first.into_iter().chain(pts).chain(scans) {
            bounds = Some(match bounds {
                None => (q, q),
                Some((lo, hi)) => (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))),
            });
        }
        match bounds {
            Some((lo, hi)) => {
                [crate::commands::micron(lo - P2(LEVEL_PAST, LEVEL_PAST)), crate::commands::micron(hi + P2(LEVEL_PAST, LEVEL_PAST))]
            }
            None => [P2(-10_000.0, -10_000.0), P2(10_000.0, 10_000.0)],
        }
    }

    /// Level `level`'s extent with the end it shows at in section or elevation `view` dragged to
    /// `to` along its line (its far end with `far`, else its near one): the edge of the extent that
    /// end lies on (across the axis nearest the line's) moves as far as takes it there, leaving it
    /// at least 100 mm across.
    pub fn level_extent_along(&self, level: impl Key, view: impl Key, far: bool, to: f64) -> Option<[P2; 2]> {
        let v = self.section(view)?;
        let extent @ [lo, hi] = self.level_extent(level)?;
        let u = (v.end - v.start).unit();
        let along: Vec<f64> = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].iter().map(|q| (*q - v.start).dot(u)).collect();
        let now = if far { along.iter().copied().fold(f64::MIN, f64::max) } else { along.iter().copied().fold(f64::MAX, f64::min) };
        let toward = if far { u } else { u * -1.0 };
        // The edge: west, east, south or north, as `geom::edge_grips` orders them; and how far along
        // the line a mm of it goes.
        let (k, rate) = match toward.0.abs() >= toward.1.abs() {
            true => (usize::from(toward.0 > 0.0), u.0),
            false => (2 + usize::from(toward.1 > 0.0), u.1),
        };
        let by = (to - now) / rate;
        if !by.is_finite() {
            return None;
        }
        let edge = match k {
            0 => P2(lo.0 + by, 0.0),
            1 => P2(hi.0 + by, 0.0),
            2 => P2(0.0, lo.1 + by),
            _ => P2(0.0, hi.1 + by),
        };
        let [a, b] = geom::move_edge(extent, k, edge);
        Some([crate::commands::micron(a), crate::commands::micron(b)])
    }

    /// Levels from lowest to highest.
    /// The levels, lowest first (of one height, by id). From the lookup when it is made for the elements as they are,
    /// else from every element.
    pub fn levels(&self) -> Vec<(Id, &Level)> {
        let level = |id: Id| match self.elements.get(id) {
            Some(Element::Level(l)) => Some((id, l)),
            _ => None,
        };
        let mut v: Vec<(Id, &Level)> = match self.derived.made(&self.elements) {
            Some(look) => look.levels().filter_map(level).collect(),
            None => self
                .elements
                .iter()
                .filter_map(|(&id, e)| match e {
                    Element::Level(l) => Some((id, l)),
                    _ => None,
                })
                .collect(),
        };
        v.sort_by(|a, b| a.1.elevation.total_cmp(&b.1.elevation));
        v
    }

    pub fn elevation(&self, level: impl Key) -> f64 {
        self.level(level).map_or(0.0, |l| l.elevation)
    }

    /// Where a placed scan's points are in the model, mm: each point about the scan's middle, turned by `angle` and moved to
    /// `at`, `offset` over its level.
    pub fn cloud_place(&self, pc: &PointCloud) -> impl Fn([f32; 3]) -> [f64; 3] + use<> {
        let (sin, cos) = pc.angle.to_radians().sin_cos();
        let (at, z) = (pc.at, self.elevation(pc.level) + pc.offset);
        move |p: [f32; 3]| {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            [at.0 + x * cos - y * sin, at.1 + x * sin + y * cos, z + f64::from(p[2])]
        }
    }

    /// The scans no point cloud places.
    pub fn unplaced_clouds(&self) -> Vec<String> {
        if self.clouds.is_empty() {
            return Vec::new();
        }
        let placed: BTreeSet<&str> =
            self.elements.values().filter_map(|e| if let Element::PointCloud(pc) = e { Some(pc.cloud.as_str()) } else { None }).collect();
        self.clouds.keys().filter(|n| !placed.contains(n.as_str())).cloned().collect()
    }

    /// The box round a placed scan's points in the model, mm, lowest corner first; none if `id` places no scan.
    pub fn cloud_box(&self, id: Id) -> Option<([f64; 3], [f64; 3])> {
        let Some(Element::PointCloud(pc)) = self.elements.get(id) else { return None };
        let (lo, hi) = self.clouds.get(&pc.cloud)?.bounds();
        let place = self.cloud_place(pc);
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for corner in 0..8 {
            let pick = |k: usize| (if corner >> k & 1 == 0 { lo[k] } else { hi[k] }) as f32;
            let p = place([pick(0), pick(1), pick(2)]);
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        Some((min, max))
    }

    /// Forget the layers each view and view template hides of the CAD drawings `gone`.
    pub fn forget_cad_layers(&mut self, gone: &[String]) {
        let views = self.elements.values_mut().filter_map(graphics::graphics_mut);
        for g in views.chain(self.view_templates.values_mut().map(|t| &mut t.graphics)) {
            g.layers.retain(|cad, _| !gone.contains(cad));
        }
    }

    /// The CAD drawings no import places.
    pub fn unplaced_cads(&self) -> Vec<String> {
        if self.cads.is_empty() {
            return Vec::new();
        }
        let placed: BTreeSet<&str> =
            self.elements.values().filter_map(|e| if let Element::CadImport(ci) = e { Some(ci.cad.as_str()) } else { None }).collect();
        self.cads.keys().filter(|n| !placed.contains(n.as_str())).cloned().collect()
    }

    /// The box round a placed drawing's bulk in plan, mm, south-west corner first (what lies far from the rest left out); none
    /// if `id` places no drawing.
    pub fn cad_box(&self, id: impl Key) -> Option<[P2; 2]> {
        let Some(Element::CadImport(ci)) = self.elements.get(id) else { return None };
        let [lo, hi] = self.cads.get(&ci.cad)?.bulk()?;
        let place = cad_place(ci);
        let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(|p| {
            let q = place(p);
            [q, q]
        });
        crate::dxf::union(corners)
    }

    /// The next level up from `level`.
    pub fn level_above(&self, level: impl Key) -> Option<Guid> {
        let z = self.elevation(level);
        // The lowest above, the first by id of those as high: what the first above in `levels` is, without sorting them all (a
        // snap asks this at every move of the pointer, and a tower has a hundred levels).
        let above = |(id, l): (Id, &Level)| (l.elevation > z + TOL).then_some((l.elevation, id));
        let lowest = |a: &(f64, Id), b: &(f64, Id)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        let found = match self.derived.made(&self.elements) {
            Some(look) => look
                .levels()
                .filter_map(|id| match self.elements.get(id) {
                    Some(Element::Level(l)) => Some((id, l)),
                    _ => None,
                })
                .filter_map(above)
                .min_by(lowest),
            None => self
                .elements
                .iter()
                .filter_map(|(&id, e)| match e {
                    Element::Level(l) => Some((id, l)),
                    _ => None,
                })
                .filter_map(above)
                .min_by(lowest),
        };
        let found = found.map(|(_, id)| self.guid(id));
        // Its twin, which tests hold it to: the first above of the levels sorted.
        #[cfg(test)]
        assert_eq!(found, self.levels().into_iter().find(|(_, l)| l.elevation > z + TOL).map(|(id, _)| self.guid(id)));
        found
    }

    pub fn thickness(&self, w: &Wall) -> f64 {
        self.types.wall.get(&w.type_name).map_or(0.0, |t| t.thickness)
    }

    /// Its base by its level and offset, whatever it's attached to: where its doors' and windows'
    /// sills are measured from.
    pub fn own_base(&self, w: &Wall) -> f64 {
        self.elevation(w.level) + w.base_offset
    }

    /// Its top by its top constraint, whatever it's attached to: its top level and its top offset above that, or its base and its
    /// height. Everything that reads a wall's top, its 3D solid, sections, IFC and what is attached to it, comes here.
    pub fn own_top(&self, w: &Wall) -> f64 {
        match w.top_level {
            Some(t) => self.elevation(t) + w.top_offset,
            None => self.own_base(w) + w.height,
        }
    }

    /// Its lowest base: on what its base is attached to, or by its level and offset.
    pub fn base_z(&self, w: &Wall) -> f64 {
        crate::walls::heights(self, w).0
    }

    /// Its highest top: under what its top is attached to, or by its top constraint.
    pub fn top_z(&self, w: &Wall) -> f64 {
        crate::walls::heights(self, w).1
    }

    /// Whether a plan of `level` cuts the wall: the wall spans the plan's cut plane.
    pub fn cut_by(&self, w: &Wall, level: impl Key) -> bool {
        self.spans(w, self.plan_range(level).cut)
    }

    /// Whether wall `w` is one a plan of `level` takes as a reference: straight, and cut by the plan. A curved wall is
    /// not one: its faces are arcs, which no reference line is (`reference_line` refuses them), so the snap takes its
    /// centre line alone (`snap`'s `wall_face_snap`).
    pub fn straight_at(&self, w: &Wall, level: impl Key) -> bool {
        w.arc == 0.0 && self.cut_by(w, level)
    }

    /// Whether a plan of `level` cuts column `e` (a structural one, a footing), as the plan draws it cut: it spans the
    /// plan's cut plane, whatever level it stands on.
    pub fn column_cut_by(&self, e: &Element, level: impl Key) -> bool {
        self.column_spans(e, self.plan_range(level).cut)
    }

    /// Whether column `e` (a structural one, a footing) spans height `z`: from its bottom, `z` or below, to its top, above.
    pub(crate) fn column_spans(&self, e: &Element, z: f64) -> bool {
        let (bottom, top) = self.column_span(e);
        bottom <= z && z < top
    }

    /// Whether the wall bounds the rooms of `level`: it spans the height rooms are found at, the level's Computation Height
    /// ([`CUT_HEIGHT`] unless set) above it, whatever the level's plan cuts at.
    pub fn bounding(&self, w: &Wall, level: impl Key) -> bool {
        let up = self.level(level).map_or(CUT_HEIGHT, |l| l.computation_height);
        self.spans(w, self.elevation(level) + up)
    }

    /// Whether the wall bounds the rooms of `level`: [`Model::bounding`], and its Room Bounding on.
    pub fn room_bounding(&self, w: &Wall, level: impl Key) -> bool {
        w.room_bounding && self.bounding(w, level)
    }

    /// The outlines of the columns (and structural columns) that bound the rooms of `level`: Room Bounding on, standing at
    /// the level's Computation Height.
    pub fn bounding_columns(&self, level: impl Key) -> Vec<Vec<P2>> {
        let level = self.guid(level);
        let z = self.elevation(level) + self.level(level).map_or(CUT_HEIGHT, |l| l.computation_height);
        // In order of id, the columns and the structural ones: from the lookup when it is made, those whose heights reach z.
        let mut ids: Vec<Id> = match self.derived.made(&self.elements) {
            Some(look) => look.columns_between(z - 1.0, z + 1.0).into_iter().collect(),
            None => {
                let mut ids = self.rare("column");
                ids.extend(self.rare("structuralcolumn"));
                ids
            }
        };
        ids.sort_unstable();
        // Its twin, which tests hold it to: every column asked.
        #[cfg(test)]
        if self.derived.made(&self.elements).is_some() {
            let found: BTreeSet<Id> = ids.iter().copied().collect();
            for (id, _) in self.elements.iter().filter(|(_, e)| e.column().is_some() && self.column_spans(e, z)) {
                assert!(found.contains(id), "a column that reaches a level's rooms isn't found by height");
            }
        }
        ids.into_iter()
            .filter_map(|id| self.elements.get(id))
            .filter(|e| matches!(e, Element::Column(c) | Element::StructuralColumn(c) if c.room_bounding && self.column_spans(e, z)))
            .map(|e| self.column_outline(e))
            .filter(|o| o.len() >= 3)
            .collect()
    }

    /// Whether the wall spans height `z`.
    pub(crate) fn spans(&self, w: &Wall, z: f64) -> bool {
        self.base_z(w) <= z && z < self.top_z(w)
    }

    /// The view range plan `key` has (a level's own plan, or a plan view): its own, unless a view template it follows controls
    /// it, or it is a dependent view, which has its parent's.
    pub fn view_range_of(&self, key: impl Key) -> ViewRange {
        // A detail view follows the plan it is a fragment of.
        let key = match self.elements.get(key) {
            Some(Element::DetailView(v)) => v.parent,
            _ => self.plan_source(key),
        };
        let (range, graphics) = match self.elements.get(key) {
            Some(Element::Level(l)) => (l.view_range, &l.graphics),
            Some(Element::PlanView(v)) => (v.view_range, &v.graphics),
            _ => return ViewRange::default(),
        };
        graphics
            .template
            .as_ref()
            .and_then(|n| self.view_templates.get(n))
            .filter(|t| t.controls.contains(&graphics::Group::Range))
            .and_then(|t| t.view_range)
            .unwrap_or(range)
    }

    /// The heights of the view range of plan `key`, each plane from the level it is measured from ([`ViewRange`]): the top
    /// never below the cut plane (the level above may be), and unlimited planes infinite.
    pub fn plan_range(&self, key: impl Key) -> PlanRange {
        let level = self.plan_level(key).map(|l| self.guid(l)).unwrap_or_default();
        let r = self.range_heights(level, &self.view_range_of(key));
        PlanRange { top: r.top.max(r.cut), ..r }
    }

    /// The default 3D view's section box, its min and max corners, if plan `key` follows it (a dependent view as its parent
    /// does) and it's on.
    pub fn plan_box(&self, key: impl Key) -> Option<([f64; 3], [f64; 3])> {
        let follows = match self.elements.get(self.plan_source(key)) {
            Some(Element::Level(l)) => l.section_box,
            Some(Element::PlanView(v)) => v.section_box,
            _ => false,
        };
        follows.then(|| self.default_3d().and_then(|v| self.section_box(v))).flatten()
    }

    /// The heights plan `key` shows: its view range's, or, following the section box, from the box's bottom up to its top,
    /// where it cuts. What a plan draws and snaps to; commands that ask what a plan cuts keep its own range.
    pub fn shown_range(&self, key: impl Key) -> PlanRange {
        match self.plan_box(key) {
            Some((lo, hi)) => PlanRange { top: hi[2], cut: hi[2], bottom: lo[2], depth: lo[2] },
            None => self.plan_range(key),
        }
    }

    /// The crop plan `key` is drawn with: its own crop region, cut to the section box's sides when it follows the box.
    /// A plan on a turned scope box has its crop in its own turned terms ([`crate::render::Crop`]): the section box's sides are
    /// turned into them, and boxed.
    pub fn shown_crop(&self, key: impl Key) -> Option<[P2; 2]> {
        let key = self.guid(key);
        let own = self.crop_of(key);
        let Some((lo, hi)) = self.plan_box(key) else { return own };
        let (mut blo, mut bhi) = (P2(lo[0], lo[1]), P2(hi[0], hi[1]));
        if let Some(t) = crate::scope_box::crop_turn(self, key).filter(|t| *t != 0.0) {
            let (sin, cos) = t.to_radians().sin_cos();
            let turned = [blo, P2(bhi.0, blo.1), bhi, P2(blo.0, bhi.1)].map(|p| P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos));
            blo = turned.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
            bhi = turned.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
        }
        Some(match own {
            Some([a, b]) => [P2(a.0.max(blo.0), a.1.max(blo.1)), P2(b.0.min(bhi.0), b.1.min(bhi.1))],
            None => [blo, bhi],
        })
    }

    /// The level plan `key` is of: a level itself, or the level of a plan view.
    pub fn plan_level(&self, key: impl Key) -> Option<Id> {
        match self.elements.get(key)? {
            Element::Level(_) => self.elements.id(key),
            Element::PlanView(v) => self.elements.id(v.level),
            // A detail of a plan is of the plan's level.
            // A detail of a plan is of the plan's level; a reference callout is no fragment, and is of none.
            Element::DetailView(v) if v.target.is_none() => self.plan_level(v.parent),
            _ => None,
        }
    }

    /// Element `id` if it is a plan view.
    pub fn plan_view(&self, id: impl Key) -> Option<&PlanView> {
        match self.elements.get(id) {
            Some(Element::PlanView(v)) => Some(v),
            _ => None,
        }
    }

    /// Plan view `view` if it is a plan view of `level`.
    pub fn plan_view_of(&self, view: impl Key, level: impl Key) -> Option<&PlanView> {
        match self.elements.get(view) {
            Some(Element::PlanView(v)) if self.same(v.level, level) => Some(v),
            _ => None,
        }
    }

    /// The plan views of `level`, in element order.
    pub fn plan_views(&self, level: impl Key) -> Vec<(Id, &PlanView)> {
        self.rare("planview")
            .into_iter()
            .filter_map(|id| match self.elements.get(id) {
                // The level's own plan is not one of its plan views: the browser lists it in the level's row.
                Some(Element::PlanView(v)) if !v.primary && self.same(v.level, level) => Some((id, v)),
                _ => None,
            })
            .collect()
    }

    /// The plan whose view range, graphics (and so scale and detail) plan `key` follows: itself, or a dependent view's parent.
    /// A level's own plan, made an element by a rename, hangs from its level for the annotation only: its settings are its own.
    pub fn plan_source(&self, key: impl Key) -> Guid {
        match self.elements.get(key) {
            Some(Element::PlanView(PlanView { parent: Some(p), primary: false, .. })) => *p,
            _ => self.guid(key),
        }
    }

    /// The crop region of plan `key`: its own, whichever kind of plan it is.
    pub fn crop_of(&self, key: impl Key) -> Option<[P2; 2]> {
        match self.elements.get(key)? {
            Element::Level(l) => l.crop,
            Element::PlanView(v) => v.crop,
            // A detail shows its fragment, whichever plan its parent is.
            Element::DetailView(v) if v.target.is_none() && self.plan_level(v.parent).is_some() => Some(v.region),
            _ => None,
        }
    }

    /// The view an annotation is in: a level's own plan, a plan view, a sheet, a section, an elevation or a detail view;
    /// none for what isn't annotation.
    pub fn annotation_plan(&self, e: &Element) -> Option<Guid> {
        match e {
            Element::Dimension(d) => Some(d.view.unwrap_or(d.level)),
            Element::Tag(t) => t.view.or_else(|| self.level_of(e)),
            Element::Text(Note { view, .. })
            | Element::Annotation(Annotation { view, .. })
            | Element::Table(crate::table::Table { view, .. })
            | Element::GraphicLegend(crate::table::GraphicLegend { view, .. })
            | Element::NorthArrow(NorthArrow { view, .. })
            | Element::Spot(Spot { view, .. })
            | Element::DetailLine(DetailLine { view, .. })
            | Element::FilledRegion(FilledRegion { view, .. })
            | Element::DetailGroup(DetailGroup { view, .. })
            | Element::RepeatingDetail(RepeatingDetail { view, .. }) => Some(*view),
            _ => None,
        }
    }

    /// Whether annotation `e` is in its plan's reflected ceiling plan rather than its floor plan.
    pub fn annotation_ceiling(e: &Element) -> bool {
        match e {
            Element::Dimension(Dimension { ceiling, .. })
            | Element::Tag(Tag { ceiling, .. })
            | Element::Text(Note { ceiling, .. })
            | Element::Spot(Spot { ceiling, .. })
            | Element::DetailLine(DetailLine { ceiling, .. })
            | Element::FilledRegion(FilledRegion { ceiling, .. }) => *ceiling,
            _ => false,
        }
    }

    /// Whether plan `key` draws annotation `e`, its floor plan or, `up`, its reflected ceiling plan: when it is in that plan,
    /// or in the same plan of the parent of a dependent view. A view that is no plan (a section, a sheet) has only itself.
    pub fn annotation_in(&self, e: &Element, key: impl Key, up: bool) -> bool {
        let Some(at) = self.annotation_plan(e) else { return false };
        if Self::annotation_ceiling(e) != up {
            return false;
        }
        let mut key = self.guid(key);
        // A dependent view shows its parent's annotation; a level's own plan is a dependent of the level, so a dependent of it
        // follows one more step.
        for _ in 0..64 {
            if at == key {
                return true;
            }
            match self.elements.get(key) {
                Some(Element::PlanView(PlanView { parent: Some(p), .. })) => key = *p,
                _ => return false,
            }
        }
        false
    }

    /// The names of a category's types (wall, floor, door or window, in any case, singular or
    /// plural); none for the others.
    pub fn type_names(&self, category: &str) -> Vec<&str> {
        fn names<T>(m: &BTreeMap<String, T>) -> Vec<&str> {
            m.keys().map(String::as_str).collect()
        }
        match crate::commands::category(category).as_str() {
            "region" => names(&self.region_types),
            "text" => names(&self.text_types),
            "viewport" => names(&self.viewport_types),
            "dimension" => names(&self.dimension_types),
            "spotcoordinate" => names(&self.spot_coordinate_types),
            "spot" => names(&self.spot_elevation_types),
            "level" => names(&self.level_types),
            "section" => names(&self.section_types),
            "elevation" => names(&self.elevation_types),
            "grid" => names(&self.grid_types),
            "wall" => names(&self.types.wall),
            "floor" => self.types.floor.iter().filter(|(_, t)| !t.hardscape).map(|(n, _)| n.as_str()).collect(),
            "hardscape" => self.types.floor.iter().filter(|(_, t)| t.hardscape).map(|(n, _)| n.as_str()).collect(),
            "door" => names(&self.types.door),
            "window" => names(&self.types.window),
            "column" => names(&self.types.column),
            "structuralcolumn" => names(&self.types.structural_column),
            "footing" => names(&self.types.footing),
            "roof" => names(&self.types.roof),
            "ceiling" => names(&self.types.ceiling),
            "railing" => names(&self.types.railing),
            "toposolid" => names(&self.types.toposolid),
            "soffit" => names(&self.types.soffit),
            "room" => names(&self.types.room),
            "sheet" => names(&self.types.sheet),
            "stair" => names(&self.types.stair),
            "ramp" => names(&self.types.ramp),
            "curtainpanel" => names(&self.types.curtain_panel),
            "mullion" => names(&self.types.mullion),
            "cornermullion" => names(&self.types.corner_mullion),
            "fascia" => names(&self.types.fascia),
            "gutter" => names(&self.types.gutter),
            "downspout" => names(&self.types.downspout),
            "framing" => names(&self.types.framing),
            "framingsystem" => names(&self.types.framing_system),
            run if RUN_CATEGORIES.contains(&run) => self.types.runs.get(run).map(names).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The type a new element of `category` gets when none is named: the one a new model starts
    /// with, else the first by name.
    pub fn default_type(&self, category: &str) -> Option<&str> {
        let preferred = match crate::commands::category(category).as_str() {
            "region" => return fills::default_region_type(&self.region_types, self.language).map(String::as_str),
            "text" => return crate::text::default_type(&self.text_types).map(String::as_str),
            "viewport" => return crate::viewport::default_type(&self.viewport_types),
            "dimension" => return crate::dims::default_type(&self.dimension_types, DimKind::Aligned).map(String::as_str),
            "spotcoordinate" => {
                return crate::spots::default_type(&self.spot_coordinate_types, crate::coordinates::Origin::Survey).map(String::as_str);
            }
            "spot" => return crate::elevation_types::default_spot_type(&self.spot_elevation_types).map(String::as_str),
            "level" => return crate::elevation_types::default_level_type(&self.level_types).map(String::as_str),
            "section" => return crate::headings::default_section_type(&self.section_types).map(String::as_str),
            "elevation" => return crate::headings::default_elevation_type(&self.elevation_types).map(String::as_str),
            "grid" => return crate::grids::default_type(&self.grid_types, self.language).map(String::as_str),
            "wall" | "floor" => "Generic - 200mm",
            "toposolid" => "Generic - 300mm",
            "soffit" => crate::soffit::DEFAULT_TYPE,
            "downspout" => crate::downspout::DEFAULT_TYPE,
            "door" => "Single 900 x 2100",
            "column" => "Rectangular 400 x 400",
            "roof" => "Generic - 300mm",
            "ceiling" => "Generic - 20mm",
            "railing" => "Railing - 1000mm",
            "room" => ROOM_TYPE,
            "sheet" => SHEET_TYPE,
            "stair" => "Monolithic 150mm",
            "ramp" => RAMP_TYPE,
            "curtainpanel" => crate::curtain::GLAZED,
            "mullion" => crate::curtain::RECTANGULAR_MULLION,
            "cornermullion" => crate::curtain::RECTANGULAR_CORNER,
            "framing" => crate::framing::DEFAULT_TYPE,
            "structuralcolumn" => "Concrete 300 x 300",
            "footing" => "Footing 1200 x 1200",
            "beam" => "Beam 200 x 500",
            "stripfooting" => "Strip 600 x 300",
            "pipe" => "PVC 50",
            "duct" => "Rectangular 400 x 300",
            "conduit" => "PVC 25",
            "cabletray" => "Perforated 100 x 50",
            "wire" => "Wire 2.5",
            "downconductor" => "Steel 8",
            "groundconductor" => "Copper 9",
            "cable" => "Cat6",
            "curb" => "Curb 150 x 300",
            "hardscape" => "Paver - 75mm",
            _ => "Fixed 1200 x 1500",
        };
        let names = self.type_names(category);
        // A wall that names no type is a plain one, whatever curtain wall sorts first.
        let plain = |n: &&&str| !self.types.wall.get(**n).is_some_and(|t| t.curtain.is_some());
        names.iter().find(|n| **n == preferred).or(names.iter().find(plain)).or(names.first()).copied()
    }

    /// The family and type a new door or window gets in an interface that places families: the project's single door or fixed window
    /// at their usual size, else its first family of the category and that family's first type.
    pub fn default_family(&self, category: &str) -> Option<(&str, &str)> {
        let (kind, usual, size) = match crate::commands::category(category).as_str() {
            "door" => (crate::family::Category::Door, "Single Door", "900 x 2100"),
            "window" => (crate::family::Category::Window, "Fixed Window", "1200 x 1500"),
            _ => return None,
        };
        let usual = self.language.word(usual);
        let (name, family) = self
            .families
            .get_key_value(usual)
            .filter(|(_, f)| f.category == kind)
            .or_else(|| self.families.iter().find(|(_, f)| f.category == kind))?;
        let ty = family.types.get_key_value(size).or_else(|| family.types.iter().next())?.0;
        Some((name.as_str(), ty.as_str()))
    }

    /// Whether curtain wall `host` draws a panel in `cell`, or an opening fills it: `open` adds or takes away the cell in its
    /// edits, kept there so a layout doesn't look through the model (ТЗ-082).
    pub fn set_panel_opening(&mut self, host: Guid, cell: crate::curtain::PanelCell, open: bool) {
        let Some(id) = self.elements.id(host) else { return };
        let Some(Element::Wall(w)) = self.elements.get_mut(id) else { return };
        let key = (cell.column, cell.row);
        let edits = w.curtain.get_or_insert_with(Default::default);
        edits.openings.retain(|x| *x != key);
        if open {
            edits.openings.push(key);
        }
    }

    /// Give curtain wall `host` its Glazed panel back in `cell` (ТЗ-082): the opening that filled it is gone, and the part is
    /// edited to `Glazed`, whatever its pattern says.
    pub fn restore_glazed_panel(&mut self, host: Guid, cell: crate::curtain::PanelCell) {
        let Some(id) = self.elements.id(host) else { return };
        let Some(Element::Wall(w)) = self.elements.get_mut(id) else { return };
        let key = (cell.column, cell.row);
        let at = crate::curtain::Address::Cell { column: cell.column, row: cell.row };
        let edits = w.curtain.get_or_insert_with(Default::default);
        edits.openings.retain(|x| *x != key);
        if let Some(part) = edits.parts.iter_mut().find(|p| p.at == at) {
            part.type_name = Some(crate::curtain::GLAZED.to_string());
        } else {
            edits.parts.push(crate::curtain::PartEdit { at, type_name: Some(crate::curtain::GLAZED.to_string()), ..Default::default() });
        }
    }

    /// The clear box of the curtain wall cell door or window `o` fills: along from and to, up from and to, in its wall's
    /// axes. None for one hosted in a wall, or whose cell holds no panel now.
    pub fn opening_cell_box(&self, o: &Opening) -> Option<[f64; 4]> {
        let cell = o.cell?;
        let w = self.wall(o.host)?;
        crate::curtain::pattern(self, w)?;
        crate::curtain::layout(self, w).openings.get(&(cell.column, cell.row)).copied()
    }

    /// The values a panel opening's family is built with: its own, over the cell's `Width` and `Height` (ТЗ-082).
    fn opening_seeds(&self, o: &Opening) -> BTreeMap<String, crate::family::Val> {
        let mut seeds = BTreeMap::new();
        if let Some([u0, u1, v0, v1]) = self.opening_cell_box(o) {
            seeds.insert(crate::family::WIDTH.to_string(), crate::family::Val::Number((u1 - u0).max(0.0)));
            seeds.insert(crate::family::HEIGHT.to_string(), crate::family::Val::Number((v1 - v0).max(0.0)));
        }
        seeds
    }

    /// The size of a door or window and its default sill: its type's, or its family's `Width`, `Height` and
    /// `Sill Height` for the type it is, in its wall, with the values it holds of its own; or why it has none.
    pub fn opening_dims(&self, e: &Element) -> Result<OpeningType, String> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Err(format!("{} isn't a door or a window", e.category())) };
        let is_door = matches!(e, Element::Door(_));
        // A panel opening takes the clear box of its curtain wall cell (ТЗ-082), whatever its type's size.
        if let Some([u0, u1, v0, v1]) = self.opening_cell_box(o) {
            return Ok(OpeningType {
                width: (u1 - u0).max(0.0),
                height: (v1 - v0).max(0.0),
                sill: v0,
                operation: self.door_operation(o.family.as_deref(), &o.type_name).flatten(),
            });
        }
        let Some(name) = &o.family else {
            let types = if is_door { &self.types.door } else { &self.types.window };
            return types.get(&o.type_name).copied().ok_or_else(|| {
                let names: Vec<&str> = types.keys().map(String::as_str).collect();
                format!("type `{}` doesn't exist (there are: {})", o.type_name, names.join(", "))
            });
        };
        let f = self.families.get(name).ok_or_else(|| {
            let names: Vec<&str> =
                self.families.iter().filter(|(_, f)| Some(f.category) == e.hosted_category()).map(|(n, _)| n.as_str()).collect();
            format!("family `{name}` doesn't exist (there are: {})", names.join(", "))
        })?;
        if Some(f.category) != e.hosted_category() {
            return Err(format!("family `{name}` isn't a {} family", e.category()));
        }
        let wall = self.wall(o.host).map_or(crate::family::DEFAULT_WALL, |w| self.thickness(w));
        let values = f.values_in(&o.type_name, &o.params, wall)?;
        let number = |key: &str| match values.get(key) {
            Some(crate::family::Val::Number(x)) => Some(*x),
            _ => None,
        };
        let need = |key: &str| number(key).ok_or_else(|| format!("family `{name}` has no length `{key}`"));
        Ok(OpeningType {
            width: need(crate::family::WIDTH)?,
            height: need(crate::family::HEIGHT)?,
            sill: number(crate::family::SILL).unwrap_or(if is_door { 0.0 } else { 900.0 }),
            operation: f.operation,
        })
    }

    /// How a door of this family or project type opens, when the model knows it.
    fn door_operation(&self, family: Option<&str>, type_name: &str) -> Option<Option<Operation>> {
        match family {
            Some(name) => self.families.get(name).filter(|f| f.category == crate::family::Category::Door).map(|f| f.operation),
            None => self.types.door.get(type_name).map(|t| t.operation),
        }
    }

    /// Whether this door has one swinging leaf. A door without a declared operation swings by default,
    /// as it does in IFC. Read the chosen family or project type without building its geometry.
    pub fn single_swing_door(&self, family: Option<&str>, type_name: &str) -> bool {
        matches!(self.door_operation(family, type_name), Some(None | Some(Operation::Swing)))
    }

    /// What a door of this family or project type can flip: a swing door's hinge and face; another operation's
    /// leaves slide, fold or stay put, and flip nothing.
    pub fn door_flips(&self, family: Option<&str>, type_name: &str) -> Flips {
        match self.door_operation(family, type_name) {
            Some(Some(operation)) if operation != Operation::Swing => Flips::default(),
            _ => Flips { hand: true, facing: true },
        }
    }

    /// What an element can flip, as `flip` and the Space key offer it: a door's as its type says, a window's face
    /// until its family's control arrows say more. `None` for what isn't a door or a window.
    pub fn opening_flips(&self, e: &Element) -> Option<Flips> {
        match e {
            Element::Door(o) => Some(self.door_flips(o.family.as_deref(), &o.type_name)),
            Element::Window(_) => Some(Flips { hand: false, facing: true }),
            _ => None,
        }
    }

    /// The type of a door or window.
    pub fn opening_type(&self, e: &Element) -> Option<OpeningType> {
        self.opening_dims(e).ok()
    }

    /// The hole a door or a window cuts in its wall, when the cut plane at height `cut` passes through it: what a plan or
    /// a section shows of the opening at that height, and nothing for a window whose sill is over the plane or a door
    /// whose head is under it. None too when its wall or its type is gone.
    pub fn opening_hole(&self, e: &Element, cut: f64) -> Option<crate::walls::Hole> {
        let (Element::Door(o) | Element::Window(o)) = e else { return None };
        let h = crate::walls::hole(self, self.wall(o.host)?, e, o)?;
        (h.bottom <= cut && cut < h.top).then_some(h)
    }

    /// Where a door's or window's family's axes lie: the point in plan of their zero, the datums' crossing, the way the wall
    /// runs there, and its height. Its insertion point is in the middle of its wall at `offset` along it, `sill` up it, and
    /// the family stands by its origin there ([`Model::opening_placement`]); while the datums define the origin, that is the
    /// middle of the opening.
    pub fn opening_frame(&self, o: &Opening) -> Option<(P2, P2, f64)> {
        let placed = self.opening_placement(o)?;
        let u = placed.axes[0];
        Some((P2(placed.origin[0], placed.origin[1]), P2(u[0], u[1]), placed.origin[2]))
    }

    /// A door's or a window's family's axes in the model, as its pieces have them, the opening's flips taken already
    /// ([`Model::opening_local`]): its insertion point in the middle of its wall at `offset` along its line and `sill` up from
    /// its base, x along the wall there, y across it, z up; the family placed by its origin there
    /// ([`crate::hosting::Placement::by_origin`]). In a slanted wall, a slanted one ([`Opening::slanted`]) stands where the wall
    /// has leant to at its sill, its z leaning with the wall ([`Model::opening_lean`]), so it stays in the wall all the way up;
    /// a vertical one stands upright where the wall has leant to halfway up it.
    pub fn opening_placement(&self, o: &Opening) -> Option<crate::hosting::Placement> {
        self.opening_placement_as(o, o.slanted)
    }

    /// [`Model::opening_placement`] for `o` slanted or not: slanted, what its voids stand in, leaning with the wall so they cut
    /// it the same whichever way the opening stands.
    fn opening_placement_as(&self, o: &Opening, slanted: bool) -> Option<crate::hosting::Placement> {
        let w = self.wall(o.host)?;
        // A curtain panel opening stands on the grid plane, filling its cell (ТЗ-082).
        if let Some([u0, u1, v0, _]) = self.opening_cell_box(o) {
            let along = (u0 + u1) / 2.0;
            let axis = walls::Axis::of(w);
            let u = axis.tangent(along);
            let n = u.perp();
            let at = axis.at(along, crate::curtain::grid_plane(self, w));
            let insertion = [at.0, at.1, self.own_base(w) + v0];
            return Some(crate::hosting::Placement::by_origin(
                insertion,
                [[u.0, u.1, 0.0], [n.0, n.1, 0.0], [0.0, 0.0, 1.0]],
                true,
                self.opening_origin(o),
            ));
        }
        let sill = self.own_base(w) + o.sill;
        let across = if slanted || w.slant == 0.0 { sill } else { sill + self.opening_rise(o) / 2.0 };
        let axis = walls::Axis::of(w);
        let (at, u) = (axis.at(o.offset, walls::centre(self, w) + walls::lean(self, w, across)), axis.tangent(o.offset));
        let n = u.perp();
        let lean = if slanted { self.host_lean(o) } else { 0.0 };
        let insertion = [at.0, at.1, sill];
        Some(crate::hosting::Placement::by_origin(
            insertion,
            [[u.0, u.1, 0.0], [n.0, n.1, 0.0], [lean * n.0, lean * n.1, 1.0]],
            true,
            self.opening_origin(o),
        ))
    }

    /// A door's or window's height, as its type or family says; 0 where neither does.
    fn opening_rise(&self, o: &Opening) -> f64 {
        if let Some([_, _, v0, v1]) = self.opening_cell_box(o) {
            return (v1 - v0).max(0.0);
        }
        let Some(name) = &o.family else {
            return self.types.door.get(&o.type_name).or_else(|| self.types.window.get(&o.type_name)).map_or(0.0, |t| t.height);
        };
        let wall = self.wall(o.host).map_or(crate::family::DEFAULT_WALL, |w| self.thickness(w));
        match self.families.get(name).and_then(|f| f.values_in(&o.type_name, &o.params, wall).ok()) {
            Some(v) => match v.get(crate::family::HEIGHT) {
                Some(crate::family::Val::Number(h)) => *h,
                _ => 0.0,
            },
            None => 0.0,
        }
    }

    /// How far a door or window moves across its wall for each mm it rises: a slanted one, its slanted wall's lean, which it
    /// leans with, so it stays in the wall all the way up; 0 for a vertical one and in an upright wall.
    pub fn opening_lean(&self, o: &Opening) -> f64 {
        if o.slanted { self.host_lean(o) } else { 0.0 }
    }

    /// How far door or window `o`'s wall moves across for each mm it rises: 0 upright.
    pub fn host_lean(&self, o: &Opening) -> f64 {
        self.wall(o.host).map_or(0.0, |w| walls::lean(self, w, self.own_base(w) + 1.0) - walls::lean(self, w, self.own_base(w)))
    }

    /// The origin of door or window `o`'s family in its own axes, flipped as the opening is: none (the datums' crossing) for
    /// one of a project type.
    pub fn opening_origin(&self, o: &Opening) -> [f64; 3] {
        let Some(f) = o.family.as_ref().and_then(|n| self.families.get(n)) else { return [0.0; 3] };
        let [x, y, z] = f.origin();
        let (fx, fy) = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
        [fx * x + 0.0, fy * y + 0.0, z]
    }

    /// Where door or window `o`'s opening is in its wall: how far along its line its middle is, and how far up from its base
    /// its bottom is. Its family's datums, Center (Left/Right) and Ref. Level, are the opening's middle and bottom, so this is
    /// `offset` and `sill` until a plane of the family's own takes the origin over (O1).
    pub fn opening_middle(&self, o: &Opening) -> (f64, f64) {
        if let Some([u0, u1, v0, _]) = self.opening_cell_box(o) {
            return ((u0 + u1) / 2.0, v0);
        }
        let [x, _, z] = self.opening_origin(o);
        if x == 0.0 && z == 0.0 {
            return (o.offset, o.sill);
        }
        (o.offset - x, o.sill - z)
    }

    /// A door's or window's family's solids and the lines its plan draws, in the family's own axes, turned out with
    /// the opening's flips as mirror images (its hinge on the other jamb, its swing to the wall's other side);
    /// Project-owned industrial doors use the same pieces for their generated equipment; none for an ordinary project type
    /// or a family that doesn't build.
    pub fn opening_local(&self, e: &Element) -> Option<(Vec<Piece>, Vec<crate::family::Tagged>)> {
        self.opening_local_at(e, None)
    }

    /// [`Model::opening_local`], its marks those a plan at `detail` draws if it says.
    fn opening_local_at(&self, e: &Element, detail: Option<crate::graphics::Detail>) -> Option<(Vec<Piece>, Vec<crate::family::Tagged>)> {
        let (Element::Door(o) | Element::Window(o)) = e else { return None };
        let (pieces, marks) = if let Some(name) = &o.family {
            let f = self.families.get(name)?;
            let wall = self.wall(o.host)?;
            let values = f.values_seeded(&o.type_name, &o.params, self.thickness(wall), &self.opening_seeds(o)).ok()?;
            let marks = match detail {
                Some(d) => f.marks_in(&values, d),
                None => f.marks_tagged(&values),
            };
            (f.pieces(&values).ok()?, marks.ok()?)
        } else {
            let t = self.opening_type(e)?;
            let operation = t.operation.filter(|op| matches!(e, Element::Door(_)) && op.industrial())?;
            let face = self.thickness(self.wall(o.host)?) / 2.0;
            (crate::doors::pieces(operation, t.width, t.height, face, self.language.word("Metal")).ok()?, Vec::new())
        };
        let (fx, fy) = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
        let mirrored = fx * fy < 0.0;
        let flip = |p: [f64; 3]| [fx * p[0] + 0.0, fy * p[1] + 0.0, p[2]];
        let pieces = pieces
            .into_iter()
            .map(|pc| {
                let tris =
                    pc.tris.iter().map(|[a, b, c]| if mirrored { [flip(*a), flip(*c), flip(*b)] } else { [flip(*a), flip(*b), flip(*c)] });
                let outline: Vec<P2> = pc.outline.iter().map(|q| P2(fx * q.0 + 0.0, fy * q.1 + 0.0)).collect();
                let holes = pc
                    .holes
                    .iter()
                    .map(|h| {
                        let h: Vec<P2> = h.iter().map(|q| P2(fx * q.0 + 0.0, fy * q.1 + 0.0)).collect();
                        if mirrored { h.into_iter().rev().collect() } else { h }
                    })
                    .collect();
                Piece { tris: tris.collect(), outline: if mirrored { outline.into_iter().rev().collect() } else { outline }, holes, ..pc }
            })
            .collect();
        let marks = marks.iter().map(|(k, sub, color)| (k.map(|q| P2(fx * q.0 + 0.0, fy * q.1 + 0.0)), *sub, *color)).collect();
        Some((pieces, marks))
    }

    /// The voids a door's or window's family cuts its wall with ([`crate::family::Family::host_voids`]), in the family's own
    /// axes turned out with the opening's flips as [`Model::opening_local`]'s solids are; none for one that isn't of a family,
    /// has none, or doesn't build, whose wall the rectangle of its width and height cuts.
    pub fn opening_voids_local(&self, e: &Element) -> Vec<Vec<[crate::view3d::P3; 3]>> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        // A panel opening fills a cell; there is no wall there to cut.
        if o.cell.is_some() {
            return Vec::new();
        }
        let Some(f) = o.family.as_ref().and_then(|n| self.families.get(n)) else { return Vec::new() };
        if !f.category.hosted() || !f.forms.iter().any(|x| x.void) {
            return Vec::new();
        }
        let Some(w) = self.wall(o.host) else { return Vec::new() };
        let Ok(voids) = f.values_seeded(&o.type_name, &o.params, self.thickness(w), &self.opening_seeds(o)).and_then(|v| f.host_voids(&v))
        else {
            return Vec::new();
        };
        let (fx, fy) = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
        let flip = |p: [f64; 3]| [fx * p[0] + 0.0, fy * p[1] + 0.0, p[2]];
        let mirrored = fx * fy < 0.0;
        voids
            .into_iter()
            .map(|v| {
                v.iter().map(|[a, b, c]| if mirrored { [flip(*a), flip(*c), flip(*b)] } else { [flip(*a), flip(*b), flip(*c)] }).collect()
            })
            .collect()
    }

    /// [`Model::opening_voids_local`] where the opening stands, in the model's own axes.
    pub fn opening_voids(&self, e: &Element) -> Vec<Vec<[crate::view3d::P3; 3]>> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        let Some(placed) = self.opening_placement_as(o, true) else { return Vec::new() };
        self.opening_voids_local(e).into_iter().map(|v| v.iter().map(|t| t.map(|p| placed.place(p))).collect()).collect()
    }

    /// A door's or window's family's solids where it stands, in the model's own axes: each form's triangles, its
    /// outline seen from above, and what it reaches from and to, over the level.
    pub fn opening_pieces(&self, e: &Element) -> Vec<Piece> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        #[cfg(test)]
        PLACED_OPENING_BUILDS.set(PLACED_OPENING_BUILDS.get() + 1);
        let (Some((pieces, _)), Some(placed)) = (self.opening_local(e), self.opening_placement(o)) else { return Vec::new() };
        pieces.iter().map(|pc| placed.piece(pc)).collect()
    }

    /// The marks a door's or window's family draws in plan, where it stands, each with the subcategory it is drawn in
    /// (`dooropening`; none, its category).
    pub fn opening_marks(&self, e: &Element) -> Vec<crate::family::Tagged> {
        self.opening_marks_at(e, None)
    }

    /// [`Model::opening_marks`] that a plan at detail level `detail` draws ([`crate::family::Family::marks_in`]).
    pub fn opening_marks_in(&self, e: &Element, detail: crate::graphics::Detail) -> Vec<crate::family::Tagged> {
        self.opening_marks_at(e, Some(detail))
    }

    fn opening_marks_at(&self, e: &Element, detail: Option<crate::graphics::Detail>) -> Vec<crate::family::Tagged> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        let (Some((_, marks)), Some(placed)) = (self.opening_local_at(e, detail), self.opening_placement(o)) else { return Vec::new() };
        let place = |q: P2| {
            let p = placed.place([q.0, q.1, 0.0]);
            P2(p[0], p[1])
        };
        marks.iter().map(|(k, sub, color)| (k.map(place), *sub, *color)).collect()
    }

    /// The model lines (FE-15) a door's or window's family draws in a plan at `detail`, in the model where it stands (flipped
    /// and placed as its marks are; a plan draws those its range reaches), each with the subcategory key it is drawn in.
    pub fn opening_model_lines(&self, e: &Element, detail: crate::graphics::Detail) -> Vec<crate::family::TaggedModelLine> {
        self.opening_model_line_parts(e)
            .into_iter()
            .filter(|(_, vis, _)| vis.is_none_or(|v| v.at(detail) && v.plan && !v.only_when_cut))
            .map(|(ends, _, sub)| (ends, sub))
            .collect()
    }

    /// A wall-hosted family's resolved lines in world coordinates, including its slant, flips and insertion origin.
    pub(crate) fn opening_model_line_parts(&self, e: &Element) -> Vec<crate::family::ModelLinePart> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        let Some(f) = o.family.as_ref().and_then(|n| self.families.get(n)) else { return Vec::new() };
        if f.model_lines.is_empty() {
            return Vec::new();
        }
        let Some(thickness) = self.wall(o.host).map(|w| self.thickness(w)) else { return Vec::new() };
        let Some(placed) = self.opening_placement(o) else { return Vec::new() };
        // Kept as a component's are, by what its family's values are made of: its type, its own values and its wall's thickness.
        let key = (
            o.family.clone().unwrap_or_default(),
            o.type_name.clone(),
            false,
            format!("opening {thickness:?} {}", serde_json::to_string(&o.params).unwrap_or_default()),
        );
        let local = self.derived.model_lines(&self.families, &key, || {
            f.values_in(&o.type_name, &o.params, thickness).map(|values| f.model_line_parts(&values)).unwrap_or_default()
        });
        let (fx, fy) = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
        local.iter().map(|(ends, vis, sub)| (ends.map(|p| placed.place([fx * p[0], fy * p[1], p[2]])), *vis, *sub)).collect()
    }

    /// The level an element stands on: a door's or window's is its wall's, a tag's its door's or
    /// window's. Levels and grids stand on none.
    /// The box a framing system occupies: its own `envelope` when it has one, else its host's, its path's, its members'
    /// corners, or the box at its `at` point. None where it has nothing to place it by.
    pub fn framing_system_box(&self, sys: &FramingSystem) -> Option<([f64; 3], [f64; 3])> {
        if let Some([lo, hi]) = sys.envelope {
            return Some((lo, hi));
        }
        let mut pts: Vec<[f64; 3]> = Vec::new();
        let mut z: Option<(f64, f64)> = None;
        if let Some(host) = sys.host.and_then(|g| self.elements.id(g)) {
            match self.elements.get(host) {
                Some(Element::Wall(w)) => {
                    let ring = crate::walls::outline(self, host);
                    z = Some((self.base_z(w), self.top_z(w)));
                    pts.extend(ring.iter().map(|q| [q.0, q.1, 0.0]));
                }
                Some(Element::Floor(f)) => {
                    z = Some((
                        self.elevation(f.level),
                        self.elevation(f.level) + self.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness),
                    ));
                    pts.extend(f.boundary.iter().map(|q| [q.0, q.1, 0.0]));
                }
                Some(Element::Roof(r)) => {
                    z = Some((
                        self.elevation(r.level),
                        self.elevation(r.level) + self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness),
                    ));
                    pts.extend(self.roof_outline(r).iter().map(|q| [q.0, q.1, 0.0]));
                }
                Some(Element::Ceiling(c)) => {
                    z = Some((self.elevation(c.level) + c.offset, self.elevation(c.level) + c.offset));
                    pts.extend(c.boundary.iter().map(|q| [q.0, q.1, 0.0]));
                }
                _ => {}
            }
        }
        if let Some(outline) = &sys.outline
            && outline.len() >= 3
        {
            pts.clear();
            pts.extend(outline.iter().map(|q| [q.0, q.1, 0.0]));
            z = z.or(Some((0.0, 300.0)));
        }
        if pts.is_empty()
            && let Some([a, b]) = sys.path
        {
            z = Some((0.0, 300.0));
            pts = vec![[a.0, a.1, 0.0], [b.0, b.1, 0.0]];
        }
        if pts.is_empty() {
            for g in &sys.members {
                if let Some(Element::FramingMember(mb)) = self.elements.get(*g) {
                    pts.extend(mb.corners());
                }
            }
        }
        // No contour, host, path or members: no box to show, as a system just made to draw its contour.
        let first = *pts.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &pts {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        if let Some((bottom, top)) = z {
            lo[2] = lo[2].min(bottom);
            hi[2] = hi[2].max(top);
        }
        // A point or a line still needs a box a person can see: at least a hand's width each way.
        for i in 0..3 {
            if hi[i] - lo[i] < 100.0 {
                let mid = (lo[i] + hi[i]) / 2.0;
                lo[i] = mid - 50.0;
                hi[i] = mid + 50.0;
            }
        }
        Some((lo, hi))
    }

    /// The level a framing member belongs to: its host's, else the highest one at or below its lowest end; none without a
    /// level there.
    pub fn framing_member_level(&self, mb: &FramingMember) -> Option<Guid> {
        if let Some(h) = mb.host.and_then(|h| self.elements.get(h)) {
            return self.level_of(h);
        }
        let low = mb.start[2].min(mb.end[2]);
        self.levels()
            .into_iter()
            .filter(|(_, l)| l.elevation <= low + TOL)
            .max_by(|(_, a), (_, b)| a.elevation.total_cmp(&b.elevation))
            .map(|(id, _)| self.guid(id))
    }

    /// The mass of a framing system's members, kg: those whose `system` is `system`, summed; none without any density.
    pub fn framing_system_mass(&self, system: Guid) -> Option<f64> {
        let mut any = false;
        let sum = self
            .elements
            .values()
            .filter_map(|e| match e {
                Element::FramingMember(mb) if mb.system == Some(system) => mb.mass().inspect(|_| any = true),
                _ => None,
            })
            .sum::<f64>();
        any.then_some(sum)
    }

    pub fn level_of(&self, e: &Element) -> Option<Guid> {
        let wall_level = |o: &Opening| self.wall(o.host).map(|w| w.level);
        match e {
            Element::PointCloud(pc) => Some(pc.level),
            Element::CadImport(ci) => Some(ci.level),
            Element::Image(im) => Some(im.level),
            Element::ModelGroup(g) => Some(g.level),
            Element::Wall(w) => Some(w.level),
            Element::Floor(f) => Some(f.level),
            Element::Ceiling(c) => Some(c.level),
            Element::Shaft(sh) => Some(sh.level),
            Element::Mass(ms) => Some(ms.level),
            Element::Toposolid(t) => Some(t.level),
            Element::Soffit(so) => Some(so.level),
            Element::Downspout(d) => Some(d.level),
            Element::Room(r) => Some(r.level),
            Element::RoomSeparator(rs) => Some(rs.level),
            Element::Area(a) => Some(a.level),
            Element::AreaLine(l) => Some(l.level),
            Element::PropertyLine(pl) => Some(pl.level),
            Element::PlantingArea(a) => Some(a.level),
            Element::Rebar(rb) => Some(rb.level),
            Element::Dimension(d) => Some(d.level),
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => Some(c.level),
            run_arm!(r) => Some(r.level),
            Element::Component(c) => Some(c.level),
            Element::Nested(n) => Some(n.level),
            // A framing member's or system's: its host's level, else the highest level at or below its lowest end.
            Element::FramingMember(mb) => self.framing_member_level(mb),
            Element::FramingSystem(sys) => sys.host.and_then(|h| self.elements.get(h)).and_then(|e| self.level_of(e)),
            Element::Stair(st) => Some(st.level),
            Element::Ramp(r) => Some(r.level),
            // On a stair or a ramp, its host's.
            Element::Railing(r) => r.host.and_then(|h| self.elements.get(h)).and_then(|e| self.level_of(e)).or(Some(r.level)),
            Element::Roof(r) => Some(r.level),
            Element::Door(o) | Element::Window(o) => wall_level(o),
            Element::Tag(t) => self.elements.get(t.host).filter(|h| !matches!(h, Element::Tag(_))).and_then(|h| self.level_of(h)),
            // On the board's level: its plan is where it is drawn.
            Element::Circuit(c) => self.elements.get(c.panel).filter(|h| matches!(h, Element::Component(_))).and_then(|h| self.level_of(h)),
            // Notes, annotation symbols and spot elevations in a level's plan.
            Element::Text(Note { view, .. })
            | Element::Annotation(Annotation { view, .. })
            | Element::Table(crate::table::Table { view, .. })
            | Element::GraphicLegend(crate::table::GraphicLegend { view, .. })
            | Element::NorthArrow(NorthArrow { view, .. })
            | Element::Spot(Spot { view, .. })
            | Element::DetailLine(DetailLine { view, .. })
            | Element::FilledRegion(FilledRegion { view, .. })
            | Element::DetailGroup(DetailGroup { view, .. })
            | Element::RepeatingDetail(RepeatingDetail { view, .. }) => self.plan_level(*view).map(|l| self.guid(l)),
            // A plan view stands on its level: it goes with it.
            Element::PlanView(v) => Some(v.level),
            Element::Level(_)
            | Element::Grid(_)
            | Element::RefPlane(_)
            | Element::Section(_)
            | Element::Elevation(_)
            | Element::Sheet(_)
            | Element::Viewport(_)
            | Element::Schedule(_)
            | Element::PanelSchedule(_)
            | Element::RebarDetail(_)
            | Element::Link(_)
            | Element::ProjectInfo(_)
            | Element::Dimension3D(_)
            | Element::DetailView(_)
            | Element::DraftingView(_)
            | Element::ScopeBox(_)
            | Element::Array(_)
            // It stands at the heights it came with, on no level.
            | Element::Toposurface(_)
            | Element::View3D(_) => None,
        }
    }

    /// From a base level and offset up to a top level, or `height` above the base: bottom and top.
    pub fn span(&self, level: impl Key, base_offset: f64, top_level: Option<Guid>, height: f64) -> (f64, f64) {
        let base = self.elevation(level) + base_offset;
        (base, top_level.map_or(base + height, |t| self.elevation(t)))
    }

    /// Column `e`'s lowest base and highest top (a structural column's, a footing's): by its constraints, or on and under what it's
    /// attached to. Everything that reads a column's heights comes here. (0, 0) for what isn't one.
    pub fn column_span(&self, e: &Element) -> (f64, f64) {
        let Some(col) = e.column() else { return (0.0, 0.0) };
        walls::column_heights(self, e, col)
    }

    /// Its base by its level and offset, whatever it's attached to.
    pub fn column_own_base(&self, col: &Column) -> f64 {
        self.elevation(col.level) + col.base_offset
    }

    /// Its top by its top constraint, whatever it's attached to: its top level and offset, or its base and height.
    pub fn column_own_top(&self, col: &Column) -> f64 {
        col.top_level.map_or(self.column_own_base(col) + col.height, |t| self.elevation(t) + col.top_offset)
    }

    /// Whether the horizontal plane at height `z` passes through mass `ms`.
    pub fn mass_cut_by(&self, ms: &Mass, z: f64) -> bool {
        let (bottom, top) = self.span(ms.level, ms.base_offset, ms.top_level, ms.height);
        bottom <= z && z < top
    }

    /// The outline of mass `ms` at height `z`: its footprint, or when it's lofted each corner that far along its straight way
    /// to its twin in the top outline.
    pub fn mass_outline(&self, ms: &Mass, z: f64) -> Vec<P2> {
        if !ms.lofted() {
            return ms.footprint();
        }
        let (bottom, top) = self.span(ms.level, ms.base_offset, ms.top_level, ms.height);
        let t = if top > bottom { ((z - bottom) / (top - bottom)).clamp(0.0, 1.0) } else { 0.0 };
        crate::massing::ring_at(&ms.footprint(), &ms.top_ring(), t)
    }

    /// The volume of mass `ms` between heights `from` and `to`, mm³. Even on a blend the corner pairing stays fixed.
    /// Each point moves linearly, so the area is quadratic in height and Simpson's rule gives the exact volume.
    pub fn mass_volume(&self, ms: &Mass, from: f64, to: f64) -> f64 {
        let area = |z: f64| geom::area(&self.mass_outline(ms, z)).abs();
        (to - from) / 6.0 * (area(from) + 4.0 * area((from + to) / 2.0) + area(to))
    }

    /// The levels a mass crosses, lowest first: from its base up to, not including, its top. Each with its elevation and how
    /// far the mass goes up from there, to the next of them or its top: what its floor there holds.
    pub fn mass_slices(&self, ms: &Mass) -> Vec<(Id, f64, f64)> {
        let (bottom, top) = self.span(ms.level, ms.base_offset, ms.top_level, ms.height);
        let crossed: Vec<(Id, f64)> =
            self.levels().into_iter().map(|(id, l)| (id, l.elevation)).filter(|(_, z)| *z >= bottom - TOL && *z < top - TOL).collect();
        crossed.iter().enumerate().map(|(i, (id, z))| (*id, *z, crossed.get(i + 1).map_or(top, |next| next.1) - z)).collect()
    }

    /// A stair's flight: how many risers, how high each is, and how long its runs are together
    /// (a tread less each, the last riser of each climbing onto a landing or the floor above).
    pub fn flight(&self, st: &Stair) -> (u32, f64, f64) {
        // A multistorey stair is the stair of its first storey.
        let rise = self.storeys(st).first().map_or(0.0, |s| s.2);
        self.flight_of(st, rise)
    }

    /// The storeys a stair climbs, lowest first: the level each stands on, its height, and how far up the next is. One,
    /// from its level to its top, unless it is multistorey: then one from each level it passes.
    pub fn storeys(&self, st: &Stair) -> Vec<(Guid, f64, f64)> {
        let (base, top) = self.stair_span(st);
        if !st.multistorey || st.top_level.is_none() {
            return vec![(st.level, base, top - base)];
        }
        // Its foot on its own level, its base offset over it; then each level it passes.
        let crossed: Vec<(Guid, f64)> = std::iter::once((st.level, base))
            .chain(
                (self.levels().into_iter())
                    .map(|(id, l)| (self.guid(id), l.elevation))
                    .filter(|(g, z)| *g != st.level && *z > base + TOL && *z < top - TOL),
            )
            .collect();
        crossed.iter().enumerate().map(|(i, (g, z))| (*g, *z, crossed.get(i + 1).map_or(top, |next| next.1) - z)).take(200).collect()
    }

    /// Where a stair's foot and its top are: its level and its top level, each less its offset (an offset is how far
    /// below the level). A stair of no top level is `height` over its foot.
    pub fn stair_span(&self, st: &Stair) -> (f64, f64) {
        let base = self.elevation(st.level) - st.base_offset;
        (base, st.top_level.map_or(base + st.height, |t| self.elevation(t) - st.top_offset))
    }

    /// A stair's flight over a storey `rise` high: its risers, how high each is, and how long its runs are together.
    pub fn flight_of(&self, st: &Stair, rise: f64) -> (u32, f64, f64) {
        // A stair drawn by hand has the risers drawn, its length from each to the next.
        if !st.sketch.is_empty() {
            let n = u32::try_from(st.sketch.len()).unwrap_or(u32::MAX);
            let length: f64 = st.sketch.windows(2).map(|w| w.first().zip(w.get(1)).map_or(0.0, |(a, b)| a.mid().dist(b.mid()))).sum();
            return (n, rise / f64::from(n), length);
        }
        // Not a number, or less than one, is none.
        let n = (rise / st.riser - 1e-9).ceil().clamp(0.0, 1e6) as u32;
        let each = if n > 0 { rise / f64::from(n) } else { 0.0 };
        let runs = u32::try_from(st.landings.len()).unwrap_or(u32::MAX).saturating_add(1);
        // A spiral's length is its middle line's.
        if let Some(sp) = st.spiral {
            let treads = f64::from(n.saturating_sub(1));
            let length = if sp.sweep > 0.0 { sp.radius.abs() * sp.sweep.to_radians() } else { treads * st.tread };
            return (n, each, length);
        }
        let wound = st.landings.iter().fold(0u32, |a, l| a.saturating_add(l.wound()).saturating_add(l.balance.saturating_mul(2)));
        (n, each, f64::from(n.saturating_sub(runs).saturating_sub(wound)) * st.tread)
    }

    /// A roof's outline in plan: its footprint, or the rectangle its extrusion sweeps, counter-clockwise.
    pub fn roof_outline(&self, r: &Roof) -> Vec<P2> {
        match &r.extrusion {
            Some(x) => {
                let (o, u) = (x.line[0], (x.line[1] - x.line[0]).unit());
                let (a0, a1) = (x.profile.first().map_or(0.0, |p| p.0), x.profile.last().map_or(0.0, |p| p.0));
                ccw(&[(a0, x.from), (a1, x.from), (a1, x.to), (a0, x.to)].map(|(a, c)| o + u * a + u.perp() * c))
            }
            None => ccw(&r.boundary),
        }
    }

    /// How far a roof's top lies over its underside where that's in `plane`: its type's thickness, square to the plane; a
    /// shaped roof's, plumb, so its planes meet underneath as they do on top.
    pub fn roof_rise(&self, r: &Roof, plane: &walls::Plane) -> f64 {
        let thickness = self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
        if r.shape.is_empty() { thickness * plane.g.dot(plane.g).sqrt().hypot(1.0) } else { thickness }
    }

    /// A flat roof's top as shape editing sees it: a floor over its footprint, its courtyards and openings as openings, at
    /// its top (its type's thickness over its base), with its shape. Its points' heights, picks, labels and checks are then
    /// a floor's; `roof_faces` lays its underside the thickness below.
    pub fn roof_as_floor(&self, r: &Roof) -> Floor {
        Floor {
            hardscape: None,
            imported: None,
            type_name: String::new(),
            level: r.level,
            boundary: ccw(&r.boundary),
            openings: r.courtyards.iter().chain(&r.openings).cloned().collect(),
            offset: r.offset + self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness),
            slope: 0.0,
            arrow: None,
            structural: false,
            exterior: false,
            pattern_origin: P2::default(),
            pattern_angle: 0.0,
            sketch: Vec::new(),
            shape: r.shape.clone(),
            framing: None,
            framing_angle: None,
            framing_edits: Vec::new(),
            params: BTreeMap::new(),
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
        }
    }

    /// A toposolid's top as shape editing sees it: a floor over its boundary, at its flat top (its level plus `offset`), with
    /// its shape. Its points' heights, picks, labels and checks are then a floor's; `toposolid_solid` lays its bottom its
    /// thickness under.
    pub fn toposolid_as_floor(&self, t: &Toposolid) -> Floor {
        Floor {
            hardscape: None,
            imported: None,
            type_name: String::new(),
            level: t.level,
            boundary: ccw(&t.boundary),
            openings: t.openings.clone(),
            offset: t.offset,
            slope: 0.0,
            arrow: None,
            structural: false,
            exterior: false,
            pattern_origin: P2::default(),
            pattern_angle: 0.0,
            sketch: Vec::new(),
            shape: t.shape.clone(),
            framing: None,
            framing_angle: None,
            framing_edits: Vec::new(),
            params: BTreeMap::new(),
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
        }
    }

    /// Element `id` as shape editing works on it: a floor as it is, a flat roof by footprint as `roof_as_floor` sees it, or
    /// a toposolid as `toposolid_as_floor` sees it. None for anything else, or with why for a roof that can't take a shape.
    pub fn shapeable(&self, id: impl Key) -> Result<Floor, String> {
        match self.elements.get(id) {
            Some(Element::Floor(f)) => Ok(f.clone()),
            Some(Element::Roof(r)) => match r.unshapeable() {
                Some(why) => Err(why.into()),
                None => Ok(self.roof_as_floor(r)),
            },
            Some(Element::Toposolid(t)) if t.host.is_some() => {
                Err("a sub-division follows its toposolid's top, raised by its offset: shape the toposolid it divides".into())
            }
            Some(Element::Toposolid(t)) => Ok(self.toposolid_as_floor(t)),
            Some(Element::Toposurface(_)) => Err(crate::site::toposurface::KEPT.into()),
            _ => Err("only floors, flat roofs and toposolids have shapes".into()),
        }
    }

    /// A roof's slopes. Over its footprint, flat at its base, or each edge but its gables sloping
    /// up from its eaves until the slopes meet (the footprint's straight skeleton), round its
    /// courtyards too; or its extrusion's profile, each stretch swept across. Where it runs into
    /// the roof it joins, it ends at that one's top.
    pub fn roof_faces(&self, r: &Roof) -> Result<Vec<Slope>, String> {
        self.roof_faces_indexed(r).map(|faces| faces.into_iter().map(|(_, face)| face).collect())
    }

    /// A pitched footprint's faces with the source edge that defines each plane. The index follows
    /// `Roof::edges`, including courtyards, regardless of winding; joined pieces keep the same owner.
    /// Flat, shaped and extrusion roofs have no slope-defining footprint edge.
    pub fn roof_faces_by_edge(&self, r: &Roof) -> Result<Vec<(usize, Slope)>, String> {
        self.roof_faces_indexed(r).map(|faces| faces.into_iter().filter_map(|(edge, face)| edge.map(|edge| (edge, face))).collect())
    }

    fn roof_faces_indexed(&self, r: &Roof) -> Result<Vec<(Option<usize>, Slope)>, String> {
        #[cfg(model_provider)]
        if let Some(faces) = crate::framing::provider::roof_faces(self, r)? {
            return Ok(faces);
        }
        let base = self.elevation(r.level) + r.offset;
        let faces = match &r.extrusion {
            Some(x) => {
                let (o, u) = (x.line[0], (x.line[1] - x.line[0]).unit());
                x.profile
                    .windows(2)
                    .filter_map(|w| match *w {
                        [a, b] if b.0 > a.0 => {
                            let k = (b.1 - a.1) / (b.0 - a.0);
                            let plane = walls::Plane { z: base + a.1 - k * (a.0 + o.dot(u)), g: u * k };
                            let ring = [(a.0, x.from), (b.0, x.from), (b.0, x.to), (a.0, x.to)].map(|(s, c)| o + u * s + u.perp() * c);
                            Some((None, (vec![ring.to_vec()], plane)))
                        }
                        _ => None,
                    })
                    .collect()
            }
            // A shaped one's top in planes (as a floor's, through `roof_as_floor`), its underside its thickness below.
            None if r.slope == 0.0
                && !r.shape.is_empty()
                && let Ok(planes) = self.shape_planes(&self.roof_as_floor(r)) =>
            {
                let thickness = self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
                planes.into_iter().map(|(loops, plane)| (None, (loops, walls::Plane { z: plane.z - thickness, ..plane }))).collect()
            }
            None if r.slope == 0.0 => {
                let courtyards = r.courtyards.iter().map(|c| ccw(c).into_iter().rev().collect());
                vec![(None, (std::iter::once(ccw(&r.boundary)).chain(courtyards).collect(), walls::Plane::flat(base)))]
            }
            None => {
                let Footprint { rings, numbers, tans, speeds, plates, .. } = self.roof_footprint_skeleton(r)?;
                let eave = self.roof_eave_height(r);
                // Each eave at its own height: an edge raised over the lowest is its plane over that edge moved out at the
                // lowest, by its raise over its slope. One skeleton over the moved footprint, each face cut back to the
                // footprint itself. All at one height, the footprint itself.
                let low = Self::lowest_plate(&plates, &speeds);
                let outs = Self::plate_outs(&plates, &tans, &speeds);
                let moved = outs.iter().any(|o| o.abs() > 1e-9);
                let skeleton = if moved {
                    Self::skeleton_over_moved(&rings, &outs, &speeds).map_err(|e| match e {
                        Moved::InLine(a, b) => {
                            let (a, b) = (numbers.get(a).copied().unwrap_or(a), numbers.get(b).copied().unwrap_or(b));
                            let (a, b) = (a.min(b), a.max(b));
                            format!(
                                "edges {a} and {b} run in one line, so their eaves can't sit at different heights: give them the same \
                                 `plate_offsets` value, or put a corner between them"
                            )
                        }
                        Moved::Folds => {
                            let mut raised: Vec<usize> =
                                numbers.iter().zip(&plates).filter(|(_, d)| **d > low + 1e-9).map(|(k, _)| *k).collect();
                            raised.sort_unstable();
                            let list = raised.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", ");
                            let edges = if raised.len() == 1 { "edge" } else { "edges" };
                            format!(
                                "its `plate_offsets` raise {edges} {list} so far that the footprint folds over itself: make \
                                 the offset beside a short edge smaller"
                            )
                        }
                    })?
                } else {
                    crate::skeleton::faces(&rings, &speeds)?
                };
                let footprint: Vec<Vec<P2>> =
                    if moved { solid(&rings, &[]).into_iter().flat_map(|p| walls::convex_pieces(&p)).collect() } else { Vec::new() };
                rings
                    .iter()
                    .flat_map(|ring| geom::ring_edges(ring))
                    .zip(skeleton)
                    .zip(tans.iter().zip(&plates))
                    .zip(numbers)
                    .flat_map(|((((a, b), face), (tan, plate)), edge)| {
                        let inward = (b - a).unit().perp();
                        let plane = walls::Plane { z: eave + plate - tan * a.dot(inward), g: inward * *tan };
                        let loops: Vec<Vec<P2>> = face.into_iter().map(|l| l.into_iter().map(|(p, _)| p).collect()).collect();
                        if !loops.first().is_some_and(|l| l.len() >= 3) {
                            return Vec::new();
                        }
                        if !moved {
                            return vec![(Some(edge), (loops, plane))];
                        }
                        // Cut to the footprint piece by piece, and those pieces joined into the face again: no line lies between
                        // them.
                        let pieces: Vec<Vec<P2>> = solid(&loops, &[])
                            .into_iter()
                            .flat_map(|part| footprint.iter().filter_map(move |piece| walls::split(part.clone(), piece).0))
                            .filter(|p| p.len() >= 3 && geom::area(p).abs() > 1.0)
                            .collect();
                        geom::joined(&pieces)
                            .unwrap_or_else(|| pieces.into_iter().map(|p| vec![p]).collect())
                            .into_iter()
                            .map(|loops| (Some(edge), (loops, plane)))
                            .collect()
                    })
                    .collect()
            }
        };
        let Some(h) = r.join else { return Ok(faces) };
        let host = match self.elements.get(h) {
            Some(Element::Roof(host)) if host.join.is_none() => host,
            _ => return Err(format!("it joins element {h}, which isn't a roof that joins none")),
        };
        // Over the roof it joins, only where its top is over that one's.
        let tops: Vec<(Vec<P2>, walls::Plane)> = self
            .roof_pieces(host)?
            .into_iter()
            .flat_map(|(ring, p)| {
                let top = walls::Plane { z: p.z + self.roof_rise(host, &p), ..p };
                walls::convex_pieces(&ring).into_iter().map(move |c| (c, top))
            })
            .collect();
        Ok(faces
            .into_iter()
            .flat_map(|(edge, (loops, plane))| {
                let mine = walls::Plane { z: plane.z + self.roof_rise(r, &plane), ..plane };
                let mut kept = Vec::new();
                let mut rest = solid(&loops, &[]);
                for (piece, top) in &tops {
                    let mut out = Vec::new();
                    for part in rest {
                        let (inside, outside) = walls::split(part, piece);
                        kept.extend(
                            inside.map(|p| geom::clip(&p, |q| mine.at(q) - top.at(q))).filter(|p| p.len() >= 3 && geom::area(p) > 1.0),
                        );
                        out.extend(outside);
                    }
                    rest = out;
                }
                kept.extend(rest);
                // Cut by the other roof's pieces, and what is kept of it joined into the face again: no line lies between them.
                let whole = geom::joined(&kept).unwrap_or_else(|| kept.into_iter().map(|k| vec![k]).collect());
                whole.into_iter().map(move |loops| (edge, (loops, plane)))
            })
            .collect())
    }

    /// The height of edge `edge`'s eave (numbered as `gables` numbers them): the roof's eave datum, its plate offset over
    /// it (`Roof::plate_offsets`). What a fascia or a gutter on that eave hangs from.
    /// An edge left upright (a gable) has no eave and takes no plate offset: its value is the datum, as its faces are built.
    pub fn eave_height(&self, r: &Roof, edge: usize) -> f64 {
        // Every eave at the datum: nothing to work out.
        if r.rafter_or_truss.is_none() && r.plate_offsets.iter().all(|d| *d == 0.0) {
            return self.roof_eave_height(r);
        }
        let built = self.roof_footprint_skeleton(r).ok().and_then(|f| f.numbers.iter().position(|k| *k == edge).map(|j| f.plates[j]));
        self.roof_eave_height(r) + built.unwrap_or_else(|| r.plate_offsets.get(edge).copied().unwrap_or(0.0))
    }

    /// Where each edge of a pitched footprint has its eave, numbered as `gables` numbers them: from and to on the edge, the way
    /// it is given. The whole edge where the eaves are all at one height. Where they aren't, only as far as its own slope comes
    /// down to it: a lower slope beside a raised eave runs on round the corner under its end. None for an edge its slope
    /// doesn't reach at all.
    pub(crate) fn eave_extents(&self, r: &Roof) -> Vec<Option<(P2, P2)>> {
        let whole: Vec<Option<(P2, P2)>> = r.edges().map(Some).collect();
        if r.extrusion.is_some() || r.slope == 0.0 {
            return whole;
        }
        // Every eave at the datum: nothing to work out.
        if r.rafter_or_truss.is_none() && r.plate_offsets.iter().all(|d| *d == 0.0) {
            return whole;
        }
        let up = self.roof_uprights(r).unwrap_or_default();
        let Ok(built) = self.roof_footprint_skeleton(r) else { return whole };
        let mut heights = built.plates.iter().zip(&built.speeds).filter(|(_, v)| **v > 0.0).map(|(d, _)| *d);
        let first = heights.next().unwrap_or(0.0);
        if heights.all(|h| (h - first).abs() < 1e-9) {
            return whole;
        }
        let Ok(faces) = self.roof_faces_by_edge(r) else { return whole };
        whole
            .into_iter()
            .enumerate()
            .map(|(k, edge)| {
                let (a, b) = edge?;
                if up.get(k) == Some(&true) {
                    return Some((a, b));
                }
                let (along, long) = ((b - a).unit(), a.dist(b));
                // The stretches of its face's outline that lie on it, first to last.
                let (from, to) = faces
                    .iter()
                    .filter(|(i, _)| *i == k)
                    .flat_map(|(_, (loops, _))| loops.iter().flat_map(|l| geom::ring_edges(l)))
                    .filter(|(p, q)| (*p - a).cross(along).abs() < TOL && (*q - a).cross(along).abs() < TOL)
                    .map(|(p, q)| ((p - a).dot(along).clamp(0.0, long), (q - a).dot(along).clamp(0.0, long)))
                    .filter(|(p, q)| (p - q).abs() > TOL)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (p, q)| (lo.min(p).min(q), hi.max(p).max(q)));
                // Its corners as they are given, where it reaches them.
                let at = |s: f64| {
                    if s <= TOL {
                        a
                    } else if s >= long - TOL {
                        b
                    } else {
                        a + along * s
                    }
                };
                (to - from > TOL).then(|| (at(from), at(to)))
            })
            .collect()
    }

    /// How far edge `edge`'s eave lies over the roof's eave datum as its faces are built: its plate offset (`plate_offsets`),
    /// and where it bears on a wall (`bearing`, from [`Model::roof_bearings`]), its slope (tan `tan`) brought down from the
    /// plate height at that wall's face to the eave; none where it's upright (`up`, as `roof_uprights` gives it). The one
    /// rule `eave_height` and the roof's faces share, through `roof_footprint_skeleton`.
    fn edge_plate(r: &Roof, up: &[bool], edge: usize, tan: f64, bearing: Option<f64>) -> f64 {
        if up.get(edge) == Some(&true) {
            return 0.0;
        }
        let plate = r.plate_offsets.get(edge).copied().unwrap_or(0.0);
        match bearing {
            // The datum is the plate height less the overhang's drop at the roof's slope; the eave is the plate height less
            // the run in to the bearing face at its own.
            Some(run) => plate + r.overhang * r.slope.to_radians().tan() - run * tan,
            None => plate,
        }
    }

    /// Where edge `edge` (numbered as `gables` numbers them) bears on a wall, as [`Model::roof_bearings`] says.
    pub fn roof_bearing(&self, r: &Roof, edge: usize) -> Option<f64> {
        self.roof_bearings(r).get(edge).copied().flatten()
    }

    /// Whether the roof's Rafter or Truss bearings were left out because the eaves they'd move can't be built (two in one
    /// line at different heights, or a footprint folding over itself): its eaves are at the datum.
    pub fn roof_bearings_held(&self, r: &Roof) -> bool {
        self.roof_footprint_skeleton(r).is_ok_and(|f| f.held)
    }

    /// Where each edge of the footprint (numbered as `gables` numbers them) bears on a wall, as Revit's Rafter or Truss
    /// says: how far in from the eave, mm, the face the roof's plate height is at lies. That face is the wall's inside
    /// (rafter) or outside (truss) face, of its core where the edge's sketch line was picked on the core, else of its
    /// finish. None where the roof says neither, the edge's sketch line isn't picked (or no longer lies on its face), or the
    /// face isn't straight and along the edge: the eave datum then holds. Each picked line's faces are found once.
    pub fn roof_bearings(&self, r: &Roof) -> Vec<Option<f64>> {
        let n = r.edges().count();
        let Some(how) = r.rafter_or_truss else { return vec![None; n] };
        // Each straight picked line still on its face, with its wall's two faces of the kind it was picked on.
        // A line's ends, and its wall's outside-or-inside faces' ends.
        type Bearer = (P2, P2, [(P2, P2); 2]);
        let lines: Vec<Bearer> = r
            .sketch
            .iter()
            .filter_map(|l| {
                let p = l.picked?;
                if l.curve.kind() != "line" || !crate::pick_walls::lies_on_face(self, &p, &l.curve) {
                    return None;
                }
                let wall = self.elements.id(p.wall)?;
                let core = p.face.is_core();
                let mut faces = [(P2(0.0, 0.0), P2(0.0, 0.0)); 2];
                for (k, face) in [crate::walls::Face::ExteriorFinish, crate::walls::Face::InteriorFinish].into_iter().enumerate() {
                    let line = crate::walls::face_line_plan(self, wall, face.with_core(core), 0.0)?;
                    if line.kind() != "line" {
                        return None;
                    }
                    faces[k] = (line.start(), line.end());
                }
                Some((l.start(), l.end(), faces))
            })
            .collect();
        if lines.is_empty() {
            return vec![None; n];
        }
        let outline = r.boundary.len();
        let mut rings = std::iter::once(&r.boundary).chain(&r.courtyards);
        let mut ring = rings.next();
        let mut first = 0;
        let mut out = Vec::with_capacity(n);
        for (k, (a, b)) in r.edges().enumerate() {
            while let Some(g) = ring
                && k >= first + g.len()
            {
                first += g.len();
                ring = rings.next();
            }
            let along = (b - a).unit();
            // The roof to the left of an outline run counter-clockwise, and to the right of a courtyard's run so.
            let left = ring.is_some_and(|g| (geom::area(g) > 0.0) == (k < outline));
            let inward = if left { along.perp() } else { along.perp() * -1.0 };
            let length = a.dist(b);
            let beside = |p: P2, q: P2, at: Option<f64>| {
                let parallel = (q - p).unit().cross(along).abs() < 1e-6;
                let (dp, dq) = ((p - a).dot(inward), (q - a).dot(inward));
                let level = (dp - dq).abs() <= 0.5 && at.is_none_or(|d| (dp - d).abs() <= 0.5);
                let (u, v) = ((p - a).dot(along), (q - a).dot(along));
                let overlaps = u.max(v) > 0.0 && u.min(v) < length;
                (parallel && level && overlaps).then_some(dp)
            };
            let run = along.is_finite().then_some(()).and_then(|()| {
                // The sketch line this edge was made from: along it, the overhang in from it.
                let (_, _, faces) = lines.iter().find(|(p, q, _)| beside(*p, *q, Some(r.overhang)).is_some())?;
                let d0 = beside(faces[0].0, faces[0].1, None)?;
                let d1 = beside(faces[1].0, faces[1].1, None)?;
                let run = match how {
                    RafterOrTruss::Rafter => d0.max(d1),
                    RafterOrTruss::Truss => d0.min(d1),
                };
                (run.is_finite() && run.abs() <= MAX_COORD).then_some(run)
            });
            out.push(run);
        }
        out
    }

    /// A footprint roof's shared eave datum, including its overhang. Explicit edge pitches
    /// change the planes' gradients, not this datum; changing the default can move them vertically. One edge's eave lies
    /// its plate offset over it ([`Model::eave_height`]).
    pub fn roof_eave_height(&self, r: &Roof) -> f64 {
        self.elevation(r.level) + r.offset - r.overhang * r.slope.to_radians().tan()
    }

    /// A pitched footprint's rings as its skeleton takes them, and each edge's number, slope and speed. Its outline
    /// counter-clockwise and its courtyards clockwise, the roof to the left of every edge; its edges left upright, counted
    /// the other way round on a ring turned round.
    fn roof_footprint_skeleton(&self, r: &Roof) -> Result<Footprint, String> {
        let up = self.roof_uprights(r)?;
        let own = r.edge_slopes();
        // Each edge's number as the footprint gives it, and how steeply it rises: tan of its slope.
        let (mut rings, mut numbers) = (Vec::new(), Vec::new());
        for (k, given) in std::iter::once(&r.boundary).chain(&r.courtyards).enumerate() {
            let (n, first) = (given.len(), numbers.len());
            let turn = (geom::area(given) < 0.0) == (k == 0);
            rings.push(if turn { given.iter().rev().copied().collect() } else { given.clone() });
            numbers.extend((0..n).map(|i| first + if turn { (2 * n - 2 - i) % n } else { i }));
        }
        if !(3..=MAX_ROOF_POINTS).contains(&numbers.len()) {
            let n = numbers.len();
            return Err(format!("a pitched roof's footprint has 3 to {MAX_ROOF_POINTS} points, courtyards and all, not {n}"));
        }
        let tans: Vec<f64> = numbers.iter().map(|k| own.get(*k).copied().unwrap_or(r.slope).to_radians().tan()).collect();
        // An edge moves in as fast as its slope is shallow, run over rise, scaled so the shallowest is 1: each moves as far
        // as it takes to rise as high as the others, and the eaves are level. Edges all at the roof's slope move at 1.
        let runs: Vec<f64> = tans.iter().map(|t| 1.0 / t).collect();
        let peak = runs.iter().copied().fold(0.0, f64::max);
        let alike = r.slopes.iter().all(|s| *s <= 0.0);
        if !alike && !(peak.is_finite() && peak > 0.0) {
            return Err("a slope of an edge is too shallow to work out where the slopes meet".into());
        }
        let speeds: Vec<f64> = numbers
            .iter()
            .zip(&runs)
            .map(|(k, run)| {
                if up.get(*k) == Some(&true) {
                    0.0
                } else if alike {
                    1.0
                } else {
                    run / peak
                }
            })
            .collect();
        let bearings = self.roof_bearings(r);
        let plain: Vec<f64> = numbers.iter().zip(&tans).map(|(k, tan)| Self::edge_plate(r, &up, *k, *tan, None)).collect();
        let plates: Vec<f64> =
            numbers.iter().zip(&tans).map(|(k, tan)| Self::edge_plate(r, &up, *k, *tan, bearings.get(*k).copied().flatten())).collect();
        // Bearings the user didn't type as offsets mustn't refuse an edit (a wall's type, a move): where the eaves they
        // move can't be built, they are left out, and `elements` says so; the plate offsets alone are then what's typed.
        let held = plates != plain && Self::skeleton_over_moved(&rings, &Self::plate_outs(&plates, &tans, &speeds), &speeds).is_err();
        let plates = if held { plain } else { plates };
        Ok(Footprint { rings, numbers, tans, speeds, plates, held })
    }

    /// A pitched footprint roof's top where its faces aren't all one plumb thickness, in convex pieces each on its plane: as
    /// its undersides meet where its skeleton's lines are, its tops meet where they cross, a skeleton of their own (issue 918).
    /// Each face's top is its underside raised by its rise (`roof_rise`), which is its underside's plane over the eave line
    /// moved out by rise over slope: the tops are a roof of the same slopes over the footprint with each edge moved out so.
    /// None where they all rise alike (their tops meet over their undersides' lines), for any other roof, and where the
    /// moved footprint has no skeleton: its faces are then cut plumb, as before.
    pub(crate) fn roof_tops(&self, r: &Roof) -> Option<Vec<(Vec<P2>, walls::Plane)>> {
        if r.extrusion.is_some() || r.slope == 0.0 || !r.shape.is_empty() {
            return None;
        }
        let Footprint { rings, tans, speeds, plates, .. } = self.roof_footprint_skeleton(r).ok()?;
        let thickness = self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
        // How far out each edge moves: its rise over its slope; an upright one, none.
        let rises: Vec<f64> = tans.iter().map(|t| thickness * t.hypot(1.0)).collect();
        let sloped = || rises.iter().zip(&speeds).filter(|(_, v)| **v > 0.0).map(|(d, _)| *d);
        let (lo, hi) = sloped().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
        let spread = hi - lo;
        if spread.is_nan() || spread <= 1e-9 || tans.iter().zip(&speeds).any(|(t, v)| *v > 0.0 && (!t.is_finite() || *t <= 1e-9)) {
            return None;
        }
        // Each edge out by its rise over its slope, and by its eave's raise over the lowest (`plates`, as `roof_faces`).
        let low = plates.iter().zip(&speeds).filter(|(_, v)| **v > 0.0).map(|(d, _)| *d).fold(f64::INFINITY, f64::min);
        let outs: Vec<f64> = rises
            .iter()
            .zip(&plates)
            .zip(&tans)
            .zip(&speeds)
            .map(|(((d, plate), t), v)| if *v > 0.0 { (d + plate - low) / t } else { 0.0 })
            .collect();
        let faces = Self::skeleton_over_moved(&rings, &outs, &speeds).ok()?;
        let eave = self.roof_eave_height(r);
        let edges = rings.iter().flat_map(|ring| geom::ring_edges(ring));
        Some(
            edges
                .zip(faces)
                .zip(tans.iter().zip(&rises).zip(&plates))
                .flat_map(|(((a, b), face), ((tan, rise), plate))| {
                    let inward = (b - a).unit().perp();
                    let top = walls::Plane { z: eave + plate - tan * a.dot(inward) + rise, g: inward * *tan };
                    let loops: Vec<Vec<P2>> = face.into_iter().map(|l| l.into_iter().map(|(p, _)| p).collect()).collect();
                    let pieces = if loops.first().is_some_and(|l| l.len() >= 3) { solid(&loops, &[]) } else { Vec::new() };
                    pieces.into_iter().flat_map(|p| walls::convex_pieces(&p)).map(move |p| (p, top))
                })
                .collect(),
        )
    }

    /// The lowest eave's plate (`Footprint::plates`) of the sloped edges (`speeds` over 0).
    fn lowest_plate(plates: &[f64], speeds: &[f64]) -> f64 {
        plates.iter().zip(speeds).filter(|(_, v)| **v > 0.0).map(|(d, _)| *d).fold(f64::INFINITY, f64::min)
    }

    /// How far each edge moves out for its eave to stand `plates` over the lowest: its raise over its slope (tan `tans`).
    fn plate_outs(plates: &[f64], tans: &[f64], speeds: &[f64]) -> Vec<f64> {
        let low = Self::lowest_plate(plates, speeds);
        plates.iter().zip(tans).zip(speeds).map(|((d, t), v)| if *v > 0.0 && *t > 1e-9 { (d - low) / t } else { 0.0 }).collect()
    }

    /// The straight skeleton (`skeleton::faces`, at `speeds`) of `rings` with each edge moved out by its own distance (`outs`,
    /// edge by edge round the rings in turn), each corner where its two edges' moved lines cross: what a roof's tops
    /// (`roof_tops`) and its undersides over eaves at their own heights (`roof_faces`) are faces of. None where two edges in
    /// line move apart (`Moved::InLine`, the two edges' places round the rings), or the moved rings fold over themselves
    /// (`moved_rings_hold`), which the skeleton wouldn't see, or have no skeleton (`Moved::Folds`).
    fn skeleton_over_moved(rings: &[Vec<P2>], outs: &[f64], speeds: &[f64]) -> Result<Vec<Vec<crate::skeleton::Face>>, Moved> {
        let (mut moved, mut first) = (Vec::with_capacity(rings.len()), 0);
        for ring in rings {
            let n = ring.len();
            let line = |i: usize| {
                let (a, b) = (ring[i % n], ring[(i + 1) % n]);
                let out = outs.get(first + i % n).copied().unwrap_or(0.0);
                (a - (b - a).unit().perp() * out, (b - a).unit(), out)
            };
            let mut points = Vec::with_capacity(n);
            for i in 0..n {
                // Corner `i` where the lines of the edges either side of it, each moved out, cross.
                let ((a, u, s), (b, w, t)) = (line(i + n - 1), line(i));
                let across = u.cross(w);
                if across.abs() < 1e-9 {
                    // Edges in line: only alike can they go on in one line.
                    if (s - t).abs() > 1e-9 {
                        return Err(Moved::InLine(first + (i + n - 1) % n, first + i % n));
                    }
                    points.push(b);
                } else {
                    points.push(a + u * ((b - a).cross(w) / across));
                }
            }
            moved.push(points);
            first += n;
        }
        if !Self::moved_rings_hold(rings, &moved) {
            return Err(Moved::Folds);
        }
        crate::skeleton::faces(&moved, speeds).map_err(|_| Moved::Folds)
    }

    /// Whether rings moved out (`roof_tops`) are still what they were: each finite, wound as it was, every edge still
    /// running the way it ran (an edge turned round is a fold: the edges either side of it overlap), and crossing neither
    /// itself nor another.
    fn moved_rings_hold(rings: &[Vec<P2>], moved: &[Vec<P2>]) -> bool {
        let finite = moved.iter().flatten().all(|p| p.0.is_finite() && p.1.is_finite());
        let wound = rings.iter().zip(moved).all(|(a, b)| geom::area(a).signum() == geom::area(b).signum() && geom::area(b).abs() > 1.0);
        let onward = rings
            .iter()
            .zip(moved)
            .all(|(a, b)| geom::ring_edges(a).zip(geom::ring_edges(b)).all(|((p, q), (u, v))| (q - p).dot(v - u) > 1e-9));
        if !finite || !wound || !onward {
            return false;
        }
        // Every edge, with its ring and its place round it; two edges that share a corner can't cross properly.
        let edges: Vec<(usize, usize, usize, P2, P2)> = moved
            .iter()
            .enumerate()
            .flat_map(|(k, ring)| geom::ring_edges(ring).enumerate().map(move |(i, (a, b))| (k, i, ring.len(), a, b)))
            .collect();
        edges.iter().enumerate().all(|(x, &(k, i, n, a, b))| {
            edges.iter().skip(x + 1).all(|&(l, j, _, c, d)| {
                let neighbours = k == l && (j == i + 1 || (i == 0 && j + 1 == n));
                neighbours || geom::crossing(a, b, c, d).is_none()
            })
        })
    }

    pub fn roof_pitch_summary(&self, r: &Roof) -> Result<RoofPitchSummary, String> {
        if r.extrusion.is_some() {
            return Err("an extrusion roof's pitch comes from its profile".into());
        }
        if r.slope == 0.0 {
            return Ok(RoofPitchSummary { common: Some(0.0), individual: false });
        }
        let up = self.roof_uprights(r)?;
        let pitches = r.edge_slopes();
        let defining: Vec<_> = pitches.iter().enumerate().filter(|(i, _)| up.get(*i) == Some(&false)).collect();
        let common = defining.first().map(|(_, p)| **p).filter(|p| defining.iter().all(|(_, s)| (*p - **s).abs() < 1e-9));
        let individual = defining.iter().any(|(i, _)| r.slopes.get(*i).is_some_and(|p| *p > 0.0));
        Ok(RoofPitchSummary { common, individual })
    }

    /// The same candidate the inspector previews and `modify` applies. Inherit markers and
    /// upright edges keep their values; choosing all changes explicit defining pitches too.
    /// Zero keeps the existing flat-roof rule: edge pitches are retained, unused.
    pub fn roof_with_pitch(&self, r: &Roof, pitch: f64, all: bool) -> Result<Roof, String> {
        let mut next = r.clone();
        next.slope = pitch;
        if all && pitch > 0.0 {
            let up = self.roof_uprights(r)?;
            for (i, own) in next.slopes.iter_mut().enumerate() {
                if *own > 0.0 && up.get(i) == Some(&false) {
                    *own = pitch;
                }
            }
        }
        Ok(next)
    }

    /// Which edges of a roof's footprint stand upright, gable ends, numbered as `gables` numbers
    /// them: those in `gables`, and with `gable`, a rectangle's two short ends.
    pub fn roof_uprights(&self, r: &Roof) -> Result<Vec<bool>, String> {
        let n = r.edges().count();
        let mut up = vec![false; n];
        for &g in &r.gables {
            *up.get_mut(g).ok_or_else(|| format!("gable edge {g} isn't one of its {n} edges (0 to {})", n.saturating_sub(1)))? = true;
        }
        if r.gable {
            let square = |a: P2, b: P2, c: P2| (b - a).unit().dot((c - b).unit()).abs() < 1e-6;
            let ends = match geom::corners(&ccw(&r.boundary)).as_slice() {
                &[a, b, c, d] if square(a, b, c) && square(b, c, d) && square(c, d, a) => {
                    if a.dist(b) >= b.dist(c) {
                        [(b, c), (d, a)]
                    } else {
                        [(a, b), (c, d)]
                    }
                }
                _ => return Err("`gable` leaves a rectangle's ends upright; over any other footprint, name the edges in `gables`".into()),
            };
            for (u, (p, q)) in up.iter_mut().zip(geom::ring_edges(&r.boundary)) {
                *u |= ends.iter().any(|(a, b)| geom::dist_to_segment(p, *a, *b) < TOL && geom::dist_to_segment(q, *a, *b) < TOL);
            }
        }
        Ok(up)
    }

    /// The roof a plan of `level` shows over `p`, on it or on the level above: of two, the higher.
    pub fn roof_at(&self, level: impl Key, p: P2) -> Option<Id> {
        let above = self.level_above(level);
        let shown = |id: &Id| matches!(self.elements.get(id), Some(Element::Roof(r)) if self.same(r.level, level) || above.is_some_and(|a| self.same(r.level, a)));
        crate::view3d::tops_at(self, p).into_iter().filter(|(id, _)| shown(id)).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
    }

    /// Why roof `id` can't run into roof `host` (its `join`: it ends where it meets that one's top), if it can't.
    /// `Apart` is advice for a front end: `modify` takes a `join` of two roofs that don't overlap yet.
    pub fn roof_join_refusal(&self, id: Id, host: Id) -> Option<RoofJoinRefusal> {
        let (Some(Element::Roof(r)), Some(Element::Roof(h))) = (self.elements.get(id), self.elements.get(host)) else {
            return Some(RoofJoinRefusal::NotARoof);
        };
        if id == host {
            return Some(RoofJoinRefusal::Itself);
        }
        if h.join.is_some() {
            return Some(RoofJoinRefusal::HostJoined);
        }
        if !self.roofs_joined_to(id).is_empty() {
            return Some(RoofJoinRefusal::HasJoined);
        }
        let hosts = walls::convex_pieces(&self.roof_outline(h));
        let over =
            walls::convex_pieces(&self.roof_outline(r)).into_iter().any(|a| hosts.iter().any(|b| walls::split(a.clone(), b).0.is_some()));
        (!over).then_some(RoofJoinRefusal::Apart)
    }

    /// The roofs that run into roof `id`.
    pub fn roofs_joined_to(&self, id: Id) -> Vec<Id> {
        let host = self.guid(id);
        self.elements.iter().filter(|(_, e)| matches!(e, Element::Roof(o) if o.join == Some(host))).map(|(id, _)| *id).collect()
    }

    /// The roof under plan point `p`, highest first, that roof `id` can run into, of those a plan of `level` shows.
    pub fn roof_to_join_at(&self, level: impl Key, p: P2, id: Id) -> Option<Id> {
        let above = self.level_above(level);
        let shown = |id: &Id| matches!(self.elements.get(id), Some(Element::Roof(r)) if self.same(r.level, level) || above.is_some_and(|a| self.same(r.level, a)));
        crate::view3d::tops_at(self, p)
            .into_iter()
            .filter(|(host, _)| shown(host) && self.roof_join_refusal(id, *host).is_none())
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// The footprint edge nearest `p`, within `within` mm, of the roofs a plan of `level` shows:
    /// the roof's and the edge's numbers.
    pub fn roof_edge(&self, level: impl Key, p: P2, within: f64) -> Option<(Id, usize)> {
        self.elements
            .iter()
            .filter_map(|(&id, e)| match e {
                Element::Roof(r)
                    if r.extrusion.is_none()
                        && (self.same(r.level, level) || self.level_above(level).is_some_and(|a| self.same(r.level, a))) =>
                {
                    Some((id, r))
                }
                _ => None,
            })
            .flat_map(|(id, r)| r.edges().enumerate().map(move |(i, (a, b))| (geom::dist_to_segment(p, a, b), id, i)))
            .filter(|(d, ..)| *d <= within)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id, i)| (id, i))
    }

    /// A roof's slabs: each piece's underside in space, and how far its top lies over it (at most, over a level underside).
    pub fn roof_slabs(&self, r: &Roof) -> Vec<(Vec<[f64; 3]>, f64)> {
        self.roof_layer_prisms(r)
            .into_iter()
            .map(|(ring, bottom, top)| {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                (bottom.lift(&ring), rise)
            })
            .collect()
    }

    /// A roof's slabs as prisms, as built: [`Model::roof_layer_prisms`], their eaves ended as its Rafter Cut says
    /// ([`RafterCut`]). Where a two cut takes from a slope, the piece there is split, each part from the highest of the
    /// slope's underside and the cut's planes up to its top.
    pub fn roof_prisms(&self, r: &Roof) -> Vec<(Vec<P2>, walls::Plane, walls::Plane)> {
        self.roof_prisms_under(r, self.roof_tops(r))
    }

    /// [`Model::roof_prisms`] under `tops`, the roof's top where its slopes are mitred (`roof_tops`, worked out once by a
    /// caller that needs it twice).
    pub(crate) fn roof_prisms_under(
        &self,
        r: &Roof,
        tops: Option<Vec<(Vec<P2>, walls::Plane)>>,
    ) -> Vec<(Vec<P2>, walls::Plane, walls::Plane)> {
        #[cfg(test)]
        ROOF_PRISMS.with(|n| n.set(n.get() + 1));
        let pieces = self.roof_layer_prisms_under(r, tops);
        let cuts = self.roof_eave_cuts(r);
        if cuts.is_empty() {
            return pieces;
        }
        let same = |a: &walls::Plane, b: &walls::Plane| (a.z - b.z).abs() < 1e-6 && (a.g - b.g).length() < 1e-9;
        let mut out = Vec::new();
        for (mut ring, bottom, top) in pieces {
            // The eave it rises from: of two in one line at one height, whose slopes are one plane, the one whose face it is of.
            let mut own = cuts.iter().filter(|c| same(&c.under, &bottom));
            let first = own.next();
            let inside = || {
                let t = walls::convex_pieces(&ring).into_iter().max_by(|a, b| geom::area(a).abs().total_cmp(&geom::area(b).abs()))?;
                Some(t.iter().fold(P2::default(), |c, q| c + *q) * (1.0 / t.len() as f64))
            };
            let cut = match (first, own.next()) {
                (Some(a), Some(b)) => {
                    let at = inside();
                    let of = |c: &&EaveCut| at.is_some_and(|q| c.face.iter().any(|f| geom::contains(f, q)));
                    [a, b].into_iter().chain(own).find(of).or(first)
                }
                _ => first,
            };
            let Some(cut) = cut else {
                out.push((ring, bottom, top));
                continue;
            };
            // Past the end of its eave a raised slope runs on over the lower one beside it: whole there.
            for (at, inward) in &cut.within {
                let side = |q: P2| (q - *at).dot(*inward);
                let past = geom::clip(&ring, |q| -side(q));
                if past.len() >= 3 && geom::area(&past).abs() > 1.0 {
                    out.push((past, bottom, top));
                }
                ring = geom::clip(&ring, side);
            }
            let planes: Vec<walls::Plane> = std::iter::once(bottom).chain(cut.planes.iter().copied()).collect();
            for (i, x) in planes.iter().enumerate() {
                let part = planes
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .fold(ring.clone(), |part, (_, y)| geom::clip(&part, |q| x.at(q) - y.at(q)));
                if part.len() >= 3 && geom::area(&part).abs() > 1.0 {
                    out.push((part, *x, top));
                }
            }
        }
        out
    }

    /// The planes a two cut ends each eave of roof `r` with, by the underside of the slope it rises from: Two Cut - Plumb's
    /// level cut `fascia_depth` under the eave's top; Two Cut - Square's face square to the slope through the eave's top
    /// and its level cut from that face's foot, `fascia_depth` down it. What lies under the highest of them and the
    /// underside is cut away, so a depth past the roof's thickness cuts no more than all of it. None for a plumb cut.
    /// Each only where its eave is ([`EaveCut::within`]): the planes past its line are over the roof's top.
    fn roof_eave_cuts(&self, r: &Roof) -> Vec<EaveCut> {
        if r.rafter_cut.is_plumb() || r.extrusion.is_some() || r.slope == 0.0 || self.roof_under(r).is_some() {
            return Vec::new();
        }
        let Ok(faces) = self.roof_faces_by_edge(r) else { return Vec::new() };
        let edges: Vec<(P2, P2)> = r.edges().collect();
        let d = r.fascia_depth;
        faces
            .into_iter()
            .filter_map(|(i, (loops, p))| {
                let &(a, b) = edges.get(i)?;
                let g = p.g.length();
                if g <= 1e-9 {
                    return None;
                }
                // The eave's top: the underside at the eave, the roof's plumb thickness up.
                let eave = p.at(a) + self.roof_rise(r, &p);
                let flat = walls::Plane::flat;
                let cuts = match r.rafter_cut {
                    RafterCut::TwoCutPlumb => vec![flat(eave - d)],
                    RafterCut::TwoCutSquare => {
                        let (sin, cos) = g.atan().sin_cos();
                        // Falling inward from the eave's top as the slope rises, square to it.
                        let fall = p.g * (-cos / (sin * g));
                        vec![walls::Plane { z: eave - fall.dot(a), g: fall }, flat(eave - d * cos)]
                    }
                    RafterCut::Plumb => return None,
                };
                // Where the slope runs on past its eave's line, beside an inside corner whose other eave is lower, the cut ends at
                // that end of the edge.
                let (along, inward, face) = ((b - a).unit(), p.g.unit(), solid(&loops, &[]));
                let past: Vec<P2> = face.iter().flat_map(|f| geom::clip(f, |q| -(q - a).dot(inward) - TOL)).collect();
                let ends = [(a, along), (b, along * -1.0)];
                let mut within: Vec<(P2, P2)> =
                    ends.into_iter().filter(|(at, on)| past.iter().any(|q| (*q - *at).dot(*on) < -TOL)).collect();
                if !past.is_empty() {
                    within.push((a, inward));
                }
                Some(EaveCut { under: p, planes: cuts, within, face })
            })
            .collect()
    }

    /// A roof's slabs as prisms, its layers running parallel through each: each of its pieces (`roof_pieces`) in plan,
    /// from its underside's plane up to its top's, `roof_rise` over it (under the roof's top where its slopes are mitred,
    /// `roof_tops`); a shaped one's underside level at its base under a variable layer (`roof_under`). Its eaves end plumb
    /// whatever its Rafter Cut: [`Model::roof_prisms`] is it as built.
    pub fn roof_layer_prisms(&self, r: &Roof) -> Vec<(Vec<P2>, walls::Plane, walls::Plane)> {
        self.roof_layer_prisms_under(r, self.roof_tops(r))
    }

    /// [`Model::roof_layer_prisms`] under `tops`.
    pub(crate) fn roof_layer_prisms_under(
        &self,
        r: &Roof,
        tops: Option<Vec<(Vec<P2>, walls::Plane)>>,
    ) -> Vec<(Vec<P2>, walls::Plane, walls::Plane)> {
        let under = self.roof_under(r).map(|(p, _)| p);
        let tops: Vec<_> = tops.unwrap_or_default().into_iter().map(|(p, top)| (geom::ring_box(&p, 1e-6), p, top)).collect();
        let mut out = Vec::new();
        for (ring, p) in self.roof_pieces(r).unwrap_or_default() {
            let own = walls::Plane { z: p.z + self.roof_rise(r, &p), ..p };
            // Faces of different slopes mitred: each piece under the roof's top where it is (`roof_tops`), piece by piece.
            let mut rest = vec![ring];
            for ([x0, y0, x1, y1], piece, top) in &tops {
                if rest.is_empty() {
                    break;
                }
                let mut outside = Vec::new();
                for part in rest {
                    let [a0, b0, a1, b1] = geom::ring_box(&part, 0.0);
                    if a0 > *x1 || b0 > *y1 || a1 < *x0 || b1 < *y0 {
                        outside.push(part);
                        continue;
                    }
                    let (inside, others) = walls::split(part, piece);
                    out.extend(inside.map(|cell| (cell, under.unwrap_or(p), *top)));
                    outside.extend(others);
                }
                rest = outside;
            }
            out.extend(rest.into_iter().map(|ring| (ring, under.unwrap_or(p), own)));
        }
        out
    }

    /// What a wall, a floor, a ceiling or a roof measures, worked out from its geometry, mm² and
    /// mm³: none for anything else, for a wall of no known thickness and for a roof whose faces
    /// can't be found.
    pub fn quantities(&self, id: impl Key) -> Option<Quantities> {
        let id = self.elements.id(id)?;
        match self.elements.get(id)? {
            Element::Wall(w) => self.wall_quantities(id, w),
            Element::Floor(f) => Some(self.floor_quantities(f)),
            Element::Ceiling(c) => Some(self.ceiling_quantities(c)),
            Element::Roof(r) => self.roof_quantities(r),
            _ => None,
        }
    }

    /// [`Quantities::areas`].
    pub fn areas(&self, id: impl Key) -> Option<Areas> {
        self.quantities(id).map(|q| q.areas)
    }

    /// [`Quantities::plan`].
    pub fn plan_area(&self, id: impl Key) -> Option<f64> {
        self.quantities(id).and_then(|q| q.plan)
    }

    /// [`Quantities::volume`].
    pub fn volume(&self, id: impl Key) -> Option<f64> {
        self.quantities(id).map(|q| q.volume)
    }

    /// A wall's areas and net volume: its prisms with and without its openings, their volumes over
    /// its thickness. None where the type is unknown, as no side can be measured from no thickness.
    fn wall_quantities(&self, id: Id, w: &Wall) -> Option<Quantities> {
        let thickness = self.thickness(w);
        if thickness <= 0.0 {
            return None;
        }
        let volume = |openings| walls::prisms(self, id, openings).iter().map(walls::prism_volume).sum::<f64>();
        let (gross, net) = (volume(false), volume(true));
        Some(Quantities { areas: Areas { net: net / thickness, openings: ((gross - net) / thickness).max(0.0) }, plan: None, volume: net })
    }

    /// A floor's net areas and volume: its prisms less its shafts, by its slope, and its plan; its
    /// openings filled for what they take from it.
    fn floor_quantities(&self, f: &Floor) -> Quantities {
        let (mut net, mut plan, mut volume) = (0.0, 0.0, 0.0);
        for (ring, bottom, top) in self.floor_prisms(f) {
            let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
            let pieces = self.less_shafts(&bottom.lift(&ring), rise).0;
            let area: f64 = pieces.iter().map(|p| geom::area(p).abs()).sum();
            plan += area;
            net += area * (1.0 + top.g.dot(top.g)).sqrt();
            volume += pieces
                .iter()
                .map(|p| {
                    let c = geom::centroid(p);
                    geom::area(p).abs() * (top.at(c) - bottom.at(c))
                })
                .sum::<f64>();
        }
        let mut whole = f.clone();
        whole.openings.clear();
        let gross: f64 =
            self.floor_prisms(&whole).into_iter().map(|(ring, _, top)| geom::area(&ring).abs() * (1.0 + top.g.dot(top.g)).sqrt()).sum();
        Quantities { areas: Areas { net, openings: (gross - net).max(0.0) }, plan: Some(plan), volume }
    }

    /// A ceiling's net area and volume: its slabs less its shafts, its thickness over that.
    fn ceiling_quantities(&self, c: &Ceiling) -> Quantities {
        let net: f64 = self
            .ceiling_slabs(c)
            .iter()
            .map(|(face, rise)| self.less_shafts(face, *rise).0.iter().map(|p| geom::area(p).abs()).sum::<f64>())
            .sum();
        let gross = geom::area(&c.boundary).abs();
        let thickness = self.types.ceiling.get(&c.type_name).map_or(0.0, |t| t.thickness);
        Quantities { areas: Areas { net, openings: (gross - net).max(0.0) }, plan: None, volume: net * thickness }
    }

    /// A roof's net areas and volume: its prisms less its shafts, by their slopes, and its plan;
    /// its openings filled for what they take from it. None where its faces can't be found.
    fn roof_quantities(&self, r: &Roof) -> Option<Quantities> {
        self.roof_pieces(r).ok()?;
        // A slope's area by its underside's pitch, a mitred piece's top on its neighbour's (`roof_tops`); a shaped roof's by its
        // top's, its underside level.
        let shaped = self.roof_under(r).is_some();
        let pitch = |bottom: &walls::Plane, top: &walls::Plane| if shaped { top.g } else { bottom.g };
        // Its openings don't move its top.
        let tops = self.roof_tops(r);
        let (mut net, mut plan, mut volume) = (0.0, 0.0, 0.0);
        for (ring, bottom, top) in self.roof_prisms_under(r, tops.clone()) {
            let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
            let pieces = self.less_shafts(&bottom.lift(&ring), rise).0;
            let area: f64 = pieces.iter().map(|p| geom::area(p).abs()).sum();
            plan += area;
            let g = pitch(&bottom, &top);
            net += area * (1.0 + g.dot(g)).sqrt();
            volume += pieces
                .iter()
                .map(|p| {
                    let c = geom::centroid(p);
                    geom::area(p).abs() * (top.at(c) - bottom.at(c))
                })
                .sum::<f64>();
        }
        let mut whole = r.clone();
        whole.openings.clear();
        let gross: f64 = self
            .roof_prisms_under(&whole, tops)
            .into_iter()
            .map(|(ring, bottom, top)| {
                let g = pitch(&bottom, &top);
                geom::area(&ring).abs() * (1.0 + g.dot(g)).sqrt()
            })
            .sum();
        Some(Quantities { areas: Areas { net, openings: (gross - net).max(0.0) }, plan: Some(plan), volume })
    }

    /// A shaped flat roof's underside, level at its base, when its type has a variable layer, and that layer: the layers
    /// over it follow its top, those under it stay level, as a shaped floor's do (`floor_under`). None otherwise: its
    /// underside follows its top.
    pub fn roof_under(&self, r: &Roof) -> Option<(walls::Plane, Variable)> {
        if r.shape.is_empty() || r.unshapeable().is_some() {
            return None;
        }
        let v = Variable::of(self.type_layers("roof", &r.type_name))?;
        Some((walls::Plane::flat(self.elevation(r.level) + r.offset), v))
    }

    /// The variable layer element `id` keeps its underside level under: a shaped floor's (`floor_under`) or a shaped flat
    /// roof's (`roof_under`).
    pub fn variable_under(&self, id: impl Key) -> Option<Variable> {
        match self.elements.get(id) {
            Some(Element::Floor(f)) => self.floor_under(f).map(|(_, v)| v),
            Some(Element::Roof(r)) => self.roof_under(r).map(|(_, v)| v),
            Some(Element::Toposolid(t)) => self.toposolid_under(t).map(|(_, v)| v),
            _ => None,
        }
    }

    /// A shaped flat roof's slab as one closed solid, as a shaped floor's (`shape_solid`): its top's planes, its underside
    /// its thickness under them or level under a variable layer, and plumb sides. None unshaped.
    pub fn roof_solid(&self, r: &Roof) -> Option<Polyhedron> {
        if r.shape.is_empty() || r.unshapeable().is_some() {
            return None;
        }
        let f = self.roof_as_floor(r);
        let thickness = self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
        self.shaped_solid(&f, &f.openings, thickness, self.roof_under(r).map(|(p, _)| p))
    }

    /// A roof's slopes less the holes in them and its openings, in convex pieces where a hole cuts one.
    pub fn roof_pieces(&self, r: &Roof) -> Result<Vec<(Vec<P2>, walls::Plane)>, String> {
        Ok(self
            .roof_faces(r)?
            .into_iter()
            .flat_map(|(loops, plane)| solid(&loops, &r.openings).into_iter().map(move |p| (p, plane)))
            .collect())
    }

    /// A floor's top: level, at its level and offset; or through there at its slope arrow's tail,
    /// rising `slope` degrees toward its head.
    pub fn floor_top(&self, f: &Floor) -> walls::Plane {
        let z = self.elevation(f.level) + f.offset;
        match f.arrow {
            Some([tail, head]) if f.slope != 0.0 && tail.dist(head) > 0.0 => {
                let g = (head - tail).unit() * f.slope.to_radians().tan();
                walls::Plane { z: z - g.dot(tail), g }
            }
            _ => walls::Plane::flat(z),
        }
    }

    /// The plane an element's sketch lies on in a model view, where Edit Boundary draws its lines in 3D: a floor's top (a
    /// sloped one's slope with it), a ceiling's underside, a roof's base, a shaft's bottom. None for anything else: a filled
    /// region is a view's, and an extruded roof is sketched in elevation.
    pub fn sketch_plane(&self, id: impl Key) -> Option<walls::Plane> {
        let p = match self.elements.get(id)? {
            Element::Floor(f) => self.floor_top(f),
            Element::Ceiling(c) => walls::Plane::flat(self.elevation(c.level) + c.offset),
            Element::Soffit(so) => self.soffit_top(so),
            Element::Roof(r) if r.extrusion.is_none() => walls::Plane::flat(self.elevation(r.level) + r.offset),
            Element::Shaft(s) => walls::Plane::flat(self.elevation(s.level) + s.base_offset),
            // A toposolid's outline is edited on a level plane at its own height: its top is its points', not the sketch's.
            Element::Toposolid(t) => walls::Plane::flat(self.elevation(t.level) + t.offset),
            _ => return None,
        };
        (p.z.is_finite() && p.g.0.is_finite() && p.g.1.is_finite()).then_some(p)
    }

    /// How far a floor's underside lies below its top, plumb: its type's thickness across its slope. A shaped floor has
    /// no slope, so it's its type's thickness plumb, and its planes meet underneath as they do on top.
    pub fn floor_depth(&self, f: &Floor) -> f64 {
        self.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness) / f.slope.to_radians().cos()
    }

    /// A shaped floor's underside, level, when its type has a variable layer: its type's thickness under where its top would
    /// be without its shape (`floor_top`, level for a shaped floor), and that layer. None otherwise: its underside follows
    /// its top.
    pub fn floor_under(&self, f: &Floor) -> Option<(walls::Plane, Variable)> {
        if f.shape.is_empty() {
            return None;
        }
        let v = Variable::of(self.type_layers("floor", &f.type_name))?;
        let top = self.floor_top(f);
        Some((walls::Plane { z: top.z - self.floor_depth(f), ..top }, v))
    }

    /// A floor's top in pieces, less its openings, each counter-clockwise with the plane it lies in: its outline over
    /// `floor_top` (in convex pieces once an opening cuts it), or a shaped floor's planes (`shape_planes`), each in convex
    /// pieces. A shape that doesn't triangulate (a file's; a command's is checked) leaves the floor as it would be without.
    pub fn floor_faces(&self, f: &Floor) -> Vec<(Vec<P2>, walls::Plane)> {
        if !f.shape.is_empty()
            && let Ok(planes) = self.shape_planes(f)
        {
            return planes.into_iter().flat_map(|(loops, plane)| solid(&loops, &[]).into_iter().map(move |r| (r, plane))).collect();
        }
        let top = self.floor_top(f);
        solid(&[ccw(&f.boundary)], &f.openings).into_iter().map(|ring| (ring, top)).collect()
    }

    /// A shaped floor's planes: its top triangulated (`shape_mesh`), and neighbouring triangles in one plane (within
    /// 0.01 mm) made one. Each plane is the loops round it, its outline counter-clockwise first and then its holes
    /// clockwise; a plane whose edges don't make such loops (it touches itself at a corner) stays its triangles.
    pub fn shape_planes(&self, f: &Floor) -> Result<Vec<Slope>, String> {
        let (t, lifted, planes) = self.shape_mesh(f, &f.openings)?;
        let at = |i: usize| lifted.get(i).copied().unwrap_or_default();
        Ok(crate::triangulation::merge(&t, &planes, &|plane: &walls::Plane, i: usize| {
            (plane.at(P2(at(i)[0], at(i)[1])) - at(i)[2]).abs() <= 0.01
        }))
    }

    /// A shaped floor's slab as one closed solid: its top's planes (`shape_planes`), under them the same planes
    /// `floor_depth` down or its level underside (`floor_under`), and plumb sides round its outline and its openings, each edge between two of the triangulation's corners. Its
    /// corners, and each face as loops of indices into them, its outline first and then its holes, counter-clockwise seen
    /// from outside. None without a shape, or for one that doesn't triangulate.
    pub fn shape_solid(&self, f: &Floor) -> Option<Polyhedron> {
        self.shape_solid_over(f, &f.openings)
    }

    /// [`shape_solid`](Self::shape_solid), open through `openings` only: none for its whole outline.
    pub fn shape_solid_over(&self, f: &Floor, openings: &[Vec<P2>]) -> Option<Polyhedron> {
        self.shaped_solid(f, openings, self.floor_depth(f), self.floor_under(f).map(|(p, _)| p))
    }

    /// A toposolid's thickness, mm: its type's, its layers' total (Revit's Default Thickness).
    pub fn toposolid_thickness(&self, t: &Toposolid) -> f64 {
        self.types.toposolid.get(&t.type_name).map_or(0.0, |x| x.thickness)
    }

    /// A toposolid's top in convex pieces, each counter-clockwise with the plane it lies in: its own, its sub-divisions taken
    /// out, or a sub-division's on its host's ([`crate::site::topo::top`]).
    pub fn toposolid_faces(&self, t: &Toposolid) -> Vec<(Vec<P2>, walls::Plane)> {
        crate::site::topo::top(self, t)
    }

    /// A toposolid's slabs, each a ring in plan between its bottom and its top: what the 3D view draws.
    pub fn toposolid_slabs(&self, t: &Toposolid) -> Vec<crate::site::topo::Slab> {
        crate::site::topo::slabs(self, t)
    }

    /// A toposolid's level underside when its type has a variable layer, and that layer: its type's thickness under the
    /// lowest point of its top, as Revit puts it, so the variable layer is as thick as its type says there and thicker
    /// everywhere else, the layers over it following the top and those under it level. None otherwise, its underside
    /// following its top; and for a sub-division, which lies on its toposolid.
    pub fn toposolid_under(&self, t: &Toposolid) -> Option<(walls::Plane, Variable)> {
        if t.host.is_some() || t.flat_bottom.is_some() {
            return None;
        }
        let v = Variable::of(self.type_layers("toposolid", &t.type_name))?;
        let lowest = crate::site::topo::whole_top(self, t)
            .iter()
            .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
            .fold(f64::INFINITY, f64::min);
        lowest.is_finite().then(|| (walls::Plane::flat(lowest - self.toposolid_thickness(t)), v))
    }

    /// A toposolid's slab as one closed solid: its top's planes, and its thickness under them plumb, its sides round its
    /// boundary. None for a boundary that doesn't triangulate, and for a sub-division or a toposolid with any, whose slabs
    /// (`toposolid_slabs`) are what it is.
    pub fn toposolid_solid(&self, t: &Toposolid) -> Option<Polyhedron> {
        if t.host.is_some()
            || t.flat_bottom.is_some()
            || !t.excavated_by.is_empty()
            || !crate::site::topo::subdivisions_of(self, t).is_empty()
        {
            return None;
        }
        self.solid_under_shape(
            &self.toposolid_as_floor(t),
            &t.openings,
            self.toposolid_thickness(t),
            self.toposolid_under(t).map(|(p, _)| p),
        )
    }

    /// A toposolid's area in plan, mm²: its boundary's less its openings'.
    pub fn toposolid_area(&self, t: &Toposolid) -> f64 {
        (geom::area(&t.boundary).abs() - t.openings.iter().map(|o| geom::area(o).abs()).sum::<f64>()).max(0.0)
    }

    /// How much a toposolid holds, mm³: its slabs' (less what its sub-divisions take).
    pub fn toposolid_volume(&self, t: &Toposolid) -> f64 {
        crate::site::topo::volume(self, t)
    }

    /// A toposolid's top's lowest and highest, mm.
    pub fn toposolid_range(&self, t: &Toposolid) -> (f64, f64) {
        self.toposolid_faces(t)
            .iter()
            .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
    }

    /// A shaped top's slab as one closed solid (`shape_solid_over`), `depth` under its top, plumb, or down to `under`.
    fn shaped_solid(&self, f: &Floor, openings: &[Vec<P2>], depth: f64, under: Option<walls::Plane>) -> Option<Polyhedron> {
        if f.shape.is_empty() {
            return None;
        }
        self.solid_under_shape(f, openings, depth, under)
    }

    /// A shape's slab from its top's triangulation, flat or shaped (`shaped_solid` without the floor's "no shape, no
    /// solid").
    fn solid_under_shape(&self, f: &Floor, openings: &[Vec<P2>], depth: f64, under: Option<walls::Plane>) -> Option<Polyhedron> {
        let (t, lifted, planes) = self.shape_mesh(f, openings).ok()?;
        let n = lifted.len();
        let down = |p: &[f64; 3]| [p[0], p[1], under.map_or(p[2] - depth, |u| u.at(P2(p[0], p[1])))];
        let corners: Vec<[f64; 3]> = lifted.iter().copied().chain(lifted.iter().map(down)).collect();
        let index: BTreeMap<(u64, u64), usize> = t.points.iter().enumerate().map(|(i, q)| ((q.0.to_bits(), q.1.to_bits()), i)).collect();
        let at = |i: usize| lifted.get(i).copied().unwrap_or_default();
        let pieces = crate::triangulation::merge(&t, &planes, &|plane: &walls::Plane, i: usize| {
            (plane.at(P2(at(i)[0], at(i)[1])) - at(i)[2]).abs() <= 0.01
        });
        let mut faces = Vec::new();
        for (loops, _) in pieces {
            let top: Option<Vec<Vec<usize>>> =
                loops.iter().map(|l| l.iter().map(|q| index.get(&(q.0.to_bits(), q.1.to_bits())).copied()).collect()).collect();
            let top = top?;
            let bottom = top.iter().map(|l| l.iter().rev().map(|i| i + n).collect()).collect();
            faces.push(top);
            faces.push(bottom);
        }
        // An edge only one triangle runs along, counter-clockwise round it, is on the outline or an opening's: a side there.
        let sides: BTreeSet<(usize, usize)> = t.triangles.iter().flat_map(|k| [(k[0], k[1]), (k[1], k[2]), (k[2], k[0])]).collect();
        let edges = sides.iter().filter(|(a, b)| !sides.contains(&(*b, *a)));
        faces.extend(edges.map(|&(a, b)| vec![vec![a + n, b + n, b, a]]));
        Some((corners, faces))
    }

    /// A shaped floor's top over its whole outline, its openings as if closed, as triangles in plan with their planes:
    /// what a wall attached to it follows, as a slope arrow's plane runs on over an opening. None for a shape that doesn't
    /// triangulate.
    pub fn shape_triangles(&self, f: &Floor) -> Vec<(Vec<P2>, walls::Plane)> {
        let Ok((t, _, planes)) = self.shape_mesh(f, &[]) else { return Vec::new() };
        let corner = |i: usize| t.points.get(i).copied().unwrap_or_default();
        t.triangles.iter().zip(planes).map(|(k, plane)| (k.map(corner).to_vec(), plane)).collect()
    }

    /// A shaped floor's top triangulated (`triangulation::constrained`: its outline and `openings`, its points as corners
    /// and its split lines as edges), each corner lifted to `floor_top` plus the height of the point there (within `TOL`; a
    /// corner with none, 0), and each triangle's plane.
    /// A shaped top's triangulation in plan (`triangulation::constrained`: `f`'s outline and `openings`, its points as
    /// corners and its split lines as edges), kept by what it is made of there ([`crate::derived::Derived::top_plan`]): the
    /// heights are no part of it, so a point raised or lowered triangulates nothing anew.
    pub(crate) fn triangulated(&self, f: &Floor, openings: &[Vec<P2>]) -> crate::derived::KeptPlan {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let at = |h: &mut std::collections::hash_map::DefaultHasher, q: &P2| (q.0.to_bits(), q.1.to_bits()).hash(h);
        f.boundary.iter().for_each(|q| at(&mut h, q));
        for ring in openings {
            0xB0u8.hash(&mut h);
            ring.iter().for_each(|q| at(&mut h, q));
        }
        0xB1u8.hash(&mut h);
        f.shape.points.iter().for_each(|p| at(&mut h, &p.at));
        0xB2u8.hash(&mut h);
        for l in &f.shape.lines {
            at(&mut h, &l.a);
            at(&mut h, &l.b);
        }
        (f.boundary.len(), openings.len(), f.shape.points.len(), f.shape.lines.len()).hash(&mut h);
        self.derived.top_plan(h.finish(), || {
            let points: Vec<P2> = f.shape.points.iter().map(|p| p.at).collect();
            let lines: Vec<(P2, P2)> = f.shape.lines.iter().map(|l| (l.a, l.b)).collect();
            crate::triangulation::constrained(&f.boundary, openings, &points, &lines)
        })
    }

    fn shape_mesh(&self, f: &Floor, openings: &[Vec<P2>]) -> Result<ShapeMesh, String> {
        let t = self.triangulated(f, openings).as_ref().clone()?;
        let top = self.floor_top(f);
        let height = |q: P2| {
            f.shape.points.iter().filter(|p| p.at.dist(q) <= TOL).min_by(|a, b| a.at.dist(q).total_cmp(&b.at.dist(q))).map_or(0.0, |p| p.z)
        };
        let lifted: Vec<[f64; 3]> = t.points.iter().map(|&q| [q.0, q.1, top.at(q) + height(q)]).collect();
        let at = |i: usize| lifted.get(i).copied().unwrap_or_default();
        let planes: Vec<walls::Plane> =
            t.triangles.iter().map(|k| walls::Plane::of(&k.map(at)).unwrap_or_else(|| walls::Plane::flat(at(k[0])[2]))).collect();
        Ok((t, lifted, planes))
    }

    /// A shaped floor's creases: each edge of its top's planes (`shape_planes`) once, its ends where the top is, the outline's
    /// edges among them. What a drag of its shape previews, given the floor with the shape it would have. None without a
    /// shape, or for one that doesn't triangulate.
    pub fn shape_creases(&self, f: &Floor) -> Vec<[[f64; 3]; 2]> {
        if f.shape.is_empty() {
            return Vec::new();
        }
        let key = |p: [f64; 3]| [p[0], p[1], p[2]].map(|v| (v * 100.0).round() as i64);
        let mut seen = BTreeSet::new();
        let mut creases = Vec::new();
        for (loops, plane) in self.shape_planes(f).unwrap_or_default() {
            for ring in &loops {
                for (a, b) in geom::ring_edges(ring) {
                    let (a, b) = ([a.0, a.1, plane.at(a)], [b.0, b.1, plane.at(b)]);
                    let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
                    if seen.insert(k) {
                        creases.push([a, b]);
                    }
                }
            }
        }
        creases
    }

    /// A shaped floor's folding lines, as Revit calls them: the creases between its planes (`shape_creases`) that no split
    /// line makes and that aren't its outline's or an opening's edges, in plan. What Convert Lines makes split lines.
    pub fn shape_folds(&self, f: &Floor) -> Vec<(P2, P2)> {
        let rings: Vec<(P2, P2)> = std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| geom::ring_edges(r)).collect();
        let lines: Vec<(P2, P2)> = f.shape.lines.iter().map(|l| (l.a, l.b)).collect();
        let on = |segs: &[(P2, P2)], q: P2| segs.iter().any(|&(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        self.shape_creases(f)
            .into_iter()
            .map(|[a, b]| (P2(a[0], a[1]), P2(b[0], b[1])))
            .filter(|&(a, b)| !on(&rings, (a + b) * 0.5) && !on(&lines, (a + b) * 0.5))
            .collect()
    }

    /// How far a floor's top lies above where it would be without its shape at `q`, mm: by the piece of its top over `q`,
    /// or within `TOL` of one's edge; 0 off it, or without a shape.
    pub fn shape_height(&self, f: &Floor, q: P2) -> f64 {
        if f.shape.is_empty() {
            return 0.0;
        }
        let top = self.floor_top(f);
        let near = |r: &[P2]| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        self.floor_faces(f).iter().find(|(r, _)| near(r)).map_or(0.0, |(_, plane)| plane.at(q) - top.at(q))
    }

    /// A shaped floor's points with the heights shape editing labels them with in plan: each above (negative, below) the
    /// top as it would be without the shape, or with `absolute`, above the floor's level, as the Options Bar's Elevation
    /// reads.
    pub fn shape_labels(&self, f: &Floor, absolute: bool) -> Vec<(P2, f64)> {
        let top = self.floor_top(f);
        let level = self.elevation(f.level);
        f.shape.points.iter().map(|p| (p.at, if absolute { p.z + top.at(p.at) - level } else { p.z })).collect()
    }

    /// A floor's slabs: its underside less its openings (in convex pieces once one cuts it), each a
    /// flat polygon in space, counter-clockwise; and how far its top lies above that.
    pub fn floor_slabs(&self, f: &Floor) -> Vec<(Vec<[f64; 3]>, f64)> {
        self.floor_prisms(f)
            .into_iter()
            .map(|(ring, bottom, top)| {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                (bottom.lift(&ring), rise)
            })
            .collect()
    }

    /// A floor's slabs as prisms: each piece of its top (`floor_faces`) in plan, from its underside's plane up to its
    /// top's. The underside is the top `floor_depth` down, or level under a variable layer (`floor_under`).
    pub fn floor_prisms(&self, f: &Floor) -> Vec<(Vec<P2>, walls::Plane, walls::Plane)> {
        let depth = self.floor_depth(f);
        let under = self.floor_under(f).map(|(p, _)| p);
        self.floor_faces(f).into_iter().map(|(ring, top)| (ring, under.unwrap_or(walls::Plane { z: top.z - depth, ..top }), top)).collect()
    }

    /// How much a floor holds, mm³: each of its prisms (`floor_prisms`), less the shafts through it, its plan through how
    /// far its top lies over its underside at its middle, as both are planes.
    pub fn floor_volume(&self, f: &Floor) -> f64 {
        self.floor_prisms(f)
            .into_iter()
            .map(|(ring, bottom, top)| {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                self.less_shafts(&bottom.lift(&ring), rise)
                    .0
                    .iter()
                    .map(|piece| {
                        let (a, c) = (geom::area(piece).abs(), geom::centroid(piece));
                        a * (top.at(c) - bottom.at(c))
                    })
                    .sum::<f64>()
            })
            .sum()
    }

    /// A ceiling's slabs: its underside less its openings (in convex pieces once one cuts it), each
    /// counter-clockwise; and its thickness.
    pub fn ceiling_slabs(&self, c: &Ceiling) -> Vec<(Vec<[f64; 3]>, f64)> {
        let under = walls::Plane::flat(self.elevation(c.level) + c.offset);
        let t = self.types.ceiling.get(&c.type_name).map_or(0.0, |t| t.thickness);
        solid(&[ccw(&c.boundary)], &c.openings).into_iter().map(|ring| (under.lift(&ring), t)).collect()
    }

    /// A floor's, a ceiling's or a roof's slab: `face`, a flat polygon in space, counter-clockwise,
    /// and what lies up to `rise` over it. In plan, what's left of it where shafts pass through it,
    /// and those shafts: a shaft cuts what its span reaches into over its outline, all the way
    /// through.
    pub fn less_shafts(&self, face: &[[f64; 3]], rise: f64) -> (Vec<Vec<P2>>, Vec<Id>) {
        let ring: Vec<P2> = face.iter().map(|p| P2(p[0], p[1])).collect();
        let Some(plane) = walls::Plane::of(face) else { return (vec![ring], Vec::new()) };
        let area = |rings: &[Vec<P2>]| rings.iter().map(|r| geom::area(r).abs()).sum::<f64>();
        let reach = ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |[x0, y0, x1, y1], q| {
            [x0.min(q.0), y0.min(q.1), x1.max(q.0), y1.max(q.1)]
        });
        let (mut pieces, mut cut) = (vec![ring], Vec::new());
        // Each shaft's span and plan box once a model: a slab's cost is the shafts that may reach it, not the project's.
        let shafts = self.derived.shafts(&self.elements, || self.shaft_table());
        for sh in shafts.iter() {
            // All of it to one side in plan takes nothing off.
            if sh.plan[2] < reach[0] || sh.plan[0] > reach[2] || sh.plan[3] < reach[1] || sh.plan[1] > reach[3] {
                continue;
            }
            let zs = sh.boundary.iter().map(|q| plane.at(*q));
            let (lo, hi) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
            if !(lo < sh.top - TOL && hi + rise > sh.bottom + TOL) {
                continue;
            }
            let Some(Element::Shaft(s)) = self.elements.get(sh.id) else { continue };
            let cut_rings = Self::shaft_cut_rings(s);
            let before = area(&pieces);
            for ring in &cut_rings {
                pieces = walls::minus(&pieces, ring);
            }
            if area(&pieces) < before - 1.0 {
                cut.push(sh.id);
            }
        }
        // Its twin, which tests hold it to: every shaft asked of the geometry.
        #[cfg(test)]
        {
            let (mut all, mut through) = (vec![face.iter().map(|p| P2(p[0], p[1])).collect::<Vec<P2>>()], Vec::new());
            for id in self.rare("shaft") {
                let Some(Element::Shaft(sh)) = self.elements.get(id) else { continue };
                let (bottom, top) = self.span(sh.level, sh.base_offset, sh.top_level, sh.height);
                let zs = sh.boundary.iter().map(|q| plane.at(*q));
                let (lo, hi) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
                if !(lo < top - TOL && hi + rise > bottom + TOL) {
                    continue;
                }
                let Some(Element::Shaft(s)) = self.elements.get(id) else { continue };
                let cut_rings = Self::shaft_cut_rings(s);
                let before = area(&all);
                for ring in &cut_rings {
                    all = walls::minus(&all, ring);
                }
                if area(&all) < before - 1.0 {
                    through.push(id);
                }
            }
            assert_eq!((&pieces, &cut), (&all, &through), "a slab less the shafts found by their boxes");
        }
        (pieces, cut)
    }

    /// The rings a shaft actually cuts: its outline less its openings, as simple rings (`walls::minus` splits the outline
    /// round each hole).
    fn shaft_cut_rings(sh: &Shaft) -> Vec<Vec<P2>> {
        let mut rings = vec![sh.boundary.clone()];
        for hole in &sh.openings {
            if rings.is_empty() {
                break;
            }
            rings = walls::minus(&rings, hole);
        }
        rings
    }

    /// Every shaft's span and plan box, as [`Model::less_shafts`] asks of them, by id.
    pub(crate) fn shaft_table(&self) -> Vec<crate::derived::ShaftReach> {
        let mut table = Vec::new();
        for id in self.rare("shaft") {
            let Some(Element::Shaft(sh)) = self.elements.get(id) else { continue };
            let (bottom, top) = self.span(sh.level, sh.base_offset, sh.top_level, sh.height);
            let plan =
                sh.boundary.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |[x0, y0, x1, y1], q| {
                    [x0.min(q.0), y0.min(q.1), x1.max(q.0), y1.max(q.1)]
                });
            table.push(crate::derived::ShaftReach { id, bottom, top, plan, boundary: sh.boundary.clone() });
        }
        table
    }

    /// The type of a column, a structural column or a footing.
    pub fn column_type(&self, e: &Element) -> Option<&ColumnType> {
        let (col, types) = match e {
            Element::Column(c) => (c, &self.types.column),
            Element::StructuralColumn(c) => (c, &self.types.structural_column),
            Element::Footing(c) => (c, &self.types.footing),
            _ => return None,
        };
        types.get(&col.type_name)
    }

    /// The type of a beam or another run.
    pub fn run_type(&self, e: &Element) -> Option<&RunType> {
        self.types.runs.get(e.category())?.get(&e.run()?.type_name)
    }

    /// A run worked out: its ends and its section. None for another element, or a type it doesn't have.
    pub fn run_geom(&self, e: &Element) -> Option<crate::runs::Geom> {
        Some(crate::runs::Geom::of(self, e.run()?, self.run_type(e)?))
    }

    /// A column's outline in plan (a structural column's, a footing's): its rectangle turned to its angle, or a round one's
    /// 24-sided polygon, or a steel section's outer edge. Nothing for another element, or an unknown type.
    pub fn column_outline(&self, e: &Element) -> Vec<P2> {
        let (Some(col), Some(t)) = (e.column(), self.column_type(e)) else { return Vec::new() };
        if let Some(p) = &t.profile {
            return p.rings(t.width, t.depth).into_iter().next().map(|r| self.column_placed(col, &r)).unwrap_or_default();
        }
        if t.round {
            return (0..24).map(|i| col.at + heading(f64::from(i) * 15.0) * (t.width / 2.0)).collect();
        }
        let (u, w, d) = (heading(col.angle), t.width / 2.0, t.depth / 2.0);
        [(-w, -d), (w, -d), (w, d), (-w, d)].into_iter().map(|(a, c)| col.at + u * a + u.perp() * c).collect()
    }

    /// A steel column's hole in plan (a tube's, a pipe's): none for another.
    pub fn column_holes(&self, e: &Element) -> Vec<Vec<P2>> {
        let (Some(col), Some(t)) = (e.column(), self.column_type(e)) else { return Vec::new() };
        let Some(p) = &t.profile else { return Vec::new() };
        p.rings(t.width, t.depth).iter().skip(1).map(|r| self.column_placed(col, r)).collect()
    }

    /// What a column's solid is made of in plan, each piece a prism up its height: its outline, or a hollow section's pieces
    /// round its hole.
    pub fn column_pieces(&self, e: &Element) -> Vec<Vec<P2>> {
        let (Some(col), Some(t)) = (e.column(), self.column_type(e)) else { return Vec::new() };
        match &t.profile {
            Some(p) if p.hollow() => p.pieces(t.width, t.depth).iter().map(|q| self.column_placed(col, &q.ring())).collect(),
            _ => vec![self.column_outline(e)],
        }
    }

    /// A column's section's points, x along its angle and y square to it, placed round where it stands.
    fn column_placed(&self, col: &Column, pts: &[P2]) -> Vec<P2> {
        let u = heading(col.angle);
        pts.iter().map(|q| col.at + u * q.0 + u.perp() * q.1).collect()
    }

    /// Sheet `id`.
    pub fn sheet(&self, id: impl Key) -> Option<&Sheet> {
        match self.elements.get(id) {
            Some(Element::Sheet(s)) => Some(s),
            _ => None,
        }
    }

    /// The title block on sheet `sheet`, as Revit's is a family instance on it: its id and the annotation of a title block
    /// family it is. None for a sheet with none, or no sheet.
    pub fn title_block_on(&self, sheet: impl Key) -> Option<(Id, &Annotation)> {
        let g = self.guid(sheet);
        self.sheet(g)?;
        self.on_sheet(g).into_iter().find_map(|id| match self.elements.get(id) {
            Some(Element::Annotation(a)) if a.view == g && self.families.get(&a.family).is_some_and(|f| f.is_title_block()) => {
                Some((id, a))
            }
            _ => None,
        })
    }

    /// The paper sheet `sheet` is on, width and height in mm: its title block type's Sheet Width and Sheet Height, as
    /// Revit's; a sheet with none, the standard's default paper, landscape ([`Model::untitled_paper`]).
    pub fn sheet_paper(&self, sheet: impl Key) -> Option<P2> {
        self.sheet(self.guid(sheet))?;
        match self.title_block_on(self.guid(sheet)) {
            Some((_, a)) => self.families.get(&a.family).and_then(|f| f.paper(&a.type_name)).or_else(|| Some(self.untitled_paper())),
            None => Some(self.untitled_paper()),
        }
    }

    /// The paper of a sheet with no title block: the technical standard's default size, landscape.
    pub fn untitled_paper(&self) -> P2 {
        let P2(w, h) = paper(self.standard().default_sheet_size()).unwrap_or(P2(420.0, 297.0));
        P2(w.max(h), w.min(h))
    }

    /// The sheet type of sheet `sheet`, its name and it.
    pub fn sheet_type(&self, sheet: impl Key) -> Option<(&String, &SheetType)> {
        self.types.sheet.get_key_value(&self.sheet(self.guid(sheet))?.type_name)
    }

    /// The category of project parameters element `e` takes: its own, but `titleblock` for a title block placed on a sheet.
    pub fn parameter_category(&self, e: &Element) -> &'static str {
        match e {
            Element::Annotation(a) if self.families.get(&a.family).is_some_and(|f| f.is_title_block()) => "titleblock",
            _ => e.category(),
        }
    }

    /// The box 3D view `view` is cut to, its min and max corners: none when it has none, or it's turned off.
    pub fn section_box(&self, view: impl Key) -> Option<([f64; 3], [f64; 3])> {
        match self.elements.get(view) {
            Some(Element::View3D(View3D { section_box: Some(b), .. })) if b.on => Some((b.min, b.max)),
            _ => None,
        }
    }

    /// What 3D view `view` sketches on: its own work plane, else the lowest level's (none in a project without levels).
    pub fn work_plane(&self, view: Option<Id>) -> crate::workplane::WorkPlane {
        let own = view.and_then(|v| match self.elements.get(v) {
            Some(Element::View3D(v3)) => v3.work_plane.clone(),
            _ => None,
        });
        own.unwrap_or_else(|| {
            let lowest = self.levels().first().map(|(id, _)| self.guid(*id));
            crate::workplane::WorkPlane { level: lowest, ..Default::default() }
        })
    }

    /// The default 3D view, `{3D}`: the 3D view of that name, once something has made it.
    pub fn default_3d(&self) -> Option<Id> {
        // A rare kind, kept by the lookup: the Properties palette asks every frame, and walking a tower's elements cost a frame.
        self.lookup().rare("view3d").find(|id| matches!(self.elements.get(*id), Some(Element::View3D(v)) if v.name == "{3D}"))
    }

    /// The level a point at height `z` stands on: the highest level at or below it, else the lowest. A camera stands on the
    /// plan of that level.
    pub fn camera_level(&self, z: f64) -> Option<Id> {
        let levels = self.levels();
        levels.iter().rev().find(|(_, l)| l.elevation <= z + TOL).or_else(|| levels.first()).map(|(id, _)| *id)
    }

    /// The name of view `id`: a level's plan, a section, an elevation, a schedule or a 3D view;
    /// none for another element.
    pub fn view_name(&self, id: impl Key) -> Option<&str> {
        match self.elements.get(id) {
            // A level's floor plan is its own primary plan once that is an element (rename made it one).
            Some(Element::Level(l)) => self.primary_plan(id, false).and_then(|p| self.view_name(p)).or(Some(&l.name)),
            Some(Element::Section(v) | Element::Elevation(v)) => Some(&v.name),
            Some(Element::Schedule(sc)) => Some(&sc.name),
            Some(Element::PanelSchedule(ps)) => Some(&ps.name),
            Some(Element::RebarDetail(rd)) => Some(&rd.name),
            Some(Element::View3D(v)) => Some(&v.name),
            Some(Element::PlanView(v)) => Some(&v.name),
            Some(Element::DetailView(v)) => match v.target {
                // A reference callout is named by the view it opens, which follows a rename of it.
                Some(t) => self.view_name(t),
                None => Some(&v.name),
            },
            Some(Element::DraftingView(v)) => Some(&v.name),
            _ => None,
        }
    }

    /// The views, by id: the levels' plans, the plan views, sections, elevations, detail views, schedules and 3D views. From
    /// the lookup. A level whose floor plan is its own primary `PlanView` is left out: that view is the plan.
    pub fn views(&self) -> BTreeSet<Id> {
        let lookup = self.lookup();
        let primary: BTreeSet<Guid> = lookup
            .rare("planview")
            .filter_map(|id| match self.elements.get(id) {
                Some(Element::PlanView(v)) if v.primary && !v.ceiling => Some(v.level),
                _ => None,
            })
            .collect();
        let mut ids: BTreeSet<Id> = lookup.levels().filter(|id| !primary.contains(&self.guid(*id))).collect();
        for cat in ["planview", "section", "elevation", "detail", "drafting", "schedule", "panelschedule", "rebardetail", "view3d"] {
            ids.extend(lookup.rare(cat));
        }
        ids
    }

    /// The level's own plan of that kind, once it is an element: its primary floor plan, or its ceiling plan.
    pub fn primary_plan(&self, level: impl Key, ceiling: bool) -> Option<Id> {
        let level = self.guid(level);
        self.lookup().rare("planview").find(|id| match self.elements.get(*id) {
            Some(Element::PlanView(v)) => v.primary && v.ceiling == ceiling && v.level == level,
            _ => false,
        })
    }

    /// A level's ceiling plan's name: its own primary plan's, or the level's own while it has none.
    pub fn ceiling_view_name(&self, level: impl Key) -> Option<&str> {
        self.primary_plan(level, true).and_then(|p| self.view_name(p)).or_else(|| self.level(level).map(|l| l.name.as_str()))
    }

    /// The view named `name` (the first, by id, were two so named). A level's name names its floor plan, which is its
    /// primary `PlanView` once that is an element.
    pub fn view_named(&self, name: &str) -> Option<Id> {
        self.views()
            .into_iter()
            .find(|id| self.view_name(*id) == Some(name))
            .or_else(|| self.levels().into_iter().find(|(_, l)| l.name == name).and_then(|(id, _)| self.primary_plan(id, false)))
    }

    /// The sheets, by id.
    pub fn sheets(&self) -> Vec<Id> {
        self.lookup().rare("sheet").collect()
    }

    /// The sheet numbered `n`, or else named `n` (the first, by id).
    pub fn sheet_numbered(&self, n: &str) -> Option<Id> {
        self.sheets().into_iter().find(|id| self.sheet(*id).is_some_and(|sh| sh.number == n || sh.name == n))
    }

    /// What is on sheet `sheet`, by id: its viewports, and the notes, lines, regions and details drawn on it.
    pub fn on_sheet(&self, sheet: impl Key) -> Vec<Id> {
        let g = self.guid(sheet);
        let ids: Vec<Id> = self.lookup().referrers(&g).collect();
        #[cfg(test)]
        {
            let every: Vec<Id> = self.elements.iter().filter(|(_, e)| e.refs().contains(&g)).map(|(id, _)| *id).collect();
            assert_eq!(ids, every, "what is on sheet {g}");
        }
        ids
    }

    /// Section or elevation `id`.
    pub fn section(&self, id: impl Key) -> Option<&Section> {
        match self.elements.get(id) {
            Some(Element::Section(v) | Element::Elevation(v)) => Some(v),
            _ => None,
        }
    }

    /// Section or elevation `id`, or the section a detail view of one shows: its region cut from its parent's line, with
    /// the detail's own name and graphics. None for another view.
    pub fn section_geometry(&self, id: impl Key) -> Option<Section> {
        match self.elements.get(id)? {
            Element::Section(v) | Element::Elevation(v) => Some(v.clone()),
            Element::DetailView(d) => {
                let parent = match self.elements.get(d.parent)? {
                    Element::Section(v) | Element::Elevation(v) => v,
                    _ => return None,
                };
                let u = (parent.end - parent.start).unit();
                let [lo, hi] = d.region;
                let mut s = parent.clone();
                s.name = d.name.clone();
                s.start = parent.start + u * lo.0;
                s.end = parent.start + u * hi.0;
                s.crop = Some([lo.1, hi.1]);
                s.mark = None;
                s.reference = parent.reference;
                s.graphics = d.graphics.clone();
                s.underlay = None;
                s.level_heads = d.level_heads.clone();
                Some(s)
            }
            _ => None,
        }
    }

    /// The first of `base`, `base 2`, `base 3`… (or with `numbered`, `base 1`, `base 2`…) that no
    /// view has.
    pub fn free_view_name(&self, base: &str, numbered: bool) -> String {
        // The views from the lookup, rather than every element asked whether it is one.
        let mut taken: BTreeSet<&str> = self.views().into_iter().filter_map(|id| self.view_name(id)).collect();
        // Its twin, which tests hold it to: every element asked.
        #[cfg(test)]
        assert_eq!(taken, self.elements.keys().filter_map(|id| self.view_name(*id)).collect::<BTreeSet<&str>>());
        // A level's name is taken too, while its own plan has another.
        taken.extend(self.levels().into_iter().map(|(_, l)| l.name.as_str()));
        (1..)
            .map(|n| if n == 1 && !numbered { base.to_string() } else { format!("{base} {n}") })
            .find(|n| !taken.contains(n.as_str()))
            .unwrap_or_default()
    }

    /// The box around the walls (faces included) and floors in plan.
    pub fn footprint(&self) -> Option<(P2, P2)> {
        use rayon::prelude::*;
        // Each wall joined on its own, on every core: a tower's elevation joined a hundred thousand walls one by one.
        let all: Vec<(Id, &Element)> = self.elements.iter().map(|(id, e)| (*id, e)).collect();
        let grow = |b: Option<(P2, P2)>, p: P2| {
            Some(b.map_or((p, p), |(lo, hi)| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))))
        };
        let join = |a: Option<(P2, P2)>, b: Option<(P2, P2)>| match (a, b) {
            (Some((lo, hi)), Some(o)) => grow(grow(Some(o), lo), hi),
            (a, b) => a.or(b),
        };
        all.par_chunks(1024)
            .map(|chunk| {
                chunk
                    .iter()
                    .flat_map(|&(id, e)| match e {
                        Element::Wall(_) => walls::outline(self, id),
                        Element::Floor(f) => f.boundary.clone(),
                        _ => Vec::new(),
                    })
                    .fold(None, grow)
            })
            .reduce(|| None, join)
    }

    /// The side of the building `at` is on: the way it lies farther from the building's middle.
    pub fn facing_from(&self, at: P2) -> Option<Facing> {
        let (lo, hi) = self.footprint()?;
        let d = at - (lo + hi) * 0.5;
        Some(match (d.0.abs() > d.1.abs(), d.0 > 0.0, d.1 > 0.0) {
            (true, true, _) => Facing::East,
            (true, false, _) => Facing::West,
            (false, _, true) => Facing::North,
            (false, _, false) => Facing::South,
        })
    }

    /// The line of an elevation of the building's `facing` side: 3 m out from it, or through
    /// `through`, and 1 m past it each way; it looks back at the building.
    pub fn elevation_line(&self, facing: Facing, through: Option<P2>) -> Option<(P2, P2)> {
        let (lo, hi) = self.footprint()?;
        let (middle, out) = ((lo + hi) * 0.5, facing.out());
        let u = out.perp();
        let reach = through.map_or((hi - lo).dot(out).abs() / 2.0 + 3000.0, |p| (p - middle).dot(out));
        let half = (hi - lo).dot(u).abs() / 2.0 + 1000.0;
        let base = middle + out * reach;
        Some((base - u * half, base + u * half))
    }

    /// Where a tag points at element `id`: a door's or window's centre, on its wall's centre line; the middle of a wall's or a run's
    /// centre line; a column's, a component's or a room's point; a floor's, ceiling's or roof's outline's centre; a stair's or
    /// ramp's start. None for what has no place in a plan to point at.
    pub fn anchor(&self, id: impl Key) -> Option<P2> {
        let middle = |a: P2, b: P2| Some((a + b) * 0.5);
        match self.elements.get(id)? {
            Element::Door(o) | Element::Window(o) => self.wall(o.host).map(|w| walls::Axis::of(w).at(o.offset, 0.0)),
            Element::Wall(w) => {
                let axis = walls::Axis::of(w);
                Some(axis.at(axis.length() / 2.0, 0.0))
            }
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => Some(c.at),
            Element::Component(c) => Some(c.at),
            Element::Nested(n) => Some(P2(n.origin[0], n.origin[1])),
            Element::Room(r) => Some(r.point),
            Element::Area(a) => Some(a.point),
            Element::NorthArrow(n) => Some(n.at),
            Element::PropertyLine(pl) => Some(geom::centroid(&pl.points)),
            Element::PlantingArea(a) => Some(geom::centroid(&a.boundary)),
            run_arm!(r) => middle(r.start, r.end),
            Element::Stair(s) => Some(s.start),
            Element::Ramp(r) => Some(r.start),
            Element::Floor(Floor { boundary, .. }) | Element::Ceiling(Ceiling { boundary, .. }) | Element::Roof(Roof { boundary, .. }) => {
                (!boundary.is_empty()).then(|| boundary.iter().fold(P2(0.0, 0.0), |sum, p| sum + *p) * (1.0 / boundary.len() as f64))
            }
            Element::Toposolid(t) => (!t.boundary.is_empty()).then(|| geom::centroid(&t.boundary)),
            _ => None,
        }
    }

    /// Whether `view` is a section, an elevation or a detail (callout) of one: a vertical drawing, whose annotation stands in
    /// its drawing plane ([`crate::drawing_plane::DrawingPlane`]), x along its line and y up.
    pub fn vertical_view(&self, view: impl Key) -> bool {
        match self.elements.get(view) {
            Some(Element::Section(_) | Element::Elevation(_)) => true,
            Some(Element::DetailView(d)) => matches!(self.elements.get(d.parent), Some(Element::Section(_) | Element::Elevation(_))),
            _ => false,
        }
    }

    /// Where a tag points at element `host` in the model, x, y and z: a door's or window's middle, half way up its opening; a
    /// wall's middle, half way up it; a column's, half way up; a run's middle; a component's box's middle; anything else at
    /// [`Model::anchor`] on its level. What a section or an elevation sees of a tag's host.
    pub fn tag_point(&self, host: impl Key) -> Option<[f64; 3]> {
        let id = self.elements.id(host)?;
        let e = self.elements.get(id)?;
        let mid = |lo: f64, hi: f64| lo + (hi - lo) / 2.0;
        let p = match e {
            Element::Door(o) | Element::Window(o) => {
                let placed = self.opening_placement(o)?;
                let height = self.opening_type(e).map_or(0.0, |t| t.height);
                [placed.origin[0], placed.origin[1], placed.origin[2] + height / 2.0]
            }
            Element::Wall(w) => {
                let axis = walls::Axis::of(w);
                let at = axis.at(axis.length() / 2.0, 0.0);
                [at.0, at.1, mid(self.base_z(w), self.top_z(w))]
            }
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
                let (lo, hi) = self.column_span(e);
                [c.at.0, c.at.1, mid(lo, hi)]
            }
            run_arm!(_) => {
                let g = self.run_geom(e)?;
                std::array::from_fn(|i| mid(g.a[i], g.b[i]))
            }
            Element::Component(_) => match crate::bounds::primitive(self, id) {
                crate::bounds::Bounds::Box([lo, hi]) => std::array::from_fn(|i| mid(lo[i], hi[i])),
                _ => {
                    let at = self.anchor(id)?;
                    [at.0, at.1, self.level_of(e).map_or(0.0, |l| self.elevation(l))]
                }
            },
            _ => {
                let at = self.anchor(id)?;
                [at.0, at.1, self.level_of(e).map_or(0.0, |l| self.elevation(l))]
            }
        };
        p.iter().all(|v| v.is_finite()).then_some(p)
    }

    /// Where tag `t` points, in its view. In a section, an elevation or a detail of one: its host's [`Model::tag_point`] in
    /// that view's drawing plane (along its line, and up). In a plan: at its member for a framing tag (none while the host's
    /// framing hasn't it), the middle of its line for a framing callout, else at its host ([`Model::anchor`]).
    pub fn tag_anchor(&self, t: &Tag) -> Option<P2> {
        if let Some(v) = t.view.filter(|v| self.vertical_view(*v)) {
            return Some(crate::drawing_plane::DrawingPlane::of(self, v)?.project(self.tag_point(t.host)?));
        }
        if let Some([a, b]) = t.span {
            return Some((a + b) * 0.5);
        }
        let Some(key) = &t.member else { return self.anchor(t.host) };
        let f = crate::framing::tags::framing(self, self.elements.id(t.host)?)?;
        crate::framing::tags::member(&f, key).map(|mem| crate::framing::tags::member_point_at(&f, mem, t.attach))
    }

    /// Whether section or elevation `view` (or a detail of one) sees `host`'s [`Model::tag_point`]: along its line, between
    /// its near and far clips, inside its crop's heights, and shown by its graphics. What may be tagged there.
    pub fn tag_seen_in(&self, view: impl Key, host: impl Key) -> bool {
        let (Some(s), Some(id)) = (self.section_geometry(view), self.elements.id(host)) else { return false };
        let Some([x, y, z]) = self.tag_point(id) else { return false };
        let length = s.start.dist(s.end);
        if length <= TOL {
            return false;
        }
        let (u, d) = (P2(x, y) - s.start, (s.end - s.start).unit());
        let (along, past) = (u.dot(d), u.dot(s.looking()));
        let near = s.near.unwrap_or(0.0);
        (-TOL..=length + TOL).contains(&along)
            && past >= near - TOL
            && s.depth.is_none_or(|far| past <= far + TOL)
            && s.crop.is_none_or(|[lo, hi]| (lo - TOL..=hi + TOL).contains(&z))
            && crate::graphics::Look::of(self, view).shows(id)
    }

    /// The way a Model tag's lettering lies in the model, degrees: a framing tag's member's direction in plan, else its
    /// host's ([`Model::tag_direction`]). None where that runs no way (a stud, a room).
    pub fn tag_along(&self, t: &Tag) -> Option<f64> {
        let Some(key) = &t.member else { return self.tag_direction(t.host) };
        let f = crate::framing::tags::framing(self, self.elements.id(t.host)?)?;
        let [a, b] = crate::framing::tags::member_axis(&f, crate::framing::tags::member(&f, key)?);
        let v = b - a;
        (v.0.hypot(v.1) > 1e-9).then(|| v.1.atan2(v.0).to_degrees()).filter(|a| a.is_finite())
    }

    /// The way element `host` runs in plan, degrees counter-clockwise from east, for a tag that lies along it: a door's or a
    /// window's wall at the opening, a wall's line at its middle, a run's from its start to its end, a column's or a
    /// component's own angle. None for what has no direction (a room, a floor).
    pub fn tag_direction(&self, host: impl Key) -> Option<f64> {
        let of = |v: P2| (v.0.hypot(v.1) > 1e-9).then(|| v.1.atan2(v.0).to_degrees());
        match self.elements.get(host)? {
            Element::Door(o) | Element::Window(o) => self.wall(o.host).and_then(|w| of(walls::Axis::of(w).tangent(o.offset))),
            Element::Wall(w) => {
                let axis = walls::Axis::of(w);
                of(axis.tangent(axis.length() / 2.0))
            }
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => Some(c.angle),
            Element::Component(c) => Some(c.angle),
            run_arm!(r) => of(r.end - r.start),
            _ => None,
        }
        .filter(|a| a.is_finite())
    }

    /// Where a new tag of door or window `host` goes from its centre: beside the wall, 400 mm
    /// past its face, on the side the door doesn't swing to, or the window faces (its wall's
    /// exterior, unless flipped).
    pub fn tag_offset(&self, host: impl Key) -> P2 {
        let (Some(e @ (Element::Door(o) | Element::Window(o))), Some(w)) = (self.elements.get(host), self.wall_of(host)) else {
            // Anything else: a little up and to the right of the point the tag names.
            return if self.anchor(host).is_some() { P2(400.0, 400.0) } else { P2(0.0, 0.0) };
        };
        let (ext, int) = walls::faces(self, w);
        let outside = o.flip_facing == matches!(e, Element::Door(_));
        let p = walls::Axis::of(w).tangent(o.offset).perp() * if outside { ext + 400.0 } else { int - 400.0 };
        // `+ 0.0`: no `-0` in files.
        P2(p.0 + 0.0, p.1 + 0.0)
    }

    fn wall_of(&self, opening: impl Key) -> Option<&Wall> {
        match self.elements.get(opening) {
            Some(Element::Door(o) | Element::Window(o)) => self.wall(o.host),
            _ => None,
        }
    }

    /// What a tag shows: the field of its host it names (as a schedule shows it, in the project's units), `?` while that has no
    /// value (a door's mark before it has one).
    pub fn tag_text(&self, t: &Tag) -> String {
        self.tag_text_with(t, &crate::rooms::Rooms::new(self))
    }

    /// What a floor's or a roof's framing edits must be: as a wall's, and a mark only, since their members aren't yet resized
    /// or left out one by one.
    /// A roof's Rafter Cut and Fascia Depth: a depth finite, 0 to `MAX_COORD` (0 ends a two cut's eave in a knife edge, as
    /// Revit 2027 draws it); a two cut only on a roof by footprint (an extruded one's ends are its profile's).
    fn check_rafter_cut(r: &Roof) -> Result<(), String> {
        let d = r.fascia_depth;
        if !(d.is_finite() && (0.0..=MAX_COORD).contains(&d)) {
            return Err(format!("`fascia_depth` must be 0 to {MAX_COORD} mm, not {d}"));
        }
        if r.rafter_cut != RafterCut::Plumb && r.extrusion.is_some() {
            return Err("an extruded roof's ends are its profile's: `rafter_cut` is a roof by footprint's".into());
        }
        Ok(())
    }

    fn check_marks_only(edits: &[crate::framing::edit::MemberEdit]) -> Result<(), String> {
        crate::framing::edit::check(edits)?;
        if edits.iter().any(|x| x.section.is_some() || x.plies.is_some() || x.excluded) {
            return Err("its framing members take a mark only, not yet another size or being left out".into());
        }
        Ok(())
    }

    /// [`Model::tag_text`], a room's boundary found among `rooms`.
    pub fn tag_text_with(&self, t: &Tag, rooms: &crate::rooms::Rooms) -> String {
        if t.member.is_some() || t.span.is_some() {
            let framing = self.elements.id(t.host).and_then(|id| crate::framing::tags::framing(self, id));
            let text = framing.and_then(|f| match (&t.member, t.span) {
                (_, Some(span)) => Some(crate::framing::tags::callout_text(self, &f, span)),
                // Its mark, with `label: Mark`, while its member is there and has one.
                (Some(key), None) if t.label.as_deref() == Some("Mark") => crate::framing::tags::member(&f, key)
                    .and_then(|_| crate::framing::edit::of(self, self.elements.id(t.host)?, key)?.mark.clone()),
                (Some(key), None) => crate::framing::tags::member(&f, key).map(|mem| crate::framing::tags::member_text(self, &f, mem)),
                (None, None) => None,
            });
            return text.unwrap_or_else(|| "?".into());
        }
        let field = t.label.clone().or_else(|| self.elements.get(t.host).map(|e| Tag::usual(e.category()).to_string()));
        field
            .and_then(|f| crate::schedule::field_text_with(self, t.host, &f, rooms))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "?".into())
    }

    /// The line of column `e` that `face` names: its centre line along its angle, the line across
    /// it, its left and right faces, or its start and end caps.
    fn column_reference_line(&self, e: &Element, face: Face, id: Guid) -> Result<Line, String> {
        let (Some(c), Some(t)) = (e.column(), self.column_type(e)) else {
            return Err(format!("{} {} has no type to measure", e.category(), id));
        };
        let (u, w, d) = (heading(c.angle), t.width / 2.0, t.depth / 2.0);
        let v = u.perp();
        if t.round {
            return match face {
                Face::Centre => Ok((c.at - u * w, c.at + u * w)),
                Face::Across => Ok((c.at - v * d, c.at + v * d)),
                _ => Err(format!("round {} {} has no faces; measure to its centre lines", e.category(), id)),
            };
        }
        Ok(match face {
            Face::Centre => (c.at - u * w, c.at + u * w),
            Face::Across => (c.at - v * d, c.at + v * d),
            Face::Left => (c.at + v * d - u * w, c.at + v * d + u * w),
            Face::Right => (c.at - v * d - u * w, c.at - v * d + u * w),
            Face::Start => (c.at - u * w - v * d, c.at - u * w + v * d),
            Face::End => (c.at + u * w - v * d, c.at + u * w + v * d),
            Face::Edge(_)
            | Face::Plane(_)
            | Face::Top
            | Face::Bottom
            | Face::CoreLeft
            | Face::CoreRight
            | Face::CoreCentre
            | Face::Layer(_)
            | Face::LayerInside(_) => {
                return Err(format!("column {id} has no numbered edges or reference planes; measure to its centre lines or faces"));
            }
        })
    }

    /// Where link `link` (this project's element) stands: its model as it was loaded, and the map from that model's plan to
    /// this project's, turned and moved as the views draw it ([`crate::link::placement`]). A link that isn't loaded, or that
    /// is no link, gives why.
    pub fn link_map(&self, link: Guid) -> Result<(&Model, impl Fn(P2) -> P2 + use<>), String> {
        let Some(Element::Link(l)) = self.elements.get(link) else { return Err(format!("{link} isn't a link of this project")) };
        let other = self.loaded.get(&l.path).ok_or_else(|| format!("link {} isn't loaded", l.name))?;
        let (at, angle, _) = crate::link::placement(self, l, other);
        let (sin, cos) = angle.to_radians().sin_cos();
        Ok((other.as_ref(), move |p: P2| P2(p.0 * cos - p.1 * sin + at.0, p.0 * sin + p.1 * cos + at.1)))
    }

    /// The line `r` measures to, or why there is none. A straight wall's lines reach as far as its
    /// plan outline does, past the ends it shares; its ends, a curved wall's too, and a door's or a
    /// window's centre and jambs, run across it from face to face. Its centre is its centre line,
    /// wherever its location line is.
    pub fn reference_line(&self, r: &Reference) -> Result<Line, String> {
        // A linked model's element: measured there, placed as the link stands.
        if let Some(link) = r.link {
            let (other, map) = self.link_map(link)?;
            let (a, b) = other.reference_line(&r.own()).map_err(|e| format!("in the linked model: {e}"))?;
            return Ok((map(a), map(b)));
        }
        match (self.elements.get(r.id), r.face) {
            (Some(Element::Stair(st)), Face::Edge(i)) => crate::stairs::reference_edges(self, st)
                .get(i as usize)
                .copied()
                .ok_or_else(|| format!("stair {} has no edge {i} any more: it was changed; measure to it again", r.id)),
            (Some(Element::Stair(_)), _) => Err(format!("stair {}'s lines are its edges (`face`: {{\"edge\": n}})", r.id)),
            (_, Face::Edge(_)) => Err(format!("element {} has no numbered edges; only a stair does", r.id)),
            // A component's lines are its family's reference planes, placed where it stands.
            (Some(Element::Component(c)), face) => {
                self.component_reference_lines(c).into_iter().find(|(f, _)| *f == face).map(|(_, l)| l).ok_or_else(|| {
                    format!(
                        "component {} has no such {} in plan: measure to its centre lines (`centre`, `across`) or to a reference \
                         plane of its family that stands upright and is a reference",
                        r.id,
                        face.name()
                    )
                })
            }
            (Some(e), Face::Plane(_)) => Err(format!("{} {} has no reference planes; only a component does", e.category(), r.id)),
            (Some(Element::Grid(g)), Face::Centre) => Ok((g.start, g.end)),
            (Some(Element::Grid(_)), _) => Err(format!("grid {} has no faces; measure to its line", r.id)),
            (Some(e @ (Element::Column(_) | Element::StructuralColumn(_))), face) => self.column_reference_line(e, face, r.id),
            (Some(Element::Wall(w)), face) => {
                let axis = walls::Axis::of(w);
                let (ext, int) = walls::faces(self, w);
                let (a, b) = match axis.radius() {
                    Some(_) if !matches!(face, Face::Start | Face::End) => {
                        return Err(format!("wall {}'s faces are arcs; measure to its start or its end, or its radius", r.id));
                    }
                    Some(_) => (0.0, axis.length()),
                    None => {
                        let along: Vec<f64> = walls::outline(self, self.elements.id(r.id).unwrap_or_default())
                            .iter()
                            .map(|p| (*p - w.start).dot(axis.tangent(0.0)))
                            .collect();
                        (along.iter().copied().fold(0.0, f64::min), along.iter().copied().fold(axis.length(), f64::max))
                    }
                };
                if let Some(off) = walls::reference_offset(self, w, face) {
                    let off = off.map_err(|e| format!("wall {}'s {}: {e}", r.id, face.name()))?;
                    return Ok((axis.at(a, off), axis.at(b, off)));
                }
                Ok(match face {
                    Face::Start => (axis.at(a, int), axis.at(a, ext)),
                    Face::End => (axis.at(b, int), axis.at(b, ext)),
                    _ => {
                        return Err(format!(
                            "wall {} has no across line; measure to its centre line, faces, core faces, layers or ends",
                            r.id
                        ));
                    }
                })
            }
            (Some(e @ (Element::Door(o) | Element::Window(o))), face) => {
                let what = format!("{} {}", e.category(), r.id);
                let (Some(w), Some(t)) = (self.wall(o.host), self.opening_type(e)) else {
                    return Err(format!("{what} has no wall or no type to measure"));
                };
                let (middle, _) = self.opening_middle(o);
                let along = match face {
                    Face::Centre => middle,
                    Face::Start => middle - t.width / 2.0,
                    Face::End => middle + t.width / 2.0,
                    Face::Left
                    | Face::Right
                    | Face::Across
                    | Face::Edge(_)
                    | Face::Plane(_)
                    | Face::Top
                    | Face::Bottom
                    | Face::CoreLeft
                    | Face::CoreRight
                    | Face::CoreCentre
                    | Face::Layer(_)
                    | Face::LayerInside(_) => {
                        return Err(format!("{what} has a centre and two jambs, start and end; measure to one of those"));
                    }
                };
                let (axis, (ext, int)) = (walls::Axis::of(w), walls::faces(self, w));
                Ok((axis.at(along, int), axis.at(along, ext)))
            }
            // A straight detail line: its line, or a short line square to it at either end.
            (Some(Element::DetailLine(l)), face) => {
                if l.curve.kind() != "line" {
                    return Err(format!(
                        "detail line {} is a {}; dimensions measure to straight ones (and radial ones to circles and arcs)",
                        r.id,
                        l.curve.kind()
                    ));
                }
                let (a, b) = (l.curve.start(), l.curve.end());
                let n = (b - a).unit().perp() * 100.0;
                match face {
                    Face::Centre => Ok((a, b)),
                    Face::Start => Ok((a - n, a + n)),
                    Face::End => Ok((b - n, b + n)),
                    Face::Left
                    | Face::Right
                    | Face::Across
                    | Face::Edge(_)
                    | Face::Plane(_)
                    | Face::Top
                    | Face::Bottom
                    | Face::CoreLeft
                    | Face::CoreRight
                    | Face::CoreCentre
                    | Face::Layer(_)
                    | Face::LayerInside(_) => Err(format!("detail line {} has a line and two ends; measure to one of those", r.id)),
                }
            }
            (Some(e), _) => Err(format!("{} {} isn't a wall, a door, a window, a column, a grid or a detail line", e.category(), r.id)),
            (None, _) => Err(format!("element {} doesn't exist", r.id)),
        }
    }

    /// The point a reference names: the end of its line it holds (`point`). A wall's centre line ends where its location
    /// line does, and a face where the wall's outline turns off it (a corner, mitred where walls join); a curved wall's
    /// faces are arcs, ending square to its ends; a detail line of any shape ends where it does.
    pub fn reference_point(&self, r: &Reference) -> Result<P2, String> {
        if let Some(link) = r.link {
            let (other, map) = self.link_map(link)?;
            return other.reference_point(&r.own()).map(map).map_err(|e| format!("in the linked model: {e}"));
        }
        let Some(end) = r.point else { return Err(format!("{} {} is measured to as a line", self.cat(r.id), self.shown(r.id))) };
        let pick = |(a, b): Line| match end {
            End::Start => a,
            End::End => b,
            End::Midpoint => (a + b) * 0.5,
        };
        match (self.elements.get(r.id), r.face) {
            // A core's or a layer's line ends where the wall's outline reaches along it.
            (Some(Element::Wall(_)), face) if face.of_layers() => self.reference_line(&Reference::line(r.id, face)).map(pick),
            (Some(Element::Wall(w)), face @ (Face::Centre | Face::Left | Face::Right)) => {
                let axis = walls::Axis::of(w);
                let (ext, int) = walls::faces(self, w);
                let off = match face {
                    Face::Left => ext,
                    Face::Right => int,
                    _ => (ext + int) / 2.0,
                };
                if axis.radius().is_some() && end == End::Midpoint {
                    return Ok(axis.at(axis.length() * 0.5, off));
                }
                if face == Face::Centre || axis.radius().is_some() {
                    return Ok(pick((axis.at(0.0, off), axis.at(axis.length(), off))));
                }
                let (a, b) = self.reference_line(&Reference::line(r.id, face))?;
                let u = (b - a).unit();
                let on: Vec<f64> = walls::outline(self, self.elements.id(r.id).unwrap_or_default())
                    .iter()
                    .filter(|p| (**p - a).cross(u).abs() <= 1e-6)
                    .map(|p| (*p - a).dot(u))
                    .collect();
                let (lo, hi) = (on.iter().copied().fold(f64::INFINITY, f64::min), on.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                if !(lo.is_finite() && hi.is_finite()) {
                    return Ok(pick((a, b)));
                }
                Ok(pick((a + u * lo, a + u * hi)))
            }
            (Some(Element::DetailLine(l)), Face::Centre) if end == End::Midpoint => Ok(l.curve.at(0.5)),
            (Some(Element::DetailLine(l)), Face::Centre) => Ok(pick((l.curve.start(), l.curve.end()))),
            _ => self.reference_line(&Reference::line(r.id, r.face)).map(pick),
        }
    }

    /// What a dimension measures to on `r`: its line, or, for a point, a line of no length there.
    pub fn reference_geometry(&self, r: &Reference) -> Result<Line, String> {
        match r.point {
            Some(_) => self.reference_point(r).map(|p| (p, p)),
            None => self.reference_line(r),
        }
    }

    /// The points dimensions measure to on element `id`: both ends of each of its reference lines (and of a detail
    /// line of any shape).
    pub fn reference_points(&self, id: impl Key) -> Vec<(Reference, P2)> {
        let id = self.guid(id);
        let faces: &[Face] = match self.elements.get(id) {
            Some(Element::Wall(_)) => &[Face::Centre, Face::Left, Face::Right],
            Some(Element::Column(_) | Element::StructuralColumn(_)) => &[Face::Centre, Face::Across, Face::Left, Face::Right],
            Some(Element::Door(_) | Element::Window(_)) => &[Face::Centre, Face::Start, Face::End],
            Some(Element::Grid(_) | Element::DetailLine(_)) => &[Face::Centre],
            _ => &[],
        };
        faces
            .iter()
            .flat_map(|&face| [End::Start, End::End].map(|point| Reference { id, face, point: Some(point), link: None }))
            .filter_map(|r| Some((r, self.reference_point(&r).ok()?)))
            .collect()
    }

    /// Of element `id`'s reference points, the one nearest `p`, and how far it is.
    pub fn endpoint_at(&self, id: impl Key, p: P2) -> Option<(Reference, f64)> {
        self.reference_points(id).into_iter().map(|(r, q)| (r, q.dist(p))).min_by(|x, y| x.1.total_cmp(&y.1))
    }

    /// The way an aligned or linear dimension measures, a unit vector: a linear one's `orient`; else square to its first
    /// line, or with only points, from its first point toward the next elsewhere. None while its points are in one place.
    pub fn measured_along(&self, d: &Dimension) -> Option<P2> {
        if let Some(o) = d.orient {
            return Some(o.along());
        }
        let geo: Vec<Line> = d.refs.iter().filter_map(|r| crate::drawing_plane::reference(self, d.view, r).ok()).collect();
        if let Some((a, b)) = geo.iter().find(|(a, b)| a.dist(*b) > 1e-9) {
            return Some((*b - *a).unit().perp());
        }
        let first = geo.first()?.0;
        geo.iter().map(|g| g.0).find(|p| p.dist(first) > 1e-6).map(|p| (p - first).unit())
    }

    /// The lines dimensions measure to on element `id`: a wall's centre line, faces and ends, a
    /// column's two centre lines and four faces, a door's or a window's centre and jambs, a grid's line.
    pub fn reference_lines(&self, id: impl Key) -> Vec<(Reference, Line)> {
        let id = self.guid(id);
        // A stair's edges in plan, each by its place.
        if let Some(Element::Stair(st)) = self.elements.get(id) {
            return crate::stairs::reference_edges(self, st)
                .into_iter()
                .enumerate()
                .map(|(i, l)| (Reference::line(id, Face::Edge(i as u32)), l))
                .collect();
        }
        // A component's: its family's reference planes where it stands.
        if let Some(Element::Component(c)) = self.elements.get(id) {
            return self.component_reference_lines(c).into_iter().map(|(face, l)| (Reference::line(id, face), l)).collect();
        }
        // A wall's core's and layers' lines, after its own.
        if let Some(Element::Wall(w)) = self.elements.get(id) {
            let mut faces = vec![Face::Centre, Face::Left, Face::Right, Face::Start, Face::End];
            faces.extend(walls::layer_references(self, w));
            return faces
                .into_iter()
                .filter_map(|face| {
                    let r = Reference::line(id, face);
                    Some((r, self.reference_line(&r).ok()?))
                })
                .collect();
        }
        let faces: &[Face] = match self.elements.get(id) {
            Some(Element::Column(_) | Element::StructuralColumn(_)) => {
                &[Face::Centre, Face::Across, Face::Left, Face::Right, Face::Start, Face::End]
            }
            Some(Element::Door(_) | Element::Window(_)) => &[Face::Centre, Face::Start, Face::End],
            Some(Element::Grid(_)) => &[Face::Centre],
            Some(Element::DetailLine(_)) => &[Face::Centre, Face::Start, Face::End],
            _ => &[],
        };
        faces
            .iter()
            .filter_map(|&face| {
                let r = Reference::line(id, face);
                Some((r, self.reference_line(&r).ok()?))
            })
            .collect()
    }

    /// Of element `id`'s reference lines that `keep` takes, the one nearest `p`, and how far it is.
    pub fn reference_at(&self, id: impl Key, p: P2, keep: impl Fn(Line) -> bool) -> Option<(Reference, f64)> {
        self.reference_lines(id)
            .into_iter()
            .filter(|(_, l)| keep(*l))
            .map(|(r, (a, b))| (r, geom::dist_to_segment(p, a, b)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
    }

    /// How far a point standing on `level` at `at` is from the nearest wall centre line or grid east, north, west and south
    /// of it (a straight wall the level's plan cuts, as far as it runs; a grid as far as it is drawn): the temporary
    /// dimensions of a column or a component. A line it stands on is no distance away, so the next one counts.
    pub fn clearances(&self, level: impl Key, at: P2) -> [Option<Clearance>; 4] {
        let lines = self.plan_lines(level);
        [P2(1.0, 0.0), P2(0.0, 1.0), P2(-1.0, 0.0), P2(0.0, -1.0)].map(|toward| nearest(&lines, at, toward))
    }

    /// How far straight wall `id`'s centre line stands from the nearest parallel wall centre line or grid to its left and to
    /// its right (counter-clockwise from the way it runs, and clockwise), measured square to it from its middle, as
    /// [`Model::clearances`] finds them on its level's plan: the temporary dimensions a selected wall moves by. None for a
    /// curved wall, or a side with no such line across from its middle.
    pub fn wall_clearances(&self, id: impl Key) -> [Option<Clearance>; 2] {
        let Some(w) = self.wall(id).filter(|w| w.arc == 0.0) else { return [None, None] };
        let (axis, (ext, int)) = (walls::Axis::of(w), walls::faces(self, w));
        let length = axis.length();
        if length <= TOL {
            return [None, None];
        }
        let middle = axis.at(length / 2.0, (ext + int) / 2.0);
        let u = (w.end - w.start) * (1.0 / w.start.dist(w.end));
        let me = self.guid(id);
        let lines: Vec<(Reference, Line)> = self
            .plan_lines(w.level)
            .into_iter()
            .filter(|(to, (a, b))| to.id != me && a.dist(*b) > TOL && u.cross((*b - *a) * (1.0 / a.dist(*b))).abs() < 1e-6)
            .collect();
        [P2(-u.1, u.0), P2(u.1, -u.0)].map(|toward| nearest(&lines, middle, toward))
    }

    /// The centre lines of the straight walls `level`'s plan cuts, and the grids, each as a reference to it: what temporary
    /// dimensions measure to. A selected wall's are found on every frame, so they are looked for among the grids and the
    /// walls whose heights may reach the plan's cut, from the lookup when it is made (not every element of a tower), in
    /// order of id as among every element.
    fn plan_lines(&self, level: impl Key) -> Vec<(Reference, Line)> {
        let line = |guid: Guid, e: &Element| match e {
            Element::Grid(g) => Some((Reference::line(guid, Face::Centre), (g.start, g.end))),
            Element::Wall(w) if self.straight_at(w, level) => {
                let (axis, (ext, int)) = (walls::Axis::of(w), walls::faces(self, w));
                let mid = (ext + int) / 2.0;
                Some((Reference::line(guid, Face::Centre), (axis.at(0.0, mid), axis.at(axis.length(), mid))))
            }
            _ => None,
        };
        match self.derived.made(&self.elements) {
            Some(look) => {
                let near: BTreeSet<Id> = look.grids().chain(look.walls_at(self.plan_range(level).cut)).collect();
                near.into_iter().filter_map(|id| line(self.guid(id), self.elements.get(id)?)).collect()
            }
            None => self.elements.with_guids().filter_map(|(_, guid, e)| line(guid, e)).collect(),
        }
    }

    /// The stretch of its wall's location line a door or window stands in, as distances along it: from the nearest face,
    /// on either side of its middle, of a wall that meets its wall (crossing it, or joined to it from either side) on the
    /// plan of its wall's level, else from the wall's start and to its end. What its temporary dimensions measure to, as
    /// Revit's do to wall faces. None on a curved wall.
    pub fn opening_span(&self, o: &Opening) -> Option<(f64, f64)> {
        // A panel opening fills its cell: it doesn't slide along its host.
        if o.cell.is_some() {
            return None;
        }
        let host = self.wall(o.host).filter(|w| w.arc == 0.0)?;
        let axis = walls::Axis::of(host);
        let length = axis.length();
        if length <= TOL {
            return None;
        }
        let (a, b) = (axis.at(0.0, 0.0), axis.at(length, 0.0));
        let along = |p: P2| (p - a).dot(b - a) / length;
        // A wall joined to it ends at its location line or at one of its faces.
        let (ext, int) = walls::faces(self, host);
        let reach = ext.abs().max(int.abs()) + TOL;
        let hits: Vec<f64> = self
            .elements
            .with_guids()
            .filter_map(|(_, id, e)| match e {
                Element::Wall(w) if id != o.host && self.straight_at(w, host.level) => Some(w),
                _ => None,
            })
            .flat_map(|w| {
                let (axis, (ext, int)) = (walls::Axis::of(w), walls::faces(self, w));
                [ext, int].map(|off| (axis.at(0.0, off), axis.at(axis.length(), off)))
            })
            .filter_map(|(p, q)| {
                let hit = geom::line_intersection(a, b, p, q)?;
                (geom::dist_to_segment(hit, p, q) <= reach).then(|| along(hit))
            })
            .collect();
        let (middle, _) = self.opening_middle(o);
        let start = hits.iter().copied().filter(|&t| t < middle).fold(0.0, f64::max);
        let end = hits.iter().copied().filter(|&t| t > middle).fold(length, f64::min);
        Some((start, end))
    }

    /// The offset halfway along opening `o`'s stretch of wall (`opening_span`), when `o` stands within `near` mm of it:
    /// where a door or window snaps as it's placed or dragged.
    pub fn centred(&self, o: &Opening, near: f64) -> Option<f64> {
        let (start, end) = self.opening_span(o)?;
        let middle = (start + end) / 2.0;
        // Its opening's middle there, which its offset is from its family's origin (`opening_middle`).
        let (at, _) = self.opening_middle(o);
        ((at - middle).abs() <= near).then_some(middle + (o.offset - at))
    }

    /// The circle a radial dimension measures on `r`: a round column's centre and radius, or a
    /// curved wall's, of its centre line or one of its faces.
    pub fn reference_arc(&self, r: &Reference) -> Result<(P2, f64), String> {
        let what = "a radial dimension measures round columns and curved walls";
        if r.link.is_some() {
            return Err(format!("{what} of the project's own, not of a linked model"));
        }
        match self.elements.get(r.id) {
            Some(e) if e.column().is_some() => match (e.column(), self.column_type(e)) {
                (Some(c), Some(t)) if t.round => Ok((c.at, t.width / 2.0)),
                _ => Err(format!("{} {} isn't round; {what}", e.category(), r.id)),
            },
            Some(Element::Wall(w)) => {
                let (axis, (ext, int)) = (walls::Axis::of(w), walls::faces(self, w));
                let off = match r.face {
                    Face::Left => ext,
                    Face::Right => int,
                    _ => (ext + int) / 2.0,
                };
                let c = axis.centre().ok_or_else(|| format!("wall {} is straight; {what}", r.id))?;
                Ok((c, axis.at(0.0, off).dist(c)))
            }
            Some(Element::DetailLine(l)) => match &l.curve {
                crate::curves::Curve::Circle { centre, radius } => Ok((*centre, *radius)),
                c => c
                    .segments()
                    .first()
                    .filter(|_| c.kind() == "arc")
                    .and_then(|s| Some((s.centre()?, s.radius()?)))
                    .ok_or_else(|| format!("detail line {} is a {}; {what}, circles and arcs", r.id, c.kind())),
            },
            Some(e) => Err(format!("{} {} isn't round; {what}", e.category(), r.id)),
            None => Err(format!("element {} doesn't exist", r.id)),
        }
    }

    /// The arc an arc length dimension measures along on `r`: its centre, its radius, the angle its start lies at from the
    /// centre and how far it sweeps (radians, counter-clockwise positive). A curved wall's centre line or one of its faces,
    /// or a detail line that is an arc.
    pub fn reference_sweep(&self, r: &Reference) -> Result<(P2, f64, f64, f64), String> {
        let what = "an arc length dimension measures along curved walls and arcs";
        if r.link.is_some() {
            return Err(format!("{what} of the project's own, not of a linked model"));
        }
        match self.elements.get(r.id) {
            Some(Element::Wall(w)) => {
                let axis = walls::Axis::of(w);
                let Some((c, radius, a0, sweep)) = axis.arc() else { return Err(format!("wall {} is straight; {what}", r.id)) };
                let off = match walls::reference_offset(self, w, r.face) {
                    Some(off) => off.map_err(|e| format!("wall {}'s {}: {e}", r.id, r.face.name()))?,
                    None => return Err(format!("wall {}'s ends are straight; {what}", r.id)),
                };
                Ok((c, radius - sweep.signum() * off, a0, sweep))
            }
            Some(Element::DetailLine(l)) => match &l.curve {
                crate::curves::Curve::Circle { .. } => Err(format!("detail line {} is a circle, which has no ends; {what}", r.id)),
                c => c
                    .segments()
                    .first()
                    .filter(|_| c.kind() == "arc")
                    .and_then(walls::Axis::arc)
                    .ok_or_else(|| format!("detail line {} is a {}; {what}", r.id, c.kind())),
            },
            Some(e) => Err(format!("{} {} isn't curved; {what}", e.category(), r.id)),
            None => Err(format!("element {} doesn't exist", r.id)),
        }
    }

    /// What an arc length dimension measures along: its arc ([`Model::reference_sweep`]), all of it, or with two points
    /// after it, from one to the other along it (either order). An error when a point isn't on the arc.
    pub fn arc_span(&self, d: &Dimension) -> Result<(P2, f64, f64, f64), String> {
        let Some(arc) = d.refs.first() else { return Err("an arc length dimension measures along an arc".into()) };
        let (c, radius, a0, sweep) = self.reference_sweep(arc)?;
        let points = &d.refs[1..];
        if points.is_empty() {
            return Ok((c, radius, a0, sweep));
        }
        let [p, q] = points else { return Err("an arc length dimension measures between two points on its arc, or all of it".into()) };
        let along = |r: &Reference| -> Result<f64, String> {
            let p = self.reference_point(r)?;
            let what = format!("{} {}'s {}", self.cat(r.id), self.shown(r.id), if r.point == Some(End::Start) { "start" } else { "end" });
            // How far round from the arc's start, the way it sweeps; on it, give or take a millimetre.
            let t = (sweep.signum() * ((p.1 - c.1).atan2(p.0 - c.0) - a0)).rem_euclid(TAU);
            let t = if t > sweep.abs() && TAU - t < 1.0 / radius.max(1.0) { 0.0 } else { t };
            if (p.dist(c) - radius).abs() > TOL || t > sweep.abs() + 1.0 / radius.max(1.0) {
                return Err(format!("{what} isn't on the arc it measures along"));
            }
            Ok(t.min(sweep.abs()))
        };
        let (s, e) = (along(p)?, along(q)?);
        Ok((c, radius, a0 + sweep.signum() * s.min(e), sweep.signum() * (s - e).abs()))
    }

    /// An angular dimension's arc: where its two lines meet, the angle (radians, counter-clockwise
    /// from east) of the ray it starts on, and how far it sweeps counter-clockwise to the other:
    /// the one of the four angles the lines make that holds `at`.
    pub fn angle_sector(&self, d: &Dimension) -> Option<(P2, f64, f64)> {
        let [r1, r2] = d.refs.as_slice() else { return None };
        let ((a, b), (c, e)) = (self.reference_line(r1).ok()?, self.reference_line(r2).ok()?);
        let o = geom::line_intersection(a, b, c, e)?;
        let at = d.at - o;
        let theta = at.1.atan2(at.0);
        let rays = |p: P2, q: P2| {
            let u = q - p;
            [u.1.atan2(u.0), (-u.1).atan2(-u.0)]
        };
        for s in rays(a, b) {
            for t in rays(c, e) {
                for (from, to) in [(s, t), (t, s)] {
                    let sweep = (to - from).rem_euclid(TAU);
                    if sweep < PI && (theta - from).rem_euclid(TAU) <= sweep {
                        return Some((o, from, sweep));
                    }
                }
            }
        }
        None
    }

    /// Which way a dimension's line runs, square to its first reference: eastward, or northward
    /// when it runs north and south. Then where its references cross it, in order that way: how
    /// far from `at`, and the reference's line.
    pub fn crossings(&self, d: &Dimension) -> (P2, Vec<(f64, Line)>) {
        let (n, stations) = self.stations(d);
        (n, stations.into_iter().map(|(s, l, _)| (s, l)).collect())
    }

    /// [`Model::crossings`], each with the reference it is of.
    pub fn stations(&self, d: &Dimension) -> (P2, Vec<(f64, Line, Reference)>) {
        let lines: Vec<(Line, Reference)> =
            d.refs.iter().filter_map(|r| Some((crate::drawing_plane::reference(self, d.view, r).ok()?, *r))).collect();
        let Some(n) = self.measured_along(d) else { return (P2(0.0, 0.0), Vec::new()) };
        let n = if n.0 < -1e-9 || (n.0.abs() <= 1e-9 && n.1 < 0.0) { n * -1.0 } else { n };
        let mut v: Vec<(f64, Line, Reference)> = lines
            .into_iter()
            .map(|((a, b), r)| {
                // A point is where it stands along the line; a line, where the dimension line crosses it.
                let c = if a.dist(b) <= 1e-9 { a } else { geom::line_intersection(d.at, d.at + n, a, b).unwrap_or(a) };
                ((c - d.at).dot(n), (a, b), r)
            })
            .collect();
        v.sort_by(|x, y| x.0.total_cmp(&y.0));
        (n, v)
    }

    /// The type dimension `d` draws in: its own, else (a type deleted while a command runs) one as a project starts with.
    pub fn dimension_type(&self, d: &Dimension) -> crate::dims::DimensionType {
        self.dimension_types.get(&d.type_name).cloned().unwrap_or_default()
    }

    /// What a dimension's numbers read, as its type and its own text say: each segment's length (a baseline string's
    /// from its first reference; an ordinate's, each witness line's, the first 0), an angle in degrees, a radius or a
    /// diameter after its type's symbol, an arc's length. Its prefix and suffix round each; its replacement stands for
    /// each; with equality, a string of more than one segment shows its type's equality text.
    pub fn dimension_labels(&self, d: &Dimension) -> Vec<String> {
        let t = self.dimension_type(d);
        let values = self.dimension_values(d);
        let length = |x: f64| t.length(self.units, self.decimals, x);
        let shown: Vec<String> = match d.kind {
            DimKind::Aligned | DimKind::Linear => {
                let sums = values.iter().scan(0.0, |sum, v| {
                    *sum += v;
                    Some(*sum)
                });
                match t.string {
                    crate::dims::DimString::Continuous => values.iter().map(|&v| length(v)).collect(),
                    crate::dims::DimString::Baseline => sums.map(length).collect(),
                    crate::dims::DimString::Ordinate => std::iter::once(0.0).chain(sums).map(length).collect(),
                }
            }
            DimKind::Angular => values.iter().map(|v| format!("{}°", (v * 100.0).round() / 100.0 + 0.0)).collect(),
            DimKind::Radial => values.iter().map(|&v| format!("{} {}", t.radius_symbol, length(v)).trim().to_string()).collect(),
            DimKind::Diameter => values.iter().map(|&v| format!("{} {}", t.diameter_symbol, length(v)).trim().to_string()).collect(),
            DimKind::ArcLength => values.iter().map(|&v| length(v)).collect(),
        };
        let equal = d.equality && values.len() > 1 && t.string == crate::dims::DimString::Continuous;
        shown
            .into_iter()
            .enumerate()
            .map(|(i, v)| match d.text(i, "replace") {
                _ if equal => t.equality_text.clone(),
                r if !r.is_empty() => r.to_string(),
                _ => format!("{}{v}{}", d.text(i, "prefix"), d.text(i, "suffix")),
            })
            .collect()
    }

    /// What number `i` of dimension `d` has over and under it.
    pub fn dimension_extra(&self, d: &Dimension, i: usize) -> (String, String) {
        (d.text(i, "above").to_string(), d.text(i, "below").to_string())
    }

    /// Which of dimension `d`'s numbers (as [`Model::dimension_labels`] counts them) is over point `p`: an aligned or a
    /// linear one's segment `p` lies across (an ordinate's witness line nearest it), else its only one.
    pub fn dimension_segment_at(&self, d: &Dimension, p: P2) -> usize {
        if !matches!(d.kind, DimKind::Aligned | DimKind::Linear) {
            return 0;
        }
        let (n, cross) = self.crossings(d);
        let s = (p - d.at).dot(n);
        let ss: Vec<f64> = cross.iter().map(|c| c.0).collect();
        let last = ss.len().saturating_sub(2);
        match self.dimension_type(d).string {
            crate::dims::DimString::Ordinate => {
                ss.iter().enumerate().min_by(|a, b| (a.1 - s).abs().total_cmp(&(b.1 - s).abs())).map_or(0, |(i, _)| i)
            }
            // The segment it is over: a baseline's lines are told by where each ends, the first end past the point.
            crate::dims::DimString::Baseline | crate::dims::DimString::Continuous => {
                ss.iter().skip(1).position(|&e| s <= e).unwrap_or(last).min(last)
            }
        }
    }

    /// What a dimension shows: an aligned one's lengths, segment by segment (west to east, or
    /// south to north); an angular one's angle, in degrees; a radial one's radius.
    pub fn dimension_values(&self, d: &Dimension) -> Vec<f64> {
        match d.kind {
            DimKind::Aligned | DimKind::Linear => self
                .crossings(d)
                .1
                .windows(2)
                .filter_map(|w| match w {
                    [x, y] => Some(y.0 - x.0),
                    _ => None,
                })
                .collect(),
            DimKind::Angular => self.angle_sector(d).map(|(_, _, sweep)| sweep.to_degrees()).into_iter().collect(),
            DimKind::Radial => d.refs.first().and_then(|r| self.reference_arc(r).ok()).map(|(_, r)| r).into_iter().collect(),
            DimKind::Diameter => d.refs.first().and_then(|r| self.reference_arc(r).ok()).map(|(_, r)| 2.0 * r).into_iter().collect(),
            DimKind::ArcLength => self.arc_span(d).ok().map(|(_, r, _, t)| r * t.abs()).into_iter().collect(),
        }
    }

    /// What a spot elevation placed in the plan of `level` at `p` reads: the highest top there of
    /// what stands on the level.
    pub fn spot_host(&self, level: impl Key, p: P2) -> Option<Id> {
        // A floor plan looks down, under the ceilings.
        let on = |id: &Id| {
            self.elements
                .get(id)
                .is_some_and(|e| self.level_of(e).is_some_and(|l| self.same(l, level)) && !matches!(e, Element::Ceiling(_)))
        };
        let tops = crate::view3d::tops_at(self, p);
        let highest = |of: &dyn Fn(&Id) -> bool| tops.iter().filter(|(id, _)| of(id)).max_by(|a, b| a.1.total_cmp(b.1)).map(|(id, _)| *id);
        // Where nothing of the level is, a toposurface: the ground as it was surveyed, which stands on no level.
        highest(&on).or_else(|| highest(&|id| matches!(self.elements.get(id), Some(Element::Toposurface(_)))))
    }

    /// What a spot elevation reads: in a plan, the top of its host at its point (none while its
    /// host isn't there); in a section or an elevation, its point's height.
    pub fn spot_value(&self, sp: &Spot) -> Option<f64> {
        // ponytail: builds every solid per spot, per drawing; share one set of solids if plans carry many spots.
        match self.elements.get(sp.view)? {
            Element::Level(_) | Element::PlanView(_) => crate::view3d::tops_at(self, sp.at).get(&self.elements.id(sp.host?)?).copied(),
            Element::Section(_) | Element::Elevation(_) => Some(sp.at.1),
            _ => None,
        }
    }

    /// What a spot elevation shows: its height from its origin, the Project Base Point or the Survey Point.
    pub fn spot_reads(&self, sp: &Spot) -> Option<f64> {
        self.spot_value(sp).map(|z| self.frames().elevation(z, sp.origin))
    }

    /// What a spot coordinate shows: in a plan, the east and north of its point from its type's origin.
    pub fn spot_coordinate(&self, sp: &Spot) -> Option<(f64, f64)> {
        self.spot_coordinate_reads(sp).map(|r| (r.east, r.north))
    }

    /// The links placed by base points or shared coordinates, loaded, whose remembered place isn't where they stand now, and
    /// where that is. None without a loaded link, without looking at the elements.
    pub fn links_moved(&self) -> Vec<(Id, Placed)> {
        if self.loaded.is_empty() {
            return Vec::new();
        }
        self.elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Link(l) if l.by != crate::link::By::Manual => {
                    let other = self.loaded.get(&l.path)?;
                    let (at, angle, raised) = crate::link::placement(self, l, other);
                    let now = Placed { at, angle, raised };
                    (l.placed != Some(now)).then_some((*id, now))
                }
                _ => None,
            })
            .collect()
    }

    /// The type spot coordinate `sp` draws in: its own, else (one from before types) the one its origin takes, else one as a
    /// project starts with.
    pub fn spot_coordinate_type(&self, sp: &Spot) -> crate::spots::SpotCoordinateType {
        let types = &self.spot_coordinate_types;
        sp.type_name
            .as_ref()
            .and_then(|n| types.get(n))
            .or_else(|| crate::spots::default_type(types, sp.origin).and_then(|n| types.get(n)))
            .cloned()
            .unwrap_or_default()
    }

    /// What spot coordinate `sp` reads, from its type's origin: in a plan, the east and north of its point, and the elevation
    /// of its host's top there (of the plan's level where it has none).
    pub fn spot_coordinate_reads(&self, sp: &Spot) -> Option<crate::spots::Reads> {
        let level = self.plan_level(sp.view)?;
        let origin = self.spot_coordinate_type(sp).origin;
        let (east, north) = self.frames().plan(sp.at.0, sp.at.1, origin);
        let z = match sp.host {
            Some(_) => self.spot_value(sp),
            None => Some(self.elevation(level)),
        };
        Some(crate::spots::Reads { east, north, elevation: z.map(|z| self.frames().elevation(z, origin)) })
    }

    /// Spot coordinate `sp`'s lines of text, as its type lays them.
    pub fn spot_coordinate_text(&self, sp: &Spot) -> Vec<String> {
        self.spot_coordinate_type(sp).lines(self.spot_coordinate_reads(sp), self.units)
    }

    /// A level's elevation as it is shown: from its elevation base.
    pub fn level_shown(&self, l: &Level) -> f64 {
        self.frames().elevation(l.elevation, l.elevation_base)
    }

    /// The spot elevation type `sp` is drawn in: its own, else the project's default, else one as a project starts with.
    pub fn spot_elevation_type(&self, sp: &Spot) -> crate::elevation_types::SpotElevationType {
        sp.type_name
            .as_ref()
            .and_then(|n| self.spot_elevation_types.get(n))
            .or_else(|| {
                crate::elevation_types::default_spot_type(&self.spot_elevation_types).and_then(|n| self.spot_elevation_types.get(n))
            })
            .cloned()
            .unwrap_or_default()
    }

    /// The type level `l`'s label is drawn in: its own, else the project's default, else one as a project starts with.
    pub fn level_type(&self, l: &Level) -> crate::elevation_types::LevelType {
        l.type_name
            .as_ref()
            .and_then(|n| self.level_types.get(n))
            .or_else(|| crate::elevation_types::default_level_type(&self.level_types).and_then(|n| self.level_types.get(n)))
            .cloned()
            .unwrap_or_default()
    }

    /// The type a section `v` is drawn in: its own, else the project's default.
    pub fn section_type(&self, v: &Section) -> crate::headings::SectionType {
        v.type_name
            .as_ref()
            .and_then(|n| self.section_types.get(n))
            .or_else(|| crate::headings::default_section_type(&self.section_types).and_then(|n| self.section_types.get(n)))
            .cloned()
            .unwrap_or_default()
    }

    /// The type an elevation `v` is drawn in: its own, else the project's default.
    pub fn elevation_type(&self, v: &Section) -> crate::headings::ElevationType {
        v.type_name
            .as_ref()
            .and_then(|n| self.elevation_types.get(n))
            .or_else(|| crate::headings::default_elevation_type(&self.elevation_types).and_then(|n| self.elevation_types.get(n)))
            .cloned()
            .unwrap_or_default()
    }

    /// A section's heading text: its type's label over `{number}`, `{name}` and `{type}`.
    pub fn section_heading_text(&self, v: &Section) -> String {
        let t = self.section_type(v);
        let mut values = BTreeMap::new();
        let number = v.number.as_deref().map(|n| t.numbering.format(n)).unwrap_or_default();
        values.insert("number", number);
        values.insert("name", v.name.clone());
        values.insert("type", v.type_name.clone().unwrap_or_else(|| crate::headings::DEFAULT_SECTION.to_string()));
        values.insert("scale", String::new());
        crate::headings::heading_text(t.heading.label.as_deref(), &values, v.name.clone())
    }

    /// An elevation's heading text: its type's label over `{number}`, `{name}` and `{type}`.
    pub fn elevation_heading_text(&self, v: &Section) -> String {
        let t = self.elevation_type(v);
        let mut values = BTreeMap::new();
        let number = v.number.as_deref().map(|n| t.numbering.format(n)).unwrap_or_default();
        values.insert("number", number);
        values.insert("name", v.name.clone());
        values.insert("type", v.type_name.clone().unwrap_or_else(|| crate::headings::DEFAULT_ELEVATION.to_string()));
        values.insert("scale", String::new());
        crate::headings::heading_text(t.heading.label.as_deref(), &values, v.name.clone())
    }

    /// A level's heading text: its type's label over `{name}`, `{level}`, `{value}`, `{elevation}`
    /// and `{type}`; none, its name and height.
    pub fn level_heading_text(&self, l: &Level) -> String {
        let t = self.level_type(l);
        let value = self.level_elevation_text(l);
        let mut values = BTreeMap::new();
        values.insert("name", l.name.clone());
        values.insert("level", l.name.clone());
        values.insert("value", value.clone());
        values.insert("elevation", format!("{}", self.level_shown(l)));
        values.insert("type", l.type_name.clone().unwrap_or_else(|| crate::elevation_types::DEFAULT_LEVEL.to_string()));
        values.insert("scale", String::new());
        let default = if t.show_name { format!("{} {}", l.name, value) } else { value };
        crate::headings::heading_text(t.heading.label.as_deref(), &values, default)
    }

    /// A spot elevation's heading text: its type's label over `{value}`, `{elevation}` and `{type}`.
    pub fn spot_heading_text(&self, sp: &Spot) -> String {
        let t = self.spot_elevation_type(sp);
        let value = self.elevation_text(sp);
        let mut values = BTreeMap::new();
        values.insert("value", value.clone());
        values.insert("elevation", self.spot_reads(sp).map(|z| format!("{z}")).unwrap_or_default());
        values.insert("type", sp.type_name.clone().unwrap_or_else(|| crate::elevation_types::DEFAULT_SPOT.to_string()));
        values.insert("scale", String::new());
        crate::headings::heading_text(t.heading.label.as_deref(), &values, value)
    }

    /// The annotation family a heading names, when it has one.
    pub fn heading_family<'a>(&'a self, h: &'a crate::headings::Heading) -> Option<&'a crate::family::Family> {
        let family = h.family.as_ref()?;
        self.families.get(&family.family).filter(|f| f.is_annotation())
    }

    /// A heading family's values: its instance parameters from `params`, the owner values its
    /// `bindings` read, and the heading's own text. What `family::annotation::marks` draws.
    pub fn heading_values(
        &self,
        h: &crate::headings::Heading,
        owner: &BTreeMap<&str, String>,
        default: &str,
    ) -> Result<BTreeMap<String, crate::family::Val>, String> {
        let Some(hf) = &h.family else { return Ok(BTreeMap::new()) };
        let family = self.families.get(&hf.family).ok_or_else(|| {
            let names: Vec<&str> = self.families.keys().map(String::as_str).collect();
            format!("there's no family `{}` (there are: {})", hf.family, names.join(", "))
        })?;
        if !family.is_annotation() {
            return Err(format!("family `{}` is a component's, not an annotation family", hf.family));
        }
        let type_name = hf.type_name(family);
        if !family.types.contains_key(type_name) {
            let names: Vec<&str> = family.types.keys().map(String::as_str).collect();
            return Err(format!("family `{}` has no type `{type_name}` (there are: {})", hf.family, names.join(", ")));
        }
        let value = |name: &str, text: &str| -> serde_json::Value {
            let kind = family.parameters.iter().find(|p| p.name == name).map(|p| p.kind);
            match kind {
                Some(k) if k.text() => serde_json::Value::String(text.to_string()),
                Some(crate::family::Kind::YesNo) => {
                    serde_json::Value::Bool(matches!(text.trim().to_ascii_lowercase().as_str(), "yes" | "true" | "1"))
                }
                Some(_) => text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(serde_json::Value::from)
                    .unwrap_or_else(|| serde_json::Value::String(text.to_string())),
                None => serde_json::Value::String(text.to_string()),
            }
        };
        let mut instance = BTreeMap::new();
        for (name, text) in &hf.params {
            instance.insert(name.clone(), value(name, text));
        }
        for (name, template) in &hf.bindings {
            let text = crate::headings::heading_text(Some(template), owner, String::new());
            instance.insert(name.clone(), value(name, &text));
        }
        let mut values = family.values(type_name, &instance)?;
        for (name, value) in owner {
            values.insert((*name).to_string(), crate::family::Val::Text(value.clone()));
        }
        values.insert(
            "heading_text".into(),
            crate::family::Val::Text(crate::headings::heading_text(h.label.as_deref(), owner, default.to_string())),
        );
        Ok(values)
    }

    /// Why a heading's family isn't usable, if it isn't: the family is annotation, its type exists,
    /// and each bound parameter is an instance text parameter.
    pub(crate) fn check_heading_family(&self, h: &crate::headings::Heading, who: &str) -> Result<(), String> {
        let Some(hf) = &h.family else { return Ok(()) };
        let family = self.families.get(&hf.family).ok_or_else(|| format!("{who}: there's no family `{}`", hf.family))?;
        if !family.is_annotation() {
            return Err(format!("{who}: family `{}` is a component's, not an annotation family", hf.family));
        }
        let type_name = hf.type_name(family);
        if !family.types.contains_key(type_name) {
            return Err(format!("{who}: family `{}` has no type `{type_name}`", hf.family));
        }
        for name in hf.params.keys() {
            if !family.parameters.iter().any(|p| p.name == *name) {
                return Err(format!("{who}: family `{}` has no parameter `{name}`", hf.family));
            }
        }
        for name in hf.bindings.keys() {
            let p = family
                .parameters
                .iter()
                .find(|p| p.name == *name)
                .ok_or_else(|| format!("{who}: family `{}` has no parameter `{name}`", hf.family))?;
            if !p.instance {
                return Err(format!("{who}: `{name}` is a type parameter; a binding needs an instance parameter"));
            }
            if !p.kind.text() {
                return Err(format!("{who}: `{name}` is {}, not text", p.kind.said()));
            }
        }
        Ok(())
    }

    /// The next free Arabic number for a new section.
    pub fn next_section_number(&self) -> String {
        let mut max = 0u32;
        for (_, e) in self.elements.iter() {
            if let Element::Section(v) = e
                && let Some(n) = v.number.as_deref().and_then(|n| n.trim().parse::<u32>().ok())
            {
                max = max.max(n);
            }
        }
        (max + 1).to_string()
    }

    /// The next free Cyrillic letter for a new elevation, skipping the type's exclusions.
    pub fn next_elevation_number(&self, t: &crate::headings::ElevationType) -> String {
        if let Some(n) = &t.numbering.next
            && !n.trim().is_empty()
        {
            return n.clone();
        }
        let used: BTreeSet<String> = self
            .elements
            .iter()
            .filter_map(|(_, e)| match e {
                Element::Elevation(v) => v.number.clone(),
                _ => None,
            })
            .collect();
        for c in crate::headings::CYRILLIC.chars() {
            if t.numbering.exclude.contains(&c) {
                continue;
            }
            let n = c.to_string();
            if !used.contains(&n) {
                return n;
            }
        }
        let first = crate::headings::CYRILLIC.chars().next().unwrap_or('А').to_string();
        let mut i = 2;
        loop {
            let n = format!("{first}{i}");
            if !used.contains(&n) {
                return n;
            }
            i += 1;
        }
    }

    /// A spot elevation's label: its height as its type reads it (`?` while it reads none).
    pub fn elevation_text(&self, sp: &Spot) -> String {
        let t = self.spot_elevation_type(sp);
        let Some(z) = self.spot_reads(sp) else { return "?".into() };
        let units = t.units.unwrap_or(self.units);
        let z = self.rounding.map_or(z, |digits| units.round_before(z, digits));
        t.format().text(z, self.units, self.decimals, &crate::elevation_types::spot_signs(self))
    }

    /// A level's label: its height as its type reads it.
    pub fn level_elevation_text(&self, l: &Level) -> String {
        let t = self.level_type(l);
        let units = t.units.unwrap_or(self.units);
        let z = self.level_shown(l);
        let z = self.rounding.map_or(z, |digits| units.round_before(z, digits));
        t.format().text(z, self.units, self.decimals, &crate::elevation_types::level_signs(self))
    }

    /// What a spot slope reads: in a plan, how steeply its host's top falls at its point, %, and which way, a unit vector
    /// downhill in plan (none on the level). None while its host isn't a floor or a roof there, or out of a plan.
    pub fn spot_slope(&self, sp: &Spot) -> Option<(f64, Option<P2>)> {
        if !matches!(self.elements.get(sp.view)?, Element::Level(_) | Element::PlanView(_)) {
            return None;
        }
        let plane = self.top_plane_at(sp.host?, sp.at)?;
        let fall = plane.g.length();
        Some((fall * 100.0, (fall > 1e-9).then(|| plane.g * (-1.0 / fall))))
    }

    /// The plane of floor or roof `id`'s top over plan point `q`: of the piece over it, or within a millimetre of one.
    pub fn top_plane_at(&self, id: impl Key, q: P2) -> Option<walls::Plane> {
        let near = |r: &[P2]| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        match self.elements.get(id)? {
            Element::Floor(f) => self.floor_faces(f).into_iter().find(|(r, _)| near(r)).map(|(_, p)| p),
            Element::Roof(r) => self.roof_prisms(r).into_iter().find(|(ring, ..)| near(ring)).map(|(_, _, top)| top),
            // The ground there: the toposolid's own facet, or its sub-division's, the highest where two meet.
            Element::Toposolid(t) => crate::site::cutfill::ground(self, t)
                .into_iter()
                .filter(|(r, _)| near(r))
                .map(|(_, p)| p)
                .max_by(|a, b| a.at(q).total_cmp(&b.at(q))),
            Element::Toposurface(t) => {
                let kept = self.toposurface_kept(t);
                kept.index.piece(&kept.pieces, q).map(|(_, plane)| *plane)
            }
            _ => None,
        }
    }

    /// What bounds the rooms of `level`: the centre lines of its walls, arcs as chords, and its room separation lines. A
    /// separation line drawn to a wall's face, as one drawn on a plan usually is, runs on to the wall's centre line, so it
    /// splits rooms measured there too. A parallel continuation at a straight wall's end joins across its cap instead.
    pub fn bounding_lines(&self, level: impl Key) -> Vec<(P2, P2)> {
        self.bounding_lines_in(level, Some(&walls::Index::new(self)))
    }

    /// [`Model::bounding_lines`], the walls' joins found through `index`, or among every wall without one.
    pub(crate) fn bounding_lines_in(&self, level: impl Key, index: Option<&walls::Index>) -> Vec<(P2, P2)> {
        let walls = self.wall_segments(&level, index, true);
        let mut lines: Vec<(P2, P2)> = walls.iter().map(|s| (s.start, s.end)).collect();
        for (a, b) in self.separators(level) {
            let (start, end) = (to_centre(b, a, &walls), to_centre(a, b, &walls));
            lines.push((start, end));
            for (from, drawn, extended) in [(b, a, start), (a, b, end)] {
                // Keep crossing extensions as before. A parallel end gets a short cap connection, so the separator
                // stays on its drawn line instead of tilting the whole room boundary towards the wall's centre.
                if drawn == extended
                    && let Some(centre) = parallel_wall_end(from, drawn, &walls)
                {
                    lines.push((drawn, centre));
                }
            }
        }
        lines
    }

    /// Centre lines of the walls that bound the rooms of `level`, arcs as chords.
    pub fn wall_lines(&self, level: impl Key) -> Vec<(P2, P2)> {
        self.wall_segments(&level, Some(&walls::Index::new(self)), false).into_iter().map(|s| (s.start, s.end)).collect()
    }

    /// The walls that bound the rooms of `level` (with `rooms`, those whose Room Bounding is on), by id.
    /// (Those whose heights reach the rooms' height, from the lookup when it is made; else among every element.)
    pub(crate) fn bounding_walls<'a>(&'a self, level: &'a impl Key, rooms: bool) -> impl Iterator<Item = Id> + 'a {
        let up = self.level(level).map_or(CUT_HEIGHT, |l| l.computation_height);
        let candidates: Box<dyn Iterator<Item = Id> + 'a> = match self.derived.made(&self.elements) {
            Some(look) => Box::new(look.walls_at(self.elevation(level) + up).into_iter()),
            None => Box::new(self.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(&id, _)| id)),
        };
        candidates.filter(move |&id| self.wall(id).is_some_and(|w| self.bounding(w, level) && (!rooms || w.room_bounding)))
    }

    /// The segments of [`Model::wall_lines`], each with half its wall's thickness and its eligible straight-wall end caps.
    /// With `rooms`, of the walls whose Room Bounding is on.
    /// Each wall's line found on its own, on every core.
    fn wall_segments(&self, level: &impl Key, index: Option<&walls::Index>, rooms: bool) -> Vec<WallSegment> {
        use rayon::prelude::*;
        let level = self.guid(*level);
        let keep = |w: &Wall| self.bounding(w, level) && (!rooms || w.room_bounding);
        let walls: Vec<(Id, f64, bool)> = self
            .bounding_walls(&level, rooms)
            .filter_map(|id| {
                let wall = self.wall(id)?;
                Some((id, self.thickness(wall) / 2.0, wall.arc == 0.0))
            })
            .collect();
        let each: Vec<Vec<WallSegment>> = walls
            .into_par_iter()
            .map(|(id, half, straight)| {
                let line = walls::centre_line_filtered(self, id, index, &keep);
                line.windows(2)
                    .enumerate()
                    .filter_map(|(i, s)| {
                        s.first().zip(s.get(1)).map(|(a, b)| WallSegment {
                            start: *a,
                            end: *b,
                            half,
                            // A curved wall's chord direction is not its actual end-cap tangent.
                            caps: [straight && i == 0, straight && i + 2 == line.len()],
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        each.into_iter().flatten().collect()
    }

    /// The faces of the walls that bound the rooms of `level`: the edges of their outlines. Room separation lines
    /// aren't among them: a floor or a ceiling picked inside the walls runs past them.
    pub fn face_lines(&self, level: impl Key) -> Vec<(P2, P2)> {
        self.face_lines_in(level, Some(&walls::Index::new(self)), false)
    }

    /// [`Model::face_lines`] (with `rooms`, of the walls whose Room Bounding is on), the walls' joins found through `index`.
    pub(crate) fn face_lines_in(&self, level: impl Key, index: Option<&walls::Index>, rooms: bool) -> Vec<(P2, P2)> {
        let keep = |w: &Wall| self.bounding(w, level) && (!rooms || w.room_bounding);
        self.bounding_walls(&level, rooms)
            .flat_map(|id| geom::ring_edges(&walls::outline_filtered(self, id, index, &keep)).collect::<Vec<_>>())
            .collect()
    }

    /// The room separation lines on `level`.
    pub fn separators(&self, level: impl Key) -> Vec<(P2, P2)> {
        let level = self.guid(level);
        let line = |e: &Element| match e {
            Element::RoomSeparator(rs) if self.same(rs.level, level) => Some((rs.start, rs.end)),
            _ => None,
        };
        // What points at the level, from the lookup when it is made: in order of id, as among every element.
        match self.derived.made(&self.elements) {
            Some(look) => {
                let ids: BTreeSet<Id> = look.referrers(&level).collect();
                ids.into_iter().filter_map(|id| line(self.elements.get(id)?)).collect()
            }
            None => self.elements.values().filter_map(line).collect(),
        }
    }

    /// A room's boundary, from the walls around its point, where the project measures rooms (`room_area`). `None` when it
    /// isn't enclosed. To ask about many rooms, ask one [`Rooms`](crate::rooms::Rooms): it finds each level's once.
    pub fn room_region(&self, r: &Room) -> Option<Region> {
        self.room_region_at(r, self.room_area)
    }

    /// A room's boundary measured at `at`: the walls' centre lines (Revit's "At wall centerline") or their faces ("At wall
    /// finish": the area inside the walls, which Brazilian codes call área útil).
    pub fn room_region_at(&self, r: &Room, at: RoomArea) -> Option<Region> {
        self.room_bound(r, at).ok()
    }

    /// A room's boundary measured at `at`, or why it has none. A frozen room's is the one it keeps, found from nothing; else
    /// the loop round its point, unless a room placed before it already has its point in that loop: two rooms can't share a
    /// space, so the later is left unbounded, as Revit's redundant room. To ask about many rooms, ask one
    /// [`Rooms`](crate::rooms::Rooms).
    pub fn room_bound(&self, r: &Room, at: RoomArea) -> Result<Region, Unbound> {
        crate::rooms::Rooms::new(self).bound(r, at)
    }

    /// The room on `r`'s level, placed before it (of a lower id; any, for a room not yet in the model), whose point lies in
    /// `g`: the room that has the space `g` is.
    pub fn room_before(&self, r: &Room, g: &Region) -> Option<Id> {
        crate::rooms::Rooms::new(self).before(r, g)
    }

    /// What a room covers in plan: its boundary's outer ring where the project measures rooms, or, unbounded, a square
    /// [`UNBOUNDED_ROOM`] mm a side round its point, as Revit shows a room in no enclosed region. Whether it is bounded.
    pub fn room_outline(&self, r: &Room) -> (Vec<P2>, bool) {
        crate::rooms::Rooms::new(self).outline(r)
    }

    /// The room-bounding wall whose body a room's point lies in, when rooms are measured at `at` the finish faces. There the
    /// faces of a wall close its body into a loop of its own, so a point inside a wall would make a room of the wall. At the
    /// centre lines nothing closes a wall's body, so there is nothing to refuse.
    pub fn wall_holding(&self, r: &Room, at: RoomArea) -> Option<Id> {
        crate::rooms::Rooms::new(self).holding(r, at)
    }

    /// A room's bottom and top: its level's elevation plus its base offset, and its upper limit's (its level's, when it
    /// has none) plus its limit offset.
    pub fn room_span(&self, r: &Room) -> (f64, f64) {
        (self.elevation(r.level) + r.base_offset, self.elevation(r.top_level.unwrap_or(r.level)) + r.limit_offset)
    }

    /// A room's Unbounded Height: from its bottom up to its top (`room_span`).
    pub fn room_height(&self, r: &Room) -> f64 {
        let (bottom, top) = self.room_span(r);
        top - bottom
    }

    /// How `wall` measures a room under the project's setting.
    pub fn wall_area(&self, wall: &Wall) -> WallArea {
        match self.room_area {
            RoomArea::Centre => WallArea::Centre,
            RoomArea::Finish => WallArea::Finish,
            RoomArea::Wall => self.each_wall_area(wall),
        }
    }

    /// How `wall` measures a room when the project measures each wall as it says: its own value, or the project's last
    /// centre/finish setting.
    pub fn each_wall_area(&self, wall: &Wall) -> WallArea {
        wall.room_area.unwrap_or(self.room_area_default)
    }

    /// Whether the desktop may edit a wall's own measurement: only when the project measures rooms by wall.
    pub fn wall_area_editable(&self) -> bool {
        self.room_area == RoomArea::Wall
    }

    /// Frozen rooms that keep no boundary yet are given the one they have now; rooms no longer frozen let theirs go. The
    /// engine calls it after every command, so freezing is a field like any other (`modify {frozen: true}`).
    pub fn keep_rooms(&mut self) {
        let changed: Vec<(Id, Option<Kept>)> = self
            .elements
            .iter()
            .filter_map(|(&id, e)| match e {
                Element::Room(r) if r.frozen && r.kept.is_none() => Some((
                    id,
                    Some(Kept {
                        centre: self.room_region_at(r, RoomArea::Centre),
                        finish: self.room_region_at(r, RoomArea::Finish),
                        each_wall: self.room_region_at(r, RoomArea::Wall),
                    }),
                )),
                Element::Room(r) if !r.frozen && r.kept.is_some() => Some((id, None)),
                _ => None,
            })
            .collect();
        for (id, kept) in changed {
            if let Some(Element::Room(r)) = self.elements.get_mut(id) {
                r.kept = kept;
            }
        }
    }

    /// The lines rooms on `level` are found among, measured at `at`.
    /// Room-bounding walls (their centre lines, or their faces) and separation lines, and the faces of room-bounding
    /// columns either way, a column having no centre line to measure to.
    pub fn room_lines(&self, level: impl Key, at: RoomArea) -> Vec<(P2, P2)> {
        self.room_lines_in(level, at, Some(&walls::Index::new(self)))
    }

    /// [`Model::room_lines`], the walls' joins found through `index`, or among every wall without one.
    pub(crate) fn room_lines_in(&self, level: impl Key, at: RoomArea, index: Option<&walls::Index>) -> Vec<(P2, P2)> {
        let level = self.guid(level);
        let mut lines = match at {
            RoomArea::Centre => self.bounding_lines_in(level, index),
            RoomArea::Finish => {
                let mut lines = self.face_lines_in(level, index, true);
                lines.extend(self.separators(level));
                lines
            }
            RoomArea::Wall => return self.each_wall_room_lines_in(level, index),
        };
        for o in self.bounding_columns(level) {
            lines.extend(geom::ring_edges(&o));
        }
        lines
    }

    /// The rings of the room-bounding walls of `level` that measure rooms at `at`: what a plan keeps to tell a point in a
    /// wall from a point in a room. `Finish` is every wall at its finish face, whatever the project's setting; `Wall` is
    /// the walls whose own way is the finish; `Centre` closes none.
    pub(crate) fn room_rings_in(&self, level: impl Key, at: RoomArea, index: Option<&walls::Index>) -> Vec<(Id, Vec<P2>)> {
        let level = self.guid(level);
        use rayon::prelude::*;
        let keep = |w: &Wall| self.bounding(w, level) && w.room_bounding;
        let ids: Vec<Id> = self
            .bounding_walls(&level, true)
            .filter(|id| match at {
                RoomArea::Centre => false,
                RoomArea::Finish => true,
                RoomArea::Wall => self.wall(*id).is_some_and(|w| self.each_wall_area(w) == WallArea::Finish),
            })
            .collect();
        ids.into_par_iter().map(|id| (id, walls::outline_filtered(self, id, index, &keep))).collect()
    }

    /// The lines rooms of `level` are found among when each wall says how it measures: a centre line for a wall measured
    /// there, its finish faces (with the caps that close a free end) for one measured at its finish.
    ///
    /// A finish face is run on to the chosen boundary of the wall it meets — a neighbour's centre line or its finish face —
    /// so a mixed corner closes as one corner and not a step. Room separation lines, drawn to a face, are run on to the
    /// chosen boundary of the wall they reach too.
    fn each_wall_room_lines_in(&self, level: Guid, index: Option<&walls::Index>) -> Vec<(P2, P2)> {
        let keep = |w: &Wall| self.bounding(w, level) && w.room_bounding;
        // Every chosen boundary, and the half-thickness of the wall it belongs to: what a face or a separator runs to.
        let mut lines: Vec<(P2, P2)> = Vec::new();
        let mut chosen: Vec<(P2, P2)> = Vec::new();
        let mut faces: Vec<usize> = Vec::new();
        let mut half = 0.0_f64;
        for id in self.bounding_walls(&level, true) {
            let Some(w) = self.wall(id) else { continue };
            half = half.max(self.thickness(w) / 2.0);
            match self.each_wall_area(w) {
                WallArea::Centre => {
                    for seg in walls::centre_line_filtered(self, id, index, &keep).windows(2) {
                        if let [a, b] = seg {
                            lines.push((*a, *b));
                            chosen.push((*a, *b));
                        }
                    }
                }
                WallArea::Finish => {
                    let ring = walls::outline_filtered(self, id, index, &keep);
                    let axis = (w.arc == 0.0).then(|| (w.end - w.start).unit());
                    for (a, b) in geom::ring_edges(&ring) {
                        let i = lines.len();
                        let long_enough = a.dist(b) > self.thickness(w) * 0.5;
                        let face = axis.is_some_and(|axis| long_enough && (b - a).unit().cross(axis).abs() <= 1e-9);
                        lines.push((a, b));
                        if face {
                            faces.push(i);
                            chosen.push((a, b));
                        }
                    }
                }
            }
        }
        // A finish face runs to the chosen boundary it meets (the same pass the separators use below); a cap does not.
        let reach = 4.0 * half + 100.0;
        let mut extra: Vec<(P2, P2)> = Vec::new();
        for &i in &faces {
            let (a, b) = lines[i];
            for (p, from) in [(a, b), (b, a)] {
                if let Some(hit) = self.run_to_chosen(p, from, &chosen, reach) {
                    extra.push((p, hit));
                }
            }
        }
        lines.extend(extra);
        for (a, b) in self.separators(level) {
            let a = self.run_to_chosen(a, b, &chosen, reach).unwrap_or(a);
            let b = self.run_to_chosen(b, a, &chosen, reach).unwrap_or(b);
            lines.push((a, b));
        }
        for o in self.bounding_columns(level) {
            lines.extend(geom::ring_edges(&o));
        }
        lines
    }

    /// Where the line from `from` through `p` first meets one of `chosen` beyond `p`, within `reach`; none when it meets
    /// nothing there. Used to carry a finish face or a separation line on to the boundary the wall it reaches is measured by.
    fn run_to_chosen(&self, p: P2, from: P2, chosen: &[(P2, P2)], reach: f64) -> Option<P2> {
        let way = (p - from).unit();
        if !way.is_finite() {
            return None;
        }
        chosen
            .iter()
            .filter_map(|&(c, d)| {
                let hit = geom::line_intersection(p, p + way, c, d)?;
                let t = (hit - p).dot(way);
                (t > TOL && t <= reach && geom::dist_to_segment(hit, c, d) <= 1.0).then_some((t, hit))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, hit)| hit)
    }

    /// What a detail line, a filled region or a text note must be, wherever it is: in a view or in a detail group.
    fn annotation_ok(&self, who: &str, e: &Element) -> Result<(), String> {
        match e {
            Element::Table(t) => {
                point(who, t.at)?;
                crate::table::check(self, t)?;
            }
            Element::GraphicLegend(g) => {
                point(who, g.at)?;
                crate::table::check_graphic_legend(self, g)?;
            }
            Element::Text(n) => {
                point(who, n.at)?;
                let len = n.text.chars().count();
                if len > crate::text::MAX_NOTE {
                    return Err(format!("{who}: its text is {len} characters long; a note holds up to {}", crate::text::MAX_NOTE));
                }
                if n.text.trim().is_empty() {
                    return Err(format!("{who}: a text note needs text"));
                }
                if n.size.is_some() {
                    return Err(format!("{who}: a note's size is its text type's; give it a `type` of that size (text_type makes one)"));
                }
                if !self.text_types.contains_key(&n.type_name) {
                    let there: Vec<&str> = self.text_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no text type `{}` (there are: {})", n.type_name, there.join(", ")));
                }
                crate::text::check_runs(who, &n.runs, len)?;
                coord(&format!("{who} angle"), n.angle)?;
                if let Some(l) = n.leader {
                    point(&format!("{who} leader"), l)?;
                }
            }
            Element::Annotation(a) => {
                point(who, a.at)?;
                coord(&format!("{who} angle"), a.angle)?;
                let f = self.families.get(&a.family).ok_or_else(|| {
                    let names: Vec<&str> = self.families.keys().map(String::as_str).collect();
                    format!("{who}: family `{}` doesn't exist (there are: {})", a.family, names.join(", "))
                })?;
                if f.is_title_block() {
                    // As Revit's: on a sheet, at its paper's origin, one a sheet.
                    if self.sheet(a.view).is_none() {
                        return Err(format!("{who}: family `{}` is a title block's, which goes on a sheet", a.family));
                    }
                    if a.at != P2(0.0, 0.0) || a.angle != 0.0 || a.mirrored {
                        return Err(format!(
                            "{who}: a title block stands at its sheet's origin, unturned: it can't be moved, rotated or mirrored"
                        ));
                    }
                } else if !f.is_symbol() {
                    return Err(format!(
                        "{who}: family `{}` is a component's, not an annotation family (its category is not `annotation`)",
                        a.family
                    ));
                } else if a.order != 0 && !f.is_detail_item() {
                    return Err(format!(
                        "{who}: family `{}` is a Generic Annotation's, which draws over the detail elements: only a detail item has a draw order",
                        a.family
                    ));
                }
                // A title block may hold a value of a project parameter for title blocks it hasn't of its own.
                let project_own =
                    |k: &str| f.is_title_block() && self.parameters.get(k).is_some_and(|p| p.categories.iter().any(|c| c == "titleblock"));
                if let Some(k) = a.params.keys().find(|k| !f.parameters.iter().any(|p| p.name == **k) && !project_own(k)) {
                    let names: Vec<&str> = f.parameters.iter().map(|p| p.name.as_str()).collect();
                    return Err(format!("{who}: `{k}` isn't a parameter of `{}` (there are: {})", a.family, names.join(", ")));
                }
                match (f.line_based, a.end) {
                    (true, None) => {
                        return Err(format!(
                            "{who}: family `{}` is line-based: it runs between two points, `at` and `end`; give its `end`",
                            a.family
                        ));
                    }
                    (false, Some(_)) => {
                        return Err(format!(
                            "{who}: family `{}` isn't line-based: it is placed by one point, `at`, and takes no `end`",
                            a.family
                        ));
                    }
                    (true, Some(e)) => {
                        point(&format!("{who} end"), e)?;
                        let l = a.length().unwrap_or(0.0);
                        if l.is_nan() || l < MIN_DETAIL_LENGTH {
                            return Err(format!(
                                "{who}: its two points are {l} mm apart: a line-based detail item runs at least {MIN_DETAIL_LENGTH} mm long"
                            ));
                        }
                        if a.angle != 0.0 {
                            return Err(format!(
                                "{who}: a line-based detail item takes no `angle`: it points from `at` to `end`; move its `end` to turn it"
                            ));
                        }
                        if a.params.contains_key(crate::family::options::LENGTH) {
                            return Err(format!(
                                "{who}: a line-based detail item's `Length` is the distance between its points: move its `end` instead"
                            ));
                        }
                    }
                    (false, None) => {}
                }
                self.family_values_ok(who, &a.family, f, &a.given())?;
                let values = f.values(&a.type_name, &a.given()).map_err(|e| format!("{who}: {e}"))?;
                crate::family::annotation::marks(f, &values).map_err(|e| format!("{who}: {e}"))?;
            }
            Element::DetailLine(l) => {
                l.check(who)?;
                if !self.line_styles.contains_key(&l.style) {
                    let there: Vec<&str> = self.line_styles.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no line style `{}` (there are: {})", l.style, there.join(", ")));
                }
            }
            Element::FilledRegion(r) => {
                point(&format!("{who} pattern origin"), r.pattern_origin)?;
                coord(&format!("{who} pattern angle"), r.pattern_angle)?;
                crate::sketch::check(who, &r.sketch)?;
                if r.sketch.is_empty() {
                    return Err(format!("{who}: a region's sketch has no lines; it needs a loop of them (a circle is one)"));
                }
                if let Err(problems) = crate::sketch::solve(&r.sketch) {
                    let said = crate::sketch::say(&problems, &crate::sketch::namer(&r.sketch));
                    return Err(format!("{who}: its sketch doesn't close into loops: {said}"));
                }
                if !self.region_types.contains_key(&r.type_name) {
                    let there: Vec<&str> = self.region_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no filled region type `{}` (there are: {})", r.type_name, there.join(", ")));
                }
                if let Some(st) = &r.line_style
                    && !self.line_styles.contains_key(st)
                {
                    return Err(format!("{who}: there's no line style `{st}`"));
                }
                if let Some((i, st)) = r
                    .sketch
                    .iter()
                    .enumerate()
                    .find_map(|(i, l)| l.style.as_ref().filter(|st| !self.line_styles.contains_key(*st)).map(|st| (i, st)))
                {
                    return Err(format!("{who}: boundary line {i} is drawn in `{st}`, and there's no such line style"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// What is amiss in the model but doesn't make it wrong: soft issues, said so they can be fixed. `check` refuses a model;
    /// these it accepts. A room the walls no longer close; two elements Join Geometry joined that no longer meet; a component off the face it is hosted on; a family of lighting, outlets or switches in use that holds no
    /// connector, so its devices count as a load of zero (a family of plan symbols alone, a symbol set's, is no device).
    pub fn warnings(&self) -> Vec<String> {
        let rooms = crate::rooms::Rooms::new(self);
        let mut out: Vec<String> = self
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Room(r) => match rooms.bound(r, self.room_area) {
                    Ok(_) => None,
                    Err(Unbound::NotEnclosed) => {
                        Some(format!("room {id} ({} {}) is not enclosed: the walls around it no longer close", r.number, r.name))
                    }
                    Err(Unbound::Shared(other)) => Some(format!(
                        "room {id} ({} {}) is in the space room {} has; two rooms can't share one, so it is unbounded: delete one, \
                         or part them with a room separation line",
                        r.number,
                        r.name,
                        self.shown(other)
                    )),
                },
                _ => None,
            })
            .collect();
        let mut bare: BTreeMap<&str, usize> = BTreeMap::new();
        for e in self.elements.values() {
            if let Element::Component(c) = e
                && let Some(f) = self.families.get(&c.family)
                && f.category.electrical_device()
                && f.connectors.is_empty()
                // A family of plan symbols alone (a symbol set's) is notation, not a device that draws a load.
                && !(f.forms.is_empty() && !f.symbols.is_empty())
            {
                *bare.entry(c.family.as_str()).or_default() += 1;
            }
        }
        out.extend(bare.into_iter().map(|(n, k)| {
            format!(
                "family `{n}` has no connector, so its {k} placed device{} count{} as a load of zero: give it one with `family` `connectors`",
                if k == 1 { "" } else { "s" },
                if k == 1 { "s" } else { "" }
            )
        }));
        // A joint that wants a fitting and has none (a run too short for its take-off, no rule for the size): left mitred.
        out.extend(crate::routing::solve::warnings(self));
        // A face-hosted component its face no longer reaches (Revit's lost association): it keeps to the face's plane.
        out.extend(self.off_their_faces().into_iter().map(|(id, on)| {
            format!(
                "component {id} is off its host's face ({on}): it stays on the face's plane carried on; move it back onto the \
                 face, or put it on another work plane with `edit_work_plane`"
            )
        }));
        // A pair Join Geometry joined that an edit has parted (T23): kept, cutting nothing. Walls found through one index.
        let mut join_index = None;
        for (id, e) in self.elements.iter() {
            for g in e.joined_by() {
                let Some(by) = self.elements.id(*g) else { continue };
                // A curtain wall's own solid isn't drawn, so a join with one cuts nothing (its type became a curtain one after).
                if let Some(why) = self.curtain_refusal(*id).or_else(|| self.curtain_refusal(by)) {
                    out.push(format!(
                        "{} and {} are joined, but {why}: the join cuts nothing; take it off with `unjoin_geometry`",
                        self.shown(by),
                        self.shown(*id)
                    ));
                    continue;
                }
                let index = join_index.get_or_insert_with(|| self.wall_index());
                if !crate::view3d::meets(self, by, *id, Some(index)) {
                    out.push(format!(
                        "{} and {} are joined but no longer meet, so the join cuts nothing: move them back together, or take the \
                         join off with `unjoin_geometry`",
                        self.shown(by),
                        self.shown(*id)
                    ));
                }
            }
            // When the wall type changes to a curtain wall its panels replace the solid that was cut.
            let Element::Wall(w) = e else { continue };
            if w.void_cuts.is_empty() {
                continue;
            }
            let Some(why) = self.curtain_refusal(*id) else { continue };
            for g in &w.void_cuts {
                let Some(by) = self.elements.id(*g) else { continue };
                out.push(format!(
                    "{} is cut by {} with Cut Geometry, but {why}: the cut cuts nothing; take it off with `uncut_geometry`",
                    self.shown(*id),
                    self.shown(by)
                ));
            }
        }
        // A wall whose type has no thickness has no side area: say so, rather than show 0.
        out.extend(self.elements.iter().filter_map(|(id, e)| match e {
            Element::Wall(w) if self.thickness(w) <= 0.0 => Some(if self.types.wall.contains_key(&w.type_name) {
                format!("wall {id}: type `{}` has no thickness, so its area and volume are unknown", w.type_name)
            } else {
                format!("wall {id}: type `{}` isn't in the project, so its area and volume are unknown: choose a wall type", w.type_name)
            }),
            _ => None,
        }));
        // A roof whose faces can't be found has no area or volume either.
        out.extend(self.elements.iter().filter_map(|(id, e)| {
            match e {
                Element::Roof(r) => self
                    .roof_pieces(r)
                    .err()
                    .map(|why| format!("roof {id}: its faces can't be found ({why}), so its area and volume are unknown")),
                _ => None,
            }
        }));
        out.extend(walls::sweeps::reveals::warnings(self));
        out.extend(crate::electrical::circuit_warnings(self));
        out.extend(crate::curtain::malformed_walls(self).into_iter().map(|id| format!("curtain wall {id}: {}", crate::curtain::MALFORMED)));
        out
    }

    /// A stair type's rules: its sizes and its rules' ranges, the patterns and materials it names, and a construction that
    /// can be built. [`Model::check`] holds every type to them; an import tries a type it reads before it takes it.
    pub fn check_stair_type(&self, n: &str, t: &StairType) -> Result<(), String> {
        let parts = [
            ("waist", t.waist),
            ("tread_thickness", t.tread_thickness),
            ("riser_thickness", t.riser_thickness),
            ("nosing", t.nosing),
            ("stringer_width", t.stringer_width),
            ("stringer_depth", t.stringer_depth),
            ("carriage_width", t.carriage_width),
            ("carriage_depth", t.carriage_depth),
            ("post", t.post),
            ("tread_cover", t.tread_cover),
            ("riser_cover", t.riser_cover),
            ("cover_nosing", t.cover_nosing),
            ("cover_side", t.cover_side),
        ];
        for (what, v) in parts {
            if !(0.0..=5000.0).contains(&v) {
                return Err(format!("stair type `{n}`: `{what}` is 0 to 5000 mm, not {v}"));
            }
        }
        for (what, v) in t.rules.each() {
            if v.is_some_and(|v| !(0.0..=100_000.0).contains(&v)) {
                return Err(format!("stair type `{n}`: its rule `{what}` is 0 to 100000, or off"));
            }
        }
        let r = &t.rules;
        let pairs = [
            ("riser", r.riser_min, r.riser_max),
            ("going", r.going_min, r.going_max),
            ("step", r.step_min, r.step_max),
            ("ratio", r.ratio_min, r.ratio_max),
            ("sum", r.sum_min, r.sum_max),
            ("pitch", r.pitch_min, r.pitch_max),
        ];
        for (what, low, high) in pairs {
            if let (Some(low), Some(high)) = (low, high)
                && low > high
            {
                return Err(format!("stair type `{n}`: its rule `{what}_min`, {low}, is over `{what}_max`, {high}"));
            }
        }
        for (what, name) in [("line_visible", &t.line_visible), ("line_hidden", &t.line_hidden), ("fill", &t.fill)] {
            if name.chars().count() > MAX_TEXT {
                return Err(format!("stair type `{n}`: `{what}` names a pattern in {MAX_TEXT} characters at most"));
            }
        }
        for (what, name) in [("material", &t.material), ("cover_material", &t.cover_material)] {
            if !name.is_empty() && !self.materials.contains_key(name) {
                return Err(format!("stair type `{n}`: `{what}` `{name}` isn't in the library; add it with `material`"));
            }
        }
        if t.profile == StepProfile::Slanted && (!t.monolithic() || t.nosing <= 0.0) {
            return Err(format!(
                "stair type `{n}`: only a monolithic stair can have slanted risers, and they lean back by the `nosing`, so give it a nosing too"
            ));
        }
        if t.construction.is_none() && t.waist == 0.0 && t.tread_thickness == 0.0 {
            return Err(format!(
                "stair type `{n}` has neither a `waist` (a slab under its steps) nor a `tread_thickness` (treads standing free)"
            ));
        }
        Ok(())
    }

    /// A file that names a line pattern it doesn't hold: the reference draws solid again, and the warnings say what was
    /// replaced, so such a file opens instead of failing (issue 566). A command still refuses, as ever: a file is read
    /// kindly, a command strictly.
    pub fn repair_line_patterns(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        for (n, s) in &mut self.line_styles {
            if let Some(p) = &s.pattern
                && !self.line_patterns.contains_key(p)
            {
                warnings.push(format!("line style `{n}`: line pattern `{p}` was replaced with {}", lines::SOLID));
                s.pattern = None;
            }
        }
        for (n, t) in &mut self.grid_types {
            if let Some(p) = &t.line_pattern
                && !self.line_patterns.contains_key(p)
            {
                warnings.push(format!("grid type `{n}`: line pattern `{p}` was replaced with {}", lines::SOLID));
                t.line_pattern = None;
            }
        }
        for (n, st) in &mut self.object_styles {
            if let Some(p) = &st.pattern
                && !self.line_patterns.contains_key(p)
            {
                warnings.push(format!("object style `{n}`: line pattern `{p}` was replaced with {}", lines::SOLID));
                st.pattern = None;
            }
        }
        warnings
    }

    /// Everything that must hold between commands: references resolve, geometry is finite and
    /// not degenerate, doors and windows fit their walls and don't overlap.
    pub fn check(&self) -> Result<(), String> {
        crate::fascia::check_types(self)?;
        crate::gutter::check_types(self)?;
        crate::downspout::check_types(self)?;
        if let Some(g) = self.pinned.iter().find(|g| self.elements.id(**g).is_none()) {
            return Err(format!("`pinned` names an element that is gone ({g})"));
        }
        if !(1..=100).contains(&self.halftone) {
            return Err(format!("`halftone` is how far toward the paper halftone draws, 1 to 100 percent, not {}", self.halftone));
        }
        if let Some(d) = self.decimals {
            match self.units.decimals() {
                Some(r) if r.contains(&d) => {}
                Some(r) => {
                    return Err(format!(
                        "`decimals` is {} to {} in {}, not {d}: run `units` with `decimals` null",
                        r.start(),
                        r.end(),
                        self.units.name()
                    ));
                }
                None => {
                    return Err(format!(
                        "inches and feet-inches show sixteenths and take no `decimals` (it is {d}): run `units` with `decimals` null"
                    ));
                }
            }
        }
        if let Some(signs) = &self.signs
            && signs.text.as_deref().is_some_and(|t| t.chars().count() > 12 || t.chars().any(char::is_control))
        {
            return Err("`signs.text` is one line of up to 12 characters".into());
        }
        if let Some(r) = self.rounding
            && !(1..=6).contains(&r)
        {
            return Err(format!("`rounding` is 1, 2 or 3 (to the nearest 10, 100 or 1000 in its units) up to 6, not {r}"));
        }
        if let Some(c) = &self.display.currency
            && (c.chars().count() > 8 || c.contains(['\n', '\r']))
        {
            return Err("`currency` is one line of up to 8 characters, such as `$` or `€`".into());
        }
        for (name, o) in &self.display.formats {
            if crate::units::Quantity::from_name(name).is_none() {
                return Err(format!("`display.formats` names `{name}`, which is not a quantity"));
            }
            if let Some(s) = &o.symbol
                && (s.chars().count() > 12 || s.contains(['\n', '\r']))
            {
                return Err(format!("`display.formats.{name}.symbol` is one line of up to 12 characters"));
            }
            if o.rounding.is_some_and(|r| !(1..=6).contains(&r)) {
                return Err(format!("`display.formats.{name}.rounding` is 1 to 6, before the point"));
            }
            if o.decimals.is_some_and(|d| d > 6) {
                return Err(format!("`display.formats.{name}.decimals` is 0 to 6"));
            }
        }
        self.classification.check()?;
        if let Some(lw) = &self.line_weights {
            lw.check()?;
        }
        if self.standards.len() > crate::standards::MAX_STANDARDS {
            return Err(format!(
                "the project has {} technical standards; it holds up to {}",
                self.standards.len(),
                crate::standards::MAX_STANDARDS
            ));
        }
        for (name, definition) in &self.standards {
            if name != &definition.name {
                return Err(format!("technical standard `{name}` calls itself `{}`; the project names it by its key", definition.name));
            }
            if crate::standards::TechnicalStandard::from_code(name).is_some() {
                return Err(format!("technical standard `{name}`: that is a code or name of a built-in standard; name it another way"));
            }
            definition.check()?;
        }
        if let Some(crate::standards::StandardRef::Custom(name)) = &self.standard {
            let Some(definition) = self.standards.get(name) else {
                return Err(format!("the project follows technical standard `{name}`, which it doesn't hold"));
            };
            for n in definition.level_heads.keys() {
                if !self.level_types.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns level type `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
            for n in definition.spot_elevations.keys() {
                if !self.spot_elevation_types.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns spot elevation type `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
            for n in definition.section_types.keys() {
                if !self.section_types.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns section type `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
            for n in definition.elevation_types.keys() {
                if !self.elevation_types.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns elevation type `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
            for n in definition.text_types.keys() {
                if !self.text_types.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns text type `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
            for n in definition.annotation_families.keys() {
                if !self.families.contains_key(n) {
                    return Err(format!(
                        "technical standard `{name}` owns annotation family `{n}`, which the project doesn't hold: apply the standard"
                    ));
                }
            }
        }
        self.codes.check()?;
        self.check_subcategories()?;
        for (c, style) in &self.object_styles {
            if self.subcategory(c).is_none() {
                crate::styles::known_standard(c)?;
            }
            style.check(c, &self.line_patterns)?;
        }
        for (n, p) in &self.line_patterns {
            if n.eq_ignore_ascii_case(lines::SOLID) {
                return Err(format!("line pattern `{n}`: {} is a line with no pattern; name it another way", lines::SOLID));
            }
            p.check(n)?;
        }
        for (n, s) in &self.line_styles {
            s.check(n, &self.line_patterns)?;
        }
        for (n, p) in &self.fill_patterns {
            p.check(n)?;
        }
        for (n, t) in &self.region_types {
            t.check(n, &self.fill_patterns)?;
        }
        crate::areas::check(self)?;
        for (n, t) in &self.text_types {
            t.check(n)?;
        }
        for (n, style) in &self.schedule_styles {
            crate::schedule::check_style(self, n, style)?;
        }
        if self.viewport_types.len() > crate::viewport::MAX_TYPES {
            return Err(format!(
                "the project has {} viewport types; it holds up to {}",
                self.viewport_types.len(),
                crate::viewport::MAX_TYPES
            ));
        }
        for (n, t) in &self.viewport_types {
            t.check(&format!("viewport type `{n}`"), self)?;
        }
        if self.reinforcement.len() > crate::reinforce::MAX_PRESETS {
            return Err(format!(
                "the project has {} reinforcement presets; it holds up to {}",
                self.reinforcement.len(),
                crate::reinforce::MAX_PRESETS
            ));
        }
        for (n, p) in &self.reinforcement {
            p.check(n)?;
        }
        if self.print_sets.len() > crate::printset::MAX_SETS {
            return Err(format!("the project has {} print sets; it holds up to {}", self.print_sets.len(), crate::printset::MAX_SETS));
        }
        for (n, p) in &self.print_sets {
            p.check(n)?;
        }
        if self.publish_sets.len() > crate::publish::MAX_SETS {
            return Err(format!(
                "the project has {} publishing sets; it holds up to {}",
                self.publish_sets.len(),
                crate::publish::MAX_SETS
            ));
        }
        for (n, p) in &self.publish_sets {
            p.check(n)?;
        }
        if let Some(v) = &self.starting_view {
            v.check().map_err(|e| format!("the starting view: {e}"))?;
        }
        crate::plants::database::check(self)?;
        crate::plants::generic::check(self)?;
        if self.browser_schemes.len() > crate::browser::MAX_SCHEMES {
            return Err(format!(
                "the project has {} browser organization schemes; it holds up to {}",
                self.browser_schemes.len(),
                crate::browser::MAX_SCHEMES
            ));
        }
        for (n, s) in &self.browser_schemes {
            s.check(n)?;
        }
        self.browser.check(self)?;
        for (n, t) in &self.dimension_types {
            t.check(n)?;
        }
        for (n, t) in &self.grid_types {
            t.check(n, &self.line_patterns)?;
            self.check_heading_family(&t.heading, &format!("grid type `{n}`"))?;
        }
        if self.spot_coordinate_types.len() > crate::spots::MAX_TYPES {
            return Err(format!(
                "the project has {} spot coordinate types; it holds up to {}",
                self.spot_coordinate_types.len(),
                crate::spots::MAX_TYPES
            ));
        }
        for (n, t) in &self.spot_coordinate_types {
            t.check(n)?;
        }
        for (what, n, max) in [
            ("spot elevation types", self.spot_elevation_types.len(), crate::elevation_types::MAX_TYPES),
            ("level types", self.level_types.len(), crate::elevation_types::MAX_TYPES),
        ] {
            if n > max {
                return Err(format!("the project has {n} {what}; it holds up to {max}"));
            }
        }
        for (n, t) in &self.spot_elevation_types {
            t.check(n)?;
            self.check_heading_family(&t.heading, &format!("spot elevation type `{n}`"))?;
            if t.units.is_none() {
                crate::elevation_types::ElevationFormat { units: Some(self.units), decimals: t.decimals }
                    .check(&format!("spot elevation type `{n}` in this project"))?;
            }
        }
        for (n, t) in &self.level_types {
            t.check(n)?;
            self.check_heading_family(&t.heading, &format!("level type `{n}`"))?;
            if t.units.is_none() {
                crate::elevation_types::ElevationFormat { units: Some(self.units), decimals: t.decimals }
                    .check(&format!("level type `{n}` in this project"))?;
            }
        }
        for (what, n, max) in [
            ("section types", self.section_types.len(), crate::headings::MAX_TYPES),
            ("elevation types", self.elevation_types.len(), crate::headings::MAX_TYPES),
        ] {
            if n > max {
                return Err(format!("the project has {n} {what}; it holds up to {max}"));
            }
        }
        for (n, t) in &self.section_types {
            t.check(n)?;
            self.check_heading_family(&t.heading, &format!("section type `{n}`"))?;
            for (what, family) in [("start", &t.start_family), ("end", &t.end_family)] {
                if let Some(family) = family {
                    let h = crate::headings::Heading { family: Some(family.clone()), ..Default::default() };
                    self.check_heading_family(&h, &format!("section type `{n}` {what}"))?;
                }
            }
        }
        for (n, t) in &self.elevation_types {
            t.check(n)?;
            self.check_heading_family(&t.heading, &format!("elevation type `{n}`"))?;
        }
        for (id, e) in self.elements.iter() {
            match e {
                Element::Section(v) => {
                    if let Some(t) = &v.type_name
                        && !self.section_types.contains_key(t)
                    {
                        return Err(format!("section {id}: there's no section type `{t}`"));
                    }
                    if self.adopt_dimension_types
                        && let Some(wanted) = self.adopted_section_type_name()
                    {
                        let actual = v.type_name.as_deref().unwrap_or("none");
                        let holds = match &v.type_name {
                            Some(t) => t == &wanted,
                            None => crate::headings::default_section_type(&self.section_types) == Some(&wanted),
                        };
                        if !holds {
                            return Err(self.adopted_annotation_error(&format!("section {id}"), "section type", actual, &wanted));
                        }
                    }
                }
                Element::Elevation(v) => {
                    if let Some(t) = &v.type_name
                        && !self.elevation_types.contains_key(t)
                    {
                        return Err(format!("elevation {id}: there's no elevation type `{t}`"));
                    }
                    if self.adopt_dimension_types
                        && let Some(wanted) = self.adopted_elevation_type_name()
                    {
                        let actual = v.type_name.as_deref().unwrap_or("none");
                        let holds = match &v.type_name {
                            Some(t) => t == &wanted,
                            None => crate::headings::default_elevation_type(&self.elevation_types) == Some(&wanted),
                        };
                        if !holds {
                            return Err(self.adopted_annotation_error(&format!("elevation {id}"), "elevation type", actual, &wanted));
                        }
                    }
                }
                _ => {}
            }
        }
        self.check_section_numbers()?;
        crate::electrical::check(self)?;
        if let Some(g) = &self.georeference {
            g.check().map_err(|e| format!("the project's georeference: {e}"))?;
        }
        self.coordinates.check()?;
        for (n, x) in &self.materials {
            for p in x.fills() {
                if !self.fill_patterns.contains_key(p) {
                    return Err(format!("material `{n}`: there's no fill pattern `{p}`"));
                }
            }
        }
        for (kind, groups) in [(crate::groups::Kind::Detail, &self.detail_groups), (crate::groups::Kind::Model, &self.model_groups)] {
            for (n, g) in groups {
                let what = format!("{} group `{n}`", kind.name());
                text(&what, "name", n)?;
                if g.members.is_empty() || g.members.len() > crate::groups::MAX_MEMBERS {
                    return Err(format!("{what}: it holds {} members; it holds 1 to {}", g.members.len(), crate::groups::MAX_MEMBERS));
                }
                let mut seen = BTreeSet::new();
                for (i, m) in g.members.iter().enumerate() {
                    let who = format!("{what} member {i}");
                    match crate::groups::kind_of(self, &m.element) {
                        Ok(k) if k == kind => {}
                        Ok(_) => return Err(format!("{who}: a {} can't be in a {} group", m.element.category(), kind.name())),
                        Err(why) => return Err(format!("{who}: a {} can't be in a group: {why}", m.element.category())),
                    }
                    if !m.guid.is_nil() && !seen.insert(m.guid) {
                        return Err(format!("{who}: its GUID {} is another member's", m.guid));
                    }
                    if kind == crate::groups::Kind::Detail {
                        self.annotation_ok(&who, &m.element)?;
                    }
                }
                if kind == crate::groups::Kind::Detail && !g.levels.is_empty() {
                    return Err(format!("{what}: a detail group stands in a view, and has no storeys"));
                }
                for (k, st) in g.levels.iter().enumerate() {
                    coord(&format!("{what} storey {k}"), st.height)?;
                    if st.above > 10_000 {
                        return Err(format!("{what} storey {k}: {} levels above is past any project", st.above));
                    }
                }
                if g.levels.first().is_some_and(|st| st.above != 0 || st.height != 0.0) {
                    return Err(format!("{what}: its first storey is its own level, 0 above it"));
                }
            }
        }
        for (cat, map) in [("door", &self.types.door), ("window", &self.types.window)] {
            for (n, t) in map {
                size(&format!("{cat} type `{n}` width"), t.width)?;
                size(&format!("{cat} type `{n}` height"), t.height)?;
                coord(&format!("{cat} type `{n}` sill"), t.sill)?;
                if cat == "window"
                    && let Some(op) = t.operation.filter(|op| op.industrial())
                {
                    return Err(format!(
                        "window type `{n}`: `{}` is a door's operation, a gate's; give the window another, or make it a door type",
                        op.name()
                    ));
                }
            }
        }
        if self.images.len() > MAX_IMAGES {
            return Err(format!("the project has {} pictures; it holds up to {MAX_IMAGES}", self.images.len()));
        }
        for id in self.images.keys() {
            text(&format!("picture `{id}`"), "id", id)?;
        }
        if let Some(id) = self.pdfs.keys().find(|id| !self.images.contains_key(*id)) {
            return Err(format!("PDF `{id}` has no picture of its page among the project's pictures"));
        }
        if self.clouds.len() > crate::cloud::MAX_CLOUDS {
            return Err(format!("the project has {} scans; it holds up to {}", self.clouds.len(), crate::cloud::MAX_CLOUDS));
        }
        let held: usize = self.clouds.values().map(crate::cloud::Cloud::len).sum();
        if held > crate::cloud::MAX_CLOUD_POINTS {
            return Err(format!("the project's scans hold {held} points; it holds up to {}", crate::cloud::MAX_CLOUD_POINTS));
        }
        for name in self.clouds.keys() {
            text(&format!("scan `{name}`"), "name", name)?;
        }
        if self.cads.len() > crate::cad::MAX_CADS {
            return Err(format!("the project has {} CAD drawings; it holds up to {}", self.cads.len(), crate::cad::MAX_CADS));
        }
        let held: usize = self.cads.values().map(Cad::len).sum();
        if held > crate::cad::MAX_HELD {
            return Err(format!("the project's CAD drawings hold {held} bytes; it holds up to {}", crate::cad::MAX_HELD));
        }
        for name in self.cads.keys() {
            text(&format!("CAD drawing `{name}`"), "name", name)?;
        }
        for (n, x) in &self.materials {
            text(&format!("material `{n}`"), "name", n)?;
            if n.trim().is_empty() {
                return Err("a material needs a name".into());
            }
            if x.transparency > 100 {
                return Err(format!("material `{n}`: transparency is a percent, 0 to 100, not {}", x.transparency));
            }
            if let Some(t) = &x.texture {
                t.check(&self.images).map_err(|e| format!("material `{n}`: texture: {e}"))?;
            }
            for (what, f) in [("cut", &x.cut_image), ("surface", &x.surface_image)] {
                if let Some(f) = f {
                    f.check_fill(&self.images).map_err(|e| format!("material `{n}`: {what} image fill: {e}"))?;
                }
            }
        }
        for (n, f) in &self.families {
            f.check_images(|id| self.images.contains_key(id)).map_err(|e| format!("family `{n}`: {e}"))?;
            text(&format!("family `{n}`"), "name", n)?;
            if n.trim().is_empty() {
                return Err("a family needs a name".into());
            }
            f.check_in(&|m| self.materials.contains_key(m), &mut vec![n.clone()], &mut 0).map_err(|e| format!("family `{n}`: {e}"))?;
        }
        self.check_shared_parameters()?;
        if self.parameters.len() > MAX_PROJECT_PARAMETERS {
            return Err(format!("the project has {} parameters; it holds up to {MAX_PROJECT_PARAMETERS}", self.parameters.len()));
        }
        // The dictionaries its parameters came from: as many as a project keeps, each named, with where it was.
        if self.dictionaries.len() > crate::parameters::MAX_DICTIONARIES {
            return Err(format!(
                "the project keeps up to {} dictionaries, not {}",
                crate::parameters::MAX_DICTIONARIES,
                self.dictionaries.len()
            ));
        }
        for (n, d) in &self.dictionaries {
            text(&format!("dictionary `{n}`"), "name", n)?;
            if n.trim().is_empty() {
                return Err("a dictionary needs a name".into());
            }
            if d.path.chars().count() > MAX_TEXT || d.version.chars().count() > MAX_TEXT {
                return Err(format!("dictionary `{n}`: its path and its version hold up to {MAX_TEXT} characters each"));
            }
        }
        // What files imported call categories, each to one of a parameter's or none: as many as a project has parameters.
        if self.parameter_map.len() > MAX_PROJECT_PARAMETERS {
            return Err(format!(
                "the project maps up to {MAX_PROJECT_PARAMETERS} categories of other files, not {}",
                self.parameter_map.len()
            ));
        }
        for (raw, ours) in &self.parameter_map {
            text("a category of another file", "name", raw)?;
            if let Some(c) = ours.as_ref().filter(|c| !PARAMETER_CATEGORIES.contains(&c.as_str())) {
                return Err(format!(
                    "`{raw}` maps to `{c}`, which isn't a category a parameter is for; one of {}",
                    PARAMETER_CATEGORIES.join(", ")
                ));
            }
        }
        for (n, p) in &self.parameters {
            let who = format!("parameter `{n}`");
            if !crate::family::nameable(n) {
                return Err(format!("{who}: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}"));
            }
            if crate::paint::reserved(n) || phasing::reserved(n) || crate::massing::reserved(n) {
                return Err(format!(
                    "{who}: elements hold their phase, their design option, their paint and their mass under that name; name it otherwise"
                ));
            }
            if p.categories.is_empty() {
                return Err(format!("{who}: it needs a category: one of {}", PARAMETER_CATEGORIES.join(", ")));
            }
            if p.description.chars().count() > MAX_TEXT {
                return Err(format!("{who}: a description holds up to {MAX_TEXT} characters"));
            }
            if let Some(u) = &p.group {
                u.check(&who)?;
            }
            // Said to be other parameters (merged from them): a GUID once each, never its own.
            if p.same_as.len() > MAX_PROJECT_PARAMETERS {
                return Err(format!("{who}: it is said to be up to {MAX_PROJECT_PARAMETERS} other parameters"));
            }
            let own = self.library.guid(&crate::library::Kind::Parameter, n);
            if p.same_as.iter().enumerate().any(|(i, g)| Some(*g) == own || p.same_as[..i].contains(g)) {
                return Err(format!("{who}: `same_as` holds its own GUID, or one GUID twice"));
            }
            if let Some(d) = p.dictionary.as_ref().filter(|d| !self.dictionaries.contains_key(*d)) {
                return Err(format!("{who}: there's no dictionary `{d}`; make it a project parameter with `dictionary` null"));
            }
            if let Some(c) = p.categories.iter().find(|c| !PARAMETER_CATEGORIES.contains(&c.as_str())) {
                return Err(format!("{who}: `{c}` isn't a category it can be for; there are {}", PARAMETER_CATEGORIES.join(", ")));
            }
            if let Some(c) = p.categories.iter().find(|c| crate::schedule::own_field(c, n)) {
                return Err(format!("{who}: {c}s have a `{n}` of their own; name it otherwise"));
            }
            if p.categories.iter().any(|c| c == "component")
                && let Some(f) = crate::parameters::family_clash(self, n, p)
            {
                return Err(format!("{who}: family `{f}` has a parameter of that name; name it otherwise"));
            }
            p.check_ifc().map_err(|e| format!("{who}: {e}"))?;
            if p.scope == Scope::Type {
                if let Some(c) = p.categories.iter().find(|c| crate::parameters::TYPELESS.contains(&c.as_str())) {
                    return Err(format!(
                        "{who}: {c}s have no types, so it can't be a type parameter for them; make it an instance parameter or take {c} off"
                    ));
                }
            } else if !p.type_values.is_empty() {
                return Err(format!("{who}: it holds values of types and isn't a type parameter"));
            }
            if let Some(v) = p.type_values.values().find(|v| !p.holds(v)) {
                return Err(format!("{who}: a type's value {v} isn't what it holds"));
            }
        }
        crate::materials::check(self)?;
        graphics::check_project(self)?;
        phasing::check_project(self)?;
        crate::curtain::check(self)?;
        for (cat, n, thickness, layers) in self.layered_types() {
            let who = format!("{cat} type `{n}`");
            // A curtain wall type is as thick as its panels and mullions make it: one of neither (Revit's of empty panels and no
            // mullions, whose panels and mullions an import brings in on their own) is 0 mm thick.
            if cat == "wall" && self.types.wall.get(n).is_some_and(|t| t.curtain.is_some()) {
                coord(&format!("{who} thickness"), thickness)?;
            } else {
                size(&format!("{who} thickness"), thickness)?;
            }
            if layers.len() > MAX_LAYERS {
                return Err(format!("{who}: more than {MAX_LAYERS} layers"));
            }
            for (i, l) in layers.iter().enumerate() {
                let what = format!("{who} layer {}", i + 1);
                text(&what, "material", &l.material)?;
                if !l.material.is_empty() && !self.materials.contains_key(&l.material) {
                    return Err(format!("{what}: material `{}` isn't in the library; add it with `material`", l.material));
                }
                match l.function {
                    Function::Membrane if l.thickness == 0.0 => {}
                    _ => size(&format!("{what} thickness"), l.thickness)?,
                }
            }
            match layers.iter().filter(|l| l.variable).count() {
                0 => {}
                _ if matches!(cat, "wall" | "ceiling" | "ramp" | "soffit") => {
                    return Err(format!(
                        "{who}: only a floor's, a roof's or a toposolid's layer can be variable, to take up a shaped top's falls"
                    ));
                }
                1 => {}
                n => return Err(format!("{who}: {n} variable layers; a type has one variable layer at most")),
            }
            if let Some((i, l)) = layers.iter().enumerate().find(|(_, l)| l.framed && l.function != Function::Structure) {
                return Err(format!(
                    "{who} layer {}: only a structure layer holds the framing members, and this one is {:?}; mark a structure layer",
                    i + 1,
                    l.function
                ));
            }
            if let n @ 2.. = layers.iter().filter(|l| l.framed).count() {
                return Err(format!("{who}: {n} layers hold the framing members; mark one structure layer at most"));
            }
            let sum: f64 = layers.iter().map(|l| l.thickness).sum();
            if !layers.is_empty() && (sum - thickness).abs() > 1e-6 {
                return Err(format!("{who}: its layers add up to {sum} mm, not its thickness, {thickness} mm"));
            }
        }
        if let Some((n, _)) = self.types.floor.iter().find(|(_, t)| !t.contours.is_empty()) {
            return Err(format!("floor type `{n}`: Contour Display is a toposolid type's; a floor type has no `contours`"));
        }
        for (n, t) in self.types.toposolid.iter() {
            crate::site::contours::check_rows(&format!("toposolid type `{n}`"), &t.contours)?;
        }
        for (cat, types) in
            [("column", &self.types.column), ("structural column", &self.types.structural_column), ("footing", &self.types.footing)]
        {
            for (n, t) in types {
                size(&format!("{cat} type `{n}` width"), t.width)?;
                size(&format!("{cat} type `{n}` depth"), t.depth)?;
                if let Some(p) = &t.profile {
                    if cat != "structural column" || p.shape.curb() {
                        return Err(format!("{cat} type `{n}`: a steel section is a structural column's or a beam's, not a {cat}'s"));
                    }
                    p.check(&format!("{cat} type `{n}`"), t.width, t.depth, t.round)?;
                }
            }
        }
        for (cat, types) in &self.types.runs {
            if !RUN_CATEGORIES.contains(&cat.as_str()) {
                return Err(format!("`{cat}` has no run types; there are {}", RUN_CATEGORIES.join(", ")));
            }
            for (n, t) in types {
                let who = format!("{cat} type `{n}`");
                size(&format!("{who} width"), t.width)?;
                size(&format!("{who} depth"), t.depth)?;
                if t.round && t.depth != t.width {
                    return Err(format!("{who}: a round section is as deep as it is wide ({} mm), not {} mm", t.width, t.depth));
                }
                if let Some(p) = &t.profile {
                    // A beam's is a steel section, a curb's a curb's shape; no other run has one.
                    match (cat.as_str(), p.shape.curb()) {
                        ("beam", false) | ("curb", true) => {}
                        ("beam", true) => return Err(format!("{who}: a {} section is a curb's, not a beam's", p.shape.word())),
                        ("curb", false) => {
                            return Err(format!("{who}: a curb's shape is splayed, half battered or bullnose, not a steel section"));
                        }
                        _ => return Err(format!("{who}: a steel section is a structural column's or a beam's, not a {cat}'s")),
                    }
                    p.check(&who, t.width, t.depth, t.round)?;
                }
                if t.lift != 0.0 && (cat != "curb" || !t.lift.is_finite() || t.lift.abs() > 10_000.0) {
                    return Err(format!("{who}: `lift`, the Vertical Offset, is a curb type's, a height within 10 m"));
                }
                if let Some(section) = t.clear_section {
                    section.check(&who, cat, t)?;
                }
                text(&who, "material", &t.material)?;
                if !t.material.is_empty() && !self.materials.contains_key(&t.material) {
                    return Err(format!("{who}: material `{}` isn't in the library; add it with `material`", t.material));
                }
                text(&who, "system", &t.system)?;
                crate::routing::system::check_type(&who, cat, t, self)?;
            }
        }
        for (n, t) in &self.types.stair {
            self.check_stair_type(n, t)?;
        }
        for (n, t) in &self.types.railing {
            crate::railings::check_type(self, n, t)?;
        }
        for (n, t) in &self.types.framing {
            crate::framing::check_type(self, n, t)?;
        }
        for (n, t) in self.types.wall.iter() {
            crate::framing::check_wall_type(self, n, t)?;
        }
        for (n, t) in &self.types.room {
            let who = format!("room type `{n}`");
            if let Some(f) = &t.floor {
                known(&format!("{who}'s floor"), f, &self.types.floor)?;
            }
            if let Some(c) = &t.ceiling {
                known(&format!("{who}'s ceiling"), c, &self.types.ceiling)?;
            }
            coord(&format!("{who} floor offset"), t.floor_offset)?;
            coord(&format!("{who} ceiling offset"), t.ceiling_offset)?;
        }
        for (n, t) in &self.types.ceiling {
            // A finer grid would draw a line every few pixels, and millions over a large ceiling.
            if !(t.grid == 0.0 || (100.0..=MAX_COORD).contains(&t.grid)) {
                return Err(format!("ceiling type `{n}`: grid {} mm; its tiles are 100 mm or wider, or 0 for none", t.grid));
            }
        }
        let t = match self.tally_on_every_core().filter(|_| !cfg!(test) || !ONE_BY_ONE.with(std::cell::Cell::get)) {
            Some(t) => t,
            // The way it always was, which says the first thing wrong in the order of the ids.
            None => {
                let mut t = Tally::default();
                for (&id, e) in &self.elements {
                    self.check_element(id, e, &mut t)?;
                }
                t
            }
        };
        self.check_shared(&t)?;
        // Last, so what a rule above says of a reference comes first.
        self.check_ids()
    }

    /// The elements' tally as [`Model::check`] goes through them, made on every core: each part of the elements checked on its
    /// own, the parts' tallies then put together in the order of the ids. None for a small project, or wherever anything is
    /// wrong or two parts hold what the whole may hold once (a name, a view placed, the project's information): the check then
    /// goes through them one by one, so what it says is what it always said (`a_check_on_every_core_..` holds the two together).
    fn tally_on_every_core(&self) -> Option<Tally<'_>> {
        use rayon::prelude::*;
        if self.elements.len() < 20_000 {
            return None;
        }
        let all: Vec<(Id, &Element)> = self.elements.iter().map(|(id, e)| (*id, e)).collect();
        let parts: Vec<Option<Tally<'_>>> = all
            .par_chunks(4096)
            .map(|chunk| {
                let mut t = Tally::default();
                chunk.iter().try_for_each(|(id, e)| self.check_element(*id, e, &mut t)).ok().map(|()| t)
            })
            .collect();
        let mut whole = Tally::default();
        for part in parts {
            whole.join(part?)?;
        }
        Some(whole)
    }

    /// What [`Model::check`] says is wrong with each element on its own, in the order of the ids, on every core: what an
    /// element breaks of its own rules, the others' held as they are. What elements may hold once between them (a name, a
    /// view placed) and what the project holds isn't asked: [`Model::check`] still says that. An import leaves out at once
    /// what this finds, rather than checking the whole model again for each (`import::from_step`).
    pub(crate) fn element_errors(&self) -> Vec<(Id, String)> {
        use rayon::prelude::*;
        let all: Vec<(Id, &Element)> = self.elements.iter().map(|(id, e)| (*id, e)).collect();
        all.par_chunks(1024)
            .flat_map_iter(|chunk| {
                chunk.iter().filter_map(|(id, e)| self.check_element(*id, e, &mut Tally::default()).err().map(|why| (*id, why)))
            })
            .collect()
    }

    /// What [`Model::check`] asks of what the elements it went through hold in common.
    fn check_shared(&self, t: &Tally) -> Result<(), String> {
        if let Some(n) = t.view_names.intersection(&t.level_names).find(|n| t.primary_names.get(*n) != Some(*n)) {
            return Err(format!("a view is named `{n}`, as a level is; name it otherwise"));
        }
        for (host, v) in &t.spans {
            // Openings share a wall's place only where they share its height too: one over the other is not an overlap, and a
            // storefront wall with a window a storey is a wall whose windows overlap in plan alone.
            for (i, a) in v.iter().enumerate() {
                for b in v.iter().skip(i + 1) {
                    if b.start > a.end + TOL {
                        break;
                    }
                    if a.end <= b.start + TOL || a.head <= b.sill + TOL || b.head <= a.sill + TOL {
                        continue;
                    }
                    // A replacement may overlap the opening that is demolished in the same or an earlier phase.
                    let stand = |id: Id| self.elements.get(id).map(|e| crate::phasing::openings::lifetime(self, e));
                    if stand(a.id).zip(stand(b.id)).is_none_or(|(a, b)| crate::phasing::openings::coexist(a, b)) {
                        return Err(format!("{} {} and {} {} overlap in wall {host}", self.cat(a.id), a.id, self.cat(b.id), b.id));
                    }
                }
            }
        }
        Ok(())
    }

    /// The number a section's or an elevation's head prints is unique among its kind, as [`Model::check`] asks. Kept apart
    /// from the element walk so a changed section or elevation can be held to it without checking the whole model.
    fn check_section_numbers(&self) -> Result<(), String> {
        let mut section_numbers = BTreeSet::new();
        let mut elevation_numbers = BTreeSet::new();
        for (id, e) in self.elements.iter() {
            match e {
                Element::Section(v) => {
                    if let Some(n) = &v.number {
                        if n.trim().is_empty() {
                            return Err(format!("section {id}: its number is empty"));
                        }
                        if !section_numbers.insert(n.clone()) {
                            return Err(format!("section {id}: its number `{n}` is another section's"));
                        }
                    }
                }
                Element::Elevation(v) => {
                    if let Some(n) = &v.number {
                        if n.trim().is_empty() {
                            return Err(format!("elevation {id}: its number is empty"));
                        }
                        if !elevation_numbers.insert(n.clone()) {
                            return Err(format!("elevation {id}: its number `{n}` is another elevation's"));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// [`Model::check`] of this model, which a command made of `before`, a model that passed it: the elements the command
    /// added, changed or removed are checked again, with the walls they might join, what points at any of those (and what
    /// points at that, on), and the other openings in the walls their openings are in. The rest are as they were. The same
    /// answer as `check`, which it is where what changed reaches what the whole project shares (a level, a grid, a link, a
    /// name every element of a kind keeps apart, a setting or a type) or isn't known. A view, a sheet or a viewport is
    /// checked with the whole drawing set.
    pub fn check_changed(&self, before: &Model) -> Result<(), String> {
        let Changed::Ids(changed) = self.changed_since(before) else { return self.check_all() };
        // Fascia types are few, and read profile families: held to them on every change.
        crate::fascia::check_types(self)?;
        crate::gutter::check_types(self)?;
        crate::downspout::check_types(self)?;
        // Circuits are held to each other, their boards and their devices, so all of them are checked, as `check` does before
        // the elements.
        crate::electrical::check_circuits(self)?;
        crate::electrical::check_demand_factors(self)?;
        self.routing_settings.check()?;
        // A section's or an elevation's number is unique among its kind, so a change to either is held to all of them; the
        // pass reads numbers only, not the whole model.
        if changed.iter().any(|id| {
            matches!(self.elements.get(id), Some(Element::Section(_) | Element::Elevation(_)))
                || matches!(before.elements.get(id), Some(Element::Section(_) | Element::Elevation(_)))
        }) {
            self.check_section_numbers()?;
        }
        let shared = |e: &Element| {
            matches!(
                e,
                Element::Level(_)
                    | Element::Grid(_)
                    // Its name is unique among them, and it holds what is on it to it.
                    | Element::ScopeBox(_)
                    | Element::Link(_)
                    | Element::DetailGroup(_)
                    | Element::ModelGroup(_)
                    | Element::Array(_)
                    | Element::RepeatingDetail(_)
                    | Element::Mass(_)
                    | Element::PointCloud(_)
                    | Element::CadImport(_)
                    | Element::Image(_)
                    // One a project: a second is seen only beside the first.
                    | Element::ProjectInfo(_)
            )
        };
        // What changed, as GUIDs, and the plan boxes the walls among it took up, before and now.
        let mut frontier: BTreeSet<Guid> = BTreeSet::new();
        // Each with the heights it spans: walls join only walls they overlap in height (`walls::stacked`).
        let mut boxes: Vec<([f64; 4], f64, f64)> = Vec::new();
        for &id in &changed {
            for m in [self, before] {
                let Some(e) = m.elements.get(id) else { continue };
                if shared(e) {
                    return self.check_all();
                }
                frontier.extend(m.elements.guid(id));
                // A wall of no usable extent may meet any: the check says what is wrong with it.
                if let Element::Wall(w) = e {
                    let Some(b) = walls::reach(m, w) else { return self.check_all() };
                    boxes.push((b, m.base_z(w), m.top_z(w)));
                }
            }
        }
        let meet = |a: &[f64; 4], b: &[f64; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
        let mut affected: BTreeSet<Id> = changed.iter().copied().filter(|id| self.elements.contains_key(*id)).collect();
        let lookup = self.lookup();
        // The walls they might join, and what points at what changed, on until nothing more does.
        if !boxes.is_empty() {
            // A wall's body lies within its type's thickness of its location line: the walls whose lines come that near.
            let grow = self.types.wall.values().map(|t| t.thickness.abs()).fold(0.0, f64::max) + 2.0 * TOL;
            let near = lookup.walls_near_at(&boxes, grow);
            for id in near {
                if let Some(w) = self.wall(id)
                    && match walls::reach(self, w) {
                        None => true,
                        Some(b) => {
                            let near: Vec<_> = boxes.iter().filter(|(c, _, _)| meet(&b, c)).collect();
                            !near.is_empty() && {
                                let (bottom, top) = (self.base_z(w), self.top_z(w));
                                near.iter().any(|(_, lo, hi)| bottom < *hi && *lo < top)
                            }
                        }
                    }
                    && affected.insert(id)
                {
                    frontier.extend(self.elements.guid(id));
                }
            }
        }
        while !frontier.is_empty() {
            let mut next = BTreeSet::new();
            for g in &frontier {
                for id in lookup.referrers(g) {
                    if affected.insert(id) {
                        next.extend(self.elements.guid(id));
                    }
                }
            }
            frontier = next;
        }
        // The openings in the walls their openings are in: they're kept apart along a wall.
        let hosts: BTreeSet<Guid> = affected
            .iter()
            .filter_map(|id| match self.elements.get(*id) {
                Some(Element::Door(o) | Element::Window(o)) => Some(o.host),
                _ => None,
            })
            .collect();
        for host in &hosts {
            for id in lookup.referrers(host) {
                if matches!(self.elements.get(id), Some(Element::Door(o) | Element::Window(o)) if o.host == *host) {
                    affected.insert(id);
                }
            }
        }
        // The walls in the cells of the curtain walls their cell walls are in: one to a cell.
        let curtains: BTreeSet<Guid> = affected.iter().filter_map(|id| self.wall(*id)?.panel_of.map(|p| p.host)).collect();
        for host in &curtains {
            affected.extend(lookup.referrers(host).filter(|id| self.wall(*id).is_some_and(|w| w.panel_of.is_some())));
        }
        // A view, a sheet or a viewport: the drawing set's names, numbers and places are kept apart, so all of it is
        // checked, with the levels whose names the views' keep apart from theirs.
        let drawing_set = |e: &Element| crate::derived::DRAWING_SET.contains(&e.category());
        let mut t = Tally::default();
        if changed.iter().any(|id| [self, before].iter().any(|m| m.elements.get(*id).is_some_and(drawing_set))) {
            for cat in crate::derived::DRAWING_SET {
                affected.extend(lookup.rare(cat));
            }
            // The levels are as they were (a changed one checks everything): their names, which no view's may be.
            for id in lookup.levels() {
                if let Some(Element::Level(l)) = self.elements.get(id) {
                    t.level_names.insert(l.name.as_str());
                }
            }
        }
        for &id in &affected {
            let Some(e) = self.elements.get(id) else { continue };
            if shared(e) {
                return self.check_all();
            }
            self.check_element(id, e, &mut t)?;
        }
        self.check_shared(&t)?;
        self.check_ids_of(affected.iter().filter_map(|id| Some((*id, self.elements.get(*id)?))), self.library_in_step_since(before))
    }

    /// [`Model::check`], where [`Model::check_changed`] can't tell what an edit reaches; tests count how often.
    fn check_all(&self) -> Result<(), String> {
        #[cfg(test)]
        FALLBACKS.with(|n| n.set(n.get() + 1));
        self.check()
    }

    /// What [`Model::check`] asks of element `id`, `e`, keeping in `t` what it must hold in common with the others.
    /// An imported shape ([`ImportedShape`]) within its caps, its corners numbers within [`MAX_COORD`] of the origin, its materials
    /// the library's.
    fn check_imported(&self, who: &str, s: &ImportedShape) -> Result<(), String> {
        let triangles: usize = s.parts.iter().map(|p| p.tris.len()).sum();
        if s.parts.len() > MAX_IMPORTED_PARTS || triangles > MAX_IMPORTED_TRIANGLES {
            return Err(format!(
                "{who}: its imported shape has {} parts of {triangles} triangles; one has at most {MAX_IMPORTED_PARTS} of \
                 {MAX_IMPORTED_TRIANGLES}",
                s.parts.len()
            ));
        }
        if s.parts.iter().flat_map(|p| p.tris.iter()).flatten().flatten().any(|v| !v.is_finite() || v.abs() > MAX_COORD) {
            return Err(format!("{who}: a corner of its imported shape is not a number within 1000 km of the origin"));
        }
        if let Some(p) = s.parts.iter().find(|p| !p.material.is_empty() && !self.materials.contains_key(&p.material)) {
            return Err(format!("{who}: its imported shape's material `{}` isn't in the library; add it with `material`", p.material));
        }
        Ok(())
    }

    /// Sub-division `t` (element `id`) of toposolid `h`: on a toposolid of its own, on its level, with no shape of its own,
    /// inside it and apart from its other sub-divisions.
    fn check_subdivision(&self, who: &str, id: Id, t: &Toposolid, h: Guid) -> Result<(), String> {
        let Some(Element::Toposolid(host)) = self.elements.get(h) else {
            return Err(format!("{who}: a sub-division's host is a toposolid, and {} isn't one", self.shown(h)));
        };
        if host.host.is_some() {
            return Err(format!("{who}: its toposolid is a sub-division itself; sub-divide the toposolid it divides"));
        }
        if t.level != host.level {
            return Err(format!("{who}: a sub-division is on its toposolid's level"));
        }
        if !t.shape.is_empty() {
            return Err(format!("{who}: a sub-division has no points or split lines of its own; it follows its toposolid's top"));
        }
        if !t.openings.is_empty() {
            return Err(format!("{who}: a sub-division has no holes of its own; draw it as one ring"));
        }
        let area = geom::area(&t.boundary).abs();
        // What of it lies on its toposolid: inside its boundary, and over none of its holes.
        let on = crate::site::topo::overlap(&t.boundary, &host.boundary)
            - host.openings.iter().map(|o| crate::site::topo::overlap(&t.boundary, o)).sum::<f64>();
        let past = area - on;
        if past > 1.0_f64.max(area * 1e-6) {
            return Err(format!(
                "{who}: {:.2} m² of it lies past its toposolid's boundary; draw it inside, or edit the toposolid's boundary first",
                past / 1e6
            ));
        }
        for (other, sibling) in crate::site::topo::subdivisions(self, h) {
            if other < id && crate::site::topo::overlap(&t.boundary, &sibling.boundary) > 1.0 {
                return Err(format!("{who}: it overlaps sub-division {other} of the same toposolid; sub-divisions lie apart"));
            }
        }
        Ok(())
    }

    fn check_element<'a>(&'a self, id: Id, e: &'a Element, t: &mut Tally<'a>) -> Result<(), String> {
        let Tally {
            level_names,
            grid_names,
            link_names,
            view_names,
            twins,
            standards,
            primary_plans,
            primary_names,
            sheet_numbers,
            title_blocks,
            placed,
            detail_numbers,
            spans,
            members_placed,
            shapes,
            project_info,
            grouped,
            arrayed,
            panel_cells,
            run_index,
        } = t;
        let who = format!("{} {id}", e.category());
        // Only a floor's sketch lines follow the walls they were picked on (#680).
        crate::pick_walls::check(e, &who)?;
        // Its place in its view's draw order (`draw_order.rs`), within the bounds `arrange` keeps it to.
        let order = crate::draw_order::order(e);
        if order.unsigned_abs() > crate::draw_order::MAX_ORDER.unsigned_abs() {
            return Err(format!("{who}: order {order} is past ±{}", crate::draw_order::MAX_ORDER));
        }
        // What Join Geometry cuts it with (T23): walls, floors, roofs and ceilings, never itself, none twice, none it cuts back;
        // no more than `MAX_JOINS`. A pair an edit parted is no error: it cuts nothing, and `warnings` says so.
        if let Some(cuts) = e.void_cuts().filter(|cuts| !cuts.is_empty()) {
            // Wall cuts predate the other targets and had no count cap. Use a set for their linearithmic validation.
            if !matches!(e, Element::Wall(_)) && cuts.len() > MAX_JOINS {
                return Err(format!("{who}: void_cuts names more than {MAX_JOINS} cutters"));
            }
            let mut seen = BTreeSet::new();
            for &g in cuts {
                if !matches!(self.elements.get(g), Some(Element::Component(_))) {
                    return Err(format!("{who}: void_cuts names {}, which isn't a component; Uncut Geometry takes it off", self.shown(g)));
                }
                if self.elements.guid(id) == Some(g) {
                    return Err(format!("{who}: void_cuts names itself"));
                }
                if !seen.insert(g) {
                    return Err(format!("{who}: void_cuts names {} twice", self.shown(g)));
                }
            }
        }
        let joins = e.joined_by();
        if joins.len() > MAX_JOINS {
            return Err(format!("{who}: joined_by names {} elements; no more than {MAX_JOINS} may cut one", joins.len()));
        }
        if !joins.is_empty() {
            let me = self.elements.guid(id);
            for (i, g) in joins.iter().enumerate() {
                // A toposolid of its own cuts by Cut Geometry: what lies in the ground goes.
                let ground = |o: &&Element| matches!(o, Element::Toposolid(t) if t.host.is_none());
                let Some(other) = self.elements.get(*g).filter(|o| o.joinable() || ground(o)) else {
                    return Err(format!(
                        "{who}: joined_by names {}, which isn't a wall, a floor, a roof, a ceiling or a toposolid; unjoin_geometry \
                         (uncut_geometry for a toposolid) takes it off",
                        self.shown(*g)
                    ));
                };
                if Some(*g) == me {
                    return Err(format!("{who}: joined_by names itself"));
                }
                if joins[..i].contains(g) {
                    return Err(format!("{who}: joined_by names {} twice", self.shown(*g)));
                }
                // The other's list is read only when it's within the cap (its own check refuses it otherwise), so a file's
                // long lists cost no more than MAX_JOINS² for each element.
                if other.joined_by().len() <= MAX_JOINS && me.is_some_and(|me| other.joined_by().contains(&me)) {
                    return Err(format!(
                        "{who} and {} are joined both ways round, each cutting the other: unjoin_geometry, then join them again",
                        self.shown(*g)
                    ));
                }
            }
        }
        crate::scope_box::check(self, id, e)?;
        if let Some(s) = e.imported() {
            self.check_imported(&who, s)?;
        } else if e.run().is_some_and(|r| r.imported.is_some()) {
            return Err(format!("{who} carries an imported shape, which only a beam, a pipe, a duct or a cable tray among the runs may"));
        }
        crate::curtain::check_element(self, id, e, panel_cells)?;
        if let Some(u) = crate::underlay::of_element(e) {
            crate::underlay::check(self, id, u)?;
        }
        if Self::annotation_ceiling(e)
            && !self.annotation_plan(e).is_some_and(|v| matches!(self.elements.get(v), Some(Element::Level(_) | Element::PlanView(_))))
        {
            return Err(format!("{who}: it is in a ceiling plan, which only a level's plan or a plan view has; leave `ceiling` off"));
        }
        let level_ok = |l: Guid| self.level(l).map(|_| ()).ok_or(format!("{who}: level {} doesn't exist", self.shown(l)));
        // A view annotation is drawn in: a plan, a section or an elevation, or with `sheets`, a sheet.
        let view_ok = |v: Guid, sheets: bool| match self.elements.get(v) {
            Some(
                Element::Level(_)
                | Element::PlanView(_)
                | Element::Section(_)
                | Element::Elevation(_)
                | Element::DetailView(_)
                | Element::DraftingView(_),
            ) => Ok(()),
            Some(Element::Sheet(_)) if sheets => Ok(()),
            Some(other) => Err(format!(
                "{who}: {} {} isn't a plan, a section, an elevation{}",
                other.category(),
                self.shown(v),
                if sheets { " or a sheet" } else { "" }
            )),
            None => Err(format!("{who}: view {v} doesn't exist")),
        };
        // Its values of the project's parameters, each one of its category's, of its kind; a
        // component's family's are its family's to check.
        for (k, v) in e.params().into_iter().flatten() {
            // Its phases and its design option are values it holds under names no parameter may take.
            if let Some(checked) = phasing::check_value(self, &who, k, v) {
                checked?;
                continue;
            }
            if let Some(checked) = crate::paint::check_value(self, &who, k, v, e) {
                checked?;
                continue;
            }
            if let Some(checked) = crate::massing::check_value(self, &who, k, v, e) {
                checked?;
                continue;
            }
            // A title block's parameter for sheets or the project is theirs: the sheet's or the project's value is lettered.
            if let Some(whose) = crate::family::title_block::read_from(self, e, k) {
                return Err(format!("{who}: `{k}` is a parameter of {whose}: its value is the {whose}'s, set there"));
            }
            if e.family().and_then(|(f, _)| self.families.get(f)).is_some_and(|f| f.parameters.iter().any(|p| p.name == *k)) {
                continue;
            }
            let category = self.parameter_category(e);
            let p = self
                .parameters
                .get(k)
                .filter(|p| p.categories.iter().any(|c| c == category))
                .ok_or_else(|| format!("{who}: `{k}` isn't a parameter of {category}s; add it with `parameter`"))?;
            if p.scope == Scope::Type {
                return Err(format!("{who}: `{k}` is a type parameter: its value is the type's, set with `type_parameter`"));
            }
            if !p.holds(v) {
                let what = match p.kind {
                    ParameterKind::Text => "text",
                    ParameterKind::Number => "a number",
                    ParameterKind::Length => "a length",
                    ParameterKind::YesNo => "yes or no",
                    ParameterKind::Integer => "a whole number",
                    ParameterKind::Area => "an area",
                    ParameterKind::Volume => "a volume",
                    ParameterKind::Angle => "an angle",
                };
                return Err(format!("{who}: `{k}` holds {what}, not {v}"));
            }
        }
        phasing::check_order(self, &who, e)?;
        match e {
            Element::RefPlane(p) => {
                p.check(&who)?;
                // A name is one plane's: there are few planes, so the others are looked at here.
                if !p.name.is_empty() {
                    let lookup = self.lookup();
                    let twin = lookup
                        .rare("refplane")
                        .find(|other| *other != id && matches!(self.elements.get(*other), Some(Element::RefPlane(o)) if o.name == p.name));
                    if let Some(other) = twin {
                        // Named by both, the same whichever is checked first.
                        let (a, b) = (id.min(other), id.max(other));
                        return Err(format!("reference planes {a} and {b} are both named `{}`; a name is one plane's", p.name));
                    }
                }
            }
            // Its rules are held between circuits, boards and devices, in one place: `electrical::check_circuits`.
            Element::Circuit(_) => {}
            Element::PanelSchedule(ps) => {
                crate::panel_schedule::check(self, &who, ps)?;
                if !view_names.insert(ps.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", ps.name));
                }
            }
            Element::RebarDetail(rd) => {
                crate::rebar_detail::check(self, &who, rd)?;
                if !view_names.insert(rd.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", rd.name));
                }
            }
            Element::Level(l) => {
                text(&who, "name", &l.name)?;
                coord(&format!("{who} elevation"), l.elevation)?;
                coord(&format!("{who} computation height"), l.computation_height)?;
                if !level_names.insert(l.name.as_str()) {
                    return Err(format!("{who}: another level is already named `{}`", l.name));
                }
                if let Some(t) = &l.type_name
                    && !self.level_types.contains_key(t)
                {
                    let there: Vec<&str> = self.level_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no level type `{t}` (there are: {})", there.join(", ")));
                }
                if self.adopt_dimension_types
                    && let Some(wanted) = self.adopted_level_type_name()
                {
                    let actual = l.type_name.as_deref().unwrap_or("none");
                    let holds = match &l.type_name {
                        Some(t) => t == &wanted,
                        None => crate::elevation_types::default_level_type(&self.level_types) == Some(&wanted),
                    };
                    if !holds {
                        return Err(self.adopted_annotation_error(&who, "level type", actual, &wanted));
                    }
                }
                range_ok(&who, &l.view_range)?;
                self.check_range(&who, id)?;
                if let Some(a) = &l.annotation_crop {
                    a.check(&who)?;
                }
                if let Some([a, b]) = l.crop {
                    crop(&who, a, b)?;
                }
                if let Some([a, b]) = l.extent {
                    point(&format!("{who} extent"), a)?;
                    point(&format!("{who} extent"), b)?;
                    if !(a.0 < b.0 - TOL && a.1 < b.1 - TOL) {
                        return Err(format!("{who}: its extent runs from its south-west corner to its north-east one"));
                    }
                }
                l.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
            }
            Element::Grid(g) => {
                text(&who, "name", &g.name)?;
                line(&who, g.start, g.end)?;
                if g.type_name.is_empty() {
                    return Err(format!("{who}: it has no type; give it one of the project's grid types"));
                }
                if !self.grid_types.contains_key(&g.type_name) {
                    let there: Vec<&str> = self.grid_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no grid type `{}` (there are: {})", g.type_name, there.join(", ")));
                }
                if !grid_names.insert(g.name.as_str()) {
                    return Err(format!("{who}: another grid is already named `{}`", g.name));
                }
            }
            Element::PropertyLine(pl) => {
                level_ok(pl.level)?;
                boundary(&who, &pl.points)?;
                text(&who, "name", &pl.name)?;
                if pl.name.trim().is_empty() {
                    return Err(format!("{who}: a property line needs a name"));
                }
                crate::site::check(&who, &pl.points)?;
            }
            Element::PlantingArea(a) => {
                level_ok(a.level)?;
                boundary(&who, &a.boundary)?;
                text(&who, "name", &a.name)?;
                crate::site::check(&who, &a.boundary)?;
                crate::site::planting::check(self, &who, a)?;
            }
            Element::Toposolid(t) => {
                point(&format!("{who} pattern origin"), t.pattern_origin)?;
                coord(&format!("{who} pattern angle"), t.pattern_angle)?;
                level_ok(t.level)?;
                known(&who, &t.type_name, &self.types.toposolid)?;
                boundary(&who, &t.boundary)?;
                crate::site::check(&who, &t.boundary)?;
                openings(&who, &t.boundary, &t.openings)?;
                text(&who, "name", &t.name)?;
                coord(&format!("{who} offset"), t.offset)?;
                coord(&format!("{who} interval"), t.interval)?;
                coord(&format!("{who} thickness"), self.toposolid_thickness(t))?;
                if t.interval != 0.0 && t.interval < MIN_CONTOUR_INTERVAL {
                    return Err(format!(
                        "{who}: its contour interval is {} mm: it must be 0, or at least {MIN_CONTOUR_INTERVAL} mm",
                        t.interval
                    ));
                }
                shape_ok(self, &who, &self.toposolid_as_floor(t), None, MAX_TOPO_POINTS)?;
                if t.labels.len() > crate::site::contours::MAX_LABELS {
                    return Err(format!("{who}: more than {} contour labels", crate::site::contours::MAX_LABELS));
                }
                for (i, l) in t.labels.iter().enumerate() {
                    line(&format!("{who} contour label {}", i + 1), l.a, l.b)?;
                }
                if let Some(h) = t.host {
                    self.check_subdivision(&who, id, t, h)?;
                }
                if let Some(z) = t.flat_bottom {
                    coord(&format!("{who} flat bottom"), z)?;
                    if t.host.is_some() {
                        return Err(format!("{who}: a sub-division lies on its toposolid; give that the flat bottom"));
                    }
                }
                if let Some(g) = t.graded_from {
                    crate::site::graded::check(self, &who, t, g)?;
                }
                if t.excavated_by.len() > crate::site::excavate::MAX_CUTTERS {
                    return Err(format!("{who}: excavated by more than {} elements", crate::site::excavate::MAX_CUTTERS));
                }
                if t.host.is_some() && !t.excavated_by.is_empty() {
                    return Err(format!("{who}: a sub-division is excavated with its toposolid; excavate that"));
                }
                // A path's own, its curbs' and a level top's.
                if let Some(spec) = &t.path {
                    crate::site::path::check(self, &who, t, spec)?;
                }
                if (!t.curbs.is_empty() || t.flat_top.is_some()) && t.host.is_none() {
                    return Err(format!("{who}: curbs and a level top are a sub-division's: a toposolid of its own has neither"));
                }
                if t.curbs.len() > 64 {
                    return Err(format!("{who} has {} curbs along its outline, more than 64", t.curbs.len()));
                }
                for e in &t.curbs {
                    if e.from >= t.boundary.len() || e.to >= t.boundary.len() {
                        return Err(format!(
                            "{who}: a curb runs from corner {} to corner {} of its outline, which has {}",
                            e.from,
                            e.to,
                            t.boundary.len()
                        ));
                    }
                    crate::site::path::check_curb(self, &format!("{who}: a curb"), &e.curb)?;
                }
                if let Some(z) = t.flat_top {
                    coord(&format!("{who} level top"), z)?;
                    if t.path.is_some() {
                        return Err(format!("{who}: a path follows the ground: a level top is a terrace's or a pad's, not a path's"));
                    }
                }
                if let Some(g) = t.dug_open.iter().chain(&t.filled_under).find(|g| !t.excavated_by.contains(g)) {
                    return Err(format!("{who} is dug open or filled under {}, which does not excavate it", self.shown(*g)));
                }
                for g in &t.excavated_by {
                    let cutter = self.elements.id(*g);
                    let ok = cutter.and_then(|c| self.elements.get(c)).is_some_and(crate::site::excavate::cuts);
                    let own = matches!(cutter.and_then(|c| self.elements.get(c)), Some(Element::Toposolid(x)) if x.host == self.elements.guid(id));
                    if !ok || own || cutter == Some(id) {
                        return Err(format!(
                            "{who} is excavated by {}, which is not a floor, roof, wall, footing, strip footing, structural column, toposolid \
                             or component apart from it",
                            self.shown(*g)
                        ));
                    }
                }
            }
            Element::RoomSeparator(rs) => {
                level_ok(rs.level)?;
                line(&who, rs.start, rs.end)?;
            }
            Element::AreaLine(l) => {
                level_ok(l.level)?;
                l.check(self, &who)?;
            }
            Element::Area(a) => {
                level_ok(a.level)?;
                point(&who, a.point)?;
                a.check(self, &who)?;
            }
            Element::Rebar(rb) => {
                level_ok(rb.level)?;
                text(&who, "grade", &rb.grade)?;
                text(&who, "layer", &rb.layer)?;
                if rb.grade.trim().is_empty() {
                    return Err(format!("{who}: a bar needs a steel grade"));
                }
                let (thin, thick) = crate::rebar::DIAMETERS;
                if !(thin..=thick).contains(&rb.diameter) {
                    return Err(format!("{who}: diameter {} mm isn't between {thin} and {thick} mm", rb.diameter));
                }
                if !(2..=MAX_POINTS).contains(&rb.path.len()) {
                    return Err(format!("{who}: a path needs 2 to {MAX_POINTS} points"));
                }
                if rb.path.iter().flatten().any(|c| !(c.is_finite() && c.abs() <= MAX_COORD)) {
                    return Err(format!("{who}: a point of its path is not finite or reaches past {MAX_COORD} mm"));
                }
                if crate::rebar::length(&rb.path) <= TOL {
                    return Err(format!("{who}: its path has no length"));
                }
                if let Some(h) = rb.host {
                    match self.elements.get(h) {
                        Some(
                            Element::Beam(_)
                            | Element::StripFooting(_)
                            | Element::Column(_)
                            | Element::StructuralColumn(_)
                            | Element::Footing(_)
                            | Element::Floor(_),
                        ) => {}
                        Some(other) => {
                            return Err(format!(
                                "{who}: {} {} is no host for bars; a beam, a column, a footing, a strip footing or a floor is",
                                other.category(),
                                self.shown(h)
                            ));
                        }
                        None => return Err(format!("{who}: host {h} doesn't exist")),
                    }
                }
            }
            Element::Wall(w) => {
                known(&who, &w.type_name, &self.types.wall)?;
                level_ok(w.level)?;
                line(&who, w.start, w.end)?;
                coord(&format!("{who} base_offset"), w.base_offset)?;
                // An arc within reach: all of its circle inside the model's limits.
                let axis = walls::Axis::of(w);
                let reach = axis.centre().zip(axis.radius()).is_none_or(|(c, r)| c.0.abs().max(c.1.abs()) + r <= MAX_COORD);
                if !(w.arc.is_finite() && w.arc.abs() < 360.0 && reach) {
                    return Err(format!("{who}: arc {}° isn't between -360° and 360°, reaching no farther than 1000 km", w.arc));
                }
                for (what, at) in [("attach_top", w.attach_top), ("attach_base", w.attach_base)] {
                    // A base may stand on the ground too: a toposolid of its own, read with its sub-divisions.
                    let ground = what == "attach_base"
                        && matches!(at.and_then(|a| self.elements.get(a)), Some(Element::Toposolid(t)) if t.host.is_none());
                    if let Some(a) = at
                        && !ground
                        && !matches!(self.elements.get(a), Some(Element::Roof(_) | Element::Floor(_)))
                    {
                        let or = if what == "attach_base" { " or, for a base, a toposolid of its own" } else { "" };
                        return Err(format!("{who}: {what} {} isn't a roof or a floor{or}", self.shown(a)));
                    }
                }
                match w.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), w.height)?,
                }
                coord(&format!("{who} top offset"), w.top_offset)?;
                walls::sweeps::check(self, w, &who)?;
                if !(w.slant.is_finite() && w.slant.abs() <= walls::MAX_SLANT) {
                    return Err(format!("{who}: slant {}° isn't between -{max}° and {max}° from upright", w.slant, max = walls::MAX_SLANT));
                }
                if let Some(outer) = w.profile.first() {
                    // A curtain wall's profile and what it's attached to make one region its grid fills, so it may have both.
                    let curtain = crate::curtain::pattern(self, w).is_some();
                    let why = if w.arc != 0.0 {
                        Some("a curved wall's")
                    } else if w.slant != 0.0 {
                        Some("a slanted wall's")
                    } else if !curtain && (w.attach_top.is_some() || w.attach_base.is_some()) {
                        Some("an attached wall's")
                    } else if w.panel_of.is_some() {
                        Some("a wall in a curtain wall's cell's")
                    } else {
                        None
                    };
                    if let Some(why) = why {
                        return Err(format!(
                            "{who}: {why} shape can't be edited; reset its profile (`modify {{id, profile: []}}`) or make it straight, upright and unattached first (an ordinary attached wall's profile waits for ТЗ-082; a curtain wall may be attached)"
                        ));
                    }
                    if w.profile.len() > MAX_POINTS || w.profile.iter().map(Vec::len).sum::<usize>() > MAX_POINTS {
                        return Err(format!("{who}: a profile has at most {MAX_POINTS} points"));
                    }
                    boundary(&format!("{who} profile"), outer)?;
                    openings(&format!("{who} profile"), outer, &w.profile[1..])?;
                    let length = w.start.dist(w.end);
                    let low = outer.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
                    let (s0, s1) = outer.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.0), b.max(q.0)));
                    if (s0.abs() > TOL) || ((s1 - length).abs() > TOL) {
                        return Err(format!(
                            "{who}: its profile runs from {s0:.0} to {s1:.0} mm along it, but must run between both its ends (0 and {length:.0} mm), as its joins and its length are its location line's"
                        ));
                    }
                    // Its outline mustn't cross itself.
                    let edges: Vec<(P2, P2)> = geom::ring_edges(outer).collect();
                    let n = edges.len();
                    for i in 0..n {
                        for j in i + 2..n {
                            if (i == 0 && j == n - 1) || geom::crossing(edges[i].0, edges[i].1, edges[j].0, edges[j].1).is_none() {
                                continue;
                            }
                            return Err(format!("{who}: its profile crosses itself (edges {i} and {j})"));
                        }
                    }
                    if low.abs() > TOL {
                        return Err(format!(
                            "{who}: its profile's lowest point is {low:.0} mm up from its base; it must start at its base (0), as its doors' sills are measured from there; move the wall's base offset instead"
                        ));
                    }
                }
                let (base, top) = (self.base_z(w), self.top_z(w));
                if top <= base + TOL {
                    let (tall, short) = ((top - base).round() + 0.0, (base - top).round() + 0.0);
                    return Err(format!(
                        "{who}: its top ({top:.0} mm) must be above its base ({base:.0} mm); it comes out {tall} mm tall, so raise its top constraint, top offset or height by more than {short} mm"
                    ));
                }
                // A wall of a framed type that can't be framed (curved, too long) isn't: `framing` says why.
                crate::framing::edit::check(&w.framing_edits).map_err(|e| format!("{who}: {e}"))?;
            }
            Element::Floor(f) => {
                Self::check_marks_only(&f.framing_edits).map_err(|e| format!("{who}: {e}"))?;
                point(&format!("{who} pattern origin"), f.pattern_origin)?;
                coord(&format!("{who} pattern angle"), f.pattern_angle)?;
                let of = known(&who, &f.type_name, &self.types.floor)?;
                // A hardscape is of a hardscape type, a floor of a floor type.
                if of.hardscape != f.hardscape.is_some() {
                    let (is, wants) = if of.hardscape { ("a hardscape type", "a floor") } else { ("a floor type", "a hardscape") };
                    return Err(format!(
                        "{who}: `{}` is {is}, and this is {wants}: give it one of {}",
                        f.type_name,
                        self.type_names(if of.hardscape { "floor" } else { "hardscape" }).join(", ")
                    ));
                }
                if let Some(spec) = &f.hardscape {
                    crate::site::hardscape::check(self, &who, f, spec)?;
                }
                level_ok(f.level)?;
                boundary(&who, &f.boundary)?;
                openings(&who, &f.boundary, &f.openings)?;
                crate::sketch::check(&who, e.sketch().map_or(&[][..], Vec::as_slice))?;
                coord(&format!("{who} offset"), f.offset)?;
                if !(f.slope.is_finite() && f.slope.abs() <= MAX_SLOPE) {
                    return Err(format!("{who}: slope {}° isn't between -{MAX_SLOPE}° and {MAX_SLOPE}°", f.slope));
                }
                match f.arrow {
                    Some([tail, head]) => line(&format!("{who} arrow"), tail, head)?,
                    None if f.slope != 0.0 => {
                        return Err(format!(
                            "{who}: a sloped floor needs a slope arrow, from where its top is at its offset toward where it rises"
                        ));
                    }
                    None => {}
                }
                shape_ok(self, &who, f, Variable::of(self.type_layers("floor", &f.type_name)), MAX_SHAPE_POINTS)?;
                crate::framing::floor::check(self, f).map_err(|e| format!("{who}: {e}"))?;
            }
            Element::Ceiling(c) => {
                known(&who, &c.type_name, &self.types.ceiling)?;
                level_ok(c.level)?;
                boundary(&who, &c.boundary)?;
                openings(&who, &c.boundary, &c.openings)?;
                crate::sketch::check(&who, e.sketch().map_or(&[][..], Vec::as_slice))?;
                coord(&format!("{who} offset"), c.offset)?;
            }
            Element::Soffit(so) => {
                known(&who, &so.type_name, &self.types.soffit)?;
                level_ok(so.level)?;
                boundary(&who, &so.boundary)?;
                openings(&who, &so.boundary, &so.openings)?;
                crate::sketch::check(&who, e.sketch().map_or(&[][..], Vec::as_slice))?;
                coord(&format!("{who} offset"), so.offset)?;
                coord(&format!("{who} slope"), so.slope)?;
                if so.slope.abs() > MAX_SLOPE {
                    return Err(format!("{who}: its slope must be from -{MAX_SLOPE}° to {MAX_SLOPE}°, as a roof's"));
                }
                if let Some(a) = so.arrow {
                    point(&format!("{who} arrow"), a[0])?;
                    point(&format!("{who} arrow"), a[1])?;
                }
                if so.slope != 0.0 && so.arrow.is_none_or(|[t, h]| t.dist(h) <= TOL) {
                    return Err(format!(
                        "{who}: a sloped soffit needs a slope arrow, from where its top is at its offset toward where it rises"
                    ));
                }
                crate::soffit::check(self, so, &who)?;
            }
            Element::Downspout(d) => crate::downspout::check(self, d, &who)?,
            Element::Shaft(sh) => {
                level_ok(sh.level)?;
                boundary(&who, &sh.boundary)?;
                openings(&who, &sh.boundary, &sh.openings)?;
                coord(&format!("{who} base_offset"), sh.base_offset)?;
                crate::sketch::check(&who, e.sketch().map_or(&[][..], Vec::as_slice))?;
                match sh.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), sh.height)?,
                }
                let (bottom, top) = self.span(sh.level, sh.base_offset, sh.top_level, sh.height);
                if top <= bottom + TOL {
                    return Err(format!("{who}: its top must be above its base"));
                }
            }
            Element::Mass(ms) => {
                level_ok(ms.level)?;
                boundary(&who, &ms.boundary)?;
                text(&who, "name", &ms.name)?;
                coord(&format!("{who} base_offset"), ms.base_offset)?;
                match ms.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), ms.height)?,
                }
                let (bottom, top) = self.span(ms.level, ms.base_offset, ms.top_level, ms.height);
                if top <= bottom + TOL {
                    return Err(format!("{who}: its top must be above its base"));
                }
                if let Some(crown) = &ms.top {
                    boundary(&format!("{who} top"), crown)?;
                    if let Some(why) = crate::massing::loft_problem(&ms.boundary, crown) {
                        return Err(format!("{who}: {why}"));
                    }
                }
            }
            Element::Door(o) | Element::Window(o) => {
                let w = self.wall(o.host).ok_or(format!("{who}: host wall {} doesn't exist", self.shown(o.host)))?;
                if let Some(cell) = o.cell {
                    if crate::curtain::pattern(self, w).is_none() {
                        return Err(format!("{who}: its host {} isn't a curtain wall, so it has no panel to fill", self.shown(o.host)));
                    }
                    if self.opening_cell_box(o).is_none() {
                        return Err(format!(
                            "{who}: its panel at column {}, row {} is gone: the curtain wall's grid no longer has a whole panel there",
                            cell.column, cell.row
                        ));
                    }
                    let Some(name) = &o.family else {
                        return Err(format!("{who}: a door or window in a curtain panel needs a family with `Width` and `Height`"));
                    };
                    let f = self.families.get(name).ok_or(format!("{who}: family `{name}` doesn't exist"))?;
                    if Some(f.category) != e.hosted_category() {
                        return Err(format!("{who}: family `{name}` isn't a {} family", e.category()));
                    }
                    self.family_values_ok(&who, name, f, &o.params)?;
                    let values = f
                        .values_seeded(&o.type_name, &o.params, self.thickness(w), &self.opening_seeds(o))
                        .map_err(|e| format!("{who}: {e}"))?;
                    f.pieces(&values).and_then(|_| f.marks(&values)).map_err(|e| format!("{who}: {e}"))?;
                    let same = self
                        .lookup()
                        .referrers(&o.host)
                        .filter(|other| {
                            *other != id
                                && matches!(self.elements.get(*other), Some(Element::Door(x) | Element::Window(x)) if x.cell == Some(cell))
                        })
                        .count();
                    if same > 0 {
                        return Err(format!("{who}: another door or window already fills its panel"));
                    }
                    coord(&format!("{who} offset"), o.offset)?;
                    coord(&format!("{who} sill"), o.sill)?;
                    text(&who, "mark", &o.mark)?;
                } else {
                    let t = self.opening_dims(e).map_err(|e| format!("{who}: {e}"))?;
                    if let Some(f) = o.family.as_ref().and_then(|n| self.families.get(n)) {
                        self.family_values_ok(&who, o.family.as_deref().unwrap_or_default(), f, &o.params)?;
                        let values = f.values_in(&o.type_name, &o.params, self.thickness(w)).map_err(|e| format!("{who}: {e}"))?;
                        f.pieces(&values).and_then(|_| f.marks(&values)).map_err(|e| format!("{who}: {e}"))?;
                        size(&format!("{who} width"), t.width)?;
                        size(&format!("{who} height"), t.height)?;
                    }
                    coord(&format!("{who} offset"), o.offset)?;
                    coord(&format!("{who} sill"), o.sill)?;
                    text(&who, "mark", &o.mark)?;
                    // Its opening, its family's datums' middle and bottom (`opening_middle`), in the wall.
                    let (middle, sill) = self.opening_middle(o);
                    let (a, b) = (middle - t.width / 2.0, middle + t.width / 2.0);
                    let length = crate::walls::Axis::of(w).length();
                    if a < -TOL || b > length + TOL {
                        return Err(format!(
                            "{who}: {} mm wide at offset {} doesn't fit wall {}, {length} mm long",
                            t.width,
                            o.offset,
                            self.shown(o.host)
                        ));
                    }
                    // Its sill in the wall: on or over its base, and under its top all across it (which a roof it's attached to may
                    // raise). Its head may rise past the top, as Revit lets it: the wall is cut up to its top, a notch open there.
                    if sill < 0.0 {
                        return Err(format!(
                            "{who}: sill {} is under wall {}'s base; give it a sill of 0 or more",
                            sill,
                            self.shown(o.host)
                        ));
                    }
                    let top = [a, middle, b].map(|s| crate::walls::top_at(self, w, s)).into_iter().fold(f64::INFINITY, f64::min)
                        - self.own_base(w);
                    if sill > top - TOL {
                        return Err(format!(
                            "{who}: sill {} is at or over the top of wall {}, {} mm up from its base there, so nothing of it is in the \
                         wall; lower its sill to {} or less, or raise the wall's top",
                            sill,
                            self.shown(o.host),
                            (top * 100.0).round() / 100.0,
                            ((top - TOL) * 100.0).round() / 100.0
                        ));
                    }
                    let span = OpeningSpan { start: a, end: b, sill, head: sill + t.height, id };
                    let list = spans.entry(o.host).or_default();
                    let at = list.partition_point(|held| held.start <= a);
                    list.insert(at, span);
                }
            }
            Element::Room(r) => {
                level_ok(r.level)?;
                point(&who, r.point)?;
                text(&who, "name", &r.name)?;
                text(&who, "number", &r.number)?;
                kept(&who, r)?;
                known(&who, &r.type_name, &self.types.room)?;
                if r.colour.is_some() {
                    return Err(format!(
                        "{who}: a room's colour on plans is its type's; set it with `type {{category: room, name, colour}}`"
                    ));
                }
                for part in Part::BOTH {
                    let Some(g) = r.finish(part).connected() else { continue };
                    let level = match (part, self.elements.get(g)) {
                        (Part::Floor, Some(Element::Floor(f))) => f.level,
                        (Part::Ceiling, Some(Element::Ceiling(c))) => c.level,
                        _ => return Err(format!("{who}: its {} {} isn't a {} of the project", part.name(), self.shown(g), part.name())),
                    };
                    if !self.same(level, r.level) {
                        return Err(format!("{who}: its {} {} is on another level", part.name(), self.shown(g)));
                    }
                }
                if let Some(t) = r.top_level {
                    level_ok(t)?;
                }
                coord(&format!("{who} base offset"), r.base_offset)?;
                coord(&format!("{who} limit offset"), r.limit_offset)?;
                let (bottom, top) = self.room_span(r);
                if top <= bottom + TOL {
                    return Err(format!(
                        "{who}: the room's top (its upper limit {} + limit offset {}) must be above its bottom (its level {} + \
                         base offset {}); raise the limit offset or lower the base offset",
                        self.elevation(r.top_level.unwrap_or(r.level)),
                        r.limit_offset,
                        self.elevation(r.level),
                        r.base_offset
                    ));
                }
            }
            Element::Dimension3D(d) => {
                if !matches!(self.elements.get(d.view), Some(Element::View3D(_))) {
                    return Err(format!("{who}: view {} isn't a 3D view", self.shown(d.view)));
                }
                for q in std::iter::once(d.at).chain(d.refs.iter().flat_map(|r| std::iter::once(r.at).chain(r.edge.into_iter().flatten())))
                {
                    for v in q {
                        coord(&format!("{who} point"), v)?;
                    }
                }
                if d.refs.iter().any(|r| r.edge.is_some_and(|[a, b]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt() <= TOL)) {
                    return Err(format!("{who}: an edge it measures to has its two ends in one place"));
                }
                if crate::dims3d::length(d) <= TOL {
                    return Err(format!("{who}: it measures nothing: its references are in one place, or one lies on the other's edge"));
                }
                if !self.dimension_types.contains_key(&d.type_name) {
                    let there: Vec<&str> = self.dimension_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no dimension type `{}` (there are: {})", d.type_name, there.join(", ")));
                }
                if self.adopt_dimension_types && d.type_name != self.standard_dimension_type_name() {
                    return Err(self.adopted_dimension_error(&who, &d.type_name));
                }
            }
            Element::Dimension(d) => {
                let drafting = d.view.is_some_and(|v| matches!(self.elements.get(v), Some(Element::DraftingView(_))));
                let vertical = d.view.is_some_and(|v| self.section(v).is_some());
                if vertical {
                    if !matches!(d.kind, DimKind::Aligned | DimKind::Linear) || d.equal || !d.locked.is_empty() || d.alignment {
                        return Err(format!(
                            "{who}: section/elevation dimensions support aligned and linear measurement, without locks or equality constraints"
                        ));
                    }
                    if d.view != Some(d.level) {
                        return Err(format!("{who}: a section/elevation dimension's anchor must be its view"));
                    }
                } else if !drafting {
                    level_ok(d.level)?;
                }
                // In a plan view of its level, a detail (callout) of one of that level's plans, or a drafting view of its own.
                if let Some(v) = d.view.filter(|_| !vertical && !drafting) {
                    let detail = matches!(self.elements.get(v), Some(Element::DetailView(_)))
                        && self.plan_level(v).is_some_and(|l| self.same(l, d.level));
                    if !detail && self.plan_view_of(v, d.level).is_none() {
                        return Err(format!("{who}: view {} isn't a plan view of its level, or a detail of one", self.shown(v)));
                    }
                }
                point(&who, d.at)?;
                if !self.dimension_types.contains_key(&d.type_name) {
                    let there: Vec<&str> = self.dimension_types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no dimension type `{}` (there are: {})", d.type_name, there.join(", ")));
                }
                if self.adopt_dimension_types && d.type_name != self.standard_dimension_type_name() {
                    return Err(self.adopted_dimension_error(&who, &d.type_name));
                }
                for (what, t) in
                    [("prefix", &d.prefix), ("suffix", &d.suffix), ("above", &d.above), ("below", &d.below), ("replace", &d.replace)]
                {
                    crate::dims::dim_text(&who, what, t)?;
                }
                if d.equal && !(matches!(d.kind, DimKind::Aligned | DimKind::Linear) && d.refs.len() > 2) {
                    return Err(format!("{who}: only an aligned or a linear dimension of two segments or more is kept equal"));
                }
                if !d.locked.is_empty() && !matches!(d.kind, DimKind::Aligned | DimKind::Linear) {
                    return Err(format!("{who}: only an aligned or a linear dimension's segments are locked"));
                }
                let mut locks = BTreeSet::new();
                for l in &d.locked {
                    if l.segment >= MAX_POINTS || !locks.insert(l.segment) || !(l.length.is_finite() && l.length.abs() <= MAX_COORD) {
                        return Err(format!("{who}: segment {} is locked twice, at no length, or isn't a segment", l.segment));
                    }
                }
                let mut segments = BTreeSet::new();
                for st in &d.texts {
                    if st.segment >= MAX_POINTS || !segments.insert(st.segment) {
                        return Err(format!("{who}: segment {}'s text is given twice, or there's no such segment", st.segment));
                    }
                    for (what, t) in st.fields() {
                        crate::dims::dim_text(&format!("{who} segment {}", st.segment), what, t)?;
                    }
                }
                match (d.kind, d.refs.len()) {
                    (DimKind::Aligned | DimKind::Linear, 2..=MAX_POINTS)
                    | (DimKind::Angular, 2)
                    | (DimKind::Radial | DimKind::Diameter | DimKind::ArcLength, 1) => {}
                    (DimKind::Aligned | DimKind::Linear, _) => {
                        return Err(format!("{who}: a dimension measures between 2 to {MAX_POINTS} references"));
                    }
                    (DimKind::Angular, _) => return Err(format!("{who}: an angular dimension measures between two lines")),
                    (DimKind::Radial, _) => return Err(format!("{who}: a radial dimension measures one round element")),
                    (DimKind::Diameter, _) => return Err(format!("{who}: a diameter dimension measures one round element")),
                    (DimKind::ArcLength, 3) => {}
                    (DimKind::ArcLength, _) => {
                        return Err(format!(
                            "{who}: an arc length dimension measures along one arc, all of it or between two points on it"
                        ));
                    }
                }
                match (d.kind, d.orient) {
                    (DimKind::Linear, None) => {
                        return Err(format!("{who}: a linear dimension runs horizontal or vertical: give it an `orient`"));
                    }
                    (DimKind::Linear, Some(_)) | (_, None) => {}
                    (_, Some(_)) => return Err(format!("{who}: only a linear dimension has an `orient`; this one is {:?}", d.kind)),
                }
                let linear = d.kind == DimKind::Linear;
                let along = self.measured_along(d);
                // A linked model's element is measured, never held: no locks, no equality, no alignment, and in a plan.
                if let Some(r) = d.refs.iter().find(|r| r.link.is_some()) {
                    if vertical || d.equal || !d.locked.is_empty() || d.alignment {
                        return Err(format!(
                            "{who}: it measures to a linked model's element, which a dimension only measures: in a plan, with no locks or equality"
                        ));
                    }
                    if let Some(l) = r.link
                        && !matches!(self.elements.get(l), Some(Element::Link(_)))
                    {
                        return Err(format!("{who}: {l} isn't a link of this project"));
                    }
                }
                let mut seen = BTreeSet::new();
                let mut first: Option<(Reference, Line)> = None;
                // A link that isn't loaded, or changed so the element is gone, leaves the dimension standing, undrawn.
                let mut lost = false;
                for r in &d.refs {
                    match d.kind {
                        DimKind::Radial => {
                            self.reference_arc(r).map_err(|e| format!("{who}: {e}"))?;
                            continue;
                        }
                        DimKind::Diameter => {
                            self.reference_arc(r).map_err(|e| format!("{who}: {}", e.replace("a radial", "a diameter")))?;
                            continue;
                        }
                        DimKind::ArcLength => {
                            self.arc_span(d).map_err(|e| format!("{who}: {e}"))?;
                            break;
                        }
                        _ => {}
                    }
                    let what = format!("{} {}", self.cat(r.id), self.shown(r.id));
                    if r.point.is_some() && d.kind == DimKind::Angular {
                        return Err(format!("{who}: it measures to an end of {what}; an angle is between two lines"));
                    }
                    let line = match crate::drawing_plane::reference(self, d.view, r) {
                        Ok(line) => line,
                        Err(_) if r.link.is_some() => {
                            lost = true;
                            continue;
                        }
                        Err(e) => return Err(format!("{who}: {e}")),
                    };
                    if !seen.insert((r.id, r.face, r.point, r.link)) {
                        let at = match r.point {
                            Some(End::Start) => "start of its ",
                            Some(End::End) => "end of its ",
                            Some(End::Midpoint) => "midpoint of its ",
                            None => "",
                        };
                        return Err(format!("{who}: it measures to {what}'s {at}{} twice", r.face.name()));
                    }
                    if r.point.is_some() {
                        continue;
                    }
                    if let (true, Some(n)) = (linear, along)
                        && !geom::parallel(line.0, line.1, P2(0.0, 0.0), n.perp())
                    {
                        let way = if d.orient == Some(Orient::Horizontal) { "horizontal" } else { "vertical" };
                        return Err(format!(
                            "{who}: {what} isn't square to a {way} dimension; measure to its ends, or make the dimension aligned"
                        ));
                    }
                    match first {
                        None => first = Some((*r, line)),
                        Some((f, (a, b))) => {
                            let parallel = geom::parallel(a, b, line.0, line.1);
                            let other = format!("{} {}", self.cat(f.id), self.shown(f.id));
                            if d.kind == DimKind::Aligned && !parallel {
                                return Err(format!(
                                    "{who}: {what} isn't parallel to {other}; a dimension measures between parallel walls and grids"
                                ));
                            }
                            if d.kind == DimKind::Angular && parallel {
                                return Err(format!("{who}: {what} is parallel to {other}; an angle is between lines that meet"));
                            }
                        }
                    }
                }
                if matches!(d.kind, DimKind::Aligned | DimKind::Linear) && along.is_none() && !lost {
                    return Err(format!("{who}: its points are all in one place, so it has no way to run"));
                }
            }
            Element::Text(Note { view, .. })
            | Element::Annotation(Annotation { view, .. })
            | Element::Table(crate::table::Table { view, .. })
            | Element::GraphicLegend(crate::table::GraphicLegend { view, .. })
            | Element::DetailLine(DetailLine { view, .. })
            | Element::FilledRegion(FilledRegion { view, .. }) => {
                view_ok(*view, true)?;
                self.annotation_ok(&who, e)?;
                // One title block a sheet.
                if let Element::Annotation(a) = e
                    && self.families.get(&a.family).is_some_and(|f| f.is_title_block())
                    && !title_blocks.insert(a.view)
                {
                    return Err(format!(
                        "{who}: sheet {} has a title block already; its title block is its sheet type's",
                        self.sheet(a.view).map_or("", |s| s.number.as_str())
                    ));
                }
                // A title block is its sheet's type's: of that family and type, at the paper's origin, unturned.
                if let Element::Annotation(a) = e
                    && self.families.get(&a.family).is_some_and(|f| f.is_title_block())
                {
                    let Some(sheet) = self.sheet(a.view) else {
                        return Err(format!("{who}: a title block is placed on a sheet, as its sheet type says"));
                    };
                    let want = self.types.sheet.get(&sheet.type_name).and_then(|t| t.title_block.as_ref());
                    if want.is_none_or(|t| t.family != a.family || t.type_name != a.type_name) {
                        return Err(format!(
                            "{who}: a title block is its sheet's type's (sheet {}'s type `{}` has {}); give the sheet another type",
                            sheet.number,
                            sheet.type_name,
                            want.map_or_else(|| "none".to_string(), |t| format!("`{t}`"))
                        ));
                    }
                    if a.at != P2(0.0, 0.0) || a.angle != 0.0 || a.mirrored {
                        return Err(format!("{who}: a title block stands at its paper's origin, unturned; it can't be moved"));
                    }
                }
            }
            Element::DetailGroup(g) => {
                view_ok(g.view, true)?;
                point(&who, g.at)?;
                coord(&format!("{who} angle"), g.angle)?;
                crate::groups::check_instance(self, id, &who, e, grouped)?;
                placing(&who, members_placed, g.view, g.members.len())?;
            }
            Element::ModelGroup(g) => {
                level_ok(g.level)?;
                point(&who, g.at)?;
                coord(&format!("{who} angle"), g.angle)?;
                for l in &g.levels {
                    level_ok(*l)?;
                }
                crate::groups::check_instance(self, id, &who, e, grouped)?;
            }
            Element::Array(a) => crate::array::check(self, id, a, arrayed)?,
            Element::RepeatingDetail(r) => {
                view_ok(r.view, true)?;
                point(&who, r.start)?;
                point(&who, r.end)?;
                if !(r.spacing.is_finite() && r.spacing >= 1.0 && r.spacing <= MAX_COORD) {
                    return Err(format!("{who}: spacing {} mm isn't from 1 mm to {MAX_COORD}", r.spacing));
                }
                if r.places().is_none() {
                    return Err(format!(
                        "{who}: it would repeat more than {} times; space it wider or draw it shorter",
                        crate::groups::MAX_REPEATS
                    ));
                }
                let Some(t) = self.detail_groups.get(&r.type_name) else {
                    let there: Vec<&str> = self.detail_groups.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no detail group `{}` (there are: {})", r.type_name, there.join(", ")));
                };
                placing(&who, members_placed, r.view, t.members.len().saturating_mul(r.count()))?;
            }
            Element::PointCloud(pc) => {
                if !self.clouds.contains_key(&pc.cloud) {
                    return Err(format!("{who}: the project holds no scan named `{}`", pc.cloud));
                }
                level_ok(pc.level)?;
                point(&format!("{who} at"), pc.at)?;
                coord(&format!("{who} offset"), pc.offset)?;
                coord(&format!("{who} angle"), pc.angle)?;
                if pc.transparency > 100 {
                    return Err(format!("{who}: transparency is a percent, 0 to 100, not {}", pc.transparency));
                }
            }
            Element::ProjectInfo(info) => {
                info.check(&who)?;
                if let Some(k) =
                    info.params.keys().find(|k| phasing::reserved(k) || crate::paint::reserved(k) || crate::massing::reserved(k))
                {
                    return Err(format!("{who}: the project has no `{k}`: phases, design options, paint and masses are its elements'"));
                }
                if let Some(first) = project_info.replace(id) {
                    return Err(format!("{who}: the project's information is element {first}; a project has one, set with `project_info`"));
                }
            }
            Element::Image(im) => {
                if !self.images.contains_key(&im.picture) {
                    return Err(format!("{who}: the project holds no picture `{}`", im.picture));
                }
                level_ok(im.level)?;
                point(&format!("{who} at"), im.at)?;
                if !(im.width.is_finite() && im.width > 0.0 && im.width <= MAX_IMAGE_WIDTH) {
                    return Err(format!("{who}: its width is above 0 and up to {MAX_IMAGE_WIDTH} mm, not {}", im.width));
                }
                if im.path.as_ref().is_some_and(|p| p.len() > MAX_TEXT) {
                    return Err(format!("{who}: its path is longer than {MAX_TEXT} bytes"));
                }
                if let Some(v) = im.view
                    && !(matches!(self.elements.get(v), Some(Element::Level(_) | Element::PlanView(_)))
                        && self.plan_level(v).map(|l| self.guid(l)) == Some(im.level))
                {
                    return Err(format!(
                        "{who}: view {} isn't a plan of its level; an image shows in one of its level's plans",
                        self.shown(v)
                    ));
                }
            }
            Element::CadImport(ci) => {
                if !self.cads.contains_key(&ci.cad) {
                    return Err(format!("{who}: the project holds no CAD drawing named `{}`", ci.cad));
                }
                level_ok(ci.level)?;
                point(&format!("{who} at"), ci.at)?;
                coord(&format!("{who} angle"), ci.angle)?;
                if !(ci.origin.is_finite()
                    && ci.origin.0.abs() <= crate::dxf::MAX_FILE_COORD
                    && ci.origin.1.abs() <= crate::dxf::MAX_FILE_COORD)
                {
                    return Err(format!("{who}: origin {:?} is past what a drawing holds", ci.origin));
                }
                if !CAD_SCALE.contains(&ci.scale) {
                    return Err(format!(
                        "{who}: a scale of {} mm to the drawing's unit isn't one; give one from {} to {}",
                        ci.scale,
                        CAD_SCALE.start(),
                        CAD_SCALE.end()
                    ));
                }
                if let Some(v) = ci.view
                    && !(matches!(self.elements.get(v), Some(Element::Level(_) | Element::PlanView(_)))
                        && self.plan_level(v).map(|l| self.guid(l)) == Some(ci.level))
                {
                    return Err(format!(
                        "{who}: view {} isn't a plan of its level; an import shows in one of its level's plans",
                        self.shown(v)
                    ));
                }
                if ci.hidden.len() > MAX_HIDDEN {
                    return Err(format!("{who}: it hides {} layers; up to {MAX_HIDDEN}", ci.hidden.len()));
                }
                for layer in &ci.hidden {
                    text(&format!("{who} hidden layer"), "name", layer)?;
                }
                if let Some(b) = self.cad_box(id) {
                    for p in b {
                        point(&format!("{who}: the drawing, placed,"), p)
                            .map_err(|e| format!("{e}; place it nearer the origin (`position`: center), or at another `scale`"))?;
                    }
                }
            }
            // Its rules, and those of what follows it, are `scope_box::check`'s, above.
            Element::ScopeBox(_) => {}
            Element::Toposurface(t) => crate::site::toposurface::check(self, &who, t)?,
            Element::NorthArrow(n) => {
                if self.plan_level(n.view).is_none() {
                    return Err(format!("{who}: place a north arrow in a plan"));
                }
                point(&who, n.at)?;
            }
            Element::Spot(sp) => {
                view_ok(sp.view, false)?;
                point(&who, sp.at)?;
                if let Some(e) = sp.end {
                    point(&who, e)?;
                }
                if let Some(t) = &sp.type_name {
                    let (what, there) = if sp.coordinate {
                        ("spot coordinate", self.spot_coordinate_types.keys().map(String::as_str).collect::<Vec<_>>())
                    } else {
                        ("spot elevation", self.spot_elevation_types.keys().map(String::as_str).collect::<Vec<_>>())
                    };
                    let contains =
                        if sp.coordinate { self.spot_coordinate_types.contains_key(t) } else { self.spot_elevation_types.contains_key(t) };
                    if !contains {
                        return Err(format!("{who}: there's no {what} type `{t}` (there are: {})", there.join(", ")));
                    }
                }
                if self.adopt_dimension_types
                    && !sp.coordinate
                    && let Some(wanted) = self.adopted_spot_type_name()
                {
                    let actual = sp.type_name.as_deref().unwrap_or("none");
                    let holds = match &sp.type_name {
                        Some(t) => t == &wanted,
                        None => crate::elevation_types::default_spot_type(&self.spot_elevation_types) == Some(&wanted),
                    };
                    if !holds {
                        return Err(self.adopted_annotation_error(&who, "spot elevation type", actual, &wanted));
                    }
                }
                match (self.plan_level(sp.view), sp.host) {
                    (None, _) if sp.coordinate => return Err(format!("{who}: a spot coordinate reads north and east: place it in a plan")),
                    (Some(_), None) if !sp.coordinate => {
                        return Err(format!("{who}: a spot elevation in a plan reads an element's top; give `host`"));
                    }
                    (_, Some(h)) if !self.elements.contains_key(h) => return Err(format!("{who}: element {h} doesn't exist")),
                    _ => {}
                }
            }
            Element::Schedule(sc) => {
                text(&who, "name", &sc.name)?;
                if sc.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                crate::schedule::check(self, sc).map_err(|e| format!("{who} (`{}`): {e}", sc.name))?;
                if !sc.is_graphic() {
                    // A category has one standard schedule, and only one of the seven has one at all: renamed, it stays its
                    // category's, so the browser lists it once and the category's built-in name stays taken.
                    let mine = sc.category();
                    let named = crate::schedule::builtin(Some(&sc.name), None);
                    if sc.standard {
                        if crate::schedule::builtin(None, Some(&mine)).is_none() {
                            return Err(format!("{who} (`{}`): only the schedules every project has can be standard", sc.name));
                        }
                        if let Some((of, _)) = named
                            && of != mine
                        {
                            return Err(format!(
                                "{who} (`{}`): `{}` names the {of}s' built-in schedule, and this one is of {mine}s",
                                sc.name, of
                            ));
                        }
                        if !standards.insert(mine.clone()) {
                            return Err(format!("{who} (`{}`): another schedule is already the {mine}s' standard", sc.name));
                        }
                    } else if let Some((of, _)) = named
                        && !standards.insert(of.to_string())
                    {
                        return Err(format!("{who} (`{}`): another schedule is already the {of}s' standard", sc.name));
                    }
                    if let Some((of, name)) = named
                        && !twins.insert(of)
                    {
                        return Err(format!(
                            "{who} (`{}`): another schedule is already the {of}s' {name}; call it something else",
                            sc.name
                        ));
                    }
                }
                if !view_names.insert(sc.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", sc.name));
                }
            }
            Element::DetailView(v) => {
                text(&who, "name", &v.name)?;
                if v.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                if !matches!(
                    self.elements.get(v.parent),
                    Some(Element::Level(_) | Element::PlanView(_) | Element::Section(_) | Element::Elevation(_))
                ) {
                    return Err(format!(
                        "{who}: parent {} isn't a plan, a section or an elevation; a detail is a fragment of one",
                        self.shown(v.parent)
                    ));
                }
                if self.same(v.parent, id) {
                    return Err(format!("{who}: it can't be a detail of itself"));
                }
                if let Some(a) = &v.annotation_crop {
                    a.check(&who)?;
                }
                let [a, b] = v.region;
                coord(&format!("{who} region"), a.0)?;
                coord(&format!("{who} region"), a.1)?;
                coord(&format!("{who} region"), b.0)?;
                coord(&format!("{who} region"), b.1)?;
                if !(a.0 < b.0 - TOL && a.1 < b.1 - TOL) {
                    return Err(format!("{who}: its region runs from a south-west or bottom-left corner to a north-east or top-right one"));
                }
                // A callout of a fragment is 1 : 1 to 1 : 50; a reference callout draws no fragment, so the view it opens may be
                // at any scale the project offers.
                let scale_ok = v.scale.is_finite()
                    && if v.target.is_some() { crate::graphics::SCALES.contains(&v.scale) } else { (1.0..=50.0).contains(&v.scale) };
                if !scale_ok {
                    return Err(format!("{who}: its scale is 1 : 1 to 1 : 50, not 1 : {}", v.scale));
                }
                if let Some(mark) = v.mark {
                    point(&format!("{who} mark"), mark)?;
                }
                if let Some(t) = v.target {
                    match self.elements.get(t) {
                        Some(Element::DraftingView(_)) => {}
                        Some(other) => {
                            return Err(format!(
                                "{who}: it refers to a {} {}, not a drafting view; a reference callout opens a drafting view",
                                other.category(),
                                self.shown(t)
                            ));
                        }
                        None => return Err(format!("{who}: the view it refers to, {t}, doesn't exist")),
                    }
                    if self.same(t, id) {
                        return Err(format!("{who}: it can't refer to itself"));
                    }
                }
                v.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
                crate::level_heads::check(self, &v.level_heads).map_err(|e| format!("{who}: {e}"))?;
                // A reference callout borrows its name from the view it opens, which keeps it.
                if v.target.is_none() && !view_names.insert(v.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", v.name));
                }
            }
            Element::DraftingView(v) => {
                text(&who, "name", &v.name)?;
                if v.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                if !(v.scale.is_finite() && crate::graphics::SCALES.contains(&v.scale)) {
                    return Err(format!("{who}: its scale is 1 : 1 to 1 : {}, not 1 : {}", crate::graphics::SCALES.end(), v.scale));
                }
                if let Some([a, b]) = v.crop {
                    crop(&who, a, b)?;
                }
                text(&who, "number", &v.number)?;
                if v.number.chars().count() > 32 {
                    return Err(format!("{who}: its number is longer than 32 characters"));
                }
                v.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
                if !view_names.insert(v.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", v.name));
                }
            }
            Element::PlanView(v) => {
                text(&who, "name", &v.name)?;
                if v.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                level_ok(v.level)?;
                range_ok(&who, &v.view_range)?;
                self.check_range(&who, id)?;
                if let Some(a) = &v.annotation_crop {
                    a.check(&who)?;
                }
                if let Some([a, b]) = v.crop {
                    crop(&who, a, b)?;
                }
                v.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
                if let Some(set) = &v.area_set {
                    if v.primary {
                        return Err(format!("{who}: a level's own plan is no area plan; make one of its own"));
                    }
                    if !self.area_sets.contains_key(set) {
                        return Err(format!("{who}: there's no area set `{set}`"));
                    }
                }
                if v.primary {
                    // A level's own plan, made an element: it hangs from its level and is the one of its kind there.
                    if v.parent != Some(v.level) {
                        return Err(format!("{who}: a level's own plan hangs from its level"));
                    }
                    if !primary_plans.insert((v.level, v.ceiling)) {
                        let kind = if v.ceiling { "ceiling plan" } else { "floor plan" };
                        return Err(format!("{who}: another {kind} is already this level's own"));
                    }
                    let level_name = self.level(v.level).map_or("", |l| l.name.as_str());
                    primary_names.insert(v.name.as_str(), level_name);
                } else if v.ceiling {
                    return Err(format!("{who}: only a level's own plan is a ceiling plan"));
                }
                // A level's name is its own plan's; another view of it takes another.
                if self.levels().iter().any(|(_, l)| l.name == v.name)
                    && !(v.primary && self.level(v.level).is_some_and(|l| l.name == v.name))
                {
                    return Err(format!("{who}: a level is already named `{}`; a plan view of it needs another name", v.name));
                }
                if let Some(p) = v.parent {
                    // Of a level's own plan, or of a plan view that is no dependent itself, on the same level.
                    let primary = match self.elements.get(p) {
                        Some(Element::Level(_)) => p == v.level,
                        Some(Element::PlanView(o)) => (o.parent.is_none() || o.primary) && o.level == v.level,
                        _ => false,
                    };
                    if !primary {
                        return Err(format!(
                            "{who}: a dependent view hangs from a plan of its own level that is no dependent itself, not {}",
                            self.shown(p)
                        ));
                    }
                }
                if !view_names.insert(v.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", v.name));
                }
            }
            Element::Link(l) => {
                text(&who, "name", &l.name)?;
                if l.name.trim().is_empty() || l.path.trim().is_empty() || l.path.chars().count() > MAX_TEXT {
                    return Err(format!("{who}: a link needs a name and the path of a file, up to {MAX_TEXT} characters"));
                }
                point(&format!("{who} at"), l.at)?;
                if !(l.angle.is_finite() && l.angle.abs() <= 360.0) {
                    return Err(format!("{who}: its angle {}° isn't between -360° and 360°", l.angle));
                }
                if !link_names.insert(l.name.as_str()) {
                    return Err(format!("{who}: another link is already named `{}`", l.name));
                }
            }
            Element::View3D(v) => {
                text(&who, "name", &v.name)?;
                if v.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                coord(&format!("{who} azimuth"), v.azimuth)?;
                if !(-crate::view3d::STEEPEST..=crate::view3d::STEEPEST).contains(&v.elevation) {
                    return Err(format!("{who}: elevation {}° isn't between -90° and 90°", v.elevation));
                }
                if let Some(a) = v.oblique_angle
                    && !(a.is_finite() && (crate::view3d::MIN_OBLIQUE_ANGLE..=crate::view3d::MAX_OBLIQUE_ANGLE).contains(&a))
                {
                    return Err(format!(
                        "{who}: its oblique angle {a}° isn't between {}° and {}°",
                        crate::view3d::MIN_OBLIQUE_ANGLE,
                        crate::view3d::MAX_OBLIQUE_ANGLE
                    ));
                }
                if let Some(s) = v.oblique_scale
                    && !(s.is_finite() && (crate::view3d::MIN_OBLIQUE_SCALE..=crate::view3d::MAX_OBLIQUE_SCALE).contains(&s))
                {
                    return Err(format!(
                        "{who}: its oblique scale {s} isn't between {} and {}",
                        crate::view3d::MIN_OBLIQUE_SCALE,
                        crate::view3d::MAX_OBLIQUE_SCALE
                    ));
                }
                v.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
                if let Some(b) = &v.section_box {
                    section_box_ok(&who, b)?;
                }
                if let Some(p) = &v.perspective
                    && !(crate::view3d::MIN_LENS..=crate::view3d::MAX_LENS).contains(&p.lens)
                {
                    let (lo, hi) = (crate::view3d::MIN_LENS, crate::view3d::MAX_LENS);
                    return Err(format!("{who}: a {} mm lens is no camera's; a perspective's lens is {lo} to {hi} mm", p.lens));
                }
                if let Some(cam) = &v.camera {
                    camera_ok(&who, cam)?;
                }
                if let Some(frame) = &v.parallel_frame {
                    if !(0.001..=MAX_COORD).contains(&frame.height) {
                        return Err(format!("{who}: the parallel view's height is out of range"));
                    }
                    for position in frame.target {
                        if !position.is_finite() || position.abs() > MAX_COORD {
                            return Err(format!("{who}: the parallel view's centre is out of range"));
                        }
                    }
                }
                v.background.check(&self.images).map_err(|e| format!("{who}: {e}"))?;
                if v.display.silhouette > crate::view3d::MAX_SILHOUETTE {
                    let most = crate::view3d::MAX_SILHOUETTE;
                    return Err(format!("{who}: a silhouette {} px wide is wider than the {most} px one may be", v.display.silhouette));
                }
                if let Some(wp) = &v.work_plane {
                    if !wp.offset.is_finite() || wp.offset.abs() > MAX_COORD {
                        return Err(format!("{who}: its work plane's offset {} isn't a length", wp.offset));
                    }
                    wp.resolve(self).map_err(|e| format!("{who}: {e}"))?;
                }
                if !view_names.insert(v.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", v.name));
                }
            }
            Element::Section(v) | Element::Elevation(v) => {
                text(&who, "name", &v.name)?;
                if v.name.trim().is_empty() {
                    return Err(format!("{who}: a view needs a name"));
                }
                line(&who, v.start, v.end)?;
                if let Some(n) = v.near {
                    coord(&format!("{who} near"), n)?;
                    if n < 0.0 {
                        return Err(format!("{who}: its near clip {n} mm is before its line; it starts at 0 or more, the way it looks"));
                    }
                    if let Some(d) = v.depth
                        && n >= d - TOL
                    {
                        return Err(format!(
                            "{who}: its near clip {n} mm isn't before its far clip {d} mm; the band it sees needs room between them"
                        ));
                    }
                }
                if let Some(d) = v.depth {
                    size(&format!("{who} depth"), d)?;
                }
                for (what, q) in v.mark.iter().map(|q| ("mark", q)).chain(v.reference.iter().flatten().map(|q| ("reference", q))) {
                    coord(&format!("{who} {what}"), q.0)?;
                    coord(&format!("{who} {what}"), q.1)?;
                }
                if let Some(a) = &v.annotation_crop {
                    a.check(&who)?;
                }
                if let Some([bottom, top]) = v.crop {
                    coord(&format!("{who} crop"), bottom)?;
                    coord(&format!("{who} crop"), top)?;
                    if bottom >= top - TOL {
                        return Err(format!("{who}: its crop runs from a bottom up to a top above it, not from {bottom} to {top}"));
                    }
                }
                v.graphics.check(self).map_err(|e| format!("{who}: {e}"))?;
                crate::level_heads::check(self, &v.level_heads).map_err(|e| format!("{who}: {e}"))?;
                if let Some(t) = &v.type_name {
                    let (what, there) = match e {
                        Element::Section(_) => ("section", self.section_types.keys().map(String::as_str).collect::<Vec<_>>()),
                        _ => ("elevation", self.elevation_types.keys().map(String::as_str).collect::<Vec<_>>()),
                    };
                    let contains = if matches!(e, Element::Section(_)) {
                        self.section_types.contains_key(t)
                    } else {
                        self.elevation_types.contains_key(t)
                    };
                    if !contains {
                        return Err(format!("{who}: there's no {what} type `{t}` (there are: {})", there.join(", ")));
                    }
                }
                if self.adopt_dimension_types {
                    let (wanted, what) = if matches!(e, Element::Section(_)) {
                        (self.adopted_section_type_name(), "section type")
                    } else {
                        (self.adopted_elevation_type_name(), "elevation type")
                    };
                    if let Some(wanted) = wanted {
                        let actual = v.type_name.as_deref().unwrap_or("none");
                        let holds = match &v.type_name {
                            Some(t) => t == &wanted,
                            None => {
                                if matches!(e, Element::Section(_)) {
                                    crate::headings::default_section_type(&self.section_types) == Some(&wanted)
                                } else {
                                    crate::headings::default_elevation_type(&self.elevation_types) == Some(&wanted)
                                }
                            }
                        };
                        if !holds {
                            return Err(self.adopted_annotation_error(&who, what, actual, &wanted));
                        }
                    }
                }
                if !view_names.insert(v.name.as_str()) {
                    return Err(format!("{who}: another view is already named `{}`", v.name));
                }
            }
            // Worked out from its host after every command: one that isn't as its host makes it is refused.
            Element::Nested(n) => {
                if !matches!(self.elements.get(n.host), Some(Element::Component(_))) {
                    return Err(format!("{who}: its host {} isn't a component", self.shown(n.host)));
                }
                if n.path.is_empty() || n.path.len() > crate::family::nested::MAX_NESTING + 1 {
                    return Err(format!(
                        "{who}: a shared nested instance is named by 1 to {} nested instances",
                        crate::family::nested::MAX_NESTING + 1
                    ));
                }
                if self.elements.guid(id) != Some(crate::nested_elements::guid_of(n.host, &n.path)) {
                    return Err(format!("{who}: a shared nested instance's element is made by its host, not by a command"));
                }
            }
            Element::Component(c) => {
                let f = self.families.get(&c.family).ok_or_else(|| {
                    let names: Vec<&str> = self.families.keys().map(String::as_str).collect();
                    format!("{who}: family `{}` doesn't exist (there are: {})", c.family, names.join(", "))
                })?;
                crate::electrical::check_panel(self, id, c)?;
                crate::paint::check_faces(self, &who, c, f)?;
                crate::plants::generic::check_component(&who, f, c)?;
                crate::routing::fitting::check(self, &who, c, f)?;
                if f.category.hosted() {
                    return Err(format!(
                        "{who}: family `{}` is a door's or a window's: it stands in a wall, placed with `door` or `window`",
                        c.family
                    ));
                }
                if f.is_profile() {
                    return Err(format!(
                        "{who}: family `{}` is a profile, swept along a wall (`wall_sweep`) or a family's Sweep, never placed on \
                         its own",
                        c.family
                    ));
                }
                level_ok(c.level)?;
                point(&who, c.at)?;
                coord(&format!("{who} angle"), c.angle)?;
                coord(&format!("{who} offset"), c.offset)?;
                // Its tilt, where it has one: two unit directions square to each other, on no plane and placed by no points,
                // which tilt a component themselves.
                if let Some([x, z]) = c.tilt {
                    let unit = |v: [f64; 3]| {
                        v.iter().all(|k| k.is_finite()) && ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() - 1.0).abs() < 1e-6
                    };
                    if !(unit(x) && unit(z) && (x[0] * z[0] + x[1] * z[1] + x[2] * z[2]).abs() < 1e-6) {
                        return Err(format!("{who}: its tilt's x and z must be unit directions square to each other, not {x:?} and {z:?}"));
                    }
                    if c.host.is_some() || self.placed_by_points(c) {
                        return Err(format!(
                            "{who}: it is tilted, and stands on a work plane or is placed by its points, which tilt it themselves"
                        ));
                    }
                }
                // On a reference plane, only a work plane-based family's component, and never an adaptive one: it is placed
                // by its own points.
                if let Some(h) = &c.host {
                    if self.placed_by_points(c) {
                        return Err(format!(
                            "{who}: it is hosted on {}, and adaptive components take their place from their points (family \
                             `{}` is adaptive): move its points (`adaptive_move`, `adaptive_place`) instead, or put it on a level \
                             (`edit_work_plane` with `host` `level`)",
                            self.work_plane_name(c),
                            c.family
                        ));
                    }
                    match (h.host, self.elements.get(h.host.guid())) {
                        (HostRef::Plane(_), Some(Element::RefPlane(_))) => {}
                        (HostRef::Plane(_), Some(other)) => {
                            return Err(format!(
                                "{who}: its host, {} {}, isn't a reference plane",
                                other.category(),
                                self.shown(h.host.guid())
                            ));
                        }
                        (HostRef::Plane(_), None) => {
                            return Err(format!("{who}: its host, reference plane {}, doesn't exist", self.shown(h.host.guid())));
                        }
                        (HostRef::Face { face, .. }, Some(e)) if face.of(e.category()) => {}
                        (HostRef::Face { face, .. }, Some(e))
                            if matches!(e.category(), "wall" | "floor" | "hardscape" | "ceiling" | "roof" | "toposolid") =>
                        {
                            let has = match e.category() {
                                "wall" => "exterior and interior",
                                "toposolid" => "top alone",
                                _ => "top and bottom",
                            };
                            return Err(format!(
                                "{who}: its host, {} {}, has no face `{}` to host on; its faces are {has}",
                                e.category(),
                                self.shown(h.host.guid()),
                                face.name()
                            ));
                        }
                        (HostRef::Face { .. }, Some(e)) => {
                            return Err(format!(
                                "{who}: its host, {} {}, has no faces to host on: a component goes on a face of a wall, a floor, \
                                 a ceiling, a roof or a toposolid",
                                e.category(),
                                self.shown(h.host.guid())
                            ));
                        }
                        (HostRef::Face { .. }, None) => {
                            return Err(format!("{who}: its host, element {}, doesn't exist", self.shown(h.host.guid())));
                        }
                    }
                    // Anything stands on the ground: a plant, a bench, a car. It stays plumb unless its family is work
                    // plane-based and not Always Vertical.
                    let on_ground = matches!(h.host, HostRef::Face { element, .. } if matches!(self.elements.get(element), Some(Element::Toposolid(_))));
                    if !f.work_plane_based && !on_ground {
                        return Err(format!(
                            "{who}: it is hosted on {}, and family `{}` isn't work plane-based: turn its `work_plane_based` \
                             option on, or put the component on a level (`edit_work_plane` with `host` `level`)",
                            self.work_plane_name(c),
                            c.family
                        ));
                    }
                    coord(&format!("{who} host uv"), h.uv[0])?;
                    coord(&format!("{who} host uv"), h.uv[1])?;
                    coord(&format!("{who} offset from host"), h.offset)?;
                }
                self.family_values_ok(&who, &c.family, f, &c.params)?;
                if let Some(placement) = &c.adaptive {
                    if f.adaptive.is_none() {
                        return Err(format!("{who}: adaptive placement requires an adaptive family"));
                    }
                    placement.check().map_err(|e| format!("{who}: {e}"))?;
                }
                // Its shape, built once for each family, type and values the project's components have.
                let build = || {
                    self.component_values(f, c)
                        .and_then(|v| f.pieces(&v).and(f.marks(&v)).and(crate::family::symbol_offset(&v)))
                        .map(|_| ())
                };
                let built = shapes.entry(self.shape_key(c)).or_insert_with(build).clone();
                built.map_err(|e| format!("{who}: {e}"))?;
            }
            Element::Column(col) | Element::StructuralColumn(col) | Element::Footing(col) => {
                let types = match e {
                    Element::StructuralColumn(_) => &self.types.structural_column,
                    Element::Footing(_) => &self.types.footing,
                    _ => &self.types.column,
                };
                known(&who, &col.type_name, types)?;
                level_ok(col.level)?;
                point(&who, col.at)?;
                coord(&format!("{who} angle"), col.angle)?;
                coord(&format!("{who} base_offset"), col.base_offset)?;
                match col.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), col.height)?,
                }
                coord(&format!("{who} top offset"), col.top_offset)?;
                for (what, at) in [("attach_top", col.attach_top), ("attach_base", col.attach_base)] {
                    if let Some(a) = at {
                        if matches!(e, Element::Footing(_)) {
                            return Err(format!("{who}: a footing has no {what}"));
                        }
                        if !matches!(self.elements.get(a), Some(Element::Roof(_) | Element::Floor(_))) {
                            return Err(format!("{who}: {what} {} isn't a roof or a floor", self.shown(a)));
                        }
                    }
                }
                let (bottom, top) = self.column_span(e);
                if top <= bottom + TOL {
                    return Err(format!(
                        "{who}: its top ({top:.0} mm) must be above its base ({bottom:.0} mm); raise its top constraint, or attach it to something over its base"
                    ));
                }
            }
            run_arm!(r) => {
                let (category, none) = (e.category(), BTreeMap::new());
                let rt = known(&who, &r.type_name, self.types.runs.get(category).unwrap_or(&none))?;
                level_ok(r.level)?;
                point(&format!("{who} start"), r.start)?;
                point(&format!("{who} end"), r.end)?;
                coord(&format!("{who} offset"), r.offset)?;
                if let Some(o) = r.end_offset {
                    coord(&format!("{who} end_offset"), o)?;
                }
                coord(&format!("{who} start_extension"), r.start_extension)?;
                coord(&format!("{who} end_extension"), r.end_extension)?;
                if category != "beam" && (r.start_extension != 0.0 || r.end_extension != 0.0) {
                    return Err(format!("{who}: `start_extension` and `end_extension` apply only to beams"));
                }
                text(&who, "system", &r.system)?;
                if !r.slope_arrow && category != "pipe" {
                    return Err(format!("{who}: only a pipe has a slope arrow to hide (`slope_arrow`)"));
                }
                if r.roll != 0.0 {
                    if !matches!(category, "duct" | "cabletray") {
                        return Err(format!("{who}: only a duct or a cable tray is turned on its side (`roll`)"));
                    }
                    crate::routing::carriers::check_roll(r.roll).map_err(|e| format!("{who}: {e}"))?;
                }
                let g = crate::runs::Geom::of(self, r, rt);
                crate::runs::check(&who, category, &g)?;
                if r.start_extension != 0.0 || r.end_extension != 0.0 {
                    let idx = run_index.get_or_insert_with(|| crate::walls::Index::new(self));
                    crate::runs::check_extensions(&who, self, id, &g, r.start_extension, r.end_extension, Some(idx))?;
                }
            }
            Element::Stair(st) => {
                if !st.type_name.is_empty() {
                    known(&who, &st.type_name, &self.types.stair)?;
                }
                level_ok(st.level)?;
                point(&who, st.start)?;
                coord(&format!("{who} angle"), st.angle)?;
                coord(&format!("{who} offset"), st.offset)?;
                if let Some(sp) = st.spiral {
                    coord(&format!("{who} spiral radius"), sp.radius)?;
                    if sp.radius.abs() < st.width / 2.0 - TOL || sp.radius.abs() > 1e6 {
                        return Err(format!(
                            "{who}: a spiral's `radius` is to the stair's middle line, half its width ({}) or more, not {}",
                            st.width / 2.0,
                            sp.radius
                        ));
                    }
                    if !(sp.sweep == 0.0 || (5.0..=3600.0).contains(&sp.sweep)) {
                        return Err(format!(
                            "{who}: a spiral turns through 5 to 3600 degrees (`sweep`), or 0 for treads of its `tread` on the middle line, not {}",
                            sp.sweep
                        ));
                    }
                    if !st.landings.is_empty() {
                        return Err(format!("{who}: a spiral stair has no landings"));
                    }
                    if st.multistorey {
                        return Err(format!("{who}: a spiral stair is not multistorey yet; give each storey its own"));
                    }
                }
                if st.edges.len() > 256 {
                    return Err(format!("{who}: a stair has 256 landing edges moved at most, not {}", st.edges.len()));
                }
                for e in &st.edges {
                    coord(&format!("{who} landing edge"), e.by)?;
                    if !(-360.0..=360.0).contains(&e.normal) || e.landing > 10_000 {
                        return Err(format!(
                            "{who}: a landing edge faces -360 to 360 degrees from the way the stair starts, of a landing 0 to 10000, not {} of {}",
                            e.normal, e.landing
                        ));
                    }
                }
                if !st.path.is_empty() {
                    if st.path.len() > 200 {
                        return Err(format!("{who}: a stair's path has 200 segments at most, not {}", st.path.len()));
                    }
                    if !st.landings.is_empty() || st.spiral.is_some() || !st.sketch.is_empty() {
                        return Err(format!(
                            "{who}: a stair drawn along a `path` has no `landings`, `spiral` or `sketch`: its landings are segments of the path"
                        ));
                    }
                    if st.path.iter().all(|s| s.landing) {
                        return Err(format!("{who}: a stair's path has a flight of steps in it, not landings alone"));
                    }
                    let mut from = st.start;
                    for (i, seg) in st.path.iter().enumerate() {
                        point(&who, seg.to)?;
                        coord(&format!("{who} path arc"), seg.arc)?;
                        if seg.to.dist(from) < 1.0 {
                            return Err(format!("{who}: segment {} of its path goes nowhere; each goes on to another point", i + 1));
                        }
                        if seg.arc.abs() > 340.0 || (seg.arc != 0.0 && seg.arc.abs() < 1.0) {
                            return Err(format!(
                                "{who}: an arc of its path turns through 1 to 340 degrees, or 0 for a straight segment, not {}",
                                seg.arc
                            ));
                        }
                        if seg.winders > 30 || (seg.winders > 0 && seg.landing) {
                            return Err(format!(
                                "{who}: `winders` (30 at most) go round the corner where a flight meets the flight before it, not on a landing"
                            ));
                        }
                        from = seg.to;
                    }
                }
                if !st.sketch.is_empty() {
                    if !(2..=1000).contains(&st.sketch.len()) {
                        return Err(format!("{who}: a stair drawn by hand has 2 to 1000 risers, not {}", st.sketch.len()));
                    }
                    if !st.landings.is_empty() || st.spiral.is_some() {
                        return Err(format!(
                            "{who}: a stair drawn by hand has no `landings` and no `spiral`: a landing is a deep tread of it"
                        ));
                    }
                    for (i, step) in st.sketch.iter().enumerate() {
                        point(&who, step.riser[0])?;
                        point(&who, step.riser[1])?;
                        if step.riser[0].dist(step.riser[1]) < 1.0 {
                            return Err(format!("{who}: riser {} is a point; a riser is a line from its left end to its right", i + 1));
                        }
                        if step.outline.len() > 64 || (1..3).contains(&step.outline.len()) {
                            return Err(format!("{who}: the outline of tread {} has 3 to 64 corners, or none", i + 1));
                        }
                        for q in &step.outline {
                            point(&who, *q)?;
                        }
                    }
                }
                if st.multistorey && st.top_level.is_none() {
                    return Err(format!("{who}: a multistorey stair climbs to a `top_level`, and stands on each level on the way"));
                }
                match st.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), st.height)?,
                }
                for (what, v) in [("width", st.width), ("riser", st.riser), ("tread", st.tread)] {
                    size(&format!("{who} {what}"), v)?;
                }
                for w in st.path.iter().filter_map(|s| s.width) {
                    size(&format!("{who} path width"), w)?;
                }
                for (what, v) in [("base_offset", st.base_offset), ("top_offset", st.top_offset)] {
                    coord(&format!("{who} {what}"), v)?;
                }
                let (bottom, top) = self.stair_span(st);
                if top <= bottom + TOL {
                    return Err(format!("{who}: its top ({top} mm) is under its foot ({bottom} mm); check its offsets"));
                }
                // Every storey: a multistorey stair's upper ones have the risers their own heights ask, and plan and 3D lay
                // them all out.
                for (i, (_, _, rise)) in self.storeys(st).into_iter().enumerate() {
                    let (n, _, _) = self.flight_of(st, rise);
                    if !(2..=MAX_RISERS).contains(&n) {
                        let storey = if i == 0 { String::new() } else { format!(" in its storey {}", i + 1) };
                        return Err(format!(
                            "{who}: {n} risers{storey}; a stair takes 2 to {MAX_RISERS}, so check its height and its riser ({} mm)",
                            st.riser
                        ));
                    }
                }
                let (n, _, _) = self.flight(st);
                landings(&who, &st.landings, Some(f64::from(n)))?;
            }
            Element::Ramp(r) => {
                if !r.type_name.is_empty() {
                    known(&who, &r.type_name, &self.types.ramp)?;
                }
                level_ok(r.level)?;
                point(&who, r.start)?;
                coord(&format!("{who} angle"), r.angle)?;
                match r.top_level {
                    Some(t) => level_ok(t)?,
                    None => size(&format!("{who} height"), r.height)?,
                }
                size(&format!("{who} width"), r.width)?;
                if !(1.0..=50.0).contains(&r.slope) {
                    return Err(format!("{who}: slope {}% isn't from 1% to 50%", r.slope));
                }
                crate::sketch::check(&who, &r.sketch)?;
                crate::ramps::check(&who, self, r)?;
                let (bottom, top) = self.span(r.level, 0.0, r.top_level, r.height);
                if top <= bottom + TOL && r.path.is_empty() {
                    return Err(format!("{who}: its top must be above its base"));
                }
                coord(&format!("{who} length"), (top - bottom) / r.slope * 100.0)?;
                landings(&who, &r.landings, None)?;
                if let Some(l) = r.landings.last().filter(|l| l.at >= top - bottom - TOL) {
                    return Err(format!("{who}: a landing {} mm up isn't below its top, {} mm up", l.at, top - bottom));
                }
            }
            Element::Railing(rl) => {
                let t = known(&who, &rl.type_name, &self.types.railing)?;
                level_ok(rl.level)?;
                coord(&format!("{who} base_offset"), rl.base_offset)?;
                match (rl.host, rl.side) {
                    (Some(h), Some(_)) => {
                        if !matches!(self.elements.get(h), Some(Element::Stair(_) | Element::Ramp(_))) {
                            return Err(format!("{who}: host {} isn't a stair or a ramp", self.shown(h)));
                        }
                    }
                    (Some(_), None) => {
                        return Err(format!("{who}: a railing on a stair or a ramp runs along its left or its right side"));
                    }
                    (None, _) => {}
                }
                if rl.host.is_none() || !rl.path.is_empty() {
                    if rl.path.len() < 2 || rl.path.len() > MAX_POINTS {
                        return Err(format!("{who}: a path needs 2 to {MAX_POINTS} points"));
                    }
                    for p in &rl.path {
                        point(&who, *p)?;
                    }
                }
                if rl.hosts.len() > MAX_POINTS {
                    return Err(format!("{who}: {} hosts; a railing follows up to {MAX_POINTS}", rl.hosts.len()));
                }
                for (i, h) in rl.hosts.iter().enumerate() {
                    if rl.host == Some(*h) || rl.hosts.get(..i).is_some_and(|before| before.contains(h)) {
                        return Err(format!("{who}: host {} is listed twice", self.shown(*h)));
                    }
                    if !matches!(
                        self.elements.get(*h),
                        Some(Element::Stair(_) | Element::Ramp(_) | Element::Floor(_) | Element::Roof(_) | Element::Toposolid(_))
                    ) {
                        return Err(format!("{who}: host {} isn't a stair, a ramp, a floor, a roof or a toposolid", self.shown(*h)));
                    }
                }
                let line = crate::stairs::railing(self, rl);
                let length: f64 = line.windows(2).map(|w| w.first().zip(w.get(1)).map_or(0.0, |(a, b)| a.0.dist(b.0))).sum();
                if length <= TOL {
                    return Err(format!("{who}: its path has no length"));
                }
                crate::railings::check_count(&who, t, length)?;
                crate::railings::check_edits(self, &who, rl)?;
            }
            Element::Roof(r) => {
                Self::check_marks_only(&r.framing_edits).map_err(|e| format!("{who}: {e}"))?;
                Self::check_rafter_cut(r).map_err(|e| format!("{who}: {e}"))?;
                known(&who, &r.type_name, &self.types.roof)?;
                level_ok(r.level)?;
                crate::fascia::check(self, r, &who)?;
                crate::gutter::check(self, r, &who)?;
                coord(&format!("{who} overhang"), r.overhang)?;
                coord(&format!("{who} offset"), r.offset)?;
                match &r.extrusion {
                    Some(x) => {
                        line(&who, x.line[0], x.line[1])?;
                        if !(2..=MAX_POINTS).contains(&x.profile.len()) {
                            return Err(format!("{who}: an extrusion's profile needs 2 to {MAX_POINTS} points"));
                        }
                        for p in &x.profile {
                            point(&who, *p)?;
                        }
                        if x.profile.windows(2).any(|w| w.first().zip(w.get(1)).is_none_or(|(a, b)| b.0 - a.0 <= TOL)) {
                            return Err(format!("{who}: its profile runs along its line one way, each point past the one before"));
                        }
                        coord(&format!("{who} from"), x.from)?;
                        coord(&format!("{who} to"), x.to)?;
                        if x.to - x.from <= TOL {
                            return Err(format!("{who}: it's swept across its line from `from` to `to`, further to the left"));
                        }
                    }
                    None => {
                        boundary(&who, &r.boundary)?;
                        if !(0.0..=MAX_SLOPE).contains(&r.slope) {
                            return Err(format!("{who}: slope {}° isn't from 0° (flat) to {MAX_SLOPE}°", r.slope));
                        }
                    }
                }
                if r.openings.len() > MAX_ROOF_POINTS {
                    return Err(format!("{who}: {} openings, more than {MAX_ROOF_POINTS}", r.openings.len()));
                }
                for o in &r.openings {
                    boundary(&format!("{who} opening"), o)?;
                }
                if r.extrusion.is_some() && !r.courtyards.is_empty() {
                    return Err(format!("{who}: courtyards are holes in a roof's footprint; cut an extrusion roof with `openings`"));
                }
                if r.courtyards.iter().map(Vec::len).sum::<usize>() > MAX_ROOF_POINTS {
                    return Err(format!("{who}: its courtyards have more than {MAX_ROOF_POINTS} points between them"));
                }
                for (i, c) in r.courtyards.iter().enumerate() {
                    boundary(&format!("{who} courtyard {i}"), c)?;
                }
                holes(&who, "courtyard", &r.boundary, &r.courtyards)?;
                if !r.slopes.is_empty() {
                    let n = r.edges().count();
                    if r.extrusion.is_some() {
                        return Err(format!("{who}: an extrusion roof has no footprint edges to give `slopes`; leave it empty"));
                    }
                    if r.slopes.len() != n {
                        return Err(format!(
                            "{who}: `slopes` has {} numbers for its {n} edges (one for each, the courtyards' after the boundary's; 0 for the roof's slope), or leave it empty",
                            r.slopes.len()
                        ));
                    }
                    if let Some((i, s)) = r.slopes.iter().enumerate().find(|(_, s)| !(0.0..=MAX_SLOPE).contains(*s)) {
                        return Err(format!("{who}: edge {i}'s slope {s}° isn't from 0° (the roof's slope) to {MAX_SLOPE}°"));
                    }
                }
                if !r.plate_offsets.is_empty() {
                    let n = r.edges().count();
                    if r.extrusion.is_some() {
                        return Err(format!("{who}: an extrusion roof has no footprint edges to give `plate_offsets`; leave it empty"));
                    }
                    if r.plate_offsets.len() != n {
                        return Err(format!(
                            "{who}: `plate_offsets` has {} numbers for its {n} edges (one for each, the courtyards' after the boundary's), or leave it empty",
                            r.plate_offsets.len()
                        ));
                    }
                    if let Some((i, d)) = r.plate_offsets.iter().enumerate().find(|(_, d)| !(d.is_finite() && d.abs() <= MAX_COORD)) {
                        return Err(format!("{who}: edge {i}'s `plate_offsets` value {d} isn't a number of mm within ±{MAX_COORD}"));
                    }
                }
                crate::sketch::check(&who, &r.sketch)?;
                if !r.shape.is_empty() {
                    if let Some(why) = r.unshapeable() {
                        return Err(format!("{who}: {why}"));
                    }
                    shape_ok(self, &who, &self.roof_as_floor(r), Variable::of(self.type_layers("roof", &r.type_name)), MAX_SHAPE_POINTS)?;
                }
                self.roof_pieces(r).map_err(|e| format!("{who}: {e}"))?;
                crate::framing::roof::check(self, r).map_err(|e| format!("{who}: {e}"))?;
            }
            Element::Sheet(sh) => {
                text(&who, "number", &sh.number)?;
                text(&who, "name", &sh.name)?;
                if sh.number.trim().is_empty() {
                    return Err(format!("{who}: a sheet needs a number"));
                }
                if !sheet_numbers.insert(sh.number.as_str()) {
                    return Err(format!("{who}: another sheet is already numbered `{}`", sh.number));
                }
                for (name, key) in SHEET_FIELDS {
                    if let Some(v) = sh.field(key) {
                        text(&who, name, v)?;
                    }
                }
                known(&who, &sh.type_name, &self.types.sheet)?;
                // Its title block is its type's, placed on it at the paper's origin (`sheet::keep_title_blocks`); a title block of
                // another type is the title block's to say.
                let want = self.types.sheet.get(&sh.type_name).and_then(|t| t.title_block.as_ref());
                if let Some(t) = want
                    && self.title_block_on(id).is_none()
                {
                    return Err(format!("{who}: its sheet type `{}` has the title block `{t}`, which it hasn't", sh.type_name));
                }
            }
            Element::Viewport(v) => {
                let Some(sheet) = self.sheet(v.sheet) else {
                    return Err(format!("{who}: {} {} isn't a sheet", self.cat(v.sheet), self.shown(v.sheet)));
                };
                let name = self.view_name(v.view).ok_or(format!(
                    "{who}: {} {} isn't a plan, a section, an elevation, a schedule or a 3D view",
                    self.cat(v.view),
                    self.shown(v.view)
                ))?;
                point(&who, v.at)?;
                if !(v.scale.is_finite() && (1.0..=100_000.0).contains(&v.scale)) {
                    return Err(format!("{who}: scale 1 : {} isn't between 1 : 1 and 1 : 100000", v.scale));
                }
                if let Some(n) = v.detail_number {
                    if n == 0 || !matches!(self.elements.get(v.view), Some(Element::Section(_))) {
                        return Err(format!("{who}: `detail_number` is a positive integer for a section viewport only"));
                    }
                    if !detail_numbers.insert((v.sheet, n)) {
                        return Err(format!("{who}: `detail_number` {n} is already used on sheet {}", sheet.number));
                    }
                }
                if !(v.angle.is_finite() && (0.0..360.0).contains(&v.angle)) {
                    return Err(format!("{who}: rotation {}° isn't between 0° and 360°", v.angle));
                }
                if !v.title_offset.is_finite() {
                    return Err(format!("{who}: `title_offset` {:?} isn't a point [x, y] in mm", [v.title_offset.0, v.title_offset.1]));
                }
                if v.title_offset != P2(0.0, 0.0)
                    && matches!(self.elements.get(v.view), Some(Element::Schedule(_) | Element::PanelSchedule(_)))
                {
                    return Err(format!("{who}: a schedule's title is its first row; it has no viewport title to set"));
                }
                if !self.viewport_types.contains_key(&v.type_name) {
                    let there: Vec<&str> = self.viewport_types.keys().map(String::as_str).collect();
                    return Err(format!(
                        "{who}: its viewport type `{}` isn't in the project: there are {}",
                        v.type_name,
                        if there.is_empty() { "none".to_string() } else { there.join(", ") }
                    ));
                }
                if let Some(other) = placed.insert(v.view, v.sheet) {
                    let number = self.sheet(other).map_or("", |s| s.number.as_str());
                    return Err(format!("{who}: {name} is on sheet {number} already; a view goes on one sheet"));
                }
            }
            Element::FramingMember(mb) => {
                text(&who, "key", &mb.key)?;
                if mb.key.trim().is_empty() {
                    return Err(format!("{who}: a framing member needs a key"));
                }
                if mb.key.chars().count() > 128 {
                    return Err(format!("{who}: its key is longer than 128 characters"));
                }
                for (what, p) in [("start", mb.start), ("end", mb.end)] {
                    for (axis, v) in ["x", "y", "z"].into_iter().zip(p) {
                        coord(&format!("{who} {what} {axis}"), v)?;
                    }
                }
                if mb.length() <= TOL {
                    return Err(format!("{who}: its start and end are in one place: it has no length"));
                }
                size(&format!("{who} width"), mb.width)?;
                size(&format!("{who} depth"), mb.depth)?;
                if !(1..=8).contains(&mb.plies) {
                    return Err(format!("{who}: `plies` is 1 to 8, not {}", mb.plies));
                }
                let unit = |what: &str, v: [f64; 3]| -> Result<[f64; 3], String> {
                    for (axis, c) in ["x", "y", "z"].into_iter().zip(v) {
                        coord(&format!("{who} {what} {axis}"), c)?;
                    }
                    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    if (len - 1.0).abs() > 1e-6 {
                        return Err(format!("{who}: `{what}` must be a unit vector, not {v:?} (its length is {len})"));
                    }
                    Ok(v)
                };
                let w = unit("width_axis", mb.width_axis)?;
                let d = unit("depth_axis", mb.depth_axis)?;
                let a = mb.axis();
                let len = mb.length();
                let a = [a[0] / len, a[1] / len, a[2] / len];
                let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
                if dot(a, w).abs() > 1e-6 || dot(a, d).abs() > 1e-6 || dot(w, d).abs() > 1e-6 {
                    return Err(format!(
                        "{who}: its width and depth axes must be square to its axis and to each other (axis {a:?}, width {w:?}, depth {d:?})"
                    ));
                }
                if let Some(rho) = mb.density
                    && !(rho.is_finite() && rho >= 0.0)
                {
                    return Err(format!("{who}: density {rho} isn't a finite number of kg/m³ at or above zero"));
                }
                if !mb.material.trim().is_empty() && !self.materials.contains_key(&mb.material) {
                    let there: Vec<&str> = self.materials.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no material `{}` (there are: {})", mb.material, there.join(", ")));
                }
                if let Some(h) = mb.host
                    && !matches!(self.elements.get(h), Some(Element::Wall(_) | Element::Floor(_) | Element::Roof(_)))
                {
                    return Err(format!("{who}: its host {} isn't a wall, a floor or a roof", self.shown(h)));
                }
                if let Some(sys) = mb.system {
                    match self.elements.get(sys) {
                        Some(Element::FramingSystem(_)) => {}
                        Some(other) => return Err(format!("{who}: its system {} is a {}", self.shown(sys), other.category())),
                        None => return Err(format!("{who}: its system {sys} doesn't exist")),
                    }
                }
            }
            Element::FramingSystem(sys) => {
                text(&who, "name", &sys.name)?;
                if !sys.type_name.is_empty() && !self.types.framing_system.contains_key(&sys.type_name) {
                    let there: Vec<&str> = self.types.framing_system.keys().map(String::as_str).collect();
                    return Err(format!("{who}: there's no Framing System type `{}` (there are: {})", sys.type_name, there.join(", ")));
                }
                if sys.host.is_some() && sys.path.is_some() {
                    return Err(format!("{who}: it has a host and a path; a system has one or the other"));
                }
                match (sys.kind, sys.host) {
                    (SystemKind::Wall, None) => {
                        return Err(format!("{who}: a wall system needs a wall as its `host`"));
                    }
                    (SystemKind::Wall, Some(h)) if !matches!(self.elements.get(h), Some(Element::Wall(_))) => {
                        return Err(format!("{who}: a wall system's host {} isn't a wall", self.shown(h)));
                    }
                    (SystemKind::Joists, Some(h)) if !matches!(self.elements.get(h), Some(Element::Floor(_))) => {
                        return Err(format!("{who}: a joist system's host {} isn't a floor", self.shown(h)));
                    }
                    (SystemKind::Rafters, Some(h)) if !matches!(self.elements.get(h), Some(Element::Roof(_))) => {
                        return Err(format!("{who}: a rafter system's host {} isn't a roof", self.shown(h)));
                    }
                    (SystemKind::Joists | SystemKind::Rafters, None) if sys.path.is_none() => {
                        return Err(format!("{who}: a {} system needs a host or a path", sys.kind.name()));
                    }
                    (SystemKind::Manual, Some(_)) => return Err(format!("{who}: a manual system has no host")),
                    (SystemKind::Manual, None) if sys.path.is_some() => return Err(format!("{who}: a manual system has no path")),
                    (_, Some(h)) if !self.elements.contains_key(h) => {
                        return Err(format!("{who}: its host {h} doesn't exist"));
                    }
                    _ => {}
                }
                if let Some([a, b]) = sys.path {
                    point(&format!("{who} path"), a)?;
                    point(&format!("{who} path"), b)?;
                    if a.dist(b) <= TOL {
                        return Err(format!("{who}: its path's ends are in one place"));
                    }
                }
                if let Some(at) = sys.at {
                    point(&format!("{who} at"), P2(at[0], at[1]))?;
                }
                if let Some([lo, hi]) = sys.envelope {
                    for (what, p) in [("envelope low", lo), ("envelope high", hi)] {
                        for (axis, v) in ["x", "y", "z"].into_iter().zip(p) {
                            coord(&format!("{who} {what} {axis}"), v)?;
                        }
                    }
                    if !(lo[0] < hi[0] && lo[1] < hi[1] && lo[2] < hi[2]) {
                        return Err(format!("{who}: its envelope runs from a low corner to a high one on every axis"));
                    }
                }
                if let Some(outline) = &sys.outline {
                    boundary(&format!("{who} outline"), outline)?;
                    openings(&who, outline, &sys.holes)?;
                } else if !sys.holes.is_empty() {
                    return Err(format!("{who}: holes need an `outline` to be cut out of"));
                }
                for (what, v) in [
                    ("spacing", sys.rule.spacing),
                    ("thickness", sys.rule.thickness),
                    ("depth", sys.rule.depth),
                    ("header_height", sys.rule.header_height),
                    ("length", sys.rule.length),
                    ("density", sys.rule.density),
                ] {
                    if let Some(v) = v
                        && !(v.is_finite() && v >= 0.0)
                    {
                        return Err(format!("{who}: the rule's `{what}` must be finite and at or above zero, not {v}"));
                    }
                }
                if let Some(v) = sys.rule.offset {
                    coord(&format!("{who} rule offset"), v)?;
                }
                if sys.rule.openings.as_ref().is_some_and(|o| o.len() > MAX_POINTS) {
                    return Err(format!("{who}: the rule's `openings` holds more than {MAX_POINTS} of them"));
                }
                let system_guid = self.guid(id);
                let mut listed = BTreeSet::new();
                let mut to_check = Vec::new();
                for (id, e) in self.elements.iter() {
                    if let Element::FramingMember(mb) = e
                        && mb.system == Some(system_guid)
                    {
                        to_check.push((id, mb));
                    }
                }
                for g in &sys.members {
                    if !listed.insert(*g) {
                        return Err(format!("{who}: its `members` names {} twice", self.shown(*g)));
                    }
                    let Some(id) = self.elements.id(*g) else {
                        return Err(format!("{who}: its member {} doesn't exist", self.shown(*g)));
                    };
                    match self.elements.get(id) {
                        Some(Element::FramingMember(mb)) if mb.system == Some(system_guid) => {}
                        Some(Element::FramingMember(_)) => {
                            return Err(format!("{who}: {} is listed as its member but belongs to another system", self.shown(*g)));
                        }
                        Some(other) => {
                            return Err(format!("{who}: its member {} is a {}", self.shown(*g), other.category()));
                        }
                        None => return Err(format!("{who}: its member {} is gone", self.shown(*g))),
                    }
                }
                let mut keys = BTreeSet::new();
                for (id, mb) in to_check {
                    if !listed.contains(&self.guid(id)) {
                        return Err(format!("{who}: member {} of it isn't in its `members`", self.shown(id)));
                    }
                    if !keys.insert(mb.key.as_str()) {
                        return Err(format!("{who}: two of its members have the key `{}`", mb.key));
                    }
                }
            }
            Element::Tag(t) => {
                let Some(host) = self.elements.get(t.host) else {
                    return Err(format!("{who}: element {} doesn't exist", t.host));
                };
                if let Some(v) = t.view.filter(|v| self.vertical_view(*v)) {
                    // A section, an elevation or a detail of one: in its drawing plane, never a ceiling plan's.
                    if t.ceiling {
                        return Err(format!("{who}: view {} is a section or an elevation, which has no ceiling plan", self.shown(v)));
                    }
                    if self.tag_point(t.host).is_none() {
                        return Err(format!("{who}: {} {} has no place in view {} to point at", host.category(), t.host, self.shown(v)));
                    }
                } else if let Some(v) = t.view {
                    // A plan view of its host's level, or a detail (callout) of one of that level's plans.
                    let level = self.level_of(e);
                    let detail = matches!(self.elements.get(v), Some(Element::DetailView(_)))
                        && level.is_some_and(|l| self.plan_level(v).is_some_and(|p| self.same(p, l)));
                    if !detail && level.and_then(|l| self.plan_view_of(v, l)).is_none() {
                        return Err(format!("{who}: view {} isn't a plan view of its host's level, or a detail of one", self.shown(v)));
                    }
                }
                if t.member.is_some() || t.span.is_some() {
                    if !matches!(host, Element::Wall(_) | Element::Floor(_) | Element::Roof(_)) {
                        return Err(format!(
                            "{who}: a framing tag or callout names a framed wall, floor or roof, not {} {}",
                            host.category(),
                            t.host
                        ));
                    }
                    if t.member.is_some() && t.span.is_some() {
                        return Err(format!("{who}: a tag names one member or calls out a field on a line, not both"));
                    }
                    // A member's tag reads its section, or its mark with `label: Mark`; a callout reads its field.
                    if t.label.as_deref().is_some_and(|l| t.span.is_some() || l != "Mark") {
                        return Err(format!(
                            "{who}: a framing tag reads its member's section, or with `label: Mark` its mark; a callout takes no `label`"
                        ));
                    }
                    if t.member.is_none() && (!t.orientation.is_horizontal() || !t.attach.is_middle()) {
                        return Err(format!(
                            "{who}: `attach` and `orientation` place a framing tag on its member; a callout lies on its line"
                        ));
                    }
                    if let Some(key) = &t.member
                        && (key.trim().is_empty() || key.chars().count() > MAX_TEXT)
                    {
                        return Err(format!("{who}: its member's key has 1 to {MAX_TEXT} characters"));
                    }
                    if let Some([a, b]) = t.span {
                        let fine = |p: P2| p.0.is_finite() && p.1.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD;
                        if !(fine(a) && fine(b)) {
                            return Err(format!("{who}: its line's ends are finite and within {MAX_COORD} mm"));
                        }
                        if a.dist(b) < 1.0 {
                            return Err(format!("{who}: its line has no length; give two points apart"));
                        }
                    }
                } else if !t.attach.is_middle() {
                    return Err(format!("{who}: `attach` places a framing tag on its member (`member`)"));
                } else if !matches!(host, Element::Door(_) | Element::Window(_)) && self.anchor(t.host).is_none() {
                    // A door or window whose wall is gone is the wall's to complain of; anything else needs a place in a plan.
                    return Err(format!(
                        "{who}: tags name what has a place in a plan (doors, windows, walls, columns, floors, rooms and the like), not {} {}",
                        host.category(),
                        t.host
                    ));
                }
                if let Some(label) = t.label.as_ref().filter(|_| t.member.is_none()) {
                    let cat = host.category();
                    let fields = crate::schedule::fields(self, cat);
                    if !fields.iter().any(|(name, _)| name == label) {
                        let names: Vec<String> = fields.into_iter().map(|(name, _)| name).collect();
                        return Err(format!("{who}: {cat} {} has no field `{label}`; its fields are: {}", t.host, names.join(", ")));
                    }
                }
                point(&format!("{who} offset"), t.offset)?;
            }
        }
        Ok(())
    }

    /// The elements of category `cat`, one of [`crate::derived::RARE`], in order of id: from the lookup when it is made,
    /// else from among every element.
    pub fn rare(&self, cat: &str) -> Vec<Id> {
        match self.derived.made(&self.elements) {
            Some(look) if crate::derived::RARE.contains(&cat) => look.rare(cat).collect(),
            _ => self.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, _)| *id).collect(),
        }
    }

    /// What its elements point at, looked up the other way, and its walls: kept with it, and brought up to date from the
    /// model it was copied from by what changed.
    pub fn lookup(&self) -> Arc<crate::derived::Lookup> {
        self.derived.lookup(&self.elements)
    }

    /// The tile index of its walls and runs, kept with it until its elements or its types change.
    pub(crate) fn wall_index(&self) -> Arc<walls::Index> {
        let index = self.derived.index(&self.elements, &self.types, || walls::Index::new(self), |parent, ids| parent.updated(self, ids));
        // Its twin, which tests hold it to: the index made of every element.
        #[cfg(test)]
        assert!(index.same(&walls::Index::new(self)), "the walls' index brought up to date isn't the one made of every element");
        index
    }

    /// What changed from `before` to this model: the elements a command added, changed or removed, when it changed nothing
    /// else (no type, material, family, setting or other entry of the project), and this model is the one it made of
    /// `before`; else everything.
    pub fn changed_since(&self, before: &Model) -> Changed {
        if !self.same_settings(before) {
            return Changed::All;
        }
        self.elements.changed_since(&before.elements)
    }

    /// What changed from `before` to this model, exactly: the elements that differ (made, changed, removed, or given another GUID),
    /// and whether anything but the elements and the ids still to give did. Where [`Model::changed_since`] can only say
    /// "everything", every element is compared: a person's undo needs the exact list (`Session::undo_own`).
    pub fn diff(&self, before: &Model) -> (BTreeSet<Id>, bool) {
        let candidates: BTreeSet<Id> = match self.elements.changed_since(&before.elements) {
            Changed::Ids(ids) => ids,
            Changed::All => self.elements.keys().chain(before.elements.keys()).copied().collect(),
        };
        let differ = |id: &Id| self.elements.get(*id) != before.elements.get(*id) || self.elements.guid(*id) != before.elements.guid(*id);
        (candidates.into_iter().filter(differ).collect(), !self.same_settings(before))
    }

    /// Whether everything but the elements and the ids still to give is the same in both. Every field is named, so a new
    /// one must say how it compares.
    pub(crate) fn same_settings(&self, o: &Model) -> bool {
        let Model {
            format,
            name,
            uid,
            units,
            decimals,
            signs,
            rounding,
            display,
            language,
            room_area,
            halftone,
            next_id: _,
            types,
            materials,
            images,
            pdfs,
            clouds,
            cads,
            families,
            parameters,
            dictionaries,
            parameter_map,
            view_filters,
            view_templates,
            schedule_styles,
            phases,
            phase_filters,
            phase_overrides,
            option_sets,
            line_weights,
            standard,
            standards,
            adopt_dimension_types,
            codes,
            building_code: _,
            stair_rules: _,
            building_codes: _,
            object_styles,
            subcategories,
            line_patterns,
            line_styles,
            fill_patterns,
            region_types,
            area_sets,
            area_types,
            text_types,
            viewport_types,
            dimension_types,
            spot_coordinate_types,
            spot_elevation_types,
            level_types,
            section_types,
            elevation_types,
            grid_types,
            detail_groups,
            model_groups,
            title_blocks,
            title_values,
            reinforcement,
            print_sets,
            publish_sets,
            starting_view,
            plant_databases,
            browser,
            browser_schemes,
            voltages,
            distribution_systems,
            wire_types,
            georeference,
            spatial_guids,
            pinned,
            demand_factors,
            routing_settings,
            coordinates,
            classification,
            elements: _,
            library,
            loaded,
            derived: _,
            code_cache: _,
            room_area_default,
        } = self;
        *format == o.format
            && *name == o.name
            && *uid == o.uid
            && *units == o.units
            && *decimals == o.decimals
            && *signs == o.signs
            && *rounding == o.rounding
            && *display == o.display
            && *language == o.language
            && *room_area == o.room_area
            && *room_area_default == o.room_area_default
            && *halftone == o.halftone
            && *types == o.types
            && *materials == o.materials
            && *images == o.images
            && *pdfs == o.pdfs
            && *clouds == o.clouds
            && *cads == o.cads
            && *families == o.families
            && *parameters == o.parameters
            && *dictionaries == o.dictionaries
            && *parameter_map == o.parameter_map
            && *view_filters == o.view_filters
            && *view_templates == o.view_templates
            && *schedule_styles == o.schedule_styles
            && *phases == o.phases
            && *phase_filters == o.phase_filters
            && *phase_overrides == o.phase_overrides
            && *option_sets == o.option_sets
            && *line_weights == o.line_weights
            && *standard == o.standard
            && *standards == o.standards
            && *adopt_dimension_types == o.adopt_dimension_types
            && *codes == o.codes
            && *object_styles == o.object_styles
            && *subcategories == o.subcategories
            && *line_patterns == o.line_patterns
            && *line_styles == o.line_styles
            && *fill_patterns == o.fill_patterns
            && *region_types == o.region_types
            && *area_sets == o.area_sets
            && *area_types == o.area_types
            && *text_types == o.text_types
            && *viewport_types == o.viewport_types
            && *dimension_types == o.dimension_types
            && *spot_coordinate_types == o.spot_coordinate_types
            && *spot_elevation_types == o.spot_elevation_types
            && *level_types == o.level_types
            && *section_types == o.section_types
            && *elevation_types == o.elevation_types
            && *grid_types == o.grid_types
            && *detail_groups == o.detail_groups
            && *model_groups == o.model_groups
            && *title_blocks == o.title_blocks
            && *title_values == o.title_values
            && *reinforcement == o.reinforcement
            && *print_sets == o.print_sets
            && *publish_sets == o.publish_sets
            && *starting_view == o.starting_view
            && *plant_databases == o.plant_databases
            && *browser == o.browser
            && *browser_schemes == o.browser_schemes
            && *voltages == o.voltages
            && *distribution_systems == o.distribution_systems
            && *wire_types == o.wire_types
            && *georeference == o.georeference
            && *spatial_guids == o.spatial_guids
            && *pinned == o.pinned
            && *demand_factors == o.demand_factors
            && *routing_settings == o.routing_settings
            && *coordinates == o.coordinates
            && *classification == o.classification
            && *library == o.library
            && loaded.len() == o.loaded.len()
            && loaded.iter().zip(&o.loaded).all(|((a, x), (b, y))| a == b && Arc::ptr_eq(x, y))
    }

    fn cat(&self, id: impl Key) -> &'static str {
        self.elements.get(id).map_or("element", Element::category)
    }
}

/// The element a [`Model::check`] error is about: its messages about an element start with the
/// element's category and id, `door 12: …`.
pub fn culprit(error: &str) -> Option<Id> {
    let mut words = error.split_whitespace();
    words.next()?;
    words.next()?.trim_end_matches(':').parse().ok()
}

#[cfg(test)]
thread_local! {
    /// How many times this thread's [`Model::check_changed`] checked the whole model.
    pub(crate) static FALLBACKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What [`Model::check`] holds in common between elements while it goes through them.
#[derive(Default)]
struct Tally<'a> {
    level_names: BTreeSet<&'a str>,
    grid_names: BTreeSet<&'a str>,
    link_names: BTreeSet<&'a str>,
    view_names: BTreeSet<&'a str>,
    /// The schedules every project has that the project has made its own: one each.
    twins: BTreeSet<&'a str>,
    /// The categories whose standard schedule the project has made its own: one each.
    standards: BTreeSet<String>,
    /// Each level's primary floor and ceiling plan: one each, by the level's GUID and whether it is the ceiling plan.
    primary_plans: BTreeSet<(Guid, bool)>,
    /// A primary plan's name, and the name of its level: the one name a view may share with a level is its own.
    primary_names: BTreeMap<&'a str, &'a str>,
    sheet_numbers: BTreeSet<&'a str>,
    /// The sheets a title block stands on: one each.
    title_blocks: BTreeSet<Guid>,
    /// Each view on a sheet: the sheet.
    placed: BTreeMap<Guid, Guid>,
    detail_numbers: BTreeSet<(Guid, u64)>,
    /// Openings by host wall, in the order they start along it.
    spans: BTreeMap<Guid, Vec<OpeningSpan>>,
    /// The members each view's detail groups and repeating details place.
    members_placed: BTreeMap<Guid, usize>,
    /// Whether components' shapes build, by family, type and values (as JSON).
    shapes: HashMap<crate::component_geometry::Key, Result<(), String>>,
    /// The project's information element, once seen.
    project_info: Option<Id>,
    /// Each group member: its group.
    grouped: BTreeMap<Guid, Id>,
    /// Each array's item: its array.
    arrayed: BTreeMap<Guid, Id>,
    /// The curtain wall cells a wall stands in so far.
    panel_cells: BTreeSet<(Guid, i64, i64)>,
    /// Spatial index for checking joined beam end extensions without O(N^2) neighbor scans; built lazily.
    run_index: Option<crate::walls::Index>,
}

#[cfg(test)]
thread_local! {
    /// Whether [`Model::check`] goes through the elements one by one on this thread, for the tests that hold the two together.
    pub(crate) static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(not(test))]
thread_local! {
    static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl<'a> Tally<'a> {
    /// `other`, of the elements after these, added to this; none where the two hold what the whole may hold once.
    fn join(&mut self, other: Tally<'a>) -> Option<()> {
        fn once<'a>(into: &mut BTreeSet<&'a str>, from: BTreeSet<&'a str>) -> Option<()> {
            for n in from {
                into.insert(n).then_some(())?;
            }
            Some(())
        }
        once(&mut self.level_names, other.level_names)?;
        once(&mut self.grid_names, other.grid_names)?;
        once(&mut self.link_names, other.link_names)?;
        once(&mut self.view_names, other.view_names)?;
        once(&mut self.twins, other.twins)?;
        for cat in other.standards {
            if !self.standards.insert(cat) {
                return None;
            }
        }
        for plan in other.primary_plans {
            if !self.primary_plans.insert(plan) {
                return None;
            }
        }
        self.primary_names.extend(other.primary_names);
        once(&mut self.sheet_numbers, other.sheet_numbers)?;
        for sheet in other.title_blocks {
            self.title_blocks.insert(sheet).then_some(())?;
        }
        for (view, sheet) in other.placed {
            self.placed.insert(view, sheet).is_none().then_some(())?;
        }
        for number in other.detail_numbers {
            self.detail_numbers.insert(number).then_some(())?;
        }
        for (view, n) in other.members_placed {
            let total = self.members_placed.entry(view).or_default();
            *total = total.saturating_add(n);
            (*total <= crate::groups::MAX_PLACED).then_some(())?;
        }
        for cell in other.panel_cells {
            self.panel_cells.insert(cell).then_some(())?;
        }
        if let Some(id) = other.project_info {
            self.project_info.replace(id).is_none().then_some(())?;
        }
        for (member, group) in other.grouped {
            self.grouped.insert(member, group).is_none().then_some(())?;
        }
        for (item, array) in other.arrayed {
            self.arrayed.insert(item, array).is_none().then_some(())?;
        }
        // Each wall's openings in the order they start along it, those that start together in the order of their ids: as each,
        // inserted after those that start where it does or before, leaves them.
        for (host, spans) in other.spans {
            let list = self.spans.entry(host).or_default();
            list.extend(spans);
            list.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        }
        self.shapes.extend(other.shapes);
        Some(())
    }
}

pub(crate) fn coord(what: &str, v: f64) -> Result<(), String> {
    // A huge number said in full is hundreds of digits: said with its exponent instead.
    let said = if v.abs() >= 1e15 { format!("{v:e}") } else { format!("{v}") };
    if v.is_finite() && v.abs() <= MAX_COORD { Ok(()) } else { Err(format!("{what}: {said} is not a usable number in mm")) }
}

/// Whether `b` is a section box: usable numbers, and some room between its planes on each axis.
fn section_box_ok(who: &str, b: &SectionBox) -> Result<(), String> {
    for (axis, (lo, hi)) in ["x", "y", "z"].into_iter().zip(b.min.into_iter().zip(b.max)) {
        coord(&format!("{who} section box {axis}"), lo)?;
        coord(&format!("{who} section box {axis}"), hi)?;
        if hi - lo < MIN_SECTION_BOX {
            return Err(format!(
                "{who}: its section box runs from {lo} to {hi} mm in {axis}; its max is at least {MIN_SECTION_BOX} mm past its min on each axis"
            ));
        }
    }
    Ok(())
}

/// Whether `cam` is a camera a view can stand at: an eye and a target that are usable numbers, apart, so the view has a
/// direction to look in.
fn camera_ok(who: &str, cam: &ViewCamera) -> Result<(), String> {
    for (what, p) in [("eye", cam.eye), ("target", cam.target)] {
        for (axis, v) in ["x", "y", "z"].into_iter().zip(p) {
            coord(&format!("{who} camera {what} {axis}"), v)?;
        }
    }
    let across = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] - b[k]).fold(0.0, |s, d| s + d * d).sqrt();
    if across(cam.eye, cam.target) <= TOL {
        return Err(format!("{who}: its camera's eye is on its target, so it has nothing to look at; give them two points a little apart"));
    }
    Ok(())
}

/// Whether `r` is a plan's own view range that makes sense on its own ([`crate::view_range::range_ok`]).
pub fn range_ok(who: &str, r: &ViewRange) -> Result<(), String> {
    crate::view_range::range_ok(who, r, false)
}

fn size(what: &str, v: f64) -> Result<(), String> {
    coord(what, v)?;
    if v > 0.0 { Ok(()) } else { Err(format!("{what} must be above zero, got {v}")) }
}

pub(crate) fn point(who: &str, p: P2) -> Result<(), String> {
    coord(&format!("{who} x"), p.0)?;
    coord(&format!("{who} y"), p.1)
}

/// `n` more members placed in `view` (by a detail group or a repeating detail), of the `placed` already: an error naming
/// `who` when the view would draw more than [`crate::groups::MAX_PLACED`] of them.
fn placing(who: &str, placed: &mut BTreeMap<Guid, usize>, view: Guid, n: usize) -> Result<(), String> {
    let total = placed.entry(view).or_default();
    *total = total.saturating_add(n);
    match *total > crate::groups::MAX_PLACED {
        true => Err(format!(
            "{who}: its view would draw {total} group members (a group places each of its type's members, a repeating detail \
             once for each repeat); a view draws up to {}, so use fewer repeats or a smaller group",
            crate::groups::MAX_PLACED
        )),
        false => Ok(()),
    }
}

/// A crop region from its corner `a` to `b`: finite, and `a` south-west of `b` (in a section, below
/// and before it).
fn crop(who: &str, a: P2, b: P2) -> Result<(), String> {
    point(&format!("{who} crop"), a)?;
    point(&format!("{who} crop"), b)?;
    if a.0 < b.0 - TOL && a.1 < b.1 - TOL {
        Ok(())
    } else {
        Err(format!("{who}: a crop region runs from its south-west corner to its north-east one (in a section, bottom left to top right)"))
    }
}

/// Landings between runs, going up: each a run of two risers or more from the last and to the
/// next (on a stair of `risers`), after a whole number of them; or on a ramp, up from its foot;
/// each turning square or back.
fn landings(who: &str, landings: &[Landing], risers: Option<f64>) -> Result<(), String> {
    if landings.len() > 100 {
        return Err(format!("{who}: more than 100 landings"));
    }
    let mut last = 0.0;
    for l in landings {
        coord(&format!("{who} landing"), l.at)?;
        // Straight on, back beside the run, or any angle between a slight turn and a sharp one: past 135 degrees the
        // landing would reach far out to where the outside edges meet.
        if !(l.turn == 0.0 || l.turn.abs() == 180.0 || (5.0..=135.0).contains(&l.turn.abs())) {
            return Err(format!(
                "{who}: a landing turns 0 (straight on), 5 to 135 or -5 to -135 (left or right, 90 a square turn), or 180 or -180 \
                 (back beside the run, to its left or its right), not {}",
                l.turn
            ));
        }
        if l.winders > 0 && (risers.is_none() || l.turn == 0.0) {
            return Err(format!("{who}: winders go round a stair's turn of 90 or 180, not straight on and not on a ramp"));
        }
        if l.winders > 30 {
            return Err(format!("{who}: {} winders in one turn; 30 at most", l.winders));
        }
        coord(&format!("{who} landing width"), l.width)?;
        if l.width < 0.0 || (l.width > 0.0 && l.width < 100.0) {
            return Err(format!(
                "{who}: the run after a landing is `width` 100 mm wide or more, or 0 for as wide as the run before, not {}",
                l.width
            ));
        }
        if l.width > 0.0 && (l.winders > 0 || !matches!(l.turn.abs(), 0.0 | 90.0 | 180.0)) {
            return Err(format!(
                "{who}: the next run takes a `width` of its own after a landing that goes straight on, turns square or turns back, not on winders or at another angle"
            ));
        }
        coord(&format!("{who} landing length"), l.length)?;
        if l.length < 0.0 {
            return Err(format!("{who}: a landing's `length` is 0 (as deep as the stair is wide) or more, not {}", l.length));
        }
        if l.balance > 0 && l.winders == 0 {
            return Err(format!("{who}: `balance` runs winders into the flights beside them, and this turn has no winders"));
        }
        if l.balance > 30 {
            return Err(format!("{who}: winders balanced over {} treads of each flight; 30 at most", l.balance));
        }
        let (wound, into) = (f64::from(l.wound()), f64::from(l.balance));
        match risers {
            Some(_) if l.at.fract() != 0.0 => return Err(format!("{who}: a landing goes after a whole number of risers, not {}", l.at)),
            Some(n) if l.at - into < last + 2.0 || l.at + wound + into > n - 2.0 => {
                return Err(format!(
                    "{who}: a landing after {} risers leaves a run of fewer than 2 risers{}; each run needs 2 or more",
                    l.at,
                    if into > 0.0 { " once its winders are balanced into the flights" } else { "" }
                ));
            }
            None if l.at <= last + TOL => {
                return Err(format!("{who}: a landing {} mm up isn't above its foot or the landing before it", l.at));
            }
            _ => {}
        }
        last = l.at + wound + into;
    }
    Ok(())
}

/// `ring` counter-clockwise.
pub(crate) fn ccw(ring: &[P2]) -> Vec<P2> {
    if geom::area(ring) < 0.0 { ring.iter().rev().copied().collect() } else { ring.to_vec() }
}

/// What lies inside `loops` (an outline, then holes in it) and outside `holes`: [`crate::triangulation::pieces`].
fn solid(loops: &[Vec<P2>], holes: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let Some((outline, inner)) = loops.split_first() else { return Vec::new() };
    let cuts: Vec<Vec<P2>> = inner.iter().chain(holes).cloned().collect();
    crate::triangulation::pieces(outline, &cuts)
}

/// A floor's shape: no more points and lines than it may have, each point finite and in range, inside the outline and in
/// no opening, none within a millimetre of another, each line's ends points or corners, no slope arrow, and the whole
/// triangulating (no line crossing another, an opening or the outline).
fn shape_ok(m: &Model, who: &str, f: &Floor, variable: Option<Variable>, max_points: usize) -> Result<(), String> {
    let sh = &f.shape;
    if sh.is_empty() {
        return Ok(());
    }
    if sh.points.len() > max_points || sh.lines.len() > MAX_SPLIT_LINES {
        return Err(format!("{who}: a shape has at most {max_points} points and {MAX_SPLIT_LINES} split lines"));
    }
    if f.slope != 0.0 {
        return Err(format!(
            "{who}: a shaped floor takes its falls from its points, not a slope arrow too: `modify` its `slope` to 0, or `reset_shape`"
        ));
    }
    let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
    let near = |r: &[P2], q: P2| geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    for x in &sh.points {
        point(&format!("{who} shape point"), x.at)?;
        if !(x.z.is_finite() && x.z.abs() <= MAX_COORD) {
            return Err(format!("{who}: the shape point at {} has a height `z` of {}: it must be a number in mm", at(x.at), x.z));
        }
        if !geom::contains(&f.boundary, x.at) && !near(&f.boundary, x.at) {
            return Err(format!("{who}: the shape point at {} is outside its outline", at(x.at)));
        }
        if f.openings.iter().any(|o| geom::contains(o, x.at) && !near(o, x.at)) {
            return Err(format!("{who}: the shape point at {} is in an opening", at(x.at)));
        }
        // The top is flat between its corners, so the variable layer is thinnest at one of them.
        if let Some(v) = variable
            && v.thickness + x.z < -0.01
        {
            let left = ((v.thickness + x.z) * 10.0).round() / 10.0;
            return Err(format!(
                "{who}: at the shape point at {} the variable layer would be {left} mm: raise the point by {} mm, or thicken the \
                 variable layer",
                at(x.at),
                -left
            ));
        }
    }
    // Sorted along x, a point's near neighbours are the next ones within a millimetre of it along x: a survey's thousands
    // are checked without each against each.
    let mut by_x: Vec<P2> = sh.points.iter().map(|x| x.at).collect();
    by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (k, x) in by_x.iter().enumerate() {
        if let Some(y) = by_x.iter().skip(k + 1).take_while(|y| y.0 - x.0 <= TOL).find(|y| y.dist(*x) <= TOL) {
            return Err(format!(
                "{who}: the shape points at {} and {} are within a millimetre of each other: one is enough",
                at(*x),
                at(*y)
            ));
        }
    }
    let corners: Vec<P2> = f.boundary.iter().chain(f.openings.iter().flatten()).copied().collect();
    for l in &sh.lines {
        line(&format!("{who} split line"), l.a, l.b)?;
        let known = |q: P2| sh.points.iter().any(|x| x.at.dist(q) <= TOL) || corners.iter().any(|c| c.dist(q) <= TOL);
        if let Some(end) = [l.a, l.b].into_iter().find(|q| !known(*q)) {
            return Err(format!(
                "{who}: the split line from {} to {} ends at {}, which is no point of its shape and no corner: add a point there",
                at(l.a),
                at(l.b),
                at(end)
            ));
        }
    }
    // The one the drawing after this command uses too, kept between them.
    m.triangulated(f, &f.openings).as_ref().as_ref().map(|_| ()).map_err(|why| {
        let why = why.replace("the line", "the split line").replace("of a hole", "of an opening").replace("a hole", "an opening");
        format!("{who}: {why}")
    })
}

/// An outline: 3 to [`MAX_POINTS`] points around some area.
/// A frozen room's kept boundary: rings of usable points, and some boundary to keep.
pub(crate) fn kept(who: &str, r: &Room) -> Result<(), String> {
    let Some(k) = &r.kept else { return Ok(()) };
    if k.centre.is_none() && k.finish.is_none() {
        return Err(format!(
            "{who}: the room is frozen but unbounded (not enclosed, or in a space another room has); a room is frozen with \
             the boundary it has, so give it one first (walls or room separation lines round it, the other room deleted or \
             parted from it), or leave it unfrozen"
        ));
    }
    for (at, g) in [("centre", &k.centre), ("finish", &k.finish)] {
        let Some(g) = g else { continue };
        if g.holes.iter().map(Vec::len).sum::<usize>().saturating_add(g.outer.len()) > MAX_POINTS {
            return Err(format!("{who}: its kept {at} boundary has more than {MAX_POINTS} points"));
        }
        boundary(&format!("{who} (room) kept {at} boundary"), &g.outer)?;
        for h in &g.holes {
            boundary(&format!("{who} (room) kept {at} island"), h)?;
        }
    }
    Ok(())
}

fn boundary(who: &str, ring: &[P2]) -> Result<(), String> {
    if ring.len() < 3 || ring.len() > MAX_POINTS {
        return Err(format!("{who}: a boundary needs 3 to {MAX_POINTS} points"));
    }
    for p in ring {
        point(who, *p)?;
    }
    if geom::area(ring).abs() <= TOL * TOL {
        return Err(format!("{who}: its boundary encloses no area"));
    }
    Ok(())
}

/// A floor's or a ceiling's openings: at most [`MAX_POINTS`] points between them, each an outline
/// inside `outline`, clear of it and of the others.
fn openings(who: &str, outline: &[P2], rings: &[Vec<P2>]) -> Result<(), String> {
    if rings.iter().map(Vec::len).sum::<usize>() > MAX_POINTS {
        return Err(format!("{who}: its openings have more than {MAX_POINTS} points between them"));
    }
    for (i, o) in rings.iter().enumerate() {
        boundary(&format!("{who} opening {i}"), o)?;
    }
    holes(who, "opening", outline, rings)
}

/// Holes in an outline (a roof's courtyards, a floor's or a ceiling's openings): each inside
/// `outline`, clear of it and of the others.
fn holes(who: &str, what: &str, outline: &[P2], rings: &[Vec<P2>]) -> Result<(), String> {
    // Whether `p` is inside `ring` (or outside it), more than TOL from its edges.
    let clear = |ring: &[P2], p: P2, inside: bool| {
        geom::contains(ring, p) == inside && geom::ring_edges(ring).all(|(a, b)| geom::dist_to_segment(p, a, b) > TOL)
    };
    let cross =
        |r: &[P2], s: &[P2]| geom::ring_edges(r).any(|(a, b)| geom::ring_edges(s).any(|(c, d)| geom::crossing(a, b, c, d).is_some()));
    for (i, c) in rings.iter().enumerate() {
        if !c.iter().all(|p| clear(outline, *p, true)) || cross(c, outline) {
            return Err(format!("{who}: {what} {i} isn't inside its outline"));
        }
        for (j, o) in rings.iter().enumerate().skip(i + 1) {
            if !c.iter().all(|p| clear(o, *p, false)) || !o.iter().all(|p| clear(c, *p, false)) || cross(c, o) {
                return Err(format!("{who}: {what}s {i} and {j} overlap"));
            }
        }
    }
    Ok(())
}

fn line(who: &str, a: P2, b: P2) -> Result<(), String> {
    point(who, a)?;
    point(who, b)?;
    if a.dist(b) > TOL { Ok(()) } else { Err(format!("{who}: too short ({} mm)", a.dist(b))) }
}

fn text(who: &str, what: &str, s: &str) -> Result<(), String> {
    if s.chars().count() <= MAX_TEXT { Ok(()) } else { Err(format!("{who}: {what} is longer than {MAX_TEXT} characters")) }
}

/// The type named `name`, or an error listing the types there are.
fn known<'a, T>(who: &str, name: &str, types: &'a BTreeMap<String, T>) -> Result<&'a T, String> {
    types.get(name).ok_or_else(|| {
        let names: Vec<&str> = types.keys().map(String::as_str).collect();
        format!("{who}: type `{name}` doesn't exist (there are: {})", names.join(", "))
    })
}

/// SplitMix64: spreads a seed over all 64 bits.
pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn fresh_uid() -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    mix(nanos ^ u64::from(std::process::id()).rotate_left(32))
}

/// A project file's top object as [`Model::read_on_every_core`] reads it in one pass: each element's raw text by its key, and each
/// other field's raw text by its name. The last of a key said twice is the one kept, as a JSON value keeps it.
struct TopLevel<'a> {
    rest: BTreeMap<String, &'a serde_json::value::RawValue>,
    elements: Option<BTreeMap<String, &'a serde_json::value::RawValue>>,
}

impl<'de: 'a, 'a> Deserialize<'de> for TopLevel<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> serde::de::Visitor<'de> for V<'a> {
            type Value = TopLevel<'a>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a project's object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<TopLevel<'a>, A::Error> {
                let mut top = TopLevel { rest: BTreeMap::new(), elements: None };
                while let Some(key) = map.next_key::<String>()? {
                    if key == "elements" {
                        top.elements = Some(map.next_value()?);
                    } else {
                        top.rest.insert(key, map.next_value()?);
                    }
                }
                Ok(top)
            }
        }
        d.deserialize_map(V(std::marker::PhantomData))
    }
}

/// A file from before pens (format 3 and older) as one after: each line weight of a view's, a filter's or a phase's
/// overrides (the `weight` of a `cut` or `projection` style) was pixels of a sheet's drawing, [`crate::sheet::DENSITY`] to
/// the mm, and is the pen nearest that wide on paper. A weight that isn't a number is left for reading to refuse.
fn pens_from_pixels(v: &mut serde_json::Value) {
    use serde_json::Value;
    match v {
        Value::Object(o) => {
            for (k, v) in o.iter_mut() {
                if let ("cut" | "projection", Some(px)) = (k.as_str(), v.get("weight").and_then(Value::as_f64)) {
                    v["weight"] = crate::pen::Pen::nearest(px / crate::sheet::DENSITY).0.into();
                }
                pens_from_pixels(v);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(pens_from_pixels),
        _ => {}
    }
}
/// A door's or a window's place in its wall: how far along it the opening runs, the sill and the head above
/// the wall's own base, and which opening it is.
struct OpeningSpan {
    start: f64,
    end: f64,
    sill: f64,
    head: f64,
    id: Id,
}

/// A room-bounding wall's centreline segment. Only straight walls have eligible parallel-connection caps.
struct WallSegment {
    start: P2,
    end: P2,
    half: f64,
    caps: [bool; 2],
}

/// Where the line from `from` through `end` reaches the centre line of a wall that `end` lies inside (within half the wall's
/// thickness of that line), carrying on the way it points; `end` itself when it lies in no wall or is on a centre line already.
fn to_centre(from: P2, end: P2, walls: &[WallSegment]) -> P2 {
    let way = (end - from).unit();
    if !way.is_finite() {
        return end;
    }
    walls
        .iter()
        .filter(|s| s.half > 0.0 && geom::dist_to_segment(end, s.start, s.end) <= s.half + TOL)
        .filter_map(|s| {
            // Far enough to cross a wall met at a slant, short of the wall beyond it.
            let reach = 4.0 * s.half + TOL;
            geom::crossing(end, end + way * reach, s.start, s.end).map(|t| t * reach)
        })
        .min_by(f64::total_cmp)
        .map_or(end, |d| end + way * d)
}

/// A parallel separator continuing a straight wall's end can meet its cap without ever crossing its centre line.
/// Join only there, within the wall's thickness: never along its side, across a gap, or pointing back over the wall.
fn parallel_wall_end(from: P2, end: P2, walls: &[WallSegment]) -> Option<P2> {
    let way = (end - from).unit();
    walls
        .iter()
        .filter(|s| s.half > 0.0 && (s.end - s.start).unit().cross(way).abs() <= 1e-9)
        .flat_map(|s| [(s.start, s.end, s.half, s.caps[0]), (s.end, s.start, s.half, s.caps[1])])
        .filter(|&(cap, other, half, actual_cap)| {
            let inward = (other - cap).unit();
            actual_cap && inward.dot(way) > 0.0 && (end - cap).dot(inward).abs() <= TOL && end.dist(cap) <= half + TOL
        })
        .map(|(cap, _, _, _)| cap)
        .filter(|cap| end.dist(*cap) > TOL)
        .min_by(|a, b| end.dist(*a).total_cmp(&end.dist(*b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parallel_separator_does_not_treat_internal_arc_chord_ends_as_wall_caps() {
        let mut m = Model::new("Arc cap control");
        let level = m.guid(100000);
        let id = m.insert(wall(level, P2(0.0, 0.0), P2(8000.0, 0.0)));
        if let Some(Element::Wall(w)) = m.elements.get_mut(id) {
            w.arc = 90.0;
        }
        let segments = m.wall_segments(&level, None, true);
        assert!(segments.len() > 3);
        let s = &segments[1];
        let (a, b, half) = (s.start, s.end, s.half);
        let way = (b - a).unit();
        let end = b + way.perp() * half;
        assert_eq!(parallel_wall_end(end + way * 1000.0, end, &segments), None);
    }

    fn wall(level: Guid, a: P2, b: P2) -> Element {
        Element::Wall(Wall {
            params: Default::default(),
            void_cuts: Vec::new(),
            type_name: "Generic - 200mm".into(),
            level,
            start: a,
            end: b,
            top_level: None,
            height: 3000.0,
            base_offset: 0.0,
            top_offset: 0.0,
            arc: 0.0,
            location: Location::Centre,
            attach_top: None,
            attach_base: None,
            room_bounding: true,
            room_area: None,
            join: true,
            joined_by: Vec::new(),
            curtain: None,
            panel_of: None,
            slant: 0.0,
            profile: Vec::new(),
            framing_edits: Vec::new(),
            imported: None,
            sweeps: Vec::new(),
            reveals: Vec::new(),
        })
    }

    /// A 6 x 4 m box of walls on Level 1 (id 100000), returning the bottom wall's id.
    fn boxed(m: &mut Model) -> Id {
        let (a, b, c, d) = (P2(0.0, 0.0), P2(6000.0, 0.0), P2(6000.0, 4000.0), P2(0.0, 4000.0));
        let bottom = m.insert(wall(m.guid(100000), a, b));
        for (s, e) in [(b, c), (c, d), (d, a)] {
            m.insert(wall(m.guid(100000), s, e));
        }
        bottom
    }

    fn door(host: Guid, offset: f64) -> Element {
        Element::Door(Opening {
            params: Default::default(),
            family: None,
            type_name: "Single 900 x 2100".into(),
            host,
            offset,
            sill: 0.0,
            mark: String::new(),
            flip_facing: false,
            flip_hand: false,
            slanted: false,
            cell: None,
        })
    }

    #[test]
    fn a_new_model_has_two_levels_and_checks_clean() {
        let m = Model::new("House");
        let names: Vec<&str> = m.levels().iter().map(|(_, l)| l.name.as_str()).collect();
        assert_eq!(names, ["Level 1", "Level 2"]);
        assert_eq!(m.check(), Ok(()));
    }

    #[test]
    fn walls_constrained_to_a_level_take_its_height() {
        let mut m = Model::new("t");
        let id = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        let two = m.guid(100001);
        if let Some(Element::Wall(w)) = m.elements.get_mut(id) {
            w.top_level = Some(two);
            w.base_offset = 100.0;
        }
        let w = m.wall(id).unwrap();
        assert_eq!((m.base_z(w), m.top_z(w)), (100.0, 3000.0));
    }

    #[test]
    fn plans_cut_the_walls_that_span_their_cut_plane() {
        let mut m = Model::new("t");
        let one = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        let tall = m.insert(wall(m.guid(100000), P2(0.0, 1000.0), P2(5000.0, 1000.0)));
        if let Some(Element::Wall(w)) = m.elements.get_mut(tall) {
            w.height = 6000.0;
        }
        let (one, tall) = (m.wall(one).unwrap(), m.wall(tall).unwrap());
        assert!(m.cut_by(one, 100000) && !m.cut_by(one, 100001));
        assert!(m.cut_by(tall, 100000) && m.cut_by(tall, 100001));
    }

    #[test]
    fn walls_join_where_they_meet_but_not_across_levels() {
        let mut m = Model::new("t");
        let bottom = boxed(&mut m);
        // Mitred at the corners: the outer corner where the outer faces cross.
        assert!(walls::cap(&m, bottom, false).contains(&P2(-100.0, -100.0)));
        // A partition ending mid-span on the bottom wall stops at its face.
        let t = m.insert(wall(m.guid(100000), P2(3000.0, 0.0), P2(3000.0, 4000.0)));
        assert_eq!(walls::cap(&m, t, false), [P2(3100.0, 100.0), P2(2900.0, 100.0)]);
        // A wall upstairs meeting the same corner doesn't join walls downstairs.
        let up = m.insert(wall(m.guid(100001), P2(0.0, 0.0), P2(0.0, -3000.0)));
        assert_eq!(walls::cap(&m, up, false), [P2(-100.0, 0.0), P2(100.0, 0.0)]);
    }

    #[test]
    fn components_sharing_a_shape_are_each_checked_and_the_first_that_fails_is_named() {
        use serde_json::json;
        let mut s = crate::engine::Session::new();
        let width = json!({"name": "Width", "instance": true, "value": 500});
        let form = json!({"profile": [[0, 0], ["Width", 0], ["Width", 100], [0, 100]], "to": 100});
        s.execute("family", &json!({"name": "Slab", "parameters": [width], "forms": [form], "types": {"A": {}}})).unwrap();
        for _ in 0..3 {
            s.execute("component", &json!({"family": "Slab", "at": [0, 0]})).unwrap();
        }
        s.model.check().unwrap();
        // Two with a width no profile has, the same one: each its own error, the first named.
        let ids: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).collect();
        let m = s.model_mut();
        for id in &ids[1..] {
            if let Some(Element::Component(c)) = m.elements.get_mut(*id) {
                c.params.insert("Width".into(), json!(-1e300));
            }
        }
        let first = m.check().unwrap_err();
        assert!(first.starts_with(&format!("component {}:", ids[1])), "{first}");
        m.elements.remove(ids[1]);
        let second = m.check().unwrap_err();
        assert!(second.starts_with(&format!("component {}:", ids[2])), "{second}");
        assert_eq!(first.split_once(':').map(|p| p.1), second.split_once(':').map(|p| p.1));
    }

    #[test]
    fn rooms_are_bounded_by_the_walls_their_level_cuts() {
        let mut m = Model::new("t");
        boxed(&mut m);
        let room = Room {
            params: Default::default(),
            level: m.guid(100000),
            point: P2(3000.0, 2000.0),
            name: "Hall".into(),
            number: "1".into(),
            ..Room::new(m.guid(100000), P2(0.0, 0.0), "", "")
        };
        assert_eq!(m.room_region(&room).map(|r| r.area()), Some(24e6));
        let upstairs = Room { level: m.guid(100001), ..room };
        assert_eq!(m.room_region(&upstairs), None, "Level 2 has no walls");
    }

    #[test]
    fn check_names_unknown_types_and_lists_the_known_ones() {
        let mut m = Model::new("t");
        let id = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        if let Some(Element::Wall(w)) = m.elements.get_mut(id) {
            w.type_name = "Brick".into();
        }
        let e = m.check().unwrap_err();
        assert!(e.contains(&format!("wall {id}")) && e.contains("Brick") && e.contains("Generic - 200mm"), "{e}");
    }

    /// A cut plane shows an opening only between its sill and its head, and through the hole its own type cuts: the one
    /// question a plan's ink and a plan's snapping both ask.
    #[test]
    fn a_cut_plane_shows_an_opening_between_its_sill_and_its_head() {
        let mut m = Model::new("t");
        let host = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        let d = m.insert(door(m.guid(host), 2500.0));
        let e = m.elements.get(d).expect("the door");
        let h = m.opening_hole(e, 1000.0).expect("the cut plane passes through it");
        assert!((h.s0 - 2050.0).abs() < 1e-6 && (h.s1 - 2950.0).abs() < 1e-6, "the hole along the wall: {:?}", (h.s0, h.s1));
        assert_eq!((h.bottom, h.top), (0.0, 2100.0), "from the level's floor to its head");
        assert!(m.opening_hole(e, 2100.0).is_none(), "its head is under the plane");
        // One lifted over the plane, as a window is: nothing of it shows at 1200, all of it at its own height.
        let mut lifted = door(m.guid(host), 4000.0);
        if let Element::Door(o) = &mut lifted {
            o.sill = 2000.0;
        }
        let w = m.insert(lifted);
        let we = m.elements.get(w).expect("the lifted one");
        assert!(m.opening_hole(we, 1200.0).is_none(), "under its sill");
        assert_eq!(m.opening_hole(we, 2100.0).map(|h| (h.bottom, h.top)), Some((2000.0, 4100.0)));
        // Only a door or a window has one.
        assert!(m.opening_hole(&wall(m.guid(100000), P2(0.0, 0.0), P2(1000.0, 0.0)), 1000.0).is_none());
    }

    #[test]
    fn check_refuses_doors_that_do_not_fit_their_wall() {
        let mut m = Model::new("t");
        let host = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        m.insert(door(m.guid(host), 300.0));
        let e = m.check().unwrap_err();
        assert!(e.contains("fit"), "{e}");
    }

    #[test]
    fn check_refuses_overlapping_openings() {
        let mut m = Model::new("t");
        let host = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        m.insert(door(m.guid(host), 1000.0));
        m.insert(door(m.guid(host), 2000.0));
        assert_eq!(m.check(), Ok(()));
        m.insert(door(m.guid(host), 2600.0));
        let e = m.check().unwrap_err();
        assert!(e.contains("overlap"), "{e}");
    }

    #[test]
    fn check_allows_openings_stacked_in_one_wall_and_still_refuses_ones_side_by_side() {
        // A wall six metres tall with a door and, over it, another: the Snowdon sample's storefront walls hold a window per
        // storey at the same place along the wall.
        let mut m = Model::new("t");
        let host = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        if let Some(Element::Wall(w)) = m.elements.get_mut(host) {
            w.height = 6000.0;
        }
        m.insert(door(m.guid(host), 1000.0));
        let mut above = door(m.guid(host), 1000.0);
        if let Element::Door(o) = &mut above {
            o.sill = 2500.0;
        }
        m.insert(above);
        assert_eq!(m.check(), Ok(()), "openings that share their place but not their height do not overlap");
        m.insert(door(m.guid(host), 1000.0));
        let e = m.check().unwrap_err();
        assert!(e.contains("overlap"), "{e}");
    }

    #[test]
    fn check_refuses_dangling_references_and_bad_numbers() {
        let mut m = Model::new("t");
        m.insert(wall(Guid::of_id(99), P2(0.0, 0.0), P2(5000.0, 0.0)));
        assert!(m.check().unwrap_err().contains("level 99 doesn't exist"));
        let mut m = Model::new("t");
        let nowhere = Guid::new();
        m.insert(wall(nowhere, P2(0.0, 0.0), P2(5000.0, 0.0)));
        assert!(m.check().unwrap_err().contains(&format!("level {nowhere} doesn't exist")));
        // An element pointing at another by its id, not its GUID, is one a command forgot to resolve.
        let mut m = Model::new("t");
        m.insert(wall(Guid::of_id(100_000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        assert!(m.check().unwrap_err().contains("points at element 100000 by its id, not its GUID"));
        m.resolve();
        assert_eq!(m.check(), Ok(()));
        let mut m = Model::new("t");
        m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(f64::NAN, 0.0)));
        assert!(m.check().is_err());
        let mut m = Model::new("t");
        m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(0.5, 0.0)));
        assert!(m.check().unwrap_err().contains("short"));
    }

    #[test]
    fn element_json_rejects_unknown_fields() {
        let ok = r#"{"category":"level","name":"Roof","elevation":6000}"#;
        assert!(serde_json::from_str::<Element>(ok).is_ok());
        let typo = r#"{"category":"level","name":"Roof","elevaton":6000}"#;
        let e = serde_json::from_str::<Element>(typo).unwrap_err().to_string();
        assert!(e.contains("elevaton"), "{e}");
    }

    #[test]
    fn new_elements_default_to_the_types_a_new_model_starts_with() {
        let mut m = Model::new("t");
        let defaults = ["wall", "floor", "door", "window"].map(|c| m.default_type(c));
        assert_eq!(defaults, [Some("Generic - 200mm"), Some("Generic - 200mm"), Some("Single 900 x 2100"), Some("Fixed 1200 x 1500")]);
        assert_eq!(m.type_names("doors"), ["Single 800 x 2100", "Single 900 x 2100"], "any case, singular or plural");
        m.types.wall.remove("Generic - 200mm");
        assert_eq!(m.default_type("wall"), Some("Exterior - 300mm"), "else the first by name");
        assert_eq!(m.default_type("room"), Some("Standard"), "the one room type, with no floor or ceiling");
        assert_eq!(m.default_type("level"), Some(crate::elevation_types::DEFAULT_LEVEL), "a level starts in its default type");
        assert_eq!(m.default_type("spot"), Some(crate::elevation_types::DEFAULT_SPOT), "a spot elevation starts in its default type");
    }

    #[test]
    fn insert_never_reuses_an_id_from_a_stale_counter() {
        let mut m = Model::new("t");
        m.next_id = 1;
        let id = m.insert(wall(m.guid(100000), P2(0.0, 0.0), P2(5000.0, 0.0)));
        assert_eq!(id, 100_002, "past the levels, and never under six digits");
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread has worked out a roof's prisms ([`Model::roof_prisms`]) (tests only).
    static ROOF_PRISMS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many roofs' prisms this thread has worked out so far (tests only).
#[cfg(test)]
pub(crate) fn roof_prisms_made() -> usize {
    ROOF_PRISMS.with(|n| n.get())
}
