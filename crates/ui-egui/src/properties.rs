//! The Properties palette, laid out as Revit's: the Type Selector, the filter with Edit Type,
//! the parameters grouped under Constraints, Dimensions, Identity Data and Other, and Apply. It
//! shows the selected element, else what the tool places, else the view. Every edit is a
//! command (`modify`, or `type` from the Type Properties dialog), so it is checked, rolled back
//! when it breaks a rule, and undone like any other change.

use crate::popup::Modal;
use crate::schedfields;
use crate::schedgrid::Opens;

use bimcraft_i18n::msg;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Weak};

use bimcraft_core::curtain::MullionPosition;
use bimcraft_core::dims::{self, Signs};
use bimcraft_core::element_exact;
use bimcraft_core::family::profile::Choice;
use bimcraft_core::family::{Kind as Holds, Under, Val};
use bimcraft_core::flips::FlipWay;
use bimcraft_core::key_tables as core_key_tables;
use bimcraft_core::library::Kind as LibKind;
use bimcraft_core::model::{
    CeilingComposition, CeilingCompositionDraft, Element, Flips, FloorComposition, FloorCompositionDraft, Function, Guid, Id, Layer,
    Location, MemberSide, Model, ParameterKind, ProjectParameter, RoomArea, Scope, WallArea, WallComposition, WallCompositionDraft,
    WallFace,
};
use bimcraft_core::photos;
use bimcraft_core::ready_made;
use bimcraft_core::room_outline::{RegionCompositionDraft, RegionCompositionEdit, RegionKey, RoomSurface, RoomSurfaceKind};
use bimcraft_core::rooms::Rooms;
use bimcraft_core::schedule::matching::Match;
use bimcraft_core::schedule::{self, Field, Filter, Op, Sort};
use bimcraft_core::snap::Kind as Snap;
use bimcraft_core::units::{AreaUnit, Units, VolumeUnit};
use egui::{
    Align, Align2, Button, Checkbox, ComboBox, Context, FontId, Frame, Grid, Id as UiId, Key, Layout, Margin, Popup, Rect, RichText, Role,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

mod element_revisions;

/// Whether a composition dialog's action may run in this frame, recording that it
/// did. egui may discard a pass and run the dialog again in the same frame with the
/// same click — a grid whose rows just swapped is exactly what asks for that — and
/// an unguarded swap then runs twice and undoes itself, which is how a finish moved
/// above the structure stayed where it was. One click, one action.
fn composition_act_once(ctx: &Context, dialog: &'static str, id: Id) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let key = UiId::unique((dialog, id));
        if data.get_temp::<u64>(key) == Some(frame) {
            false
        } else {
            data.insert_temp(key, frame);
            true
        }
    })
}

pub(crate) struct RoofSlopeDialog {
    before: Arc<Model>,
    params: Value,
    all: bool,
}

/// Instance Ceiling Composition while it is open: the ceiling, the phase being shown
/// and its build-up as it stands there, and the draft of the phases edited in this
/// sitting. Kept in the app, not in egui's temp data: configuring the phases in any
/// order, from whichever view the ceiling stands in, is one sitting, and its state
/// must survive every frame and pass of the dialog's own window.
pub(crate) struct CeilingCompositionDialog {
    id: Id,
    phase: String,
    layers: Vec<Layer>,
    bottom: (bool, f64),
    grid: (bool, f64),
    draft: CeilingCompositionDraft,
    regions: RegionChoice,
}

/// Instance Floor Composition while it is open: the floor, the phase being shown and
/// its build-up as it stands there, and the draft of the phases edited in this
/// sitting. Kept in the app, not in egui's temp data: configuring the phases in any
/// order, from whichever view the floor stands in, is one sitting, and its state must
/// survive every frame and pass of the dialog's own window.
pub(crate) struct FloorCompositionDialog {
    id: Id,
    phase: String,
    layers: Vec<Layer>,
    top: (bool, f64),
    framing: Option<String>,
    draft: FloorCompositionDraft,
    regions: RegionChoice,
}

/// Instance Wall Composition while it is open: the wall, the phase being shown and
/// its build-up as it stands there, and the draft of the phases edited in this
/// sitting. Kept in the app, not in egui's temp data: configuring the phases in any
/// order, from whichever view the wall stands in, is one sitting, and its state
/// must survive every frame and pass of the dialog's own window.
pub(crate) struct WallCompositionDialog {
    id: Id,
    phase: String,
    layers: Vec<Layer>,
    draft: WallCompositionDraft,
    regions: RegionChoice,
}

/// Room Merge & Cut while it is open: the room and surface being shown, its
/// layers as they stand there, and the surfaces edited in this sitting. Kept
/// in the app, as the composition dialogs are, and Apply writes the edited
/// ones together through `room_finishes`; a surface merely looked at is never
/// written. The phase is the view's own: the floor plan represents a phase,
/// and the rooms and surfaces are that phase's. No room is created here and
/// no perimeter is drawn here — a room demolished in the demolition keeps
/// its original area, a new room is placed with the Room tool inside limits
/// the Room Separator tool drew, in the new construction, and only then does
/// this screen list the faces bounding it, to unify the new area's finishing
/// by the room's perimeter. Three columns — Rooms, Surface, Finishing — in
/// two steps: 1, in the Rooms column, the area is checked, boundary closed
/// or not, area and perimeter, demarcated in the view, with a word for the
/// tool that closes it where it does not; 2, only with a boundary closed in
/// the view's phase, the Surface and Finishing columns enable.
pub(crate) struct RoomMergeCutDialog {
    pub(crate) id: Option<Id>,
    pub(crate) phase: String,
    pub(crate) surface: Option<RoomSurfaceKey>,
    layers: Vec<Layer>,
    own: bool,
    held: bool,
    seed: Vec<Layer>,
    entered: (bool, Vec<Layer>),
    edits: Vec<RoomSurfaceEdit>,
}

/// One surface of a room, as the dialog holds it between phases.
#[derive(Clone, PartialEq)]
pub(crate) struct RoomSurfaceKey {
    pub(crate) element: Id,
    pub(crate) kind: RoomSurfaceKind,
    pub(crate) span: Option<[f64; 2]>,
}

impl RoomSurfaceKey {
    fn of(surface: &RoomSurface) -> RoomSurfaceKey {
        RoomSurfaceKey { element: surface.element, kind: surface.kind, span: surface.span }
    }
}

/// One surface edited in a Room Merge & Cut sitting: its layers of its own, or none to
/// use the element's composition again.
#[derive(Clone)]
struct RoomSurfaceEdit {
    room: Id,
    phase: String,
    key: RoomSurfaceKey,
    layers: Option<Vec<Layer>>,
}

/// Which region of the element a composition dialog is showing, beside the whole
/// element: none, the whole element as it always was; a region, its own build-up or
/// the element's where it has none of its own. `element_seed` is the whole element's
/// build-up in the phase being shown, pending edits included, which a region without
/// a composition of its own stands with and starts from when it is given one.
#[derive(Clone, Default)]
pub(crate) struct RegionChoice {
    draft: RegionCompositionDraft,
    key: Option<RegionKey>,
    own: bool,
    element_seed: Vec<Layer>,
}

/// What a room surface is called in the dialog: a floor or a ceiling by its type,
/// its level and the area its region covers in the room — an id alone left three
/// slabs overlapping a bathroom in plan indistinguishable, and which one to remodel
/// a guess — a wall stretch by where it runs, a member side by its side. The id
/// stays at the end, for telling two surfaces of one type and level apart.
fn room_surface_label(model: &Model, surface: &RoomSurface) -> String {
    let element = surface.element;
    match surface.kind {
        RoomSurfaceKind::Floor | RoomSurfaceKind::Ceiling => {
            let (type_name, level) = match model.elements.get(element) {
                Some(Element::Floor(f)) => (f.type_name.as_str(), f.level),
                Some(Element::Ceiling(c)) => (c.type_name.as_str(), c.level),
                _ => ("", model.guid(element)),
            };
            let level = model.level(level).map_or_else(|| level.to_string(), |level| level.name.clone());
            let (area, unit) = model.area(surface.area);
            let area = format!("{area:.2} {unit}");
            if matches!(surface.kind, RoomSurfaceKind::Floor) {
                tf("Floor — {} · {} · cell {} (#{})", &[type_name, &level, &area, &element.to_string()])
            } else {
                tf("Ceiling — {} · {} · cell {} (#{})", &[type_name, &level, &area, &element.to_string()])
            }
        }
        RoomSurfaceKind::Wall(face) => {
            let face = t(if face == WallFace::Exterior { "exterior" } else { "interior" });
            match surface.span {
                Some([from, to]) => {
                    tf("Wall {} — {} face ({}–{} mm)", &[&element.to_string(), face, &format!("{from:.0}"), &format!("{to:.0}")])
                }
                None => tf("Wall {} — {} face", &[&element.to_string(), face]),
            }
        }
        RoomSurfaceKind::Member(side) => {
            let category = model.elements.get(element).map_or("member", |e| e.category());
            tf("{} {} — {} side", &[t(category), &element.to_string(), t(side.word())])
        }
    }
}

/// Enter a surface of the room in a phase: its layers as they stand there, or as
/// edited earlier in this sitting, and the element's composition it starts from.
fn room_surface_enter(model: &Model, room: Id, phase: &str, key: &RoomSurfaceKey, dialog: &mut RoomMergeCutDialog) {
    let surfaces = bimcraft_core::room_outline::room_surfaces(model, room, phase);
    let Some(surface) = surfaces.iter().find(|surface| RoomSurfaceKey::of(surface) == *key) else { return };
    dialog.surface = Some(key.clone());
    dialog.held = surface.held;
    dialog.seed = match (key.kind, model.elements.get(key.element)) {
        (RoomSurfaceKind::Wall(face), Some(element)) => {
            bimcraft_core::room_outline::wall_face_seed(&bimcraft_core::room_outline::element_layers(model, element, Some(phase)), face)
        }
        (RoomSurfaceKind::Member(side), Some(element)) => model.member_layers_at(element, Some(phase), side).into_owned(),
        // A slab surface inherits the element's build-up as its own editor seeds
        // it, implicit structure and all: a generic type's raw layers are empty,
        // and seeding from them opened the surface with no layers to edit from.
        (_, Some(element)) => bimcraft_core::room_outline::element_seed(model, element, Some(phase)),
        _ => surface.layers.clone(),
    };
    match dialog.edits.iter().find(|edit| edit.room == room && edit.phase == phase && edit.key == *key) {
        Some(edit) => {
            dialog.own = edit.layers.is_some();
            dialog.layers = edit.layers.clone().unwrap_or_else(|| dialog.seed.clone());
        }
        None => {
            dialog.own = surface.own;
            dialog.layers = surface.layers.clone();
        }
    }
    dialog.entered = (dialog.own, dialog.layers.clone());
}

/// Leave the surface being shown: held in the sitting only where the designer
/// changed it, so visiting surfaces and rooms in any order writes nothing until
/// Apply.
fn room_surface_leave(dialog: &mut RoomMergeCutDialog) {
    let (Some(room), Some(key)) = (dialog.id, dialog.surface.clone()) else { return };
    // No New or Demolish mark is set here: in a room the whole stretch has
    // the phase — the virtual floor is born in the room's phase and goes
    // when the room is demolished — and a layer's status derives from that
    // and from the element's build-up. Marks an older sitting left on the
    // layers are let go, so none contradicts the derivation.
    for layer in &mut dialog.layers {
        layer.new = false;
        layer.demolished = false;
    }
    for layer in &mut dialog.entered.1 {
        layer.new = false;
        layer.demolished = false;
    }
    dialog.edits.retain(|edit| !(edit.room == room && edit.phase == dialog.phase && edit.key == key));
    if (dialog.own, &dialog.layers) != (dialog.entered.0, &dialog.entered.1) {
        dialog.edits.push(RoomSurfaceEdit { room, phase: dialog.phase.clone(), key, layers: dialog.own.then(|| dialog.layers.clone()) });
    }
}

/// One room of the view on screen, as Room Merge & Cut lists it in a phase: its
/// name, what it is in that phase, and its boundary there at the finished faces
/// where a boundary closes it; none, where none does yet.
#[derive(Clone)]
struct RoomInView {
    id: Id,
    label: String,
    status: bimcraft_core::phasing::Status,
    boundary: Option<bimcraft_core::geom::Region>,
    /// Its boundary as the project measures room areas (Room Area Computation):
    /// the area its tag and properties show, so the dialog and the tag are one
    /// number, named as the room's. The boundary above is at the finished
    /// faces, where the floor is cut — the cell's measure, named as such.
    measured: Option<bimcraft_core::geom::Region>,
}

/// Whether plan point `p` lies in crop `crop`, its edges counting.
fn in_crop(crop: [bimcraft_core::geom::P2; 2], p: bimcraft_core::geom::P2) -> bool {
    let (lo, hi) = (crop[0].0.min(crop[1].0), crop[0].0.max(crop[1].0));
    let (bottom, top) = (crop[0].1.min(crop[1].1), crop[0].1.max(crop[1].1));
    lo <= p.0 && p.0 <= hi && bottom <= p.1 && p.1 <= top
}

/// Whether segments `a`-`b` and `c`-`d` meet, ends and lying along each other
/// counting: the crop test of a room boundary edge crossing the crop.
fn segments_meet(a: bimcraft_core::geom::P2, b: bimcraft_core::geom::P2, c: bimcraft_core::geom::P2, d: bimcraft_core::geom::P2) -> bool {
    let side = |p: bimcraft_core::geom::P2, q: bimcraft_core::geom::P2, r: bimcraft_core::geom::P2| (q - p).cross(r - p);
    let (s1, s2, s3, s4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    let between = |p: bimcraft_core::geom::P2, q: bimcraft_core::geom::P2, r: bimcraft_core::geom::P2| {
        p.0.min(q.0) - 1.0 <= r.0 && r.0 <= p.0.max(q.0) + 1.0 && p.1.min(q.1) - 1.0 <= r.1 && r.1 <= p.1.max(q.1) + 1.0
    };
    ((s1 > 0.0) != (s2 > 0.0) && (s3 > 0.0) != (s4 > 0.0))
        || (s1.abs() <= 1.0 && between(a, b, c))
        || (s2.abs() <= 1.0 && between(a, b, d))
        || (s3.abs() <= 1.0 && between(c, d, a))
        || (s4.abs() <= 1.0 && between(c, d, b))
}

/// Whether a room is in the plan on screen: on the plan's level, and — where the
/// plan is cropped — its point or some of its boundary inside the crop, so a room
/// the crop cuts through is listed and one wholly outside it is not. The boundary
/// is read in `phase`, as the list shows it; a room no boundary closes there is
/// in the view by its point.
fn room_in_plan(
    model: &Model,
    level: Id,
    crop: Option<[bimcraft_core::geom::P2; 2]>,
    id: Id,
    room: &bimcraft_core::model::Room,
    phase: &str,
) -> Option<Option<bimcraft_core::geom::Region>> {
    if !model.same(room.level, level) {
        return None;
    }
    let boundary = bimcraft_core::room_outline::room_boundary(model, id, phase);
    if let Some(crop) = crop {
        let shown = in_crop(crop, room.point)
            || boundary.as_ref().is_some_and(|region| {
                region.outer.iter().any(|p| in_crop(crop, *p))
                    || crop.iter().any(|corner| bimcraft_core::model::region_holds(region, *corner))
                    || region.outer.iter().zip(region.outer.iter().cycle().skip(1)).take(region.outer.len()).any(|(a, b)| {
                        // An edge crossing the crop with both ends outside it.
                        let (lo, hi) = (crop[0].0.min(crop[1].0), crop[0].0.max(crop[1].0));
                        let (bottom, top) = (crop[0].1.min(crop[1].1), crop[0].1.max(crop[1].1));
                        let corners = [
                            bimcraft_core::geom::P2(lo, bottom),
                            bimcraft_core::geom::P2(hi, bottom),
                            bimcraft_core::geom::P2(hi, top),
                            bimcraft_core::geom::P2(lo, top),
                        ];
                        corners.iter().zip(corners.iter().cycle().skip(1)).take(4).any(|(c, d)| segments_meet(*a, *b, *c, *d))
                    })
            });
        if !shown {
            return None;
        }
    }
    Some(boundary)
}

/// Why a region edit cannot be written, where it cannot: a room region is addressed
/// by its room, and a room that is no longer there cannot be addressed. Checked
/// before anything is written, so a sitting never lands half applied.
fn region_edit_refusal(model: &Model, edits: &[RegionCompositionEdit]) -> Option<String> {
    edits.iter().find_map(|edit| {
        let room_gone = edit.key.name.is_none() && edit.key.room.is_some_and(|guid| model.elements.id(guid).is_none());
        room_gone.then(|| t("A region's room is no longer in the project, so its composition cannot be written.").to_string())
    })
}

/// One sitting of configuring a member's finishes: the phase and side being shown,
/// their layers as they stand in the editor, whether they go to every side, and the
/// draft holding the phases edited so far. Kept in the app, as the wall's and the
/// ceiling's are.
pub(crate) struct MemberCompositionDialog {
    id: Id,
    phase: String,
    side: MemberSide,
    layers: Vec<Layer>,
    all: bool,
    draft: bimcraft_core::member_finish::MemberCompositionDraft,
}

use crate::framing_diagram::On;
use crate::framing_system_type::{Ask, SystemRows};
use crate::icons::{self, Icon};
use crate::key_tables;
use crate::lang::{self, t, tf};
use crate::style::{GuideStyle, pal};
use crate::typeprops::{self, Head, Naming};
use crate::{BimApp, Sheet, Status, Tool};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    /// A number with no unit: an angle, a scale, a size on paper.
    Number,
    /// Degrees, or positive rise:run / rise/run, stored as degrees.
    RoofPitch,
    /// A length or an elevation, in the project's units.
    Length,
    /// `[x, y]`, lengths in the project's units, typed as `x, y`.
    Point,
    /// `[x, y]` on paper, in mm.
    PaperPoint,
    /// A length on paper, held in mm: in inches in a project of feet and inches.
    Paper,
    /// The same, or nothing, which its hint names when blank: typed, or cleared.
    PaperOr(&'static str),
    /// A mass's top outline: corners as `x, y`, parted by `;`, or blank for none.
    Outline,
    Flag,
    /// A flag its type sets, unless it says yes or no itself: a drop-down, By Type first; a flag alone where it has no type.
    TypedFlag,
    Level,
    /// A level, shown by name; read only.
    LevelName,
    /// A view, shown by name; read only.
    ViewName,
    /// A level, or none for a wall of unconnected height.
    TopLevel,
    /// A room's Upper Limit: a level, or Not Bounded (none), its Limit Offset then its height over its own level.
    UpperLimit,
    /// A wall's height: typed when its top is unconnected, else what its levels make it.
    Height,
    /// A length, or nothing, which its hint names when blank (a plan's top at the level above, a
    /// view with no far clip): typed, or cleared.
    Limit(&'static str),
    /// A revision cloud's arcs: a length, or blank for the project's length on paper.
    CloudArc,
    /// The revision a cloud is of, one of the project's list.
    OfRevision,
    /// A sheet's revisions: Edit… opens Revisions on Sheet.
    SheetRevisions,
    /// Whether a view is cropped: on crops it to what it shows (`crop`), off uncrops it.
    Crop,
    /// A plan's view range: Edit… opens the View Range dialog.
    Range,
    /// Derived from the rest; read only.
    Shown,
    /// The same, and no row without a value.
    ShownIf,
    /// A length (or several), read only.
    LengthShown,
    /// A length some elements have and others don't (an extrusion roof's start and end): typed, and
    /// no row without one.
    LengthIf,
    /// An area in m², read only: shown in m² or ft².
    AreaShown,
    /// A family's area in mm², read only: shown in m² or ft².
    Mm2Shown,
    /// A volume in m³, read only: shown in m³ or ft³.
    VolumeShown,
    /// A family's volume in mm³: shown in m³ or ft³.
    Mm3Shown,
    /// A family's power in watts: shown in kW or Btu/h.
    PowerShown,
    /// A family's airflow in m³/h: shown in m³/h or cfm.
    AirflowShown,
    /// A mass in kg, read only: shown in kg or lb.
    Weight,
    /// A density in kg/m³, read only: shown in kg/m³ or lb/ft³.
    Ratio,
    /// An angle in degrees, typed as a number, shown with °.
    Angle,
    /// A slope, in degrees or percent as the project shows slopes.
    Slope,
    /// A length in m, read only.
    MetresShown,
    /// A dimension's values: lengths, or an angle's degrees.
    Values,
    /// A wall's location line: a drop-down.
    LocationLine,
    /// A wall's room measurement: a drop-down, grey and fixed while the project measures every wall one way.
    WallAreaChoice,
    /// A detail line's line style: a drop-down of the project's.
    LineStyle,
    /// A filled region's boundary: a line style, or invisible lines (none).
    RegionLines,
    /// Which line of a run's section its heights are: a drop-down.
    Justification,
    /// Whether a roof or a floor is there (a wall's attachment), and a link that selects it; read only.
    Attached,
    /// An element it points at (a door's host wall): a link that selects it; read only.
    Link,
    /// One of these values (as the command names it, and its label): a drop-down, the first when it has none; one named nothing is null.
    Choice(&'static [(&'static str, &'static str)]),
    /// A font a title is lettered in: one of `text::families()`, a drop-down.
    Font,
    /// A wall's, a floor's or a roof's framing type: None or one of the project's, a drop-down, and beside it its Type Properties.
    Framing,
    /// A planting family and the type of it a hedge is planted with (its `family` goes with the `type`): a drop-down of the
    /// project's plant types.
    PlantType,
    /// A hedge's rows: a drop-down of 1 to 3.
    HedgeRows,
    /// A number, or nothing, which its hint names when blank (a floor's joists' direction, automatic): typed, or cleared.
    NumberOr(&'static str),
    /// The scope box a grid, a level or a view follows: None or one of the project's, a drop-down.
    ScopeBox,
    /// A percent, 0 to 100, on a slider: set once it is let go, one undo step.
    Percent,
    /// The beam type a framing system lays: its type's (By Type), or one of the project's, a drop-down.
    BeamType,
    /// The way a framing system's beams run, `x`, `y` or degrees in the model: shown and typed in degrees, or blank as its
    /// type says.
    Bearing,
}

use Kind::*;

/// A parameter: its group, its field as `elements` names it (a field of a field after a dot, as
/// `view_range.cut`), its label, its editor.
type Row = (&'static str, &'static str, &'static str, Kind);

/// Field `key` of element `e`'s JSON, through the dots, shown as `kind`. The JSON leaves a number
/// out at 0 (a floor's offset), so a length or a number it hasn't got is 0; a `null` it has is
/// none (a section's far clip, which sees all there is).
fn field_of(e: &Value, key: &str, kind: Kind) -> Value {
    match key.split('.').try_fold(e, |v, k| v.get(k)) {
        Some(v) => v.clone(),
        None if matches!(kind, Length | Number | Angle | RoofPitch | Slope) => match key {
            "oblique_angle" => json!(bimcraft_core::view3d::OBLIQUE_ANGLE),
            "oblique_scale" => json!(bimcraft_core::view3d::OBLIQUE_SCALE),
            _ => json!(0.0),
        },
        None => Value::Null,
    }
}

/// Whether parameter `key` means anything for the one element `e` (as its JSON has it): a detail line's Center Mark Visible is
/// for an arc or a circle, its Revision for a cloud; on any other line they would only be switches that do nothing.
fn relevant(e: &Value, key: &str) -> bool {
    match (e["shape"].as_str(), key) {
        (Some(shape), "centre_mark") => matches!(shape, "arc" | "circle"),
        (Some(_), "revision") => !e["cloud"].is_null(),
        // A truss's height is its roof's while it is under one, and typed while it isn't.
        (_, "overall_height") if e["category"] == "truss" => !e["attach_top"].is_null(),
        (_, "height") if e["category"] == "truss" => e["attach_top"].is_null(),
        // How many, how far apart and how far: of a run of them alone.
        (_, "trusses" | "spacing" | "run") if e["category"] == "truss" => !e["run"].is_null(),
        // A wall's Top Offset is from its top constraint: an unconnected wall stands `height` tall and has none.
        (_, "top_offset") => !e["top_level"].is_null(),
        // Opening Area is for a family that cuts its host, or a door's or a window's rectangle.
        (_, "values.Opening Area") => !e["values"]["Opening Area"].is_null(),
        // Where a ceiling's slopes stop, how high they get and what they cover in plan: only where it slopes.
        (_, "flat_at" | "peak") => !e["slopes"].is_null(),
        // Only a sloped ceiling of a tiled type says that its tiles aren't drawn.
        (_, "grid_drawn") => !e["grid_drawn"].is_null(),
        (_, "plan_area_m2") if e["category"] == "ceiling" => !e["slopes"].is_null(),
        // A picture has no paper to be a scale of, as a PDF's page has.
        (_, "scale") if e["category"] == "image" => !e["paper"].is_null(),
        // An extrusion roof takes its pitch from its profile, not the footprint's slope.
        (_, "slope" | "rafter_cut" | "fascia_depth") => e["extrusion"].is_null(),
        // A floor's joists run some way only once it's framed.
        (_, "framing_angle") => !e["framing"].is_null(),
        // What a framing system lays, of one that lays beams; and the system of a beam that one laid.
        (_, "beams.layout") => !e["beams"].is_null() && e["beams"]["spacing_rule"] != "maximum",
        (_, k) if k.starts_with("beams.") => !e["beams"].is_null(),
        (_, "framing_system") => !e["framing_system"].is_null(),
        (_, "level" | "host") if e["category"] == "framingsystem" => !e[key].is_null(),
        // A toposolid's Cut, Fill and Net Cut/Fill are a graded region's, against the ground it was graded from.
        // Its Excavation is what its floors, walls and foundations dig out of it: a row once something does.
        (_, "cut_m3" | "fill_m3" | "net_cut_fill_m3" | "excavation_m3") => !e[key].is_null(),
        // A datum's offsets are from its scope box's boundary: none without one.
        // (A beam's and a run's offsets of the same names are from their levels.)
        (_, "start_offset" | "end_offset") if matches!(e["category"].as_str(), Some("grid" | "level")) => !e["scope_box"].is_null(),
        // A railing's newel at the foot, its drop below landings and what it closes at the top are of one along a stair.
        (_, "newel_seat" | "landing_drop") => !e["landing_drop"].is_null(),
        (_, "close_top") => !e["close_top"].is_null(),
        // A note's columns have a gap and a height once there are two.
        (_, "column_gap") if e["category"] == "text" => e["columns"].as_f64().is_some_and(|n| n > 1.0),
        // Nor has one that doesn't carry on in another a height.
        (_, "column_height") if e["category"] == "text" => e["columns"].as_f64().is_some_and(|n| n > 1.0) || e["shows"].is_string(),
        // One that carries another's text on has none of its own to type.
        (_, "text") if e["category"] == "text" => e["continues"].is_null(),
        // An annotation crop is of a cropped view.
        (_, k) if k.starts_with("annotation_crop.") => crops(e),
        // An oblique parallel view is not turned by azimuth/elevation: it has its own oblique angle and scale instead.
        (_, "azimuth" | "elevation") => e["oblique"].is_null(),
        (_, "oblique_angle" | "oblique_scale") => !e["oblique"].is_null(),
        _ => true,
    }
}

/// Whether view `e` (as its JSON has it) is cropped: by a crop region of its own, by the section box, or as a callout always is.
fn crops(e: &Value) -> bool {
    e["category"] == "detail" || !e["crop"].is_null() || e["section_box"] == true
}

/// `{key: val}` for `modify`, nested through the dots: modify merges into fields that are objects.
fn nested(key: &str, val: Value) -> Value {
    key.rsplit('.').fold(val, |v, k| json!({ k: v }))
}

/// The rows only a work plane-based family's components show, and the one only the others' do: as Revit's, both show their
/// height over their level as Elevation from Level.
const WORK_PLANE_ROWS: [&str; 3] = ["Schedule Level", "Work Plane", "Offset from Host"];
const LEVEL_ROWS: [&str; 1] = ["Level"];

/// Whether row `label` shows for components that are (`based`) or aren't of work plane-based families.
fn work_plane_row(label: &str, based: bool) -> bool {
    if based { !LEVEL_ROWS.contains(&label) } else { !WORK_PLANE_ROWS.contains(&label) }
}

/// A toposolid's sub-division: its top is its toposolid's raised by its offset (Revit's Sub-Divide Offset).
const SUBDIVISION: &[Row] = &[
    ("Constraints", "offset", msg!("Sub-Divide Offset"), Length),
    ("Dimensions", "thickness", "Thickness", LengthShown),
    ("Dimensions", "area_m2", "Area", AreaShown),
    ("Dimensions", "volume_m3", "Volume", VolumeShown),
    ("Dimensions", "excavation_m3", msg!("Excavation"), VolumeShown),
    ("Graphics", "smooth", msg!("Smooth Shading"), Flag),
    ("Identity Data", "name", "Name", Text),
    ("Other", "host", msg!("Toposolid"), Link),
];

/// What a room not placed yet has: no level, no size and no place.
const UNPLACED_ROOM: &[Row] = &[("Identity Data", "number", "Number", Text), ("Identity Data", "name", "Name", Text)];

/// A creeper: its plant and its leaves are its type's, in Type Properties.
const CREEPER: &[Row] = &[
    ("Constraints", "level", "Level", Level),
    ("Identity Data", "name", "Name", Text),
    ("Planting", "count", msg!("Leaves"), Shown),
    ("Dimensions", "area_m2", "Area", AreaShown),
    ("Dimensions", "slope", msg!("Slope"), Shown),
];

/// A hedge: its plants are worked out from these and its line, never kept.
const HEDGE: &[Row] = &[
    ("Constraints", "level", "Level", Level),
    ("Constraints", "host", msg!("Toposolid"), Link),
    ("Constraints", "offset", msg!("Offset"), Length),
    (msg!("Planting"), "type", msg!("Plant"), PlantType),
    ("Planting", "spacing", msg!("Spacing"), Length),
    ("Planting", "rows", msg!("Rows"), HedgeRows),
    ("Planting", "stagger", msg!("Stagger"), Flag),
    (
        "Planting",
        "rotate",
        msg!("Rotation"),
        Choice(&[("none", msg!("None")), ("random", msg!("Random")), ("along", msg!("Along the Line"))]),
    ),
    ("Planting", "age", msg!("Age (years)"), NumberOr(msg!("grown"))),
    ("Planting", "planted_height", msg!("Planted Height"), Limit(msg!("by age"))),
    ("Dimensions", "length", "Length", LengthShown),
    ("Dimensions", "count", msg!("Count"), Shown),
    ("Identity Data", "name", "Name", Text),
];

/// What [`rows`] knows the columns of a column family by, which are filed with the columns.
const COLUMN_OF_FAMILY: &str = "column of a family";

/// The rows of elements `ids`, all filed under `category`.
fn filed_rows(m: &Model, ids: &[Id], category: &str) -> &'static [Row] {
    let of_family = category == "column" && ids.iter().any(|id| matches!(m.elements.get(*id), Some(Element::Component(_))));
    rows(if of_family { COLUMN_OF_FAMILY } else { category })
}

fn rows(category: &str) -> &'static [Row] {
    match category {
        "wall" => &[
            (msg!("Constraints"), "location", msg!("Location Line"), LocationLine),
            ("Constraints", "level", msg!("Base Constraint"), Level),
            ("Constraints", "base_offset", msg!("Base Offset"), Length),
            ("Constraints", "attach_base", msg!("Base is Attached"), Attached),
            ("Constraints", "top_level", msg!("Top Constraint"), TopLevel),
            ("Constraints", "top_offset", msg!("Top Offset"), Length),
            ("Constraints", "height", msg!("Unconnected Height"), Height),
            ("Constraints", "attach_top", msg!("Top is Attached"), Attached),
            ("Constraints", "room_bounding", msg!("Room Bounding"), Flag),
            ("Constraints", "room_area", msg!("Area Measured At"), WallAreaChoice),
            ("Constraints", "join", "Allow Join", Flag),
            ("Constraints", "slant", msg!("Angle From Vertical"), Number),
            ("Dimensions", "length", "Length", LengthShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "openings_area_m2", msg!("Openings Area"), AreaShown),
            ("Dimensions", "radius", "Radius", LengthShown),
            (msg!("Other"), "start", msg!("Start"), Point),
            ("Other", "end", msg!("End"), Point),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
        ],
        "door" => &[
            ("Constraints", "level", "Level", LevelName),
            ("Constraints", "sill", "Sill Height", Length),
            ("Constraints", "head_height", msg!("Head Height"), Length),
            ("Dimensions", "width", "Width", LengthShown),
            ("Dimensions", "height", "Height", LengthShown),
            ("Dimensions", "values.Opening Area", msg!("Opening Area"), Mm2Shown),
            (msg!("Identity Data"), "mark", "Mark", Text),
            ("Other", "host", msg!("Host Wall"), Link),
            ("Other", "offset", "Offset", Length),
            ("Other", "flip_facing", msg!("Flip Facing"), Flag),
            ("Other", "flip_hand", msg!("Flip Hand"), Flag),
            ("Other", "slanted", msg!("Slanted with Wall"), Flag),
            ("Other", "swap_rooms", msg!("Swap From and To Room"), Flag),
            ("Other", "no_leaf", msg!("Aperture (Opening)"), Flag),
            ("Other", "code_check", msg!("Building Code"), Shown),
        ],
        "window" => &[
            ("Constraints", "level", "Level", LevelName),
            ("Constraints", "sill", "Sill Height", Length),
            ("Constraints", "head_height", msg!("Head Height"), Length),
            ("Dimensions", "width", "Width", LengthShown),
            ("Dimensions", "height", "Height", LengthShown),
            ("Dimensions", "values.Opening Area", msg!("Opening Area"), Mm2Shown),
            ("Identity Data", "mark", "Mark", Text),
            ("Other", "host", "Host Wall", Link),
            ("Other", "offset", "Offset", Length),
            ("Other", "flip_facing", "Flip Facing", Flag),
            ("Other", "flip_hand", "Flip Hand", Flag),
            ("Other", "slanted", "Slanted with Wall", Flag),
            ("Other", "swap_rooms", "Swap From and To Room", Flag),
        ],
        "room" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "top_level", msg!("Upper Limit"), UpperLimit),
            ("Constraints", "limit_offset", msg!("Limit Offset"), Length),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "perimeter_m", "Perimeter", MetresShown),
            ("Dimensions", "unbounded_height", msg!("Unbounded Height"), LengthShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Identity Data", "number", "Number", Text),
            ("Identity Data", "name", "Name", Text),
            ("Other", "point", msg!("Location"), Point),
            ("Other", "frozen", msg!("Frozen"), Flag),
            ("Other", "code_check", msg!("Building Code"), Shown),
        ],
        "area" => &[
            ("Constraints", "level", "Level", LevelName),
            ("Constraints", "set", msg!("Area Set"), Shown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "perimeter_m", "Perimeter", MetresShown),
            ("Identity Data", "name", "Name", Text),
            ("Identity Data", "group", msg!("Total Group"), Shown),
        ],
        "arealine" => &[
            ("Constraints", "level", "Level", LevelName),
            ("Constraints", "set", "Area Set", Shown),
            ("Constraints", "picked.wall", msg!("Taken From Wall"), Link),
            ("Constraints", "picked.offset", "Offset", LengthShown),
            ("Dimensions", "length", "Length", LengthShown),
        ],
        "floor" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", msg!("Height Offset From Level"), Length),
            ("Dimensions", "slope", "Slope", Slope),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "plan_area_m2", msg!("Plan Area"), AreaShown),
            ("Dimensions", "openings_area_m2", msg!("Openings Area"), AreaShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Structural", "structural", "Structural", Flag),
            ("Other", "exterior", msg!("Exterior"), Flag),
            ("Structural", "framing", "Framing", Framing),
            ("Structural", "framing_angle", msg!("Joist Direction"), NumberOr(msg!("Automatic"))),
            ("Graphics", "pattern_angle", "Pattern Angle", Angle),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "formwork_m2", msg!("Formwork Area"), AreaShown),
            ("Quantities", "rebar_kg", msg!("Rebar Weight"), Weight),
            ("Quantities", "rebar_ratio", msg!("Rebar Ratio"), Ratio),
        ],
        "soffit" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", msg!("Height Offset From Level"), Length),
            ("Dimensions", "slope", "Slope", Slope),
            ("Dimensions", "perimeter_m", "Perimeter", MetresShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
        ],
        "downspout" => &[
            ("Constraints", "level", "Base Level", Level),
            ("Constraints", "offset", "Base Offset", Length),
            ("Constraints", "wall", "Host Wall", Link),
            ("Constraints", "back", msg!("Distance Back from Gutter"), Limit(msg!("Automatic"))),
            ("Dimensions", "length", "Length", LengthShown),
            ("Identity Data", "mark", "Mark", Text),
        ],
        "truss" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", "Height Offset From Level", Length),
            ("Constraints", "attach_top", "Top is Attached", Attached),
            ("Constraints", "note", msg!("Truss Notes"), ShownIf),
            ("Structural", "trusses", msg!("Number of Trusses"), Shown),
            ("Structural", "plies", msg!("Plies"), Number),
            ("Structural", "spacing", msg!("Spacing"), Length),
            ("Structural", "run", msg!("Run Length"), Length),
            ("Dimensions", "length", msg!("Span"), LengthShown),
            ("Dimensions", "overall_height", msg!("Truss Height"), LengthShown),
            ("Dimensions", "height", msg!("Truss Height"), Length),
            ("Dimensions", "heel_start", msg!("Heel at Start"), LengthShown),
            ("Dimensions", "heel_end", msg!("Heel at End"), LengthShown),
            ("Dimensions", "overhang_start", msg!("Overhang at Start"), Limit(msg!("To the roof's edge"))),
            ("Dimensions", "overhang_end", msg!("Overhang at End"), Limit(msg!("To the roof's edge"))),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Identity Data", "mark", "Mark", Text),
        ],
        "hardscape" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "host", msg!("Toposolid"), Shown),
            ("Constraints", "offset_from_ground", msg!("Offset from Ground"), LengthShown),
            ("Constraints", "offset", msg!("Height Offset From Level"), Length),
            ("Dimensions", "width", "Width", LengthShown),
            ("Dimensions", "length", "Length", LengthShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "plan_area_m2", msg!("Plan Area"), AreaShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Graphics", "pattern_angle", "Pattern Angle", Angle),
        ],
        "ceiling" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", "Height Offset From Level", Length),
            ("Constraints", "flat_at", msg!("Flat Top At"), Limit(msg!("No flat top"))),
            ("Graphics", "grid_drawn", msg!("Tile Grid Drawn"), Shown),
            ("Dimensions", "peak", msg!("Peak Height"), LengthShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "plan_area_m2", msg!("Plan Area"), AreaShown),
            ("Dimensions", "openings_area_m2", msg!("Openings Area"), AreaShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
        ],
        "shaft" => &[
            ("Constraints", "level", "Base Constraint", Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "top_level", "Top Constraint", TopLevel),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Dimensions", "area_m2", "Area", AreaShown),
        ],
        "mass" => &[
            ("Constraints", "level", "Base Constraint", Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "top_level", "Top Constraint", TopLevel),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Dimensions", "top", msg!("Top Outline"), Outline),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "gross_floor_area_m2", "Gross Floor Area", AreaShown),
            ("Identity Data", "name", "Name", Text),
        ],
        "level" => &[
            ("Constraints", "elevation", "Elevation", Length),
            ("Constraints", "building_story", msg!("Building Story"), Flag),
            ("Dimensions", "computation_height", msg!("Computation Height"), Length),
            ("Identity Data", "name", "Name", Text),
            ("Extents", "scope_box", "Scope Box", ScopeBox),
            ("Extents", "start_offset", "Start Offset", Length),
            ("Extents", "end_offset", "End Offset", Length),
        ],
        // A sub-division's level and top are its toposolid's: `SUBDIVISION` is its own.
        "toposolid" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", "Height Offset From Level", Length),
            ("Constraints", "flat", msg!("Flat Bottom"), Flag),
            ("Constraints", "flat_bottom", msg!("Bottom Elevation"), LengthIf),
            ("Constraints", "flat_top", msg!("Level Top"), LengthIf),
            ("Dimensions", "path_m", msg!("Path Length"), MetresShown),
            ("Dimensions", "curb_m", msg!("Curb Length"), MetresShown),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "excavation_m3", msg!("Excavation"), VolumeShown),
            ("Dimensions", "cut_m3", msg!("Cut"), VolumeShown),
            ("Dimensions", "fill_m3", msg!("Fill"), VolumeShown),
            ("Dimensions", "net_cut_fill_m3", msg!("Net Cut/Fill"), VolumeShown),
            ("Graphics", "interval", msg!("Contour Interval"), Length),
            ("Graphics", "pattern_angle", "Pattern Angle", Angle),
            ("Graphics", "smooth", msg!("Smooth Shading"), Flag),
            ("Identity Data", "name", "Name", Text),
        ],
        // Terrain kept as it came: what shows it is its own, its points never.
        "toposurface" => &[
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "points", msg!("Points"), Shown),
            ("Dimensions", "triangles", msg!("Triangles"), Shown),
            ("Graphics", "interval", msg!("Contour Interval"), Length),
            ("Graphics", "smooth", msg!("Smooth Shading"), Flag),
            ("Materials and Finishes", "material", msg!("Material"), Text),
            ("Identity Data", "name", "Name", Text),
            ("Identity Data", "source", msg!("Source"), Shown),
        ],
        // A planting area: its plants are worked out from these, never kept.
        "planting" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", msg!("Offset"), Length),
            ("Identity Data", "name", "Name", Text),
            ("Dimensions", "boundary", msg!("Boundary"), Outline),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "density", msg!("Density"), Number),
            ("Dimensions", "count", msg!("Count"), Shown),
            ("Dimensions", "seed", msg!("Seed"), Number),
        ],
        "creeper" => CREEPER,
        "propertyline" => &[
            ("Constraints", "level", "Level", Level),
            ("Identity Data", "name", "Name", Text),
            ("Dimensions", "points", msg!("Boundary"), Outline),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Graphics", "label", msg!("Show Name and Area"), Flag),
        ],
        "grid" => &[
            ("Identity Data", "name", "Name", Text),
            ("Extents", "scope_box", msg!("Scope Box"), ScopeBox),
            ("Extents", "start_offset", msg!("Start Offset"), Length),
            ("Extents", "end_offset", msg!("End Offset"), Length),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        "scopebox" => &[
            ("Identity Data", "name", "Name", Text),
            ("Constraints", "bottom", msg!("Bottom"), Length),
            ("Constraints", "top", msg!("Top"), Length),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "turn", msg!("Rotation"), Shown),
            ("Other", "followed_by", msg!("Followed By"), Shown),
        ],
        "dimension" => &[
            ("Dimensions", "values", "Value", Values),
            ("Text", "prefix", msg!("Prefix"), Text),
            ("Text", "suffix", msg!("Suffix"), Text),
            ("Text", "above", msg!("Above"), Text),
            ("Text", "below", msg!("Below"), Text),
            ("Text", "replace", msg!("Replace With Text"), Text),
            ("Other", "equality", msg!("Equality Display"), Flag),
            ("Other", "auto_text_outside", msg!("Move Narrow Text Outside"), Flag),
            ("Other", "steps", msg!("Show Steps"), Flag),
            ("Other", "kind", "Kind", Shown),
            ("Other", "orient", msg!("Orientation"), Shown),
            ("Other", "at", msg!("Line Through"), Point),
        ],
        "text" => &[
            ("Text", "text", "Text", Text),
            ("Text", "override_format", msg!("Override Formatting"), Flag),
            ("Text", "line_spacing", msg!("Line Spacing"), NumberOr(msg!("By Type"))),
            ("Text", "paragraph_spacing", msg!("Paragraph Spacing"), PaperOr(msg!("By Type"))),
            ("Dimensions", "width", msg!("Column Width"), PaperOr(msg!("As written"))),
            ("Dimensions", "columns", msg!("Columns"), NumberOr("1")),
            ("Dimensions", "column_gap", msg!("Column Gap"), PaperOr(msg!("Automatic"))),
            ("Dimensions", "column_height", msg!("Column Height"), PaperOr(msg!("Even columns"))),
            ("Other", "angle", "Rotation", Angle),
            ("Other", "at", "Location", Point),
        ],
        "spot" => &[
            ("Dimensions", "elevation", "Elevation", LengthShown),
            ("Other", "host", msg!("Host"), Link),
            ("Other", "at", "Location", Point),
        ],
        "spotcoordinate" => &[
            ("Graphics", "leader", msg!("Leader"), Flag),
            ("Graphics", "shoulder", msg!("Has Shoulder"), Flag),
            ("Dimensions", "north", msg!("North / South"), LengthShown),
            ("Dimensions", "east", msg!("East / West"), LengthShown),
            ("Dimensions", "elevation", "Elevation", LengthShown),
            ("Other", "host", msg!("Host"), Link),
            ("Other", "at", "Location", Point),
        ],
        "line" => &[
            ("Graphics", "style", "Line Style", LineStyle),
            ("Dimensions", "length", "Length", LengthShown),
            ("Graphics", "centre_mark", msg!("Center Mark Visible"), Flag),
            ("Dimensions", "insulation", msg!("Insulation Width"), LengthIf),
            ("Other", "shape", "Shape", Shown),
        ],
        "revisioncloud" => &[
            ("Identity Data", "revision", msg!("Revision"), OfRevision),
            ("Identity Data", "revision_number", msg!("Revision Number"), Shown),
            ("Identity Data", "revision_date", msg!("Revision Date"), Shown),
            ("Identity Data", "issued_to", msg!("Issued To"), Shown),
            ("Identity Data", "issued_by", msg!("Issued By"), Shown),
            ("Identity Data", "mark", "Mark", Text),
            ("Identity Data", "comments", msg!("Comments"), Text),
            ("Graphics", "style", "Line Style", LineStyle),
            ("Dimensions", "cloud", msg!("Arc Length"), CloudArc),
            ("Dimensions", "length", "Length", LengthShown),
            ("Other", "shape", "Shape", Shown),
        ],
        "region" => &[
            ("Graphics", "line_style", "Line Style", RegionLines),
            ("Graphics", "pattern_angle", "Pattern Angle", Angle),
            ("Dimensions", "area_m2", "Area", AreaShown),
        ],
        "detailgroup" => &[
            ("Identity Data", "type", "Group", Shown),
            ("Other", "angle", "Rotation", Angle),
            ("Other", "mirrored", msg!("Mirrored"), Flag),
            ("Other", "at", "Origin", Point),
            ("Other", "excluded", msg!("Excluded Members"), Shown),
        ],
        "modelgroup" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "flexible", msg!("Flexible"), Flag),
            ("Identity Data", "type", "Group", Shown),
            ("Other", "angle", "Rotation", Angle),
            ("Other", "mirrored", msg!("Mirrored"), Flag),
            ("Other", "at", "Origin", Point),
            ("Other", "excluded", msg!("Excluded Members"), Shown),
        ],
        "repeatingdetail" => &[
            ("Identity Data", "type", "Group", Shown),
            ("Dimensions", "spacing", "Spacing", Length),
            ("Dimensions", "count", "Number", Shown),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        "schedule" => &[("Identity Data", "name", "View Name", Text), ("Other", "of", "Category", Shown)],
        "view3d" => &[
            ("Identity Data", "name", "View Name", Text),
            (msg!("Camera"), "azimuth", "Azimuth", Angle),
            ("Camera", "elevation", "Elevation", Angle),
            ("Camera", "oblique_angle", msg!("Oblique Angle"), Angle),
            ("Camera", "oblique_scale", msg!("Oblique Scale"), Number),
            ("Extents", "scope_box", "Scope Box", ScopeBox),
        ],
        "graphiclegend" => &[
            ("Identity Data", "title", msg!("Title"), Text),
            ("Graphics", "title_font", "Font", Font),
            ("Identity Data", "of", msg!("Category"), Shown),
            ("Other", "at", "Location", Point),
        ],
        "tag" => &[
            (msg!("Added Words"), "prefix", msg!("Before"), Text),
            ("Added Words", "suffix", msg!("After"), Text),
            ("Added Words", "above", msg!("Above"), Text),
            ("Added Words", "below", msg!("Below"), Text),
            ("Graphics", "leader", msg!("Leader Line"), TypedFlag),
            (
                "Graphics",
                "leader_side",
                msg!("Leader Leaves From"),
                Choice(&[
                    ("", msg!("Nearest Side")),
                    ("left", msg!("Left")),
                    ("right", msg!("Right")),
                    ("top", msg!("Top")),
                    ("bottom", msg!("Bottom")),
                ]),
            ),
            (
                "Graphics",
                "orientation",
                msg!("Orientation"),
                Choice(&[("horizontal", "Horizontal"), ("vertical", "Vertical"), ("model", "Model")]),
            ),
            ("Other", "host", msg!("Tagged Element"), Link),
            ("Other", "offset", "Offset", Point),
        ],
        "sheet" => &[
            ("Identity Data", "number", msg!("Sheet Number"), Text),
            ("Identity Data", "name", msg!("Sheet Name"), Text),
            ("Identity Data", "created_by", msg!("Created By"), Text),
            ("Identity Data", "approved_by", msg!("Approved By"), Text),
            ("Identity Data", "revision", msg!("Revision"), Text),
            ("Identity Data", "revisions", msg!("Revisions on Sheet"), SheetRevisions),
            ("Identity Data", "unlisted", msg!("Hidden from Sheet List"), Flag),
            ("Identity Data", "current_revision", msg!("Current Revision"), Shown),
            ("Identity Data", "current_revision_date", msg!("Current Revision Date"), Shown),
            ("Identity Data", "current_revision_description", msg!("Current Revision Description"), Shown),
            ("Identity Data", "current_revision_issued_to", msg!("Current Revision Issued To"), Shown),
            ("Identity Data", "current_revision_issued_by", msg!("Current Revision Issued By"), Shown),
            ("Identity Data", "date", msg!("Date"), Text),
            ("Graphics", "scale", msg!("Scale"), Shown),
            ("Graphics", "scale_override", msg!("Scale Override"), Text),
            // The sheet type's, read only, as Revit's: the Type Selector and Edit Type change it.
            ("Other", "title_block", msg!("Title Block"), Shown),
        ],
        "viewport" => &[
            ("Identity Data", "view", "View Name", ViewName),
            ("Graphics", "scale", msg!("View Scale (1 : n)"), Number),
            ("Graphics", "follow_scale", msg!("Follow View Scale"), Flag),
            ("Graphics", "angle", msg!("Rotation"), Angle),
            ("Other", "at", "Location", PaperPoint),
        ],
        // As Revit's: a work plane-based family's level is its Schedule Level, its height over it its Elevation from Level
        // (read only on a plane, which it follows), then what it is on and how far off it; another's, its Level and its
        // Elevation from Level (`work_plane_row`).
        "component" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "level", msg!("Schedule Level"), Level),
            ("Constraints", "offset", msg!("Elevation from Level"), Length),
            ("Constraints", "work_plane", "Work Plane", Shown),
            ("Constraints", "offset_from_host", msg!("Offset from Host"), Length),
            ("Dimensions", "values.Opening Area", msg!("Opening Area"), Mm2Shown),
            ("Other", "at", "Location", Point),
            ("Other", "angle", "Rotation", Angle),
        ],
        // A column family's, and those of columns of both kinds: what they share. The levels make its Height.
        COLUMN_OF_FAMILY => &[
            ("Constraints", "level", msg!("Base Level"), Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "top_level", msg!("Top Level"), TopLevel),
            ("Constraints", "top_offset", "Top Offset", Length),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Other", "at", "Location", Point),
            ("Other", "angle", "Rotation", Angle),
        ],
        "column" | "structuralcolumn" => &[
            ("Constraints", "level", msg!("Base Level"), Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "attach_base", "Base is Attached", Attached),
            ("Constraints", "top_level", msg!("Top Level"), TopLevel),
            ("Constraints", "top_offset", "Top Offset", Length),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Constraints", "attach_top", "Top is Attached", Attached),
            ("Constraints", "room_bounding", msg!("Room Bounding"), Flag),
            ("Other", "at", "Location", Point),
            ("Other", "angle", "Rotation", Angle),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "formwork_m2", msg!("Formwork Area"), AreaShown),
            ("Quantities", "rebar_kg", msg!("Rebar Weight"), Weight),
            ("Quantities", "rebar_ratio", msg!("Rebar Ratio"), Ratio),
        ],
        // A bar's mark among its host's, the host's mark and its shape, worked out and not stored: read only.
        "rebar" => &[
            ("Identity Data", "mark", "Mark", Shown),
            ("Identity Data", "host_mark", "Host Mark", Shown),
            ("Dimensions", "length", "Length", LengthShown),
            ("Other", "shape_label", "Shape", Shown),
        ],
        "footing" => &[
            ("Constraints", "level", "Base Level", Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "top_level", "Top Level", TopLevel),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Other", "at", "Location", Point),
            ("Other", "angle", "Rotation", Angle),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "formwork_m2", msg!("Formwork Area"), AreaShown),
            ("Quantities", "rebar_kg", msg!("Rebar Weight"), Weight),
            ("Quantities", "rebar_ratio", msg!("Rebar Ratio"), Ratio),
        ],
        // A beam and a strip footing are runs with their quantities too, which a pipe has none of.
        "beam" | "stripfooting" => &[
            ("Constraints", "framing_system", "Framing System", Link),
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Dimensions", "length", "Length", LengthShown),
            ("Identity Data", "system", "System", Text),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
            ("Dimensions", "formwork_m2", msg!("Formwork Area"), AreaShown),
            ("Quantities", "rebar_kg", msg!("Rebar Weight"), Weight),
            ("Quantities", "rebar_ratio", msg!("Rebar Ratio"), Ratio),
        ],
        // What it lays is its type's until it says otherwise itself; blank, it is its type's again.
        "framingsystem" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", "Offset", Length),
            ("Constraints", "host", "Host", Link),
            (msg!("Pattern"), "beams.beam_type", msg!("Beam Type"), BeamType),
            ("Pattern", "beams.start", "Start Offset", Limit(msg!("By Type"))),
            (
                "Pattern",
                "beams.spacing_rule",
                msg!("Spacing Rule"),
                Choice(&[("fixed", msg!("Fixed")), ("maximum", msg!("Maximum")), ("", msg!("By Type"))]),
            ),
            ("Pattern", "beams.spacing", "Spacing", Limit("By Type")),
            ("Pattern", "beams.actual_spacing", msg!("Actual Spacing"), LengthShown),
            ("Pattern", "beams.end", "End Offset", Limit("By Type")),
            (
                "Pattern",
                "beams.layout",
                "Layout",
                Choice(&[("start", msg!("Start")), ("end", msg!("End")), ("centre", msg!("Centre")), ("", msg!("By Type"))]),
            ),
            ("Pattern", "beams.direction", "Direction", Bearing),
            ("Dimensions", "count", msg!("Members"), Shown),
            ("Identity Data", "name", "Name", Text),
        ],
        "structuralframing" => &[
            ("Constraints", "system", "Framing System", Link),
            ("Constraints", "host", "Host", Link),
            ("Dimensions", "length", "Length", LengthShown),
        ],
        // Their system is their type's; a sloping pipe's arrow in plan is each one's own to show.
        "pipe" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Graphics", "slope_arrow", msg!("Slope Arrow"), Flag),
            ("Dimensions", "length", "Length", LengthShown),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        // Under the ground by its depth, or at its offsets; a drip line's rate and what it gives, worked out.
        "irrigationpipe" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "follow_depth", msg!("Depth Below Ground"), Limit(msg!("At its offsets"))),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Dimensions", "length", "Length", LengthShown),
            ("Dimensions", "drip_l_h_per_m", msg!("Drip Rate (L/h per m)"), ShownIf),
            ("Dimensions", "flow_l_min", msg!("Flow (L/min)"), ShownIf),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        "conduit" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Dimensions", "length", "Length", LengthShown),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        // A duct and a tray may lie on their side.
        "duct" | "cabletray" => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Constraints", "roll", msg!("Roll"), Angle),
            ("Dimensions", "length", "Length", LengthShown),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        run if bimcraft_core::model::RUN_CATEGORIES.contains(&run) => &[
            ("Constraints", "level", msg!("Reference Level"), Level),
            ("Constraints", "offset", msg!("Start Level Offset"), Length),
            ("Constraints", "end_offset", msg!("End Level Offset"), Limit(msg!("Same as start"))),
            ("Constraints", "justify", msg!("Z Justification"), Justification),
            ("Dimensions", "length", "Length", LengthShown),
            ("Identity Data", "system", "System", Text),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        "stair" => &[
            ("Constraints", "level", "Base Level", Level),
            ("Constraints", "top_level", "Top Level", TopLevel),
            ("Constraints", "height", "Unconnected Height", Height),
            ("Constraints", "base_offset", msg!("Base Offset"), Length),
            ("Constraints", "top_offset", msg!("Top Offset"), Length),
            ("Constraints", "extend_below", msg!("Extend Below Base"), Length),
            (
                "Constraints",
                "line",
                msg!("Location Line"),
                Choice(&[("left", "Run: Left"), ("centre", "Run: Center"), ("right", "Run: Right")]),
            ),
            ("Constraints", "offset", msg!("Location Line Offset"), Length),
            ("Constraints", "multistorey", msg!("Multistorey"), Flag),
            ("Construction", "swap_stringers", msg!("Swap Stringer Sides"), Flag),
            ("Dimensions", "lock_going", msg!("Lock Tread Depth"), Flag),
            ("Dimensions", "width", msg!("Actual Run Width"), Length),
            ("Dimensions", "spiral.radius", msg!("Spiral Radius"), LengthIf),
            ("Dimensions", "riser", msg!("Maximum Riser Height"), Length),
            ("Dimensions", "tread", msg!("Actual Tread Depth"), Length),
            ("Dimensions", "risers", msg!("Actual Number of Risers"), Shown),
            ("Dimensions", "riser_height", msg!("Actual Riser Height"), LengthShown),
            ("Dimensions", "code_check", msg!("Building Code"), Shown),
            ("Other", "start", "Start", Point),
        ],
        "ramp" => &[
            ("Constraints", "level", "Base Level", Level),
            ("Constraints", "top_level", "Top Level", TopLevel),
            ("Constraints", "height", "Unconnected Height", Height),
            (
                "Constraints",
                "line",
                msg!("Location Line"),
                Choice(&[("left", "Run: Left"), ("centre", "Run: Center"), ("right", "Run: Right")]),
            ),
            ("Dimensions", "width", "Width", Length),
            ("Dimensions", "length", "Length", LengthShown),
            ("Dimensions", "code_check", msg!("Building Code"), Shown),
            ("Other", "start", "Start", Point),
        ],
        "railing" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "base_offset", "Base Offset", Length),
            ("Constraints", "host", "Host", Link),
            ("Constraints", "side", msg!("Side"), Shown),
            (
                "Constraints",
                "newel_seat",
                msg!("Starting Newel Stands On"),
                Choice(&[("floor", msg!("Floor")), ("tread", msg!("First Tread"))]),
            ),
            ("Constraints", "landing_drop", msg!("Newel Drop Below Landings"), Length),
            ("Constraints", "close_top", msg!("Closes the Top Floor's Opening"), Flag),
            ("Constraints", "flip", msg!("Flipped"), Flag),
            ("Dimensions", "height", "Height", LengthShown),
        ],
        "roof" => &[
            ("Constraints", "level", "Base Level", Level),
            ("Constraints", "offset", "Base Offset", Length),
            ("Constraints", "extrusion.from", msg!("Extrusion Start"), LengthIf),
            ("Constraints", "extrusion.to", msg!("Extrusion End"), LengthIf),
            (
                "Constraints",
                "rafter_or_truss",
                msg!("Rafter or Truss"),
                Choice(&[("", "None"), ("rafter", msg!("Rafter")), ("truss", msg!("Truss"))]),
            ),
            ("Structural", "framing", "Framing", Framing),
            (
                "Construction",
                "rafter_cut",
                msg!("Rafter Cut"),
                Choice(&[
                    ("plumb", msg!("Plumb Cut")),
                    ("two_cut_plumb", msg!("Two Cut - Plumb")),
                    ("two_cut_square", msg!("Two Cut - Square")),
                ]),
            ),
            ("Construction", "fascia_depth", msg!("Fascia Depth"), Length),
            ("Dimensions", "slope", "Slope", RoofPitch),
            ("Dimensions", "thickness", "Thickness", LengthShown),
            ("Dimensions", "ridge", msg!("Max Ridge Height"), LengthShown),
            ("Dimensions", "area_m2", "Area", AreaShown),
            ("Dimensions", "plan_area_m2", msg!("Plan Area"), AreaShown),
            ("Dimensions", "openings_area_m2", msg!("Openings Area"), AreaShown),
            ("Other", "gable", msg!("Gable Ends"), Flag),
            ("Dimensions", "volume_m3", "Volume", VolumeShown),
        ],
        "section" | "elevation" => &[
            ("Identity Data", "name", "View Name", Text),
            ("Identity Data", "number", "Number", Text),
            (msg!("Extents"), "crop", "Crop View", Crop),
            ("Extents", "crop_visible", msg!("Crop Region Visible"), Flag),
            ("Extents", "annotation_crop.on", msg!("Annotation Crop"), Flag),
            ("Extents", "annotation_crop.left", msg!("Left Margin"), Paper),
            ("Extents", "annotation_crop.right", msg!("Right Margin"), Paper),
            ("Extents", "annotation_crop.bottom", msg!("Bottom Margin"), Paper),
            ("Extents", "annotation_crop.top", msg!("Top Margin"), Paper),
            ("Extents", "near", msg!("Near Clip Offset"), Limit(msg!("Line"))),
            ("Extents", "depth", msg!("Far Clip Offset"), Limit(msg!("No Clip"))),
            ("Extents", "scope_box", "Scope Box", ScopeBox),
            ("Other", "label_offset", msg!("Label Offset"), PaperPoint),
            ("Other", "start", "Start", Point),
            ("Other", "end", "End", Point),
        ],
        "detail" => &[
            ("Identity Data", "name", "View Name", Text),
            ("Identity Data", "number", "Number", Text),
            ("Identity Data", "parent", msg!("Parent View"), ViewName),
            ("Extents", "region", msg!("Region"), Shown),
            ("Extents", "annotation_crop.on", "Annotation Crop", Flag),
            ("Extents", "annotation_crop.left", "Left Margin", Paper),
            ("Extents", "annotation_crop.right", "Right Margin", Paper),
            ("Extents", "annotation_crop.bottom", "Bottom Margin", Paper),
            ("Extents", "annotation_crop.top", "Top Margin", Paper),
        ],
        "drafting" => &[
            ("Identity Data", "name", "View Name", Text),
            ("Identity Data", "number", "Number", Text),
            ("Dimensions", "scale", msg!("Scale 1 :"), Number),
            ("Extents", "crop", "Crop View", Crop),
        ],
        "pointcloud" => &[
            ("Constraints", "level", "Level", Level),
            ("Constraints", "offset", "Offset", Length),
            ("Identity Data", "cloud", msg!("Scan"), Shown),
            ("Identity Data", "source", "File", Shown),
            ("Identity Data", "points", "Points", Shown),
            ("Graphics", "visible", msg!("Visible"), Flag),
            ("Graphics", "transparency", msg!("Transparency"), Percent),
            ("Other", "at", msg!("Origin"), Point),
            ("Other", "angle", "Angle", Number),
        ],
        "cadimport" => &[
            ("Constraints", "level", "Level", Level),
            ("Identity Data", "cad", msg!("Drawing"), Shown),
            ("Identity Data", "source", "File", Shown),
            ("Identity Data", "linked", msg!("Linked File"), Shown),
            ("Identity Data", "unit", "Units", Shown),
            ("Identity Data", "entities", msg!("Entities"), Shown),
            ("Identity Data", "layers", "Layers", Shown),
            ("Other", "at", msg!("Position"), Point),
            ("Other", "angle", "Angle", Number),
            ("Other", "scale", "Scale", Number),
            ("Graphics", "colors", "Colors", Choice(&[("preserve", "Preserve"), ("invert", "Invert"), ("black", "Black and White")])),
        ],
        // A picture or a PDF's page placed in a plan: its file, its size (a PDF's paper and scale too), and whether it draws in
        // front of the model.
        "image" => &[
            ("Constraints", "level", "Level", Level),
            ("Identity Data", "source", "File", Shown),
            ("Identity Data", "linked", msg!("Linked File"), Shown),
            ("Identity Data", "page", msg!("Page"), Shown),
            ("Identity Data", "missing_fonts", msg!("Fonts Substituted"), Shown),
            ("Dimensions", "width", "Width", Length),
            ("Dimensions", "height", "Height", Length),
            ("Dimensions", "paper", msg!("Paper Size"), Shown),
            ("Dimensions", "scale", msg!("Scale (1 : n)"), Number),
            ("Dimensions", "angle", "Rotation", Angle),
            ("Graphics", "front", msg!("Draw in Front of Model"), Flag),
            ("Graphics", "snaps", msg!("Snap to Its Lines"), Flag),
            ("Other", "at", msg!("Position"), Point),
        ],
        "link" => &[
            ("Identity Data", "name", "Name", Text),
            ("Identity Data", "path", "File", Shown),
            ("Identity Data", "loaded", msg!("Loaded"), Shown),
            ("Other", "at", "Origin", Point),
            ("Other", "angle", "Angle", Number),
        ],
        _ => &[],
    }
}

/// A 3D view's rows when it has a camera: the azimuth and elevation mean nothing to a camera (it looks from its eye at its
/// target), so a viewport on a sheet shows just the view's name.
const VIEW3D_CAMERA: &[Row] = &[("Identity Data", "name", "View Name", Text)];

/// A floor plan's parameters, read from and written to its level.
const PLAN: &[Row] = &[
    ("Identity Data", "name", "View Name", Text),
    ("Extents", "id", msg!("Associated Level"), LevelName),
    ("Extents", "elevation", msg!("Level Elevation"), Length),
    ("Extents", "crop", "Crop View", Crop),
    ("Extents", "crop_visible", "Crop Region Visible", Flag),
    ("Extents", "annotation_crop.on", "Annotation Crop", Flag),
    ("Extents", "annotation_crop.left", "Left Margin", Paper),
    ("Extents", "annotation_crop.right", "Right Margin", Paper),
    ("Extents", "annotation_crop.bottom", "Bottom Margin", Paper),
    ("Extents", "annotation_crop.top", "Top Margin", Paper),
    ("Extents", "view_scope_box", "Scope Box", ScopeBox),
    ("Extents", "section_box", "Section Box", Flag),
    ("Extents", "view_range", msg!("View Range"), Range),
];

/// A plan view's parameters, read from and written to the plan view itself.
const PLAN_VIEW: &[Row] = &[
    ("Identity Data", "name", "View Name", Text),
    ("Extents", "level", "Associated Level", LevelName),
    ("Extents", "crop", "Crop View", Crop),
    ("Extents", "crop_visible", "Crop Region Visible", Flag),
    ("Extents", "annotation_crop.on", "Annotation Crop", Flag),
    ("Extents", "annotation_crop.left", "Left Margin", Paper),
    ("Extents", "annotation_crop.right", "Right Margin", Paper),
    ("Extents", "annotation_crop.bottom", "Bottom Margin", Paper),
    ("Extents", "annotation_crop.top", "Top Margin", Paper),
    ("Extents", "scope_box", "Scope Box", ScopeBox),
    ("Extents", "section_box", "Section Box", Flag),
    ("Extents", "view_range", "View Range", Range),
];

/// A dependent view's: its view range and graphics are its parent's, so it shows the parent, and a crop of its own.
const PLAN_DEPENDENT: &[Row] = &[
    ("Identity Data", "name", "View Name", Text),
    ("Extents", "level", "Associated Level", LevelName),
    ("Extents", "parent", msg!("Parent View"), ViewName),
    ("Extents", "crop", "Crop View", Crop),
    ("Extents", "crop_visible", "Crop Region Visible", Flag),
    ("Extents", "annotation_crop.on", "Annotation Crop", Flag),
    ("Extents", "annotation_crop.left", "Left Margin", Paper),
    ("Extents", "annotation_crop.right", "Right Margin", Paper),
    ("Extents", "annotation_crop.bottom", "Bottom Margin", Paper),
    ("Extents", "annotation_crop.top", "Top Margin", Paper),
    ("Extents", "scope_box", "Scope Box", ScopeBox),
];

/// Type `name` of `category` as the project's JSON holds it: `types` is the project's `Types` as JSON.
/// How wide and tall a wall type's sample is in the Type Selector's list.
const LAYERS: egui::Vec2 = vec2(40.0, 16.0);

/// Whether wall type `name` is a curtain wall's: a pattern of panels and mullions, not layers. Read from what the type
/// writes, a `curtain` pattern, so it needs nothing but that key.
fn curtain_type(model: &Model, name: &str) -> bool {
    model.types.wall.get(name).and_then(|t| serde_json::to_value(t).ok()).is_some_and(|v| is_curtain_json(&v))
}

/// Whether a wall type as JSON holds a curtain wall's pattern.
fn is_curtain_json(v: &Value) -> bool {
    !v.get("curtain").is_none_or(Value::is_null)
}

/// The Type Selector's list of wall types, `names` kept in their order: curtain walls under a heading of their own so they
/// don't mix with the rest, and only then a heading on the rest.
fn type_sections(names: &[String], curtain: impl Fn(&str) -> bool) -> Vec<(Option<&'static str>, Vec<String>)> {
    let (curtains, walls): (Vec<String>, Vec<String>) = names.iter().cloned().partition(|n| curtain(n));
    if curtains.is_empty() {
        return vec![(None, walls)];
    }
    vec![(Some(msg!("Walls")), walls), (Some(msg!("Curtain Walls")), curtains)]
}

/// What share of a wall type's thickness each of its layers takes, in its material's colour, from one face to the other. One
/// band, its colour unknown, for a type with no layers or thickness.
pub(crate) fn layer_bands(model: &Model, name: &str) -> Vec<(f32, Option<[u8; 3]>)> {
    let layers = model.types.wall.get(name).map_or(&[][..], |t| t.layers.as_slice());
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    if layers.is_empty() || total.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return vec![(1.0, None)];
    }
    layers.iter().map(|l| ((l.thickness / total) as f32, model.materials.get(&l.material).map(|m| m.color))).collect()
}

/// Wall type `name` as its section shows it, in `rect`: its layers side by side; a curtain wall's panels between mullions.
fn wall_type_sample(ui: &Ui, rect: Rect, model: &Model, name: &str) {
    let p = ui.painter();
    let line = Stroke::new(1.0, pal().muted);
    if curtain_type(model, name) {
        p.rect_filled(rect, 0.0, pal().select_fill);
        for f in [1.0 / 3.0, 2.0 / 3.0] {
            let x = rect.left() + rect.width() * f;
            p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], line);
        }
    } else {
        let mut x = rect.left();
        for (share, colour) in layer_bands(model, name) {
            let wide = share * rect.width();
            let fill = colour.map_or(pal().control, |[r, g, b]| egui::Color32::from_rgb(r, g, b));
            let band = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(wide, rect.height()));
            p.rect_filled(band, 0.0, fill);
            if x > rect.left() {
                p.line_segment([band.left_top(), band.left_bottom()], line);
            }
            x += wide;
        }
    }
    p.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
}

fn type_json<'a>(types: &'a Value, category: &str, name: &str) -> &'a Value {
    let of = match category {
        "structuralcolumn" => &types["structural_column"],
        "curtainpanel" => &types["curtain_panel"],
        "cornermullion" => &types["corner_mullion"],
        run if bimcraft_core::model::RUN_CATEGORIES.contains(&run) => &types["runs"][category],
        // Hardscape types are kept with the floors'.
        "hardscape" => &types["floor"],
        other => &types[other],
    };
    // A type being made: what the first of its family has, until it is made.
    of.get(name).or_else(|| of.as_object().and_then(|o| o.values().next())).unwrap_or(&Value::Null)
}

/// A ramp's slope three ways, each with its label.
const SLOPES: [(crate::SlopeUnit, &str); 3] = [
    (crate::SlopeUnit::Percent, msg!("Slope (%)")),
    (crate::SlopeUnit::Degrees, msg!("Slope (°)")),
    (crate::SlopeUnit::Grade, msg!("Grade (1:x)")),
];

/// A type's parameters, as its Type Properties list them: the group it's under, its field, its label.
fn type_rows(category: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    const C: &str = msg!("Construction");
    const D: &str = msg!("Dimensions");
    const F: &str = msg!("Finishes");
    const K: &str = msg!("Constraints");
    match category {
        "wall" => &[(C, "thickness", msg!("Width"))],
        "floor" | "hardscape" => &[(C, "thickness", msg!("Default Thickness"))],
        // A curb's section: how wide and how high, how far its top stands over the edge it is placed on, and its cut corner.
        "curb" => &[
            (D, "width", msg!("Width")),
            (D, "depth", msg!("Height")),
            (D, "lift", msg!("Vertical Offset")),
            (D, "web", msg!("Splay Width")),
            (D, "flange", msg!("Splay Height")),
            (D, "radius", msg!("Corner Radius")),
        ],
        "door" | "window" => &[(D, "width", msg!("Width")), (D, "height", msg!("Height")), (C, "sill", msg!("Default Sill Height"))],
        "column" | "structuralcolumn" | "footing" => &[(D, "width", msg!("Width")), (D, "depth", msg!("Depth"))],
        run if bimcraft_core::model::RUN_CATEGORIES.contains(&run) => &[(D, "width", msg!("Width")), (D, "depth", msg!("Depth"))],
        "downspout" => &[(D, "width", msg!("Width")), (D, "depth", msg!("Depth"))],
        "roof" => &[(C, "thickness", msg!("Thickness"))],
        "soffit" => &[(C, "thickness", msg!("Thickness"))],
        "ceiling" => &[(C, "thickness", msg!("Thickness")), (C, "grid", msg!("Tile Size"))],
        "railing" => &[(C, "height", msg!("Height")), (C, "spacing", msg!("Baluster Spacing"))],
        "ramp" => &[(C, "thickness", msg!("Thickness"))],
        "stair" => &[
            (C, "waist", msg!("Monolithic Slab Thickness")),
            (C, "tread_thickness", msg!("Tread Thickness")),
            (C, "riser_thickness", msg!("Riser Thickness")),
            (C, "nosing", msg!("Nosing Length")),
            (C, "stringer_width", msg!("Stringer Width")),
            (C, "stringer_depth", msg!("Stringer Depth")),
            (C, "stringer_web", msg!("Channel Web Thickness")),
            (C, "stringer_flange", msg!("Channel Flange Thickness")),
            (C, "pan", msg!("Pan Thickness")),
            (F, "strip_width", msg!("Strip Width")),
            (F, "strip_setback", msg!("Strip Setback from Front Edge")),
            (C, "nosing_return", msg!("Tread Return")),
            (C, "nosing_cove", msg!("Cove Under Nosing")),
            (C, "carriage_width", msg!("Middle Stringer Width")),
            (C, "carriage_depth", msg!("Middle Stringer Depth")),
            (C, "post", msg!("Spiral Post Diameter")),
            (F, "tread_cover", msg!("Tread Cover Thickness")),
            (F, "riser_cover", msg!("Riser Cover Thickness")),
            (F, "cover_nosing", msg!("Cover Nosing")),
            (F, "cover_side", msg!("Cover Side Overhang")),
        ],
        "curtainpanel" => &[(D, "thickness", msg!("Thickness")), (D, "offset", msg!("Offset"))],
        "mullion" => &[
            (K, "rotation", msg!("Angle")),
            (D, "width", msg!("Width")),
            (D, "depth", msg!("Depth")),
            (D, "offset_x", msg!("X Offset")),
            (D, "offset_y", msg!("Y Offset")),
        ],
        "cornermullion" => &[
            (D, "width", msg!("Width")),
            (D, "depth", msg!("Depth")),
            (D, "offset_x", msg!("X Offset")),
            (D, "offset_y", msg!("Y Offset")),
            (D, "rotation", msg!("Rotation")),
        ],
        _ => &[],
    }
}

/// A reference callout's parameters: its number is its own, its name the drafting view's it opens.
const DETAIL_REFERENCE: &[Row] = &[
    ("Identity Data", "number", "Number", Text),
    ("Identity Data", "parent", msg!("Parent View"), ViewName),
    ("Extents", "region", msg!("Region"), Shown),
];

/// A reference section's parameters: its mark's place alone, the rest being the section's it opens.
const SECTION_REFERENCE: &[Row] =
    &[("Other", "label_offset", msg!("Label Offset"), PaperPoint), ("Other", "start", "Start", Point), ("Other", "end", "End", Point)];

pub(crate) fn icon(category: &str) -> Icon {
    match category {
        "wall" => Icon::Wall,
        "door" => Icon::Door,
        "window" => Icon::Window,
        "room" => Icon::Room,
        "area" => Icon::Area,
        "area plan" => Icon::AreaPlan,
        "arealine" => Icon::AreaLine,
        "level" => Icon::Level,
        "grid" => Icon::Grid,
        "dimension" => Icon::Dimension,
        "section" => Icon::Section,
        "drafting" => Icon::DraftingView,
        "sheet" => Icon::Sheet,
        "viewport" => Icon::PlaceView,
        "elevation" => Icon::Elevation,
        "tag" => Icon::Tag,
        "soffit" => Icon::Soffit,
        "creeper" => Icon::Creeper,
        "fascia" => Icon::Fascia,
        "dormercut" => Icon::DormerCut,
        "gutter" => Icon::Gutter,
        "downspout" => Icon::Downspout,
        "truss" => Icon::Truss,
        "schedule" => Icon::Schedule,
        "3d view" => Icon::View3D,
        "column" | "structuralcolumn" => Icon::Column,
        "beam" => Icon::Beam,
        "footing" => Icon::Footing,
        "stripfooting" => Icon::WallFooting,
        "pipe" | "irrigationpipe" => Icon::Pipe,
        "duct" => Icon::Duct,
        "conduit" => Icon::Conduit,
        "cabletray" => Icon::CableTray,
        "wire" | "circuit" => Icon::Wire,
        "downconductor" => Icon::DownConductor,
        "groundconductor" => Icon::GroundConductor,
        "cable" => Icon::Cabling,
        "component" => Icon::Component,
        "stair" => Icon::Stair,
        "roof" => Icon::Roof,
        "floor" => Icon::Floor,
        "hardscape" => Icon::Hardscape,
        "curb" => Icon::Curb,
        "ceiling" | "ceiling plan" => Icon::Ceiling,
        "shaft" => Icon::Shaft,
        "mass" => Icon::Mass,
        "ramp" => Icon::Ramp,
        "railing" => Icon::Railing,
        "text" => Icon::Text,
        "graphiclegend" => Icon::GraphicLegend,
        "line" => Icon::Line,
        "revisioncloud" => Icon::RevisionCloud,
        "region" => Icon::FilledRegion,
        "spot" => Icon::Spot,
        "spotcoordinate" => Icon::SpotCoordinate,
        "northarrow" => Icon::NorthArrow,
        "scopebox" => Icon::ScopeBox,
        "view3d" => Icon::View3D,
        "pointcloud" => Icon::PointCloud,
        "cadimport" => Icon::ImportCad,
        "image" => Icon::Image,
        _ => Icon::Plan,
    }
}

/// A value as the palette and schedules show it: numbers to the hundredth.
pub(crate) fn text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.as_f64().map_or_else(String::new, |x| format!("{}", (x * 100.0).round() / 100.0 + 0.0)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(text).collect::<Vec<_>>().join(", "),
        Value::Bool(b) => (if *b { "Yes" } else { "No" }).into(),
        Value::Null => String::new(),
        Value::Object(_) => v.to_string(),
    }
}

pub(crate) fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    let t = t.strip_prefix('±').unwrap_or(t);
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// Roof instances and footprint edges store degrees. Zero is an edge's inherit sentinel, so
/// ratios and percentages must stay positive even at floating-point limits. Plain zero still means flat/inherit.
pub(crate) fn roof_pitch(input: &str) -> Option<f64> {
    let degrees = if let Some(percent) = input.trim().strip_suffix('%') {
        let percent = number(percent).filter(|n| *n > 0.0)?;
        Some(percent.atan2(100.0).to_degrees()).filter(|n| *n > 0.0)?
    } else if let Some((rise, run)) = input.split_once([':', '/']) {
        let rise = number(rise).filter(|n| *n > 0.0)?;
        let run = number(run).filter(|n| *n > 0.0)?;
        Some(rise.atan2(run).to_degrees()).filter(|n| *n > 0.0)?
    } else {
        number(input.trim().trim_end_matches('°').trim())?
    };
    (0.0..=bimcraft_core::model::MAX_SLOPE).contains(&degrees).then_some(degrees)
}

/// A pitch as a roof's fields show it: `8:12` in an imperial project where it is a whole one, to a quarter of an inch in 12;
/// else in degrees, not rounded, so a stored pitch comes back from an edit as it was.
pub(crate) fn roof_pitch_text(pitch: f64, units: Units) -> String {
    let rise = (pitch.to_radians().tan() * 48.0).round() / 4.0;
    if units.imperial() && rise > 0.0 && (rise.atan2(12.0).to_degrees() - pitch).abs() < 1e-9 {
        return format!("{rise}:12");
    }
    format!("{pitch}°")
}

/// How the palette writes a value: the project's units and decimals, the user's unit switch, and the project's signs.
#[derive(Clone)]
pub(crate) struct Format {
    pub units: Units,
    pub display: bimcraft_core::units::DisplayUnits,
    pub decimals: Option<u8>,
    pub show_units: bool,
    pub rounding: Option<u8>,
}

impl Format {
    pub(crate) fn of(m: &Model, show_units: bool) -> Format {
        Format { units: m.units, display: m.display.clone(), decimals: m.decimals, show_units, rounding: m.rounding }
    }

    /// A length rounded as the project rounds, before the point.
    fn rounded(&self, mm: f64) -> f64 {
        self.rounding.map_or(mm, |digits| self.units.round_before(mm, digits))
    }

    /// The format options of `quantity`.
    fn options(&self, quantity: bimcraft_core::units::Quantity) -> &bimcraft_core::units::FormatOptions {
        self.display.options(quantity)
    }

    /// Whether `quantity` writes its unit: its own setting, else the user's.
    fn shows_units(&self, quantity: bimcraft_core::units::Quantity) -> bool {
        self.options(quantity).show_units.unwrap_or(self.show_units)
    }

    /// The signs `quantity` writes: its own, or none.
    fn signs_for(&self, quantity: bimcraft_core::units::Quantity) -> Option<Signs> {
        let o = self.options(quantity);
        if o.positive.is_none() && o.zero.is_none() {
            return None;
        }
        Some(Signs {
            positive: o.positive.unwrap_or(dims::PositiveSign::Never),
            zero: o.zero.unwrap_or(dims::ZeroSign::Plain),
            suffix: o.suffix,
            text: o.text.clone(),
        })
    }

    /// The places after the point `quantity` shows.
    fn places(&self, quantity: bimcraft_core::units::Quantity) -> usize {
        usize::from(self.options(quantity).decimals.unwrap_or_else(|| quantity.default_decimals()))
    }

    /// `value` rounded as `quantity` rounds it.
    fn round_for(&self, quantity: bimcraft_core::units::Quantity, value: f64) -> f64 {
        self.options(quantity).round_value(value)
    }

    /// `number` and `unit` as `quantity` writes them: its sign, trailing zeros, grouping, symbol and spaces.
    fn render(&self, quantity: bimcraft_core::units::Quantity, number: String, zero: &str, unit: &str) -> String {
        let o = self.options(quantity);
        let number = o.without_trailing_zeros(number);
        let number = o.without_zero_feet(number);
        let number = self.display.decimal_style.apply(number, o.digit_grouping);
        let zero = self.display.decimal_style.apply(o.without_trailing_zeros(zero.to_string()), o.digit_grouping);
        let show = self.shows_units(quantity);
        let number = match self.signs_for(quantity) {
            Some(signs) => dims::signed_text(number, &zero, &signs),
            _ => number,
        };
        if show && !unit.is_empty() { o.with_unit(number, unit) } else { number }
    }
}

/// `text` with `unit` after it, when the user's setting shows units in values.
fn with_unit(text: String, unit: &str, show_units: bool) -> String {
    if show_units { format!("{text} {unit}") } else { text }
}

/// An area typed with any area unit, or none, as mm².
fn area_mm2(s: &str, units: Units) -> Option<f64> {
    let t = s.trim();
    let fallback = if units.imperial() { AreaUnit::SquareFeet } else { AreaUnit::SquareMetres };
    AreaUnit::ALL.into_iter().find_map(|u| {
        let v = t.strip_suffix(u.symbol()).or(if u == fallback { Some(t) } else { None })?;
        number(v).map(|x| x * u.mm2_per())
    })
}

/// An area typed in the project's units, as the m² it is in the model.
fn area_parsed(s: &str, units: Units) -> Result<Value, String> {
    area_mm2(s, units).map(|mm2| json!(mm2 / 1e6)).ok_or_else(|| tf("`{}` is not an area", &[s.trim()]))
}

/// An area typed in the project's units, as the mm² a family's value is.
fn area_mm2_parsed(s: &str, units: Units) -> Result<Value, String> {
    area_mm2(s, units).map(|mm2| json!(mm2)).ok_or_else(|| tf("`{}` is not an area", &[s.trim()]))
}

/// A volume typed with any volume unit, or none, as mm³.
fn volume_mm3(s: &str, units: Units) -> Option<f64> {
    let t = s.trim();
    let fallback = if units.imperial() { VolumeUnit::CubicFeet } else { VolumeUnit::CubicMetres };
    VolumeUnit::ALL.into_iter().find_map(|u| {
        let v = t.strip_suffix(u.symbol()).or(if u == fallback { Some(t) } else { None })?;
        number(v).map(|x| x * u.mm3_per())
    })
}

/// A volume typed in the project's units, as the m³ it is in the model.
fn volume_parsed(s: &str, units: Units) -> Result<Value, String> {
    volume_mm3(s, units).map(|mm3| json!(mm3 / 1e9)).ok_or_else(|| tf("`{}` is not a volume", &[s.trim()]))
}

/// A volume typed in the project's units, as the mm³ a family's value is.
fn volume_mm3_parsed(s: &str, units: Units) -> Result<Value, String> {
    volume_mm3(s, units).map(|mm3| json!(mm3)).ok_or_else(|| tf("`{}` is not a volume", &[s.trim()]))
}

/// An angle typed, in degrees: `30`, `30°`.
fn angle_parsed(s: &str) -> Result<Value, String> {
    number(s.trim().trim_end_matches('°').trim()).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not an angle", &[s.trim()]))
}

/// A number as a family's value is stored, in mm, mm² or mm³: a plain string of it.
fn plain(x: f64) -> String {
    format!("{}", (x * 1e6).round() / 1e6 + 0.0)
}

/// Whether `text` already names a length's unit.
fn has_length_unit(text: &str) -> bool {
    text.ends_with("mm") || text.ends_with("cm") || text.ends_with('m') || text.contains('\'') || text.ends_with('"')
}

/// A power or an airflow in the project's units, with its unit where `show`.
fn measured((x, unit): (f64, &str), show: bool) -> String {
    let number = format!("{}", (x * 1e3).round() / 1e3 + 0.0);
    if show { format!("{number} {unit}") } else { number }
}

/// A family's value as Family Types shows it: a length in the project's units, an area in m² or ft², a volume in m³ or ft³.
pub(crate) fn family_shown(kind: Holds, raw: &str, units: Units, show_units: bool, display: &bimcraft_core::units::DisplayUnits) -> String {
    let Ok(x) = raw.trim().parse::<f64>() else {
        return raw.to_string();
    };
    let q = match kind {
        Holds::Power => return measured(units.power(x), show_units),
        Holds::Airflow => return measured(units.airflow(x), show_units),
        Holds::Length => bimcraft_core::units::Quantity::Length,
        Holds::Area => bimcraft_core::units::Quantity::Area,
        Holds::Volume => bimcraft_core::units::Quantity::Volume,
        Holds::Angle => bimcraft_core::units::Quantity::Angle,
        _ => return raw.to_string(),
    };
    let o = display.options(q);
    let show = o.show_units.unwrap_or(show_units);
    match kind {
        Holds::Length => {
            let text = o.without_trailing_zeros(units.field(x));
            // A length the units would round says its own (`55 mm` in metres): no second one.
            if show && !units.imperial() && !has_length_unit(&text) { o.with_unit(text, units.name()) } else { text }
        }
        Holds::Area => {
            let (area, unit) = display.area(units, x);
            let places = usize::from(o.decimals.unwrap_or_else(|| q.default_decimals()));
            let number = o.without_trailing_zeros(format!("{:.*}", places, o.round_value(area)));
            if show { o.with_unit(number, unit) } else { number }
        }
        Holds::Volume => {
            let (volume, unit) = display.volume(units, x);
            let places = usize::from(o.decimals.unwrap_or_else(|| q.default_decimals()));
            let number = o.without_trailing_zeros(format!("{:.*}", places, o.round_value(volume)));
            if show { o.with_unit(number, unit) } else { number }
        }
        Holds::Angle => {
            let places = usize::from(o.decimals.unwrap_or_else(|| q.default_decimals()));
            let number = o.without_trailing_zeros(format!("{:.*}", places, o.round_value(x)));
            if show { o.with_unit(number, "°") } else { number }
        }
        _ => raw.to_string(),
    }
}

/// A family's currency amount, a decimal string, as the project's Currency format writes it: its places, rounding, signs,
/// grouping and symbol. Rounded on its exact decimal, so a large amount keeps its digits; what isn't an amount, as it is.
pub(crate) fn currency_shown(v: &Value, f: &Format) -> String {
    let raw = v.as_str().unwrap_or_default();
    let Ok(amount) = bimcraft_core::family::Currency::parse(raw) else { return raw.to_string() };
    let q = bimcraft_core::units::Quantity::Currency;
    let places = f.places(q);
    f.render(q, amount.with_places(places, f.options(q).rounding), &format!("{:.places$}", 0.0), f.display.currency())
}

/// What was typed for a family's value of `kind`, as the mm, mm² or mm³ the family stores: a plain number.
pub(crate) fn family_typed(kind: Holds, text: &str, units: Units) -> Result<String, String> {
    let typed = text.trim();
    if typed.is_empty() {
        return Ok(String::new());
    }
    match kind {
        Holds::Length => units.parse(typed).map(plain).ok_or_else(|| tf("`{}` is not a length", &[typed])),
        Holds::Area => area_mm2(typed, units).map(plain).ok_or_else(|| tf("`{}` is not an area", &[typed])),
        Holds::Volume => volume_mm3(typed, units).map(plain).ok_or_else(|| tf("`{}` is not a volume", &[typed])),
        Holds::Power => units.parse_power(typed).map(plain).ok_or_else(|| tf("`{}` is not a number", &[typed])),
        Holds::Airflow => units.parse_airflow(typed).map(plain).ok_or_else(|| tf("`{}` is not a number", &[typed])),
        Holds::Angle => number(typed.trim_end_matches('°').trim()).map(plain).ok_or_else(|| tf("`{}` is not an angle", &[typed])),
        _ => Ok(typed.to_string()),
    }
}

/// An area parameter's value, m² in the model, in the project's units.
fn area_shown(v: &Value, f: &Format) -> String {
    v.as_f64().map_or_else(String::new, |x| {
        let (area, unit) = f.display.area(f.units, x * 1e6);
        f.render(bimcraft_core::units::Quantity::Area, format!("{area:.2}"), "0.00", unit)
    })
}

/// A project parameter's value of `kind` as a field shows it: lengths and areas in `units`. Not for yes or no, a checkbox.
pub(crate) fn parameter_shown(kind: ParameterKind, v: &Value, m: &Model, show_units: bool) -> String {
    let f = Format::of(m, show_units);
    match kind {
        ParameterKind::Area => area_shown(v, &f),
        // Read whole by the dialog's OK: what the units round away is said in mm, so a value left alone keeps itself.
        ParameterKind::Length => v.as_f64().map_or_else(String::new, |x| shown(Length, &json!(x), &f)),
        ParameterKind::Volume => shown(VolumeShown, v, &f),
        ParameterKind::Angle => shown(Angle, v, &f),
        ParameterKind::Number | ParameterKind::Integer => shown(Number, v, &f),
        ParameterKind::Text | ParameterKind::Key | ParameterKind::YesNo => shown(Text, v, &f),
        ParameterKind::Image => shown(Text, &photos::told(m, v.clone()), &f),
    }
}

/// What was typed for a project parameter of `kind`, as the value commands take; blank, none.
pub(crate) fn parameter_parsed(kind: ParameterKind, typed: &str, units: Units) -> Result<Value, String> {
    if typed.trim().is_empty() {
        return Ok(Value::Null);
    }
    match kind {
        ParameterKind::Area => area_parsed(typed, units),
        ParameterKind::Volume => volume_parsed(typed, units),
        ParameterKind::Angle => angle_parsed(typed),
        ParameterKind::Length => parse(Length, typed, units),
        ParameterKind::Number | ParameterKind::Integer => parse(Number, typed, units),
        ParameterKind::Text | ParameterKind::Key | ParameterKind::YesNo | ParameterKind::Image => parse(Text, typed, units),
    }
}

/// A slope typed, as the degrees the model stores: `30°`, `5%`, or in the project's slope unit.
fn parse_slope(s: &str, f: &Format) -> Result<Value, String> {
    let typed = s.trim();
    let percent = typed.ends_with('%');
    let degrees = typed.ends_with('°') || (!percent && f.display.slope.unwrap_or_default() == bimcraft_core::units::SlopeUnit::Degrees);
    let value = number(typed.trim_end_matches(['°', '%']).trim()).ok_or_else(|| tf("`{}` is not a slope", &[typed]))?;
    Ok(json!(if degrees { value } else { (value / 100.0).atan().to_degrees() }))
}

/// A type selector card as the palette's top shows one: `icon` in its swatch, `top` (the category) over `current`, and a list of
/// `options` dropped down on a click; the one picked, if it changed.
pub(crate) fn selector_card(ui: &mut Ui, icon: Icon, top: &str, current: &str, options: &[String]) -> Option<String> {
    let enabled = !options.is_empty();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, t("Type Selector")));
    let p = ui.painter();
    p.rect(rect, 3.0, pal().surface, Stroke::new(1.0, if r.hovered() && enabled { pal().hover } else { pal().border }), StrokeKind::Inside);
    let swatch = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
    p.rect_filled(swatch, 2.0, pal().bar);
    icons::paint(p, icon, swatch.shrink(8.0), pal().icon);
    let x = swatch.right() + 10.0;
    // What has no types has its category alone, in the middle.
    let y = if current.is_empty() { 25.0 } else { 16.0 };
    p.text(egui::pos2(x, rect.top() + y), Align2::LEFT_CENTER, top, FontId::proportional(13.0), pal().text);
    p.text(egui::pos2(x, rect.top() + 34.0), Align2::LEFT_CENTER, current, FontId::proportional(12.5), pal().muted);
    if enabled {
        let c = egui::pos2(rect.right() - 14.0, rect.center().y);
        p.add(Shape::convex_polygon(vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)], pal().icon, Stroke::NONE));
    }
    if r.has_focus() {
        p.rect_stroke(rect, 3.0, crate::style::focus_ring(), StrokeKind::Inside);
    }
    let mut picked = None;
    let inside = rect.width() - ui.style().spacing.menu_margin.sum().x;
    Popup::menu(&r).width(inside).show(|ui| {
        ui.set_max_width(inside);
        egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
            for o in options {
                let row = egui::Button::selectable(o == current, (o.as_str(), egui::Atom::grow())).truncate();
                if ui.add_sized(vec2(ui.available_width(), 22.0), row).clicked() && o != current {
                    picked = Some(o.clone());
                }
            }
        });
    });
    picked
}

/// A length as the palette's fields show it, in the project's units and with the unit where Settings shows units.
pub(crate) fn length_text(m: &Model, mm: f64, show_units: bool) -> String {
    shown(Length, &json!(mm), &Format::of(m, show_units))
}

/// A length of `mm` on paper: `1 1/4"`, or `25 mm`. An inch's sixteenths as fractions; what is none of them (20 mm typed) in
/// decimals, so that a field left alone keeps its value.
pub(crate) fn paper_text(units: Units, mm: f64) -> String {
    let (n, unit) = if units.imperial() { (mm / 25.4, "\"") } else { (mm, " mm") };
    if units.imperial() && (n * 16.0 - (n * 16.0).round()).abs() < 1e-3 {
        return Units::Inches.length(mm);
    }
    format!("{}{unit}", (n * 1e4).round() / 1e4 + 0.0)
}

/// What was typed for a length on paper, in mm: a bare number (or a fraction) is inches in a project of feet and inches, else
/// mm; a unit typed with it is taken as the project's lengths take it.
fn paper_parsed(typed: &str, units: Units) -> Option<f64> {
    let s = typed.trim();
    if !units.imperial() {
        return s.trim_end_matches("mm").trim().parse().ok().or_else(|| units.parse(s));
    }
    let inches = s.trim_end_matches('"').trim();
    inches.parse::<f64>().ok().map(|n| n * 25.4).or_else(|| {
        let bare = inches.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '/' | '.' | '-'));
        units.parse(&if bare { format!("{inches}\"") } else { s.to_string() })
    })
}

fn shown(kind: Kind, v: &Value, f: &Format) -> String {
    let each = |g: &dyn Fn(f64) -> String| match v {
        Value::Array(a) => a.iter().filter_map(Value::as_f64).map(g).collect::<Vec<_>>().join(", "),
        v => v.as_f64().map_or_else(String::new, g),
    };
    let q = bimcraft_core::units::Quantity::Length;
    let unit = if f.units.imperial() { "" } else { f.units.name() };
    let zero_length = f.units.length_to(0.0, f.decimals);
    // A length: what the project's places show and the format asks for.
    let length = |x: f64| {
        let x = f.rounded(x);
        f.render(q, f.units.length_to(x, f.decimals), &zero_length, unit)
    };
    let read_length = length;
    match kind {
        Outline => match v {
            Value::Array(corners) => {
                let corner = |p: &Value| Some(format!("{}, {}", length(p.get(0)?.as_f64()?), length(p.get(1)?.as_f64()?)));
                corners.iter().filter_map(corner).collect::<Vec<_>>().join("; ")
            }
            _ => String::new(),
        },
        Length | LengthIf | Height | Limit(_) | CloudArc | Point => each(&length),
        Paper | PaperOr(_) => each(&|x| paper_text(f.units, x)),
        LengthShown => each(&read_length),
        MetresShown => each(&|x| read_length(x * 1000.0)),
        AreaShown => each(&|x| {
            let q = bimcraft_core::units::Quantity::Area;
            let (area, unit) = f.display.area(f.units, x * 1e6);
            let number = format!("{:.*}", f.places(q), f.round_for(q, area));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        Mm2Shown => each(&|x| {
            let q = bimcraft_core::units::Quantity::Area;
            let (area, unit) = f.display.area(f.units, x);
            let number = format!("{:.*}", f.places(q), f.round_for(q, area));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        VolumeShown => each(&|x| {
            let q = bimcraft_core::units::Quantity::Volume;
            let (volume, unit) = f.display.volume(f.units, x * 1e9);
            let number = format!("{:.*}", f.places(q), f.round_for(q, volume));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        PowerShown => each(&|x| measured(f.units.power(x), f.show_units)),
        AirflowShown => each(&|x| measured(f.units.airflow(x), f.show_units)),
        Mm3Shown => each(&|x| {
            let q = bimcraft_core::units::Quantity::Volume;
            let (volume, unit) = f.display.volume(f.units, x);
            let number = format!("{:.*}", f.places(q), f.round_for(q, volume));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        Weight => each(&|x| {
            let (weight, unit) = f.units.weight(x);
            with_unit(format!("{}", (weight * 100.0).round() / 100.0 + 0.0), unit, f.show_units)
        }),
        Ratio => each(&|x| {
            let q = bimcraft_core::units::Quantity::MassDensity;
            let (ratio, unit) = f.display.mass_density(x);
            let number = format!("{:.*}", f.places(q), f.round_for(q, ratio));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        Angle => each(&|x| {
            let q = bimcraft_core::units::Quantity::Angle;
            let (degrees, unit) = f.display.angle(x);
            let number = format!("{:.*}", f.places(q), f.round_for(q, degrees));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        RoofPitch => each(&|x| roof_pitch_text(x, f.units)),
        Slope => each(&|x| {
            let q = bimcraft_core::units::Quantity::Slope;
            let (value, unit) = f.display.slope(x);
            let number = format!("{:.*}", f.places(q), f.round_for(q, value));
            f.render(q, number, &format!("{:.*}", f.places(q), 0.0), unit)
        }),
        Values => each(&read_length),
        Bearing => match v {
            Value::String(s) => bimcraft_core::framing::beams::bearing(Some(s)).map_or_else(|_| s.clone(), |d| shown(Angle, &json!(d), f)),
            _ => String::new(),
        },
        _ => text(v),
    }
}

/// What was typed into a field of `kind`, as the value `modify` takes: lengths in `units`.
fn parse(kind: Kind, s: &str, units: Units) -> Result<Value, String> {
    let length = |typed: &str| units.parse(typed).ok_or_else(|| tf("`{}` is not a length", &[typed.trim()]));
    match kind {
        Number => number(s).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[s])),
        RoofPitch => roof_pitch(s).map(|x| json!(x)).ok_or_else(|| t("Degrees or pitch (6:12, 6/12 or 50%)").to_string()),
        Angle => angle_parsed(s),
        Length | LengthIf | Height => length(s).map(|x| json!(x)),
        Paper => paper_parsed(s, units).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a length", &[s.trim()])),
        Limit(_) | PaperOr(_) if s.trim().is_empty() => Ok(Value::Null),
        PaperOr(_) => parse(Paper, s, units),
        CloudArc if s.trim().is_empty() => Ok(json!(bimcraft_core::revisions::PAPER)),
        CloudArc => length(s).map(|x| json!(x)),
        Limit(_) => length(s).map(|x| json!(x)),
        NumberOr(_) | Bearing if s.trim().is_empty() => Ok(Value::Null),
        NumberOr(_) => parse(Number, s, units),
        Bearing => bimcraft_core::framing::beams::bearing(Some(s))
            .map(|d| json!(bimcraft_core::framing::beams::direction_name(d)))
            .map_err(|_| tf("`{}` is not an angle", &[s.trim()])),
        AreaShown => area_parsed(s, units),
        Mm2Shown => area_mm2_parsed(s, units),
        VolumeShown => volume_parsed(s, units),
        Mm3Shown => volume_mm3_parsed(s, units),
        PowerShown => units.parse_power(s).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[s])),
        AirflowShown => units.parse_airflow(s).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[s])),
        Outline if s.trim().is_empty() => Ok(Value::Null),
        Outline => s.split(';').map(|corner| parse(Point, corner, units)).collect::<Result<Vec<_>, _>>().map(Value::Array),
        // Lengths with feet and inches hold spaces: a comma parts x from y.
        Point => match s.split(',').collect::<Vec<_>>()[..] {
            [x, y] => Ok(json!([length(x)?, length(y)?])),
            _ => Err(tf("`{}` is not a point; type x, y", &[s])),
        },
        PaperPoint => match s.split([',', ' ']).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>()[..] {
            [x, y] if number(x).is_some() && number(y).is_some() => Ok(json!([number(x), number(y)])),
            _ => Err(tf("`{}` is not a point; type x, y in mm", &[s])),
        },
        _ => Ok(json!(s)),
    }
}

/// A drop-down of `options`, named by `label`; the one picked, if it changed.
pub(crate) fn combo(ui: &mut Ui, salt: (Id, &str), label: UiId, current: &str, options: &[String]) -> Option<String> {
    let mut picked = None;
    let c = ComboBox::from_id_salt(salt).selected_text(current).width(ui.available_width()).truncate().show_ui(ui, |ui| {
        for o in options {
            if ui.selectable_label(o == current, o).clicked() && o != current {
                picked = Some(o.clone());
            }
        }
    });
    // A value cut short by its column says itself whole when pointed at.
    let font = egui::TextStyle::Button.resolve(ui.style());
    let wide = ui.painter().layout_no_wrap(current.to_string(), font, egui::Color32::PLACEHOLDER).size().x;
    let room = c.response.rect.width() - 2.0 * ui.spacing().button_padding.x - ui.spacing().icon_width - ui.spacing().icon_spacing;
    let r = c.response.labelled_by(label);
    if wide > room {
        r.on_hover_text(current);
    }
    picked
}

/// A family type parameter's value as people read it: `Family : Type`, or `<None>`.
pub(crate) fn choice_said(v: &Value) -> String {
    match (v.get("family").and_then(Value::as_str), v.get("type").and_then(Value::as_str)) {
        (Some(f), Some(t)) => format!("{f} : {t}"),
        _ => t("<None>").to_string(),
    }
}

/// A drop-down of a family type parameter's choices (T24): `<None>`, then each family it may pick with each of its types
/// (`Family::choices`), shown as `Family : Type`. The value picked, `{"family", "type"}` or null, if one other than `current`
/// was.
pub(crate) fn choice_combo(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    label: Option<&str>,
    current: &Value,
    choices: &[(String, String)],
) -> (egui::Response, Option<Value>) {
    let mut picked = None;
    let mut options = vec![Value::Null];
    options.extend(choices.iter().map(|(f, ty)| json!({"family": f, "type": ty})));
    let c = ComboBox::from_id_salt(salt).selected_text(choice_said(current)).width(ui.available_width()).truncate().show_ui(ui, |ui| {
        for o in &options {
            if ui.selectable_label(o == current, choice_said(o)).clicked() && o != current {
                picked = Some(o.clone());
            }
        }
    });
    // Named by its row's label; what it holds is its value, as a field's is.
    let shown = choice_said(current);
    let enabled = ui.is_enabled();
    c.response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.enabled = enabled;
        info.label = label.map(str::to_owned);
        info.current_text_value = Some(shown.clone());
        info
    });
    (c.response, picked)
}

/// [`combo`] as wide as its widest name (current or option) and no wider: for the Options Bar, where a full-width combo
/// would reach over the view and the panels beside it.
pub(crate) fn combo_narrow(ui: &mut Ui, salt: (Id, &str), label: UiId, current: &str, options: &[String]) -> Option<String> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let ink = ui.visuals().text_color();
    let widest = std::iter::once(current.to_string())
        .chain(options.iter().cloned())
        .map(|o| ui.painter().layout_no_wrap(o, font.clone(), ink).size().x)
        .fold(0.0_f32, f32::max);
    let width = (widest + 34.0).max(44.0);
    let mut picked = None;
    let c = ComboBox::from_id_salt(salt).selected_text(current).width(width).truncate().show_ui(ui, |ui| {
        ui.set_min_width(width);
        for o in options {
            if ui.selectable_label(o == current, o).clicked() && o != current {
                picked = Some(o.clone());
            }
        }
    });
    c.response.labelled_by(label);
    picked
}

/// [`combo`] of line styles: each row with a sample of the line its style draws (`linestyles::style_row`); `options` that
/// aren't a style (Invisible) have none.
fn style_combo(ui: &mut Ui, salt: (Id, &str), label: UiId, current: &str, options: &[String], model: &Model) -> Option<String> {
    let mut picked = None;
    let c = ComboBox::from_id_salt(salt).selected_text(current).width(ui.available_width()).truncate().show_ui(ui, |ui| {
        for o in options {
            if crate::linestyles::style_row(ui, model, model.line_styles.get(o), o == current, o) && o != current {
                picked = Some(o.clone());
            }
        }
    });
    c.response.labelled_by(label);
    picked
}

/// A button across a value cell, as wide as the drop-downs beside it, its text centred: Edit…, a view template's name.
pub(crate) fn wide_button(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add_sized([ui.available_width(), ui.spacing().interact_size.y], Button::new(text).truncate())
}

/// Whether `id` is a table on a sheet that is a graphic schedule.
fn is_graphic_table(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::Table(t)) if t.kind == bimcraft_core::table::TableKind::GraphicSchedule)
}

/// What the elements of `ids` that are of `category` are called together: components of one family category by it (Structural
/// Columns), of several as Components.
fn named_together(m: &Model, ids: &[Id], category: &'static str) -> &'static str {
    let mut named = ids
        .iter()
        .filter_map(|id| m.elements.get(id))
        .filter(|e| m.filed_category(e) == category)
        .map(|e| bimcraft_core::graphics::named_category(m, e));
    match named.next() {
        Some(first) if named.all(|n| n == first) => first,
        _ => category,
    }
}

/// Element `id` as a link, by its category and its id, a stair, a ramp or a railing by its mark or its type: whether it was
/// clicked, to select it.
pub(crate) fn link(ui: &mut Ui, model: &Model, id: Id) -> bool {
    let text = match model.elements.get(id) {
        Some(Element::Stair(_) | Element::Ramp(_) | Element::Railing(_)) => crate::guardcheck::named(model, id),
        _ => format!("{} {id}", lang::element_category(model, id, false)),
    };
    let r = ui.link(&text);
    // egui's selectable text gives the link's node a label's role: a link's again, for screen readers.
    r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &text));
    r.clicked()
}

/// A parameter group's header: a bar across the palette that folds the group, as Revit's do.
/// Whether it was clicked.
pub(crate) fn group_header(ui: &mut Ui, group: &str, open: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, group));
    let p = ui.painter();
    p.rect_filled(r, 0.0, if response.hovered() { pal().hover_fill } else { pal().bar });
    p.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, group, FontId::proportional(13.0), pal().text);
    // A chevron on the right, pointing down while the group is open.
    let c = pos2(r.right() - 12.0, r.center().y);
    let chevron =
        if open { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] } else { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] };
    p.add(Shape::line(chevron.iter().map(|d| c + *d).collect(), Stroke::new(1.5, pal().icon)));
    if response.has_focus() {
        p.rect_stroke(r, 0.0, crate::style::focus_ring(), StrokeKind::Inside);
    }
    response.clicked()
}

/// A group's rows under its header: names on the left and values on the right, half the palette each, as Revit's columns, so a
/// long name wraps rather than pushing its field past the palette's edge.
pub(crate) fn grid(ui: &mut Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut Ui)) {
    Frame::new().inner_margin(Margin { left: 8, right: 0, top: 2, bottom: 6 }).show(ui, |ui| {
        // Room left for the palette's scroll bar: one that comes would otherwise push the rows past the card.
        let half = (ui.available_width() - ui.spacing().item_spacing.x - ui.spacing().scroll.bar_width) / 2.0;
        Grid::new(id).num_columns(2).min_col_width(half).max_col_width(half).show(ui, add);
    });
}

/// The palette's Apply. Fields commit on Enter or when they lose the keyboard, which a click here does.
fn apply(ui: &mut Ui) {
    let _ = ui.button(t("Apply"));
}

/// What the palette shows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Subject {
    Element(Id),
    /// Several selected elements, all of a category.
    Elements(&'static str),
    /// Several selected elements of different categories: how many.
    Mixed(usize),
    /// The elements a tool places, of a category.
    New(&'static str),
    Plan(Id),
    CeilingPlan,
    View3D,
    Schedule,
}

/// A type's layer as typed: what it does, what it's made of, how thick, whether it's variable (a floor's or a roof's),
/// whether the framing members stand in it (a structure layer of a wall's, a floor's or a roof's), and the length its
/// thickness opened with, and which layer it is (its GUID, nil for a new one).
type LayerRow = (Function, String, String, bool, bool, OriginalLength, Guid);

/// The text a length field opened with and its unrounded value. Keep both: the project's display
/// may round, and parsing even precise text intentionally rounds newly typed input to a micron.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OriginalLength {
    text: String,
    value: f64,
    pub(crate) edited: bool,
}

impl OriginalLength {
    pub(crate) fn new(m: &Model, value: f64) -> Self {
        Self { text: m.field(value), value, edited: false }
    }

    /// The value itself, while its text is as it was shown.
    fn untouched(&self, typed: &str) -> Option<f64> {
        (!self.edited && typed == self.text).then_some(self.value)
    }

    pub(crate) fn parse(&self, units: Units, typed: &str) -> Option<f64> {
        self.untouched(typed).or_else(|| units.parse(typed))
    }
}

/// The categories whose types have layers: a wall's from its exterior in, the others' from the top down.
const LAYERED: [&str; 7] = ["wall", "floor", "hardscape", "roof", "ceiling", "ramp", "toposolid"];

/// The categories whose elements are of one material and cut others by its priority.
const WHOLE: [&str; 5] = ["column", "structuralcolumn", "footing", "stripfooting", "beam"];

/// What a layer does, as the layer editor names it.
const FUNCTIONS: [(Function, &str); 5] = [
    (Function::Structure, msg!("Structure")),
    (Function::Substrate, msg!("Substrate")),
    (Function::Thermal, msg!("Thermal")),
    (Function::Membrane, msg!("Membrane")),
    (Function::Finish, msg!("Finish")),
];

fn function_name(f: Function) -> &'static str {
    FUNCTIONS.iter().find(|(g, _)| *g == f).map_or("Structure", |(_, n)| n)
}

/// A staged type parameter: group, field, label, text, and original length (unused for angles).
pub(crate) type TypeField = (&'static str, &'static str, &'static str, String, OriginalLength);

/// A type's value of one of the project's type parameters, as typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TypeValue {
    name: String,
    kind: ParameterKind,
    /// The key table a pick picks from.
    table: Option<String>,
    group: String,
    read_only: bool,
    was: String,
    typed: String,
}

/// The palette's groups for what a family's parameter holds, by the names [`BimApp::component_parameters`] lists.
/// A parameter's value as the palette and Type Properties show it.
fn value_shown(kind: ParameterKind, v: &Value, f: &Format) -> String {
    match kind {
        ParameterKind::YesNo if v.as_bool().unwrap_or(false) => t("Yes").to_string(),
        ParameterKind::YesNo => t("No").to_string(),
        ParameterKind::Length => shown(Length, v, f),
        ParameterKind::Area => area_shown(v, f),
        ParameterKind::Volume => shown(VolumeShown, v, f),
        ParameterKind::Angle => shown(Angle, v, f),
        // Its picture's name, which `photos::told` puts in its place.
        ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => shown(Text, v, f),
        ParameterKind::Number | ParameterKind::Integer => shown(Number, v, f),
    }
}

/// The project's type parameters for types of `category`, with what the type `guid` holds of each.
fn type_values(m: &Model, category: &str, guid: Option<Guid>, show_units: bool) -> Vec<TypeValue> {
    let f = Format::of(m, show_units);
    // The type mark, the maker and the rest every project has stand there before any type has one.
    let given: Vec<(String, ProjectParameter)> =
        bimcraft_core::type_mark::unset_of(m, category).map(|g| (g.name.to_string(), g.parameter(m))).collect();
    let mut values: Vec<TypeValue> = m
        .parameters
        .iter()
        .chain(given.iter().map(|(n, p)| (n, p)))
        .filter(|(_, p)| p.scope == Scope::Type && p.categories.iter().any(|c| c == category))
        .map(|(n, p)| {
            let v = photos::told(m, guid.and_then(|g| p.type_values.get(&g)).cloned().unwrap_or(Value::Null));
            let typed = match p.kind {
                ParameterKind::YesNo => (if v.as_bool().unwrap_or(false) { "1" } else { "0" }).to_string(),
                ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => shown(Text, &v, &f),
                _ => value_shown(p.kind, &v, &f),
            };
            TypeValue {
                name: n.clone(),
                kind: p.kind,
                table: p.table.clone(),
                group: p.group.as_ref().map(|u| u.label().to_string()).unwrap_or_default(),
                read_only: p.read_only,
                was: typed.clone(),
                typed,
            }
        })
        .collect();
    values.sort_by_key(|v| in_place(m, &v.name));
    values
}

/// Where parameter `name` stands under its heading: those every project has first, in their order, so a row stays where it is
/// when it gets its first value; the project's own after them, by name.
fn in_place(m: &Model, name: &str) -> usize {
    bimcraft_core::type_mark::place(m, name).unwrap_or(usize::MAX)
}

/// A field in Schedule Properties' lists: one a key table gives says so after it, weak ("from Use"), and the pick says "key".
pub(crate) fn field_label(ui: &mut Ui, m: &Model, cat: &str, on: bool, name: &str) -> egui::Response {
    let picks = m.parameters.get(name).is_some_and(|p| p.table.is_some());
    let from = if picks { Some(t("key").to_string()) } else { core_key_tables::look(m, cat, name).map(|l| tf("from {}", &[l.pick])) };
    let Some(from) = from else { return ui.selectable_label(on, crate::schedfields::named(name)) };
    let r = ui.add(Button::selectable(on, (name, RichText::new(format!("· {from}")).color(pal().muted))));
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    r
}

/// The rows of a Type Properties table for `values`, each under its group, or Project Parameters.
fn type_value_rows(tb: &mut typeprops::Table, values: &mut [TypeValue], m: &Model, f: &Format) {
    let mut groups: Vec<String> = values.iter().map(|v| v.group.clone()).collect();
    groups.sort();
    groups.dedup();
    for g in groups {
        tb.group(if g.is_empty() { "Project Parameters" } else { g.as_str() });
        for v in values.iter_mut().filter(|v| v.group == g) {
            // The app's own words; a parameter the project named keeps its name.
            let label = if bimcraft_core::type_mark::is_given(m, &v.name) { t(&v.name).to_string() } else { v.name.clone() };
            if let Some(table) = v.table.clone() {
                let now = Some(v.typed.clone()).filter(|k| !k.is_empty());
                if v.read_only {
                    tb.shown(&v.name, &v.typed);
                } else {
                    let name = v.name.clone();
                    let list = |ui: &mut Ui, _| key_tables::pick_list(ui, &name, m, &table, now.as_deref(), false, false, &name);
                    match tb.row(&name, list).flatten() {
                        Some(key_tables::Picked::Nothing) => v.typed.clear(),
                        Some(key_tables::Picked::Key(k)) => v.typed = k,
                        Some(key_tables::Picked::EditTable) | None => {}
                    }
                }
                for (name, says) in key_tables::row_said(m, &table, now.as_deref()) {
                    tb.shown(&format!("    {name}"), &says);
                }
                continue;
            }
            match v.kind {
                _ if v.read_only && v.kind == ParameterKind::YesNo => tb.shown(&label, t(if v.typed == "1" { "Yes" } else { "No" })),
                _ if v.read_only => tb.shown(&label, &v.typed),
                ParameterKind::YesNo => {
                    let mut on = v.typed == "1";
                    tb.check(&label, &mut on);
                    v.typed = (if on { "1" } else { "0" }).to_string();
                }
                ParameterKind::Length => tb.text(&label, &mut v.typed, if f.show_units { f.units.name() } else { "" }),
                ParameterKind::Area => tb.text(&label, &mut v.typed, if f.show_units { f.display.area(f.units, 0.0).1 } else { "" }),
                ParameterKind::Volume => tb.text(&label, &mut v.typed, if f.show_units { f.display.volume(f.units, 0.0).1 } else { "" }),
                ParameterKind::Angle => tb.text(&label, &mut v.typed, if f.show_units { "°" } else { "" }),
                _ => tb.text(&label, &mut v.typed, ""),
            }
        }
    }
}

/// A value of a parameter of `kind` as a field shows it to be typed over.
pub(crate) fn parameter_text(kind: ParameterKind, v: &Value, m: &Model, show_units: bool) -> String {
    let f = Format::of(m, show_units);
    match kind {
        ParameterKind::YesNo => (if v.as_bool().unwrap_or(false) { "1" } else { "0" }).to_string(),
        ParameterKind::Area => area_shown(v, &f),
        ParameterKind::Volume => shown(VolumeShown, v, &f),
        ParameterKind::Angle => shown(Angle, v, &f),
        ParameterKind::Length => shown(Length, v, &f),
        ParameterKind::Text | ParameterKind::Key => shown(Text, v, &f),
        ParameterKind::Image => shown(Text, &photos::told(m, v.clone()), &f),
        ParameterKind::Number | ParameterKind::Integer => shown(Number, v, &f),
    }
}

/// What is typed for a parameter of `kind` as its value: nothing typed, none. Or why it isn't one.
pub(crate) fn parameter_value(kind: ParameterKind, typed: &str, units: Units) -> Result<Value, String> {
    match kind {
        _ if typed.trim().is_empty() => Ok(Value::Null),
        ParameterKind::YesNo => Ok(json!(typed == "1")),
        ParameterKind::Area => area_parsed(typed, units),
        ParameterKind::Volume => volume_parsed(typed, units),
        ParameterKind::Angle => angle_parsed(typed),
        ParameterKind::Length => parse(Length, typed, units),
        ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => Ok(json!(typed)),
        ParameterKind::Number | ParameterKind::Integer => parse(Number, typed, units),
    }
}

/// What `type_parameter` takes for the values changed: emptied, a value is taken away. Or why one isn't what it holds.
fn type_value_changes(values: &[TypeValue], units: Units) -> Result<serde_json::Map<String, Value>, String> {
    let mut out = serde_json::Map::new();
    for v in values.iter().filter(|v| v.typed != v.was && !v.read_only) {
        let value = match v.kind {
            _ if v.typed.trim().is_empty() => Value::Null,
            ParameterKind::YesNo => json!(v.typed == "1"),
            ParameterKind::Area => area_parsed(&v.typed, units).map_err(|e| format!("{}: {e}", v.name))?,
            ParameterKind::Volume => volume_parsed(&v.typed, units).map_err(|e| format!("{}: {e}", v.name))?,
            ParameterKind::Angle => angle_parsed(&v.typed).map_err(|e| format!("{}: {e}", v.name))?,
            ParameterKind::Length => parse(Length, &v.typed, units).map_err(|e| format!("{}: {e}", v.name))?,
            ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => json!(v.typed),
            _ => parse(Number, &v.typed, units).map_err(|e| format!("{}: {e}", v.name))?,
        };
        out.insert(v.name.clone(), value);
    }
    Ok(out)
}

impl BimApp {
    /// Commands a Type Properties dialog runs together: one undo step. Whether they were done; why not in `error`.
    fn run_type_commands(&mut self, commands: Vec<(&'static str, Value)>, error: &mut Option<String>) -> bool {
        self.run_type_commands_for(commands, None, error)
    }

    /// The same, with `assign` after them, which gives the elements the dialog was opened for its type: in the same undo step,
    /// so on an error the dialog still has everything to do.
    fn run_type_commands_for(
        &mut self,
        mut commands: Vec<(&'static str, Value)>,
        assign: Option<Value>,
        error: &mut Option<String>,
    ) -> bool {
        commands.extend(assign.clone().map(|p| ("modify", p)));
        if let [(id, p)] = commands.as_slice() {
            return self.run_for_type(id, p.clone(), error);
        }
        // Through the funnel, so a guest's change goes to the host as one undo step there too.
        match self.exec_batch("Type Properties", &commands) {
            Ok(_) => {
                self.status = Status::default();
                *error = None;
                true
            }
            Err(e) => {
                // A change that would break a group: the window asks what to do, as for a command alone. Only giving the
                // elements the type can; a type's own change doesn't.
                if let Some(p) = &assign {
                    self.conflict_refused("modify", p, &e);
                }
                self.status = Status { text: e.clone(), error: true, folders: Vec::new() };
                *error = Some(e);
                false
            }
        }
    }
}

/// The Type Properties dialog: a type of a category, and its parameters as typed; a layered
/// type's layers, too.
pub(crate) struct TypeDialog {
    pub(crate) category: &'static str,
    name: String,
    /// Whether the user's setting shows units in values when this dialog was opened.
    show_units: bool,
    /// The elements that were on the type when the dialog opened; OK puts them on the type shown.
    elements: Vec<Id>,
    fields: Vec<TypeField>,
    /// A corner mullion type's Auto Rotation; none for the rest.
    auto_rotation: Option<bool>,
    /// A curb type's section shape, as `type` names it; none for the rest.
    curb_shape: Option<&'static str>,
    /// A mullion type's Profile, as picked and as it was: none for the rectangle (Revit's Default), else
    /// one of the project's profiles ([`crate::profile_pick::Profiles`]). None for the rest.
    pub(crate) mullion_profile: Option<(Option<Choice>, Option<Choice>)>,
    /// A mullion type's Position (Revit's), as picked and as it was. None for the rest.
    pub(crate) mullion_position: Option<(MullionPosition, MullionPosition)>,
    /// A pipe's, a duct's, a tray's or a conduit's type: its system and its insulation.
    pub(crate) routed: Option<RoutedRows>,
    /// A new name being typed, for a duplicate or a rename.
    naming: Naming,
    /// What stopped OK, Apply, Duplicate or Rename.
    pub(crate) error: Option<String>,
    /// A layered type's layers, exterior or top first, as typed, and as they were: changed, they
    /// make it.
    layers: Vec<LayerRow>,
    layers_were: Vec<LayerRow>,
    /// A run type's section: whether it is round (then it has a diameter and no depth) and what it is made of ("" for nothing).
    /// A curtain panel's or a mullion's too, which is never round.
    shape: Option<(bool, String)>,
    /// A fascia type's or a gutter type's profile, one of the project's profiles, none until one is picked (Revit's Fascia or
    /// Gutter type's Profile); its material is `shape`'s.
    pub(crate) fascia_profile: Option<Option<Choice>>,
    /// A room type's own: its rooms' floor and ceiling, and their colour on plans.
    pub(crate) room: Option<RoomRows>,
    /// A truss type's own: its layout and its sections.
    pub(crate) truss: Option<crate::truss_ui::TrussRows>,
    /// A framing type's own: its spacing, plates, openings, joins, material and stock.
    pub(crate) framing: Option<FramingRows>,
    /// A wall's, floor's or roof's framing type, as picked and as it was ("" for none): every element of the type is framed
    /// with it.
    pub(crate) wall_framing: Option<(String, String)>,
    /// A sheet type's title block, "Family: Type", as picked and as it was ("" for none): every sheet of the type has it.
    pub(crate) title_block: Option<(String, String)>,
    /// A framing type's dialog opened from a wall type's Framing: that wall type, which OK frames with the type shown.
    pub(crate) framing_for: Option<(&'static str, String)>,
    /// A Framing System type's own: the beams it lays, or the one Framing Rule it follows.
    pub(crate) system: Option<SystemRows>,
    /// A dialog opened from this one (a beam type or a Framing Rule, from its Framing System type): this one, to return to when it
    /// closes.
    pub(crate) back: Option<Box<TypeDialog>>,
    /// The type's values of the project's type parameters, as typed.
    project: Vec<TypeValue>,
    /// A stair type's rules and how its stairs show in plan.
    stair: Option<crate::stairtype::StairDraft>,
    /// A ramp type's structure and how plans draw it.
    ramp: Option<crate::stairtype::RampDraft>,
    /// A creeper type's own: its plant and its leaves.
    pub(crate) creeper: Option<crate::site::creeper::CreeperRows>,
    /// A curtain wall type's pattern and how thick that makes it: it has no fields or layers to type.
    curtain: Option<(bimcraft_core::curtain::CurtainLayout, f64)>,
    /// A column's or a beam's type: its kind, its segments and their sections, or its family.
    pub(crate) member: Option<crate::membertype::MemberRows>,
    /// A railing type as it is: its parts are made in Edit Railing, so it has no fields; a duplicate copies them.
    railing: Option<bimcraft_core::model::RailingType>,
    /// Its connection, straight sections and plan display, as typed.
    railing_rows: Option<crate::railingtype::RailingRows>,
}

/// A routed run type's system ("" for none) and its insulation, as picked and typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RoutedRows {
    pub(crate) system: String,
    system_was: String,
    /// None, and the systems the project's codes define for the carrier.
    systems: Vec<String>,
    /// How thick its insulation is, as typed, and what it is made of; none where the carrier takes none.
    pub(crate) insulation: Option<(String, String)>,
    insulation_was: Option<(String, String)>,
}

impl RoutedRows {
    fn new(m: &Model, category: &str, name: &str, show_units: bool) -> Option<RoutedRows> {
        let carrier = bimcraft_core::routing::Carrier::of(category)?;
        let t = m.types.runs.get(category)?.get(name)?;
        let systems = std::iter::once(String::new()).chain(m.systems(carrier).keys().cloned()).collect();
        let insulation = bimcraft_core::routing::Insulation::takes(category).then(|| {
            let i = t.insulation.clone();
            let thick = m.length(i.as_ref().map_or(0.0, |i| i.thickness));
            let thick = if has_length_unit(&thick) { thick } else { with_unit(thick, m.units.name(), show_units) };
            (thick, i.map(|i| i.material).unwrap_or_default())
        });
        Some(RoutedRows {
            system: t.system.clone(),
            system_was: t.system.clone(),
            systems,
            insulation: insulation.clone(),
            insulation_was: insulation,
        })
    }

    /// What has changed, into the `type` command's parameters.
    fn params(&self, p: &mut Value, units: bimcraft_core::units::Units) -> Result<(), String> {
        if self.system != self.system_was {
            p["system"] = if self.system.is_empty() { Value::Null } else { json!(self.system) };
        }
        if self.insulation != self.insulation_was
            && let Some((typed, material)) = &self.insulation
        {
            let thickness = if typed.trim().is_empty() { Some(0.0) } else { units.parse(typed) };
            let thickness = thickness.ok_or_else(|| tf("{}: `{}` is not a length", &[t(INSULATION_THICKNESS), typed]))?;
            p["insulation"] = if thickness == 0.0 { Value::Null } else { json!({"thickness": thickness, "material": material}) };
        }
        Ok(())
    }
}

/// A room type's parameters, as picked and typed: the floor type and the ceiling type its rooms have of their own ("" for
/// none) and how far from the room's level each is, and the colour its rooms are filled with on plans, while `fill` is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RoomRows {
    pub(crate) floor: String,
    pub(crate) floor_offset: String,
    pub(crate) ceiling: String,
    pub(crate) ceiling_offset: String,
    pub(crate) fill: bool,
    pub(crate) colour: [u8; 3],
    original_offsets: [OriginalLength; 2],
}

/// The colours a room type's fill is picked from, beside any other.
const SWATCHES: [(&str, [u8; 3]); 5] = [
    (msg!("Sand"), [239, 227, 200]),
    (msg!("Sage"), [214, 229, 210]),
    (msg!("Sky"), [211, 227, 244]),
    (msg!("Rose"), [241, 217, 214]),
    (msg!("Lilac"), [226, 218, 240]),
];

impl RoomRows {
    fn new(m: &Model, name: &str) -> RoomRows {
        let t = m.types.room.get(name).cloned().unwrap_or_default();
        RoomRows {
            floor: t.floor.unwrap_or_default(),
            floor_offset: m.field(t.floor_offset),
            ceiling: t.ceiling.unwrap_or_default(),
            ceiling_offset: m.field(t.ceiling_offset),
            fill: t.colour.is_some(),
            colour: t.colour.unwrap_or(SWATCHES[0].1),
            original_offsets: [OriginalLength::new(m, t.floor_offset), OriginalLength::new(m, t.ceiling_offset)],
        }
    }

    /// Its rows in the table, under `group`: the finishes its rooms have, or how they look on plans.
    fn rows(&mut self, tb: &mut typeprops::Table, group: &str, m: &Model) {
        let none = t("None").to_string();
        if group == ROOM_FINISHES {
            let parts = [
                (msg!("Floor"), msg!("Floor Offset"), "floor", &mut self.floor, &mut self.floor_offset),
                (msg!("Ceiling"), msg!("Ceiling Height"), "ceiling", &mut self.ceiling, &mut self.ceiling_offset),
            ];
            for ((label, offset, category, of, typed), original) in parts.into_iter().zip(&mut self.original_offsets) {
                let options: Vec<String> =
                    std::iter::once(none.clone()).chain(m.type_names(category).into_iter().map(String::from)).collect();
                let mut shown = if of.is_empty() { none.clone() } else { of.clone() };
                tb.pick(t(label), &mut shown, &options);
                *of = if shown == none { String::new() } else { shown };
                // No floor, no offset to give it.
                if !of.is_empty() {
                    original.edited |= tb.text_changed(t(offset), typed, m.units.name(), "");
                }
            }
        } else if group == GRAPHICS {
            tb.check(t("Colour on plans"), &mut self.fill);
            let (fill, colour) = (&mut self.fill, &mut self.colour);
            tb.row(t("Colour"), |ui, l| {
                for (label, c) in SWATCHES {
                    let (rect, r) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click());
                    let on = *fill && *colour == c;
                    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, t(label)));
                    let edge = if on { Stroke::new(2.0, pal().accent_ink) } else { Stroke::new(1.0, pal().border) };
                    ui.painter().rect(rect, 4.0, egui::Color32::from_rgb(c[0], c[1], c[2]), edge, StrokeKind::Inside);
                    if r.on_hover_text(t(label)).clicked() {
                        (*fill, *colour) = (true, c);
                    }
                }
                if crate::colour::srgb(ui, colour).on_hover_text(t("Another colour")).labelled_by(l).changed() {
                    *fill = true;
                }
            });
        }
    }

    /// What the `type` command is given for them, or why an offset isn't a length.
    fn params(&self, p: &mut Value, units: Units) -> Result<(), String> {
        for ((key, of, offset, label, typed), original) in [
            ("floor", &self.floor, "floor_offset", msg!("Floor Offset"), &self.floor_offset),
            ("ceiling", &self.ceiling, "ceiling_offset", msg!("Ceiling Height"), &self.ceiling_offset),
        ]
        .into_iter()
        .zip(&self.original_offsets)
        {
            p[key] = if of.is_empty() { Value::Null } else { json!(of) };
            if !of.is_empty() {
                p[offset] = json!(original.parse(units, typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))?);
            }
        }
        p["colour"] = if self.fill { json!(self.colour) } else { Value::Null };
        Ok(())
    }
}

/// The groups a framing type's parameters are under where it frames `on`, in order: the settings that build that, and no other's.
fn framing_groups(on: On) -> &'static [&'static str] {
    match on {
        On::Walls => &["Construction", "Walls", msg!("Wall Openings"), msg!("Wall Joins"), "Materials and Finishes", "Sections", "Other"],
        On::Floors => &["Construction", msg!("Floors"), "Materials and Finishes", "Sections", "Other"],
        On::Roofs => &["Construction", msg!("Roofs"), "Materials and Finishes", "Sections", "Other"],
        On::Contours => &["Construction", "Materials and Finishes", "Sections"],
    }
}

/// The group of the settings floors and roofs share, which each lists among its own.
const FLOORS_AND_ROOFS: &str = "Floors and Roofs";

/// Whether a field under `field`'s group is listed under group `shown`.
fn framing_group(field: &str, shown: &str) -> bool {
    field == shown || (field == FLOORS_AND_ROOFS && matches!(shown, "Floors" | "Roofs"))
}

/// What a framing type's field holds, as typed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Typed {
    Length,
    /// A whole number of pieces.
    Count,
    /// Lengths parted by commas, or none.
    Lengths,
    /// A word or two as a framing plan writes them (a size, a species, a grade), or none.
    Text,
}

/// A framing type's typed fields: its group, its key, which of the key's pair it is (none for the key itself), its label and
/// what it holds.
const FRAMING_FIELDS: [(&str, &str, Option<usize>, &str, Typed); 20] = [
    // A wall's studs, a floor's joists and a roof's rafters alike.
    ("Construction", "spacing", None, msg!("Spacing"), Typed::Length),
    ("Construction", "thickness", None, msg!("Thickness"), Typed::Length),
    ("Construction", "depth", None, msg!("Depth"), Typed::Length),
    // What a framing plan calls the members, and their wood: text the engineer gives.
    ("Construction", "size", None, msg!("Size"), Typed::Text),
    ("Materials and Finishes", "species", None, msg!("Species"), Typed::Text),
    ("Materials and Finishes", "grade", None, msg!("Grade"), Typed::Text),
    ("Walls", "bottom_plates", None, msg!("Bottom Plates"), Typed::Count),
    ("Walls", "top_plates", None, msg!("Top Plates"), Typed::Count),
    ("Walls", "blocking", None, msg!("Blocking Heights"), Typed::Lengths),
    ("Wall Openings", "kings", None, msg!("Kings"), Typed::Count),
    ("Wall Openings", "jacks", None, msg!("Jacks"), Typed::Count),
    ("Wall Openings", "sill_plates", None, msg!("Sill Plates"), Typed::Count),
    ("Wall Openings", "window_rough", Some(0), msg!("Window Rough Opening: Added Width"), Typed::Length),
    ("Wall Openings", "window_rough", Some(1), msg!("Window Rough Opening: Added Height"), Typed::Length),
    ("Wall Openings", "door_rough", Some(0), msg!("Door Rough Opening: Added Width"), Typed::Length),
    ("Wall Openings", "door_rough", Some(1), msg!("Door Rough Opening: Added Height"), Typed::Length),
    (FLOORS_AND_ROOFS, "lap", None, msg!("Lap at Supports"), Typed::Length),
    (FLOORS_AND_ROOFS, "bridging", None, msg!("Bridging Spacing"), Typed::Length),
    (FLOORS_AND_ROOFS, "trimmers", None, msg!("Trimmer and Header Plies"), Typed::Count),
    ("Other", "stock", None, msg!("Stock Lengths"), Typed::Lengths),
];

/// A framing type's yes-or-no fields: its group, its key and its label.
const FRAMING_FLAGS: [(&str, &str, &str); 3] = [
    (FLOORS_AND_ROOFS, "rim", msg!("Rim Joists and Eave Boards")),
    ("Floors", "under_partitions", msg!("Joists Under Partitions")),
    ("Roofs", "ridge", msg!("Ridge Board")),
];

/// How wide a framing type's picture, or a Framing System type's, is in its Type Properties, beside the list.
const FRAMING_PICTURE: f32 = 340.0;

/// A framing type's choices: its key, its group, its label, and each value with its label.
type FramingChoice = (&'static str, &'static str, &'static str, &'static [(&'static str, &'static str)]);
const FRAMING_CHOICES: [FramingChoice; 3] = [
    ("layout", "Construction", msg!("Layout"), &[("start", "Start"), ("end", "End"), ("centre", "Centre")]),
    ("corner", "Wall Joins", msg!("Corner"), &[("three_stud", msg!("Three Studs")), ("two_stud", msg!("Two Studs")), ("none", "None")]),
    ("tee", "Wall Joins", msg!("Tee Junction"), &[("studs", msg!("Backing Studs")), ("none", "None")]),
];

/// A framing type's parameters, as typed and picked, its headers among them: what the dialog doesn't change goes back as it
/// was, and a number is read back only once it is typed over, so a spacing of 406.4 shown as 406 stays 406.4. Beside them, its
/// picture (`framing_diagram`): the member picked there lights the rows that build it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FramingRows {
    was: Value,
    /// What the dialog shows it framing, by its tabs: the settings and the picture of walls, of floors or of roofs.
    pub(crate) on: On,
    /// `FRAMING_FIELDS` as shown, and as typed.
    shown: Vec<String>,
    typed: Vec<String>,
    /// `FRAMING_CHOICES`' values, by their keys.
    picked: Vec<String>,
    /// `FRAMING_FLAGS`' values.
    flags: Vec<bool>,
    /// Its members' material, "" for their structure layer's.
    material: String,
    /// Its headers as typed: the widest rough opening each spans ("" for any), its depth, its plies, and whether it lies flat;
    /// and as shown.
    headers: Vec<HeaderRow>,
    headers_shown: Vec<HeaderRow>,
    /// The section each role's members take, as typed.
    sections: Vec<SectionRow>,
    /// The member picked in its picture, and whether the list is yet to scroll to its rows.
    pub(crate) part: Option<crate::framing_diagram::Part>,
    pub(crate) seek: bool,
}

/// A header as typed: up to (blank, any), depth, plies, flat, and what a plan calls it (blank, its section as sawn).
type HeaderRow = (String, String, String, bool, String);

impl FramingRows {
    fn new(m: &Model, name: &str, on: On) -> FramingRows {
        let was = json!(m.types.framing.get(name).cloned().unwrap_or_default());
        let units = m.units;
        let shown: Vec<String> = FRAMING_FIELDS
            .iter()
            .map(|(_, key, at, _, kind)| {
                let v = at.map_or(&was[*key], |i| &was[*key][i]);
                match kind {
                    Typed::Length => v.as_f64().map_or_else(String::new, |x| units.length(x)),
                    Typed::Count => v.as_u64().map_or_else(String::new, |n| n.to_string()),
                    Typed::Text => v.as_str().unwrap_or_default().to_string(),
                    Typed::Lengths => {
                        v.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|x| units.length(x)).collect::<Vec<_>>().join(", ")
                    }
                }
            })
            .collect();
        let picked = FRAMING_CHOICES.iter().map(|(key, ..)| was[*key].as_str().unwrap_or_default().to_string()).collect();
        let flags = FRAMING_FLAGS.iter().map(|(_, key, _)| was[*key].as_bool().unwrap_or_default()).collect();
        let material = was["material"].as_str().unwrap_or_default().to_string();
        let headers: Vec<HeaderRow> = was["headers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|h| {
                (
                    h["up_to"].as_f64().map_or_else(String::new, |x| units.length(x)),
                    h["depth"].as_f64().map_or_else(String::new, |x| units.length(x)),
                    h["plies"].as_u64().unwrap_or(1).to_string(),
                    h["flat"].as_bool().unwrap_or(false),
                    h["size"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let sections = was["sections"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(role, s)| {
                Some(SectionRow {
                    role: role.clone(),
                    width: m.field(s["width"].as_f64()?),
                    depth: m.field(s["depth"].as_f64()?),
                    plies: s["plies"].as_u64().unwrap_or(1).to_string(),
                    plies_axis: s["plies_axis"].as_str().unwrap_or("width").to_string(),
                    material: s["material"].as_str().unwrap_or_default().to_string(),
                    density: s["density"].as_f64().map_or_else(String::new, |d| d.to_string()),
                })
            })
            .collect();
        FramingRows {
            on,
            typed: shown.clone(),
            shown,
            picked,
            flags,
            material,
            headers_shown: headers.clone(),
            headers,
            sections,
            part: None,
            seek: false,
            was,
        }
    }

    /// Walls, Floors and Roofs, over the list: what the settings and the picture under them are for.
    fn tabs(&mut self, ui: &mut Ui) {
        if self.on == On::Contours {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(t(msg!("Settings for:"))).color(pal().muted));
            for (on, name) in On::TABS {
                if ui.selectable_label(self.on == on, t(name)).clicked() && self.on != on {
                    (self.on, self.part) = (on, None);
                }
            }
        });
    }

    /// The labels of the rows the member picked in the picture is built by, as the list shows them.
    pub(crate) fn lit(&self) -> Vec<String> {
        self.part.map_or_else(Vec::new, |p| p.rows().iter().map(|l| t(l).to_string()).collect())
    }

    /// Its rows under `group`.
    fn rows(&mut self, tb: &mut typeprops::Table, group: &str, materials: &[String], units: Units) {
        for ((g, key, _, label, kind), typed) in FRAMING_FIELDS.iter().zip(&mut self.typed) {
            if framing_group(g, group) && self.on.takes(key) {
                tb.text(t(label), typed, if matches!(kind, Typed::Count | Typed::Text) { "" } else { units.name() });
            }
        }
        for ((_, g, label, values), picked) in FRAMING_CHOICES.iter().zip(&mut self.picked) {
            if *g != group {
                continue;
            }
            let options: Vec<String> = values.iter().map(|(_, n)| t(n).to_string()).collect();
            let mut shown = values.iter().find(|(k, _)| k == picked).or(values.first()).map_or("", |(_, n)| t(n)).to_string();
            tb.pick(t(label), &mut shown, &options);
            if let Some((k, _)) = values.iter().find(|(_, n)| t(n) == shown) {
                *picked = k.to_string();
            }
        }
        for ((g, _, label), on) in FRAMING_FLAGS.iter().zip(&mut self.flags) {
            if framing_group(g, group) {
                tb.check(t(label), on);
            }
        }
        if group == "Sections" {
            let (sections, on) = (&mut self.sections, self.on);
            tb.full(|ui| sections_editor(ui, sections, materials, on));
        }
        if group == "Wall Openings" {
            let lit = self.part == Some(crate::framing_diagram::Part::Header);
            let seek = lit && std::mem::take(&mut self.seek);
            let rows = &mut self.headers;
            tb.full(|ui| {
                let frame = egui::Frame::new().inner_margin(4).corner_radius(3);
                let frame = if lit { frame.fill(pal().accent.gamma_multiply(0.22)) } else { frame };
                let r = frame.show(ui, |ui| header_editor(ui, rows, units)).response;
                if seek {
                    ui.scroll_to_rect(r.rect, Some(egui::Align::Center));
                }
            });
        }
        if group == "Materials and Finishes" {
            let layer = t("By Structure Layer").to_string();
            let options: Vec<String> = std::iter::once(layer.clone()).chain(materials.iter().cloned()).collect();
            let mut shown = if self.material.is_empty() { layer.clone() } else { self.material.clone() };
            tb.pick(t("Material"), &mut shown, &options);
            self.material = if shown == layer { String::new() } else { shown };
        }
    }

    /// The type as the `type` command takes it, every field of it, or why what was typed isn't a number.
    /// The type as typed so far, for its picture: as it was where something typed isn't one yet.
    fn current(&self, units: Units) -> bimcraft_core::framing::FramingType {
        let mut p = json!({});
        let typed = self.params(&mut p, units).ok().and_then(|_| serde_json::from_value(p).ok());
        typed.or_else(|| serde_json::from_value(self.was.clone()).ok()).unwrap_or_default()
    }

    fn params(&self, p: &mut Value, units: Units) -> Result<(), String> {
        let mut v = self.was.clone();
        for ((_, key, at, label, kind), (typed, shown)) in FRAMING_FIELDS.iter().zip(self.typed.iter().zip(&self.shown)) {
            if typed == shown {
                continue;
            }
            let length = |s: &str| units.parse(s).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), s.trim()]));
            let value = match kind {
                Typed::Length => json!(length(typed)?),
                Typed::Count => {
                    json!(typed.trim().parse::<u32>().map_err(|_| tf("{}: `{}` is not a whole number", &[t(label), typed.trim()]))?)
                }
                Typed::Text if typed.trim().is_empty() => Value::Null,
                Typed::Text => json!(typed.trim()),
                Typed::Lengths if typed.trim().is_empty() => json!([]),
                Typed::Lengths => json!(typed.split(',').map(length).collect::<Result<Vec<_>, _>>()?),
            };
            match at {
                Some(i) => {
                    if let Some(slot) = v.get_mut(*key).and_then(|pair| pair.get_mut(*i)) {
                        *slot = value;
                    }
                }
                None => v[*key] = value,
            }
        }
        for ((key, ..), picked) in FRAMING_CHOICES.iter().zip(&self.picked) {
            v[*key] = json!(picked);
        }
        for ((_, key, _), on) in FRAMING_FLAGS.iter().zip(&self.flags) {
            v[*key] = json!(on);
        }
        v["material"] = if self.material.is_empty() { Value::Null } else { json!(self.material) };
        if self.headers != self.headers_shown {
            let length = |label: &str, s: &str| units.parse(s).ok_or_else(|| tf("{}: `{}` is not a length", &[label, s.trim()]));
            let headers = self
                .headers
                .iter()
                .map(|(up_to, depth, plies, flat, size)| {
                    let mut h = json!({"depth": length(t("Header Depth"), depth)?, "flat": flat});
                    h["plies"] =
                        json!(plies.trim().parse::<u32>().map_err(|_| tf("{}: `{}` is not a whole number", &[t("Plies"), plies.trim()]))?);
                    if !up_to.trim().is_empty() {
                        h["up_to"] = json!(length(t("Up To"), up_to)?);
                    }
                    if !size.trim().is_empty() {
                        h["size"] = json!(size.trim());
                    }
                    Ok(h)
                })
                .collect::<Result<Vec<Value>, String>>()?;
            v["headers"] = json!(headers);
        }
        v["sections"] = sections_params(&self.sections, units)?;
        for (k, val) in v.as_object().into_iter().flatten() {
            p[k] = val.clone();
        }
        Ok(())
    }
}

/// One role's section in a Framing Rule, as typed.
#[derive(Clone, Debug, PartialEq)]
struct SectionRow {
    role: String,
    width: String,
    depth: String,
    plies: String,
    plies_axis: String,
    material: String,
    density: String,
}

/// The section each role's members take, row by row, the roles of what the dialog shows it framing (`on`): a Framing Rule's own
/// sections.
fn sections_editor(ui: &mut Ui, sections: &mut Vec<SectionRow>, materials: &[String], on: On) {
    ui.label(RichText::new(t("The section each role's members take, by role.")).weak());
    let mut remove = None;
    let here = |role: &str| on.roles().iter().any(|r| r.name() == role);
    Grid::new("framing-sections").num_columns(8).striped(true).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        for h in [msg!("Role"), msg!("Width"), msg!("Depth"), msg!("Plies"), msg!("Plies Axis"), msg!("Material"), msg!("Density"), ""] {
            ui.label(RichText::new(t(h)).small().strong());
        }
        ui.end_row();
        for (i, row) in sections.iter_mut().enumerate().filter(|(_, row)| here(&row.role)) {
            ComboBox::from_id_salt(("framing-section-role", i)).selected_text(&row.role).width(100.0).show_ui(ui, |ui| {
                for role in on.roles() {
                    ui.selectable_value(&mut row.role, role.name().to_string(), role.name());
                }
            });
            for value in [&mut row.width, &mut row.depth, &mut row.plies] {
                ui.add(TextEdit::singleline(value).desired_width(55.0));
            }
            ComboBox::from_id_salt(("framing-section-axis", i)).selected_text(&row.plies_axis).width(80.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut row.plies_axis, "width".to_string(), t("Width"));
                ui.selectable_value(&mut row.plies_axis, "depth".to_string(), t("Depth"));
            });
            ComboBox::from_id_salt(("framing-section-material", i))
                .selected_text(if row.material.is_empty() { t("None") } else { row.material.as_str() })
                .width(100.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut row.material, String::new(), t("None"));
                    for name in materials {
                        ui.selectable_value(&mut row.material, name.clone(), name);
                    }
                });
            ui.add(TextEdit::singleline(&mut row.density).desired_width(55.0));
            if ui.small_button("×").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        sections.remove(i);
    }
    if ui.button(t("Insert Section")).clicked() {
        // One of a role that has none yet, the commonest first.
        let taken = |role: &&bimcraft_core::framing::Role| sections.iter().any(|s| s.role == role.name());
        let role = on.roles().iter().find(|r| !taken(r)).or(on.roles().first()).map_or("stud", |r| r.name());
        sections.push(SectionRow {
            role: role.into(),
            width: "38".into(),
            depth: "89".into(),
            plies: "1".into(),
            plies_axis: "width".into(),
            material: String::new(),
            density: String::new(),
        });
    }
}

/// Those sections as the `type` command takes them.
fn sections_params(sections: &[SectionRow], units: Units) -> Result<Value, String> {
    let mut map = serde_json::Map::new();
    for row in sections {
        let width = units.parse(&row.width).ok_or_else(|| tf("{}: `{}` is not a length", &[t("Width"), row.width.trim()]))?;
        let depth = units.parse(&row.depth).ok_or_else(|| tf("{}: `{}` is not a length", &[t("Depth"), row.depth.trim()]))?;
        let plies = row
            .plies
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=8).contains(n))
            .ok_or_else(|| tf("{}: `{}` is not a whole number from 1 to 8", &[t("Plies"), row.plies.trim()]))?;
        let mut section = json!({"width": width, "depth": depth, "plies": plies, "plies_axis": row.plies_axis});
        if !row.material.is_empty() {
            section["material"] = json!(row.material);
        }
        if !row.density.trim().is_empty() {
            let density = row
                .density
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|d| d.is_finite() && *d >= 0.0)
                .ok_or_else(|| tf("{}: `{}` is not kg/m³ at or above zero", &[t("Density"), row.density.trim()]))?;
            section["density"] = json!(density);
        }
        map.insert(row.role.clone(), section);
    }
    Ok(Value::Object(map))
}

/// A framing type's headers, each a row: the widest rough opening it spans (blank for any, which the last should be), its depth,
/// its plies, and whether it lies flat; Add Header puts one under the last, and each can be taken away while another is left.
fn header_editor(ui: &mut Ui, rows: &mut Vec<HeaderRow>, units: Units) {
    ui.label(RichText::new(t("Headers")).strong());
    ui.label(
        RichText::new(t("The first whose Up To holds the rough opening's width is its header; blank, any width."))
            .small()
            .color(pal().muted),
    );
    let mut gone = None;
    Grid::new("framing-headers").num_columns(6).striped(true).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        let up_to = ui.label(RichText::new(t("Up To")).color(pal().muted));
        let depth = ui.label(RichText::new(t("Header Depth")).color(pal().muted));
        let plies = ui.label(RichText::new(t("Plies")).color(pal().muted));
        ui.label(RichText::new(t("Flat")).color(pal().muted));
        let size = ui.label(RichText::new(t("Header Size")).color(pal().muted));
        ui.label("");
        ui.end_row();
        let many = rows.len() > 1;
        for (k, (u, d, p, flat, s)) in rows.iter_mut().enumerate() {
            ui.add_sized([80.0, 20.0], TextEdit::singleline(u).hint_text(t("any"))).labelled_by(up_to.id);
            ui.add_sized([80.0, 20.0], TextEdit::singleline(d).hint_text(units.name())).labelled_by(depth.id);
            ui.add_sized([40.0, 20.0], TextEdit::singleline(p)).labelled_by(plies.id);
            // A checkbox without text names itself "" for screen readers: its column's name.
            let (r, lies) = (ui.checkbox(flat, ""), *flat);
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, lies, t("Flat")));
            ui.add_sized([64.0, 20.0], TextEdit::singleline(s).hint_text(t("as sawn"))).labelled_by(size.id);
            if ui.add_enabled(many, Button::new(t("Delete")).small()).clicked() {
                gone = Some(k);
            }
            ui.end_row();
        }
    });
    if let Some(k) = gone {
        rows.remove(k);
    }
    if rows.len() < 8 && ui.button(t("Add Header")).clicked() {
        let last = rows.last().cloned().unwrap_or_else(|| (String::new(), units.length(184.0), "2".into(), false, String::new()));
        rows.push((String::new(), last.1, last.2, last.3, String::new()));
    }
}

/// The groups a room type's parameters are under.
/// A curb's section shapes, as `type` names them and as Type Properties shows them, each with the sizes it has.
const CURB_SHAPES: [(&str, &str, &[&str]); 4] = [
    ("square", msg!("Square"), &[]),
    ("splayed", msg!("Splayed"), &["web", "flange"]),
    ("half_battered", msg!("Half Battered"), &["web", "flange"]),
    ("bullnose", msg!("Bullnose"), &["radius"]),
];

/// Whether a curb type of `shape` has size `key`: a splay's width and height, a bullnose's radius; every other size, always.
fn curb_has(shape: Option<&str>, key: &str) -> bool {
    !matches!(key, "web" | "flange" | "radius")
        || shape.is_none_or(|s| CURB_SHAPES.iter().any(|(k, _, sizes)| *k == s && sizes.contains(&key)))
}

const INSULATION_THICKNESS: &str = msg!("Insulation Thickness");
const ROOM_FINISHES: &str = msg!("Floor and Ceiling");
const GRAPHICS: &str = msg!("Graphics");

impl TypeDialog {
    pub(crate) fn new(m: &Model, category: &'static str, name: String, elements: Vec<Id>, show_units: bool) -> TypeDialog {
        let (fields, layers) = (TypeDialog::fields(m, category, &name, show_units), TypeDialog::layers(m, category, &name));
        let auto_rotation = (category == "cornermullion").then(|| m.types.corner_mullion.get(&name).is_some_and(|t| t.auto_rotation));
        let mullion_profile = (category == "mullion").then(|| {
            let now = match m.types.mullion.get(&name).map(|t| &t.profile) {
                Some(bimcraft_core::curtain::MullionProfile::Family { family, type_name }) => {
                    Some(Choice::new(family.as_str(), type_name.as_str()))
                }
                _ => None,
            };
            (now.clone(), now)
        });
        let mullion_position = (category == "mullion").then(|| {
            let now = m.types.mullion.get(&name).map(|t| t.position).unwrap_or_default();
            (now, now)
        });
        let shape = bimcraft_core::model::RUN_CATEGORIES.contains(&category).then(|| {
            let t = m.types.runs.get(category).and_then(|t| t.get(&name));
            (t.is_some_and(|t| t.round), t.map(|t| t.material.clone()).unwrap_or_default())
        });
        let shape = match category {
            "curtainpanel" => {
                m.types.curtain_panel.get(&name).or_else(|| m.types.curtain_panel.values().next()).map(|t| (false, t.material.clone()))
            }
            "mullion" => m.types.mullion.get(&name).or_else(|| m.types.mullion.values().next()).map(|t| (false, t.material.clone())),
            "cornermullion" => {
                m.types.corner_mullion.get(&name).or_else(|| m.types.corner_mullion.values().next()).map(|t| (false, t.material.clone()))
            }
            "fascia" => Some((false, m.types.fascia.get(&name).map(|t| t.material.clone()).unwrap_or_default())),
            "downspout" => {
                m.types.downspout.get(&name).or_else(|| m.types.downspout.values().next()).map(|t| (t.round, t.material.clone()))
            }
            "gutter" => Some((false, m.types.gutter.get(&name).map(|t| t.material.clone()).unwrap_or_default())),
            "column" | "structuralcolumn" | "footing" => {
                let types = match category {
                    "column" => &m.types.column,
                    "footing" => &m.types.footing,
                    _ => &m.types.structural_column,
                };
                Some(types.get(&name).map(|t| (t.round, t.material.clone())).unwrap_or_default())
            }
            _ => shape,
        };
        let fascia_profile = match category {
            "fascia" => Some(m.types.fascia.get(&name).map(|t| Choice::new(t.profile.as_str(), t.profile_type.as_str()))),
            "gutter" => Some(m.types.gutter.get(&name).map(|t| Choice::new(t.profile.as_str(), t.profile_type.as_str()))),
            _ => None,
        };
        let curtain =
            (category == "wall").then(|| m.types.wall.get(&name)).flatten().and_then(|t| t.curtain.clone().map(|l| (l, t.thickness)));
        let railing = (category == "railing").then(|| m.types.railing.get(&name).cloned()).flatten();
        let member = crate::membertype::MemberRows::new(m, category, &name);
        let shape = shape.filter(|_| member.is_none());
        let fields = if curtain.is_some() || railing.is_some() || member.is_some() { Vec::new() } else { fields };
        let name_of = name.clone();
        let project = type_values(m, category, m.library.guid(&LibKind::Type(category.to_string()), &name), show_units);
        let stair = (category == "stair").then(|| crate::stairtype::StairDraft::new(m, &name_of));
        let ramp = (category == "ramp").then(|| crate::stairtype::RampDraft::new(m, &name_of));
        let framing = (category == "framing").then(|| FramingRows::new(m, &name_of, On::of(m, &name_of, &elements)));
        TypeDialog {
            category,
            show_units,
            auto_rotation,
            routed: RoutedRows::new(m, category, &name, show_units),
            curb_shape: (category == "curb").then(|| {
                let shape = m.types.runs.get("curb").and_then(|t| t.get(&name_of)).and_then(|t| t.profile.as_ref()).map(|p| p.shape);
                CURB_SHAPES.iter().map(|(k, ..)| *k).find(|k| bimcraft_core::profiles::Shape::parse(k) == shape).unwrap_or("square")
            }),
            name,
            elements,
            fields,
            naming: Naming::None,
            mullion_profile,
            mullion_position,
            error: None,
            layers_were: layers.clone(),
            layers,
            shape,
            fascia_profile,
            room: (category == "room").then(|| RoomRows::new(m, &name_of)),
            truss: (category == "truss").then(|| crate::truss_ui::TrussRows::new(m, &name_of)).flatten(),
            framing,
            framing_for: None,
            system: (category == "framingsystem").then(|| SystemRows::new(m, &name_of)),
            back: None,
            wall_framing: (matches!(category, "wall" | "floor" | "roof") && curtain.is_none()).then(|| {
                let now = match category {
                    "wall" => m.types.wall.get(&name_of).and_then(|t| t.framing.clone()),
                    "floor" => m.types.floor.get(&name_of).and_then(|t| t.framing.clone()),
                    _ => m.types.roof.get(&name_of).and_then(|t| t.framing.clone()),
                }
                .unwrap_or_default();
                (now.clone(), now)
            }),
            title_block: (category == "sheet").then(|| {
                let now = m.types.sheet.get(&name_of).and_then(|t| t.title_block.as_ref()).map(ToString::to_string).unwrap_or_default();
                (now.clone(), now)
            }),
            project,
            stair,
            ramp,
            member,
            creeper: (category == "creeper").then(|| crate::site::creeper::CreeperRows::new(m, &name_of)).flatten(),
            curtain,
            railing_rows: railing.as_ref().map(|t| crate::railingtype::RailingRows::new(m, t)),
            railing,
        }
    }

    /// Layer `k` made of `material` (in tests, as its list would set it).
    #[cfg(test)]
    pub(crate) fn set_layer_material(&mut self, k: usize, material: &str) {
        self.layers[k].1 = material.into();
    }

    /// What a stair type is built as, as the core names it (in tests, as the drop-down would set it).
    #[cfg(test)]
    pub(crate) fn set_construction(&mut self, to: &str) {
        if let Some(st) = &mut self.stair {
            st.set_construction(to);
        }
    }

    /// The dialog showing type `name` as the model has it now.
    fn show(&mut self, m: &Model, name: String) {
        let framing_for = self.framing_for.take();
        let back = self.back.take();
        let show_units = self.show_units;
        let on = self.framing.as_ref().map(|f| f.on);
        *self = TypeDialog::new(m, self.category, name, std::mem::take(&mut self.elements), show_units);
        self.framing_for = framing_for;
        self.back = back;
        if let (Some(f), Some(on)) = (&mut self.framing, on) {
            f.on = on;
        }
    }

    /// The type shown as the model has it now, what Edit Pattern changed among it.
    pub(crate) fn refresh(&mut self, m: &Model) {
        let name = self.name.clone();
        self.show(m, name);
    }

    /// What's typed in a field, by its key.
    #[cfg(test)]
    pub(crate) fn field_text(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|f| f.1 == key).map(|f| f.3.as_str())
    }

    /// A type's sizes, as typed: lengths in the project's units.
    fn fields(m: &Model, category: &str, name: &str, show_units: bool) -> Vec<TypeField> {
        let types = serde_json::to_value(&m.types).unwrap_or_default();
        type_rows(category)
            .iter()
            .map(|(g, k, l)| {
                // A mullion's width and depth are its profile's; a size the file leaves out (a finish of none) is 0.
                let t = type_json(&types, category, name);
                // A profiled mullion's width and depth are its outline's box, shown and not typed.
                let profiled = (category == "mullion").then(|| m.types.mullion.get(name)).flatten().filter(|t| t.is_profiled());
                let boxed = profiled.and_then(|t| t.section(m).ok()).and_then(|x| match *k {
                    "width" => Some(json!(x.width)),
                    "depth" => Some(json!(x.depth)),
                    _ => None,
                });
                let value = match (boxed, &t[k], &t["profile"][k]) {
                    (Some(v), ..) => v,
                    (None, Value::Null, Value::Null) => json!(0.0),
                    (None, Value::Null, v) | (None, v, _) => v.clone(),
                };
                // A rotation is an angle, in degrees whatever the project's units, and none is 0.
                let original = OriginalLength::new(m, value.as_f64().unwrap_or(0.0));
                if *k == "rotation" {
                    let text = if show_units { format!("{}°", original.value) } else { format!("{}", original.value) };
                    return (*g, *k, *l, text, original);
                }
                // Shown with its unit, an untouched field reads back as the length it opened with.
                if show_units && !has_length_unit(&original.text) {
                    let text = format!("{} {}", original.text, m.units.name());
                    return (*g, *k, *l, text.clone(), OriginalLength { text, ..original });
                }
                (*g, *k, *l, original.text.clone(), original)
            })
            .collect()
    }

    /// A layered type's layers, as typed: one structure layer as thick as it, without any.
    fn layers(m: &Model, category: &str, name: &str) -> Vec<LayerRow> {
        let Some((.., thickness, layers)) = m.layered_types().find(|(c, n, ..)| *c == category && *n == name) else { return Vec::new() };
        let typed = |l: &Layer| {
            (l.function, l.material.clone(), m.field(l.thickness), l.variable, l.framed, OriginalLength::new(m, l.thickness), l.guid)
        };
        match layers {
            [] => vec![(
                Function::Structure,
                String::new(),
                m.field(thickness),
                false,
                false,
                OriginalLength::new(m, thickness),
                Guid::default(),
            )],
            layers => layers.iter().map(typed).collect(),
        }
    }

    /// A curtain panel's or a mullion's type.
    fn curtain_part(&self) -> bool {
        matches!(self.category, "curtainpanel" | "mullion" | "cornermullion")
    }

    /// The `type` command's parameters for the type as typed, or why they aren't lengths. Changed
    /// layers make the type, and how thick it is; `copy` sends them anyway, as a duplicate has them.
    fn params(&self, name: &str, units: Units, copy: bool) -> Result<Value, String> {
        let mut p = json!({"category": self.category, "name": name});
        if let Some(on) = self.auto_rotation {
            p["auto_rotation"] = json!(on);
        }
        // A mullion's Profile: a profile family's type in place of a width and depth, or back to the rectangle they make.
        let profiled = self.mullion_profile.as_ref().is_some_and(|(now, _)| now.is_some());
        if let Some((now, was)) = &self.mullion_profile
            && (copy || now != was || profiled)
        {
            p["profile"] = match now {
                Some(c) => json!({"family": c.family, "type": c.type_name}),
                None => Value::Null,
            };
        }
        if let Some((now, was)) = self.mullion_position
            && (copy || now != was)
        {
            p["position"] = json!(now);
        }
        // A layered type's framing: a wall's needs a Framed Structure layer; a floor's or a roof's a Structure layer, or a
        // simple type whose thickness makes one.
        if let Some((now, was)) = &self.wall_framing
            && (copy || now != was)
        {
            let stands = self.layers.iter().any(|l| l.4 && l.0 == Function::Structure);
            if !now.is_empty() && !stands {
                return Err(t("Framing: mark a Structure layer Framed for the members to stand in").to_string());
            }
            p["framing"] = if now.is_empty() { Value::Null } else { json!(now) };
        }
        if let Some((now, was)) = &self.title_block
            && (copy || now != was)
        {
            p["title_block"] = if now.is_empty() { json!("none") } else { json!(now) };
        }
        let layered = copy || self.layers != self.layers_were;
        if layered {
            let layers = self.layers.iter().map(|(function, material, typed, variable, framed, original, guid)| {
                let thickness = original.parse(units, typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t("Thickness"), typed]))?;
                let mut l = json!({"function": function, "material": material.trim(), "thickness": thickness});
                if *variable {
                    l["variable"] = json!(true);
                }
                if *framed && *function == Function::Structure {
                    l["framed"] = json!(true);
                }
                // Itself still, wherever it was moved to; a copy's are the copy's own.
                if !copy && !guid.is_nil() {
                    l["guid"] = json!(guid);
                }
                Ok(l)
            });
            p["layers"] = Value::Array(layers.collect::<Result<_, String>>()?);
        }
        let round = self.shape.as_ref().is_some_and(|(round, _)| *round);
        for (_, key, label, typed, original) in self.fields.iter().filter(|(_, key, ..)| {
            !(layered && *key == "thickness")
                && !(round && *key == "depth")
                && !(profiled && matches!(*key, "width" | "depth"))
                && self.stair.as_ref().is_none_or(|s| s.used(key))
                && curb_has(self.curb_shape, key)
        }) {
            // A curb's cut corner left blank or at 0 is as its shape usually is.
            if self.curb_shape.is_some()
                && matches!(*key, "web" | "flange" | "radius")
                && original.parse(units, typed).is_none_or(|v| v <= 0.0)
            {
                continue;
            }
            if *key == "rotation" {
                let angle = typed.trim().trim_end_matches('°').trim().parse::<f64>().ok().filter(|a| a.is_finite());
                p[*key] = json!(angle.ok_or_else(|| tf("`{}` is not an angle", &[typed.trim()]))?);
                continue;
            }
            p[*key] = json!(original.parse(units, typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))?);
        }
        if let Some((round, material)) = &self.shape {
            if !self.curtain_part() && self.curb_shape.is_none() && !matches!(self.category, "fascia" | "gutter") {
                p["round"] = json!(round);
            }
            p["material"] = json!(material);
        }
        if let Some(shape) = self.curb_shape {
            p["shape"] = json!(shape);
        }
        if let Some(profile) = &self.fascia_profile {
            let c = profile.as_ref().ok_or_else(|| t("Pick the type's Profile").to_string())?;
            p["profile"] = json!(c.family);
            p["profile_type"] = json!(c.type_name);
        }
        if let Some(member) = &self.member {
            member.params(&mut p, units)?;
        }
        if let Some(routed) = &self.routed {
            routed.params(&mut p, units)?;
        }
        if let Some(room) = &self.room {
            room.params(&mut p, units)?;
        }
        if let Some(truss) = &self.truss {
            truss.params(&mut p, units, copy)?;
        }
        if let Some(stair) = &self.stair {
            stair.params(&mut p, units)?;
        }
        if let Some(ramp) = &self.ramp {
            ramp.params(&mut p);
        }
        if let Some(creeper) = &self.creeper {
            creeper.params(&mut p, units)?;
        }
        if let Some((l, _)) = &self.curtain {
            p["curtain"] = json!(l);
            p.as_object_mut().map(|o| o.remove("layers"));
        }
        if let Some(framing) = &self.framing {
            framing.params(&mut p, units)?;
        }
        if let Some(system) = &self.system {
            system.params(&mut p, units)?;
        }
        if let Some(r) = &self.railing {
            p["height"] = json!(r.height);
            p["spacing"] = json!(r.spacing);
            p["rails"] = json!(r.rails);
            p["posts"] = json!(r.posts);
            p["panel"] = json!(r.panel);
            p["transition"] = json!(r.transition);
        }
        if let Some(rows) = &self.railing_rows {
            rows.params(&mut p, units)?;
        }
        Ok(p)
    }
}

/// What a member's side is called, in the dialog and on the face it lights in the view.
pub(crate) fn member_side_label(side: MemberSide) -> &'static str {
    match side {
        MemberSide::Left => t("Left"),
        MemberSide::Right => t("Right"),
        MemberSide::Front => t("Front"),
        MemberSide::Back => t("Back"),
        MemberSide::Bottom => t("Bottom"),
        MemberSide::Top => t("Top"),
    }
}

/// The face whose finish is being set, lit and named in the view while its dialog stands:
/// `ring` is the face on screen (a segment for a vertical face, a quad or footprint ring
/// otherwise), `label_at` where its name stands. The picked part's colours, as a curtain
/// part or a framing member Tab has picked is marked, with a glow under a segment so it
/// is not lost on the member's own line.
pub(crate) fn mark_member_face(p: &egui::Painter, ring: Vec<egui::Pos2>, side: MemberSide, label_at: egui::Pos2) {
    if ring.len() < 2 || !label_at.is_finite() {
        return;
    }
    let color = crate::curtain::picked_part_color();
    if ring.len() == 2 {
        p.add(Shape::line(ring.clone(), Stroke::new(7.0, color.gamma_multiply(0.35))));
        p.line_segment([ring[0], ring[1]], Stroke::new(3.0, color));
    } else {
        crate::curtain::mark_part(p, ring, true);
    }
    let label = member_side_label(side);
    let font = FontId::proportional(12.0);
    let size = p.layout_no_wrap(label.to_string(), font.clone(), pal().accent).size() + vec2(10.0, 4.0);
    let at = Rect::from_center_size(label_at, size);
    p.rect_filled(at, 2.0, pal().surface);
    p.rect_stroke(at, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
    p.text(at.center(), Align2::CENTER_CENTER, label, font, pal().accent);
}

/// The tag naming the surface being configured, standing off the element
/// as a tag does, with a leader to it: a label centred on a column or a
/// beam covers the very element it names, and a fill alone over a floor
/// already demarcated as the room's is not seen at all. The text carries
/// the element's id, as the Surface list does.
pub(crate) fn mark_surface_tag(p: &egui::Painter, anchor: egui::Pos2, away: egui::Vec2, text: &str) {
    if !anchor.is_finite() {
        return;
    }
    let color = crate::curtain::picked_part_color();
    let away = if away.length() > 0.0 { away.normalized() } else { vec2(1.0, -1.0).normalized() };
    let font = FontId::proportional(12.0);
    let size = p.layout_no_wrap(text.to_string(), font.clone(), pal().accent).size() + vec2(12.0, 6.0);
    let at = Rect::from_center_size(anchor + away * (size.x / 2.0 + 26.0), size);
    p.line_segment([anchor, at.center() - away * (size.x / 2.0)], Stroke::new(1.5, color));
    p.circle_filled(anchor, 3.0, color);
    p.rect_filled(at, 2.0, pal().surface);
    p.rect_stroke(at, 2.0, Stroke::new(1.5, color), StrokeKind::Inside);
    p.text(at.center(), Align2::CENTER_CENTER, text, font, pal().accent);
}

impl BimApp {
    /// What the palette shows and edits: the selection, or, while its filter is on one of the selection's categories, the part of the
    /// selection of that category. The selection itself stays as it is.
    pub(crate) fn palette_ids(&self) -> Vec<Id> {
        let m = &self.session.model;
        let narrowed = match &self.palette_filter {
            Some((category, picked_for)) if *picked_for == self.selection => {
                self.selection.iter().copied().filter(|id| m.elements.get(id).is_some_and(|e| m.filed_category(e) == *category)).collect()
            }
            _ => Vec::new(),
        };
        if narrowed.is_empty() { self.selection.clone() } else { narrowed }
    }

    /// What `element_json` says of each of `ids`, its measures unrounded, kept for the model it was found in: the palette reads it every frame, and a
    /// component's room costs its level's room boundaries. What isn't kept yet is found together, among one `Rooms`; of a
    /// model other than the window's (a copy a frame took before a change), found and not kept.
    pub(crate) fn elements_json(&self, model: &Model, ids: &[Id]) -> Vec<Arc<Value>> {
        let rooms = Rooms::new(model);
        let found = |id: &Id| Arc::new(element_exact(model, *id, &rooms));
        let current = &self.session.model;
        let kept = self.palette_json.try_borrow_mut().ok().filter(|_| std::ptr::eq(model, Arc::as_ptr(current)));
        let Some(mut kept) = kept else { return ids.iter().map(found).collect() };
        if !kept.as_ref().is_some_and(|(m, _)| std::ptr::eq(m.as_ptr(), Arc::as_ptr(current))) {
            *kept = None;
        }
        let (_, json) = kept.get_or_insert_with(|| (Arc::downgrade(current), HashMap::new()));
        ids.iter().map(|id| Arc::clone(json.entry(*id).or_insert_with(|| found(id)))).collect()
    }

    /// Whether any of `ids` has another type than `name`, under `key`.
    fn of_another_type(&self, ids: &[Id], key: &str, name: &str) -> bool {
        self.elements_json(&self.session.model, ids).iter().any(|j| j[key].as_str() != Some(name))
    }

    /// The selection's categories and how many of each.
    fn selection_categories(&self) -> BTreeMap<&'static str, usize> {
        let mut counts = BTreeMap::new();
        for e in self.selection.iter().filter_map(|id| self.session.model.elements.get(id)) {
            *counts.entry(self.session.model.filed_category(e)).or_insert(0) += 1;
        }
        counts
    }

    pub(crate) fn subject(&self) -> Subject {
        let m = &self.session.model;
        match self.sketch.as_ref().map(|sk| sk.of) {
            Some(crate::sketch::Of::Region { .. }) => return Subject::New("region"),
            Some(crate::sketch::Of::Toposolid(_)) => return Subject::New("toposolid"),
            Some(crate::sketch::Of::HardscapeCentreline(_) | crate::sketch::Of::HardscapeArea(_) | crate::sketch::Of::Hardscape(_)) => {
                return Subject::New("hardscape");
            }
            Some(crate::sketch::Of::Creeper(_)) => return Subject::New("creeper"),
            _ => {}
        }
        // A soffit's boundary being sketched: the Type Selector and Properties of the soffit Finish makes, as Revit's.
        if let Some(crate::sketch::Of::Contour(draft)) = self.sketch.as_ref().map(|sk| sk.of)
            && matches!(draft.target, crate::contour::ContourTarget::Soffit { .. })
            && self.palette_ids().is_empty()
        {
            return Subject::New("soffit");
        }
        let ids = self.palette_ids();
        match (ids.as_slice(), &self.tool, self.sheet) {
            (&[id], _, _) => Subject::Element(id),
            ([_, _, ..], _, _) => {
                let categories: BTreeSet<&'static str> =
                    ids.iter().filter_map(|id| m.elements.get(id)).map(|e| m.filed_category(e)).collect();
                match categories.first() {
                    Some(c) if categories.len() == 1 => Subject::Elements(c),
                    _ => Subject::Mixed(ids.len()),
                }
            }
            ([], Tool::Wall(_), _) => Subject::New("wall"),
            ([], Tool::Door, _) => Subject::New("door"),
            ([], Tool::Window, _) => Subject::New("window"),
            ([], Tool::Room, _) => Subject::New("room"),
            ([], Tool::Area, _) => Subject::New("area"),
            ([], Tool::Level, _) => Subject::New("level"),
            ([], Tool::Grid(_), _) => Subject::New("grid"),
            ([], Tool::Dimension(..) | Tool::Angular(_) | Tool::Round(..), _) => Subject::New("dimension"),
            ([], Tool::Text, _) => Subject::New("text"),
            ([], Tool::AreaWalls, _) => Subject::New("arealine"),
            ([], Tool::DetailLine(_), _) if self.drawing.area => Subject::New("arealine"),
            ([], Tool::DetailLine(_), _) => Subject::New("line"),
            ([], Tool::Spot | Tool::SpotSlope, _) => Subject::New("spot"),
            ([], Tool::SpotCoordinate(_), _) => Subject::New("spotcoordinate"),
            ([], Tool::Tag | Tool::MaterialTag | Tool::Keynote, _) => Subject::New("tag"),
            ([], Tool::Section(_), _) => Subject::New("section"),
            ([], Tool::Elevation, _) => Subject::New("elevation"),
            ([], Tool::Camera(_), _) => Subject::View3D,
            ([], Tool::Column, _) => Subject::New("column"),
            ([], Tool::Run(category, _) | Tool::Stand(category), _) => Subject::New(category),
            ([], Tool::CurbEdges(false), _) => Subject::New("curb"),
            ([], Tool::Component | Tool::Fixture(_), _) => Subject::New("component"),
            ([], Tool::Stair(_), _) => Subject::New("stair"),
            ([], Tool::Ramp(_), _) => Subject::New("ramp"),
            ([], Tool::Railing(_), _) => Subject::New("railing"),
            ([], Tool::Roof | Tool::ExtrusionRoof(_), _) => Subject::New("roof"),
            ([], Tool::Fascia, _) => Subject::New("fascia"),
            ([], Tool::Gutter, _) => Subject::New("gutter"),
            ([], Tool::Downspout, _) => Subject::New("downspout"),
            ([], Tool::Truss(_), _) => Subject::New("truss"),
            ([], Tool::Dormer, _) => Subject::New("wall"),
            ([], Tool::Floor, _) => Subject::New("floor"),
            ([], Tool::Ceiling, _) => Subject::New("ceiling"),
            ([], Tool::Soffit, _) => Subject::New("soffit"),
            ([], Tool::Shaft(_), _) => Subject::New("shaft"),
            ([], Tool::Mass(_), _) => Subject::New("mass"),
            // A section's or an elevation's view shows its own parameters.
            ([], _, Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id)) => Subject::Element(id),
            // A Callout opened as a plan or a section shows its own parameters, not its level's or its parent's.
            ([], _, Sheet::Plan(id)) if matches!(self.session.model.elements.get(id), Some(Element::DetailView(_))) => Subject::Element(id),
            // Modify, and the tools that pick walls rather than place anything: the view. A level's floor plan is its
            // primary `PlanView` once that is an element, and Properties edits that view's name.
            ([], _, Sheet::Plan(level)) => Subject::Plan(self.session.model.primary_plan(level, false).unwrap_or(level)),
            ([], _, Sheet::Ceiling(_)) => Subject::CeilingPlan,
            ([], _, Sheet::View3D) => Subject::View3D,
            // A family document's Properties are its own (`family_properties`).
            ([], _, Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..)) => Subject::Schedule,
        }
    }

    /// The type the elements the palette shows share, if they do.
    fn shared_type(&self, m: &Model) -> Option<String> {
        let names: BTreeSet<String> =
            self.elements_json(m, &self.palette_ids()).iter().filter_map(|j| j["type"].as_str().map(String::from)).collect();
        if names.len() == 1 { names.into_iter().next() } else { None }
    }

    /// Whether every tag the palette shows is of no type.
    fn untyped_tags(&self, m: &Model) -> bool {
        self.palette_ids().iter().all(|id| matches!(m.elements.get(*id), Some(Element::Tag(t)) if t.type_name.is_none()))
    }

    /// The family and type of the components the palette shows, while they share them; with none selected,
    /// the Component tool's.
    pub(crate) fn component_type(&self) -> Option<(String, String)> {
        let m = &self.session.model;
        if self.selection.is_empty() {
            return self.placing();
        }
        let types: BTreeSet<(String, String)> = self
            .palette_ids()
            .iter()
            .map(|id| match m.elements.get(id) {
                Some(Element::Component(c)) => Some((c.family.clone(), c.type_name.clone())),
                Some(Element::Annotation(a)) => Some((a.family.clone(), a.type_name.clone())),
                _ => None,
            })
            .collect::<Option<_>>()?;
        if types.len() == 1 { types.into_iter().next() } else { None }
    }

    /// The type Edit Type opens: its category, its name, and the selected elements on it.
    pub(crate) fn type_subject(&self) -> Option<(&'static str, String, Vec<Id>)> {
        let m = &self.session.model;
        if let Some(sk) = &self.sketch {
            match sk.of {
                crate::sketch::Of::Region { .. } => return Some(("region", sk.region.0.clone(), Vec::new())),
                crate::sketch::Of::Edit(id) => {
                    if let Some(Element::FilledRegion(r)) = m.elements.get(id) {
                        return Some(("region", r.type_name.clone(), vec![id]));
                    }
                }
                _ => {}
            }
        }
        // A fascia picked: its fascia type, its roof's never.
        if let Some((roof, n)) = self.fascia_in_hand() {
            let Some(Element::Roof(r)) = m.elements.get(roof) else { return None };
            return r.fascias.get(n).map(|f| ("fascia", f.type_name.clone(), Vec::new()));
        }
        if let Some((roof, n)) = self.gutter_sel {
            let Some(Element::Roof(r)) = m.elements.get(roof) else { return None };
            return r.gutters.get(n).map(|g| ("gutter", g.type_name.clone(), Vec::new()));
        }
        let category = match self.subject() {
            Subject::Element(id) => m.filed_category(m.elements.get(id)?),
            Subject::Elements(category) | Subject::New(category) => category,
            Subject::Mixed(_) | Subject::Plan(_) | Subject::CeilingPlan | Subject::View3D | Subject::Schedule => return None,
        };
        // The elements picked, or with none, the view open that has a type (a sheet).
        let ids = match self.subject() {
            Subject::Element(id) => vec![id],
            _ => self.palette_ids(),
        };
        if category == "component" {
            return self.component_type().map(|(_, ty)| (category, ty, ids));
        }
        // A door, a window or a column of a family: that family's type.
        if let Some((_, ty)) = self.opening_pair(m, self.subject(), category) {
            return Some((category, ty, ids));
        }
        // Tags of no type start one of what they name; tags of several kinds share no type.
        if category == "tag" && !ids.is_empty() {
            crate::tagtypes::tagged_kind(m, &ids)?;
            return Some((category, self.shared_type(m).unwrap_or_default(), ids));
        }
        let name = match ids.is_empty() {
            false => {
                let names: BTreeSet<String> =
                    self.elements_json(m, &ids).iter().filter_map(|j| j["type"].as_str().map(String::from)).collect();
                if names.len() == 1 { names.into_iter().next() } else { None }
            }
            true => self.types.get(category).cloned().or_else(|| m.default_type(category).map(String::from)),
        };
        Some((category, name?, ids))
    }

    /// The family and type a door, a window or a column is of: the selected ones', while they share them; with none selected, what the tool places.
    /// None for one of the project's own types.
    fn opening_pair(&self, m: &Model, subject: Subject, category: &str) -> Option<(String, String)> {
        let of = |id: &Id| {
            m.elements
                .get(id)
                .filter(|e| m.filed_category(e) == category)
                .and_then(|e| e.family().map(|(f, t)| (f.to_string(), t.to_string())))
        };
        match subject {
            Subject::Element(id) => of(&id),
            Subject::Elements(_) => {
                let pairs: BTreeSet<Option<(String, String)>> = self.palette_ids().iter().map(of).collect();
                if pairs.len() == 1 { pairs.into_iter().next().flatten() } else { None }
            }
            Subject::New(c) if c == category => {
                let (family, ty) = self.opening_pick(category);
                family.zip(ty)
            }
            _ => None,
        }
    }

    /// The family and type the Door, Window or Column tool places: the ones picked, while the project still has them, else the
    /// project's usual door or window of a family, else its own default type (a column's always, until a family is picked).
    pub(crate) fn opening_pick(&self, category: &str) -> (Option<String>, Option<String>) {
        let m = &self.session.model;
        if let Some(ty) = self.types.get(category) {
            match self.opening_families.get(category) {
                Some(f) if m.families.get(f).is_some_and(|x| x.types.contains_key(ty)) => return (Some(f.clone()), Some(ty.clone())),
                None if m.type_names(category).contains(&ty.as_str()) => return (None, Some(ty.clone())),
                _ => {}
            }
        }
        match m.default_family(category) {
            Some((f, ty)) => (Some(f.to_string()), Some(ty.to_string())),
            None => (None, m.default_type(category).map(String::from)),
        }
    }

    /// Whether Edit Type has a type to open, or makes one: Roof: Fascia's in a project with no fascia type.
    pub(crate) fn can_edit_type(&self) -> bool {
        self.type_subject().is_some() || self.fascia_wants_type()
    }

    pub(crate) fn edit_type(&mut self) {
        if let Some(("area", name, _)) = self.type_subject() {
            if let Some(set) = self.session.model.area_types.get(&name).map(|t| t.set.clone()) {
                self.open_area_types(&set);
            }
            return;
        }
        // Roof: Fascia in a project with no fascia type: one is made, and opened.
        if self.fascia_wants_type() && !self.ensure_fascia_type() {
            return;
        }
        if let Some((category, name, elements)) = self.type_subject() {
            if category == "region" {
                self.fill_patterns_dialog = Some(crate::fillpatterns::FillPatternsDialog::edit(&self.session.model, &name, elements));
                return;
            }
            if category == "text" {
                self.text_type_dialog = Some(crate::notes::TextTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "viewport" {
                self.viewport_type_dialog = Some(crate::viewporttype::ViewportTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "dimension" {
                self.dimension_type_dialog = Some(crate::dimtypes::DimensionTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "spotcoordinate" {
                self.spot_type_dialog = Some(crate::spots::SpotTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "spot" {
                self.spot_elevation_type_dialog =
                    Some(crate::leveltypes::SpotElevationTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "tag" {
                self.tag_type_dialog = crate::tagtypes::TagTypeDialog::new(&self.session.model, &name, elements);
                return;
            }
            if category == "level" {
                self.level_type_dialog = Some(crate::leveltypes::LevelTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "section" {
                self.section_type_dialog = Some(crate::sectiontypes::SectionTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "elevation" {
                self.elevation_type_dialog = Some(crate::sectiontypes::ElevationTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            if category == "grid" {
                self.grid_type_dialog = Some(crate::gridtypes::GridTypeDialog::new(&self.session.model, name, elements));
                return;
            }
            // A Framing System with no type yet (one made before types were given) takes one before its type is edited, so the
            // dialog never opens on an empty name and OK never hands `type` a nameless type.
            if category == "framingsystem" && name.trim().is_empty() {
                for id in &elements {
                    // One that follows a Framing Rule goes on following it.
                    let rule = match self.session.model.elements.get(*id) {
                        Some(Element::FramingSystem(sys)) => sys.rule.framing_type.clone().filter(|r| !r.trim().is_empty()),
                        _ => None,
                    };
                    let made = match rule {
                        Some(rule) => self.system_type_of_rule(&rule),
                        None => self.ensure_system_type(),
                    };
                    let Some(sys_type) = made else { return };
                    self.run("framing_system", json!({"id": id, "type": sys_type}));
                }
                self.edit_type();
                return;
            }
            let pair = if category == "component" {
                self.component_type()
            } else {
                self.opening_pair(&self.session.model, self.subject(), category)
            };
            match pair {
                Some((family, ty)) => {
                    self.family_dialog = Some(FamilyDialog::new(&self.session.model, family, ty, elements, self.show_units))
                }
                None => self.type_dialog = Some(TypeDialog::new(&self.session.model, category, name, elements, self.show_units)),
            }
        }
    }

    pub(crate) fn properties(&mut self, ui: &mut Ui) {
        if self.roof_edge_edit.is_some() {
            self.roof_edge_properties(ui);
            return;
        }
        // A fascia picked (Modify | Fascias): its own Properties, not its roof's.
        if let Some((roof, n)) = self.fascia_in_hand() {
            self.fascia_properties(ui, roof, n);
            return;
        }
        if self.dormer_cut_properties(ui) {
            return;
        }
        if let Some((roof, n)) = self.gutter_sel {
            self.gutter_properties(ui, roof, n);
            return;
        }
        if self.roof_edge_launcher(ui) {
            return;
        }
        // A wall's reveal picked: its own Properties, not its wall's; and a wall's sweep the same.
        if self.reveal_properties(ui) {
            return;
        }
        if self.sweep_properties(ui) {
            return;
        }
        if self.editing_roof_profile() {
            ui.heading(t("Roof Profile"));
            self.roof_profile_coordinates(ui);
            return;
        }
        // A new selection starts the filter over.
        if self.palette_filter.as_ref().is_some_and(|(_, picked_for)| *picked_for != self.selection) {
            self.palette_filter = None;
        }
        // Site's points, picked in a view, are no elements: their own Properties.
        if let Some(p) = self.selected_point() {
            self.point_properties(ui, p);
            return;
        }
        // Views picked in the Project Browser, one or several, that aren't the view on screen: what they share or their
        // own parameters. The view on screen keeps its full Properties (Graphics, view type and all).
        if self.selection.is_empty()
            && !self.browser_picked.is_empty()
            && !(self.browser_picked.len() == 1 && self.browser_pick_shows_active())
        {
            self.picked_views_properties(ui);
            return;
        }
        let model = Arc::clone(&self.session.model);
        // A group's member, Tab-selected outside Edit Group of it, is its group type's: only its values of the parameters that
        // vary by group instance change here, the rest greyed.
        let group_scope = self.session.group_scope();
        if self.link_selected_cloud(ui, &model, group_scope.as_ref()) {
            return;
        }
        let held = bimcraft_core::groups::held(&model, &self.selection, group_scope.as_ref());
        let subject = self.subject();
        let cloud_object = match subject {
            Subject::Element(id) => model.project_cloud(id).map(|cloud| (id, cloud)),
            _ => None,
        };
        let cloud_group =
            subject == Subject::Elements("revisioncloud") && self.palette_ids().iter().any(|id| model.project_cloud(*id).is_some());
        // A camera view picked on a plan: its Properties are its camera's, the same panel the 3D tab shows for it.
        let camera_view = match subject {
            Subject::Element(id) => matches!(model.elements.get(id), Some(Element::View3D(v)) if v.camera.is_some()),
            _ => false,
        };
        // A shared nested instance (T6b): what it is and what it is part of, read only, as it is worked out from its host.
        if let Subject::Element(id) = subject
            && let Some(Element::Nested(n)) = model.elements.get(id)
        {
            nested_instance(ui, &model, n);
            return;
        }
        let active_3d = self.active_3d();
        let project_cloud = cloud_object.is_some() || cloud_group;
        if !project_cloud && (!crate::style::archicad() || self.family_doc()) {
            ui.add_enabled_ui(held.is_none(), |ui| self.type_selector(ui, &model, subject));
        }
        // A wall in place of a curtain wall's panel, or a door or window that fills one: under the Type Selector, a way
        // back to the Glazed panel (ТЗ-082).
        if let Subject::Element(id) = subject {
            let restore = match model.elements.get(id) {
                Some(Element::Wall(w)) => w.panel_of.is_some(),
                Some(Element::Door(o) | Element::Window(o)) => o.cell.is_some(),
                _ => false,
            };
            if restore && ui.button(t("Restore Panel")).clicked() {
                self.run("curtain_panel_restore", json!({"id": id}));
            }
        }
        self.held_by_others(ui);
        let (filter, ids, rows) = match subject {
            Subject::Element(id) => match model.elements.get(id) {
                Some(e) => (
                    match bimcraft_core::truss::callout::is_run(&model, id) {
                        true => format!("{} (1)", t(msg!("Truss Row"))),
                        false => format!("{} (1)", lang::category(shown_category(&model, e), true)),
                    },
                    vec![id],
                    match e {
                        // A reference callout has no name of its own: its number, parent and region.
                        Element::DetailView(v) if v.target.is_some() => DETAIL_REFERENCE,
                        // Nor has a reference section a view of its own.
                        Element::Section(v) if v.target.is_some() => SECTION_REFERENCE,
                        _ if camera_view => &[][..],
                        Element::Toposolid(t) if t.host.is_some() => SUBDIVISION,
                        Element::UnplacedRoom(_) => UNPLACED_ROOM,
                        Element::Hedge(_) => HEDGE,
                        _ => filed_rows(&model, &[id], model.filed_category(e)),
                    },
                ),
                None => return,
            },
            Subject::Elements(category) => {
                let ids = self.palette_ids();
                let headed = match ids.first() {
                    Some(one) if category == "table" && ids.iter().all(|id| is_graphic_table(&model, *id)) => {
                        lang::element_category(&model, *one, true)
                    }
                    _ => lang::category(named_together(&model, &ids, category), true),
                };
                let hedges = ids.iter().all(|id| matches!(model.elements.get(*id), Some(Element::Hedge(_))));
                let rows = match category {
                    _ if hedges => HEDGE,
                    "section" if ids.iter().all(|id| model.is_reference_section(*id)) => SECTION_REFERENCE,
                    _ => filed_rows(&model, &ids, category),
                };
                (format!("{headed} ({})", ids.len()), ids.clone(), rows)
            }
            Subject::Mixed(n) => (tf("Multiple Categories ({})", &[&n.to_string()]), Vec::new(), &[][..]),
            Subject::New(category) => (tf("New {}", &[&lang::category(category, true)]), Vec::new(), &[][..]),
            Subject::Plan(level) => {
                let rows = match self.session.model.plan_view(level) {
                    Some(v) if v.parent.is_some() && !v.primary => PLAN_DEPENDENT,
                    Some(_) => PLAN_VIEW,
                    None => PLAN,
                };
                (self.view_title(Sheet::Plan(level)), vec![level], rows)
            }
            Subject::CeilingPlan | Subject::View3D | Subject::Schedule => (self.view_title(self.sheet), Vec::new(), &[][..]),
        };
        let categories = self.selection_categories();
        // A room keeps its Room Merge & Cut button on the line below the filter label, where it covers nothing. A floor's,
        // ceiling's, wall's and member's layers are Override Instance Layers' now, and Edit Type stays on the label's line.
        let room_id = match subject {
            Subject::Element(id) if matches!(model.elements.get(id), Some(Element::Room(_))) => Some(id),
            _ => None,
        };
        ui.horizontal(|ui| {
            if categories.len() < 2 {
                ui.label(&filter);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !project_cloud && ui.add_enabled(self.can_edit_type(), Button::new(t("Edit Type"))).clicked() {
                    self.edit_type();
                }
                // Of several categories, the filter is a drop-down of them, as Revit's is: one picked is what the palette shows
                // and edits, the selection staying as it is.
                if categories.len() > 1 {
                    let all = tf("Multiple Categories ({})", &[&self.selection.len().to_string()]);
                    let mut pick = None;
                    ComboBox::from_id_salt("properties-filter").selected_text(&filter).width(ui.available_width()).show_ui(ui, |ui| {
                        if ui.selectable_label(self.palette_filter.is_none(), &all).clicked() {
                            pick = Some(None);
                        }
                        for (&category, n) in &categories {
                            let on = self.palette_filter.as_ref().is_some_and(|(c, _)| *c == category);
                            if ui
                                .selectable_label(
                                    on,
                                    format!("{} ({n})", lang::category(named_together(&model, &self.selection, category), true)),
                                )
                                .clicked()
                            {
                                pick = Some(Some(category));
                            }
                        }
                    });
                    if let Some(category) = pick {
                        self.palette_filter = category.map(|c| (c, self.selection.clone()));
                    }
                }
            });
        });
        if let Some(room_id) = room_id {
            // Room Merge & Cut works only in a floor or ceiling plan, as its ribbon
            // button says: disabled elsewhere, with the reason.
            let room_elsewhere = !self.in_floor_plan();
            let merge_cut = ui.add_enabled(!room_elsewhere, Button::new(t("Room Merge & Cut…")).wrap_mode(egui::TextWrapMode::Extend));
            let merge_cut = if room_elsewhere {
                merge_cut.on_disabled_hover_text(t(
                    "Room Merge & Cut works in a floor or ceiling plan: open the plan of the level whose rooms are to be finished",
                ))
            } else {
                merge_cut
            };
            if merge_cut.clicked() {
                self.open_room_merge_cut(ui.ctx(), Some(room_id));
            }
        }
        ui.add_space(4.0);
        if let Subject::Element(id) = subject {
            match model.elements.get(id) {
                Some(Element::Table(table)) if table.kind == bimcraft_core::table::TableKind::GraphicSchedule => {
                    if ui.button(t("Edit Graphic Schedule…")).clicked() {
                        self.open_table_editor(id);
                    }
                    ui.add_space(4.0);
                }
                Some(Element::Viewport(vp)) => {
                    let view = model.elements.id(vp.view);
                    if view.is_some_and(|vid| matches!(model.elements.get(vid), Some(Element::Schedule(sc)) if sc.graphic.is_some()))
                        && ui.button(t("Edit Graphic Schedule…")).clicked()
                        && let Some(vid) = view
                    {
                        self.open_table_editor(vid);
                    }
                    ui.add_space(4.0);
                }
                _ => {}
            }
        }
        if let Some(name) = held.and_then(|g| model.elements.get(g)).and_then(bimcraft_core::groups::instance).map(|i| i.type_name) {
            ui.add(egui::Label::new(tf(
                "A member of group {}: only the parameters that vary by group instance change here. The rest change in Edit Group.",
                &[name],
            )))
            .on_hover_text(t(crate::parameters::GROUP_VALUES_TIP));
            ui.add_space(4.0);
        }
        if let Some((id, cloud)) = cloud_object {
            ui.add_enabled_ui(held.is_none(), |ui| self.project_cloud_properties(ui, &model, id, cloud));
            return;
        }
        if cloud_group {
            return;
        }
        ui.add_enabled_ui(held.is_none(), |ui| {
            if let Subject::Element(id) = subject {
                self.connected_finishes(ui, &model, id);
                self.array_panel(ui, &model, id);
            }
            self.curtain_part_panel(ui, &model);
            self.framing_member_panel(ui, &model);
            self.framing_edits_note(ui, &model);
            self.railing_part_panel(ui, &model);
            self.layer_picture(ui, &model);
            self.opening_picker(ui, &model);
            self.floor_slope(ui, &model);
            self.sketch_slope(ui);
            self.sketch_pick(ui);
            self.subdivide_offset_field(ui);
            if !ids.is_empty() {
                self.parameters(ui, &model, &ids, rows);
                self.level_head_rows(ui, &model, &ids);
                self.grid_head_rows(ui, &model, &ids);
                if let Subject::Element(id) = subject {
                    self.stair_turns(ui, &model, id);
                    self.stair_flights(ui, &model, id);
                    self.ramp_flights(ui, &model, id);
                    self.member_segments(ui, &model, id);
                    self.member_shape(ui, &model, id);
                    self.ties(ui, &model, id);
                }
                self.component_parameters(ui, &model, &ids);
                self.panel_parameters(ui, &model, &ids);
                self.planting_mix(ui, &model, &ids);
                self.property_limits(ui, &model, &ids);
                self.circuit_parameters(ui, &model, &ids);
            }
            if !self.selection.is_empty() && self.selection.iter().all(|id| model.can_revise_element(*id)) {
                let hosts = self.selection.clone();
                self.element_revisions(ui, &model, &hosts);
            }
        });
        if !ids.is_empty() {
            self.project_parameters(ui, &model, &ids, held.is_some());
            ui.add_enabled_ui(held.is_none(), |ui| {
                self.viewport_title_offset_properties(ui, &model, &ids);
                self.viewport_rotation(ui, &model, &ids);
                self.schedule_placing(ui, &model, &ids);
                self.schedule_split(ui, &model, &ids);
                self.element_phasing(ui, &model, &ids);
            });
        }
        if subject == Subject::Schedule {
            self.schedule_parameters(ui);
        }
        // A camera view picked on a plan: its camera's properties, bound to it rather than to the 3D tab's view.
        if camera_view && let Subject::Element(id) = subject {
            self.camera_properties(ui, Some(id));
        }
        // A 3D view on a sheet: where it looks from, too; a camera view's azimuth and elevation mean nothing, so its name only.
        if let Subject::Element(id) = subject
            && let Some(bimcraft_core::model::Element::Viewport(vp)) = model.elements.get(id)
            && let Some(bimcraft_core::model::Element::View3D(v)) = model.elements.get(vp.view)
        {
            let view_rows = if v.camera.is_some() { VIEW3D_CAMERA } else { self::rows("view3d") };
            self.parameters(ui, &model, &[model.elements.id(vp.view).unwrap_or_default()], view_rows);
        }
        // A view's graphics: the template it follows, and its overrides.
        let view_shown = matches!(subject, Subject::Plan(_) | Subject::CeilingPlan | Subject::View3D)
            || matches!(subject, Subject::Element(id) if matches!(model.elements.get(id), Some(Element::DetailView(_))))
            || (matches!(subject, Subject::Element(_)) && self.selection.is_empty() && matches!(self.sheet, Sheet::Section(_)));
        if subject == Subject::View3D {
            self.camera_properties(ui, active_3d);
            self.section_box_properties(ui);
            self.background_properties(ui);
        }
        if view_shown {
            self.graphics_properties(ui);
            if !matches!(subject, Subject::CeilingPlan) {
                self.underlay_properties(ui);
            }
            self.phasing_properties(ui);
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Min), apply);
    }

    /// Views picked in the Project Browser: one view's parameters, or of several of one kind those they share filled in and
    /// a change made to all of them; of several kinds, how many of each.
    fn picked_views_properties(&mut self, ui: &mut Ui) {
        let model = Arc::clone(&self.session.model);
        // Each one's kind, as the palette names it, its element and its rows.
        let mut kinds: BTreeMap<&'static str, (Vec<Id>, Vec<&'static [Row]>)> = BTreeMap::new();
        let mut other = 0;
        for pick in &self.browser_picked {
            let (kind, id, rows): (&'static str, Option<Id>, &'static [Row]) = match *pick {
                crate::browser::Pick::View(Sheet::Plan(id)) => match model.elements.get(id) {
                    Some(Element::DetailView(_)) => (msg!("Callouts"), Some(id), rows("detail")),
                    _ => match model.plan_view(id) {
                        Some(v) if v.parent.is_some() && !v.primary => (msg!("Floor Plans"), Some(id), PLAN_DEPENDENT),
                        Some(_) => (msg!("Floor Plans"), Some(id), PLAN_VIEW),
                        None => (msg!("Floor Plans"), Some(id), PLAN),
                    },
                },
                crate::browser::Pick::View(Sheet::Ceiling(id)) => match model.elements.get(id) {
                    Some(Element::DetailView(_)) => (msg!("Callouts"), Some(id), rows("detail")),
                    _ => match model.plan_view(id) {
                        Some(v) if v.parent.is_some() && !v.primary => (msg!("Ceiling Plans"), Some(id), PLAN_DEPENDENT),
                        Some(_) => (msg!("Ceiling Plans"), Some(id), PLAN_VIEW),
                        None => (msg!("Ceiling Plans"), Some(id), PLAN),
                    },
                },
                crate::browser::Pick::View(Sheet::Section(id)) => match model.elements.get(id).map(|e| e.category()) {
                    Some("elevation") => (msg!("Elevations"), Some(id), rows("elevation")),
                    Some("detail") => (msg!("Callouts"), Some(id), rows("detail")),
                    _ => (msg!("Sections"), Some(id), rows("section")),
                },
                crate::browser::Pick::View(Sheet::Drafting(id)) => (msg!("Drafting Views"), Some(id), rows("drafting")),
                crate::browser::Pick::View(Sheet::Paper(id)) => (msg!("Sheets"), Some(id), rows("sheet")),
                crate::browser::Pick::View(Sheet::Table(id)) => (msg!("Schedules"), Some(id), rows("schedule")),
                crate::browser::Pick::View3D(Some(id)) => (msg!("3D Views"), Some(id), rows("view3d")),
                _ => (msg!("Schedules"), None, &[]),
            };
            match id {
                Some(id) => {
                    let entry = kinds.entry(kind).or_default();
                    entry.0.push(id);
                    entry.1.push(rows);
                }
                None => other += 1,
            }
        }
        let n = self.browser_picked.len();
        if kinds.len() != 1 || other > 0 {
            ui.label(tf("Multiple Categories ({})", &[&n.to_string()]));
            ui.add_space(4.0);
            for (kind, (ids, _)) in &kinds {
                ui.label(RichText::new(format!("{} ({})", t(kind), ids.len())).color(pal().muted));
            }
            return;
        }
        let Some((kind, (ids, all_rows))) = kinds.into_iter().next() else { return };
        ui.label(format!("{} ({})", t(kind), ids.len()));
        ui.add_space(4.0);
        // The rows every one of them has: a level's own plan and a plan view share most, not their level's.
        let first = all_rows.first().copied().unwrap_or_default();
        let shared: Vec<Row> = first.iter().copied().filter(|r| all_rows.iter().all(|rs| rs.iter().any(|o| o.1 == r.1))).collect();
        if !shared.is_empty() {
            self.parameters(ui, &model, &ids, &shared);
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Min), apply);
    }

    /// The layers of the type the palette shows, drawn to their thicknesses in their materials' colours: a wall's from its exterior
    /// face to its interior one with its location line, where a click sets the line nearest it; a floor's, a roof's or a ceiling's
    /// from the top down. Without layers, a type is one layer of its thickness.
    fn layer_picture(&mut self, ui: &mut Ui, model: &Model) {
        let Some((category, name, ids)) = self.type_subject() else { return };
        let Some((.., thickness, layers)) = model.layered_types().find(|(c, n, ..)| *c == category && *n == name) else { return };
        // A curtain wall has no layers, only its panels and mullions, and stands on a face its pattern's editor doesn't move.
        if category == "wall" && model.types.wall.get(&name).is_some_and(|w| w.curtain.is_some()) {
            return;
        }
        if !LAYERED.contains(&category) || thickness.is_nan() || thickness <= 0.0 {
            return;
        }
        let colour = |l: &Layer| model.materials.get(&l.material).map(|m| egui::Color32::from_rgb(m.color[0], m.color[1], m.color[2]));
        let bands: Vec<(egui::Color32, f64)> = match layers {
            [] => vec![(pal().control, thickness)],
            layers => layers.iter().map(|l| (colour(l).unwrap_or(pal().control), l.thickness)).collect(),
        };
        let wall = category == "wall";
        let sense = if wall && !ids.is_empty() { Sense::click() } else { Sense::hover() };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), if wall { 40.0 } else { 64.0 }), sense);
        let label = t(if wall { msg!("Wall layers") } else { msg!("Layers, top down") });
        r.widget_info(|| WidgetInfo::labeled(if wall { Role::Button } else { Role::Label }, true, label));
        let p = ui.painter();
        let ink = Stroke::new(1.0, pal().icon);
        let mut at = 0.0;
        for (fill, t) in &bands {
            let (a, b) = ((at / thickness) as f32, ((at + t) / thickness) as f32);
            let band = match wall {
                true => Rect::from_x_y_ranges(rect.left() + a * rect.width()..=rect.left() + b * rect.width(), rect.y_range()),
                false => Rect::from_x_y_ranges(rect.x_range(), rect.top() + a * rect.height()..=rect.top() + b * rect.height()),
            };
            p.rect(band, 0.0, *fill, ink, StrokeKind::Inside);
            at += t;
        }
        if !wall {
            return;
        }
        // The line the selected walls share, dashed where it runs; a click puts it at the line nearest.
        let depth = |loc: Location| bimcraft_core::walls::depth(thickness, layers, loc);
        let x = |d: f64| rect.left() + (d / thickness) as f32 * rect.width();
        let json = self.elements_json(model, &ids);
        let shared: Vec<Location> = json.iter().map(|j| j["location"].as_str().and_then(Location::from_name).unwrap_or_default()).collect();
        if let Some(&loc) = shared.first().filter(|l| shared.iter().all(|m| m == *l)) {
            let line = [pos2(x(depth(loc)), rect.top() - 3.0), pos2(x(depth(loc)), rect.bottom() + 3.0)];
            p.extend(Shape::dashed_line(&line, Stroke::new(2.0, pal().accent_ink), 4.0, 3.0));
            ui.label(RichText::new(tf("Location line: {}", &[t(loc.label())])).color(pal().muted));
        }
        // That the picture is one to click, said under it as well as on hover.
        ui.label(RichText::new(t("Click to define location line")).small().color(pal().muted));
        let r = r.on_hover_text(t("Click where the location line should run"));
        if r.clicked()
            && let Some(at) = r.interact_pointer_pos()
        {
            let d = f64::from((at.x - rect.left()) / rect.width()) * thickness;
            let near = Location::ALL.into_iter().min_by(|a, b| (depth(*a) - d).abs().total_cmp(&(depth(*b) - d).abs()));
            if let Some(loc) = near {
                self.run("modify", json!({"ids": ids, "location": loc.name()}));
            }
        }
    }

    /// Which way the doors the palette shows open, as four plans of a door in its wall: as placed, its hand flipped, its facing
    /// flipped, both. The one they share is lit; a click sets their `flip_hand` and `flip_facing` to another.
    fn opening_picker(&mut self, ui: &mut Ui, model: &Model) {
        let Some(("door", _, ids)) = self.type_subject() else { return };
        // A door whose leaves slide, fold or stay put has no swing to show; its arrows on the plan turn it.
        let ids: Vec<Id> = ids
            .into_iter()
            .filter(|id| {
                matches!(model.elements.get(*id), Some(Element::Door(o)) if model.single_swing_door(o.family.as_deref(), &o.type_name)
                    && model.door_flips(o.family.as_deref(), &o.type_name) == Flips { hand: true, facing: true })
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let flag = |j: &Value, key: &str| j[key].as_bool().unwrap_or(false);
        let now: Vec<(bool, bool)> =
            self.elements_json(model, &ids).iter().map(|j| (flag(j, "flip_hand"), flag(j, "flip_facing"))).collect();
        let shared = now.first().copied().filter(|f| now.iter().all(|g| g == f));
        ui.label(RichText::new(t("Opens")).strong());
        let mut pick = None;
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0;
            for (label, hand, facing) in [
                (msg!("As placed"), false, false),
                (msg!("Flipped hand"), true, false),
                (msg!("Flipped facing"), false, true),
                (msg!("Flipped both"), true, true),
            ] {
                let (rect, r) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
                let on = shared == Some((hand, facing));
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, t(label)));
                let p = ui.painter();
                let (fill, edge) = if on { (pal().select_fill, pal().accent) } else { (pal().surface, pal().border) };
                p.rect(rect, 4.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
                // The wall across the tile with its opening in the middle; the leaf from its hinge and the arc it sweeps.
                let ink = Stroke::new(1.5, if on { pal().accent_ink } else { pal().icon });
                let (c, half) = (rect.center(), (w * 0.2).min(10.0));
                let wall = Stroke::new(3.0, ink.color);
                p.line_segment([pos2(rect.left() + 4.0, c.y), pos2(c.x - half, c.y)], wall);
                p.line_segment([pos2(c.x + half, c.y), pos2(rect.right() - 4.0, c.y)], wall);
                let (dx, sy) = (if hand { -1.0 } else { 1.0 }, if facing { 1.0 } else { -1.0 });
                let hinge = pos2(c.x - dx * half, c.y);
                let radius = 2.0 * half;
                p.line_segment([hinge, hinge + vec2(0.0, sy * radius)], ink);
                let arc = (0..=8).map(|k| {
                    let a = k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                    hinge + vec2(dx * radius * a.cos(), sy * radius * a.sin())
                });
                p.add(Shape::line(arc.collect(), Stroke::new(1.0, ink.color)));
                if r.on_hover_text(t(label)).clicked() {
                    pick = Some((hand, facing));
                }
            }
        });
        if let Some((hand, facing)) = pick {
            self.run("flip", json!({"ids": ids, "hand": hand, "facing": facing}));
        }
    }

    /// The element Override Instance Layers gives layers of its own: the one selected, if its kind has any; else why not.
    pub(crate) fn instance_layers_subject(&self) -> Result<Id, String> {
        let [id] = self.selection.as_slice() else {
            return Err(t("Select one element to give it its own layers").to_string());
        };
        let m = &self.session.model;
        match m.elements.get(*id) {
            Some(Element::Floor(_) | Element::Ceiling(_)) => Ok(*id),
            Some(Element::Wall(w)) if curtain_type(m, &w.type_name) => Err(t("A curtain wall has no layers").to_string()),
            Some(Element::Wall(_)) => Ok(*id),
            Some(e @ (Element::StructuralColumn(_) | Element::Beam(_))) => m.member_finish_refusal_at(*id, e).map_or(Ok(*id), Err),
            _ => Err(t("Only a wall, a floor, a ceiling, a beam or a structural column takes layers of its own").to_string()),
        }
    }

    /// Override Instance Layers' dialog on the element selected, over the window whether or not Properties is on screen.
    pub(crate) fn instance_layers_window(&mut self, ctx: &Context) {
        let model = Arc::clone(&self.session.model);
        if let Some(id) = self.instance_layers_asked.take() {
            match model.elements.get(id) {
                Some(Element::Ceiling(_)) => self.open_ceiling_instance_composition(ctx, &model, id),
                Some(Element::Floor(_)) => self.open_floor_instance_composition(ctx, &model, id),
                Some(Element::Wall(_)) => self.open_wall_instance_composition(ctx, &model, id),
                Some(_) => self.open_member_instance_composition(ctx, &model, id),
                None => {}
            }
        }
        let [id] = self.selection.as_slice() else { return };
        let id = *id;
        match model.elements.get(id) {
            Some(Element::Ceiling(_)) => self.ceiling_instance_composition_dialog(ctx, &model, id),
            Some(Element::Floor(_)) => self.floor_instance_composition_dialog(ctx, &model, id),
            Some(Element::Wall(_)) => self.wall_instance_composition_dialog(ctx, &model, id),
            Some(Element::StructuralColumn(_) | Element::Beam(_)) => self.member_instance_composition_dialog(ctx, &model, id),
            _ => {}
        }
    }

    /// Writes the regions edited in a composition dialog's sitting, in phase order,
    /// through `room_outline`: a room's region by its room, the rest as the rest, a
    /// drawn finish region by its name, each with its own build-up or null to use the
    /// element's composition again. Earlier phases first, so a later phase's snapshot
    /// is cloned from the division as the earlier edits left it, whichever order the
    /// designer configured them in.
    fn run_region_edits(&mut self, model: &Model, id: Id, edits: &[RegionCompositionEdit]) {
        for edit in edits {
            let layers = edit.layers.as_ref().map_or(json!(null), |layers| json!(layers));
            let params = if let Some(face) = edit.key.face {
                let room = edit.key.room.and_then(|guid| model.elements.id(guid)).map_or(json!(null), |room| json!(room));
                json!({"id": id, "phase": edit.phase, "room": room, "face": face.word(), "layers": layers})
            } else if let Some(name) = &edit.key.name {
                json!({"id": id, "phase": edit.phase, "region": name, "layers": layers})
            } else if let Some(room) = edit.key.room.and_then(|guid| model.elements.id(guid)) {
                json!({"id": id, "phase": edit.phase, "room": room, "layers": layers})
            } else {
                json!({"id": id, "phase": edit.phase, "room": null, "layers": layers})
            };
            self.run("room_outline", params);
        }
    }

    /// The rooms of the view on screen standing in `phase`, by name: only the
    /// plan's level, and only what its crop shows where it is cropped. None
    /// where the view on screen is no plan — a section, a 3D view, a schedule —
    /// which lists no room at all rather than every room of the project, as the
    /// screen did when it listed the whole project in whatever view it opened.
    fn rooms_in_active_view(&self, model: &Model, phase: &str) -> Option<Vec<RoomInView>> {
        if !self.in_floor_plan() {
            return None;
        }
        let key = self.plan_key()?;
        let level = self.plan_level()?;
        let crop = model.crop_of(key);
        let at = model.phases.iter().position(|p| p == phase)?;
        let mut rooms: Vec<RoomInView> = model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Room(room) => {
                    let status = bimcraft_core::phasing::status(model, e, at)?;
                    let boundary = room_in_plan(model, level, crop, *id, room, phase)?;
                    let name = if room.name.trim().is_empty() { t("Room").to_string() } else { room.name.clone() };
                    let label = if room.number.trim().is_empty() { name } else { format!("{name} {}", room.number) };
                    let measured = model.room_region_in_phase(room, model.room_area, Some(phase));
                    Some(RoomInView { id: *id, label, status, boundary, measured })
                }
                _ => None,
            })
            .collect();
        rooms.sort_by(|a, b| a.label.cmp(&b.label).then(a.id.cmp(&b.id)));
        Some(rooms)
    }

    /// Room Merge & Cut's own button, and the room's Properties button of the same
    /// name: one screen for the rooms and open areas of the view on screen,
    /// opened on the area and its perimeter, in the Rooms column, on the selected room
    /// where it stands in that view, else the first room of the view in the
    /// phase shown. A room outside the view on screen is never the one opened
    /// on: the screen is about the area seen, demarcated in that view. Looking
    /// writes nothing; no snapshot is cut until an edit is applied.
    pub(crate) fn open_room_merge_cut(&mut self, _ctx: &Context, room: Option<Id>) {
        let model = Arc::clone(&self.session.model);
        let phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        let rooms = self.rooms_in_active_view(&model, &phase).unwrap_or_default();
        let id = match room {
            // Asked for a room: that one, where the view on screen shows it;
            // outside the view, none is picked in its place without a word.
            Some(room) => rooms.iter().find(|r| r.id == room).map(|r| r.id),
            None => rooms.first().map(|r| r.id),
        };
        self.room_finishes_dialog = Some(RoomMergeCutDialog {
            id,
            phase,
            surface: None,
            layers: Vec::new(),
            own: false,
            held: false,
            seed: Vec::new(),
            entered: (false, Vec::new()),
            edits: Vec::new(),
        });
    }

    /// The one screen — Rooms and Surface in one column, Finishing beside
    /// them — in two
    /// steps, in a floor plan alone and in the view's own phase: the plan
    /// represents a phase, and the rooms and surfaces are that phase's. Step
    /// 1, in the Rooms column, checks the area: the rooms of the view on
    /// screen — only those, on the plan's level and inside its crop, in a
    /// combo as the phase is picked elsewhere — the boundary of the room
    /// picked, closed or not, with its area and perimeter, demarcated in the
    /// view. Nothing is created or drawn here: where the boundary does not
    /// close, the screen says what is missing and names the Room or Room
    /// Separator tool that closes it in the view. Step 2, only with a
    /// boundary closed, enables the Surface and Finishing columns: the faces
    /// bounding the room — floor, ceiling, each wall stretch face, each beam
    /// and column side facing it — configured here once per room and applied
    /// together, unifying the new area's finishing by the room's perimeter;
    /// the surface picked is lit in the view, a floor or ceiling region from
    /// the division as calculated there, before anything is written. An
    /// element's own dialog configures only that element; a room's finishes
    /// are configured only here, in the lettering and buttons of the Edit
    /// Instance Composition dialogs. The footer with Apply and Cancel is
    /// always in sight: the body scrolls above it, each column in its own
    /// scroll, and the window is never larger than the screen it opens on.
    pub(crate) fn room_merge_cut_dialog(&mut self, ctx: &Context, model: &Model) {
        let Some(mut dialog) = self.room_finishes_dialog.take() else { return };
        let mut apply = false;
        let mut cancel = false;
        // A room picked in the combo is taken up after the window is drawn:
        // the boundary and surfaces are read for the room the frame began
        // with, and changing it under them mid-frame would leave the columns
        // reading one room's surfaces into another's.
        let mut pending_room: Option<Id> = None;
        let strong = model.material_priorities;
        let view_title = self.view_title(self.sheet);
        // What a room or separator drawn now is made in: the phase of the view
        // on screen, whatever phase this screen is showing.
        let view_phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        // The plan represents a phase: the screen is in the view's phase,
        // following it where the view's phase changes under it, the surface
        // picked let go with its edit held in the sitting.
        if dialog.phase != view_phase {
            room_surface_leave(&mut dialog);
            dialog.phase = view_phase.clone();
            dialog.surface = None;
        }
        let rooms_in_view = self.rooms_in_active_view(model, &dialog.phase);
        let in_plan = rooms_in_view.is_some();
        let rooms = rooms_in_view.unwrap_or_default();
        // The room picked, where the view on screen still shows it. Switching
        // view keeps the sitting and its edits; the room is simply not picked
        // here until a view shows it again, and no other room is put in its
        // place without a word.
        let current = rooms.iter().find(|r| Some(r.id) == dialog.id).cloned();
        let closed = current.as_ref().is_some_and(|r| r.boundary.is_some());
        if !closed && dialog.surface.is_some() {
            // Finishes need a closed boundary in the phase: the surface picked
            // is let go, its edit held in the sitting, until the area is
            // defined again in the Rooms column.
            room_surface_leave(&mut dialog);
            dialog.surface = None;
        }
        // Floor and ceiling first, the easier surfaces: wall, column and
        // beam faces follow once these stand. The note at the top of the
        // screen says so, and no other surface is listed meanwhile.
        let surfaces = match &current {
            Some(room) if closed => bimcraft_core::room_outline::room_surfaces(model, room.id, &dialog.phase)
                .into_iter()
                .filter(|surface| matches!(surface.kind, RoomSurfaceKind::Floor | RoomSurfaceKind::Ceiling))
                .collect(),
            _ => Vec::new(),
        };
        // Modal, as the Edit Instance Composition dialogs are, and the
        // same size: nothing outside it takes a click until it closes, so
        // the perimeter is drawn in the view before it opens or after it
        // closes, and the surface lit behind it is seen, not clicked.
        let modal = Modal::new(UiId::unique("room-merge-cut-window"), t("Room Merge & Cut"))
            .icon(Icon::RoomMergeCut)
            .width(630.0 + if strong { typeprops::PRIORITY } else { 0.0 })
            .over_the_window()
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    // Compact: the window took nearly the whole height of the
                    // screen, mostly white space between options.
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(
                        RichText::new(t("Note: This is a development feature. Only floor and ceiling is working at this moment."))
                            .strong()
                            .color(ui.visuals().error_fg_color),
                    );
                    ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tf("View: {}", &[&view_title])).strong());
                    ui.separator();
                    ui.label(tf("Phase: {}", &[&dialog.phase]));
                    ui.separator();
                    ui.label(RichText::new(t("1 — Area and perimeter")).strong());
                    ui.label(RichText::new("›").color(pal().muted));
                    let finishes = RichText::new(t("2 — Finishes"));
                    ui.label(if closed { finishes.strong() } else { finishes.color(pal().muted) })
                        .on_hover_text(t("Finishes enable once the boundary closes in this phase: check the area in the Rooms column first."));
                });
                ui.separator();
                // The body scrolls above a footer that is always in sight: its
                // height is what the window leaves once the footer is reserved,
                // so shrinking the window shrinks the body, never the footer
                // off the screen.
                if !in_plan {
                    // The view changed away from a floor plan with the screen
                    // open: the columns disable with the reason, no room of
                    // the project is listed, and the sitting — edits included
                    // — is kept for the floor plan, or applied or cancelled
                    // in the footer below.
                    ui.label(
                        RichText::new(tf(
                            "{} is not a floor or ceiling plan. Room Merge & Cut works in a floor or ceiling plan: open the plan of the level whose rooms are to be finished. Nothing edited in this sitting is lost.",
                            &[&view_title],
                        ))
                        .strong()
                        .color(ui.visuals().error_fg_color),
                    );
                }
                // No scroll of the whole body: each column scrolls in
                // itself, so the window stays the size it opened and the
                // footer below is always in sight.
                ui.add_enabled_ui(in_plan, |ui| {
                        ui.vertical(|ui| {
                            // Rooms: the rooms and open areas of the view on
                            // screen, and no others, with step 1 — the area and
                            // its perimeter — under the list, in this column.
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(t("Rooms")).strong());
                                ui.label(RichText::new(tf("in {}", &[&view_title])).small().color(pal().muted));
                                // The rooms of this view alone, in a combo as the
                                // phase is picked: no long list of the project.
                                let room_text = |room: &RoomInView| match &room.measured {
                                    Some(region) => {
                                        let (area, unit) = model.area(region.area().max(0.0));
                                        format!("{} — {area:.2} {unit}", room.label)
                                    }
                                    None => format!("{} — {}", room.label, t("no boundary")),
                                };
                                let picked_text = current.as_ref().map_or_else(|| t("Pick a room").to_string(), room_text);
                                let mut picked = dialog.id;
                                egui::ComboBox::from_id_salt("room-merge-cut-room")
                                    .selected_text(picked_text)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        if rooms.is_empty() {
                                            ui.label(tf(
                                                "No room of this view stands in {}. Place a room with the Room tool in the view; delimit an open area with the Room Separator tool and place a room in it.",
                                                &[&dialog.phase],
                                            ));
                                        }
                                        for room in &rooms {
                                            ui.selectable_value(&mut picked, Some(room.id), room_text(room));
                                        }
                                    });
                                if picked != dialog.id
                                    && let Some(room) = picked
                                {
                                    pending_room = Some(room);
                                }
                                if !in_plan {
                                    return;
                                }
                                if let Some(room) = &current {
                                    let status = match room.status {
                                        bimcraft_core::phasing::Status::New => t("new in this phase"),
                                        bimcraft_core::phasing::Status::Existing => t("existing in this phase"),
                                        bimcraft_core::phasing::Status::Demolished => t("demolished in this phase"),
                                        bimcraft_core::phasing::Status::Temporary => t("made and demolished in this phase"),
                                    };
                                    ui.label(tf("{} — {}, in {}", &[&room.label, status, &dialog.phase]));
                                    match &room.boundary {
                                        Some(region) => {
                                            // Two areas, each named on the base the
                                            // project measures rooms by (Room Area
                                            // Computation): the room's, as its tag
                                            // shows it, and the floor cell's, where
                                            // the slab is cut on that same base.
                                            let measured = room.measured.as_ref().unwrap_or(region);
                                            let (area, unit) = model.area(measured.area().max(0.0));
                                            let area = format!("{area:.2} {unit}");
                                            let perimeter = model.length(measured.perimeter());
                                            let (cell, cell_unit) = model.area(region.area().max(0.0));
                                            let cell = format!("{cell:.2} {cell_unit}");
                                            let base = match model.room_area {
                                                bimcraft_core::model::RoomArea::Centre => t("at the wall centre lines"),
                                                bimcraft_core::model::RoomArea::Finish => t("at the finished faces"),
                                                bimcraft_core::model::RoomArea::Wall => t("by wall"),
                                            };
                                            ui.label(
                                                RichText::new(tf(
                                                    "Boundary closed in {}: room area {}, perimeter {}; floor cell {} {}. It is demarcated in the view.",
                                                    &[&dialog.phase, &area, &perimeter, base, &cell],
                                                ))
                                                .strong(),
                                            );
                                        }
                                        None => {
                                            ui.label(
                                                RichText::new(tf("No boundary closes this room in {}.", &[&dialog.phase]))
                                                    .strong()
                                                    .color(ui.visuals().error_fg_color),
                                            );
                                        }
                                    }
                                }
                                ui.separator();
                                // Surface, under the room's description in
                                // this same column: what bounds the room
                                // picked, enabled only with its boundary
                                // closed in the phase. Below the description
                                // there was empty column; a third column
                                // beside it only stretched the window over
                                // the project.
                                ui.label(RichText::new(t("Surface")).strong());
                                match &current {
                                    Some(room) if closed => {
                                        let id = room.id;
                                // A floor or ceiling in more than one element at the
                                // room's limit — the bathroom in two slabs — is said
                                // plainly, each part with its area and their total
                                // against the room's, so which part is remodelled is
                                // known before it is picked; the part picked lights
                                // in the view.
                                for (kind, template) in [
                                    (
                                        RoomSurfaceKind::Floor,
                                        "This room's floor is in {} elements at the same level: {} — {} {} together, of the room's {} {}. Every part lights in the view, and the finishing is unified over the whole room: editing one part gives every part the same layers.",
                                    ),
                                    (
                                        RoomSurfaceKind::Ceiling,
                                        "This room's ceiling is in {} elements at the same level: {} — {} {} together, of the room's {} {}. Every part lights in the view, and the finishing is unified over the whole room: editing one part gives every part the same layers.",
                                    ),
                                ] {
                                    let parts: Vec<&RoomSurface> = surfaces.iter().filter(|s| s.kind == kind).collect();
                                    if parts.len() > 1 {
                                        let total: f64 = parts.iter().map(|s| s.area).sum();
                                        let (total, unit) = model.area(total);
                                        let room_area = room.measured.as_ref().map_or(0.0, |r| r.area().max(0.0));
                                        let (room_area, _) = model.area(room_area);
                                        let each: Vec<String> = parts
                                            .iter()
                                            .map(|s| {
                                                let (area, unit) = model.area(s.area);
                                                format!("#{} {area:.2} {unit}", s.element)
                                            })
                                            .collect();
                                        ui.label(
                                            RichText::new(tf(
                                                template,
                                                &[
                                                    &parts.len().to_string(),
                                                    &each.join(" + "),
                                                    &format!("{total:.2}"),
                                                    unit,
                                                    &format!("{room_area:.2}"),
                                                    unit,
                                                ],
                                            ))
                                            .small()
                                            .color(pal().muted),
                                        );
                                    }
                                }
                                ScrollArea::vertical()
                                    .id_salt("room-merge-cut-surfaces")
                                    .max_height(96.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        if surfaces.is_empty() {
                                            ui.label(t(
                                                "No surface bounds this room in this phase. Read its boundary in the Rooms column.",
                                            ));
                                        }
                                        let mut group = "";
                                        let mut shown_slab: Vec<RoomSurfaceKind> = Vec::new();
                                        for surface in &surfaces {
                                            // The room's floor is one surface, in however
                                            // many elements, and its ceiling likewise:
                                            // one row each, the parts' areas summed and
                                            // their ids named, every part lit together
                                            // and the finishing applied to all of them.
                                            if matches!(surface.kind, RoomSurfaceKind::Floor | RoomSurfaceKind::Ceiling) {
                                                if shown_slab.contains(&surface.kind) {
                                                    continue;
                                                }
                                                shown_slab.push(surface.kind);
                                            }
                                            let heading = match surface.kind {
                                                RoomSurfaceKind::Floor => "Floor",
                                                RoomSurfaceKind::Ceiling => "Ceiling",
                                                RoomSurfaceKind::Wall(_) => "Walls",
                                                RoomSurfaceKind::Member(_) => "Beams and columns",
                                            };
                                            if heading != group {
                                                group = heading;
                                                ui.label(RichText::new(t(heading)).small().color(pal().muted));
                                            }
                                            let key = RoomSurfaceKey::of(surface);
                                            let mut label = room_surface_label(model, surface);
                                            if matches!(surface.kind, RoomSurfaceKind::Floor | RoomSurfaceKind::Ceiling) {
                                                let parts: Vec<&RoomSurface> =
                                                    surfaces.iter().filter(|s| s.kind == surface.kind).collect();
                                                if parts.len() > 1 {
                                                    let total: f64 = parts.iter().map(|s| s.area).sum();
                                                    let (total, unit) = model.area(total);
                                                    let ids: Vec<String> =
                                                        parts.iter().map(|s| format!("#{}", s.element)).collect();
                                                    label = format!("{label} + {} — {total:.2} {unit} together", ids[1..].join(" + "));
                                                }
                                            }
                                            if dialog.edits.iter().any(|edit| {
                                                edit.room == id && edit.phase == dialog.phase && edit.key == key && edit.layers.is_some()
                                            }) || (dialog.surface.as_ref() == Some(&key) && dialog.own)
                                            {
                                                label = tf("{} — own composition", &[&label]);
                                            }
                                            if surface.held {
                                                label = tf("{} — held, no finish", &[&label]);
                                            }
                                            if ui.selectable_label(dialog.surface.as_ref() == Some(&key), label).clicked()
                                                && dialog.surface.as_ref() != Some(&key)
                                            {
                                                room_surface_leave(&mut dialog);
                                                room_surface_enter(model, id, &dialog.phase.clone(), &key, &mut dialog);
                                            }
                                        }
                                    });
                                    }
                                    _ => {
                                        ui.label(
                                            RichText::new(t(
                                                "No surface yet: check the area in the Rooms column first. Once the boundary closes in this phase, the floor and the ceiling of the room are picked here, each lit in the view as it is picked.",
                                            ))
                                            .small()
                                            .color(pal().muted),
                                        );
                                    }
                                }
                            });
                            ui.separator();
                            // Finishing: the layers of the surface picked.
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(t("Finishing")).strong());
                                match &current {
                                    Some(room) if closed => {
                                        let id = room.id;
                                if surfaces.is_empty() {
                                    return;
                                }
                                if dialog.surface.as_ref().is_some_and(|key| {
                                    !surfaces.iter().any(|surface| RoomSurfaceKey::of(surface) == *key)
                                }) {
                                    // The surface picked is no longer one of this room's
                                    // in this phase — a limit moved under it. Its edit
                                    // is held in the sitting; another surface is picked
                                    // below instead of editing a surface that is gone.
                                    room_surface_leave(&mut dialog);
                                    dialog.surface = None;
                                }
                                if dialog.surface.is_none()
                                    && let Some(first) = surfaces.first()
                                {
                                    let key = RoomSurfaceKey::of(first);
                                    room_surface_enter(model, id, &dialog.phase.clone(), &key, &mut dialog);
                                }
                                if dialog.held {
                                    ui.label(
                                        RichText::new(t(
                                            "This face is held against a wall or a floor in this phase and takes no finish here. Demolish what holds it and set the finish in the phase the face stands free.",
                                        ))
                                        .small()
                                        .color(pal().muted),
                                    );
                                } else if dialog.own {
                                    ui.label(RichText::new(t("This surface has its own composition.")).small().color(pal().muted));
                                    if ui.button(t("Restore Original Layers")).clicked() {
                                        dialog.own = false;
                                        dialog.layers = dialog.seed.clone();
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(t("This surface uses the element's composition.")).small().color(pal().muted),
                                    );
                                    if ui.button(t("Give this surface its own composition")).clicked() {
                                        dialog.own = true;
                                    }
                                }
                                ui.separator();
                                if dialog.layers.is_empty() {
                                    ui.label(t("No layers. Add a layer to define this surface's finish."));
                                }
                                let editable = dialog.own && !dialog.held;
                                let mut remove = None;
                                let mut move_up = None;
                                let mut move_down = None;
                                let last = dialog.layers.len().saturating_sub(1);
                                let finish_only = matches!(
                                    dialog.surface.as_ref().map(|key| key.kind),
                                    Some(RoomSurfaceKind::Wall(_) | RoomSurfaceKind::Member(_))
                                );
                                ui.add_enabled_ui(editable, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("room-merge-cut-layers")
                                        .max_height(180.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            egui::Grid::new(("room-merge-cut-layers", id))
                                                .num_columns(if strong { 5 } else { 4 })
                                                .striped(true)
                                                .spacing(vec2(8.0, 4.0))
                                                .show(ui, |ui| {
                                                    let function = ui.label(RichText::new(t("Function")).color(pal().muted));
                                                    let material = ui.label(RichText::new(t("Material")).color(pal().muted));
                                                    if strong {
                                                        ui.label(RichText::new(t("Priority")).color(pal().muted));
                                                    }
                                                    let thickness = ui.label(RichText::new(t("Thickness (mm)")).color(pal().muted));
                                                    ui.label("");
                                                    ui.end_row();
                                                    for (index, layer) in dialog.layers.iter_mut().enumerate() {
                                                        let c = egui::ComboBox::from_id_salt(("room-merge-cut-function", id, index))
                                                            .selected_text(match layer.function {
                                                                Function::Structure => t("Structure"),
                                                                Function::Substrate => t("Substrate"),
                                                                Function::Thermal => t("Thermal"),
                                                                Function::Membrane => t("Membrane"),
                                                                Function::Finish => t("Finish"),
                                                            })
                                                            .width(110.0)
                                                            .show_ui(ui, |ui| {
                                                                for function in Function::ALL {
                                                                    if finish_only && function == Function::Structure {
                                                                        continue;
                                                                    }
                                                                    let label = match function {
                                                                        Function::Structure => t("Structure"),
                                                                        Function::Substrate => t("Substrate"),
                                                                        Function::Thermal => t("Thermal"),
                                                                        Function::Membrane => t("Membrane"),
                                                                        Function::Finish => t("Finish"),
                                                                    };
                                                                    ui.selectable_value(&mut layer.function, function, label);
                                                                }
                                                            });
                                                        c.response.labelled_by(function.id);
                                                        let c = egui::ComboBox::from_id_salt(("room-merge-cut-material", id, index))
                                                            .selected_text(
                                                                if layer.material.is_empty() { t("(none)") } else { layer.material.as_str() },
                                                            )
                                                            .width(150.0)
                                                            .show_ui(ui, |ui| {
                                                                ui.selectable_value(&mut layer.material, String::new(), t("(none)"));
                                                                for material in model.materials.keys() {
                                                                    ui.selectable_value(&mut layer.material, material.clone(), material);
                                                                }
                                                            });
                                                        c.response.labelled_by(material.id);
                                                        if strong {
                                                            typeprops::priority_label(ui, model, &layer.material, bimcraft_core::priority::UNSET);
                                                        }
                                                        ui.add_sized(
                                                            [70.0, ui.spacing().interact_size.y],
                                                            egui::DragValue::new(&mut layer.thickness).speed(0.5).range(0.0..=5000.0),
                                                        )
                                                        .labelled_by(thickness.id);
                                                        ui.horizontal(|ui| {
                                                            if ui
                                                                .add_enabled(index > 0, egui::Button::new("↑").small())
                                                                .on_hover_text(t("Move layer up"))
                                                                .clicked()
                                                            {
                                                                move_up = Some(index);
                                                            }
                                                            if ui
                                                                .add_enabled(index < last, egui::Button::new("↓").small())
                                                                .on_hover_text(t("Move layer down"))
                                                                .clicked()
                                                            {
                                                                move_down = Some(index);
                                                            }
                                                            if ui.button(t("Remove")).clicked() {
                                                                remove = Some(index);
                                                            }
                                                        });
                                                        ui.end_row();
                                                    }
                                                });
                                        });
                                });
                                if (remove.is_some() || move_up.is_some() || move_down.is_some())
                                    && composition_act_once(ui.ctx(), "room-merge-cut-acted", id)
                                {
                                    if let Some(index) = remove.filter(|i| *i < dialog.layers.len()) {
                                        dialog.layers.remove(index);
                                    }
                                    if let Some(index) = move_up.filter(|i| *i > 0 && *i < dialog.layers.len()) {
                                        dialog.layers.swap(index, index - 1);
                                    }
                                    if let Some(index) = move_down.filter(|i| *i + 1 < dialog.layers.len()) {
                                        dialog.layers.swap(index, index + 1);
                                    }
                                }
                                if ui.add_enabled(editable, egui::Button::new(t("Add Layer"))).clicked()
                                    && composition_act_once(ui.ctx(), "room-merge-cut-acted", id)
                                {
                                    if dialog.layers.is_empty() && !finish_only {
                                        let thickness = match dialog.surface.as_ref().and_then(|key| model.elements.get(key.element)) {
                                            Some(Element::Floor(floor)) => {
                                                model.types.floor.get(&floor.type_name).map_or(200.0, |ty| ty.thickness)
                                            }
                                            Some(Element::Ceiling(ceiling)) => {
                                                model.types.ceiling.get(&ceiling.type_name).map_or(200.0, |ty| ty.thickness)
                                            }
                                            _ => 200.0,
                                        };
                                        dialog.layers.push(Layer {
                                            function: Function::Structure,
                                            material: String::new(),
                                            thickness,
                                            ..Default::default()
                                        });
                                    } else {
                                        let material =
                                            model.materials.keys().next().cloned().unwrap_or_else(|| "New Material".into());
                                        dialog.layers
                                            .push(Layer { function: Function::Finish, material, thickness: 10.0, ..Default::default() });
                                    }
                                }
                                    }
                                    _ => {
                                        ui.label(
                                            RichText::new(t(
                                                "Nothing to finish yet: the finishing of a surface is configured here once the boundary closes and a surface is picked.",
                                            ))
                                            .small()
                                            .color(pal().muted),
                                        );
                                    }
                                }
                            });
                        });
                });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add(crate::popup::primary(t("Apply"))).clicked();
                    });
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if let Some(room) = pending_room {
            room_surface_leave(&mut dialog);
            dialog.id = Some(room);
            dialog.surface = None;
        }
        if apply {
            room_surface_leave(&mut dialog);
            // Edits grouped by room: one sitting may configure several rooms.
            let mut by_room: Vec<(Id, Vec<Value>)> = Vec::new();
            for edit in &dialog.edits {
                let value = json!({
                    "element": edit.key.element,
                    "surface": edit.key.kind.word(),
                    "span": edit.key.span,
                    "phase": edit.phase,
                    "layers": edit.layers.as_ref().map_or(json!(null), |layers| json!(layers)),
                });
                match by_room.iter_mut().find(|(room, _)| *room == edit.room) {
                    Some((_, edits)) => edits.push(value),
                    None => by_room.push((edit.room, vec![value])),
                }
            }
            let mut done = true;
            for (room, edits) in by_room {
                if self.run("room_finishes", json!({"id": room, "phase": dialog.phase, "edits": edits})).is_none() {
                    done = false;
                    break;
                }
            }
            if done {
                return;
            }
            // Refused: the sitting stays open with its edits, to be put right.
            if let (Some(id), Some(key)) = (dialog.id, dialog.surface.clone()) {
                room_surface_enter(model, id, &dialog.phase.clone(), &key, &mut dialog);
            }
        }
        if !cancel {
            self.room_finishes_dialog = Some(dialog);
        }
    }

    /// Opens the instance-scoped composition dialog, seeded from the effective build-up at the active phase.
    fn open_floor_instance_composition(&mut self, _ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Floor(floor)) = model.elements.get(id) else { return };
        let Some(floor_type) = model.types.floor.get(&floor.type_name) else { return };
        let phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        // Configuring the floor's behaviour across its phases happens in this one
        // sitting, from whichever view the floor stands in, in whatever order the
        // designer visits the phases; Apply writes the phases edited. Only layers, or
        // the structure whole, as a ceiling is configured.
        let mut draft = FloorCompositionDraft::default();
        let (layers, top_offset, framing) = draft.enter(floor, &model.phases, &phase, floor_type);
        let effective_top = model.floor_top_offset_at(floor, Some(&phase));
        let regions = RegionChoice::default();
        self.floor_composition_dialog = Some(FloorCompositionDialog {
            id,
            phase,
            layers,
            top: (top_offset.is_some(), top_offset.unwrap_or(effective_top)),
            framing,
            draft,
            regions,
        });
    }

    /// A modal editor for one Floor occurrence. It deliberately does not reuse Edit Type: the command writes a
    /// phase snapshot to this Floor ID only, leaving the shared FloorType untouched.
    fn floor_instance_composition_dialog(&mut self, ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Floor(floor)) = model.elements.get(id) else { return };
        let Some(floor_type) = model.types.floor.get(&floor.type_name) else { return };
        let Some(mut dialog) = self.floor_composition_dialog.take().filter(|d| d.id == id) else { return };
        if !model.phases.contains(&dialog.phase) {
            dialog.phase = model.phases.last().cloned().unwrap_or_default();
            let (layers, top_offset, framing) = dialog.draft.enter(floor, &model.phases, &dialog.phase.clone(), floor_type);
            dialog.layers = layers;
            dialog.top = (top_offset.is_some(), top_offset.unwrap_or(floor.offset));
            dialog.framing = framing;
        }
        let mut phase = dialog.phase.clone();
        let mut layers = dialog.layers.clone();
        let mut top = dialog.top;
        let mut framing = dialog.framing.clone();
        let mut draft = dialog.draft.clone();
        let mut regions = dialog.regions.clone();
        let element = model.elements.get(id).cloned();
        let mut apply = false;
        let mut cancel = false;
        let mut phase_changed = false;
        let mut previous_phase = String::new();

        // As Type Properties, it says how strong each material is while the project goes by priorities.
        let strong = model.material_priorities;
        // Modal, as Type Properties is: nothing outside it takes a click until it closes.
        let modal = Modal::new(UiId::unique(("floor-instance-composition-window", id)), t("Instance Floor Layers"))
            .icon(Icon::Floor)
            .width(630.0 + if strong { typeprops::PRIORITY } else { 0.0 })
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(tf("Floor ID: {}", &[&id.to_string()])).strong());
                    ui.label(tf("Type: {} (shared type is not modified)", &[&floor.type_name]));
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(t("Apply from phase"));
                        previous_phase = phase.clone();
                        egui::ComboBox::from_id_salt(("instance-composition-phase", id))
                            .selected_text(if phase.is_empty() { t("No phase") } else { phase.as_str() })
                            .show_ui(ui, |ui| {
                                for candidate in &model.phases {
                                    ui.selectable_value(&mut phase, candidate.clone(), candidate);
                                }
                            });
                        phase_changed = previous_phase != phase;
                    });
                    if phase_changed {
                        // Whatever order the phases are visited in: the phase left
                        // behind is held only where the designer changed it, and the
                        // phase entered is seeded afresh from the phases edited so
                        // far — a whole build-up marked demolished in an earlier one
                        // leaves this list empty, for the designer to create the new
                        // structure in, with no implicit structure seeded in its place.
                        // A region being shown is left the same way and entered again
                        // in the phase entered, where that region stands there; where
                        // it does not, the whole element is shown instead.
                        if let Some(key) = regions.key.clone() {
                            regions.draft.leave(&previous_phase, &key, regions.own, layers.clone());
                            let (seeded, top_offset, seeded_framing) = draft.enter(floor, &model.phases, &phase.clone(), floor_type);
                            framing = seeded_framing;
                            let effective_top = model.floor_top_offset_at(floor, Some(&phase));
                            top = (top_offset.is_some(), top_offset.unwrap_or(effective_top));
                            regions.element_seed = seeded.clone();
                            let standing = element.as_ref().filter(|element| {
                                bimcraft_core::room_outline::regions_at(model, element, Some(&phase))
                                    .is_some_and(|regions| regions.iter().any(|region| key.matches(region)))
                            });
                            if let Some(element) = standing {
                                let (own, seeded) =
                                    regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                                regions.own = own;
                                layers = seeded;
                            } else {
                                regions.key = None;
                                layers = seeded;
                            }
                        } else {
                            draft.leave(FloorComposition {
                                phase: previous_phase.clone(),
                                layers: layers.clone(),
                                top_offset: top.0.then_some(top.1),
                                framing: framing.clone(),
                            });
                            let (seeded, top_offset, seeded_framing) = draft.enter(floor, &model.phases, &phase.clone(), floor_type);
                            layers = seeded;
                            framing = seeded_framing;
                            let effective_top = model.floor_top_offset_at(floor, Some(&phase));
                            top = (top_offset.is_some(), top_offset.unwrap_or(effective_top));
                        }
                    }

                    let is_custom = floor.snapshot_at(&model.phases, &phase).is_some()
                        || draft.edited_at_or_before(&model.phases, &phase)
                        || draft.changed(&FloorComposition {
                            phase: phase.clone(),
                            layers: layers.clone(),
                            top_offset: top.0.then_some(top.1),
                            framing: framing.clone(),
                        });
                    if regions.key.is_none() {
                        ui.label(
                            RichText::new(if is_custom {
                                t("Instance-specific layers")
                            } else {
                                t("Inherited from Floor Type until applied")
                            })
                            .small()
                            .color(pal().muted),
                        );
                    }
                    ui.separator();
                    // The top's height over the level in this phase: unchecked, the structure stands where it was
                    // drawn and the build-up above it grows up — ceramic over an existing floor raises the top,
                    // demolishing back to concrete lowers it. Checked, the designer sets the finished top itself.
                    // The whole element's alone: a region has no top offset of its own.
                    if regions.key.is_none() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut top.0, t("Top offset from level (mm)"));
                        ui.add_enabled(top.0, egui::DragValue::new(&mut top.1).speed(0.5).range(-5000.0..=5000.0));
                        if !top.0 {
                            ui.label(
                                RichText::new(t("the structure stands, the finish grows up"))
                                    .small()
                                    .color(pal().muted),
                            );
                        }
                    });
                    ui.separator();
                    }
                    if layers.is_empty() {
                        ui.label(t("No layers. Add a layer to define this floor build-up."));
                    }
                    let mut remove = None;
                    let mut move_up = None;
                    let mut move_down = None;
                    // One line per layer, in columns as Edit Type lays a type's layers out: the same
                    // widths, the thickness field sized as there, and the actions as small buttons in
                    // one cell, so every control in a row stands on the same line.
                    let last = layers.len().saturating_sub(1);
                    // A region using the element's composition shows it, uneditable,
                    // until it is given its own above.
                    ui.add_enabled_ui(regions.key.is_none() || regions.own, |ui| {
                    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new(("instance-floor-layers", id))
                            .num_columns(if strong { 7 } else { 6 })
                            .striped(true)
                            .spacing(vec2(8.0, 4.0))
                            .show(ui, |ui| {
                                let function = ui.label(RichText::new(t("Function")).color(pal().muted));
                                let material = ui.label(RichText::new(t("Material")).color(pal().muted));
                                if strong {
                                    ui.label(RichText::new(t("Priority")).color(pal().muted));
                                }
                                let thickness = ui.label(RichText::new(t("Thickness (mm)")).color(pal().muted));
                                ui.label(RichText::new(t("New")).color(pal().muted));
                                ui.label(RichText::new(t("Demolish")).color(pal().muted));
                                ui.label("");
                                ui.end_row();
                                for (index, layer) in layers.iter_mut().enumerate() {
                                    // No push_id round the row: the grid would count the whole row as
                                    // one cell and the headers would drift right of their columns.
                                    // Each control carries the row in its own id instead, as Edit
                                    // Type's layer editor does.
                                    {
                                        let c = egui::ComboBox::from_id_salt(("instance-floor-function", id, index))
                                            .selected_text(match layer.function {
                                                Function::Structure => t("Structure"),
                                                Function::Substrate => t("Substrate"),
                                                Function::Thermal => t("Thermal"),
                                                Function::Membrane => t("Membrane"),
                                                Function::Finish => t("Finish"),
                                            })
                                            .width(110.0)
                                            .show_ui(ui, |ui| {
                                                for function in Function::ALL {
                                                    let label = match function {
                                                        Function::Structure => t("Structure"),
                                                        Function::Substrate => t("Substrate"),
                                                        Function::Thermal => t("Thermal"),
                                                        Function::Membrane => t("Membrane"),
                                                        Function::Finish => t("Finish"),
                                                    };
                                                    ui.selectable_value(&mut layer.function, function, label);
                                                }
                                            });
                                        c.response.labelled_by(function.id);
                                        let c = egui::ComboBox::from_id_salt(("instance-floor-material", id, index))
                                            .selected_text(if layer.material.is_empty() { t("(none)") } else { layer.material.as_str() })
                                            .width(150.0)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut layer.material, String::new(), t("(none)"));
                                                for material in model.materials.keys() {
                                                    ui.selectable_value(&mut layer.material, material.clone(), material);
                                                }
                                            });
                                        c.response.labelled_by(material.id);
                                        if strong {
                                            typeprops::priority_label(ui, model, &layer.material, bimcraft_core::priority::UNSET);
                                        }
                                        ui.add_sized(
                                            [70.0, ui.spacing().interact_size.y],
                                            egui::DragValue::new(&mut layer.thickness).speed(0.5).range(0.0..=5000.0),
                                        )
                                        .labelled_by(thickness.id);
                                        // New work beside work coming down: a layer laid in
                                        // this phase is new here without the mark where none
                                        // like it stood before; the mark is the designer's
                                        // word where the build-up cannot tell.
                                        let new = if layer.new {
                                            RichText::new(t("New")).color(ui.visuals().error_fg_color).strong()
                                        } else {
                                            RichText::new(t("New")).color(pal().muted)
                                        };
                                        ui.push_id(("instance-floor-new", id, index), |ui| ui.checkbox(&mut layer.new, new))
                                            .inner
                                            .on_hover_text(t(
                                                "New in this phase: shown in red here, existing work from the next phase. A layer laid where none like it stood is new without the mark",
                                            ));
                                        // Marked demolished in this phase: the layer stays in the
                                        // build-up here, drawn red as demolished work, and the next
                                        // phase's composition no longer carries it.
                                        let demolish = if layer.demolished {
                                            RichText::new(t("Demolish")).color(ui.visuals().error_fg_color).strong()
                                        } else {
                                            RichText::new(t("Demolish")).color(pal().muted)
                                        };
                                        ui.push_id(("instance-floor-demolish", id, index), |ui| {
                                            ui.checkbox(&mut layer.demolished, demolish)
                                        })
                                        .inner
                                        .on_hover_text(t("Demolished in this phase: shown in red here, gone from the next phase"));
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add_enabled(index > 0, egui::Button::new("↑").small())
                                                .on_hover_text(t("Move layer up"))
                                                .clicked()
                                            {
                                                move_up = Some(index);
                                            }
                                            if ui
                                                .add_enabled(index < last, egui::Button::new("↓").small())
                                                .on_hover_text(t("Move layer down"))
                                                .clicked()
                                            {
                                                move_down = Some(index);
                                            }
                                            if ui.add_enabled(last > 0, egui::Button::new(t("Remove")).small()).clicked() {
                                                remove = Some(index);
                                            }
                                        });
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                    });
                    if (remove.is_some() || move_up.is_some() || move_down.is_some())
                        && composition_act_once(ui.ctx(), "floor-composition-acted", id)
                    {
                        if let Some(index) = remove.filter(|i| *i < layers.len()) {
                            layers.remove(index);
                        }
                        if let Some(index) = move_up.filter(|i| *i > 0 && *i < layers.len()) {
                            layers.swap(index, index - 1);
                        }
                        if let Some(index) = move_down.filter(|i| *i + 1 < layers.len()) {
                            layers.swap(index, index + 1);
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(regions.key.is_none() || regions.own, egui::Button::new(t("Add Layer")))
                            .clicked()
                            && composition_act_once(ui.ctx(), "floor-composition-acted", id)
                        {
                            if layers.is_empty() {
                                // Nothing stands in this phase — the build-up was demolished in
                                // an earlier one. The layer the designer creates here is the
                                // new structure, theirs to give a material and a thickness,
                                // in the geometry the floor already has.
                                layers.push(Layer {
                                    function: Function::Structure,
                                    material: String::new(),
                                    thickness: floor_type.thickness,
                                    ..Default::default()
                                });
                            } else {
                                let material = model.materials.keys().next().cloned().unwrap_or_else(|| "New Material".into());
                                layers.push(Layer { function: Function::Finish, material, thickness: 10.0, ..Default::default() });
                            }
                        }
                        if regions.key.is_none()
                            && ui.button(t("Restore Floor Type layers")).clicked()
                            && composition_act_once(ui.ctx(), "floor-composition-acted", id)
                        {
                            // The type's build-up as the editor seeds it, implicit structure and all.
                            layers = if floor_type.layers.is_empty() {
                                vec![Layer {
                                    function: Function::Structure,
                                    material: String::new(),
                                    thickness: floor_type.thickness,
                                    ..Default::default()
                                }]
                            } else {
                                floor_type.layers.clone()
                            };
                            top = (false, floor.offset);
                        }
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add(crate::popup::primary(t("Apply"))).clicked();
                    });
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if apply && !phase.is_empty() {
            // Every phase and region edited in this sitting, in phase order: the
            // build-up demolished in Demolition and the new structure created in New
            // Construction land together, and a region given its own composition in
            // one phase and edited in another with them, in whatever order they were
            // configured. A phase or region merely looked at is never written;
            // nothing edited in a whole-element sitting, the phase shown is applied
            // as before.
            if let Some(key) = regions.key.clone() {
                regions.draft.leave(&phase, &key, regions.own, layers.clone());
            } else {
                draft.leave(FloorComposition {
                    phase: phase.clone(),
                    layers: layers.clone(),
                    top_offset: top.0.then_some(top.1),
                    framing: framing.clone(),
                });
            }
            let mut edited = draft.edited_in_phase_order(&model.phases);
            let region_edits = regions.draft.edited_in_phase_order(&model.phases);
            if edited.is_empty() && region_edits.is_empty() && regions.key.is_none() {
                edited.push(FloorComposition {
                    phase: phase.clone(),
                    layers: layers.clone(),
                    top_offset: top.0.then_some(top.1),
                    framing: framing.clone(),
                });
            }
            if let Some(why) = region_edit_refusal(model, &region_edits) {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                if let (Some(key), Some(element)) = (regions.key.clone(), element.as_ref()) {
                    let (own, seeded) = regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                    regions.own = own;
                    layers = seeded;
                } else {
                    let (seeded, top_offset, seeded_framing) = draft.enter(floor, &model.phases, &phase.clone(), floor_type);
                    layers = seeded;
                    framing = seeded_framing;
                    let effective_top = model.floor_top_offset_at(floor, Some(&phase));
                    top = (top_offset.is_some(), top_offset.unwrap_or(effective_top));
                }
                apply = false;
            } else {
                for c in &edited {
                    let top_offset = c.top_offset.map_or(json!(null), |v| json!(v));
                    self.run("floor_composition", json!({"id": id, "phase": c.phase, "layers": c.layers, "top_offset": top_offset}));
                }
                self.run_region_edits(model, id, &region_edits);
            }
        }
        if !cancel && !apply {
            dialog.phase = phase;
            dialog.layers = layers;
            dialog.top = top;
            dialog.framing = framing;
            dialog.draft = draft;
            dialog.regions = regions;
            self.floor_composition_dialog = Some(dialog);
        }
    }

    /// Opens the wall instance composition dialog, seeded from the effective build-up at the active phase.
    fn open_wall_instance_composition(&mut self, _ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Wall(wall)) = model.elements.get(id) else { return };
        let Some(wall_type) = model.types.wall.get(&wall.type_name) else { return };
        if wall_type.curtain.is_some() {
            return;
        }
        let phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        // Configuring the wall's behaviour across its phases happens in this one
        // sitting, from whichever view the wall stands in, in whatever order the
        // designer visits the phases; Apply writes the phases edited.
        let mut draft = WallCompositionDraft::default();
        let layers = draft.enter(wall, &model.phases, &phase, wall_type);
        let regions = RegionChoice::default();
        self.wall_composition_dialog = Some(WallCompositionDialog { id, phase, layers, draft, regions });
    }

    /// A modal editor for one wall occurrence, as the floor's is: the command writes a
    /// phase snapshot to this wall only, leaving the shared WallType untouched. Only
    /// the finishes vary and the structure may be thickened, as a retrofit does; only
    /// demolishing it is refused, as that demolishes the wall whole, which phases
    /// already say of the element itself. There is no line to pick: the wall is already
    /// drawn, its structure stands where it stands, and a new finish accommodates
    /// itself around it, growing to its own side.
    fn wall_instance_composition_dialog(&mut self, ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Wall(wall)) = model.elements.get(id) else { return };
        let Some(wall_type) = model.types.wall.get(&wall.type_name) else { return };
        if wall_type.curtain.is_some() {
            return;
        }
        let Some(mut dialog) = self.wall_composition_dialog.take().filter(|d| d.id == id) else { return };
        if !model.phases.contains(&dialog.phase) {
            dialog.phase = model.phases.last().cloned().unwrap_or_default();
            dialog.layers = dialog.draft.enter(wall, &model.phases, &dialog.phase.clone(), wall_type);
        }
        let mut phase = dialog.phase.clone();
        let mut layers = dialog.layers.clone();
        let mut draft = dialog.draft.clone();
        let mut regions = dialog.regions.clone();
        let element = model.elements.get(id).cloned();
        let mut apply = false;
        let mut cancel = false;
        let mut phase_changed = false;
        let mut previous_phase = String::new();

        // As Type Properties, it says how strong each material is while the project goes by priorities.
        let strong = model.material_priorities;
        // Modal, as Type Properties is: nothing outside it takes a click until it closes.
        let modal = Modal::new(UiId::unique(("wall-instance-composition-window", id)), t("Instance Wall Layers"))
            .icon(Icon::Wall)
            .width(630.0 + if strong { typeprops::PRIORITY } else { 0.0 })
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(tf("Wall ID: {}", &[&id.to_string()])).strong());
                    ui.label(tf("Type: {} (shared type is not modified)", &[&wall.type_name]));
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(t("Apply from phase"));
                        previous_phase = phase.clone();
                        egui::ComboBox::from_id_salt(("wall-instance-composition-phase", id))
                            .selected_text(if phase.is_empty() { t("No phase") } else { phase.as_str() })
                            .show_ui(ui, |ui| {
                                for candidate in &model.phases {
                                    ui.selectable_value(&mut phase, candidate.clone(), candidate);
                                }
                            });
                        phase_changed = previous_phase != phase;
                    });
                    if phase_changed {
                        // Whatever order the phases are visited in: the phase left
                        // behind is held only where the designer changed it, and the
                        // phase entered is seeded afresh from the phases edited so
                        // far — a finish marked demolished in an earlier one is not
                        // in this list, and the structure stands in it. A stretch
                        // being shown is left the same way and entered again in the
                        // phase entered, where that stretch stands there; where it
                        // does not, the whole wall is shown instead.
                        if let Some(key) = regions.key.clone() {
                            regions.draft.leave(&previous_phase, &key, regions.own, layers.clone());
                            let seeded = draft.enter(wall, &model.phases, &phase.clone(), wall_type);
                            regions.element_seed = seeded.clone();
                            let standing = element.as_ref().filter(|element| {
                                bimcraft_core::room_outline::regions_at(model, element, Some(&phase))
                                    .is_some_and(|regions| regions.iter().any(|region| key.matches(region)))
                            });
                            if let Some(element) = standing {
                                let (own, seeded) =
                                    regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                                regions.own = own;
                                layers = seeded;
                            } else {
                                regions.key = None;
                                layers = seeded;
                            }
                        } else {
                            draft.leave(WallComposition::new(previous_phase.clone(), layers.clone()));
                            layers = draft.enter(wall, &model.phases, &phase.clone(), wall_type);
                        }
                    }
                    // The stretches the rooms of this phase cut the wall into, where

                    let is_custom = wall.snapshot_at(&model.phases, &phase).is_some()
                        || draft.edited_at_or_before(&model.phases, &phase)
                        || draft.changed(&WallComposition::new(phase.clone(), layers.clone()));
                    if regions.key.is_none() {
                        ui.label(
                            RichText::new(if is_custom {
                                t("Instance-specific layers")
                            } else {
                                t("Inherited from Wall Type until applied")
                            })
                            .small()
                            .color(pal().muted),
                        );
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(t(
                            "Layers run from the exterior face in. The wall stands where it was drawn: a new finish grows to its own side, and the structure may be thickened but not demolished.",
                        ))
                        .small()
                        .color(pal().muted),
                    );
                    ui.separator();
                    if layers.is_empty() {
                        ui.label(t("No layers. Add a layer to define this wall build-up."));
                    }
                    let mut remove = None;
                    let mut move_up = None;
                    let mut move_down = None;
                    let last = layers.len().saturating_sub(1);
                    ui.add_enabled_ui(regions.key.is_none() || regions.own, |ui| {
                    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new(("instance-wall-layers", id))
                            .num_columns(if strong { 7 } else { 6 })
                            .striped(true)
                            .spacing(vec2(8.0, 4.0))
                            .show(ui, |ui| {
                                let function = ui.label(RichText::new(t("Function")).color(pal().muted));
                                let material = ui.label(RichText::new(t("Material")).color(pal().muted));
                                if strong {
                                    ui.label(RichText::new(t("Priority")).color(pal().muted));
                                }
                                let thickness = ui.label(RichText::new(t("Thickness (mm)")).color(pal().muted));
                                ui.label(RichText::new(t("New")).color(pal().muted));
                                ui.label(RichText::new(t("Demolish")).color(pal().muted));
                                ui.label("");
                                ui.end_row();
                                ui.label(RichText::new(t("Exterior")).small().color(pal().muted));
                                ui.label("");
                                if strong {
                                    ui.label("");
                                }
                                ui.label("");
                                ui.label("");
                                ui.label("");
                                ui.label("");
                                ui.end_row();
                            let structure_flags: Vec<bool> =
                                layers.iter().map(|layer| layer.function == Function::Structure).collect();
                            for (index, layer) in layers.iter_mut().enumerate() {
                                let structure = structure_flags[index];
                                {
                                    // Every layer's function, material and thickness are
                                    // editable, the structure's included, as a retrofit
                                    // adjusts them; only Demolish and Remove are
                                    // disabled on the structure, below.
                                    let c = egui::ComboBox::from_id_salt(("instance-wall-function", id, index))
                                        .selected_text(match layer.function {
                                            Function::Structure => t("Structure"),
                                            Function::Substrate => t("Substrate"),
                                            Function::Thermal => t("Thermal"),
                                            Function::Membrane => t("Membrane"),
                                            Function::Finish => t("Finish"),
                                        })
                                        .width(110.0)
                                        .show_ui(ui, |ui| {
                                            for function in Function::ALL {
                                                let label = match function {
                                                    Function::Structure => t("Structure"),
                                                    Function::Substrate => t("Substrate"),
                                                    Function::Thermal => t("Thermal"),
                                                    Function::Membrane => t("Membrane"),
                                                    Function::Finish => t("Finish"),
                                                };
                                                ui.selectable_value(&mut layer.function, function, label);
                                            }
                                        });
                                    c.response.labelled_by(function.id);
                                }
                                {
                                    let c = egui::ComboBox::from_id_salt(("instance-wall-material", id, index))
                                        .selected_text(if layer.material.is_empty() { t("(none)") } else { layer.material.as_str() })
                                        .width(150.0)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut layer.material, String::new(), t("(none)"));
                                            for material in model.materials.keys() {
                                                ui.selectable_value(&mut layer.material, material.clone(), material);
                                            }
                                        });
                                    c.response.labelled_by(material.id);
                                }
                                if strong {
                                    typeprops::priority_label(ui, model, &layer.material, bimcraft_core::priority::UNSET);
                                }
                                ui.add_sized([70.0, ui.spacing().interact_size.y], egui::DragValue::new(&mut layer.thickness).speed(0.5).range(0.0..=5000.0))
                                    .labelled_by(thickness.id);
                                // New work beside work coming down: a finish laid in
                                // this phase is new here without the mark where none
                                // like it stood before; the mark is the designer's
                                // word where the build-up cannot tell. The structure
                                // stands, so it is never marked new, as it is never
                                // demolished.
                                let new = if layer.new {
                                    RichText::new(t("New")).color(ui.visuals().error_fg_color).strong()
                                } else {
                                    RichText::new(t("New")).color(pal().muted)
                                };
                                if structure {
                                    ui.add_enabled(false, egui::Checkbox::new(&mut layer.new, RichText::new(t("New")).color(pal().muted)))
                                        .on_disabled_hover_text(t(
                                            "The structure stands in every phase, adjusted as a retrofit adjusts it; it is never marked new",
                                        ));
                                } else {
                                    ui.push_id(("instance-wall-new", id, index), |ui| ui.checkbox(&mut layer.new, new))
                                        .inner
                                        .on_hover_text(t(
                                            "New in this phase: shown in red here, existing work from the next phase. A finish laid where none like it stood is new without the mark",
                                        ));
                                }
                                let demolish = if layer.demolished {
                                    RichText::new(t("Demolish")).color(ui.visuals().error_fg_color).strong()
                                } else {
                                    RichText::new(t("Demolish")).color(pal().muted)
                                };
                                if structure {
                                    ui.add_enabled(
                                        false,
                                        egui::Checkbox::new(&mut layer.demolished, RichText::new(t("Demolish")).color(pal().muted)),
                                    )
                                    .on_disabled_hover_text(t(
                                        "The structure cannot be demolished in a phase; demolishing it demolishes the wall whole",
                                    ));
                                } else {
                                    ui.push_id(("instance-wall-demolish", id, index), |ui| ui.checkbox(&mut layer.demolished, demolish))
                                        .inner
                                        .on_hover_text(t("Demolished in this phase: shown in red here, gone from the next phase"));
                                }
                                ui.horizontal(|ui| {
                                    // The positioning arrows stay enabled on every row,
                                    // the structure's included: where a layer sits in
                                    // the build-up is the project's to arrange.
                                    let can_up = index > 0;
                                    let can_down = index < last;
                                    if ui.add_enabled(can_up, egui::Button::new("↑").small()).on_hover_text(t("Move layer up")).clicked() {
                                        move_up = Some(index);
                                    }
                                    if ui.add_enabled(can_down, egui::Button::new("↓").small()).on_hover_text(t("Move layer down")).clicked()
                                    {
                                        move_down = Some(index);
                                    }
                                    let remove_button = ui.add_enabled(last > 0 && !structure, egui::Button::new(t("Remove")).small());
                                    if structure {
                                        remove_button.on_disabled_hover_text(t(
                                            "The structure cannot be removed in a phase; demolishing it demolishes the wall whole",
                                        ));
                                    } else if remove_button.clicked() {
                                        remove = Some(index);
                                    }
                                });
                                ui.end_row();
                            }
                        });
                    });
                    });
                    if (remove.is_some() || move_up.is_some() || move_down.is_some())
                        && composition_act_once(ui.ctx(), "wall-composition-acted", id)
                    {
                        if let Some(index) = remove.filter(|i| *i < layers.len()) {
                            layers.remove(index);
                        }
                        if let Some(index) = move_up.filter(|i| *i > 0 && *i < layers.len()) {
                            layers.swap(index, index - 1);
                        }
                        if let Some(index) = move_down.filter(|i| *i + 1 < layers.len()) {
                            layers.swap(index, index + 1);
                        }
                    }
                    ui.label(RichText::new(t("Interior")).small().color(pal().muted));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(regions.key.is_none() || regions.own, egui::Button::new(t("Add Layer")))
                            .clicked()
                            && composition_act_once(ui.ctx(), "wall-composition-acted", id)
                        {
                            // A new finish is a cladding on the outside until the
                            // project says otherwise: it enters on the exterior side
                            // of the structure, not at the interior end of the list,
                            // where it silently lined the inside of the wall instead.
                            let material = model.materials.keys().next().cloned().unwrap_or_else(|| "New Material".into());
                            let at = layers.iter().position(|layer| layer.function == Function::Structure).unwrap_or(layers.len());
                            layers.insert(at, Layer { function: Function::Finish, material, thickness: 10.0, ..Default::default() });
                        }
                        if regions.key.is_none()
                            && ui.button(t("Restore Wall Type layers")).clicked()
                            && composition_act_once(ui.ctx(), "wall-composition-acted", id)
                        {
                            layers = if wall_type.layers.is_empty() {
                                vec![Layer {
                                    function: Function::Structure,
                                    material: String::new(),
                                    thickness: wall_type.thickness,
                                    ..Default::default()
                                }]
                            } else {
                                wall_type.layers.clone()
                            };
                        }
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add(crate::popup::primary(t("Apply"))).clicked();
                    });
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if apply && !phase.is_empty() {
            // Every phase and stretch edited in this sitting, in phase order: the
            // finish demolished in Demolition and the one added in New Construction
            // land together, and a stretch given its own composition in one phase
            // and edited in another with them, in whatever order they were
            // configured. A phase or stretch merely looked at is never written;
            // nothing edited in a whole-wall sitting, the phase shown is applied as
            // before.
            if let Some(key) = regions.key.clone() {
                regions.draft.leave(&phase, &key, regions.own, layers.clone());
            } else {
                draft.leave(WallComposition::new(phase.clone(), layers.clone()));
            }
            let mut edited = draft.edited_in_phase_order(&model.phases);
            let region_edits = regions.draft.edited_in_phase_order(&model.phases);
            if edited.is_empty() && region_edits.is_empty() && regions.key.is_none() {
                edited.push(WallComposition::new(phase.clone(), layers.clone()));
            }
            // A phase may be refused — its structure turned into a finish, say, in
            // the whole wall or in one stretch — and the phases before it must not
            // land first, leaving the sitting half applied and its draft lost: every
            // edited phase and stretch is checked before the first is written, and a
            // refusal keeps the dialog open.
            let refusal = edited
                .iter()
                .find_map(|c| wall.composition_refusal(wall_type, c))
                .or_else(|| {
                    region_edits.iter().find_map(|edit| {
                        edit.layers.as_ref().and_then(|layers| {
                            wall.composition_refusal(wall_type, &WallComposition::new(edit.phase.clone(), layers.clone()))
                        })
                    })
                })
                .or_else(|| region_edit_refusal(model, &region_edits));
            if let Some(why) = refusal {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                // Back into the phase shown, its edit held and its seed restored,
                // so the sitting goes on from where it was refused.
                if let (Some(key), Some(element)) = (regions.key.clone(), element.as_ref()) {
                    let (own, seeded) = regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                    regions.own = own;
                    layers = seeded;
                } else {
                    layers = draft.enter(wall, &model.phases, &phase.clone(), wall_type);
                }
                apply = false;
            } else {
                for c in &edited {
                    self.run("wall_composition", json!({"id": id, "phase": c.phase, "layers": c.layers}));
                }
                self.run_region_edits(model, id, &region_edits);
            }
        }
        if !cancel && !apply {
            dialog.phase = phase;
            dialog.layers = layers;
            dialog.draft = draft;
            dialog.regions = regions;
            self.wall_composition_dialog = Some(dialog);
        }
    }

    /// Opens a structural column's or a beam's finish editor, seeded from the side and phase
    /// the view stands in.
    fn open_member_instance_composition(&mut self, _ctx: &Context, model: &Model, id: Id) {
        let Some(e) = model.elements.get(id) else { return };
        if model.member_finish_refusal_at(id, e).is_some() {
            return;
        }
        let phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        let held = model.member_held_sides(id, Some(&phase));
        let side = model
            .member_sides(e)
            .iter()
            .copied()
            .find(|side| !held.contains(side))
            .unwrap_or_else(|| model.member_sides(e).first().copied().unwrap_or(MemberSide::Left));
        // Configuring the member's finishes across its phases and sides happens in this
        // one sitting, from whichever view it stands in, in whatever order the designer
        // visits them; Apply writes the phases edited.
        let mut draft = bimcraft_core::member_finish::MemberCompositionDraft::over(model, e);
        let layers = draft.enter(model.member_compositions(e), &model.phases, model.member_sides(e), &phase, side);
        self.member_composition_dialog = Some(MemberCompositionDialog { id, phase, side, layers, all: false, draft });
    }

    /// A modal editor for one member's finish layers, in the floor editor's shape: phase and
    /// side first, then the side's stack from the structural face outward. A held face is
    /// named and offered no finish; applying to every side skips the held ones. The phases
    /// and sides are configured in any order in one sitting and Apply writes the phases
    /// edited, together.
    fn member_instance_composition_dialog(&mut self, ctx: &Context, model: &Model, id: Id) {
        let Some(e) = model.elements.get(id) else { return };
        let sides = model.member_sides(e);
        if sides.is_empty() || model.member_finish_refusal_at(id, e).is_some() {
            return;
        }
        let Some(mut dialog) = self.member_composition_dialog.take().filter(|d| d.id == id) else { return };
        if !model.phases.contains(&dialog.phase) || !sides.contains(&dialog.side) {
            dialog.phase = model.phases.last().cloned().unwrap_or_default();
            if !sides.contains(&dialog.side) {
                dialog.side = sides[0];
            }
            dialog.layers = dialog.draft.enter(model.member_compositions(e), &model.phases, sides, &dialog.phase.clone(), dialog.side);
        }
        let mut phase = dialog.phase.clone();
        let mut side = dialog.side;
        let mut layers = dialog.layers.clone();
        let mut all = dialog.all;
        let mut draft = dialog.draft.clone();
        let held = model.member_held_sides(id, Some(&phase));
        let (type_name, title, icon) = match e {
            Element::StructuralColumn(c) => (c.type_name.as_str(), t("Instance Column Layers"), Icon::Column),
            Element::Beam(r) => (r.type_name.as_str(), t("Instance Beam Layers"), Icon::Beam),
            _ => return,
        };
        let side_label = member_side_label;
        let mut apply = false;
        let mut cancel = false;
        let mut clear_snapshot = false;
        let mut changed_to: Option<(String, MemberSide)> = None;
        let strong = model.material_priorities;
        // Over the window undimmed, as a dialog whose choices show there: the side being
        // set is lit and named on the member behind it (`member_face_lit`).
        let modal = Modal::new(UiId::unique(("member-instance-composition-window", id)), title)
            .icon(icon)
            .over_the_window()
            .width(630.0 + if strong { typeprops::PRIORITY } else { 0.0 })
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(tf("Member ID: {}", &[&id.to_string()])).strong());
                    ui.label(tf("Type: {} (shared type is not modified)", &[type_name]));
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(t("Apply from phase"));
                        let previous = phase.clone();
                        egui::ComboBox::from_id_salt(("member-instance-composition-phase", id))
                            .selected_text(if phase.is_empty() { t("No phase") } else { phase.as_str() })
                            .show_ui(ui, |ui| {
                                for candidate in &model.phases {
                                    ui.selectable_value(&mut phase, candidate.clone(), candidate);
                                }
                            });
                        if previous != phase {
                            changed_to = Some((phase.clone(), side));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(t("Side"));
                        for &candidate in sides {
                            let label = if held.contains(&candidate) {
                                format!("{} ({})", side_label(candidate), t("held"))
                            } else {
                                side_label(candidate).to_string()
                            };
                            if ui.selectable_label(side == candidate, label).clicked() && side != candidate {
                                changed_to = Some((phase.clone(), candidate));
                            }
                        }
                    });
                    if let Some((next_phase, next_side)) = changed_to.clone() {
                        // Whatever order the phases and sides are visited in: the place
                        // left behind is held only where the designer changed it, and the
                        // place entered is seeded afresh from the phases edited so far —
                        // a finish marked demolished in an earlier one is not in this
                        // list, and one marked new there is seeded with the mark off.
                        draft.leave(sides, &phase, side, layers.clone(), all, &held);
                        phase = next_phase;
                        side = next_side;
                        layers = draft.enter(model.member_compositions(e), &model.phases, sides, &phase.clone(), side);
                    }
                    let held = model.member_held_sides(id, Some(&phase));
                    if held.contains(&side) {
                        ui.label(
                            RichText::new(t(
                                "This face is held against a wall or a floor in this phase and takes no finish here. Demolish what holds it and set the finish in the phase the face stands free.",
                            ))
                            .small()
                            .color(ui.visuals().error_fg_color),
                        );
                    }
                    let is_custom = model.member_compositions(e).iter().any(|c| c.phase == phase)
                        || draft.edited_at_or_before(&model.phases, &phase);
                    ui.label(
                        RichText::new(if is_custom {
                            t("Instance-specific layers")
                        } else {
                            t("Inherited from an earlier phase until applied")
                        })
                        .small()
                        .color(pal().muted),
                    );
                    ui.label(
                        RichText::new(t("Layers from the structural face outward. The section is the structure and is not adjusted."))
                            .small()
                            .color(pal().muted),
                    );
                    ui.separator();
                    if layers.is_empty() {
                        ui.label(t("No finish layers on this side. Add a layer to clad it."));
                    }
                    let mut remove = None;
                    let mut move_up = None;
                    let mut move_down = None;
                    let last = layers.len().saturating_sub(1);
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        egui::Grid::new(("member-instance-layers", id))
                            .num_columns(if strong { 7 } else { 6 })
                            .striped(true)
                            .spacing(vec2(8.0, 4.0))
                            .show(ui, |ui| {
                                let function = ui.label(RichText::new(t("Function")).color(pal().muted));
                                let material = ui.label(RichText::new(t("Material")).color(pal().muted));
                                if strong {
                                    ui.label(RichText::new(t("Priority")).color(pal().muted));
                                }
                                let thickness = ui.label(RichText::new(t("Thickness (mm)")).color(pal().muted));
                                ui.label(RichText::new(t("New")).color(pal().muted));
                                ui.label(RichText::new(t("Demolish")).color(pal().muted));
                                ui.label("");
                                ui.end_row();
                                for (index, layer) in layers.iter_mut().enumerate() {
                                    let function_label = |function: Function| match function {
                                        Function::Structure => t("Structure"),
                                        Function::Substrate => t("Substrate"),
                                        Function::Thermal => t("Thermal"),
                                        Function::Membrane => t("Membrane"),
                                        Function::Finish => t("Finish"),
                                    };
                                    let c = egui::ComboBox::from_id_salt(("member-instance-function", id, index))
                                        .selected_text(function_label(layer.function))
                                        .width(110.0)
                                        .show_ui(ui, |ui| {
                                            for function in
                                                [Function::Substrate, Function::Thermal, Function::Membrane, Function::Finish]
                                            {
                                                ui.selectable_value(&mut layer.function, function, function_label(function));
                                            }
                                        });
                                    c.response.labelled_by(function.id);
                                    let c = egui::ComboBox::from_id_salt(("member-instance-material", id, index))
                                        .selected_text(if layer.material.is_empty() { t("(none)") } else { layer.material.as_str() })
                                        .width(150.0)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut layer.material, String::new(), t("(none)"));
                                            for material in model.materials.keys() {
                                                ui.selectable_value(&mut layer.material, material.clone(), material);
                                            }
                                        });
                                    c.response.labelled_by(material.id);
                                    if strong {
                                        typeprops::priority_label(ui, model, &layer.material, bimcraft_core::priority::UNSET);
                                    }
                                    ui.add_sized(
                                        [70.0, ui.spacing().interact_size.y],
                                        egui::DragValue::new(&mut layer.thickness).speed(0.5).range(0.0..=5000.0),
                                    )
                                    .labelled_by(thickness.id);
                                    // New work beside work coming down: a finish laid in
                                    // this phase is new here without the mark where none
                                    // like it stood before; the mark is the designer's
                                    // word where the build-up cannot tell.
                                    let new = if layer.new {
                                        RichText::new(t("New")).color(ui.visuals().error_fg_color).strong()
                                    } else {
                                        RichText::new(t("New")).color(pal().muted)
                                    };
                                    ui.push_id(("member-instance-new", id, index), |ui| ui.checkbox(&mut layer.new, new))
                                        .inner
                                        .on_hover_text(t(
                                            "New in this phase: shown in red here, existing work from the next phase. A finish laid where none like it stood is new without the mark",
                                        ));
                                    let demolish = if layer.demolished {
                                        RichText::new(t("Demolish")).color(ui.visuals().error_fg_color).strong()
                                    } else {
                                        RichText::new(t("Demolish")).color(pal().muted)
                                    };
                                    ui.push_id(("member-instance-demolish", id, index), |ui| {
                                        ui.checkbox(&mut layer.demolished, demolish)
                                    })
                                    .inner
                                    .on_hover_text(t("Demolished in this phase: shown in red here, gone from the next phase"));
                                    ui.horizontal(|ui| {
                                        if ui.add_enabled(index > 0, egui::Button::new("↑").small()).on_hover_text(t("Move layer up")).clicked() {
                                            move_up = Some(index);
                                        }
                                        if ui
                                            .add_enabled(index < last, egui::Button::new("↓").small())
                                            .on_hover_text(t("Move layer down"))
                                            .clicked()
                                        {
                                            move_down = Some(index);
                                        }
                                        if ui.button(t("Remove")).clicked() {
                                            remove = Some(index);
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
                    if let Some(index) = remove.filter(|i| *i < layers.len()) {
                        layers.remove(index);
                    }
                    if let Some(index) = move_up.filter(|i| *i > 0 && *i < layers.len()) {
                        layers.swap(index, index - 1);
                    }
                    if let Some(index) = move_down.filter(|i| *i + 1 < layers.len()) {
                        layers.swap(index, index + 1);
                    }
                    ui.horizontal(|ui| {
                        if ui.button(t("Add Layer")).clicked() {
                            let material = model.materials.keys().next().cloned().unwrap_or_else(|| "New Material".into());
                            layers.push(Layer { function: Function::Finish, material, thickness: 10.0, ..Default::default() });
                        }
                        if ui.button(t("Clear this side")).clicked() {
                            layers.clear();
                        }
                        if is_custom && ui.button(t("Remove this phase's snapshot")).clicked() {
                            clear_snapshot = true;
                        }
                    });
                    ui.checkbox(&mut all, t("Apply to all sides"));
                    if all && !held.is_empty() {
                        ui.label(
                            RichText::new(t("Held sides are skipped: they take no finish in this phase.")).small().color(pal().muted),
                        );
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add(crate::popup::primary(t("Apply"))).clicked();
                    });
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        let held = model.member_held_sides(id, Some(&phase));
        if clear_snapshot && !phase.is_empty() {
            // Held in the sitting like any edit, and the phase seeded afresh without
            // its snapshot: Apply writes the removal with the other phases edited.
            draft.clear(&phase);
            layers = draft.enter(model.member_compositions(e), &model.phases, sides, &phase.clone(), side);
        }
        if apply && !phase.is_empty() {
            // Every phase edited in this sitting, in phase order: the finish
            // demolished in Demolition and the one added in New Construction land
            // together, in whatever order they were configured. A phase merely
            // looked at is never written; nothing edited, the place shown is
            // applied as before.
            draft.leave(sides, &phase, side, layers.clone(), all, &held);
            let mut edited = draft.edited_in_phase_order(&model.phases);
            if edited.is_empty() {
                let sides_map: serde_json::Map<String, Value> = if all {
                    sides
                        .iter()
                        .filter(|candidate| !held.contains(candidate))
                        .map(|candidate| (candidate.word().to_string(), json!(layers)))
                        .collect()
                } else {
                    [(side.word().to_string(), json!(layers))].into_iter().collect()
                };
                edited.push((
                    phase.clone(),
                    Some(bimcraft_core::model::MemberComposition {
                        phase: phase.clone(),
                        sides: sides_map
                            .into_iter()
                            .filter_map(|(word, value)| {
                                MemberSide::parse(&word).map(|side| bimcraft_core::model::SideComposition {
                                    side,
                                    layers: serde_json::from_value(value).unwrap_or_default(),
                                })
                            })
                            .collect(),
                    }),
                ));
            }
            // A phase may be refused — a finish on a face held there, say — and the
            // phases before it must not land first, leaving the sitting half applied
            // and its draft lost: every edited phase is checked before the first is
            // written, and a refusal keeps the dialog open.
            let refusal = edited.iter().find_map(|(phase, composition)| {
                let composition = composition.as_ref()?;
                let held = model.member_held_sides(id, Some(phase));
                composition.sides.iter().find(|s| !s.layers.is_empty() && held.contains(&s.side)).map(|s| {
                    format!(
                        "the {} side is held against a wall or a floor in phase `{phase}` and takes no finish there; \
                             demolish what holds it and set the finish in the phase the face stands free",
                        s.side.word()
                    )
                })
            });
            if let Some(why) = refusal {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                // Back into the place shown, its edit held and its seed restored, so
                // the sitting goes on from where it was refused.
                layers = draft.enter(model.member_compositions(e), &model.phases, sides, &phase.clone(), side);
                apply = false;
            } else {
                for (phase, composition) in &edited {
                    match composition {
                        Some(composition) => {
                            // Every side is written, empty ones as empty: a side the
                            // sitting cleared must not keep what stands there.
                            let sides_map: serde_json::Map<String, Value> = sides
                                .iter()
                                .map(|side| {
                                    let layers = composition
                                        .sides
                                        .iter()
                                        .find(|s| s.side == *side)
                                        .map(|s| json!(s.layers))
                                        .unwrap_or_else(|| json!([]));
                                    (side.word().to_string(), layers)
                                })
                                .collect();
                            self.run("member_composition", json!({"id": id, "phase": phase, "sides": sides_map}));
                        }
                        None => {
                            self.run("member_composition", json!({"id": id, "phase": phase, "clear": true}));
                        }
                    }
                }
            }
        }
        let done = cancel || apply;
        // The side being set is lit in the view until the dialog closes; a change of side
        // or phase asks for the frame that shows it where the view was drawn first.
        let lit = (!done).then(|| (id, side, phase.clone()));
        if self.member_face_lit != lit {
            self.member_face_lit = lit;
            ctx.request_repaint();
        }
        if !done {
            dialog.phase = phase;
            dialog.side = side;
            dialog.layers = layers;
            dialog.all = all;
            dialog.draft = draft;
            self.member_composition_dialog = Some(dialog);
        }
    }

    /// The slope of the floors the palette shows: a short section of the slab at its angle from its slope arrow's tail, the
    /// angle written on it, and steps that set it through `modify`, as the Slope field does; one that falls keeps falling. A
    /// floor with no slope arrow is flat until one is drawn, which the Slope Arrow tool does.
    fn open_ceiling_instance_composition(&mut self, _ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Ceiling(ceiling)) = model.elements.get(id) else { return };
        let Some(ceiling_type) = model.types.ceiling.get(&ceiling.type_name) else { return };
        let phase =
            self.graphics_now().phase.filter(|p| model.phases.contains(p)).or_else(|| model.phases.last().cloned()).unwrap_or_default();
        // Configuring the ceiling's behaviour across its phases happens in this one
        // sitting, from whichever view the original ceiling stands in, in whatever
        // order the designer visits the phases; Apply writes the phases edited.
        let mut draft = CeilingCompositionDraft::default();
        let (layers, bottom_offset, grid) = draft.enter(ceiling, &model.phases, &phase, ceiling_type);
        let regions = RegionChoice::default();
        self.ceiling_composition_dialog = Some(CeilingCompositionDialog {
            id,
            phase,
            layers,
            bottom: (bottom_offset.is_some(), bottom_offset.unwrap_or(ceiling.offset)),
            grid: (grid.is_some(), grid.unwrap_or(ceiling_type.grid)),
            draft,
            regions,
        });
    }

    /// A modal editor for one Ceiling occurrence. It deliberately does not reuse Edit Type: the command writes a
    /// phase snapshot to this Ceiling ID only, leaving the shared CeilingType untouched.
    fn ceiling_instance_composition_dialog(&mut self, ctx: &Context, model: &Model, id: Id) {
        let Some(Element::Ceiling(ceiling)) = model.elements.get(id) else { return };
        let Some(ceiling_type) = model.types.ceiling.get(&ceiling.type_name) else { return };
        let Some(mut dialog) = self.ceiling_composition_dialog.take().filter(|d| d.id == id) else { return };
        if !model.phases.contains(&dialog.phase) {
            dialog.phase = model.phases.last().cloned().unwrap_or_default();
            let (layers, bottom_offset, grid) = dialog.draft.enter(ceiling, &model.phases, &dialog.phase.clone(), ceiling_type);
            dialog.layers = layers;
            dialog.bottom = (bottom_offset.is_some(), bottom_offset.unwrap_or(ceiling.offset));
            dialog.grid = (grid.is_some(), grid.unwrap_or(ceiling_type.grid));
        }
        let mut phase = dialog.phase.clone();
        let mut layers = dialog.layers.clone();
        let mut bottom = dialog.bottom;
        let mut grid = dialog.grid;
        let mut draft = dialog.draft.clone();
        let mut regions = dialog.regions.clone();
        let element = model.elements.get(id).cloned();
        let mut apply = false;
        let mut cancel = false;
        let mut phase_changed = false;
        let mut previous_phase = String::new();

        // As Type Properties, it says how strong each material is while the project goes by priorities.
        let strong = model.material_priorities;
        // Modal, as Type Properties is: nothing outside it takes a click until it closes.
        let modal = Modal::new(UiId::unique(("ceiling-instance-composition-window", id)), t("Instance Ceiling Layers"))
            .icon(Icon::Ceiling)
            .width(630.0 + if strong { typeprops::PRIORITY } else { 0.0 })
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(tf("Ceiling ID: {}", &[&id.to_string()])).strong());
                    ui.label(tf("Type: {} (shared type is not modified)", &[&ceiling.type_name]));
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(t("Apply from phase"));
                        previous_phase = phase.clone();
                        egui::ComboBox::from_id_salt(("instance-ceiling-composition-phase", id))
                            .selected_text(if phase.is_empty() { t("No phase") } else { phase.as_str() })
                            .show_ui(ui, |ui| {
                                for candidate in &model.phases {
                                    ui.selectable_value(&mut phase, candidate.clone(), candidate);
                                }
                            });
                        phase_changed = previous_phase != phase;
                    });
                    if phase_changed {
                        // Whatever order the phases are visited in: the phase left
                        // behind is held only where the designer changed it, and the
                        // phase entered is seeded afresh from the phases edited so
                        // far — a whole build-up marked demolished in an earlier one
                        // leaves this list empty, for the designer to create the new
                        // structure in, with no implicit structure seeded in its place.
                        // A region being shown is left the same way and entered again
                        // in the phase entered, where that region stands there; where
                        // it does not, the whole ceiling is shown instead.
                        if let Some(key) = regions.key.clone() {
                            regions.draft.leave(&previous_phase, &key, regions.own, layers.clone());
                            let (seeded, bottom_offset, tile_grid) = draft.enter(ceiling, &model.phases, &phase.clone(), ceiling_type);
                            bottom = (bottom_offset.is_some(), bottom_offset.unwrap_or(ceiling.offset));
                            grid = (tile_grid.is_some(), tile_grid.unwrap_or(ceiling_type.grid));
                            regions.element_seed = seeded.clone();
                            let standing = element.as_ref().filter(|element| {
                                bimcraft_core::room_outline::regions_at(model, element, Some(&phase))
                                    .is_some_and(|regions| regions.iter().any(|region| key.matches(region)))
                            });
                            if let Some(element) = standing {
                                let (own, seeded) =
                                    regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                                regions.own = own;
                                layers = seeded;
                            } else {
                                regions.key = None;
                                layers = seeded;
                            }
                        } else {
                            draft.leave(CeilingComposition {
                                phase: previous_phase.clone(),
                                layers: layers.clone(),
                                bottom_offset: bottom.0.then_some(bottom.1),
                                grid: grid.0.then_some(grid.1),
                            });
                            let (seeded, bottom_offset, tile_grid) = draft.enter(ceiling, &model.phases, &phase.clone(), ceiling_type);
                            layers = seeded;
                            bottom = (bottom_offset.is_some(), bottom_offset.unwrap_or(ceiling.offset));
                            grid = (tile_grid.is_some(), tile_grid.unwrap_or(ceiling_type.grid));
                        }
                    }

                    let is_custom = ceiling.snapshot_at(&model.phases, &phase).is_some()
                        || draft.edited_at_or_before(&model.phases, &phase)
                        || draft.changed(&CeilingComposition {
                            phase: phase.clone(),
                            layers: layers.clone(),
                            bottom_offset: bottom.0.then_some(bottom.1),
                            grid: grid.0.then_some(grid.1),
                        });
                    if regions.key.is_none() {
                        ui.label(
                            RichText::new(if is_custom {
                                t("Instance-specific layers")
                            } else {
                                t("Inherited from Ceiling Type until applied")
                            })
                            .small()
                            .color(pal().muted),
                        );
                    }
                    ui.separator();
                    // The finished underside's height over the level in this phase: a lining added below lowers
                    // it, demolishing back to the structure raises it. Unchecked, the ceiling's own offset stands.
                    // The whole ceiling's alone, as its tile grid: a region has neither of its own.
                    if regions.key.is_none() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut bottom.0, t("Bottom offset from level (mm)"));
                        ui.add_enabled(bottom.0, egui::DragValue::new(&mut bottom.1).speed(0.5).range(-5000.0..=5000.0));
                        if !bottom.0 {
                            ui.label(
                                RichText::new(tf("inherits the ceiling's offset, {} mm", &[&ceiling.offset.to_string()]))
                                    .small()
                                    .color(pal().muted),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut grid.0, t("Tile grid (mm)"));
                        ui.add_enabled(grid.0, egui::DragValue::new(&mut grid.1).speed(1.0).range(0.0..=5000.0));
                        if !grid.0 {
                            ui.label(
                                RichText::new(tf("inherits the type's grid, {} mm", &[&ceiling_type.grid.to_string()]))
                                    .small()
                                    .color(pal().muted),
                            );
                        }
                    });
                    ui.separator();
                    }
                    if layers.is_empty() {
                        ui.label(t("No layers. Add a layer to define this ceiling build-up."));
                    }
                    let mut remove = None;
                    let mut move_up = None;
                    let mut move_down = None;
                    // One line per layer, in columns as Edit Type lays a type's layers out: the same
                    // widths, the thickness field sized as there, and the actions as small buttons in
                    // one cell, so every control in a row stands on the same line.
                    let last = layers.len().saturating_sub(1);
                    ui.add_enabled_ui(regions.key.is_none() || regions.own, |ui| {
                    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new(("instance-ceiling-layers", id))
                            .num_columns(if strong { 7 } else { 6 })
                            .striped(true)
                            .spacing(vec2(8.0, 4.0))
                            .show(ui, |ui| {
                                let function = ui.label(RichText::new(t("Function")).color(pal().muted));
                                let material = ui.label(RichText::new(t("Material")).color(pal().muted));
                                if strong {
                                    ui.label(RichText::new(t("Priority")).color(pal().muted));
                                }
                                let thickness = ui.label(RichText::new(t("Thickness (mm)")).color(pal().muted));
                                ui.label(RichText::new(t("New")).color(pal().muted));
                                ui.label(RichText::new(t("Demolish")).color(pal().muted));
                                ui.label("");
                                ui.end_row();
                                for (index, layer) in layers.iter_mut().enumerate() {
                                    // No push_id round the row: the grid would count the whole row as
                                    // one cell and the headers would drift right of their columns.
                                    // Each control carries the row in its own id instead, as Edit
                                    // Type's layer editor does.
                                    {
                                        let c = egui::ComboBox::from_id_salt(("instance-ceiling-function", id, index))
                                            .selected_text(match layer.function {
                                                Function::Structure => t("Structure"),
                                                Function::Substrate => t("Substrate"),
                                                Function::Thermal => t("Thermal"),
                                                Function::Membrane => t("Membrane"),
                                                Function::Finish => t("Finish"),
                                            })
                                            .width(110.0)
                                            .show_ui(ui, |ui| {
                                                for function in Function::ALL {
                                                    let label = match function {
                                                        Function::Structure => t("Structure"),
                                                        Function::Substrate => t("Substrate"),
                                                        Function::Thermal => t("Thermal"),
                                                        Function::Membrane => t("Membrane"),
                                                        Function::Finish => t("Finish"),
                                                    };
                                                    ui.selectable_value(&mut layer.function, function, label);
                                                }
                                            });
                                        c.response.labelled_by(function.id);
                                        let c = egui::ComboBox::from_id_salt(("instance-ceiling-material", id, index))
                                            .selected_text(if layer.material.is_empty() { t("(none)") } else { layer.material.as_str() })
                                            .width(150.0)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut layer.material, String::new(), t("(none)"));
                                                for material in model.materials.keys() {
                                                    ui.selectable_value(&mut layer.material, material.clone(), material);
                                                }
                                            });
                                        c.response.labelled_by(material.id);
                                        if strong {
                                            typeprops::priority_label(ui, model, &layer.material, bimcraft_core::priority::UNSET);
                                        }
                                        ui.add_sized(
                                            [70.0, ui.spacing().interact_size.y],
                                            egui::DragValue::new(&mut layer.thickness).speed(0.5).range(0.0..=5000.0),
                                        )
                                        .labelled_by(thickness.id);
                                        // New work beside work coming down: a layer laid in
                                        // this phase is new here without the mark where none
                                        // like it stood before; the mark is the designer's
                                        // word where the build-up cannot tell.
                                        let new = if layer.new {
                                            RichText::new(t("New")).color(ui.visuals().error_fg_color).strong()
                                        } else {
                                            RichText::new(t("New")).color(pal().muted)
                                        };
                                        ui.push_id(("instance-ceiling-new", id, index), |ui| ui.checkbox(&mut layer.new, new))
                                            .inner
                                            .on_hover_text(t(
                                                "New in this phase: shown in red here, existing work from the next phase. A layer laid where none like it stood is new without the mark",
                                            ));
                                        // Marked demolished in this phase: the layer stays in the
                                        // build-up here, drawn red as demolished work, and the next
                                        // phase's composition no longer carries it.
                                        let demolish = if layer.demolished {
                                            RichText::new(t("Demolish")).color(ui.visuals().error_fg_color).strong()
                                        } else {
                                            RichText::new(t("Demolish")).color(pal().muted)
                                        };
                                        ui.push_id(("instance-ceiling-demolish", id, index), |ui| {
                                            ui.checkbox(&mut layer.demolished, demolish)
                                        })
                                        .inner
                                        .on_hover_text(t("Demolished in this phase: shown in red here, gone from the next phase"));
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add_enabled(index > 0, egui::Button::new("↑").small())
                                                .on_hover_text(t("Move layer up"))
                                                .clicked()
                                            {
                                                move_up = Some(index);
                                            }
                                            if ui
                                                .add_enabled(index < last, egui::Button::new("↓").small())
                                                .on_hover_text(t("Move layer down"))
                                                .clicked()
                                            {
                                                move_down = Some(index);
                                            }
                                            if ui.add_enabled(last > 0, egui::Button::new(t("Remove")).small()).clicked() {
                                                remove = Some(index);
                                            }
                                        });
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                    });
                    if let Some(index) = remove.filter(|i| *i < layers.len()) {
                        layers.remove(index);
                    }
                    if let Some(index) = move_up.filter(|i| *i > 0 && *i < layers.len()) {
                        layers.swap(index, index - 1);
                    }
                    if let Some(index) = move_down.filter(|i| *i + 1 < layers.len()) {
                        layers.swap(index, index + 1);
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(regions.key.is_none() || regions.own, egui::Button::new(t("Add Layer"))).clicked() {
                            if layers.is_empty() {
                                // Nothing stands in this phase — the build-up was demolished in
                                // an earlier one. The layer the designer creates here is the
                                // new structure, theirs to give a material and a thickness.
                                layers.push(Layer {
                                    function: Function::Structure,
                                    material: String::new(),
                                    thickness: ceiling_type.thickness,
                                    ..Default::default()
                                });
                            } else {
                                let material = model.materials.keys().next().cloned().unwrap_or_else(|| "New Material".into());
                                layers.push(Layer { function: Function::Finish, material, thickness: 10.0, ..Default::default() });
                            }
                        }
                        if regions.key.is_none() && ui.button(t("Restore Ceiling Type layers")).clicked() {
                            // The type's build-up as the editor seeds it, implicit structure and all.
                            layers = if ceiling_type.layers.is_empty() {
                                vec![Layer {
                                    function: Function::Structure,
                                    material: String::new(),
                                    thickness: ceiling_type.thickness,
                                    ..Default::default()
                                }]
                            } else {
                                ceiling_type.layers.clone()
                            };
                            bottom = (false, ceiling.offset);
                            grid = (false, ceiling_type.grid);
                        }
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add(crate::popup::primary(t("Apply"))).clicked();
                    });
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if apply && !phase.is_empty() {
            // Every phase and region edited in this sitting, in phase order: the
            // demolition marked in Demolition and the new structure created in New
            // Construction land together, and a region given its own composition in
            // one phase and edited in another with them, in whatever order they were
            // configured. A phase or region merely looked at is never written;
            // nothing edited in a whole-ceiling sitting, the phase shown is applied
            // as before.
            if let Some(key) = regions.key.clone() {
                regions.draft.leave(&phase, &key, regions.own, layers.clone());
            } else {
                draft.leave(CeilingComposition {
                    phase: phase.clone(),
                    layers: layers.clone(),
                    bottom_offset: bottom.0.then_some(bottom.1),
                    grid: grid.0.then_some(grid.1),
                });
            }
            let mut edited = draft.edited_in_phase_order(&model.phases);
            let region_edits = regions.draft.edited_in_phase_order(&model.phases);
            if edited.is_empty() && region_edits.is_empty() && regions.key.is_none() {
                edited.push(CeilingComposition {
                    phase: phase.clone(),
                    layers: layers.clone(),
                    bottom_offset: bottom.0.then_some(bottom.1),
                    grid: grid.0.then_some(grid.1),
                });
            }
            if let Some(why) = region_edit_refusal(model, &region_edits) {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                if let (Some(key), Some(element)) = (regions.key.clone(), element.as_ref()) {
                    let (own, seeded) = regions.draft.enter(model, element, &phase, &key, &regions.element_seed.clone());
                    regions.own = own;
                    layers = seeded;
                } else {
                    let (seeded, bottom_offset, tile_grid) = draft.enter(ceiling, &model.phases, &phase.clone(), ceiling_type);
                    layers = seeded;
                    bottom = (bottom_offset.is_some(), bottom_offset.unwrap_or(ceiling.offset));
                    grid = (tile_grid.is_some(), tile_grid.unwrap_or(ceiling_type.grid));
                }
                apply = false;
            } else {
                for c in &edited {
                    let bottom_offset = c.bottom_offset.map_or(json!(null), |v| json!(v));
                    let grid_value = c.grid.map_or(json!(null), |v| json!(v));
                    self.run(
                        "ceiling_composition",
                        json!({"id": id, "phase": c.phase, "layers": c.layers, "bottom_offset": bottom_offset, "grid": grid_value}),
                    );
                }
                self.run_region_edits(model, id, &region_edits);
            }
        }
        if !cancel && !apply {
            dialog.phase = phase;
            dialog.layers = layers;
            dialog.bottom = bottom;
            dialog.grid = grid;
            dialog.draft = draft;
            dialog.regions = regions;
            self.ceiling_composition_dialog = Some(dialog);
        }
    }

    /// The slope of the floors the palette shows: a short section of the slab at its angle from its slope arrow's tail, the
    /// angle written on it, and steps that set it through `modify`, as the Slope field does; one that falls keeps falling. A
    /// floor with no slope arrow is flat until one is drawn, which the Slope Arrow tool does.
    fn floor_slope(&mut self, ui: &mut Ui, model: &Model) {
        let ids = self.palette_ids();
        let floor = |id: &Id| match model.elements.get(id) {
            Some(Element::Floor(f)) => Some((f.slope, f.arrow.is_some())),
            _ => None,
        };
        let Some(floors) = ids.iter().map(floor).collect::<Option<Vec<_>>>().filter(|f| !f.is_empty()) else { return };
        ui.label(RichText::new(t("Slope")).strong());
        if !floors.iter().all(|(_, arrow)| *arrow) {
            ui.label(
                RichText::new(t("Flat: it has no slope arrow. Draw one from where its top stays toward where it rises."))
                    .color(pal().muted),
            );
            if self.selected_floor().is_some() && ui.button(t("Draw a slope arrow")).clicked() {
                self.set_tool(Tool::SlopeArrow(None));
            }
            return;
        }
        let slope = floors[0].0;
        let shared = floors.iter().all(|(s, _)| *s == slope);
        if shared {
            let said = format!("{}° ({}%)", text(&json!(slope)), text(&json!(slope.to_radians().tan() * 100.0)));
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(Role::Label, true, tf("Floor slope: {}", &[&said])));
            // The slab's top from the arrow's tail, rising (or falling) at its angle, as long as the picture holds; its
            // thickness square to it.
            let (thick, room) = (8.0, rect.shrink(8.0));
            let a = slope.to_radians() as f32;
            let fits = (room.height() - thick) / a.sin().abs().max(1e-6);
            let tail = if a >= 0.0 { pos2(room.left(), room.bottom() - thick) } else { room.left_top() };
            let (along, across) = (vec2(a.cos(), -a.sin()), vec2(a.sin(), a.cos()) * thick);
            let head = tail + along * room.width().min(fits);
            let p = ui.painter();
            p.extend(Shape::dashed_line(&[tail, pos2(room.right(), tail.y)], Stroke::new(1.0, pal().muted), 4.0, 3.0));
            let slab = vec![tail, head, head + across, tail + across];
            p.add(Shape::convex_polygon(slab, pal().control, Stroke::new(1.0, pal().icon)));
            p.text(rect.right_top() + vec2(-4.0, 4.0), Align2::RIGHT_TOP, said, FontId::proportional(12.0), pal().text);
        }
        let sign = if slope < 0.0 { -1.0 } else { 1.0 };
        let mut pick = None;
        ui.horizontal(|ui| {
            for (label, percent) in [(msg!("Flat"), 0.0), ("1%", 1.0), ("2%", 2.0), ("5%", 5.0)] {
                let degrees = sign * f64::atan(percent / 100.0).to_degrees();
                if ui.selectable_label(shared && (slope - degrees).abs() < 1e-9, t(label)).clicked() {
                    pick = Some(degrees);
                }
            }
        });
        if let Some(degrees) = pick {
            self.run("modify", json!({"ids": ids, "slope": degrees}));
        }
    }

    /// Profile endpoints in their own plane: numeric changes move joined ends just as the grips do.
    fn roof_profile_coordinates(&mut self, ui: &mut Ui) {
        use bimcraft_core::geom::P2;
        if !self.editing_roof_profile() {
            return;
        }
        ui.label(t("Along the reference line; height above the roof base."));
        let Some(sk) = &self.sketch else { return };
        let picked: Vec<_> = sk.picked.iter().copied().collect();
        let &[i] = picked.as_slice() else {
            ui.label(t("Select a profile line to edit its end coordinates."));
            return;
        };
        let Some(line) = sk.lines.get(i) else { return };
        let ends = [line.start(), line.end()];
        let units = self.session.model.units;
        let mut change = None;
        grid(ui, ("roof-profile", i), |ui| {
            for (end, along, label, key) in [
                (0, true, msg!("Start Along"), "profile-start-along"),
                (0, false, msg!("Start Height"), "profile-start-height"),
                (1, true, msg!("End Along"), "profile-end-along"),
                (1, false, msg!("End Height"), "profile-end-height"),
            ] {
                let name = ui.label(t(label));
                let p = ends[end];
                if let Some(typed) = self.field(ui, 1 + i as Id, key, units.length(if along { p.0 } else { p.1 }), name.id, "") {
                    change = Some((p, along, typed));
                }
                ui.end_row();
            }
        });
        if let Some((from, along, typed)) = change {
            match units.parse(&typed) {
                Some(value) => {
                    if let Some(sk) = &mut self.sketch {
                        sk.move_end(from, if along { P2(value, from.1) } else { P2(from.0, value) });
                    }
                    self.status = Status::default();
                }
                None => self.status = Status { text: t("Enter a length in the project's units.").into(), error: true, folders: Vec::new() },
            }
        }
    }

    /// A roof's sketch (a new roof's footprint or Edit Boundary's) with lines picked: their Slope, the angle in degrees the roof's
    /// edges along them rise at, blank for the roof's own. Several picked lines show mixed values honestly and change together, and
    /// Finish Edit Mode sends it with the lines for the core to give the edges along the line theirs (`slopes`).
    fn sketch_slope(&mut self, ui: &mut Ui) {
        let Some(sk) = &self.sketch else { return };
        let roof = match sk.of {
            crate::sketch::Of::Contour(draft) => matches!(draft.target, crate::contour::ContourTarget::Roof { .. }),
            crate::sketch::Of::Edit(id) => matches!(self.session.model.elements.get(id), Some(Element::Roof(_))),
            _ => false,
        };
        let picked: Vec<usize> = sk.picked.iter().copied().collect();
        let (true, Some(&i)) = (roof, picked.first()) else { return };
        let lines: Vec<_> = picked.iter().filter_map(|i| sk.lines.get(*i)).collect();
        let Some(line) = lines.first() else { return };
        let slope = line.slope.unwrap_or(0.0);
        let mixed_pitch = lines.iter().any(|l| l.slope.unwrap_or(0.0) != slope);
        let current = if mixed_pitch {
            t("Varies").to_string()
        } else if slope > 0.0 {
            roof_pitch_text(slope, self.session.model.units)
        } else {
            String::new()
        };
        let mut defines = line.defines_slope.unwrap_or(true);
        let mixed = lines.iter().any(|l| l.defines_slope.unwrap_or(true) != defines);
        if mixed {
            defines = false;
        }
        if ui.add(egui::Checkbox::new(&mut defines, t("Defines Slope")).indeterminate(mixed)).changed()
            && let Some(sk) = &mut self.sketch
        {
            for &i in &picked {
                if let Some(line) = sk.lines.get_mut(i) {
                    line.defines_slope = Some(defines);
                }
            }
        }
        if !defines && !mixed {
            return;
        }
        let mut typed = None;
        grid(ui, ("sketch-slope", &picked), |ui| {
            let name = ui.label(t("Slope"));
            typed = self.field(ui, 1 + i as Id, "sketch-slope", current, name.id, t("Degrees or pitch (6:12, 6/12 or 50%)"));
            ui.end_row();
        });
        let Some(typed) = typed else { return };
        let max = bimcraft_core::model::MAX_SLOPE;
        match if typed.trim().is_empty() { Some(0.0) } else { roof_pitch(&typed) } {
            Some(slope) => {
                if let Some(sk) = &mut self.sketch {
                    for &i in &picked {
                        if let Some(l) = sk.lines.get_mut(i) {
                            l.slope = Some(slope);
                        }
                    }
                }
            }
            None => {
                self.status = Status {
                    text: tf("Degrees from 0 to {}, or positive pitch (6:12, 6/12 or 50%). Blank inherits.", &[&max.to_string()]),
                    error: true,
                    folders: Vec::new(),
                };
            }
        }
    }

    /// A boundary line that Pick Walls placed, picked alone in Modify: the wall it came from, whether it follows the
    /// wall's core or its finish, and its offset. A change puts the line back on the face and is one step of the sketch's
    /// undo, as a grip moved is.
    fn sketch_pick(&mut self, ui: &mut Ui) {
        let Some(sk) = &self.sketch else { return };
        if !matches!(self.tool, Tool::Modify) {
            return;
        }
        let picked: Vec<usize> = sk.picked.iter().copied().collect();
        let [i] = picked[..] else { return };
        let Some(p) = sk.picks.get(&i).copied() else { return };
        let m = Arc::clone(&self.session.model);
        let Some(w) = m.wall(p.wall) else { return };
        let mut core = p.face.is_core();
        let mut typed = None;
        grid(ui, ("sketch-pick", i), |ui| {
            let name = ui.label(t("Wall"));
            let _ = name;
            ui.label(format!("{} ({})", w.type_name, p.wall));
            ui.end_row();
            ui.checkbox(&mut core, t("Extend into wall (to core)"));
            ui.end_row();
            let name = ui.label(t("Offset:"));
            typed = self.field(ui, 3 + i as Id, "sketch-pick-offset", m.length(p.offset), name.id, m.units.name());
            ui.end_row();
        });
        let face_changed = core != p.face.is_core();
        if face_changed && core && bimcraft_core::walls::core_faces(&m, w).is_none() {
            self.status =
                Status { text: msg!("This wall has no core: its faces are its finish faces.").into(), error: true, folders: Vec::new() };
            return;
        }
        let offset = match typed {
            Some(text) if text.trim().is_empty() => Some(0.0),
            Some(text) => m.units.parse(&text),
            None => Some(p.offset),
        };
        let Some(offset) = offset else {
            self.status = Status { text: tf("Offset: a number in {}", &[m.units.name()]), error: true, folders: Vec::new() };
            return;
        };
        if !face_changed && (offset - p.offset).abs() <= f64::EPSILON {
            return;
        }
        if let Some(sk) = &mut self.sketch
            && let Some(p) = sk.picks.get_mut(&i)
        {
            if face_changed {
                p.face = p.face.with_core(core);
            }
            p.offset = offset;
        }
        self.refit_picks();
    }

    /// The Type Selector: the category and the type of what the palette shows, a drop-down of
    /// the category's types.
    pub(crate) fn type_selector(&mut self, ui: &mut Ui, model: &Model, subject: Subject) {
        let (category, mut current) = match subject {
            Subject::Element(id) => match model.elements.get(id) {
                Some(e) => {
                    (model.filed_category(e), self.elements_json(model, &[id]).first().and_then(|j| j["type"].as_str().map(String::from)))
                }
                None => return,
            },
            Subject::Elements(category) => (category, self.shared_type(model)),
            Subject::Mixed(_) => ("multiple categories", None),
            // The Tag tool has none of its own until one is picked: each kind's default.
            Subject::New("tag") => ("tag", self.tag_type_picked().cloned()),
            Subject::New(category) => {
                (category, self.types.get(category).cloned().or_else(|| model.default_type(category).map(String::from)))
            }
            Subject::Plan(_) if self.area_set().is_some() => ("area plan", None),
            Subject::Plan(_) => ("floor plan", None),
            Subject::CeilingPlan => ("ceiling plan", None),
            Subject::View3D => ("3d view", None),
            Subject::Schedule => ("schedule", None),
        };
        // A region being sketched has the type its sketch will make; one selected has its own.
        if matches!(subject, Subject::New("region"))
            && let Some(sk) = &self.sketch
        {
            current = Some(sk.region.0.clone());
        }
        // A component's: its family over its type; every family's types to pick from. A door's, a window's or a column's: the
        // project's own types, then those of its families, each as `Family: Type`.
        let hosted = match category {
            "door" => Some(bimcraft_core::family::Category::Door),
            "window" => Some(bimcraft_core::family::Category::Window),
            "column" => Some(bimcraft_core::family::Category::Column),
            _ => None,
        };
        // An annotation's: its family over its type. A title block's, each title block family's types to pick from, its sheet's
        // to change as the Title Block tool does.
        let annotation = match subject {
            Subject::Element(id) => match model.elements.get(id) {
                Some(Element::Annotation(a)) => Some((a.family.clone(), a.type_name.clone())),
                _ => None,
            },
            _ => None,
        };
        let title_block = annotation.as_ref().is_some_and(|(f, _)| model.families.get(f).is_some_and(|x| x.is_title_block()));
        // A Graphic Legend chooses a door's or a window's type: its own category's types and the other's, grouped, each
        // setting the legend's category and type.
        let legend = category == "graphiclegend";
        type LegendSection = (Option<&'static str>, Vec<(String, String)>);
        let legend_sections: Vec<LegendSection> = if legend {
            [("door", msg!("Door")), ("window", msg!("Window"))]
                .into_iter()
                .filter_map(|(cat, heading)| {
                    let entries: Vec<(String, String)> =
                        bimcraft_core::table::opening_types(model, cat).into_iter().map(|e| (cat.to_string(), e.label)).collect();
                    (!entries.is_empty()).then_some((Some(heading), entries))
                })
                .collect()
        } else {
            Vec::new()
        };
        let legend_current: Option<(String, String)> = if legend {
            let legend_of = |id: &Id| match model.elements.get(id) {
                Some(Element::GraphicLegend(g)) => {
                    let label = bimcraft_core::table::opening_types(model, &g.category)
                        .into_iter()
                        .find(|e| e.family == g.family && e.type_name == g.type_name)
                        .map_or_else(|| g.type_name.clone(), |e| e.label);
                    Some((g.category.clone(), label))
                }
                _ => None,
            };
            match subject {
                Subject::Element(id) => legend_of(&id),
                Subject::Elements(_) => self.palette_ids().first().and_then(legend_of),
                _ => None,
            }
        } else {
            None
        };
        if legend_current.is_some() {
            current = legend_current.as_ref().map(|(_, label)| label.clone());
        }
        let pairs: Vec<(String, String)> = model
            .families
            .iter()
            .filter(|(_, x)| match (category, &self.tool) {
                ("component", Tool::Fixture(key)) => crate::mep::kinds(key).contains(&x.category),
                ("component", _) => {
                    use bimcraft_core::family::Category;
                    !x.category.hosted() && !x.is_profile() && !x.is_truss() && !matches!(x.category, Category::Baluster | Category::Column)
                }
                ("annotation", _) => title_block && x.is_title_block(),
                _ => hosted == Some(x.category),
            })
            .flat_map(|(f, x)| x.types.keys().map(move |t| (f.clone(), t.clone())))
            .collect();
        let label = |(f, t): &(String, String)| format!("{f}: {t}");
        let picked_pair = if category == "component" {
            self.component_type()
        } else if annotation.is_some() {
            annotation.clone()
        } else {
            hosted.and_then(|_| self.opening_pair(model, subject, category))
        };
        let current = match &picked_pair {
            Some(pair) => Some(label(pair)),
            None if category == "component" => None,
            None => current,
        };
        // A tag's: the types for what it names, and none.
        let tags = (category == "tag" && !self.palette_ids().is_empty()).then(|| self.palette_ids());
        let no_type = t("No Type").to_string();
        let current = if tags.is_some() && current.is_none() && self.untyped_tags(model) { Some(no_type.clone()) } else { current };
        // The Tag tool's: each kind's default, or one type where it fits.
        let tool = matches!(subject, Subject::New("tag"));
        let one_kind = matches!(self.tool, Tool::MaterialTag | Tool::Keynote);
        let by_kind = t(if one_kind { msg!("By Default") } else { "By Category" }).to_string();
        let current = if tool { current.or_else(|| Some(by_kind.clone())) } else { current };
        let names: Vec<String> = if let Some(ids) = &tags {
            let of = crate::tagtypes::tagged_kind(model, ids);
            of.as_deref().map(|of| std::iter::once(no_type.clone()).chain(model.tag_types_for(of).cloned()).collect()).unwrap_or_default()
        } else if tool {
            let fit = model.tag_types.iter().filter(|(_, t)| crate::tagtypes::fits_tool(&self.tool, &t.of)).map(|(name, _)| name.clone());
            std::iter::once(by_kind.clone()).chain(fit).collect()
        } else if legend {
            legend_sections.iter().flat_map(|(_, entries)| entries.iter().map(|(_, label)| label.clone())).collect()
        } else if category == "component" || annotation.is_some() {
            pairs.iter().map(label).collect()
        } else if category == "area" {
            // The types of its set: an area is among that set's lines.
            self.area_set().map(|set| crate::areas::types_of(model, &set)).unwrap_or_default()
        } else {
            model.type_names(category).into_iter().map(String::from).chain(pairs.iter().map(label)).collect()
        };
        // The Fascia tool's also lists the loaded profiles no type carries, under a heading: one picked makes its type.
        let profiles = if matches!(subject, Subject::New("fascia")) { self.fascia_profiles() } else { Vec::new() };
        // A floor or a ceiling that follows a room is of the type the room's type names.
        let followed = matches!(subject, Subject::Element(_) | Subject::Elements(_)) && self.follows_a_room(&self.palette_ids());
        let enabled = !(names.is_empty() && profiles.is_empty()) && !followed;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), if enabled { Sense::click() } else { Sense::hover() });
        r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, t("Type Selector")));
        let r = if tags.is_some() && names.is_empty() {
            r.on_hover_text(t("These tags name different kinds of element, and a tag type is for one."))
        } else {
            r
        };
        let p = ui.painter();
        p.rect(
            rect,
            3.0,
            pal().surface,
            Stroke::new(1.0, if r.hovered() && enabled { pal().hover } else { pal().border }),
            StrokeKind::Inside,
        );
        let swatch = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
        // A curb type's own section, where its type is known.
        let curb = |n: &str| if category == "curb" { crate::site::curb_pick::type_of(model, n) } else { None };
        match current.as_deref().and_then(curb) {
            Some(of) => crate::site::curb_pick::swatch(p, swatch, of),
            None => {
                p.rect_filled(swatch, 2.0, pal().bar);
                icons::paint(p, icon(category), swatch.shrink(8.0), pal().icon);
            }
        }
        let x = swatch.right() + 10.0;
        let shown_category = match subject {
            Subject::Element(id) => lang::element_category(model, id, false),
            _ => lang::category(category, false),
        };
        let family = match subject {
            Subject::Plan(_) if self.area_set().is_some() => t("Area Plan").to_string(),
            Subject::Plan(_) => t("Floor Plan").to_string(),
            Subject::CeilingPlan => t("Ceiling Plan").to_string(),
            Subject::View3D => t("3D View").to_string(),
            Subject::Mixed(_) => t("Multiple Categories").to_string(),
            _ => shown_category,
        };
        let (family, below) = match &picked_pair {
            Some((f, t)) => (f.clone(), Some(t.clone())),
            None if names.is_empty() && !profiles.is_empty() => (family, profiles.first().cloned()),
            None => (family, current.clone()),
        };
        let first = if below.is_some() { rect.top() + 16.0 } else { rect.center().y };
        p.text(egui::pos2(x, first), Align2::LEFT_CENTER, family, FontId::proportional(13.0), pal().text);
        if let Some(t) = &below {
            p.text(egui::pos2(x, rect.top() + 34.0), Align2::LEFT_CENTER, t, FontId::proportional(12.5), pal().muted);
        }
        if enabled {
            let c = egui::pos2(rect.right() - 14.0, rect.center().y);
            p.add(Shape::convex_polygon(vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)], pal().icon, Stroke::NONE));
        }
        if r.has_focus() {
            p.rect_stroke(rect, 3.0, crate::style::focus_ring(), StrokeKind::Inside);
        }
        let mut picked = None;
        let mut picked_legend: Option<(String, String)> = None;
        let mut more = false;
        // A component's list holds every family's types, more than a window has room for (issue 64): it scrolls, as tall as
        // the room on the selector's roomier side.
        let window = ui.ctx().content_rect();
        let room = (window.bottom() - rect.bottom()).max(rect.top() - window.top()) - 16.0;
        // As wide as the selector, frame and all: what the list's width sets is the inside of its frame, and a long name is cut
        // short rather than widen it.
        let margin = ui.style().spacing.menu_margin.sum().x;
        let inside = rect.width() - margin;
        Popup::menu(&r).width(inside).show(|ui| {
            ui.set_max_width(inside);
            let walls = category == "wall";
            let mut sections = if walls { type_sections(&names, |n| curtain_type(model, n)) } else { vec![(None, names.clone())] };
            if !profiles.is_empty() {
                sections.push((Some(crate::orbit::FROM_PROFILES), profiles.clone()));
            }
            egui::ScrollArea::vertical().max_height(room.max(100.0)).auto_shrink([false, true]).show(ui, |ui| {
                if legend {
                    for (heading, entries) in &legend_sections {
                        if let Some(h) = heading {
                            ui.label(RichText::new(t(h)).small().strong().color(pal().muted));
                        }
                        for (cat, n) in entries {
                            let active = current.as_ref().is_some_and(|cur| cur == n);
                            ui.horizontal(|ui| {
                                let row = egui::Button::selectable(active, (n.as_str(), egui::Atom::grow())).truncate();
                                let wide = ui.available_width();
                                if ui.add_sized(vec2(wide, 22.0), row).on_hover_text(n.as_str()).clicked() {
                                    picked_legend = Some((cat.clone(), n.clone()));
                                }
                            });
                        }
                    }
                    return;
                }
                for (heading, names) in &sections {
                    if let Some(h) = heading {
                        ui.label(RichText::new(t(h)).small().strong().color(pal().muted));
                    }
                    for n in names {
                        ui.horizontal(|ui| {
                            let mut clicked = false;
                            if walls {
                                let (swatch, sample) = ui.allocate_exact_size(LAYERS, Sense::click());
                                wall_type_sample(ui, swatch, model, n);
                                clicked |= sample.clicked();
                            }
                            if let Some(of) = curb(n) {
                                let side = crate::site::curb_pick::LISTED;
                                let (picture, sample) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                                crate::site::curb_pick::card(ui.painter(), picture, of);
                                clicked |= sample.clicked();
                            }
                            let row = egui::Button::selectable(current.as_ref() == Some(n), (n.as_str(), egui::Atom::grow())).truncate();
                            let wide = ui.available_width();
                            clicked |= ui.add_sized(vec2(wide, 22.0), row).on_hover_text(n.as_str()).clicked();
                            if clicked {
                                picked = Some(n.clone());
                            }
                        });
                    }
                }
            });
            // The library has more railings than a project starts with.
            if category == "railing" {
                ui.separator();
                let row = egui::Button::selectable(false, (t("More Types…"), egui::Atom::grow()));
                let tip = t("Bring in ready-made railings from BIMCraft's library: guards with handrails, wall handrails, pipe rails");
                more = ui.add_sized(vec2(ui.available_width(), 22.0), row).on_hover_text(tip).clicked();
            }
        });
        if more {
            self.open_library(ui.ctx(), Some("railing"), crate::asset_manager::Back::Stay);
        }
        if let Some((cat, chosen)) = picked_legend {
            for id in self.palette_ids() {
                let same = match model.elements.get(id) {
                    Some(Element::GraphicLegend(g)) => {
                        let current_label = bimcraft_core::table::opening_types(model, &g.category)
                            .into_iter()
                            .find(|e| e.family == g.family && e.type_name == g.type_name)
                            .map_or_else(|| g.type_name.clone(), |e| e.label);
                        g.category == cat && current_label == chosen
                    }
                    _ => false,
                };
                if !same {
                    self.run("graphic_legend", json!({"id": id, "category": cat, "type": chosen}));
                }
            }
            return;
        }
        let pair = picked.as_ref().and_then(|n| pairs.iter().find(|p| label(p) == *n)).cloned();
        // What it changes: the elements picked, or with none, the view open (a sheet, which has a type).
        let targets = match subject {
            Subject::Element(id) => vec![id],
            _ => self.palette_ids(),
        };
        match (picked, subject) {
            (Some(n), Subject::Element(id)) if title_block && current.as_ref() != Some(&n) => {
                if let Some(Element::Annotation(a)) = model.elements.get(id)
                    && let Some(sheet) = model.elements.id(a.view)
                {
                    self.run("title_block", json!({"sheet": sheet, "type": n}));
                }
            }
            (Some(n), Subject::Element(_) | Subject::Elements(_)) if current.as_ref() != Some(&n) && pair.is_some() => {
                if let Some((f, t)) = pair {
                    self.run("modify", json!({"ids": targets, "family": f, "type": t}));
                }
            }
            (Some(_), Subject::New("component")) => self.component = pair,
            (Some(_), Subject::New(category @ ("door" | "window" | "column"))) if pair.is_some() => {
                if let Some((f, t)) = pair {
                    self.opening_families.insert(category, f);
                    self.types.insert(category, t);
                }
            }
            (Some(n), Subject::Element(_) | Subject::Elements(_)) if current.as_ref() != Some(&n) => {
                // One of the project's own types takes a door, a window or a column off the family it was of.
                let mut p = json!({"ids": targets, "type": n});
                if tags.is_some() && n == no_type {
                    p["type"] = Value::Null;
                }
                if hosted.is_some() {
                    p["family"] = Value::Null;
                }
                self.modify_type(p);
            }
            (Some(n), Subject::New("region")) => {
                if let Some(sk) = &mut self.sketch {
                    sk.region.0 = n.clone();
                }
                self.types.insert("region", n);
            }
            (Some(n), Subject::New("tag")) if n == by_kind => {
                self.types.remove("tag");
            }
            (Some(n), Subject::New("fascia")) if profiles.contains(&n) => {
                if let Some(name) = self.fascia_type_from(&n) {
                    self.types.insert("fascia", name);
                }
            }
            (Some(n), Subject::New(category)) => {
                self.opening_families.remove(category);
                self.types.insert(category, n);
            }
            _ => {}
        }
    }

    /// A Callout's Reference group: a callout of a fragment, or a mark that opens a drafting view. The drafting view names the
    /// mark; the callout keeps its own number.
    fn callout_reference(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(Element::DetailView(v)) = model.elements.get(id) else { return };
        let views: Vec<String> = model
            .rare("drafting")
            .into_iter()
            .filter_map(|i| match model.elements.get(i) {
                Some(Element::DraftingView(d)) => Some(d.name.clone()),
                _ => None,
            })
            .collect();
        let mut target: Option<String> = v.target.and_then(|t| model.elements.id(t)).and_then(|t| model.view_name(t).map(String::from));
        let mut reference = target.is_some();
        let mut set: Option<Value> = None;
        let mut missing = false;
        let group = "Reference";
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        grid(ui, ("properties", id, group), |ui| {
            let label = ui.label(t("Shows:"));
            let now = if reference { t("Drafting View") } else { t("Callout") };
            let r = ComboBox::from_id_salt("callout-source").selected_text(now).width(180.0).show_ui(ui, |ui| {
                if ui.selectable_label(!reference, t("Callout")).clicked() && reference {
                    reference = false;
                    set = Some(Value::Null);
                }
                if ui.selectable_label(reference, t("Drafting View")).clicked() && !reference {
                    // No drafting view to open: say so, and leave the callout as it is.
                    if views.is_empty() {
                        missing = true;
                    } else {
                        reference = true;
                        target = Some(views[0].clone());
                        set = Some(json!(views[0]));
                    }
                }
            });
            r.response.labelled_by(label.id);
            ui.end_row();
            if reference {
                let label = ui.label(t("Drafting View:"));
                let shown = target.clone().unwrap_or_default();
                let r = ComboBox::from_id_salt("callout-drafting").selected_text(shown).width(180.0).show_ui(ui, |ui| {
                    if views.is_empty() {
                        ui.label(t("No drafting views yet."));
                    }
                    for name in &views {
                        if ui.selectable_label(target.as_deref() == Some(name.as_str()), name).clicked() {
                            target = Some(name.clone());
                            set = Some(json!(name));
                        }
                    }
                });
                r.response.labelled_by(label.id);
                ui.end_row();
            }
        });
        if missing {
            self.status = Status {
                text: t("There are no drafting views: make one with View > Create > Drafting View first.").into(),
                error: true,
                folders: Vec::new(),
            };
        }
        if let Some(drafting) = set {
            self.run("detail_view", json!({"id": id, "drafting": drafting}));
        }
    }

    /// The element's parameters, group by group.
    /// The elements' parameters, group by group: what they share shows, what varies is blank, and cumulative
    /// measurements (Length, Area, Volume, Perimeter, Weight) show their combined total.
    /// An edit changes all of them, in one step.
    fn parameters(&mut self, ui: &mut Ui, model: &Model, ids: &[Id], rows: &[Row]) {
        self.headed.clear();
        let Some(&id) = ids.first() else { return };
        self.callout_reference(ui, model, id);
        self.section_reference(ui, model, id);
        let all = self.elements_json(model, ids);
        let Some(first) = all.first().map(Arc::clone) else { return };
        let mut v: serde_json::Map<String, Value> = rows
            .iter()
            .map(|r| (r.1, r.3))
            .chain([("top_level", Shown), ("enclosed", Shown), ("host", Shown), ("family", Shown)])
            .map(|(k, kind)| (k.to_string(), combined_field(&all, k, kind)))
            .collect();
        // A door's or window's Sill Height is a value of the phase: the room's
        // floor cell under it may finish thicker in the view's phase than the
        // slab, and the threshold stands on that finished floor there, the
        // earlier phases keeping theirs. Properties shows the sill as it
        // stands in the view's phase, not the drawn value alone; typing one
        // sets it as it stands there (see the change below).
        let view_phase = self.graphics_now().phase.filter(|phase| model.phases.contains(phase)).or_else(|| model.phases.last().cloned());
        let sill_rise = |id: &Id| match model.elements.get(*id) {
            Some(Element::Door(o) | Element::Window(o)) => model.opening_sill_rise_in_phase(o, view_phase.as_deref()),
            _ => 0.0,
        };
        if rows.iter().any(|r| r.1 == "sill")
            && ids.iter().all(|id| matches!(model.elements.get(*id), Some(Element::Door(_) | Element::Window(_))))
        {
            let effective: Vec<f64> =
                ids.iter().filter_map(|id| model.elements.get(*id).map(|e| model.sill_height_in_phase(e, view_phase.as_deref()))).collect();
            v.insert(
                "sill".into(),
                match effective.first().filter(|one| effective.iter().all(|other| other == *one)) {
                    Some(one) => json!(one),
                    None => Value::Null,
                },
            );
        }
        let v = Value::Object(v);
        let levels: Vec<String> = model.levels().iter().map(|(_, l)| l.name.clone()).collect();
        // What an element points at is in its JSON as a GUID, or as an id for the one beside it.
        let id_of = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(Guid::parse).and_then(|g| model.elements.id(g)));
        let level_name = |v: &Value| id_of(v).and_then(|l| model.level(l)).map_or_else(String::new, |l| l.name.clone());
        // Components all of work plane-based families show where they are on their work planes.
        let based = ids.iter().all(|id| match model.elements.get(*id) {
            Some(Element::Component(c)) => model.families.get(&c.family).is_some_and(|f| f.work_plane_based),
            _ => false,
        });
        let mut groups: Vec<&'static str> = Vec::new();
        // An image on a sheet or in a section has no level, the one constraint an image has.
        let no_level = first["category"] == "image" && first["level"].is_null();
        for (g, ..) in rows {
            if !groups.contains(g) && !(no_level && *g == "Constraints") {
                groups.push(g);
            }
        }
        let mut change: Option<(&str, Result<Value, String>)> = None;
        // A second field the change sets with it: a room's Limit Offset, kept where its top is as its Upper Limit changes.
        let mut also: Option<(&str, Value)> = None;
        let mut crop = None;
        let mut range = false;
        let mut sheet_revisions = false;
        // An element a link was clicked for: the selection.
        let mut select = None;
        // A view named in a view or a viewport's rows: its own properties replace this element's.
        let mut view_properties = None;
        // A stair's sign clicked: the rules it is outside of, in a window of their own.
        let mut findings = false;
        // A framing type whose Type Properties were asked for.
        let mut edit_framing = None;
        // A starter framing type the project lacks, picked: `frame` makes it and frames the selection with it.
        let mut frame_with: Option<String> = None;
        let units = model.units;
        let f = Format::of(model, self.show_units);
        // A note on a sheet sits in paper mm.
        let paper = matches!(model.elements.get(id), Some(Element::Text(n)) if model.sheet(n.view).is_some());
        // A floor or a ceiling that follows a room: its level and offset are the room's, shown and not typed.
        let followed = self.follows_a_room(ids);
        // The selected components' family, and their instance parameters' values: those of the parameter group a row's group
        // is listed in that group, so the palette shows each group once.
        let component = self.one_family(model, ids);
        let materials: Vec<String> = model.materials.keys().cloned().collect();
        let mut component_change = None;
        self.headed = groups.clone();
        for group in groups {
            let open = !self.collapsed.contains(group);
            if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
                self.collapsed.insert(group);
            }
            if !open {
                continue;
            }
            grid(ui, ("properties", id, group), |ui| {
                for &(_, key, label, kind) in rows.iter().filter(|r| r.0 == group) {
                    if !work_plane_row(label, based) {
                        continue;
                    }
                    let val = &v[key];
                    // A length one element hasn't got (a straight wall's radius): no row.
                    if ids.len() == 1 && val.is_null() && matches!(kind, LengthShown | LengthIf | ShownIf) {
                        continue;
                    }
                    // An image has a page, a paper and a scale when it is a PDF's page, and no row of them else; nor does it snap
                    // to its lines when it has none to snap to.
                    let flag = key == "front" || (key == "snaps" && !first["paper"].is_null());
                    if ids.len() == 1 && first["category"] == "image" && val.is_null() && !flag {
                        continue;
                    }
                    if ids.len() == 1 && !relevant(&first, key) {
                        continue;
                    }
                    // Show Steps is for a dimension along a stair's steps, which the core tells: no other has steps to count.
                    let counts = |id: &Id| matches!(model.elements.get(id), Some(Element::Dimension(d)) if bimcraft_core::stairs::measure::countable(model, d));
                    if key == "steps" && first["category"] == "dimension" && !ids.iter().all(counts) {
                        continue;
                    }
                    // On a sheet and in a drafting view there is no model to be in front of.
                    let on_paper = first["category"] == "image"
                        && key == "front"
                        && id_of(&first["view"])
                            .is_some_and(|v| matches!(model.elements.get(v), Some(Element::Sheet(_) | Element::DraftingView(_))));
                    let label = if on_paper { msg!("Draw in Front of Lines") } else { label };
                    // A sub-division's offset is its own, and so is what a hedge or a planting area stands over its ground, and
                    // a framing system under its floor.
                    let own_offset = matches!(first["category"].as_str(), Some("toposolid" | "hedge" | "plantingarea" | "framingsystem"));
                    let kind = match kind {
                        // A sheet's Revision is its last revision's number, and typed only for a sheet that has none.
                        Text if key == "revision"
                            && ids.iter().any(|id| model.sheet(*id).is_some() && model.current_revision(*id).is_some()) =>
                        {
                            Shown
                        }
                        Height if !v["top_level"].is_null() => LengthShown,
                        // A hosted element's offset is its host's to set, but for these.
                        Length if key == "offset" && !v["host"].is_null() && !own_offset => LengthShown,
                        Point if paper => PaperPoint,
                        Length if followed && key == "offset" => LengthShown,
                        // A plumb cut has no fascia depth: grey, as Revit shows it.
                        Length if key == "fascia_depth" && matches!(v["rafter_cut"].as_str(), None | Some("plumb")) => LengthShown,
                        kind => kind,
                    };
                    let label = t(label);
                    let name = ui.label(label);
                    // A row whose name doesn't say all it does: what it means, on hover.
                    let name = match model.elements.get(id) {
                        Some(Element::Level(_)) if key == "building_story" => {
                            name.on_hover_text(t("Unticked: a height that is no floor, such as the top of a footing"))
                        }
                        Some(Element::ModelGroup(_)) if key == "flexible" => name.on_hover_text(t(crate::groups::FLEXIBLE_TIP)),
                        _ if key == "annotation_crop.on" => name.on_hover_text(t(crate::ANNOTATION_CROP_TIP)),
                        _ if key.starts_with("annotation_crop.") => name.on_hover_text(t(crate::ANNOTATION_MARGIN_TIP)),
                        Some(Element::Wall(_)) if key == "join" => name.on_hover_text(t(
                            "Allows connections at both ends of this wall. Connected walls can move together when dragged.",
                        )),
                        _ => name,
                    };
                    match kind {
                        // A component's Work Plane, `Level : Level 1`: what it is on in the interface's words, its name as it is.
                        Shown if key == "work_plane" => {
                            let said = text(val);
                            let said = said.split_once(" : ").map_or(said.clone(), |(what, name)| format!("{} : {name}", t(what)));
                            ui.label(RichText::new(said).color(pal().muted));
                        }
                        // A stair inside its building code whose flights are in each other's way: that, not that all is well.
                        Shown
                            if key == "code_check"
                                && ids.len() == 1
                                && first["flights_overlap"].is_number()
                                && first["code_findings"].as_array().is_none_or(Vec::is_empty) =>
                        {
                            let by = first["flights_overlap"].as_f64().unwrap_or(0.0);
                            ui.label(RichText::new(crate::codes::overlap_label(model, by)).color(crate::codes::OUTSIDE))
                                .on_hover_text(t("Move the flights apart, or make the stair narrower"));
                        }
                        // A stair outside its building code: how many rules, and a click lists them.
                        Shown
                            if key == "code_check"
                                && ids.len() == 1
                                && first["code_findings"].as_array().is_some_and(|f| !f.is_empty()) =>
                        {
                            let n = first["code_findings"].as_array().map_or(0, Vec::len);
                            let said = if n == 1 { t("Outside 1 rule").to_string() } else { tf("Outside {} rules", &[&n.to_string()]) };
                            // Its flights in each other's way too.
                            let said = match first["flights_overlap"].as_f64() {
                                Some(by) => format!("{said}; {}", crate::codes::overlap_label(model, by)),
                                None => said,
                            };
                            let r = ui
                                .add(Button::new(RichText::new(said).color(crate::codes::OUTSIDE)).small())
                                .on_hover_text(t("Click to see which rules, and what would bring it inside them"));
                            if r.clicked() {
                                findings = true;
                            }
                        }
                        Shown | ShownIf => {
                            let said = text(val);
                            ui.label(RichText::new(t(&said)).color(pal().muted));
                        }
                        // Kept while the annotation crop is off, and not in use.
                        Paper if v["annotation_crop.on"] == false => {
                            ui.label(RichText::new(shown(Paper, val, &f)).color(pal().muted));
                        }
                        // An angle's degrees; else lengths.
                        Values if v["kind"] == "angular" => {
                            ui.label(RichText::new(shown(Angle, val, &f)).color(pal().muted));
                        }
                        LengthShown | AreaShown | Mm2Shown | VolumeShown | Mm3Shown | PowerShown | AirflowShown | Weight | Ratio
                        | MetresShown | Values => {
                            ui.label(RichText::new(shown(kind, val, &f)).color(pal().muted));
                        }
                        LevelName => {
                            ui.label(RichText::new(level_name(val)).color(pal().muted));
                        }
                        ViewName => {
                            let view = id_of(val).filter(|v| model.view_name(*v).is_some());
                            let name = view.and_then(|v| model.view_name(v)).unwrap_or_default();
                            if view.is_some() && !name.is_empty() {
                                let r = ui.link(name);
                                r.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
                                if r.clicked() {
                                    view_properties = view;
                                }
                            } else {
                                ui.label(RichText::new(name).color(pal().muted));
                            }
                        }
                        Range => {
                            // One plan's from its levels by name; plans picked together, each from its own level.
                            let r = wide_button(ui, t("Edit…"));
                            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Edit {}", &[label])));
                            range |= r.clicked();
                        }
                        SheetRevisions => {
                            let r = wide_button(ui, t("Edit…"));
                            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Edit {}", &[label])));
                            sheet_revisions |= r.clicked();
                        }
                        Crop => {
                            let mut on = !val.is_null();
                            let r = ui.checkbox(&mut on, "");
                            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
                            if r.labelled_by(name.id).changed() {
                                crop = Some(on);
                            }
                        }
                        Percent => {
                            // While it is dragged, the value is the slider's own; let go (or stepped by a key), the element's.
                            let held = egui::Id::unique(("percent", id, key));
                            let mut v = ui.data(|d| d.get_temp::<f64>(held)).unwrap_or_else(|| val.as_f64().unwrap_or(0.0));
                            let r = ui.add(egui::Slider::new(&mut v, 0.0..=100.0).step_by(1.0).suffix(" %")).labelled_by(name.id);
                            if r.dragged() {
                                ui.data_mut(|d| d.insert_temp(held, v));
                            } else if r.drag_stopped() || r.changed() {
                                ui.data_mut(|d| d.remove::<f64>(held));
                                change = Some((key, Ok(json!(v.round().clamp(0.0, 100.0) as u8))));
                            }
                        }
                        TypedFlag if matches!(model.elements.get(id), Some(Element::Tag(t)) if t.type_name.is_some()) => {
                            let names = [t("By Type").to_string(), t("Yes").to_string(), t("No").to_string()];
                            let now = val.as_bool().map_or(0, |on| if on { 1 } else { 2 });
                            if let Some(i) =
                                combo(ui, (id, key), name.id, &names[now], &names).and_then(|j| names.iter().position(|n| *n == j))
                            {
                                change = Some((key, Ok([Value::Null, json!(true), json!(false)][i].clone())));
                            }
                        }
                        Flag | TypedFlag => {
                            let mut on = val.as_bool().unwrap_or(false);
                            // A flip its family has no arrow for can be taken off, not made.
                            let way = [FlipWay::Hand, FlipWay::Facing].into_iter().find(|w| key.strip_prefix("flip_") == Some(w.key()));
                            let can = |w| ids.iter().filter_map(|id| model.elements.get(*id)).all(|e| model.flips(e).can(w));
                            let r = ui.add_enabled(on || way.is_none_or(can), Checkbox::without_text(&mut on));
                            let r = r.on_disabled_hover_text(t("Its family has no flip arrow for this way."));
                            // A checkbox without text names itself "" for screen readers: give it its row's name.
                            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
                            if r.labelled_by(name.id).changed() {
                                change = Some((key, Ok(json!(on))));
                            }
                        }
                        Level if followed && key == "level" => {
                            ui.label(RichText::new(level_name(val)).color(pal().muted));
                        }
                        Level => {
                            if let Some(l) = combo(ui, (id, key), name.id, &level_name(val), &levels) {
                                change = Some((key, Ok(json!(l))));
                            }
                        }
                        UpperLimit => {
                            let none = t("Not Bounded");
                            let options: Vec<String> = std::iter::once(none.to_string()).chain(levels.iter().cloned()).collect();
                            let now = if val.is_null() { none.to_string() } else { level_name(val) };
                            if let Some(l) = combo(ui, (id, key), name.id, &now, &options) {
                                let upper = levels.iter().position(|n| *n == l).and_then(|i| model.levels().get(i).map(|(lid, _)| *lid));
                                // One room: its top stays where it is, its Limit Offset now measured from the new limit.
                                if let ([_], Some(Element::Room(r))) = (ids, model.elements.get(id)) {
                                    let (_, top) = model.room_span(r);
                                    let from = upper.map_or_else(|| model.elevation(r.level), |u| model.elevation(u));
                                    also = Some(("limit_offset", json!(top - from)));
                                }
                                change = Some((key, Ok(if l == none { Value::Null } else { json!(l) })));
                            }
                        }
                        // None, or one of the project's scope boxes by name; picked, by id. A section or an elevation is
                        // offered only the boxes its line runs square to.
                        ScopeBox => {
                            let none = t("None").to_string();
                            let fits = |sb: &bimcraft_core::scope_box::ScopeBox| {
                                ids.iter().all(|v| model.elements.get(*v).is_none_or(|e| bimcraft_core::scope_box::fits(e, sb)))
                            };
                            let boxes: Vec<(Id, String, String)> = model
                                .rare(bimcraft_core::scope_box::CATEGORY)
                                .into_iter()
                                .filter_map(|b| match model.elements.get(b) {
                                    // The box it is on is listed whatever it is, so the drop-down says it.
                                    Some(Element::ScopeBox(sb)) => {
                                        let guid = serde_json::to_value(model.guid(b)).ok()?.as_str()?.to_string();
                                        (fits(sb) || val.as_str() == Some(guid.as_str())).then(|| (b, sb.name.clone(), guid))
                                    }
                                    _ => None,
                                })
                                .collect();
                            let options: Vec<String> =
                                std::iter::once(none.clone()).chain(boxes.iter().map(|(_, n, _)| n.clone())).collect();
                            let now =
                                boxes.iter().find(|(_, _, g)| val.as_str() == Some(g.as_str())).map_or(none.clone(), |(_, n, _)| n.clone());
                            if let Some(picked) = combo(ui, (id, key), name.id, &now, &options) {
                                let to = boxes.iter().find(|(_, n, _)| *n == picked).map_or(Value::Null, |(b, _, _)| json!(b));
                                change = Some((key, Ok(to)));
                            }
                        }
                        TopLevel => {
                            let none = t("Unconnected");
                            let options: Vec<String> = std::iter::once(none.to_string()).chain(levels.iter().cloned()).collect();
                            let current = if val.is_null() { none.to_string() } else { level_name(val) };
                            if let Some(l) = combo(ui, (id, key), name.id, &current, &options) {
                                change = Some((key, Ok(if l == none { Value::Null } else { json!(l) })));
                            }
                        }
                        // Shown by its label; a centre line by default, which the wall's JSON leaves out.
                        LocationLine => {
                            let now = val.as_str().and_then(Location::from_name).unwrap_or_default();
                            let options: Vec<String> = Location::ALL.iter().map(|l| t(l.label()).to_string()).collect();
                            if let Some(l) = combo(ui, (id, key), name.id, t(now.label()), &options)
                                && let Some(loc) = Location::ALL.iter().find(|loc| t(loc.label()) == l)
                            {
                                change = Some((key, Ok(json!(loc.name()))));
                            }
                        }
                        // A wall's way of measuring a room: the project's while it measures every wall one way, its own by wall.
                        WallAreaChoice => {
                            let area = |w: &bimcraft_core::model::Wall| match model.room_area {
                                RoomArea::Centre => WallArea::Centre,
                                RoomArea::Finish => WallArea::Finish,
                                RoomArea::Wall => w.room_area.unwrap_or(model.room_area_default),
                            };
                            let values: Vec<WallArea> = ids
                                .iter()
                                .filter_map(|i| match model.elements.get(*i) {
                                    Some(Element::Wall(w)) => Some(area(w)),
                                    _ => None,
                                })
                                .collect();
                            let now = values.first().copied().or_else(|| model.room_area.uniform()).unwrap_or_default();
                            let same = values.windows(2).all(|w| w[0] == w[1]);
                            let said = if same { t(now.label()).to_string() } else { t("Varies").to_string() };
                            let options: Vec<String> = WallArea::ALL.iter().map(|a| t(a.label()).to_string()).collect();
                            ui.add_enabled_ui(model.wall_area_editable(), |ui| {
                                if let Some(picked) = combo(ui, (id, key), name.id, &said, &options)
                                    && let Some(a) = WallArea::ALL.iter().find(|a| t(a.label()) == picked)
                                {
                                    change = Some((key, Ok(json!(a.name()))));
                                }
                            });
                        }
                        OfRevision => {
                            let now = val.as_str().and_then(Guid::parse);
                            if let Some(to) = crate::revisions::combo(ui, (id, key), name.id, model, now) {
                                change = Some((key, Ok(to)));
                            }
                        }
                        LineStyle => {
                            let options: Vec<String> = model.line_styles.keys().cloned().collect();
                            if let Some(s) = style_combo(ui, (id, key), name.id, val.as_str().unwrap_or_default(), &options, model) {
                                change = Some((key, Ok(json!(s))));
                            }
                        }
                        // Invisible lines first, then the styles; picked, none is null.
                        RegionLines => {
                            let invisible = t("<Invisible lines>").to_string();
                            let options: Vec<String> =
                                std::iter::once(invisible.clone()).chain(model.line_styles.keys().cloned()).collect();
                            let now = val.as_str().map_or(invisible.clone(), str::to_string);
                            if let Some(s) = style_combo(ui, (id, key), name.id, &now, &options, model) {
                                change = Some((key, Ok(if s == invisible { Value::Null } else { json!(s) })));
                            }
                        }
                        Justification => {
                            let names = [("top", "Top"), ("centre", "Centre"), ("bottom", "Bottom")];
                            let now = names.iter().find(|(k, _)| val.as_str() == Some(k)).map_or("Centre", |(_, n)| n);
                            let options: Vec<String> = names.iter().map(|(_, n)| t(n).to_string()).collect();
                            if let Some(j) = combo(ui, (id, key), name.id, t(now), &options)
                                && let Some((k, _)) = names.iter().find(|(_, n)| t(n) == j)
                            {
                                change = Some((key, Ok(json!(k))));
                            }
                        }
                        Choice(names) => {
                            let now = names.iter().find(|(k, _)| val.as_str() == Some(k)).or(names.first()).map_or("", |(_, n)| n);
                            let options: Vec<String> = names.iter().map(|(_, n)| t(n).to_string()).collect();
                            if let Some(j) = combo(ui, (id, key), name.id, t(now), &options)
                                && let Some((k, _)) = names.iter().find(|(_, n)| t(n) == j)
                            {
                                // A two cut chosen for a roof with no Fascia Depth yet starts with one, not at a knife edge.
                                if key == "rafter_cut"
                                    && *k != "plumb"
                                    && let Some(Element::Roof(r)) = model.elements.get(id)
                                    && r.fascia_depth == 0.0
                                {
                                    also = Some(("fascia_depth", json!(bimcraft_core::fascia::first_depth(model, r))));
                                }
                                // A choice without a value is the setting left out.
                                change = Some((key, Ok(if k.is_empty() { Value::Null } else { json!(k) })));
                            }
                        }
                        BeamType => {
                            let by_type = t("By Type").to_string();
                            let options: Vec<String> =
                                std::iter::once(by_type.clone()).chain(model.type_names("beam").into_iter().map(String::from)).collect();
                            if let Some(n) = combo(ui, (id, key), name.id, val.as_str().unwrap_or_default(), &options) {
                                change = Some((key, Ok(if n == by_type { Value::Null } else { json!(n) })));
                            }
                        }
                        PlantType => {
                            let types = self.plant_types();
                            let of = |f: &str, ty: &str| (v["family"].as_str(), val.as_str()) == (Some(f), Some(ty));
                            let now = types.iter().find(|(f, ty, _)| of(f, ty)).map_or("", |(_, _, shown)| shown);
                            let options: Vec<String> = types.iter().map(|(_, _, shown)| shown.clone()).collect();
                            if let Some((f, ty, _)) =
                                combo(ui, (id, key), name.id, now, &options).and_then(|j| types.iter().find(|(_, _, shown)| *shown == j))
                            {
                                change = Some((key, Ok(json!(ty))));
                                also = Some(("family", json!(f)));
                            }
                        }
                        HedgeRows => {
                            let options: Vec<String> = (1..=3u8).map(|n| n.to_string()).collect();
                            let now = val.as_u64().map(|n| n.to_string()).unwrap_or_default();
                            if let Some(n) = combo(ui, (id, key), name.id, &now, &options).and_then(|j| j.parse::<u64>().ok()) {
                                change = Some((key, Ok(json!(n))));
                            }
                        }
                        // A floor's or a roof's framing (a wall's is its type's, in Type Properties).
                        Framing => {
                            let none = t("None").to_string();
                            // The project's framing types, and the starter ones an older project lacks, which picking makes.
                            let missing = bimcraft_core::framing::PRESETS.into_iter().filter(|n| !model.types.framing.contains_key(*n));
                            let options: Vec<String> = std::iter::once(none.clone())
                                .chain(model.types.framing.keys().cloned())
                                .chain(missing.map(String::from))
                                .collect();
                            let framed = val.as_str().filter(|n| model.types.framing.contains_key(*n));
                            let now = framed.map_or(none.clone(), str::to_string);
                            ui.horizontal(|ui| {
                                let tall = ui.spacing().interact_size.y;
                                let wide = (ui.available_width() - tall - ui.spacing().item_spacing.x).max(40.0);
                                let picked = ui.allocate_ui(vec2(wide, tall), |ui| combo(ui, (id, key), name.id, &now, &options)).inner;
                                if let Some(n) = picked {
                                    if n != none && !model.types.framing.contains_key(&n) {
                                        frame_with = Some(n);
                                    } else {
                                        change = Some((key, Ok(if n == none { Value::Null } else { json!(n) })));
                                    }
                                }
                                let edit = t("Edit Framing Type");
                                let r = ui.add_enabled(framed.is_some(), Button::new("…").min_size(vec2(tall, tall)));
                                r.widget_info(|| WidgetInfo::labeled(Role::Button, framed.is_some(), edit));
                                if r.on_hover_text(edit).clicked() {
                                    edit_framing = framed.map(str::to_string);
                                }
                            });
                        }
                        // Revit's greyed checkbox: Attach Top/Base and Detach Top/Base change it. Beside it, what it's attached to.
                        Attached => {
                            ui.horizontal(|ui| {
                                let mut on = !val.is_null();
                                let r = ui.add_enabled(false, Checkbox::new(&mut on, ""));
                                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, false, on, label));
                                r.labelled_by(name.id);
                                if let Some(other) = id_of(val)
                                    && link(ui, model, other)
                                {
                                    select = Some(other);
                                }
                            });
                        }
                        Link => {
                            if let Some(other) = id_of(val)
                                && link(ui, model, other)
                            {
                                select = Some(other);
                            }
                        }
                        RoofPitch => {
                            let pitches: Vec<_> = ids
                                .iter()
                                .filter_map(|id| match model.elements.get(*id) {
                                    Some(Element::Roof(r)) => model.roof_pitch_summary(r).ok(),
                                    _ => None,
                                })
                                .collect();
                            let common = pitches
                                .first()
                                .and_then(|p| p.common)
                                .filter(|p| pitches.iter().all(|s| s.common.is_some_and(|s| (s - *p).abs() < 1e-9)));
                            let current = if pitches.len() == ids.len() {
                                common.map_or_else(|| t("Varies").to_string(), |p| roof_pitch_text(p, units))
                            } else {
                                shown(kind, val, &f)
                            };
                            if let Some(typed) = self.field(ui, id, key, current, name.id, t("Degrees or pitch (6:12, 6/12 or 50%)")) {
                                change = Some((key, parse(kind, &typed, units)));
                            }
                        }
                        Font => {
                            let default = bimcraft_core::text::LETTERING.to_string();
                            let now = val.as_str().filter(|s| !s.trim().is_empty()).map(str::to_string).unwrap_or(default);
                            let options = bimcraft_core::text::families();
                            let mut picked = None;
                            ComboBox::from_id_salt((id, key))
                                .selected_text(&now)
                                .width(ui.available_width())
                                .height(260.0)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    for f in &options {
                                        if ui.selectable_label(f == &now, f).clicked() && f != &now {
                                            picked = Some(f.clone());
                                        }
                                    }
                                });
                            if let Some(font) = picked {
                                change = Some((key, Ok(json!(font))));
                            }
                        }
                        Text | Number | Angle | Slope | Length | LengthIf | Point | PaperPoint | Paper | PaperOr(_) | Outline | Height
                        | Limit(_) | NumberOr(_) | CloudArc | Bearing => {
                            // Blank across a selection may be values that differ, not nothing.
                            let paper_arc = crate::revisions::paper_arc(model);
                            let hint = match kind {
                                Limit(hint) | NumberOr(hint) | PaperOr(hint) if ids.len() == 1 => t(hint),
                                Bearing if ids.len() == 1 => t("By Type"),
                                CloudArc if ids.len() == 1 => paper_arc.as_str(),
                                _ => "",
                            };
                            let tip = if key == "title" && first["category"] == "graphiclegend" {
                                match model.elements.get(id) {
                                    Some(Element::GraphicLegend(g)) => {
                                        let tokens = bimcraft_core::table::graphic_legend_parameter_tokens(model, g);
                                        let mut tip = t("Parameters you can insert in braces {}:").to_string();
                                        for (name, value) in tokens {
                                            tip.push_str(&format!("\n{{{name}}} = {value}"));
                                        }
                                        tip
                                    }
                                    _ => String::new(),
                                }
                            } else {
                                String::new()
                            };
                            let typed = if tip.is_empty() {
                                self.field(ui, id, key, shown(kind, val, &f), name.id, hint)
                            } else {
                                self.field_tip(ui, id, key, shown(kind, val, &f), name.id, hint, &tip)
                            };
                            if let Some(typed) = typed {
                                let value = if kind == Slope { parse_slope(&typed, &f) } else { parse(kind, &typed, units) };
                                change = Some((key, value));
                            }
                        }
                    }
                    ui.end_row();
                }
                if let Some((family, values)) = component.as_ref() {
                    let own =
                        |p: &&bimcraft_core::family::Parameter| p.instance && matches!(p.group(), Under::Group(x) if x.label() == group);
                    let params: Vec<_> = family.parameters.iter().filter(own).collect();
                    if let Some(c) = self.component_rows(ui, id, family, values, &params, &f, &materials) {
                        component_change = Some(c);
                    }
                }
            });
        }
        self.apply_component_change(ids, component_change);
        if ids.len() == 1
            && matches!(v["category"].as_str(), Some("floor" | "ceiling"))
            && model.elements.get(ids[0]).is_some_and(|e| {
                bimcraft_core::room_outline::regions_at(model, e, None)
                    .is_some_and(|regions| regions.iter().any(|region| region.layers.is_some()))
            })
        {
            // Which area this is, said: the element whole, while each room's
            // cell — demarcated in the view on selection — has its own.
            ui.label(
                RichText::new(t(
                    "Area above is the whole element. Each room's cell of it is demarcated in the view and named in Room Merge & Cut.",
                ))
                .small()
                .color(pal().muted),
            );
        }
        if ids.len() == 1 && v["enclosed"] == json!(false) {
            // Redundant is not unenclosed: another room already has this
            // space in the phase counted, and saying the walls don't close
            // sent the designer looking for a gap that isn't there.
            if let Some(other) = v["shares_space_with"].as_u64() {
                ui.label(
                    RichText::new(tf(
                        "Redundant: room {} already has this space. Demolish or delete one of them, or part them with a room separation line.",
                        &[&other.to_string()],
                    ))
                    .color(pal().error),
                );
            } else {
                ui.label(RichText::new(t("Not enclosed: the walls around it don't close.")).color(pal().error));
            }
        }
        if let Some(other) = select {
            self.selection = vec![other];
        }
        if let Some(view) = view_properties {
            self.show_view_properties(view);
        }
        if range {
            self.open_view_ranges(ids);
        }
        if sheet_revisions {
            self.open_sheet_revisions(ids);
        }
        if let Some(name) = edit_framing {
            self.type_dialog = Some(TypeDialog::new(model, "framing", name, ids.to_vec(), self.show_units));
        }
        if let Some(name) = frame_with
            && !self.refuse_unframed(ids)
        {
            self.run("frame", json!({"ids": ids, "type": name}));
        }
        // A view's crop: on to all it shows, or off.
        if let (Some(on), &[view]) = (crop, ids) {
            self.run("crop", if on { json!({"view": view}) } else { json!({"view": view, "region": null}) });
        }
        if findings {
            self.code_findings = Some(id);
        }
        match change {
            Some((key, Ok(val))) => {
                // A Sill Height typed is the sill as it stands in the view's
                // phase, room floor and all: the drawn sill each opening keeps
                // is that less what its cell adds there, so the phase typed in
                // stands at the value typed and the rise stays derived from
                // the division, phase by phase.
                if key == "sill"
                    && let Some(entered) = val.as_f64()
                    && ids.iter().any(|id| sill_rise(id) != 0.0)
                {
                    for id in ids {
                        self.run("modify", json!({"ids": [id], "sill": entered - sill_rise(id)}));
                    }
                    return;
                }
                // A toposolid's Flat Bottom: ticked, its bottom is level where its lowest point's is now; unticked, it
                // follows its top again.
                let (key, val) = match (key, val.as_bool()) {
                    ("flat", Some(on)) => {
                        let lowest = ids.first().map(|id| bimcraft_core::element_json(model, *id)["bottom"][0].clone());
                        ("flat_bottom", if on { lowest.unwrap_or(Value::Null) } else { Value::Null })
                    }
                    (key, _) => (key, val),
                };
                // What a framing system lays shows whether it is its type's or its own; set here, it is its own.
                let own = key.strip_prefix("beams.").map(|k| format!("rule.{k}"));
                let mut p = nested(own.as_deref().unwrap_or(key), val);
                if let Some((k, v)) = also {
                    p[k] = v;
                }
                // A grid or a level taken off its scope box loses its offsets from the box's boundary with it.
                if key == "scope_box"
                    && p["scope_box"].is_null()
                    && ids.iter().all(|id| matches!(model.elements.get(*id), Some(Element::Grid(_) | Element::Level(_))))
                {
                    (p["start_offset"], p["end_offset"]) = (json!(0.0), json!(0.0));
                }
                p["ids"] = json!(ids);
                if key == "framing" && !p["framing"].is_null() && self.refuse_unframed(ids) {
                    return;
                }
                if key == "slope"
                    && let Some(pitch) = p["slope"].as_f64()
                    && ids.iter().any(|id| {
                        let Some(Element::Roof(r)) = model.elements.get(*id) else { return false };
                        model.roof_pitch_summary(r).is_ok_and(|s| s.individual)
                            || model.roof_with_pitch(r, pitch, false).and_then(|r| model.roof_pitch_summary(&r)).is_ok_and(|s| s.individual)
                    })
                {
                    self.roof_slope_dialog = Some(RoofSlopeDialog { before: Arc::clone(&self.session.model), params: p, all: false });
                    return;
                }
                self.run("modify", p);
            }
            Some((key, Err(e))) => self.status = Status { text: format!("{key}: {e}"), error: true, folders: Vec::new() },
            None => {}
        }
    }

    pub(crate) fn roof_slope_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.roof_slope_dialog.take() else { return };
        if !Arc::ptr_eq(&d.before, &self.session.model) {
            self.status = Status {
                text: t("The project changed; enter the roof slope again to review its effect.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        let pitch = d.params["slope"].as_f64().unwrap_or(0.0);
        let mut apply = false;
        let mut cancel = false;
        let r = Modal::new(UiId::unique("roof-slope-change"), t("Roof slope change")).icon(crate::icons::Icon::Roof).width(520.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(tf("New pitch: {}°", &[&text(&json!(pitch))]));
                    ui.radio_value(&mut d.all, false, t("Keep individual edge pitches"));
                    ui.radio_value(&mut d.all, true, t("Apply to all defining edges"));
                    ui.label(t(if pitch == 0.0 {
                        msg!("The roof becomes flat. Stored edge pitches are retained for when it is pitched again.")
                    } else if d.all {
                        msg!("Every slope-defining edge uses the new pitch. Upright edges keep their settings.")
                    } else {
                        msg!("Only inherited pitches change. Individual pitches keep their angles but may move vertically.")
                    }));
                    for id in d.params["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
                        let Some(Element::Roof(old)) = d.before.elements.get(id) else { continue };
                        let Ok(next) = d.before.roof_with_pitch(old, pitch, d.all) else { continue };
                        let (before, after) = (d.before.roof_eave_height(old), d.before.roof_eave_height(&next));
                        let delta = after - before;
                        let units = d.before.units;
                        let length =
                            |mm| if units.imperial() { units.length(mm) } else { format!("{} {}", units.length(mm), units.name()) };
                        ui.separator();
                        let effective = |r| {
                            d.before
                                .roof_pitch_summary(r)
                                .ok()
                                .and_then(|s| s.common)
                                .map_or_else(|| t("Varies").to_string(), |p| format!("{}°", text(&json!(p))))
                        };
                        ui.label(tf("Effective pitches: {} → {}", &[&effective(old), &effective(&next)]));
                        ui.label(tf("Roof {}: eave elevation {} → {}", &[&id.to_string(), &length(before), &length(after)]));
                        let note = if delta.abs() < 1e-6 {
                            t("Eave height is unchanged.").into()
                        } else {
                            tf(if delta < 0.0 { msg!("Eaves move down {}.") } else { msg!("Eaves move up {}.") }, &[&length(delta.abs())])
                        };
                        ui.label(RichText::new(note).strong());
                    }
                    ui.label(t("Base level and offset stay unchanged. Attached walls follow the resulting roof."));
                });
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        apply = ui.button(t("Apply slope")).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                    });
                });
            },
        );
        if apply {
            d.params["roof_slope_mode"] = json!(if d.all { "all" } else { "inherited" });
            d.params["allow_eave_change"] = json!(true);
            self.run("modify", d.params);
        } else if !cancel && !r.should_close() {
            self.roof_slope_dialog = Some(d);
        }
    }

    /// What else the one element the palette shows is tied to, each a link that selects it: a wall's doors and windows, the
    /// walls attached to a roof or a floor, the locked or equal dimensions that hold it. Its host and what it's attached to
    /// are links in its own rows (`Link`, `Attached`).
    fn ties(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(e) = model.elements.get(id) else { return };
        let referring = model.referring(id);
        let of = |categories: &[&str]| -> Vec<Id> {
            let keep = |r: &&Id| model.elements.get(**r).is_some_and(|x| categories.contains(&x.category()));
            referring.iter().filter(keep).copied().collect()
        };
        let openings = if matches!(e, Element::Wall(_)) { of(&["door", "window"]) } else { Vec::new() };
        let walls = if matches!(e, Element::Roof(_) | Element::Floor(_)) { of(&["wall"]) } else { Vec::new() };
        let rows = [(msg!("Openings"), openings), (msg!("Attached Walls"), walls), (msg!("Held by Dimensions"), model.held_by(id))];
        if rows.iter().all(|(_, links)| links.is_empty()) {
            return;
        }
        let group = msg!("Tied To");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut select = None;
        grid(ui, ("ties", id), |ui| {
            for (label, links) in rows.iter().filter(|(_, links)| !links.is_empty()) {
                ui.label(t(label));
                ui.vertical(|ui| {
                    for &other in links {
                        if link(ui, model, other) {
                            select = Some(other);
                        }
                    }
                });
                ui.end_row();
            }
        });
        if let Some(other) = select {
            self.selection = vec![other];
        }
    }

    /// A ramp's flights and landings from its foot as drawn: each flight's slope (its own to type, on a ramp drawn along
    /// a line: the flight grows or shrinks to climb what it did, what comes after moving with its end), length and rise,
    /// the one picked by Tab or a click first; and whether it is flipped.
    fn ramp_flights(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(Element::Ramp(r)) = model.elements.get(id) else { return };
        let group = msg!("Flights and Landings");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let pieces = bimcraft_core::ramps::pieces(model, r);
        let picked = self.canvas.ramp_part.filter(|(s, _)| *s == id).map(|(_, i)| i);
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        if let Some(i) = picked.filter(|i| *i < pieces.len()) {
            order.retain(|j| *j != i);
            order.insert(0, i);
        }
        let units = model.units;
        let mut flipped = r.flipped;
        let mut change: Option<Value> = None;
        let mut failed = None;
        grid(ui, ("ramp-flights", id), |ui| {
            ui.label(t("Flipped")).on_hover_text(t("It climbs the other way: its top where its foot was drawn"));
            if ui.checkbox(&mut flipped, "").changed() {
                change = Some(json!({"id": id, "flipped": flipped}));
            }
            ui.end_row();
            // Its slope three ways, linked: what is typed in one sets them all, and every flight of a ramp drawn along a line.
            let sketched = !r.sketch.is_empty();
            for (u, label) in SLOPES {
                let name = ui.label(t(label)).on_hover_text(t("The ramp's slope: typed in any of the three, the others follow"));
                let now = u.show(r.slope);
                if sketched {
                    ui.label(t("By its sketch"));
                } else if let Some(typed) = self.field(ui, id, &format!("ramp-slope-{label}"), now.clone(), name.id, &now) {
                    match u.read(&typed).filter(|k| (1.0..=50.0).contains(k)) {
                        Some(k) if r.path.is_empty() => change = Some(json!({"id": id, "slope": k})),
                        Some(k) => {
                            let next = bimcraft_core::ramps::with_all_slopes(r, k);
                            change = Some(json!({"id": id, "slope": k, "path": next.path}));
                        }
                        None => failed = Some(tf("`{}` is not a slope from 1 to 50%", &[typed.trim()])),
                    }
                }
                ui.end_row();
            }
            let (mut flights, mut landings) = (0, 0);
            let names: Vec<String> = pieces
                .iter()
                .map(|p| {
                    if p.landing {
                        landings += 1;
                        tf("Landing {}", &[&landings.to_string()])
                    } else {
                        flights += 1;
                        tf("Flight {}", &[&flights.to_string()])
                    }
                })
                .collect();
            for i in order {
                let (Some(p), Some(name)) = (pieces.get(i), names.get(i)) else { continue };
                let label = RichText::new(name).strong();
                ui.label(if picked == Some(i) { label.color(pal().accent) } else { label });
                ui.end_row();
                ui.label(t("Length"));
                ui.label(units.length(p.length()));
                ui.end_row();
                if p.landing {
                    continue;
                }
                ui.label(t("Rise"));
                ui.label(units.length((p.z.1 - p.z.0).abs()));
                ui.end_row();
                for (u, label) in SLOPES {
                    let name = ui.label(t(label)).on_hover_text(t(
                        "How steep this flight is. On a ramp drawn along a line, type it in any of the three: the flight grows or shrinks to climb what it did",
                    ));
                    let now = u.show(p.slope());
                    match p.seg {
                        Some(seg) => {
                            if let Some(typed) = self.field(ui, id, &format!("ramp-{i}-{label}"), now.clone(), name.id, &now) {
                                match u.read(&typed).filter(|k| (1.0..=50.0).contains(k)) {
                                    Some(k) => {
                                        let next = bimcraft_core::ramps::with_slope(r, seg, k);
                                        change = Some(json!({"id": id, "path": next.path}));
                                    }
                                    None => failed = Some(tf("`{}` is not a slope from 1 to 50%", &[typed.trim()])),
                                }
                            }
                        }
                        None => {
                            ui.label(now);
                        }
                    }
                    ui.end_row();
                }
            }
        });
        if let Some(e) = failed {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        } else if let Some(p) = change {
            self.run("modify", p);
        }
    }

    /// A stair drawn along a path, part by part from its foot: each flight and landing and how wide it is, the one picked
    /// on its own on the canvas first. A width typed is that part's own; empty, it is as wide as the stair.
    fn stair_flights(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(Element::Stair(st)) = model.elements.get(id) else { return };
        if st.path.is_empty() {
            return;
        }
        let group = msg!("Flights and Landings");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let parts = bimcraft_core::stairs::stair_parts(st);
        let picked = self.canvas.stair_part.filter(|(s, _)| *s == id).map(|(_, i)| i);
        // The one picked first, then the rest in order.
        let mut order: Vec<usize> = (0..parts.len()).collect();
        if let Some(i) = picked.filter(|i| *i < parts.len()) {
            order.retain(|j| *j != i);
            order.insert(0, i);
        }
        let units = model.units;
        let mut path = st.path.clone();
        let (mut changed, mut failed) = (false, None);
        grid(ui, ("stair-flights", id), |ui| {
            let (mut flights, mut landings) = (0, 0);
            let names: Vec<String> = parts
                .iter()
                .map(|p| {
                    if p.landing {
                        landings += 1;
                        tf("Landing {}", &[&landings.to_string()])
                    } else {
                        flights += 1;
                        tf("Flight {}", &[&flights.to_string()])
                    }
                })
                .collect();
            for i in order {
                let (Some(part), Some(name)) = (parts.get(i), names.get(i)) else { continue };
                let label = RichText::new(name).strong();
                ui.label(if picked == Some(i) { label.color(pal().accent) } else { label });
                ui.end_row();
                let own = path.get(part.segs.0).and_then(|s| s.width);
                let name = ui.label(t("Width")).on_hover_text(t("How wide this flight or landing is; empty for as wide as the stair"));
                let now = own.map_or(String::new(), |w| units.length(w));
                if let Some(typed) = self.field(ui, id, &format!("part-{i}-width"), now, name.id, &units.length(st.width)) {
                    let width = match (typed.trim().is_empty(), units.parse(&typed)) {
                        (true, _) => Some(None),
                        (_, Some(x)) if x > 0.0 => Some(Some(x)),
                        _ => {
                            failed = Some(tf("`{}` is not a length", &[typed.trim()]));
                            None
                        }
                    };
                    if let Some(w) = width {
                        for seg in path.iter_mut().take(part.segs.1 + 1).skip(part.segs.0) {
                            seg.width = w;
                        }
                        changed = true;
                    }
                }
                ui.end_row();
            }
        });
        if let Some(e) = failed {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        } else if changed {
            self.run("modify", json!({"id": id, "path": path}));
        }
    }

    /// A stair's landings and turns, one after another going up: after how many risers, which way the next run goes,
    /// whether the turn is winders and how many, and how long the landing is. A landing is added (where the longest run
    /// is halved), taken away, or all of them placed as the building code asks.
    fn stair_turns(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        use bimcraft_core::model::Landing;
        let Some(Element::Stair(st)) = model.elements.get(id) else { return };
        // A stair drawn along a path, by hand or as a spiral has its landings in what was drawn.
        if !st.path.is_empty() || !st.sketch.is_empty() || st.spiral.is_some() {
            return;
        }
        let group = msg!("Landings and Turns");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        const TURNS: [(f64, &str); 5] =
            [(0.0, "Straight On"), (90.0, "Left"), (-90.0, "Right"), (180.0, "Back, to the Left"), (-180.0, "Back, to the Right")];
        let (n, each, _) = model.flight(st);
        let rules = model.stair_rules();
        let units = model.units;
        let mut landings = st.landings.clone();
        let mut changed = false;
        let mut failed = None;
        grid(ui, ("stair-turns", id), |ui| {
            let mut gone = None;
            for (i, l) in landings.iter_mut().enumerate() {
                let nth = (i + 1).to_string();
                ui.label(RichText::new(tf("Turn {}", &[&nth])).strong());
                if ui.small_button(t("Remove")).on_hover_text(t("Take this landing away: the runs on its two sides become one")).clicked() {
                    gone = Some(i);
                }
                ui.end_row();

                let name = ui.label(t("After Risers"));
                if let Some(typed) = self.field(ui, id, &format!("landing-{i}-at"), l.at.to_string(), name.id, "") {
                    match number(&typed) {
                        Some(x) => (l.at, changed) = (x.round(), true),
                        None => failed = Some(tf("`{}` is not a number", &[&typed])),
                    }
                }
                ui.end_row();

                let name = ui.label(t("Next Run Goes"));
                // A turn by an angle of its own reads as the angle, to the side it goes.
                let own = if l.turn > 0.0 {
                    tf("{}° to the Left", &[&l.turn.to_string()])
                } else {
                    tf("{}° to the Right", &[&(-l.turn).to_string()])
                };
                let now = TURNS.iter().find(|(a, _)| *a == l.turn).map_or(own, |(_, s)| t(s).to_string());
                let options: Vec<String> = TURNS.iter().map(|(_, s)| t(s).to_string()).collect();
                if let Some(picked) = combo(ui, (id, &format!("landing-{i}-turn")), name.id, &now, &options)
                    && let Some((a, _)) = TURNS.iter().find(|(_, s)| t(s) == picked)
                {
                    l.turn = *a;
                    if l.turn == 0.0 {
                        (l.winders, l.balance) = (0, 0);
                    }
                    changed = true;
                }
                ui.end_row();

                if l.turn != 0.0 && l.turn.abs() != 180.0 {
                    let name = ui.label(t("Turn Angle")).on_hover_text(t("Degrees, 5 to 135: to the left, or with a minus to the right"));
                    if let Some(typed) = self.field(ui, id, &format!("landing-{i}-angle"), l.turn.to_string(), name.id, "°") {
                        match number(typed.trim().trim_end_matches('°')) {
                            Some(x) => (l.turn, changed) = (x, true),
                            None => failed = Some(tf("`{}` is not a number", &[&typed])),
                        }
                    }
                    ui.end_row();
                }
                if l.turn != 0.0 {
                    let name = ui.label(t("Winders")).on_hover_text(t("How many winder treads the turn is made of; 0 turns on a landing"));
                    if let Some(typed) = self.field(ui, id, &format!("landing-{i}-winders"), l.winders.to_string(), name.id, "") {
                        match typed.trim().parse::<u32>() {
                            Ok(x) => {
                                (l.winders, changed) = (x, true);
                                if x == 0 {
                                    l.balance = 0;
                                }
                            }
                            Err(_) => failed = Some(tf("`{}` is not a number", &[&typed])),
                        }
                    }
                    ui.end_row();
                    if l.winders > 0 {
                        let name = ui.label(t("Balanced Treads")).on_hover_text(t(
                            "How many treads of the flight on each side the winders run into, so that none comes to a point; 0 fans them round the corner",
                        ));
                        if let Some(typed) = self.field(ui, id, &format!("landing-{i}-balance"), l.balance.to_string(), name.id, "") {
                            match typed.trim().parse::<u32>() {
                                Ok(x) => (l.balance, changed) = (x, true),
                                Err(_) => failed = Some(tf("`{}` is not a number", &[&typed])),
                            }
                        }
                        ui.end_row();
                    } else {
                        l.balance = 0;
                    }
                }
                if l.winders == 0 && matches!(l.turn.abs(), 0.0 | 90.0 | 180.0) {
                    let name = ui
                        .label(t("Next Run Width"))
                        .on_hover_text(t("How wide the run after this landing is; empty for as wide as the run before"));
                    let now = if l.width > 0.0 { units.length(l.width) } else { String::new() };
                    if let Some(typed) = self.field(ui, id, &format!("landing-{i}-width"), now, name.id, &units.length(st.width)) {
                        match (typed.trim().is_empty(), units.parse(&typed)) {
                            (true, _) => (l.width, changed) = (0.0, true),
                            (_, Some(x)) => (l.width, changed) = (x, true),
                            _ => failed = Some(tf("`{}` is not a length", &[typed.trim()])),
                        }
                    }
                    ui.end_row();
                } else {
                    l.width = 0.0;
                }
                if l.winders == 0 {
                    let name = ui
                        .label(t("Landing Length"))
                        .on_hover_text(t("Along the run that climbs onto it; empty for as deep as the stair is wide"));
                    let now = if l.length > 0.0 { units.length(l.length) } else { String::new() };
                    let hint = units.length(st.width);
                    if let Some(typed) = self.field(ui, id, &format!("landing-{i}-length"), now, name.id, &hint) {
                        match (typed.trim().is_empty(), units.parse(&typed)) {
                            (true, _) => (l.length, changed) = (0.0, true),
                            (_, Some(x)) => (l.length, changed) = (x, true),
                            _ => failed = Some(tf("`{}` is not a length", &[typed.trim()])),
                        }
                    }
                    ui.end_row();
                }
            }
            if let Some(i) = gone {
                landings.remove(i);
                changed = true;
            }
            // A landing more, where the longest run is halved.
            if wide_button(ui, t("Add Landing")).clicked() {
                let mut ends: Vec<(f64, f64)> = Vec::new();
                let mut from = 0.0;
                for l in &landings {
                    ends.push((from, l.at));
                    from = l.at + f64::from(l.wound());
                }
                ends.push((from, f64::from(n)));
                if let Some((a, b)) = ends.into_iter().max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0))) {
                    let at = ((a + b) / 2.0).round();
                    let length = rules.landing_length_for(st.width, each, st.tread);
                    let place = landings.iter().position(|l| l.at > at).unwrap_or(landings.len());
                    landings.insert(place, Landing { at, length, ..Landing::default() });
                    changed = true;
                }
            }
            // The landings the building code still asks of it, with the ones it has kept where they are.
            if wide_button(ui, t("Add Landings Due"))
                .on_hover_text(t(
                    "Adds the landings the building code asks where a flight is too long; the landings it has stay as they are",
                ))
                .clicked()
            {
                let locks = bimcraft_core::codes::Locks { risers: true, tread: true, width: true, landings: false };
                match bimcraft_core::codes::solve(model, st, locks).into_iter().find(|p| p.landings.len() > landings.len()) {
                    Some(p) => (landings, changed) = (p.landings, true),
                    None => failed = Some(t("No landing is due: every flight is within what the building code allows.").to_string()),
                }
            }
            ui.end_row();
        });
        if let Some(e) = failed {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        } else if changed {
            self.run("modify", json!({"id": id, "landings": landings}));
        }
    }

    /// A text field that edits as the user types and commits once, when they press Enter or
    /// click away (Escape drops the edit): the text typed, if it changed.
    pub(crate) fn field(&mut self, ui: &mut Ui, id: Id, key: &str, current: String, label: UiId, hint: &str) -> Option<String> {
        self.field_tip(ui, id, key, current, label, hint, "")
    }

    /// [`field`] with a tooltip shown while the pointer rests on it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn field_tip(
        &mut self,
        ui: &mut Ui,
        id: Id,
        key: &str,
        current: String,
        label: UiId,
        hint: &str,
        tip: &str,
    ) -> Option<String> {
        let wid = ui.make_persistent_id(("field", id, key));
        let focused = ui.memory(|m| m.has_focus(wid));
        let mut typed = match &self.edit {
            Some((i, k, t)) if focused && *i == id && k == key => t.clone(),
            _ => current.clone(),
        };
        let r = ui.add(TextEdit::singleline(&mut typed).id(wid).desired_width(f32::INFINITY).hint_text(hint)).labelled_by(label);
        let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
        if r.has_focus() {
            self.edit = Some((id, key.to_string(), typed));
            return None;
        }
        if r.lost_focus() {
            self.edit = None;
            if typed != current && !ui.input(|i| i.key_pressed(Key::Escape)) {
                return Some(typed);
            }
        }
        None
    }

    /// Retain the note only while this selection's field is being edited. A different row can gain focus before this one draws.
    fn family_note(&mut self, ui: &mut Ui, owner: UiId, name: &str, current: &str, label: UiId) -> Option<String> {
        let wid = ui.make_persistent_id((owner, name));
        let mut typed = self.property_notes.remove(&wid).map_or_else(|| current.to_owned(), |(_, value)| value);
        let r = ui.add(TextEdit::multiline(&mut typed).id(wid).desired_rows(2).desired_width(f32::INFINITY)).labelled_by(label);
        if typed != current {
            if r.has_focus() {
                self.property_notes.insert(wid, (ui.ctx().cumulative_frame_nr(), typed));
            } else if r.lost_focus() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                return Some(typed);
            }
        }
        None
    }

    /// The selected components' instance parameters, while they're of one family: as its
    /// parameters name them, lengths and numbers under Dimensions, materials under Materials and
    /// Finishes, yes or no under Other; what a formula works out, shown. An edit changes them all.
    fn component_parameters(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let headed = std::mem::take(&mut self.headed);
        let (Some(&id), Some((f, values))) = (ids.first(), self.one_family(model, ids)) else { return };
        let materials: Vec<String> = model.materials.keys().cloned().collect();
        let fmt = Format::of(model, self.show_units);
        let mut change: Option<(String, Result<Value, String>)> = None;
        // A title block's parameter for sheets is its sheet's, and one of the project's information the project's: each is set
        // there, and isn't listed here.
        let bound = |n: &str| {
            ids.iter().any(|i| model.elements.get(i).is_some_and(|e| bimcraft_core::family::title_block::read_from(model, e, n).is_some()))
        };
        let column = matches!(model.elements.get(id), Some(Element::Component(c)) if model.is_column(c));
        let listed = |p: &&bimcraft_core::family::Parameter| p.instance && !(column && p.name == "Height") && !bound(&p.name);
        // The parameter groups, then the family's own headings; a parameter group the element's own fields headed already holds its
        // parameters (`parameters`).
        for g in Under::listed(f.parameters.iter().filter(listed).map(|p| p.group())) {
            if matches!(&g, Under::Group(x) if headed.contains(&x.label())) {
                continue;
            }
            let params: Vec<_> = f.parameters.iter().filter(|p| listed(p) && p.group() == g).collect();
            if params.is_empty() {
                continue;
            }
            // A heading of Revit's folds under its own name; one of the family's under a key kept for it.
            let group: &'static str = match &g {
                Under::Group(x) => x.label(),
                Under::Own(s) => self.collapse_key(s),
            };
            let open = !self.collapsed.contains(group);
            if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
                self.collapsed.insert(group);
            }
            if !open {
                continue;
            }
            grid(ui, ("component", id, group), |ui| {
                if let Some(c) = self.component_rows(ui, id, f, &values, &params, &fmt, &materials) {
                    change = Some(c);
                }
            });
        }
        self.apply_component_change(ids, change);
    }

    /// The selected components' family, while they're all components of one, and each one's instance values.
    fn one_family<'m>(&self, model: &'m Model, ids: &[Id]) -> Option<(&'m bimcraft_core::family::Family, Vec<Value>)> {
        let families: BTreeSet<&str> = ids.iter().filter_map(|id| model.elements.get(id)?.family().map(|(f, _)| f)).collect();
        let families: Vec<&str> = families.into_iter().collect();
        let [name] = families.as_slice() else { return None };
        let f = model.families.get(*name).filter(|_| ids.iter().all(|i| model.elements.get(i).is_some_and(|e| e.family().is_some())))?;
        Some((f, self.elements_json(model, ids).iter().map(|j| j["values"].clone()).collect()))
    }

    /// Instance parameters `params` of a family, a row each in the grid being drawn, for the components whose `values` are
    /// given (`id` the first): as its parameters name them; what a formula works out, shown. What was edited, if anything.
    #[allow(clippy::too_many_arguments)]
    fn component_rows(
        &mut self,
        ui: &mut Ui,
        id: Id,
        family: &bimcraft_core::family::Family,
        values: &[Value],
        params: &[&bimcraft_core::family::Parameter],
        fmt: &Format,
        materials: &[String],
    ) -> Option<(String, Result<Value, String>)> {
        let owner = self
            .selection
            .iter()
            .fold(UiId::unique(("component parameters", self.project_seq)), |key, id| key.with(self.session.model.guid(*id)));
        let shared = |k: &str| {
            let v = values.first().map_or(&Value::Null, |v| &v[k]);
            if values.iter().all(|x| &x[k] == v) { v.clone() } else { Value::Null }
        };
        let mut change = None;
        // A line-based detail item's Length is the distance between its points, which its grips and `modify` move.
        let line_based = matches!(self.session.model.elements.get(id), Some(Element::Annotation(a)) if a.end.is_some());
        // A column's Height is what its levels make it, or its Unconnected Height: a row of its own says which.
        let m = &self.session.model;
        let column = matches!(m.elements.get(id), Some(Element::Component(c)) if m.is_column(c));
        for p in params {
            if column && p.name == "Height" {
                continue;
            }
            let val = shared(&p.name);
            let name = ui.label(&p.name);
            let kind = match p.kind {
                Holds::Length => Length,
                Holds::Area => Mm2Shown,
                Holds::Volume => Mm3Shown,
                Holds::Power => PowerShown,
                Holds::Airflow => AirflowShown,
                Holds::Angle => Angle,
                _ => Number,
            };
            match p.kind {
                // What a formula works out, or a reporting parameter reads: shown, not typed.
                _ if p.formula.is_some() || p.reporting || (line_based && p.name == bimcraft_core::family::options::LENGTH) => {
                    let text = match p.kind {
                        Holds::Currency => currency_shown(&val, fmt),
                        Holds::FamilyType => choice_said(&val),
                        _ => shown(kind, &val, fmt),
                    };
                    ui.label(RichText::new(text).color(pal().muted));
                }
                Holds::FamilyType => {
                    let choices = family.choices(p.of.unwrap_or_default());
                    let (response, picked) = choice_combo(ui, ("component-choice", id, &p.name), None, &val, &choices);
                    response.labelled_by(name.id);
                    if let Some(v) = picked {
                        change = Some((p.name.clone(), Ok(v)));
                    }
                }
                Holds::Image => {
                    let pictures = &self.session.model.images;
                    if let Some(result) = crate::editor::parameter_image::pick(
                        ui,
                        &mut self.property_picture,
                        owner,
                        &p.name,
                        val.as_str().unwrap_or_default(),
                        pictures,
                        &BTreeMap::new(),
                    ) {
                        change = Some((
                            p.name.clone(),
                            result.map(|selection| selection.picture.as_ref().map_or_else(|| selection.value(), |pic| json!(pic))),
                        ));
                    }
                    let browse = self.property_picture.take_browse();
                    self.browse_picture(ui.ctx(), browse);
                }
                Holds::MultilineText => {
                    if let Some(typed) = self.family_note(ui, owner, &p.name, val.as_str().unwrap_or_default(), name.id) {
                        change = Some((p.name.clone(), Ok(json!(typed))));
                    }
                }
                Holds::Text | Holds::Url | Holds::Currency => {
                    if let Some(typed) = self.field(ui, id, &p.name, val.as_str().unwrap_or_default().to_string(), name.id, "") {
                        change = Some((p.name.clone(), Ok(json!(typed))));
                    }
                }
                Holds::YesNo => {
                    let mut on = val.as_f64().is_some_and(|x| x != 0.0);
                    let r = ui.checkbox(&mut on, "");
                    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &p.name));
                    if r.labelled_by(name.id).changed() {
                        change = Some((p.name.clone(), Ok(json!(on))));
                    }
                }
                Holds::Material => {
                    if let Some(m) = combo(ui, (id, &p.name), name.id, val.as_str().unwrap_or_default(), materials) {
                        change = Some((p.name.clone(), Ok(json!(m))));
                    }
                }
                Holds::Length
                | Holds::Number
                | Holds::Angle
                | Holds::Integer
                | Holds::Area
                | Holds::Volume
                | Holds::Power
                | Holds::Airflow => {
                    if let Some(typed) = self.field(ui, id, &p.name, shown(kind, &val, fmt), name.id, "") {
                        change = Some((p.name.clone(), parse(kind, &typed, fmt.units)));
                    }
                }
            }
            ui.end_row();
        }
        change
    }

    /// A component's instance parameter edited, for every selected component; or what was wrong with what was typed.
    fn apply_component_change(&mut self, ids: &[Id], change: Option<(String, Result<Value, String>)>) {
        match change {
            Some((key, Ok(val))) => {
                self.run("modify", json!({"ids": ids, "params": {key: val}}));
            }
            Some((key, Err(e))) => self.status = Status { text: format!("{key}: {e}"), error: true, folders: Vec::new() },
            None => {}
        }
    }

    /// A distribution board's electrical data, in a group of its own: its distribution system, its mains and the single-pole
    /// breakers it takes, the board that supplies it and the ones it feeds. An edit goes through `panel`; a field emptied takes
    /// its value away.
    fn panel_parameters(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let [id] = ids else { return };
        let Some((id, board)) = bimcraft_core::electrical::board(model, *id) else { return };
        let data = board.panel.clone().unwrap_or_default();
        let group = "Electrical";
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        const NONE: &str = "—";
        let systems: Vec<String> = std::iter::once(NONE.to_string()).chain(model.distribution_systems.keys().cloned()).collect();
        // The other boards, each by what names it: its id and its type.
        let boards: Vec<(Id, String)> = model
            .elements
            .iter()
            .filter_map(|(i, _)| bimcraft_core::electrical::board(model, *i))
            .filter(|(i, _)| *i != id)
            .map(|(i, c)| (i, format!("{i} {}", c.type_name)))
            .collect();
        let upstream = data.supply_from.and_then(|g| model.elements.id(g));
        let supplier = upstream.and_then(|u| boards.iter().find(|(i, _)| *i == u)).map_or_else(|| NONE.to_string(), |(_, n)| n.clone());
        let supplies: Vec<String> = std::iter::once(NONE.to_string()).chain(boards.iter().map(|(_, n)| n.clone())).collect();
        let feeds: Vec<String> = model.panel_feeds(id).iter().map(Id::to_string).collect();
        let mut change: Option<(&str, Value)> = None;
        Frame::new().inner_margin(Margin { left: 8, right: 0, top: 2, bottom: 6 }).show(ui, |ui| {
            let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            Grid::new(("panel-parameters", id)).num_columns(2).striped(true).min_col_width(half).max_col_width(half).show(ui, |ui| {
                let label = ui.label(t("Distribution System"));
                let now = data.distribution.clone().unwrap_or_else(|| NONE.to_string());
                if let Some(picked) = combo(ui, (id, "distribution"), label.id, &now, &systems) {
                    change = Some(("distribution", json!(if picked == NONE { String::new() } else { picked })));
                }
                ui.end_row();
                let label = ui.label(t("Mains"));
                let now = data.mains.map_or_else(String::new, |a| format!("{a}"));
                if let Some(typed) = self.field(ui, id, "mains", now, label.id, "A") {
                    match typed.trim().replace(',', ".").parse::<f64>() {
                        _ if typed.trim().is_empty() => change = Some(("mains", json!(""))),
                        Ok(a) => change = Some(("mains", json!(a))),
                        Err(_) => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a number of amperes", &[t("Mains"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                let label = ui.label(t("Max #1 Pole Breakers"));
                let now = data.slots.map_or_else(String::new, |n| n.to_string());
                if let Some(typed) = self.field(ui, id, "slots", now, label.id, "") {
                    match typed.trim().parse::<u32>() {
                        _ if typed.trim().is_empty() => change = Some(("slots", json!(""))),
                        Ok(n) => change = Some(("slots", json!(n))),
                        Err(_) => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a whole number", &[t("Max #1 Pole Breakers"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                let label = ui.label(t("Supply From"));
                if let Some(picked) = combo(ui, (id, "supply_from"), label.id, &supplier, &supplies) {
                    let id_of = boards.iter().find(|(_, n)| *n == picked).map(|(i, _)| json!(i));
                    change = Some(("supply_from", id_of.unwrap_or_else(|| json!(""))));
                }
                ui.end_row();
                if !feeds.is_empty() {
                    ui.label(t("Supplies"));
                    ui.label(feeds.join(", "));
                    ui.end_row();
                }
            });
        });
        if let Some((key, value)) = change {
            self.run("panel", json!({"id": id, key: value}));
        }
    }

    /// A selected circuit's parameters, edited through `circuit`: its number, breaker, poles, voltage and demand factor, with what
    /// it loads (worked out from its devices) shown.
    fn circuit_parameters(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let [id] = ids else { return };
        let Some(Element::Circuit(c)) = model.elements.get(id) else { return };
        let group = "Electrical";
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        const NONE: &str = "—";
        let id = *id;
        let panel = model.elements.id(c.panel);
        let board = panel.map_or_else(String::new, |b| b.to_string());
        let there: Vec<String> = panel
            .and_then(|b| bimcraft_core::electrical::board(model, b))
            .and_then(|(_, b)| b.panel.as_ref()?.distribution.as_ref().and_then(|n| model.distribution_systems.get(n)))
            .map(|s| s.voltage_names().cloned().collect())
            .unwrap_or_default();
        let voltages: Vec<String> = std::iter::once(NONE.to_string()).chain(there).collect();
        let totals = bimcraft_core::electrical::circuit_totals(model, c);
        let load = totals.as_ref().map_or_else(String::new, |x| format!("{} VA", text(&json!(x.installed_va))));
        let current = totals.as_ref().map_or_else(String::new, |x| format!("{} A", text(&json!(x.current_a))));
        let devices: Vec<String> = c.devices.iter().filter_map(|g| model.elements.id(*g)).map(|d| d.to_string()).collect();
        let mut change: Option<(&str, Value)> = None;
        Frame::new().inner_margin(Margin { left: 8, right: 0, top: 2, bottom: 6 }).show(ui, |ui| {
            let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            Grid::new(("circuit-parameters", id)).num_columns(2).striped(true).min_col_width(half).max_col_width(half).show(ui, |ui| {
                let label = ui.label(t("Circuit Number"));
                if let Some(typed) = self.field(ui, id, "number", c.number.to_string(), label.id, "") {
                    match typed.trim().parse::<u32>() {
                        Ok(n) => change = Some(("number", json!(n))),
                        Err(_) => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a whole number", &[t("Circuit Number"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                let label = ui.label(t("Name"));
                if let Some(typed) = self.field(ui, id, "name", c.name.clone(), label.id, "") {
                    change = Some(("name", json!(typed.trim())));
                }
                ui.end_row();
                let label = ui.label(t("Rating"));
                if let Some(typed) = self.field(ui, id, "rating", text(&json!(c.rating_a)), label.id, "A") {
                    match number(&typed.replace(',', ".")) {
                        Some(a) => change = Some(("rating", json!(a))),
                        None => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a number of amperes", &[t("Rating"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                let label = ui.label(t("Number of Poles"));
                if let Some(typed) = self.field(ui, id, "poles", c.poles.to_string(), label.id, "") {
                    match typed.trim().parse::<u8>() {
                        Ok(n) => change = Some(("poles", json!(n))),
                        Err(_) => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a whole number", &[t("Number of Poles"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                let label = ui.label(t("Voltage"));
                let now = c.voltage.clone().unwrap_or_else(|| NONE.to_string());
                if let Some(picked) = combo(ui, (id, "voltage"), label.id, &now, &voltages) {
                    change = Some(("voltage", json!(if picked == NONE { String::new() } else { picked })));
                }
                ui.end_row();
                let label = ui.label(t("Classification"));
                if let Some(typed) = self.field(ui, id, "classification", c.classification.clone(), label.id, "") {
                    change = Some(("classification", json!(typed.trim())));
                }
                ui.end_row();
                let label = ui.label(t("Demand Factor"));
                if let Some(typed) = self.field(ui, id, "demand_factor", text(&json!(c.demand_factor)), label.id, "") {
                    match number(&typed.replace(',', ".")) {
                        Some(f) => change = Some(("demand_factor", json!(f))),
                        None => {
                            self.status = Status {
                                text: tf("{}: `{}` is not a number", &[t("Demand Factor"), &typed]),
                                error: true,
                                folders: Vec::new(),
                            }
                        }
                    }
                }
                ui.end_row();
                for (name, value) in [
                    (t("Panel"), board),
                    (t("Load"), load),
                    (t("Current"), current),
                    (t("Devices"), if devices.is_empty() { t("None").to_string() } else { devices.join(", ") }),
                ] {
                    ui.label(name);
                    ui.label(value);
                    ui.end_row();
                }
            });
        });
        if let Some((key, value)) = change {
            self.run("circuit", json!({"id": id, key: value}));
        }
    }

    /// The selected elements' values of the project's parameters for their category, in a group of
    /// their own: a field for each, a checkbox for yes or no. An edit sets them all; emptied, a
    /// field takes their values away. Of a group's members held to their type (`held`), only those
    /// that vary by group instance are set here; the rest are shown, as their group type has them.
    fn project_parameters(&mut self, ui: &mut Ui, model: &Model, ids: &[Id], held: bool) {
        // A placed title block's are the Title Blocks category's.
        let cats: BTreeSet<&str> = ids.iter().filter_map(|id| model.elements.get(id)).map(|e| model.parameter_category(e)).collect();
        let (Some(&id), Some(&cat)) = (ids.first(), cats.first()) else { return };
        // Blank across a selection may be values that differ, not none.
        let value = |name: &str| -> Value {
            let of = |i: &Id| model.elements.get(i).and_then(Element::params).and_then(|p| p.get(name)).cloned().unwrap_or(Value::Null);
            let first = of(&id);
            if ids.iter().all(|i| of(i) == first) { first } else { Value::Null }
        };
        // Each group, its own name or Project Parameters. A type parameter's value is in Type Properties, and one a family has
        // tied to it is the family's, above.
        let familys = |n: &str| {
            ids.iter().any(|i| {
                let family = model.elements.get(i).and_then(Element::family).and_then(|(f, _)| model.families.get(f));
                family.is_some_and(|f| f.parameters.iter().any(|q| q.name == n))
            })
        };
        // Mark, Comments and the rest every project has stand there before anything has one.
        let given: Vec<(String, ProjectParameter)> =
            bimcraft_core::type_mark::unset_of(model, cat).map(|g| (g.name.to_string(), g.parameter(model))).collect();
        let mut groups: BTreeMap<&str, Vec<(&String, &ProjectParameter)>> = BTreeMap::new();
        for (n, p) in model.parameters.iter().chain(given.iter().map(|(n, p)| (n, p))) {
            if cats.len() == 1 && p.categories.iter().any(|c| c == cat) && p.scope == Scope::Instance && !familys(n) {
                groups.entry(p.group.as_ref().map_or("Project Parameters", |u| u.label())).or_default().push((n, p));
            }
        }
        let units = model.units;
        let f = Format::of(model, self.show_units);
        for (group, mut params) in groups {
            params.sort_by_key(|(n, _)| in_place(model, n));
            let key: &'static str = if group == "Project Parameters" { "Project Parameters" } else { self.collapse_key(group) };
            let open = !self.collapsed.contains(key);
            if group_header(ui, t(group), open) && !self.collapsed.remove(key) {
                self.collapsed.insert(key);
            }
            if !open {
                continue;
            }
            let mut change: Option<(String, Result<Value, String>)> = None;
            let mut table_asked: Option<(String, Option<String>)> = None;
            grid(ui, ("project-parameters", id, group), |ui| {
                for &(name, p) in &params {
                    let val = photos::told(model, value(name));
                    // Its group type's, for a held member: greyed, name and value.
                    let theirs = held && !p.vary_by_group;
                    // Those every project has are the app's own words; a parameter the project named keeps its name.
                    let own = bimcraft_core::type_mark::is_given(model, name);
                    let label = ui.add_enabled(!theirs, egui::Label::new(if own { t(name) } else { name.as_str() }));
                    let label = if p.description.is_empty() { label } else { label.on_hover_text(&p.description) };
                    if let Some(table) = &p.table {
                        // A row picked from a key table, and what it says under it.
                        let keys: BTreeSet<Option<&str>> = ids
                            .iter()
                            .filter_map(|i| model.elements.get(i))
                            .map(|e| e.params().and_then(|p| p.get(name)).and_then(Value::as_str))
                            .collect();
                        let (varies, now) = (keys.len() > 1, val.as_str());
                        if p.read_only || theirs {
                            ui.add_enabled(false, egui::Label::new(if varies { t("<varies>") } else { now.unwrap_or_default() }));
                        } else {
                            match key_tables::pick_list(ui, (id, name), model, table, now, varies, true, name) {
                                Some(key_tables::Picked::Nothing) => change = Some((name.to_string(), Ok(Value::Null))),
                                Some(key_tables::Picked::Key(k)) => change = Some((name.to_string(), Ok(json!(k)))),
                                Some(key_tables::Picked::EditTable) => table_asked = Some((table.clone(), now.map(str::to_string))),
                                None => {}
                            }
                        }
                        ui.end_row();
                        let rows: Vec<Vec<(String, String)>> = keys.iter().map(|k| key_tables::row_said(model, table, *k)).collect();
                        let tip = tf("From table {}. Change it in Manage > Key Tables.", &[table]);
                        for (i, (column, says)) in rows.first().into_iter().flatten().enumerate() {
                            let same = rows.iter().all(|r| r.get(i).is_some_and(|(_, s)| s == says));
                            let weak = |s: &str| egui::Label::new(RichText::new(s).color(pal().muted)).truncate();
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.add(weak(column)).on_hover_text(&tip);
                            });
                            ui.add(weak(if same { says } else { t("<varies>") })).on_hover_text(&tip);
                            ui.end_row();
                        }
                        continue;
                    }
                    if p.read_only {
                        // Shown, and changed only by a command.
                        ui.add_enabled(false, egui::Label::new(value_shown(p.kind, &val, &f)));
                        ui.end_row();
                        continue;
                    }
                    if theirs {
                        // Its group type's: changed in Edit Group.
                        ui.add_enabled(false, egui::Label::new(value_shown(p.kind, &val, &f)))
                            .on_disabled_hover_text(t("Aligned per group type: change it in Edit Group."));
                        ui.end_row();
                        continue;
                    }
                    let field = match p.kind {
                        ParameterKind::YesNo => {
                            let mut on = val.as_bool().unwrap_or(false);
                            let r = ui.checkbox(&mut on, "");
                            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name.as_str()));
                            if r.labelled_by(label.id).changed() {
                                change = Some((name.to_string(), Ok(json!(on))));
                            }
                            ui.end_row();
                            continue;
                        }
                        ParameterKind::Area => {
                            if let Some(typed) = self.field(ui, id, &format!("params.{name}"), area_shown(&val, &f), label.id, "") {
                                let v = if typed.trim().is_empty() { Ok(Value::Null) } else { area_parsed(&typed, units) };
                                change = Some((name.to_string(), v));
                            }
                            ui.end_row();
                            continue;
                        }
                        ParameterKind::Length => Length,
                        ParameterKind::Volume => VolumeShown,
                        ParameterKind::Angle => Angle,
                        ParameterKind::Number | ParameterKind::Integer => Number,
                        ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => Text,
                    };
                    if let Some(typed) = self.field(ui, id, &format!("params.{name}"), shown(field, &val, &f), label.id, "") {
                        let v = if typed.trim().is_empty() { Ok(Value::Null) } else { parse(field, &typed, units) };
                        change = Some((name.to_string(), v));
                    }
                    ui.end_row();
                }
            });
            if let Some((table, key)) = table_asked {
                self.open_key_tables(Some(&table), key.as_deref());
            }
            match change {
                Some((name, Ok(v))) => {
                    self.run("modify", json!({"ids": ids, "params": {name: v}}));
                }
                Some((name, Err(e))) => self.status = Status { text: format!("{name}: {e}"), error: true, folders: Vec::new() },
                None => {}
            }
        }
    }

    /// The quick turns of a viewport on its sheet: 0°, 90°, 180° and 270°, each one `modify` and one Undo.
    fn viewport_rotation(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        if ids.is_empty() || !ids.iter().all(|id| matches!(model.elements.get(*id), Some(Element::Viewport(_)))) {
            return;
        }
        let angles: Vec<f64> = ids
            .iter()
            .filter_map(|id| match model.elements.get(*id) {
                Some(Element::Viewport(v)) => Some(v.angle),
                _ => None,
            })
            .collect();
        let same = angles.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-9);
        let current = same.then(|| angles[0]);
        ui.horizontal(|ui| {
            for angle in [0.0, 90.0, 180.0, 270.0] {
                let on = current.is_some_and(|now| (now - angle).abs() < 1e-9);
                let r = ui.selectable_label(on, format!("{angle:.0}°")).on_hover_text(t("Rotation"));
                if r.clicked() && !on {
                    self.run("modify", json!({"ids": ids, "angle": angle}));
                }
            }
        });
    }

    /// How a schedule on a sheet splits its rows: how many blocks stand side by side, how tall one may be, how far they stand
    /// apart; and, of what they leave over, where it goes on.
    fn schedule_split(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let &[id] = ids else { return };
        let Some(Element::Viewport(vp)) = model.elements.get(id) else { return };
        // A graphic schedule has drawings, not rows.
        if !matches!(model.elements.get(vp.view), Some(Element::Schedule(sc)) if sc.graphic.is_none()) {
            return;
        }
        let group = msg!("Split Schedule");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let units = model.units;
        let now = vp.split;
        let mut change: Option<Value> = None;
        let mut wrong: Option<String> = None;
        // What is typed in one of them, with the other two as they are; a split of neither blocks nor a height is none.
        let told = |blocks: Option<u32>, height: Option<f64>, gap: Option<f64>| {
            if blocks.is_none() && height.is_none() {
                return Value::Null;
            }
            let mut v = json!({});
            if let Some(n) = blocks {
                v["blocks"] = json!(n);
            }
            if let Some(h) = height {
                v["height"] = json!(h);
            }
            if let Some(g) = gap {
                v["gap"] = json!(g);
            }
            v
        };
        let (blocks, height, gap) = (now.and_then(|s| s.blocks), now.and_then(|s| s.height), now.map(|s| s.gap));
        grid(ui, ("schedule-split", id), |ui| {
            let l =
                ui.label(t(msg!("Blocks"))).on_hover_text(t(msg!("How many blocks of rows stand side by side, each under the headings.")));
            let shown = blocks.map(|n| n.to_string()).unwrap_or_default();
            if let Some(typed) = self.field(ui, id, "split_blocks", shown, l.id, t(msg!("as many as it takes"))) {
                match typed.trim() {
                    "" => change = Some(told(None, height, gap)),
                    typed => match typed.parse::<u32>() {
                        Ok(n) => change = Some(told(Some(n).filter(|n| *n != 1 || height.is_some()), height, gap)),
                        Err(_) => wrong = Some(tf("`{}` is not a whole number", &[typed])),
                    },
                }
            }
            ui.end_row();
            let l = ui
                .label(t(msg!("Block Height")))
                .on_hover_text(t(msg!("The tallest a block may be on paper, its title and headings with it.")));
            let shown = height.map(|h| units.length(h)).unwrap_or_default();
            if let Some(typed) = self.field(ui, id, "split_height", shown, l.id, t(msg!("as tall as it takes"))) {
                match typed.trim() {
                    "" => change = Some(told(blocks, None, gap)),
                    typed => match units.parse(typed) {
                        Some(h) => change = Some(told(blocks, Some(h), gap)),
                        None => wrong = Some(tf("`{}` is not a length", &[typed])),
                    },
                }
            }
            ui.end_row();
            if now.is_some() {
                let l = ui.label(t(msg!("Between Blocks")));
                if let Some(typed) = self.field(ui, id, "split_gap", gap.map(|g| units.length(g)).unwrap_or_default(), l.id, "") {
                    match units.parse(typed.trim()) {
                        Some(g) => change = Some(told(blocks, height, Some(g))),
                        None => wrong = Some(tf("`{}` is not a length", &[typed.trim()])),
                    }
                }
                ui.end_row();
            }
        });
        let left = self.paper.left(&Arc::clone(&self.session.model), id);
        // Changed so that it leaves nothing over, one that another carries on would be refused.
        if change.as_ref().is_some_and(|c| c["height"].is_null() || c["blocks"].is_null()) && left.is_some_and(|l| l.next.is_some()) {
            (change, wrong) = (
                None,
                Some(
                    t(msg!("The rest of this schedule is placed elsewhere: keep both Blocks and Block Height, or delete that part first"))
                        .into(),
                ),
            );
        }
        let mut on: Option<Id> = None;
        if let Some(left) = left {
            let place = |v: Id| match model.elements.get(v) {
                Some(Element::Viewport(v)) => model.sheet(v.sheet).map(|s| s.number.clone()),
                _ => None,
            };
            if let Some(sheet) = vp.continues.and_then(|up| place(model.elements.id(up)?)) {
                ui.label(tf(msg!("Continued from sheet {}"), &[&sheet]));
            }
            match left.next.and_then(place) {
                Some(sheet) => {
                    ui.label(tf(msg!("Continued on sheet {}"), &[&sheet]));
                }
                None if left.lines > 0 => {
                    let said = crate::paper::left_over(left);
                    ui.label(RichText::new(said).color(pal().error));
                    ui.menu_button(t(msg!("Continue on Sheet")), |ui| on = crate::paper::sheets_menu(ui, model).or(on));
                }
                None if left.idle => {
                    ui.label(RichText::new(crate::paper::left_over(left)).color(pal().error));
                }
                None => {}
            }
        }
        if let Some(e) = wrong {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        } else if let Some(split) = change {
            self.run("modify", json!({"id": id, "split": split}));
        } else if let Some(sheet) = on {
            self.continue_on(id, sheet);
        }
    }

    /// A viewport's own part of its title: Detail Number (`detail_number`, its view's number on the sheet, blank for none; one
    /// viewport at a time, since no two there share one) and Title Offset X/Y (`title_offset`, paper mm from the title's base
    /// place: +x right, +y up), so each viewport can place its title where its sheet needs it. Every other title setting is its
    /// viewport type's and is edited in Viewport Type Properties (Edit Type).
    fn viewport_title_offset_properties(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let mut vps: Vec<&bimcraft_core::model::Viewport> = Vec::with_capacity(ids.len());
        for &id in ids {
            match model.elements.get(id) {
                Some(Element::Viewport(v)) if bimcraft_core::sheet::has_view_title(model, v.view) => vps.push(v),
                _ => return,
            }
        }
        let Some(first) = vps.first() else { return };
        let (x, y) = (first.title_offset.0, first.title_offset.1);
        let same_offset = vps.iter().all(|v| v.title_offset == first.title_offset);
        let group = "Viewport Title";
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut change: Option<(&str, Value)> = None;
        let mut field_error: Option<String> = None;
        grid(ui, ("viewport-title-offset", ids[0]), |ui| {
            if let ([id], [vp]) = (ids, vps.as_slice()) {
                let number = vp.detail_number.map(|n| n.to_string()).unwrap_or_default();
                let l = ui.label(t("Detail Number"));
                if let Some(typed) = self.field(ui, *id, "detail_number", number, l.id, "") {
                    match typed.trim() {
                        "" => change = Some(("detail_number", Value::Null)),
                        n => match n.parse::<u64>() {
                            Ok(n) => change = Some(("detail_number", json!(n))),
                            Err(_) => field_error = Some(tf("`{}` is not a number", &[n])),
                        },
                    }
                }
                ui.end_row();
            }

            let xc = if same_offset { format!("{x}") } else { String::new() };
            let l = ui.label(t("Title Offset X"));
            if let Some(typed) = self.field(ui, ids[0], "title_offset_x", xc, l.id, "mm") {
                match typed.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => change = Some(("title_offset", json!([v, y]))),
                    _ => field_error = Some(tf("`{}` is not a number", &[typed.trim()])),
                }
            }
            ui.end_row();

            let yc = if same_offset { format!("{y}") } else { String::new() };
            let l = ui.label(t("Title Offset Y"));
            if let Some(typed) = self.field(ui, ids[0], "title_offset_y", yc, l.id, "mm") {
                match typed.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => change = Some(("title_offset", json!([x, v]))),
                    _ => field_error = Some(tf("`{}` is not a number", &[typed.trim()])),
                }
            }
            ui.end_row();
        });
        if let Some(e) = field_error {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        } else if let Some((field, val)) = change {
            self.run("modify", json!({"ids": ids, field: val}));
        }
    }

    /// The name a group of a project's or a family's own keeps its folding under.
    fn collapse_key(&mut self, group: &str) -> &'static str {
        if let Some(k) = self.collapse_keys.iter().find(|k| **k == group) {
            return k;
        }
        let k: &'static str = Box::leak(group.to_string().into_boxed_str());
        self.collapse_keys.push(k);
        k
    }

    /// A schedule view's own parameters, as Revit's palette has them: its name and category, and
    /// its fields, filters and sorting, each Edit… opening Schedule Properties on its tab.
    fn schedule_parameters(&mut self, ui: &mut Ui) {
        let Some((made, sc)) = self.shown_schedule() else { return };
        if sc.graphic.is_some() {
            let mut rename = None;
            let mut edit = false;
            grid(ui, ("schedule-properties", "Identity Data"), |ui| {
                let label = ui.label(t("View Name"));
                match made {
                    Some(id) => {
                        if let Some(typed) = self.field(ui, id, "name", sc.name.clone(), label.id, "") {
                            rename = Some((id, typed));
                        }
                    }
                    None => {
                        ui.label(RichText::new(&sc.name).color(pal().muted));
                    }
                }
                ui.end_row();
            });
            if ui.button(t("Edit Graphic Schedule…")).clicked() {
                edit = true;
            }
            ui.add_space(4.0);
            if let Some((id, name)) = rename {
                self.run("modify", json!({"id": id, "name": name.trim()}));
            }
            if edit && let Some(id) = made {
                self.open_table_editor(id);
            }
            return;
        }
        let mut open = None;
        let mut rename = None;
        for group in ["Identity Data", "Other"] {
            let unfolded = !self.collapsed.contains(group);
            if group_header(ui, t(group), unfolded) && !self.collapsed.remove(group) {
                self.collapsed.insert(group);
            }
            if !unfolded {
                continue;
            }
            grid(ui, ("schedule-properties", group), |ui| {
                if group == "Identity Data" {
                    let label = ui.label(t("View Name"));
                    match made {
                        Some(id) => {
                            if let Some(typed) = self.field(ui, id, "name", sc.name.clone(), label.id, "") {
                                rename = Some((id, typed));
                            }
                        }
                        // Every project's, as it is: named as the project's once it's changed.
                        None => {
                            ui.label(RichText::new(&sc.name).color(pal().muted));
                        }
                    }
                    ui.end_row();
                    return;
                }
                ui.label(t("Category"));
                ui.label(RichText::new(lang::category(&sc.of, true)).color(pal().muted));
                ui.end_row();
                for (tab, label) in SCHEDULE_TABS {
                    ui.label(t(label));
                    let r = wide_button(ui, t("Edit…"));
                    // Named for what it edits, for screen readers.
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Edit {}", &[t(label)])));
                    if r.clicked() {
                        open = Some(tab);
                    }
                    ui.end_row();
                }
            });
        }
        // Named otherwise, one every project has is just the project's: its tab follows it.
        if let Some((id, name)) = rename
            && self.run("modify", json!({"id": id, "name": name.trim()})).is_some()
            && let Sheet::Schedule(_) = self.sheet
            && schedule::builtin(Some(name.trim()), None).is_none()
        {
            let was = self.sheet;
            self.views.iter_mut().filter(|v| **v == was).for_each(|v| *v = Sheet::Table(id));
            self.floating.iter_mut().filter(|f| f.sheet == was).for_each(|f| f.sheet = Sheet::Table(id));
            self.sheet = Sheet::Table(id);
            self.schedule_tab_follows(was);
        }
        if let Some(tab) = open {
            self.schedule_dialog = Some(ScheduleDialog { tab, ..ScheduleDialog::default() });
        }
    }

    /// Schedule Properties of the schedule on screen, at its `tab`, with its field `field` picked and `opens` of it open.
    pub(crate) fn open_schedule_properties(&mut self, tab: usize, field: Option<usize>, opens: Opens) {
        self.schedule_dialog = Some(ScheduleDialog {
            tab,
            scheduled: field,
            calculated: (opens == Opens::Calculated).then(|| (String::new(), schedule::Kind::Number, String::new())),
            format_open: opens == Opens::Format,
            ..ScheduleDialog::default()
        });
    }

    /// The Type Properties dialog, while it's open: the type's parameters, Duplicate, and OK,
    /// Cancel and Apply. Changing a type changes every element of it.
    pub(crate) fn type_properties(&mut self, ctx: &Context) {
        let Some(mut d) = self.type_dialog.take() else { return };
        let model = Arc::clone(&self.session.model);
        let names: Vec<String> = model.type_names(d.category).into_iter().map(String::from).collect();
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut edit_pattern = false;
        // A wall type's framing type, opened from beside its Framing: that type's dialog in place of this one.
        let mut edit_framing_type: Option<String> = None;
        // A framing type's dialog, and a Framing System type's, are wider: a picture stands beside the list.
        let side = if d.framing.is_some() || d.system.is_some() { FRAMING_PICTURE + 16.0 } else { 0.0 };
        // With priorities on, a type of layers says how strong each one's material is, in a column of its own.
        let layered = LAYERED.contains(&d.category) && d.curtain.is_none();
        let strong = Some(&*model).filter(|m| m.material_priorities);
        let column = if layered && strong.is_some() { typeprops::PRIORITY } else { 0.0 };
        // A type of layers has them drawn to scale beside their table, and is wider by that.
        let column = column + if layered { typeprops::SECTION } else { 0.0 };
        // A column stands beside its type's parameters.
        let column = column + if d.member.as_ref().is_some_and(|m| m.upright()) { crate::membertype::BESIDE } else { 0.0 };
        let title = match d.category {
            "framingsystem" => t("Framing System Type"),
            "framing" if d.back.is_some() => t("Framing Rule"),
            _ => t("Type Properties"),
        };
        let mut edit_railing = false;
        let mut contour_display = false;
        let mut routing_prefs = false;
        let r = Modal::new(UiId::unique("type-properties"), title).icon(crate::icons::Icon::TypeProperties).width(typeprops::WIDTH + side + column).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                let family = tf("System Family: {}", &[&lang::category(d.category, true)]);
                asked = typeprops::head(ui, "type", &family, &names, &d.name, &mut d.naming, true, true);
                let below = typeprops::foot_height(ui, d.error.is_some());
                let materials: Vec<String> = model.materials.keys().cloned().collect();
                let round = d.shape.as_ref().is_some_and(|(round, _)| *round);
                // The groups in the order their first row comes; a run's roundness is a dimension, its material its own group.
                // A mullion's Construction (its Profile) comes first, as in Revit.
                let mut groups: Vec<&str> = if d.mullion_profile.is_some() { vec!["Constraints", "Construction"] } else { Vec::new() };
                let extra = [
                    (
                        layered
                            || d.curtain.is_some()
                            || d.system.is_some()
                            || d.railing.is_some()
                            || d.category == "toposolid"
                            || d.fascia_profile.is_some(),
                        "Construction",
                    ),
                    (d.shape.is_some() && d.fascia_profile.is_none(), "Dimensions"),
                    (d.shape.is_some(), msg!("Materials and Finishes")),
                    (d.room.is_some(), ROOM_FINISHES),
                    (d.room.is_some(), GRAPHICS),
                    (d.railing.is_some(), GRAPHICS),
                ];
                let part = d.curtain_part();
                let truss = d.truss.as_ref().map_or(&[][..], |_| &crate::truss_ui::GROUPS[..]);
                let framing = d.framing.as_ref().map_or(&[][..], |f| framing_groups(f.on));
                for g in
                    d.fields.iter().map(|f| f.0).chain(extra.iter().filter(|(on, _)| *on).map(|(_, g)| *g)).chain(framing.iter().copied()).chain(truss.iter().copied())
                {
                    if !groups.contains(&g) {
                        groups.push(g);
                    }
                }
                // A stair type's sizes that do nothing as it is typed: greyed, with why.
                let monolithic = d.category == "stair"
                    && d.fields.iter().find(|f| f.1 == "waist").and_then(|f| model.units.parse(&f.3)).is_some_and(|w| w > 0.0);
                let slanted = d.stair.as_ref().is_some_and(|s| s.slanted());
                let profiled = d.mullion_profile.as_ref().is_some_and(|(now, _)| now.is_some());
                // Listed only for a type with a Profile row.
                let profiles = (d.mullion_profile.is_some() || d.fascia_profile.is_some()).then(|| crate::profile_pick::Profiles::of(&model));
                let unused = |key: &str| -> Option<&'static str> {
                    if profiled && matches!(key, "width" | "depth") {
                        return Some(msg!("Set by the profile: the box round its outline"));
                    }
                    if d.category != "stair" {
                        return None;
                    }
                    match key {
                        "tread_thickness" | "riser_thickness" | "stringer_width" | "stringer_depth" | "carriage_width"
                        | "carriage_depth"
                            if monolithic =>
                        {
                            Some(msg!("Not used: a stair with a Monolithic Slab Thickness is one slab, with no treads, risers or stringers of their own"))
                        }
                        "nosing" if monolithic && !slanted => {
                            Some(msg!("Used by a monolithic stair only with the Slanted Riser profile, as how far the riser leans back"))
                        }
                        _ => None,
                    }
                };
                ui.horizontal_top(|ui| {
                let stands = d.member.as_ref().is_some_and(|m| m.drawn_beside());
                let left = ui.cursor().min;
                if stands {
                    ui.add_space(crate::membertype::BESIDE);
                }
                let laid = ui.vertical(|ui| {
                ui.set_width((ui.available_width() - side).max(200.0));
                if let Some(f) = &mut d.framing {
                    f.tabs(ui);
                }
                typeprops::table(ui, "type", below, |tb| {
                    // The rows the member picked in a framing type's picture is built by, lit.
                    if let Some(f) = &d.framing {
                        tb.light(f.lit(), f.seek);
                    }
                    // A stair type lays out its own table: the model, then the graphics.
                    if let Some(stair) = &mut d.stair {
                        stair.show(tb, &model, &mut d.fields);
                        return;
                    }
                    // A column's or a beam's: its kind first, then its segments drawn and typed.
                    if let Some(member) = &mut d.member {
                        member.show(tb, &model, strong.is_some());
                        let f = Format::of(&model, d.show_units);
                        type_value_rows(tb, &mut d.project, &model, &f);
                        return;
                    }
                    // A pipe's, a duct's, a tray's or a conduit's type: its segments and fittings, Revit's Routing Preferences.
                    if bimcraft_core::routing::Carrier::of(d.category).is_some() {
                        tb.group(msg!("Segments and Fittings"));
                        tb.row(t(msg!("Routing Preferences")), |ui, _| {
                            if wide_button(ui, t("Edit…")).clicked() {
                                routing_prefs = true;
                            }
                        });
                    }
                    if let Some(r) = &mut d.routed {
                        tb.group(msg!("Mechanical"));
                        tb.pick(t(msg!("System Type")), &mut r.system, &r.systems);
                        if let Some((thickness, material)) = &mut r.insulation {
                            tb.group(msg!("Insulation"));
                            tb.text_changed(t(INSULATION_THICKNESS), thickness, model.units.name(), "");
                            let choices: Vec<String> = std::iter::once(String::new()).chain(materials.iter().cloned()).collect();
                            tb.pick(t(msg!("Insulation Material")), material, &choices);
                        }
                    }
                    // A layered type's layers are drawn beside its Construction rows, from the group's top.
                    let mut section_top: Option<f32> = None;
                    for g in groups {
                        tb.group(g);
                        if g == "Construction" && layered {
                            section_top = Some(tb.beside(typeprops::SECTION));
                        }
                        for (_, key, label, typed, original) in d.fields.iter_mut().filter(|f| f.0 == g) {
                            // A round section has a diameter and no depth; a curb, the sizes of its shape.
                            if (round && *key == "depth") || !curb_has(d.curb_shape, key) {
                                continue;
                            }
                            let label = t(if round && *key == "width" { "Diameter" } else { label });
                            match unused(key) {
                                Some(why) => {
                                    tb.row(label, |ui, l| {
                                        ui.add_enabled(false, TextEdit::singleline(typed).desired_width(ui.available_width()))
                                            .on_disabled_hover_text(t(why))
                                            .labelled_by(l)
                                    });
                                }
                                None => original.edited |= tb.text_changed(label, typed, if *key == "rotation" { "°" } else { model.units.name() }, ""),
                            }
                        }
                        // A mullion type's Profile, under Construction as Revit has it: Default (a rectangle) or a profile
                        // family's type.
                        if g == "Construction"
                            && let Some((now, _)) = &mut d.mullion_profile
                            && let Some(profiles) = &profiles
                        {
                            let default = t(msg!("Default (Rectangular)"));
                            tb.row(t("Profile"), |ui, l| {
                                if let Some(picked) = profiles.row(ui, (0, "mullion-profile"), l, now.as_ref(), Some(default)) {
                                    *now = picked;
                                }
                            });
                        }
                        // Its Position, as Revit's: square to the face, or a horizontal one level on a sloped face.
                        if g == "Construction"
                            && let Some((now, _)) = &mut d.mullion_position
                        {
                            let options = [
                                (MullionPosition::PerpendicularToFace, t(msg!("Perpendicular to Face")).to_string()),
                                (MullionPosition::ParallelToGround, t(msg!("Parallel to Ground")).to_string()),
                            ];
                            let names: Vec<String> = options.iter().map(|(_, n)| n.clone()).collect();
                            let shown = options.iter().find(|(p, _)| p == now).map(|(_, n)| n.clone()).unwrap_or_default();
                            tb.row(t("Position"), |ui, l| {
                                if let Some(n) = combo(ui, (0, "mullion-position"), l, &shown, &names)
                                    && let Some((p, _)) = options.iter().find(|(_, o)| *o == n)
                                {
                                    *now = *p;
                                }
                            });
                        }
                        if g == "Dimensions"
                            && let Some(on) = &mut d.auto_rotation
                        {
                            tb.check(t(msg!("Auto Rotation")), on);
                        }
                        if g == "Dimensions"
                            && let Some(shape) = &mut d.curb_shape
                        {
                            tb.row(t(msg!("Shape")), |ui, l| {
                                let shapes = CURB_SHAPES.map(|(k, n, _)| (k, n));
                                crate::site::curb_pick::shape_combo(ui, &model, l, shape, &shapes)
                            });
                        }
                        match (g, &mut d.shape) {
                            ("Dimensions", Some((round, _))) if !part && d.curb_shape.is_none() => tb.check(t("Round"), round),
                            // With none, a gutter or a fascia looks as its roof does: said, rather than an empty box.
                            ("Materials and Finishes", Some((_, material))) if matches!(d.category, "fascia" | "gutter") => {
                                let roofs = t(msg!("As its roof")).to_string();
                                let options: Vec<String> = std::iter::once(roofs.clone()).chain(materials.iter().cloned()).collect();
                                let mut shown = if material.is_empty() { roofs.clone() } else { material.clone() };
                                tb.pick(t("Material"), &mut shown, &options);
                                *material = if shown == roofs { String::new() } else { shown };
                            }
                            ("Materials and Finishes", Some((_, material))) => {
                                tb.pick(t("Material"), material, &materials);
                                if let Some(m) = strong.filter(|_| WHOLE.contains(&d.category)) {
                                    let none = bimcraft_core::priority::CARRIES;
                                    tb.row(t("Intersection Priority"), |ui, _| typeprops::priority_label(ui, m, material, none));
                                }
                            }
                            _ => {}
                        }
                        if let Some(room) = &mut d.room {
                            room.rows(tb, g, &model);
                        }
                        if let Some(truss) = &mut d.truss {
                            truss.rows(tb, g, &model, &materials);
                        }
                        if g == "Construction"
                            && let Some(profile) = &mut d.fascia_profile
                            && let Some(profiles) = &profiles
                        {
                            tb.row(t("Profile"), |ui, l| {
                                if let Some(picked) = profiles.row(ui, (0, "fascia-profile"), l, profile.as_ref(), None) {
                                    *profile = picked;
                                }
                            });
                        }
                        if g == "Construction"
                            && let Some((_, thickness)) = &d.curtain
                        {
                            tb.row(t("Layout"), |ui, _| {
                                if wide_button(ui, t("Edit…")).clicked() {
                                    edit_pattern = true;
                                }
                            });
                            tb.shown(t("Thickness"), &model.length(*thickness));
                        }
                        // A toposolid type's Contour Display: where its toposolids draw contour lines.
                        if g == "Construction" && d.category == "toposolid" {
                            tb.row(t(msg!("Contour Display")), |ui, _| {
                                if wide_button(ui, t("Edit…")).clicked() {
                                    contour_display = true;
                                }
                            });
                        }
                        if g == "Construction"
                            && let Some(height) = d.railing.as_ref().map(bimcraft_core::railings::height)
                        {
                            tb.row(t("Structure"), |ui, _| {
                                if wide_button(ui, t("Edit…")).clicked() {
                                    edit_railing = true;
                                }
                            });
                            tb.shown(t("Height"), &model.length(height));
                        }
                        if let Some(framing) = &mut d.framing {
                            framing.rows(tb, g, &materials, model.units);
                        }
                        if let Some(system) = &mut d.system {
                            system.rows(tb, g, &model);
                        }
                        // A wall's, floor's or roof's framing: every element of the type framed with the type picked, in the
                        // layer marked Framed (a wall's must be marked; a floor's and a roof's fall back to the thickest).
                        if g == "Construction"
                            && let Some((now, _)) = &mut d.wall_framing
                        {
                            let marked = d.layers.iter().any(|l| l.4 && l.0 == Function::Structure);
                            // As a wall's, the row is pickable only with a Structure layer marked Framed (or a framing
                            // already set, to change or clear it).
                            let can_pick = marked || !now.is_empty();
                            tb.row(t("Framing"), |ui, l| {
                                let none = t("None").to_string();
                                let missing = bimcraft_core::framing::PRESETS.into_iter().filter(|n| !model.types.framing.contains_key(*n));
                                let options: Vec<String> = std::iter::once(none.clone())
                                    .chain(model.types.framing.keys().cloned())
                                    .chain(missing.map(String::from))
                                    .collect();
                                let shown = if now.is_empty() { none.clone() } else { now.clone() };
                                if typeprops::picker_with_button(ui, t("Edit Framing Type"), |ui| {
                                    ui.add_enabled_ui(can_pick, |ui| {
                                        if let Some(n) = combo(ui, (0, "wall-type-framing"), l, &shown, &options) {
                                            *now = if n == none { String::new() } else { n };
                                        }
                                    })
                                    .response
                                    .on_disabled_hover_text(t("Tick Framed on a Structure layer below to frame this type"));
                                    model.types.framing.contains_key(now.as_str())
                                }) {
                                    edit_framing_type = Some(now.clone());
                                }
                            });
                            // Unframed, a type with no Framed layer says nothing: the Framing row is simply disabled. Only a wall
                            // whose Framing is set but has no layer to stand its members in still says so, in red; a floor's
                            // and a roof's framing stands in the marked layer, else the thickest.
                            if d.category == "wall" && !marked && !now.is_empty() {
                                let say = t("Framed, but no layer is marked Framed: tick Framed on a Structure layer, or set Framing to None");
                                tb.full(|ui| {
                                    ui.add(egui::Label::new(RichText::new(say).color(pal().error).small()).wrap());
                                });
                            }
                        }
                        if let Some(rows) = &mut d.railing_rows {
                            rows.rows(tb, g, &model);
                        }
                        if g == "Construction" && layered {
                            let variable = matches!(d.category, "floor" | "roof" | "toposolid");
                            let framed = matches!(d.category, "wall" | "floor" | "roof");
                            // A framed wall type's framed layer is as thick as its framing type's depth.
                            let lock = d
                                .wall_framing
                                .as_ref()
                                .and_then(|(now, _)| model.types.framing.get(now.as_str()).map(|f| f.depth).or_else(|| bimcraft_core::framing::preset(&model, now).map(|f| f.depth)))
                                .map(|depth| model.units.length(depth));
                            tb.full(|ui| layer_editor(ui, &mut d.layers, &model, (&materials, strong.is_some()), d.category == "wall", (variable, framed), (lock.as_deref(), section_top)));
                        }
                    }
                    if let Some(ramp) = &mut d.ramp {
                        ramp.show(tb, &model);
                    }
                    if let Some(creeper) = &mut d.creeper {
                        creeper.show(tb, &model, &materials);
                    }
                    // A sheet type's title block, and so its sheets' paper.
                    if let Some((now, _)) = &mut d.title_block {
                        tb.group("Graphics");
                        tb.row(t("Title Block"), |ui, l| {
                            let none = t("None").to_string();
                            let options: Vec<String> =
                                crate::select_title_block::choices(&model).into_iter().chain(std::iter::once(none.clone())).collect();
                            let shown = if now.is_empty() { none.clone() } else { now.clone() };
                            if let Some(n) = combo(ui, (0, "sheet-type-title-block"), l, &shown, &options) {
                                *now = if n == none { String::new() } else { n };
                            }
                        });
                    }
                    let f = Format::of(&model, d.show_units);
                    type_value_rows(tb, &mut d.project, &model, &f);
                });
                });
                if stands && let Some(member) = &mut d.member {
                    let rect = Rect::from_min_max(left, pos2(left.x + crate::membertype::BESIDE - 12.0, laid.response.rect.bottom()));
                    member.beside(ui, &model, rect);
                }
                if let Some(f) = &mut d.framing {
                    f.seek = false;
                    let now = f.current(model.units);
                    ui.vertical(|ui| {
                        ui.set_width(FRAMING_PICTURE);
                        if crate::framing_diagram::show(ui, FRAMING_PICTURE, &now, f.on, &mut f.part) {
                            f.seek = true;
                        }
                    });
                }
                if let Some(system) = &d.system {
                    ui.vertical(|ui| {
                        ui.set_width(FRAMING_PICTURE);
                        system.picture(ui, FRAMING_PICTURE, &model);
                    });
                }
                });
                typeprops::error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                (ok, cancel, apply) = typeprops::foot(ui);
            });
        });
        if edit_pattern {
            let name = d.name.clone();
            self.open_curtain_editor(&name);
        }
        if edit_railing {
            let name = d.name.clone();
            self.open_railing_editor(&name);
        }
        if routing_prefs {
            let name = d.name.clone();
            self.open_routing_preferences(d.category, &name);
        }
        if contour_display {
            let name = d.name.clone();
            self.open_contour_display(&name);
        }
        let switch = match &asked {
            Some(Head::Switch(n)) => Some(n.clone()),
            _ => None,
        };
        let create = matches!(asked, Some(Head::Duplicate(_)));
        if let Some(Head::Rename(to)) = &asked {
            let p = json!({"category": d.category, "type": d.name, "name": to});
            if self.run_for_type("rename_type", p, &mut d.error) {
                if self.types.get(d.category) == Some(&d.name) {
                    self.types.insert(d.category, to.clone());
                }
                d.show(&Arc::clone(&self.session.model), to.clone());
            }
        }
        if let Some(n) = switch {
            d.show(&model, n);
        }
        if create && let Some(Head::Duplicate(new)) = asked.clone() {
            let layered = !model.type_layers(d.category, &d.name).is_empty();
            let made = match d.params(&new, model.units, layered) {
                Ok(mut p) => {
                    // A duplicate is round, and made of a material, as the type it copies is.
                    let types = serde_json::to_value(&model.types).unwrap_or_default();
                    let from = type_json(&types, d.category, &d.name);
                    // A structural duplicate carries its section, including a catalogue designation
                    // only while the dimensions still match. The command validates resized plates.
                    if d.member.is_none()
                        && let Some(profile) = from["profile"].as_object()
                    {
                        let same_size = ["width", "depth"].iter().all(|key| p[*key] == from[*key]);
                        if same_size && let Some(name) = profile.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
                            p["profile"] = json!(name);
                        } else {
                            for key in ["shape", "web", "flange", "thickness", "radius", "turned"] {
                                if let Some(value) = profile.get(key) {
                                    p[key] = value.clone();
                                }
                            }
                        }
                    }
                    if d.shape.is_none() && d.framing.is_none() && d.member.is_none() && d.creeper.is_none() {
                        for key in ["round", "material"] {
                            if !from[key].is_null() {
                                p[key] = from[key].clone();
                            }
                        }
                    }
                    // A duplicate has the values the type it copies has.
                    let copy = json!({"category": d.category, "type": d.name, "copy_to": new});
                    let more = (!d.project.is_empty()).then_some(("type_parameter", copy));
                    self.run_type_commands(std::iter::once(("type", p)).chain(more).collect(), &mut d.error)
                }
                Err(e) => {
                    d.error = Some(e);
                    false
                }
            };
            if made {
                d.show(&self.session.model, new);
            }
        }
        // Edit Family beside a truss type's family: the type saved as it is, then the family's document.
        let edit_family = d.truss.as_mut().and_then(crate::truss_ui::TrussRows::take_edit);
        ok |= edit_family.is_some();
        if (apply || ok) && d.name.trim().is_empty() {
            d.error = Some(t("A type needs a name").into());
            ok = false;
        }
        if apply || ok {
            let values = type_value_changes(&d.project, model.units);
            let unchanged =
                TypeDialog::new(&model, d.category, d.name.clone(), Vec::new(), d.show_units).params(&d.name, model.units, false);
            let exists = names.iter().any(|n| n == &d.name);
            // The elements given the type go with its change as one undo step. Not a framing type's or a framing system's,
            // whose systems are laid again in between, nor walls the location line is asked about first.
            let assign = (ok && !matches!(d.category, "framing" | "framingsystem") && self.of_another_type(&d.elements, "type", &d.name))
                .then(|| json!({"ids": d.elements, "type": d.name}))
                .filter(|p| !self.asks_curtain_location(p));
            let applied = match d.params(&d.name, model.units, false).and_then(|p| Ok((p, values?))) {
                Ok((p, values)) if exists && values.is_empty() && unchanged.as_ref() == Ok(&p) => true,
                Ok((p, values)) => {
                    let set = json!({"category": d.category, "type": d.name, "values": values});
                    let more = (!values.is_empty()).then_some(("type_parameter", set));
                    self.run_type_commands_for(std::iter::once(("type", p)).chain(more).collect(), assign, &mut d.error)
                }
                Err(e) => {
                    d.error = Some(e);
                    false
                }
            };
            ok &= applied;
            if applied {
                let name = d.name.clone();
                d.show(&Arc::clone(&self.session.model), name.clone());
                // A Framing System type or a Framing Rule saved reaches the systems already made from it: their rule is
                // copied again and their members laid, so a different rule changes what stands in them.
                match d.category {
                    "framingsystem" => self.sync_systems_of_type(&name),
                    "framing" => self.sync_systems_using_rule(&name),
                    _ => {}
                }
            }
        }
        // A framing type opened from a wall, floor or roof type's Framing: OK frames that type with the one shown (a copy made
        // here too).
        if ok
            && d.category == "framing"
            && let Some((category, name)) = d.framing_for.clone()
        {
            let types = &self.session.model.types;
            let now = match category {
                "floor" => types.floor.get(&name).and_then(|t| t.framing.as_deref()),
                "roof" => types.roof.get(&name).and_then(|t| t.framing.as_deref()),
                _ => types.wall.get(&name).and_then(|t| t.framing.as_deref()),
            };
            if now != Some(d.name.as_str()) {
                self.run("type", json!({"category": category, "name": name, "framing": d.name}));
            }
        }
        // One opened over a Framing System type is that type's, not what is placed next.
        if ok && d.back.is_none() {
            // The walls a framing type was opened from are framed by it; other elements are of their type.
            let key = if d.category == "framing" { "framing" } else { "type" };
            if d.elements.is_empty() {
                self.types.insert(d.category, d.name.clone());
            } else if self.of_another_type(&d.elements, key, &d.name) {
                self.modify_type(json!({"ids": d.elements, key: d.name}));
            }
        }
        // Edit Framing Type beside a wall type's Framing: the wall type as picked first, then the framing type's dialog for it.
        let edit_framing_type = edit_framing_type.filter(|_| match d.params(&d.name, model.units, false) {
            Ok(p) => self.run_type_commands(vec![("type", p)], &mut d.error),
            Err(e) => {
                d.error = Some(e);
                false
            }
        });
        // What a button of a Framing System type's rows asked for: the beam type or the Framing Rule it names opened over it, a
        // rule made first, or one deleted.
        if let Some(system) = &mut d.system
            && let Some(ask) = system.asked()
        {
            let open = match ask {
                Ask::EditBeamType => Some(("beam", system.beam_type().to_string())),
                Ask::EditRule => Some(("framing", system.framing_type().to_string())),
                Ask::NewRule => {
                    let mut name = "Framing Rule".to_string();
                    let mut n = 2;
                    while self.session.model.types.framing.contains_key(&name) {
                        name = format!("Framing Rule {n}");
                        n += 1;
                    }
                    let made = self.run("type", json!({"category": "framing", "name": name})).is_some();
                    if made {
                        system.picked("framing", name.clone());
                    }
                    made.then_some(("framing", name))
                }
                Ask::DeleteRule => {
                    if self.run("delete_type", json!({"category": "framing", "type": system.framing_type()})).is_some() {
                        system.picked("framing", String::new());
                    }
                    None
                }
            };
            self.type_dialog = Some(match open {
                Some((category, name)) => {
                    let m = &self.session.model;
                    let mut over = TypeDialog::new(m, category, name, Vec::new(), self.show_units);
                    // A rule opened from here shows what the systems of this type frame.
                    if let Some(f) = &mut over.framing {
                        let of = m.elements.values().find_map(|e| match e {
                            Element::FramingSystem(sys) if sys.type_name == d.name => Some(On::of_system(m, sys)),
                            _ => None,
                        });
                        let of = of.or_else(|| m.types.framing_system.get(&d.name).map(|t| On::of_kind(t.kind)));
                        f.on = of.unwrap_or(On::Contours);
                    }
                    over.back = Some(Box::new(d));
                    over
                }
                None => d,
            });
            return;
        }
        if let Some(name) = edit_framing_type {
            let mut framing = TypeDialog::new(&self.session.model, "framing", name, Vec::new(), self.show_units);
            if let Some(f) = &mut framing.framing {
                f.on = match d.category {
                    "floor" => On::Floors,
                    "roof" => On::Roofs,
                    _ => On::Walls,
                };
            }
            framing.framing_for = Some((d.category, d.name.clone()));
            self.type_dialog = Some(framing);
        } else if ok || cancel || r.should_close() {
            // A beam type or a Framing Rule opened from its Framing System type returns to that type, as it was left, when it
            // closes; with OK, or renamed there, it is the one picked in it.
            if let Some(back) = d.back.take() {
                let mut back = *back;
                if let Some(system) = &mut back.system {
                    let was = if d.category == "beam" { system.beam_type() } else { system.framing_type() };
                    if ok || !self.session.model.type_names(d.category).contains(&was) {
                        system.picked(d.category, d.name.clone());
                    }
                }
                self.type_dialog = Some(back);
            }
            if ok && let Some(name) = edit_family {
                self.edit_family(&name);
            }
        } else {
            self.type_dialog = Some(d);
        }
    }
}

/// A type's layers, exterior or top first: what each does, what it's made of (from the library),
/// how thick; with `variable` (a floor's or a roof's), which one takes up a shaped top's falls; with `framed` (a wall's, a floor's
/// or a roof's), which structure layer the framing members stand in; in a project that goes by priorities, how strong each one's
/// material is, to read. A strip over the first says which side it faces (a `wall`'s exterior, another's top) and one under the
/// last the other; the core's layers (the first structure layer to the last) are tinted; beside the heading, the total and the core.
/// Each is dragged by the handle down its left edge, or taken away by its cross; a new one goes on the outside, or on top, or between
/// two where the pointer rests. Beside the table the layers are drawn to scale in the rows' order ([`layer_section`]), a row
/// and its layer lit together; the drawing starts at `top`, the top of the rows it stands beside, where the dialog gives one.
fn layer_editor(
    ui: &mut Ui,
    layers: &mut Vec<LayerRow>,
    model: &Model,
    (materials, priorities): (&[String], bool),
    wall: bool,
    (variable, framed): (bool, bool),
    (lock, top): (Option<&str>, Option<f32>),
) {
    let units = model.units;
    // The total, in millimetres too where the project's units are not metric, and the core: beside the heading, where they
    // stay in sight however many layers there are.
    let thick = |row: &LayerRow| row.5.parse(units, &row.2).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(0.0);
    let structure = |row: &LayerRow| row.0 == Function::Structure;
    let core = layers.iter().position(structure).zip(layers.iter().rposition(structure));
    let total: f64 = layers.iter().map(thick).sum();
    let core_thick: Option<f64> = core.map(|(a, b)| layers.get(a..=b).map_or(0.0, |s| s.iter().map(thick).sum()));
    let (near, far, near_side, far_side) = if wall {
        (msg!("Exterior"), msg!("Interior"), msg!("Exterior Side"), msg!("Interior Side"))
    } else {
        (msg!("Top"), msg!("Bottom"), msg!("Top Side"), msg!("Bottom Side"))
    };
    // The layer under the pointer last frame, in the table or in the drawing: both mark it.
    let lit_id = ui.scope_id().with("layer-lit");
    let lit: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(lit_id)).flatten();
    let mut under: Option<usize> = None;
    let mut gone: Option<usize> = None;
    let mut varied: Option<usize> = None;
    let mut marked: Option<usize> = None;
    let mut insert_at: Option<usize> = None;
    let mut moved: Option<(usize, usize)> = None;
    let mut insert = false;
    // The table to the right of the drawing, which is as tall as the table comes out.
    let whole = ui.available_rect_before_wrap();
    let table = Rect::from_min_max(pos2((whole.left() + typeprops::SECTION).min(whole.right()), whole.top()), whole.max);
    let laid = ui.scope_builder(egui::UiBuilder::new().max_rect(table), |ui| {
        ui.set_width(table.width());
        insert = ui
            .horizontal(|ui| {
                ui.label(RichText::new(t("Layers")).strong());
                ui.add_space(8.0);
                ui.label(tf("Total {}", &[&units.with_unit(total)]));
                if units.imperial() {
                    ui.label(RichText::new(Units::Millimetres.with_unit(total)).color(pal().muted));
                }
                if let Some(core) = core_thick {
                    ui.add_space(8.0);
                    ui.label(tf("Core {}", &[&units.with_unit(core)]));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.button(t("Insert Layer")).clicked()).inner
            })
            .inner;
        // Reserve room for the actions and let the two pickers share the rest. In a narrow dialog (or with both Variable and
        // Framed) the actions can go under their own layer.
        let width = ui.available_width();
        let height = ui.spacing().interact_size.y;
        let gap = 6.0;
        let pad = 7.0;
        let grip = crate::row_grips::GRIP;
        let measure = |s: &str| typeprops::text_width(ui, s);
        let check = |s: &str| measure(s) + ui.spacing().icon_width + ui.spacing().icon_spacing + gap;
        let mut tools = height + gap;
        if variable {
            tools += check(t("Variable"));
        }
        let framed_width = check(t("Framed"));
        if framed {
            tools += framed_width;
        }
        // As wide as the longest thickness typed, so that feet and inches are read whole.
        let typed = layers.iter().map(|row| measure(&row.2)).fold(0.0, f32::max) + 2.0 * pad + 2.0;
        let thickness = (measure(t("Thickness")) + 2.0).max(typed).clamp(72.0, 120.0);
        let column = if priorities { typeprops::PRIORITY } else { 0.0 };
        let fixed = grip + thickness + column + 3.0 * gap;
        let separate = width - tools < 190.0 + fixed;
        let pickers = (width - (if separate { 0.0 } else { tools }) - fixed).max(0.0);
        let function = (pickers * 0.46).round().min(160.0);
        let material = pickers - function;
        ui.spacing_mut().item_spacing.x = gap;
        let (function_label, material_label, thickness_label) = ui
            .horizontal(|ui| {
                ui.add_space(grip);
                let heading =
                    |ui: &mut Ui, text: &str, width| typeprops::column_label(ui, width, RichText::new(text).color(pal().muted)).id;
                let (function, material) = (heading(ui, t("Function"), function), heading(ui, t("Material"), material));
                if priorities {
                    heading(ui, t("Priority"), column - gap);
                }
                (function, material, heading(ui, t("Thickness"), thickness))
            })
            .inner;
        // Which side the first layer faces, and under the last the other: a warm strip and a cool one.
        let (warm, cool) = crate::row_grips::side_colours(ui);
        crate::row_grips::side(ui, t(near_side), warm);
        let last = layers.len().saturating_sub(1);
        let mut rows = crate::row_grips::Rows::default();
        for (k, (f, mat, typed, var, holds, original, _)) in layers.iter_mut().enumerate() {
            let mut controls = |ui: &mut Ui, structure: bool, holds: &mut bool| {
                if variable
                    && ui.checkbox(var, t("Variable")).on_hover_text(t("Takes up a shaped top's falls: one layer at most")).changed()
                    && *var
                {
                    varied = Some(k);
                }
                // Which structure layer the framing members stand in: one at most, and only a structure layer has the choice.
                if framed {
                    if structure {
                        let r = ui
                            .checkbox(holds, t("Framed"))
                            .on_hover_text(t("The framing members stand in this structure layer: one layer at most"));
                        if r.changed() && *holds {
                            marked = Some(k);
                        }
                    } else {
                        *holds = false;
                        ui.allocate_space(vec2(framed_width - gap, height));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if row_delete(ui, last > 0, t("Take this layer away")) {
                        gone = Some(k);
                    }
                });
            };
            // A ground follows the entire layer, including its actions when they need a second line.
            let top = ui.cursor().top();
            let ground = ui.painter().add(Shape::Noop);
            let mut handle = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = pad;
                // Its handle, a strip down its left edge with six dots: dragged, the layer goes where it is let go. A core
                // layer's is the accent's, the mark of the core.
                handle = Some(rows.grip(ui, height, t("Drag to move this layer")));
                ui.allocate_ui(vec2(function, height), |ui| {
                    let shown = t(function_name(*f));
                    let c =
                        ComboBox::from_id_salt(("layer-function", k)).selected_text(shown).width(function).truncate().show_ui(ui, |ui| {
                            for (g, n) in FUNCTIONS {
                                if ui.selectable_label(*f == g, t(n)).clicked() {
                                    *f = g;
                                }
                            }
                        });
                    c.response.labelled_by(function_label).on_hover_text(shown);
                });
                ui.allocate_ui(vec2(material, height), |ui| {
                    let none = t("(none)");
                    let shown = if mat.is_empty() { none } else { mat.as_str() };
                    let c =
                        ComboBox::from_id_salt(("layer-material", k)).selected_text(shown).width(material).truncate().show_ui(ui, |ui| {
                            if ui.selectable_label(mat.is_empty(), none).clicked() {
                                mat.clear();
                            }
                            for n in materials {
                                if ui.selectable_label(mat == n, n).clicked() {
                                    mat.clone_from(n);
                                }
                            }
                        });
                    c.response.labelled_by(material_label).on_hover_text(if mat.is_empty() { none } else { mat.as_str() });
                });
                if priorities {
                    ui.allocate_ui(vec2(column - gap, height), |ui| {
                        ui.set_width(column - gap);
                        typeprops::priority_label(ui, model, mat, bimcraft_core::priority::UNSET);
                    });
                }
                // The layer a framing type's members stand in is as thick as its depth: shown, not typed.
                let size = vec2(thickness, height);
                match lock.filter(|_| *holds && *f == Function::Structure) {
                    Some(depth) => {
                        *typed = depth.to_string();
                        ui.add_enabled_ui(false, |ui| ui.add_sized(size, TextEdit::singleline(typed)).labelled_by(thickness_label))
                            .response
                            .on_disabled_hover_text(t("As thick as the framing type's Depth"));
                    }
                    None => {
                        original.edited |=
                            ui.add_sized(size, TextEdit::singleline(typed).hint_text(units.name())).labelled_by(thickness_label).changed();
                    }
                }
                if !separate {
                    controls(ui, *f == Function::Structure, holds);
                }
            });
            if separate {
                ui.horizontal(|ui| {
                    ui.add_space(grip);
                    controls(ui, *f == Function::Structure, holds);
                });
            }
            let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.min_rect().bottom());
            let band = row.expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0));
            if ui.rect_contains_pointer(band) {
                under = Some(k);
            }
            let in_core = core.is_some_and(|(a, b)| (a..=b).contains(&k));
            let fill = match (lit == Some(k), in_core) {
                (true, _) => Some(pal().hover_fill),
                (false, true) => Some(pal().accent.gamma_multiply(0.14)),
                (false, false) => None,
            };
            if let Some(handle) = handle {
                ui.painter().set(ground, handle.ground(band, fill, in_core));
            }
            rows.row(band);
        }
        crate::row_grips::side(ui, t(far_side), cool);
        // The places a layer can go in, and a dragged one's.
        match rows.places(ui, table, t("Insert Layer Here")) {
            Some(crate::row_grips::Asked::Move(k, to)) => moved = Some((k, to)),
            Some(crate::row_grips::Asked::Insert(i)) => insert_at = Some(i),
            None => {}
        }
    });
    // The layers drawn to scale, as tall as the table.
    let drawing = Rect::from_min_max(
        pos2(whole.left(), top.map_or(whole.top(), |y| y.min(whole.top()))),
        pos2(table.left() - 8.0, laid.response.rect.bottom()),
    );
    // The whole drawing stays in sight: where the table runs past what the dialog shows, the drawing keeps to the part shown
    // and the rows scroll beside it.
    let seen = ui.clip_rect();
    let drawing = Rect::from_x_y_ranges(drawing.x_range(), drawing.top().max(seen.top())..=drawing.bottom().min(seen.bottom() - 2.0));
    if drawing.width() > 40.0 && drawing.height() > 60.0 {
        let shown: Vec<(Function, &str, f64)> =
            layers.iter().map(|row| (row.0, row.1.as_str(), row.5.parse(units, &row.2).unwrap_or(0.0))).collect();
        if let Some(k) = crate::layer_section::paint(ui, drawing, model, &shown, (t(near), t(far)), lit) {
            under = Some(k);
        }
    }
    if under != lit {
        // What is lit is last frame's: draw again, so that a row and its layer light when the pointer reaches them.
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(lit_id, under));
    if let Some(k) = gone.filter(|k| *k < layers.len()) {
        layers.remove(k);
    }
    if let Some((k, to)) = moved {
        crate::row_grips::put(layers, k, to);
    }
    // One variable layer at most, and one framed: the one just ticked.
    if let Some(k) = varied {
        for (j, row) in layers.iter_mut().enumerate() {
            row.3 = j == k;
        }
    }
    if let Some(k) = marked {
        for (j, row) in layers.iter_mut().enumerate() {
            row.4 = j == k;
        }
    }
    // A finish 10 mm thick, or half an inch where the project counts in inches, so that what it shows is what it is: on the
    // exterior side, or on top, from the button; from a place between two, there.
    if let Some(at) = insert_at.or(insert.then_some(0)) {
        let new = if units.imperial() { 12.7 } else { 10.0 };
        let original = OriginalLength { text: units.length(new), value: new, edited: false };
        let new = (Function::Finish, String::new(), original.text.clone(), false, false, original, Guid::default());
        layers.insert(at.min(layers.len()), new);
    }
}

/// The square button that takes a row away, a cross drawn in code.
pub(crate) fn row_delete(ui: &mut Ui, enabled: bool, tip: &str) -> bool {
    let side = ui.spacing().interact_size.y;
    ui.spacing_mut().button_padding.x = 0.0;
    let r = ui.add_enabled(enabled, Button::new("").min_size(vec2(side, side)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, t("Delete")));
    let stroke = Stroke::new(1.5, if enabled { pal().text } else { pal().muted.gamma_multiply(0.45) });
    let c = r.rect.center();
    ui.painter().line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], stroke);
    ui.painter().line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], stroke);
    r.on_hover_text(tip).on_disabled_hover_text(tip).clicked()
}

/// Type Properties for a family's type: its type parameters as typed (a length in the project's
/// units, a material's name, yes or no), what its formulas work out shown; Duplicate, OK, Cancel
/// and Apply, each a `family` command.
pub(crate) struct FamilyDialog {
    pictures: crate::editor::parameter_image::Picker,
    family: String,
    name: String,
    /// Whether the user's setting shows units in values when this dialog was opened.
    show_units: bool,
    /// The components that were on the type when the dialog opened; OK puts them on the type shown.
    elements: Vec<Id>,
    /// Each type parameter: name, kind, text, computed flag, group, and the length, power or airflow it was, if it is one.
    fields: Vec<(String, Holds, String, bool, Under, Option<OriginalLength>)>,
    /// A new name being typed, for a duplicate or a rename.
    naming: Naming,
    /// What stopped OK, Apply, Duplicate or Rename.
    pub(crate) error: Option<String>,
    /// The type's values of the project's type parameters, as typed.
    project: Vec<TypeValue>,
    /// A planting type's plant values that are typed, not its database's: each key, its text as shown, and as typed.
    plant_typed: Vec<(&'static str, String, String)>,
    /// Pictures browsed for in this dialog, installed when the type is applied.
    images: BTreeMap<String, bimcraft_core::texture::Picture>,
    /// Each multiline text, image, currency and family type (T24) field as the dialog opened: one OK leaves as it was isn't
    /// sent, and keeps the family's value.
    opened: BTreeMap<String, String>,
}

impl FamilyDialog {
    pub(crate) fn new(m: &Model, family: String, name: String, elements: Vec<Id>, show_units: bool) -> FamilyDialog {
        let fields: Vec<(String, Holds, String, bool, Under, Option<OriginalLength>)> = m
            .families
            .get(&family)
            .map(|f| {
                let values = f.values(&name, &Default::default()).unwrap_or_default();
                // A length is shown in the project's decimals, which keeping its precision needs, with its unit where Show Units
                // asks and it does not say its own.
                let length = |x: f64| {
                    let o = m.display.options(bimcraft_core::units::Quantity::Length);
                    let text = o.without_trailing_zeros(m.field(x));
                    let show = o.show_units.unwrap_or(show_units) && !m.units.imperial() && !has_length_unit(&text);
                    if show { o.with_unit(text, m.units.name()) } else { text }
                };
                let typed = |p: &bimcraft_core::family::Parameter| match values.get(&p.name) {
                    Some(Val::Number(x)) if p.kind == Holds::Length => length(*x),
                    Some(Val::Number(x))
                        if matches!(p.kind, Holds::Area | Holds::Volume | Holds::Angle | Holds::Power | Holds::Airflow) =>
                    {
                        family_shown(p.kind, &plain(*x), m.units, show_units, &m.display)
                    }
                    Some(Val::Number(x)) if p.kind == Holds::YesNo => (if *x != 0.0 { "1" } else { "0" }).to_string(),
                    Some(Val::Number(x)) => format!("{}", (x * 1e6).round() / 1e6),
                    Some(Val::Text(t)) => t.clone(),
                    // A price a formula works out is shown as the project writes money; a typed one stays exact.
                    Some(Val::Currency(n)) if p.formula.is_some() => currency_shown(&json!(n), &Format::of(m, show_units)),
                    Some(Val::Currency(n)) => n.to_string(),
                    Some(Val::Empty) => String::new(),
                    // A family type as `{"family", "type"}` written out (T24); blank for none.
                    Some(v @ Val::Choice { .. }) => {
                        v.chosen().map(|(a, b)| json!({"family": a, "type": b}).to_string()).unwrap_or_default()
                    }
                    None => String::new(),
                };
                f.parameters
                    .iter()
                    .filter(|p| !p.instance)
                    .map(|p| {
                        let original = match values.get(&p.name) {
                            Some(Val::Number(x)) if p.kind == Holds::Length => {
                                Some(OriginalLength { text: length(*x), value: *x, edited: false })
                            }
                            // Shown rounded, in kW or cfm.
                            Some(Val::Number(x)) if matches!(p.kind, Holds::Power | Holds::Airflow) => {
                                Some(OriginalLength { text: typed(p), value: *x, edited: false })
                            }
                            _ => None,
                        };
                        (p.name.clone(), p.kind, typed(p), p.formula.is_some() || p.reporting, p.group(), original)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // A family's parameter tied to a project's is the family's; the rest of the project's type parameters are as for any type.
        let category = m.families.get(&family).map_or("component", |f| bimcraft_core::parameters::family_category(f.category));
        let guid = m.library.guid(&LibKind::FamilyType, &format!("{family}: {name}"));
        let own = |n: &str| m.families.get(&family).is_some_and(|f| f.parameters.iter().any(|q| q.name == n));
        let project = type_values(m, category, guid, show_units).into_iter().filter(|v| !own(&v.name)).collect();
        // A plant's values the type types: all of them with no plant, else those its plant's database leaves empty.
        let plant_typed = m
            .families
            .get(&family)
            .and_then(|f| bimcraft_core::plants::params::parameters(m, f, &name))
            .unwrap_or_default()
            .into_iter()
            .filter(|p| !p.linked && !matches!(p.key, "plant" | "source"))
            .map(|p| (p.key, plant_value(&p.value), plant_value(&p.value)))
            .collect();
        let opened = fields
            .iter()
            .filter(|f| matches!(f.1, Holds::MultilineText | Holds::Image | Holds::Currency | Holds::FamilyType))
            .map(|f| (f.0.clone(), f.2.clone()))
            .collect();
        FamilyDialog {
            pictures: Default::default(),
            family,
            name,
            show_units,
            elements,
            fields,
            naming: Naming::None,
            error: None,
            project,
            plant_typed,
            images: BTreeMap::new(),
            opened,
        }
    }

    /// The dialog showing type `name` as the model has it now.
    fn show(&mut self, m: &Model, name: String) {
        let show_units = self.show_units;
        *self = FamilyDialog::new(m, self.family.clone(), name, std::mem::take(&mut self.elements), show_units);
    }

    /// The `family` command's parameters setting type `name` to the values as typed, or why they
    /// aren't what they hold.
    fn params(&self, name: &str, units: Units) -> Result<Value, String> {
        let mut set = serde_json::Map::new();
        for (key, kind, typed, _, _, original) in self.fields.iter().filter(|f| !f.3) {
            // A note, a picture, a price or a family type left as the type had it stays inherited from the family; a copy
            // to a new type is sent it.
            if name == self.name && self.opened.get(key) == Some(typed) {
                continue;
            }
            // A power or an airflow nobody typed is what it was, not the rounded one shown.
            let kept = original.as_ref().filter(|_| matches!(kind, Holds::Power | Holds::Airflow)).and_then(|o| o.untouched(typed));
            let v = match kind {
                _ if kept.is_some() => json!(kept),
                Holds::FamilyType => crate::editor::text_choice(typed),
                Holds::Length => json!(
                    original
                        .as_ref()
                        .map_or_else(|| units.parse(typed), |original| original.parse(units, typed))
                        .ok_or_else(|| tf("{}: `{}` is not a length", &[key, typed]))?
                ),
                Holds::Area | Holds::Volume | Holds::Angle | Holds::Power | Holds::Airflow => {
                    json!(number(&family_typed(*kind, typed, units)?).ok_or_else(|| tf("{}: `{}` is not a number", &[key, typed]))?)
                }
                Holds::Number | Holds::Integer => {
                    json!(number(typed).ok_or_else(|| tf("{}: `{}` is not a number", &[key, typed]))?)
                }
                Holds::YesNo => json!(typed == "1"),
                Holds::Material | Holds::Text | Holds::Url | Holds::MultilineText => json!(typed),
                Holds::Currency => json!(bimcraft_core::family::Currency::parse(typed)?),
                Holds::Image if typed.is_empty() => Value::Null,
                Holds::Image => json!(typed),
            };
            set.insert(key.clone(), v);
        }
        let mut p = json!({"name": self.family, "types": {name: set}});
        if !self.images.is_empty() {
            p["images"] = json!(self.images);
        }
        Ok(p)
    }
}

/// A plant parameter's value as Type Properties shows it: text as it is, a list as its words in a row, none empty.
fn plant_value(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(list) => list.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    }
}

impl BimApp {
    /// Type Properties for a family's type, while it's open.
    pub(crate) fn family_type_properties(&mut self, ctx: &Context) {
        let Some(mut d) = self.family_dialog.take() else { return };
        d.pictures.advance(ctx.cumulative_frame_nr());
        let model = Arc::clone(&self.session.model);
        let names: Vec<String> = model.families.get(&d.family).map(|f| f.types.keys().cloned().collect()).unwrap_or_default();
        let materials: Vec<String> = model.materials.keys().cloned().collect();
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let (mut plant_link, mut plant_unlink, mut plant_model) = (false, false, None::<(&str, &str)>);
        let r = Modal::new(UiId::unique("family-type-properties"), t("Type Properties"))
            .icon(crate::icons::Icon::TypeProperties)
            .width(crate::typeprops::WIDTH)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    asked = typeprops::head(ui, "family-type", &d.family, &names, &d.name, &mut d.naming, true, true);
                    let below = typeprops::foot_height(ui, d.error.is_some());
                    // Each parameter under its group: its own, else the one its kind goes under.
                    let groups = Under::listed(d.fields.iter().map(|f| f.4.clone()));
                    // A plant type's look is picked from lists with pictures, and its line style from the project's.
                    let plant = model.families.get(&d.family).is_some_and(bimcraft_core::plants::generic::draws);
                    let by_category = t("<By Category>").to_string();
                    let styles: Vec<String> = std::iter::once(by_category.clone()).chain(model.line_styles.keys().cloned()).collect();
                    typeprops::table(ui, "family-type", below, |tb| {
                        for g in groups {
                            tb.group(g.label());
                            for (key, kind, typed, computed, _, original) in d.fields.iter_mut().filter(|f| f.4 == g) {
                                use bimcraft_core::plants::generic::{MODEL, PLAN_LINE_STYLE, PLAN_SYMBOL};
                                match kind {
                                    // What a formula works out, shown as Revit greys it.
                                    Holds::FamilyType if *computed => tb.shown(key, &choice_said(&crate::editor::text_choice(typed))),
                                    _ if *computed => tb.shown(key, typed),
                                    _ if plant && key == MODEL => {
                                        tb.row(t("3D Model"), |ui, l| crate::plant_pick::model_combo(ui, "type", l, typed));
                                    }
                                    _ if plant && key == PLAN_SYMBOL => {
                                        tb.row(key, |ui, l| crate::plant_pick::symbol_combo(ui, "type", l, typed));
                                    }
                                    _ if plant && key == PLAN_LINE_STYLE => {
                                        let mut shown = if typed.trim().is_empty() { by_category.clone() } else { typed.clone() };
                                        tb.pick(key, &mut shown, &styles);
                                        *typed = if shown == by_category { String::new() } else { shown };
                                    }
                                    Holds::YesNo => {
                                        let mut on = typed == "1";
                                        tb.check(key, &mut on);
                                        *typed = (if on { "1" } else { "0" }).to_string();
                                    }
                                    Holds::MultilineText => {
                                        tb.row(key, |ui, label| {
                                            ui.add(TextEdit::multiline(typed).desired_rows(2).desired_width(f32::INFINITY))
                                                .labelled_by(label)
                                        });
                                    }
                                    Holds::Image => {
                                        let selected = tb
                                            .row(key, |ui, _| {
                                                crate::editor::parameter_image::pick(
                                                    ui,
                                                    &mut d.pictures,
                                                    (&d.family, &d.name),
                                                    key,
                                                    typed,
                                                    &model.images,
                                                    &d.images,
                                                )
                                            })
                                            .flatten();
                                        match selected {
                                            Some(Ok(choice)) => {
                                                *typed = choice.key;
                                                if let Some(pic) = choice.picture {
                                                    d.images.insert(typed.clone(), pic);
                                                }
                                            }
                                            Some(Err(e)) => d.error = Some(e),
                                            None => {}
                                        }
                                    }
                                    Holds::Material => tb.pick(key, typed, &materials),
                                    Holds::Length => {
                                        let changed = tb.text_changed(key, typed, if d.show_units { model.units.name() } else { "" }, "");
                                        if let Some(original) = original {
                                            original.edited |= changed;
                                        }
                                    }
                                    Holds::Angle => tb.text(key, typed, if d.show_units { "°" } else { "" }),
                                    Holds::Area => tb.text(key, typed, if d.show_units { model.units.area(0.0).1 } else { "" }),
                                    Holds::Volume => tb.text(key, typed, if d.show_units { model.units.volume(0.0).1 } else { "" }),
                                    Holds::Power | Holds::Airflow => {
                                        let (_, unit) =
                                            if *kind == Holds::Power { model.units.power(0.0) } else { model.units.airflow(0.0) };
                                        let changed = tb.text_changed(key, typed, if d.show_units { unit } else { "" }, "");
                                        if let Some(original) = original {
                                            original.edited |= changed;
                                        }
                                    }
                                    Holds::FamilyType => {
                                        let choices = model
                                            .families
                                            .get(&d.family)
                                            .and_then(|f| {
                                                f.parameters.iter().find(|p| p.name == *key).map(|p| f.choices(p.of.unwrap_or_default()))
                                            })
                                            .unwrap_or_default();
                                        tb.choice(key, typed, &choices);
                                    }
                                    Holds::Number | Holds::Integer | Holds::Text | Holds::Url | Holds::Currency => tb.text(key, typed, ""),
                                }
                            }
                        }
                        let fmt = Format::of(&model, d.show_units);
                        type_value_rows(tb, &mut d.project, &model, &fmt);
                        // A plant type's look as it is drawn, its plan symbol and its 3D model.
                        let said = |key: &str| d.fields.iter().find(|f| f.0 == key).map(|f| f.2.clone()).unwrap_or_default();
                        if plant {
                            let (shape, symbol) =
                                (said(bimcraft_core::plants::generic::MODEL), said(bimcraft_core::plants::generic::PLAN_SYMBOL));
                            tb.full(|ui| crate::plant_pick::previews(ui, &shape, &symbol));
                        }
                        // A planting type's plant: its values of the database (or those typed for it), and its link.
                        let family = model.families.get(&d.family);
                        if let Some(params) = family.and_then(|f| bimcraft_core::plants::params::parameters(&model, f, &d.name)) {
                            tb.group(t("Plant"));
                            // The database's values shown, greyed: they change in the Plant Database. The rest are typed.
                            for p in params.iter().filter(|p| p.key != "plant") {
                                match d.plant_typed.iter_mut().find(|(k, _, _)| *k == p.key) {
                                    Some((_, _, typed)) => tb.text(t(p.name), typed, ""),
                                    None => tb.shown(t(p.name), &plant_value(&p.value)),
                                }
                            }
                            let linked = params.first().is_some_and(|p| p.linked);
                            // A plant type draws one 3D model: where its plant grows as another, that model is offered.
                            let entry = family.and_then(|f| f.plants.get(&d.name)).and_then(|p| p.plant).and_then(|g| model.plant(g));
                            let now = said(bimcraft_core::plants::generic::MODEL);
                            let symbol = said(bimcraft_core::plants::generic::PLAN_SYMBOL);
                            let other = entry
                                .filter(|_| plant)
                                .map(|(e, _)| bimcraft_core::plants::generic::model_of(&e.habit))
                                .filter(|g| g.name != now || g.symbol != symbol);
                            tb.full(|ui| {
                                ui.horizontal(|ui| {
                                    plant_link = ui
                                        .button(t("Link Plant…"))
                                        .on_hover_text(t("Pick a plant in the Plant Database; its values fill these rows"))
                                        .clicked();
                                    plant_unlink = ui
                                        .add_enabled(linked, Button::new(t("Unlink")))
                                        .on_hover_text(t("The rows empty, to be typed"))
                                        .clicked();
                                });
                                if let Some(g) = other {
                                    ui.label(RichText::new(tf("This plant grows as a {}.", &[t(g.name)])).color(pal().muted));
                                    if ui
                                        .button(tf("Use {}", &[t(g.name)]))
                                        .on_hover_text(t("Its 3D model and plan symbol; OK or Apply keeps them"))
                                        .clicked()
                                    {
                                        plant_model = Some((g.name, g.symbol));
                                    }
                                }
                            });
                        }
                    });
                    typeprops::error(ui, d.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    (ok, cancel, apply) = typeprops::foot(ui);
                });
            });
        // The type's plant: picked in the Plant Database, taken off, or placed with the family that draws it.
        if plant_link {
            self.open_plant_database_for(&d.family, &d.name);
            return;
        }
        // The model its plant grows as, typed into the type's rows: OK or Apply keeps it.
        if let Some((shape, symbol)) = plant_model {
            for f in &mut d.fields {
                if f.0 == bimcraft_core::plants::generic::MODEL {
                    f.2 = shape.to_string();
                } else if f.0 == bimcraft_core::plants::generic::PLAN_SYMBOL {
                    f.2 = symbol.to_string();
                }
            }
        }
        if plant_unlink
            && self.run_for_type("type", json!({"category": "planting", "family": d.family, "name": d.name, "plant": null}), &mut d.error)
        {
            let name = d.name.clone();
            d.show(&Arc::clone(&self.session.model), name);
        }
        match asked {
            Some(Head::Switch(n)) => d.show(&model, n),
            Some(Head::Duplicate(new)) => {
                let made = match d.params(&new, model.units) {
                    Ok(p) => {
                        let copy = json!({"family": d.family, "type": d.name, "copy_to": new});
                        let more = (!d.project.is_empty()).then_some(("type_parameter", copy));
                        self.run_type_commands(std::iter::once(("family", p)).chain(more).collect(), &mut d.error)
                    }
                    Err(e) => {
                        d.error = Some(e);
                        false
                    }
                };
                if made {
                    d.show(&self.session.model, new);
                }
            }
            Some(Head::Rename(to))
                if self.run_for_type("rename_type", json!({"family": d.family, "type": d.name, "name": to}), &mut d.error) =>
            {
                if self.component.as_ref() == Some(&(d.family.clone(), d.name.clone())) {
                    self.component = Some((d.family.clone(), to.clone()));
                }
                d.show(&Arc::clone(&self.session.model), to);
            }
            Some(Head::Rename(_)) => {}
            None => {}
        }
        // A plant's values typed: `type`'s `values`, before the rest, which shows the type again.
        if apply || ok {
            let typed: Result<serde_json::Map<String, Value>, String> = d
                .plant_typed
                .iter()
                .filter(|(_, was, now)| was.trim() != now.trim())
                .map(|(k, _, now)| {
                    let name = bimcraft_core::plants::params::PARAMS.iter().find(|p| p.2 == *k).map_or(*k, |p| p.1);
                    bimcraft_core::plants::params::typed_value(k, now).map(|v| (k.to_string(), v)).map_err(|e| format!("{}: {e}", t(name)))
                })
                .collect();
            // With the rest and the elements given the type, one undo step.
            let commands = typed.and_then(|typed| {
                let plant = (!typed.is_empty())
                    .then(|| ("type", json!({"category": "planting", "family": d.family, "name": d.name, "values": typed})));
                let values = type_value_changes(&d.project, model.units);
                let unchanged =
                    FamilyDialog::new(&model, d.family.clone(), d.name.clone(), Vec::new(), d.show_units).params(&d.name, model.units);
                let p = d.params(&d.name, model.units)?;
                let values = values?;
                let same = values.is_empty() && unchanged.as_ref() == Ok(&p);
                let set = (!values.is_empty()).then(|| ("type_parameter", json!({"family": d.family, "type": d.name, "values": values})));
                Ok(plant.into_iter().chain((!same).then_some(("family", p))).chain(set).collect::<Vec<_>>())
            });
            let assign = (ok && self.of_another_type(&d.elements, "type", &d.name)).then(|| json!({"ids": d.elements, "type": d.name}));
            let applied = match commands {
                Ok(commands) if commands.is_empty() => true,
                Ok(commands) => self.run_type_commands_for(commands, assign, &mut d.error),
                Err(e) => {
                    d.error = Some(e);
                    false
                }
            };
            ok &= applied;
            if applied {
                let name = d.name.clone();
                d.show(&Arc::clone(&self.session.model), name);
            }
        }
        if ok {
            if d.elements.is_empty() {
                self.pick_to_place(d.family.clone(), d.name.clone());
            } else if self.of_another_type(&d.elements, "type", &d.name) {
                self.run("modify", json!({"ids": d.elements, "type": d.name}));
            }
        }
        let browse = d.pictures.take_browse();
        self.browse_picture(ctx, browse);
        if !(ok || cancel || r.should_close()) {
            self.family_dialog = Some(d);
        }
    }
}

/// The angles a direction snaps to multiples of, degrees: none, or every one of these.
const ANGLE_STEPS: [f64; 6] = [0.0, 5.0, 15.0, 30.0, 45.0, 90.0];

impl BimApp {
    /// Manage > Snaps: what a picked point sticks to, and the angles a direction steps by. A change
    /// is in force at once.
    pub(crate) fn snaps_window(&mut self, ctx: &Context) {
        if !self.show_snaps {
            return;
        }
        let mut close = false;
        let r = Modal::new(UiId::unique("snaps"), t("Snaps")).icon(crate::icons::Icon::Snaps).width(380.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(t("Object Snaps")).strong());
                let s = &mut self.snaps;
                let kinds: [(&mut bool, Snap, &str); 10] = [
                    (&mut s.endpoint, Snap::Endpoint, msg!("The ends of walls, grids and what else is drawn, and the points picked so far")),
                    (&mut s.midpoint, Snap::Midpoint, msg!("The middle of a wall, along its arc")),
                    (&mut s.intersection, Snap::Intersection, msg!("Where two walls or grids cross")),
                    (&mut s.centre, Snap::Centre, msg!("The centre of a curved wall, a column or a component")),
                    (&mut s.perpendicular, Snap::Perpendicular, msg!("The foot of the perpendicular from the last point to a wall or grid")),
                    (&mut s.quadrant, Snap::Quadrant, msg!("A circle's, an ellipse's or an arc's points along its axes: east, north, west and south")),
                    (&mut s.tangent, Snap::Tangent, msg!("Where a line from the last point touches a circle or an arc")),
                    (&mut s.nearest, Snap::Nearest, msg!("A wall's centre line, so a wall drawn on it meets it")),
                    (&mut s.annotation, Snap::Anchor, msg!("Where a note, dimension, tag, spot elevation, section or elevation mark, detail group or repeating detail is placed")),
                    (&mut s.cloud, Snap::Point, msg!("A scan's points where the plan's cut plane cuts it, to trace what was measured")),
                ];
                for (on, kind, tip) in kinds {
                    ui.checkbox(on, t(kind.name())).on_hover_text(t(tip));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = ui.label(t("Angle steps"));
                    let now = if s.angle >= 1.0 { format!("{}°", s.angle) } else { t("Off").to_string() };
                    let c = ComboBox::from_id_salt("snap-angle").selected_text(now).width(110.0).show_ui(ui, |ui| {
                        for step in ANGLE_STEPS {
                            let name = if step >= 1.0 { format!("{step}°") } else { t("Off").to_string() };
                            ui.selectable_value(&mut s.angle, step, name);
                        }
                    });
                    c.response.labelled_by(label.id).on_hover_text(t(
                        "A direction from the last point sticks to multiples of this angle, from east and from the line before; a dashed guide shows it",
                    ));
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.checkbox(&mut s.alignment_guides, t("Alignment Guides")).on_hover_text(t(
                "Show temporary alignment guides (smart snapping) when drawing",
            ));
            if s.alignment_guides {
                ui.horizontal(|ui| {
                    ui.label(t("Snap tolerance"));
                    ui.add(egui::Slider::new(&mut s.alignment_tolerance, 2.0..=32.0).suffix(" px"));
                });
                ui.horizontal(|ui| {
                    let label = ui.label(t("Guide style"));
                    ComboBox::from_id_salt("guide-style").selected_text(t(self.guide_style.name())).width(110.0).show_ui(ui, |ui| {
                        for style in GuideStyle::ALL {
                            ui.selectable_value(&mut self.guide_style, style, t(style.name()));
                        }
                    })
                    .response
                    .labelled_by(label.id)
                    .on_hover_text(t("Refined draws solid plum guides and a pill badge; Classic the dashed magenta and its squares"));
                });
                ui.checkbox(&mut s.guides_from_grids, t("Guides from grids"))
                    .on_hover_text(t("A structural grid near the cursor lends its own line and direction; off, grids cast nothing"));
                ui.checkbox(&mut s.mark_on_hover, t("Mark on hover (0.45 s)"))
                    .on_hover_text(t("Resting the pointer on a point or an edge marks it as a snap reference; Q does it at once"));
                ui.checkbox(&mut s.guides_from_whole_model, t("Guides from the whole model"))
                    .on_hover_text(t("Find guides from every wall and corner in the model, not only the drawing's own context and marked references"));
                }
                ui.separator();
                ui.label(RichText::new(t("3D Wall End Drag")).strong());
                ui.horizontal(|ui| {
                    let step = ui.label(t("Length step"));
                    ui.add(crate::length::model(&mut self.wall_end_drag.step, 0.0..=10_000.0))
                        .labelled_by(step.id)
                        .on_hover_text(t("Rounds the wall length during a free drag. Set to zero to keep the free length."));
                });
                ui.horizontal(|ui| {
                    let gap = ui.label(t("Wall clearance"));
                    ui.add(crate::length::model(&mut self.wall_end_drag.clearance, 0.0..=100_000.0))
                        .labelled_by(gap.id)
                        .on_hover_text(t("The gap to a nearby wall face. Set to zero to turn off clearance guides."));
                });
                ui.separator();
                ui.checkbox(&mut self.grid_snapping, t("Grid snapping"))
                    .on_hover_text(t("Applies to all views; snaps to the active view's enabled main grid or subgrid, even when hidden"));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
            });
        });
        if close || r.should_close() {
            self.show_snaps = false;
        }
    }
}

impl BimApp {
    /// The rows of a filter editor, as Schedule Properties' Filter tab and the Filters dialog have
    /// them: each a field of `names`, how to compare it, and a value, with Remove, and Add Filter
    /// under them. `kind_of` says what a field holds, and `key` names the element whose field is
    /// being typed in. A schedule's also have how they join (`matching`): all or any above them,
    /// and a button beside each (`+ Or`; where any will do, `+ And`) that starts or lengthens its
    /// group. Whether anything changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn filter_rows(
        &mut self,
        ui: &mut Ui,
        key: Id,
        filters: &mut Vec<Filter>,
        mut matching: Option<&mut Match>,
        names: &[String],
        kind_of: &dyn Fn(&str) -> schedule::Kind,
        units: Units,
    ) -> bool {
        let mut edited = false;
        // Drawn with each group's together, and written so once something is changed.
        schedule::matching::tidy(filters);
        if let Some(how) = matching.as_deref_mut()
            && filters.len() > 1
        {
            ui.horizontal(|ui| {
                let l = ui.label(t(msg!("Show the rows that match")));
                let word = |how: Match| t(if how.is_all() { msg!("All of these") } else { msg!("Any of these") });
                let c = ComboBox::from_id_salt("filter-match").selected_text(word(*how)).width(140.0).show_ui(ui, |ui| {
                    for one in [Match::All, Match::Any] {
                        edited |= ui.selectable_value(how, one, word(one)).changed();
                    }
                });
                c.response.labelled_by(l.id);
            });
            ui.add_space(6.0);
        }
        let all = matching.as_deref().is_none_or(Match::is_all);
        let grouped = matching.is_some();
        // What joins the filters that stand alone and the groups, and what joins those in a group.
        let (between, within) = if all { (msg!("And:"), msg!("Or:")) } else { (msg!("Or:"), msg!("And:")) };
        let (mut gone, mut more) = (None, None);
        let mut start = 0;
        while let Some(group) = filters.get(start).map(|f| f.group) {
            let len = filters.iter().skip(start).take_while(|f| group != 0 && f.group == group).count().max(1);
            // A group stands in a frame, its rows in line with the others.
            let stroke = if len > 1 { Stroke::new(1.0, pal().border) } else { Stroke::new(1.0, egui::Color32::TRANSPARENT) };
            egui::Frame::new().stroke(stroke).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                for (i, f) in filters.iter_mut().enumerate().skip(start).take(len) {
                    let caption = match i {
                        0 => msg!("Filter by:"),
                        _ if i == start => between,
                        _ => within,
                    };
                    ui.horizontal(|ui| {
                        edited |= self.filter_row(ui, key, i, f, caption, names, kind_of, units);
                        if crate::schedwindow::cross(ui, t("Remove")).clicked() {
                            gone = Some(i);
                        }
                        if grouped {
                            edited |= schedfields::filter_more(ui, f, names, kind_of);
                            let (label, tip) = if all {
                                (msg!("+ Or"), msg!("Add another filter this one may match instead"))
                            } else {
                                (msg!("+ And"), msg!("Add another filter this one must also match"))
                            };
                            if ui.button(t(label)).on_hover_text(t(tip)).clicked() {
                                more = Some(i);
                            }
                        }
                    });
                }
            });
            start += len;
        }
        if let Some(i) = gone {
            filters.remove(i);
            schedule::matching::tidy(filters);
            edited = true;
        }
        if let Some(i) = more {
            let free = schedule::matching::free(filters);
            if let Some(f) = filters.get_mut(i) {
                if f.group == 0 {
                    f.group = free;
                }
                // The same again, which changes no row until something else is asked of it.
                let same = f.clone();
                filters.insert(i + 1, same);
                edited = true;
            }
        }
        if ui.button(t("Add Filter")).clicked()
            && let Some(first) = names.first()
        {
            // Where any will do, one that every row matches would show them all: one there is again shows none more.
            let same = filters.iter().rev().find(|f| !all && f.group == 0).cloned();
            let op = if all || filters.is_empty() { Op::HasValue } else { Op::HasNoValue };
            filters.push(same.unwrap_or_else(|| Filter { field: first.clone(), op, value: Value::Null, ..Default::default() }));
            edited = true;
        }
        edited
    }

    /// Filter `f`, the `i`th, on a row: its field, its comparison and its value, after `caption`. Whether it changed.
    #[allow(clippy::too_many_arguments)]
    fn filter_row(
        &mut self,
        ui: &mut Ui,
        key: Id,
        i: usize,
        f: &mut Filter,
        caption: &str,
        names: &[String],
        kind_of: &dyn Fn(&str) -> schedule::Kind,
        units: Units,
    ) -> bool {
        let mut edited = false;
        let kind = kind_of(&f.field);
        let height = ui.spacing().interact_size.y;
        // Each row's caption names its field, its comparison and its value.
        let left = Layout::left_to_right(Align::Center);
        let caption = ui.allocate_ui_with_layout(vec2(70.0, height), left, |ui| {
            ui.set_min_width(70.0);
            ui.label(t(caption))
        });
        let caption = caption.inner;
        let c = ComboBox::from_id_salt(("filter-field", i)).selected_text(schedfields::named(&f.field)).width(170.0).show_ui(ui, |ui| {
            for n in names {
                if ui.selectable_label(*n == f.field, schedfields::named(n)).clicked() && *n != f.field {
                    *f = Filter { field: n.clone(), op: Op::HasValue, group: f.group, ..Filter::default() };
                    edited = true;
                }
            }
        });
        c.response.labelled_by(caption.id);
        let now = OPS.iter().find(|(op, _)| *op == f.op).map_or(msg!("equals"), |(_, n)| n);
        let c = ComboBox::from_id_salt(("filter-op", i)).selected_text(t(now)).width(190.0).show_ui(ui, |ui| {
            for (op, label) in ops(kind) {
                if ui.selectable_label(op == f.op, t(label)).clicked() && op != f.op {
                    f.op = op;
                    schedfields::fit(f, kind);
                    edited = true;
                }
            }
        });
        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Comparison")));
        match (f.op, kind) {
            (Op::HasValue | Op::HasNoValue, _) => {
                ui.allocate_space(vec2(170.0, height));
            }
            _ if f.to.is_some() => edited |= schedfields::compared_with(ui, i, f, kind, names, kind_of),
            (Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf, _) => {
                edited |= self.filter_list(ui, key, i, f, kind, units, caption.id)
            }
            (_, schedule::Kind::YesNo) => {
                let now = if f.value.as_bool().unwrap_or(true) { "Yes" } else { "No" };
                let c = ComboBox::from_id_salt(("filter-yes", i)).selected_text(t(now)).width(170.0).show_ui(ui, |ui| {
                    for (b, label) in [(true, "Yes"), (false, "No")] {
                        if ui.selectable_label(f.value.as_bool() == Some(b), t(label)).clicked() {
                            f.value = json!(b);
                            edited = true;
                        }
                    }
                });
                c.response.labelled_by(caption.id);
            }
            (_, kind) => {
                let now = match (kind, f.value.as_f64()) {
                    (schedule::Kind::Length, Some(x)) => units.length(x),
                    (schedule::Kind::Area, Some(x)) => format!("{}", (units.area(x * 1e6).0 * 100.0).round() / 100.0),
                    (schedule::Kind::Power, Some(x)) => measured(units.power(x), false),
                    (schedule::Kind::Airflow, Some(x)) => measured(units.airflow(x), false),
                    _ => text(&f.value),
                };
                // A field of its own width: a grid cell would only be as wide as the last frame's.
                let typed =
                    ui.allocate_ui(vec2(170.0, height), |ui| self.field(ui, key, &format!("filter.{i}"), now, caption.id, "")).inner;
                if let Some(typed) = typed {
                    match filter_value(kind, &typed, units) {
                        Ok(v) => {
                            f.value = v;
                            edited = true;
                        }
                        Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
                    }
                }
            }
        }
        edited
    }

    /// What filter `f`, of several values, compares with: two ends, or a list with `;` between its values. Whether it changed.
    #[allow(clippy::too_many_arguments)]
    fn filter_list(&mut self, ui: &mut Ui, key: Id, i: usize, f: &mut Filter, kind: schedule::Kind, units: Units, caption: UiId) -> bool {
        let height = ui.spacing().interact_size.y;
        let said = |v: &Value| match (kind, v.as_f64()) {
            (schedule::Kind::Length, Some(x)) => units.length(x),
            (schedule::Kind::Area, Some(x)) => format!("{}", (units.area(x * 1e6).0 * 100.0).round() / 100.0),
            (schedule::Kind::Power, Some(x)) => measured(units.power(x), false),
            (schedule::Kind::Airflow, Some(x)) => measured(units.airflow(x), false),
            _ => text(v),
        };
        let mut list = f.value.as_array().cloned().unwrap_or_default();
        let mut edited = false;
        let mut refused = None;
        if matches!(f.op, Op::Between | Op::NotBetween) {
            for (n, end) in list.iter_mut().enumerate() {
                let id = format!("filter.{i}.{n}");
                let typed = ui.allocate_ui(vec2(81.0, height), |ui| self.field(ui, key, &id, said(end), caption, "")).inner;
                match typed.map(|typed| filter_value(kind, &typed, units)) {
                    Some(Ok(v)) => (*end, edited) = (v, true),
                    Some(Err(e)) => refused = Some(e),
                    None => {}
                }
            }
        } else {
            let now = list.iter().map(said).collect::<Vec<_>>().join("; ");
            let hint = t(msg!("Values, with ; between them"));
            let typed = ui.allocate_ui(vec2(170.0, height), |ui| self.field(ui, key, &format!("filter.{i}"), now, caption, hint)).inner;
            let read = |typed: String| {
                let parts = typed.split(';').map(str::trim).filter(|x| !x.is_empty());
                parts.map(|x| filter_value(kind, x, units)).collect::<Result<Vec<_>, _>>()
            };
            match typed.map(read) {
                Some(Ok(new)) if !new.is_empty() => (list, edited) = (new, true),
                Some(Err(e)) => refused = Some(e),
                _ => {}
            }
        }
        if let Some(e) = refused {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        if edited {
            f.value = Value::Array(list);
        }
        edited
    }
}

/// What a formula's numbers with no unit of their own are: an older formula's, mm and m² whatever the project's units.
fn counted_in(units: Option<schedule::reckon::FormulaUnits>) -> String {
    match units {
        Some(u) => tf("Numbers without a unit are in {}, {} and {}", &[u.length.name(), u.area.symbol(), u.volume.symbol()]),
        None => t("An older formula, worked out in mm, m² and m³").to_string(),
    }
}

/// View > Schedules > Schedule/Quantities: the ready-made schedule or the category picked, and the name typed.
#[derive(Default)]
pub(crate) struct NewSchedule {
    category: Option<&'static str>,
    /// A ready-made one, and what making it would do, worked out when it was picked: nothing changes behind the window.
    ready: Option<(&'static ready_made::Ready, ready_made::Plan)>,
    /// Or an entry that makes several.
    set: Option<PickedSet>,
    name: String,
    /// The ready-made ones the project has a schedule named as, worked out when the window opened.
    there: Vec<&'static str>,
    /// Why OK didn't make it, as the status says it until the window closes.
    refused: Option<String>,
}

/// An entry of New Schedule that makes several schedules, picked, and which of them to make.
struct PickedSet {
    set: &'static ready_made::Set,
    rows: Vec<SetRow>,
}

struct SetRow {
    ready: &'static ready_made::Ready,
    plan: ready_made::Plan,
    /// The project has one of its name: not made again.
    there: bool,
    on: bool,
}

/// What a ready-made schedule had to leave out, over its table until it is dismissed, and the columns there can be now.
pub(crate) struct ScheduleNote {
    sheet: Sheet,
    ready: &'static ready_made::Ready,
    /// The columns left out that it still has none of, by the recipe's names.
    left: Vec<&'static str>,
    /// What it says and offers, worked out again only when the project changed: the names of the columns, and the
    /// schedule's fields with them.
    model: Weak<Model>,
    lines: Vec<String>,
    offer: Option<(Vec<String>, Vec<Field>)>,
}

impl ScheduleNote {
    /// The note of what making `ready` by `plan` left out; none where it left out nothing.
    fn new(sheet: Sheet, ready: &'static ready_made::Ready, plan: &ready_made::Plan) -> Option<ScheduleNote> {
        let left = plan.left.iter().map(|(column, _)| *column).collect();
        let note = ScheduleNote { sheet, ready, left, model: Weak::new(), lines: Vec::new(), offer: None };
        (!plan.left.is_empty()).then_some(note)
    }

    /// Bring it up to `model`, where `sc` is its schedule.
    fn refresh(&mut self, model: &Arc<Model>, sc: &bimcraft_core::model::Schedule) {
        if self.model.as_ptr() == Arc::as_ptr(model) {
            return;
        }
        self.model = Arc::downgrade(model);
        (self.lines, self.offer) = (Vec::new(), None);
        // Undone, it is the project's own again, with nothing left out.
        if ready_made::untouched(model, sc) {
            return;
        }
        let plan = ready_made::plan(model, self.ready);
        self.lines = plan.left.iter().filter(|(c, _)| self.left.contains(c)).map(|(_, why)| why.clone()).collect();
        self.offer = ready_made::add_left(&plan, &self.left, &sc.fields);
    }
}

impl NewSchedule {
    pub(crate) fn new(model: &Model) -> NewSchedule {
        let named = |r: &&'static ready_made::Ready| schedule::named(model, model.language.word(r.name)).is_some();
        NewSchedule {
            there: ready_made::ALL.iter().filter(|r| r.offered()).filter(named).map(|r| r.key).collect(),
            ..NewSchedule::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn there(&self) -> &[&'static str] {
        &self.there
    }

    fn pick_ready(&mut self, model: &Model, ready: &'static ready_made::Ready) {
        let plan = ready_made::plan(model, ready);
        (self.category, self.set, self.name) = (None, None, plan.name.clone());
        self.ready = Some((ready, plan));
    }

    /// Pick `set`, those of it the project has none of ticked.
    fn pick_set(&mut self, model: &Model, set: &'static ready_made::Set) {
        let rows = set.each().map(|ready| {
            let there = self.there.contains(&ready.key);
            SetRow { ready, plan: ready_made::plan(model, ready), there, on: !there }
        });
        (self.set, self.name) = (Some(PickedSet { set, rows: rows.collect() }), String::new());
        (self.category, self.ready) = (None, None);
    }

    /// Whether there is something for OK to make.
    fn makes(&self) -> bool {
        match &self.set {
            Some(set) => set.rows.iter().any(|r| r.on),
            None => (self.category.is_some() || self.ready.is_some()) && !self.name.trim().is_empty(),
        }
    }

    /// As it was left for another window, by what the project is now: a name typed stays.
    fn again(self, model: &Model) -> NewSchedule {
        let mut d = NewSchedule { refused: self.refused, ..NewSchedule::new(model) };
        if let Some(was) = self.set {
            d.pick_set(model, was.set);
            for (row, was) in d.set.iter_mut().flat_map(|s| &mut s.rows).zip(was.rows) {
                row.on = was.on && !row.there;
            }
            return d;
        }
        match (self.ready, self.category) {
            (Some((ready, plan)), _) => {
                d.pick_ready(model, ready);
                if self.name != plan.name {
                    d.name = self.name;
                }
            }
            (None, category) => (d.category, d.name) = (category, self.name),
        }
        d
    }

    fn pick_category(&mut self, model: &Model, cat: &'static str) {
        (self.category, self.ready, self.set) = (Some(cat), None, None);
        // Named after it, as one of its kind there isn't yet.
        let base = match cat {
            "keynote" => t("Keynote Legend").to_string(),
            _ => tf("{} Schedule", &[&lang::category(cat, false)]),
        };
        self.name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|n| {
                schedule::builtin(Some(n), None).is_none() && !model.elements.keys().any(|id| model.view_name(*id) == Some(n.as_str()))
            })
            .unwrap_or(base);
    }
}

/// What a ready-made schedule is, beside its name: what it is for, its headings over a few empty rows, and what it adds. Whether
/// Project Parameters was asked for.
fn ready_made_sample(ui: &mut Ui, ready: &ready_made::Ready, plan: &ready_made::Plan, name: &str) -> bool {
    ui.add(egui::Label::new(RichText::new(t(ready.says)).weak()).wrap());
    ui.add_space(8.0);
    ScrollArea::horizontal().id_salt(("ready-made", ready.key)).show(ui, |ui| {
        let stroke = Stroke::new(1.0, pal().border);
        let font = FontId::proportional(11.0);
        let headings: Vec<_> = plan
            .fields
            .iter()
            .map(|f| {
                ui.painter().layout_no_wrap(
                    t(f.heading.as_ref().unwrap_or(&f.name)).to_string(),
                    font.clone(),
                    ui.visuals().strong_text_color(),
                )
            })
            .collect();
        let (pad, high) = (7.0, 20.0);
        let wide: f32 = headings.iter().map(|g| g.size().x + 2.0 * pad).sum();
        let (r, sample) = ui.allocate_exact_size(vec2(wide + 1.0, high * 4.0 + 1.0), Sense::hover());
        let columns: Vec<&str> = plan.fields.iter().map(|f| t(f.heading.as_ref().unwrap_or(&f.name))).collect();
        sample.widget_info(|| WidgetInfo::labeled(Role::Label, true, columns.join(", ")));
        let table = Rect::from_min_size(r.min, vec2(wide, high * 4.0));
        ui.painter().rect_filled(Rect::from_min_size(table.min, vec2(wide, high)), 0.0, ui.visuals().faint_bg_color);
        for row in 0..=4 {
            ui.painter().hline(table.x_range(), table.top() + high * row as f32, stroke);
        }
        let mut x = table.left();
        ui.painter().vline(x, table.y_range(), stroke);
        for g in headings {
            let size = g.size();
            ui.painter().galley(pos2(x + pad, table.top() + (high - size.y) / 2.0), g, ui.visuals().strong_text_color());
            x += size.x + 2.0 * pad;
            ui.painter().vline(x, table.y_range(), stroke);
        }
        ui.add_space(8.0);
    });
    let line = |ui: &mut Ui, text: String, ink: egui::Color32| {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(text).color(ink)).wrap());
    };
    if plan.fills && name.trim() == plan.name {
        line(ui, tf("Fills the project's {}.", &[&plan.name]), pal().muted);
    }
    if !plan.adds.is_empty() {
        line(ui, tf("Adds these parameters to the project: {}", &[&plan.adds.join(", ")]), pal().muted);
    }
    if !plan.widens.is_empty() {
        line(ui, tf("Uses what the project has: {}", &[&plan.widens.join(", ")]), pal().muted);
    }
    for (_, why) in &plan.left {
        line(ui, why.clone(), pal().error);
    }
    for hint in &plan.first {
        line(ui, hint.clone(), pal().muted);
    }
    !(plan.left.is_empty() && plan.first.is_empty()) && ui.link(t("Project Parameters")).clicked()
}

/// What an entry that makes several schedules is, beside the list: what they are for, a tick for each under its name, and what
/// the ticked ones add. Whether Project Parameters was asked for.
fn schedule_set(ui: &mut Ui, picked: &mut PickedSet) -> bool {
    ui.add(egui::Label::new(RichText::new(t(picked.set.says)).weak()).wrap());
    ui.add_space(8.0);
    ui.label(t("Makes these schedules:"));
    ui.add_space(2.0);
    for row in &mut picked.rows {
        ui.horizontal(|ui| {
            // As it will be called, and one there is as it is.
            let name = if row.there { t(row.ready.name) } else { &row.plan.name };
            ui.add_enabled(!row.there, Checkbox::new(&mut row.on, name));
            if row.there {
                ui.label(RichText::new(t("In project")).color(pal().muted));
            }
        });
    }
    let on = || picked.rows.iter().filter(|r| r.on).map(|r| &r.plan);
    let line = |ui: &mut Ui, text: String, ink: egui::Color32| {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(text).color(ink)).wrap());
    };
    ui.add_space(4.0);
    let (adds, widens): (Vec<&str>, Vec<&str>) =
        (on().flat_map(|p| &p.adds).map(String::as_str).collect(), on().flat_map(|p| &p.widens).map(String::as_str).collect());
    if !adds.is_empty() {
        line(ui, tf("Adds these parameters to the project: {}", &[&adds.join(", ")]), pal().muted);
    }
    if !widens.is_empty() {
        line(ui, tf("Uses what the project has: {}", &[&widens.join(", ")]), pal().muted);
    }
    let left: Vec<&String> = on().flat_map(|p| &p.left).map(|(_, why)| why).collect();
    for why in &left {
        line(ui, (*why).clone(), pal().error);
    }
    let first: Vec<&String> = on().flat_map(|p| &p.first).collect();
    for hint in &first {
        line(ui, (*hint).clone(), pal().muted);
    }
    !(left.is_empty() && first.is_empty()) && ui.link(t("Project Parameters")).clicked()
}

/// Schedule Properties' tabs.
/// How wide the Fields tab's panel of the picked column is, beside the list of columns.
const SCHEDULE_COLUMN_PANEL: f32 = 720.0;

/// Schedule Properties' tabs, each with the number it is opened by: 3, once Formatting, opens Fields, which holds it.
const SCHEDULE_TABS: [(usize, &str); 4] = [(0, msg!("Fields")), (1, "Filter"), (2, msg!("Sorting/Grouping")), (4, msg!("Appearance"))];

/// Schedule Properties, for the schedule on screen: the tab showing, the field picked in each list
/// of the Fields tab, and a calculated field being made (its name, kind and formula).
#[derive(Default)]
pub(crate) struct ScheduleDialog {
    tab: usize,
    /// Whose fields the Fields tab lists: none, the category's own.
    source: Option<schedule::belongs::Source>,
    scheduled: Option<usize>,
    /// The list of columns: the fields to add shown in its place, their search, a column dragged.
    columns: crate::schedwindow::Columns,
    calculated: Option<(String, schedule::Kind, String)>,
    /// Whether the Formatting tab's field format panel is open for the field picked.
    format_open: bool,
    /// The totals field picked in Appearance → Styles → Totals to edit its own totals format.
    total_field: Option<usize>,
    /// The Appearance tab's sub-tab: 0 Styles (text zones and named styles), 1 Table (sizes), 2 Lines (rules).
    appearance_tab: usize,
    /// The lettering zone the Styles sub-tab edits: 0 title, 1 heading, 2 cells, 3 totals.
    zone: usize,
    /// The named schedule style picked to apply, and the name typed to save the schedule's look under.
    style_pick: String,
    style_name: String,
}

/// What a calculated field comes to, as Schedule Properties names it.
const RESULTS: [(schedule::Kind, &str); 6] = [
    (schedule::Kind::Number, "Number"),
    (schedule::Kind::Length, "Length"),
    (schedule::Kind::Area, "Area"),
    (schedule::Kind::Volume, "Volume"),
    (schedule::Kind::Text, "Text"),
    (schedule::Kind::YesNo, "Yes/No"),
];

/// A filter's comparisons, as Schedule Properties says them.
const OPS: [(Op, &str); 18] = [
    (Op::Equals, "equals"),
    (Op::NotEquals, msg!("does not equal")),
    (Op::Greater, msg!("is greater than")),
    (Op::GreaterOrEqual, msg!("is greater than or equal to")),
    (Op::Less, msg!("is less than")),
    (Op::LessOrEqual, msg!("is less than or equal to")),
    (Op::Contains, msg!("contains")),
    (Op::NotContains, msg!("does not contain")),
    (Op::BeginsWith, msg!("begins with")),
    (Op::NotBeginsWith, msg!("does not begin with")),
    (Op::EndsWith, msg!("ends with")),
    (Op::NotEndsWith, msg!("does not end with")),
    (Op::HasValue, msg!("has a value")),
    (Op::HasNoValue, msg!("has no value")),
    (Op::Between, msg!("is between")),
    (Op::NotBetween, msg!("is not between")),
    (Op::OneOf, msg!("is one of")),
    (Op::NotOneOf, msg!("is not one of")),
];

/// The comparisons a field holding `kind` takes: text all of them, numbers by size, yes or no
/// whether it is.
fn ops(kind: schedule::Kind) -> Vec<(Op, &'static str)> {
    let fits = |op: Op| match kind {
        schedule::Kind::Text | schedule::Kind::Image => true,
        schedule::Kind::YesNo => matches!(op, Op::Equals | Op::NotEquals | Op::HasValue | Op::HasNoValue),
        _ => !matches!(op, Op::Contains | Op::NotContains | Op::BeginsWith | Op::NotBeginsWith | Op::EndsWith | Op::NotEndsWith),
    };
    OPS.into_iter().filter(|(op, _)| fits(*op)).collect()
}

/// What a view that a schedule may list what it shows is called in its List.
fn kind_of_view(model: &Model, id: Id) -> &'static str {
    match model.elements.get(id) {
        Some(Element::DetailView(_)) => msg!("Callout"),
        Some(Element::Section(_)) => msg!("Section"),
        Some(Element::Elevation(_)) => msg!("Elevation"),
        _ => msg!("Floor Plan"),
    }
}

/// The Filter tab's List, of a schedule of `cat`: everything, what the plans on its sheet show, or what some by name show; a keynote
/// legend's, the notes tagged in its sheet's views or in some by name. What `visible_in` becomes, when it changes.
fn visible_in(ui: &mut Ui, key: Id, model: &Model, cat: &str, now: Option<&schedule::VisibleIn>) -> Option<Value> {
    let mut out = None;
    let (on_its_sheet, tip, by_these) = if cat == "keynote" {
        (
            t("The notes on its sheet"),
            t("On a sheet, only the notes tagged in the views on it. Opened by itself, every note in use."),
            t("The notes in these views:"),
        )
    } else {
        (
            t("What the plans on its sheet show"),
            t("On a sheet, only what its floor plans and their details show, inside their crop. Opened by itself, everything."),
            t("What these plans show:"),
        )
    };
    let picked: Vec<Id> = match now {
        Some(schedule::VisibleIn::Views(views)) => views.iter().filter_map(|g| model.elements.id(*g)).collect(),
        _ => Vec::new(),
    };
    let on_sheet = now.is_some_and(schedule::VisibleIn::is_sheet);
    // These plans, chosen before the first of them is.
    let asked = UiId::unique(("schedule-these-plans", key));
    let by_name = !picked.is_empty() || ui.data(|d| d.get_temp::<bool>(asked)).unwrap_or(false);
    ui.label(RichText::new(t(msg!("Plans"))).strong());
    if ui.radio(!on_sheet && !by_name, t(msg!("All plans"))).clicked() {
        ui.data_mut(|d| d.remove::<bool>(asked));
        out = now.is_some().then_some(Value::Null);
    }
    if ui.radio(on_sheet && !by_name, on_its_sheet).on_hover_text(tip).clicked() {
        ui.data_mut(|d| d.remove::<bool>(asked));
        out = (!on_sheet).then(|| json!("sheet"));
    }
    ui.horizontal(|ui| {
        let caption = ui.radio(by_name, by_these);
        if caption.clicked() && !by_name {
            ui.data_mut(|d| d.insert_temp(asked, true));
            // Until one is ticked it lists everything, as it says.
            out = now.is_some().then_some(Value::Null);
        }
        let names: Vec<&str> = picked.iter().filter_map(|id| model.view_name(*id)).collect();
        let said = if names.is_empty() { t("None").to_string() } else { names.join(", ") };
        ui.add_enabled_ui(by_name, |ui| {
            let c = ComboBox::from_id_salt("schedule-visible-in")
                .selected_text(said)
                .width(300.0)
                .truncate()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    let views = model.elements.keys().filter(|id| schedule::may_list(model, cat, **id));
                    for (id, name) in views.filter_map(|id| Some((*id, model.view_name(*id)?))) {
                        let mut on = picked.contains(&id);
                        let name = format!("{}: {name}", t(kind_of_view(model, id)));
                        if ui.checkbox(&mut on, name).changed() {
                            let views: Vec<Id> = picked.iter().copied().filter(|v| *v != id).chain(on.then_some(id)).collect();
                            // The last one unticked, the list is still what is chosen.
                            ui.data_mut(|d| d.insert_temp(asked, true));
                            out = Some(if views.is_empty() { Value::Null } else { json!(views) });
                        }
                    }
                });
            c.response.labelled_by(caption.id);
        });
    });
    out
}

/// A filter's value as typed, for a field holding `kind`: lengths in `units`, areas in m² or ft², powers and airflows in the unit
/// typed or the project's.
fn filter_value(kind: schedule::Kind, typed: &str, units: Units) -> Result<Value, String> {
    match kind {
        schedule::Kind::Text | schedule::Kind::Image => Ok(json!(typed.trim())),
        schedule::Kind::Length => units.parse(typed).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a length", &[typed.trim()])),
        // Typed as the schedule shows it; kept in m².
        schedule::Kind::Area => {
            number(typed).map(|x| json!(x / units.area(1e6).0)).ok_or_else(|| tf("`{}` is not a number", &[typed.trim()]))
        }
        schedule::Kind::Power => units.parse_power(typed).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[typed.trim()])),
        schedule::Kind::Airflow => units.parse_airflow(typed).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[typed.trim()])),
        _ => number(typed).map(|x| json!(x)).ok_or_else(|| tf("`{}` is not a number", &[typed.trim()])),
    }
}

/// A field for a number that may be unset: empty leaves or makes it none; a valid number sets it.
fn opt_number(app: &mut BimApp, ui: &mut Ui, id: Id, key: &str, value: Option<f64>, label: UiId, hint: &str) -> Option<Option<f64>> {
    let current = value.map_or_else(String::new, |v| format!("{v}"));
    let typed = app.field(ui, id, key, current, label, hint)?;
    let typed = typed.trim();
    if typed.is_empty() { Some(None) } else { typed.parse::<f64>().ok().map(Some) }
}

/// Left, centre and right, each with the symbol on its button, and top, middle and bottom.
const ACROSS: [(schedule::Alignment, crate::schedwindow::Mark, &str); 3] = [
    (schedule::Alignment::Left, crate::schedwindow::Mark::Left, "Left"),
    (schedule::Alignment::Center, crate::schedwindow::Mark::Center, "Center"),
    (schedule::Alignment::Right, crate::schedwindow::Mark::Right, "Right"),
];
const UPRIGHT: [(schedule::VerticalAlignment, crate::schedwindow::Mark, &str); 3] = [
    (schedule::VerticalAlignment::Top, crate::schedwindow::Mark::Top, "Top"),
    (schedule::VerticalAlignment::Middle, crate::schedwindow::Mark::Middle, "Middle"),
    (schedule::VerticalAlignment::Bottom, crate::schedwindow::Mark::Bottom, "Bottom"),
];

/// What a drop-down says when its column sets nothing of its own: the schedule's value, marked as the schedule's.
fn of_schedule(word: &str) -> String {
    tf(msg!("{} (schedule)"), &[word])
}

/// A size on paper typed as the project writes one (inches in a project of feet or inches, else mm): none when cleared.
#[allow(clippy::too_many_arguments)]
fn opt_paper(
    app: &mut BimApp,
    ui: &mut Ui,
    id: Id,
    key: &str,
    value: Option<f64>,
    label: UiId,
    hint: &str,
    units: Units,
) -> Option<Option<f64>> {
    let current = value.map_or_else(String::new, |v| units.paper(v));
    let typed = app.field(ui, id, key, current, label, hint)?;
    let typed = typed.trim();
    if typed.is_empty() { Some(None) } else { units.parse_paper(typed).filter(|v| v.is_finite() && *v >= 0.0).map(Some) }
}

/// The zone of the Appearance tab by its index: title, heading, cells, totals.
fn schedule_zone(index: usize) -> schedule::Zone {
    match index {
        0 => schedule::Zone::Title,
        1 => schedule::Zone::Heading,
        2 => schedule::Zone::Cell,
        _ => schedule::Zone::Total,
    }
}

/// The rule of the Appearance tab by its index: frame, title, header, rows, columns, totals.
fn schedule_rule(rules: &mut schedule::Rules, index: usize) -> &mut schedule::Rule {
    match index {
        0 => &mut rules.frame,
        1 => &mut rules.title,
        2 => &mut rules.header,
        3 => &mut rules.rows,
        4 => &mut rules.columns,
        _ => &mut rules.totals,
    }
}

/// A column's own Border Line Style picker for its heading (`which` = 0) or its cells (1), drawn as a labelled row and ending the
/// grid row; whether it changed. Editing either migrates the legacy whole-column `border_line_style` into the other half so it
/// keeps its look.
fn field_border_style(ui: &mut Ui, model: &Model, field: &mut Field, i: usize, which: u8, label: &str, hover: &str) -> bool {
    let legacy = field.border_line_style.clone();
    let current = if which == 0 {
        field.heading_border_line_style.clone().or_else(|| legacy.clone())
    } else {
        field.cell_border_line_style.clone().or_else(|| legacy.clone())
    };
    let mut changed = false;
    let l = ui.label(t(label)).on_hover_text(t(hover));
    let current_text = current.as_deref().map_or_else(|| t("Use table lines").to_string(), |n| t(n).to_string());
    let c =
        ComboBox::from_id_salt(("schedule-field-border-line-style", which, i)).selected_text(current_text).width(150.0).show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), t("Use table lines")).clicked() && current.is_some() {
                let old = field.border_line_style.take();
                if which == 0 {
                    if field.cell_border_line_style.is_none() {
                        field.cell_border_line_style = old;
                    }
                    field.heading_border_line_style = None;
                } else {
                    if field.heading_border_line_style.is_none() {
                        field.heading_border_line_style = old;
                    }
                    field.cell_border_line_style = None;
                }
                changed = true;
            }
            for name in model.line_styles.keys() {
                if ui.selectable_label(current.as_deref() == Some(name.as_str()), t(name)).clicked()
                    && current.as_deref() != Some(name.as_str())
                {
                    let old = field.border_line_style.take();
                    if which == 0 {
                        if field.cell_border_line_style.is_none() {
                            field.cell_border_line_style = old;
                        }
                        field.heading_border_line_style = Some(name.clone());
                    } else {
                        if field.heading_border_line_style.is_none() {
                            field.heading_border_line_style = old;
                        }
                        field.cell_border_line_style = Some(name.clone());
                    }
                    changed = true;
                }
            }
        });
    c.response.labelled_by(l.id);
    ui.end_row();
    changed
}

/// Conditional format `r`'s comparison, as a filter's.
fn as_filter(r: &schedule::ConditionalFormat) -> Filter {
    Filter { field: r.field.clone(), op: r.op, value: r.value.clone(), to: r.to.clone(), ..Filter::default() }
}

/// A swatch for a colour that may be unset, with an × to clear it once set; whether it changed.
pub(crate) fn opt_color(ui: &mut Ui, value: &mut Option<[u8; 3]>, default: [u8; 3]) -> bool {
    let before = *value;
    let mut rgb = value.unwrap_or(default);
    let r = crate::colour::srgb(ui, &mut rgb);
    if r.changed() {
        *value = Some(rgb);
    }
    let mut changed = *value != before;
    if value.is_some() && ui.small_button("×").on_hover_text(t("Clear")).clicked() {
        *value = None;
        changed = true;
    }
    changed
}

/// A value of a field holding `kind` that a filter can compare with, when it has none yet.
pub(crate) fn blank(kind: schedule::Kind) -> Value {
    match kind {
        schedule::Kind::Text | schedule::Kind::Image => json!(""),
        schedule::Kind::YesNo => json!(true),
        _ => json!(0.0),
    }
}

/// The schedule categories as New Schedule lists them: Multi-Category is separate and first, and the
/// rest follow in the order of the names the interface shows.
pub(crate) fn new_schedule_categories() -> Vec<&'static str> {
    let mut categories = schedule::categories();
    categories.sort_by_cached_key(|cat| lang::sort_key(&lang::category(cat, true)));
    categories
}

/// The rows of a field format panel: Decimal places, Units (when the field's kind has units) and Thousands separator.
/// A length of a project in feet or inches (`sizes`) may also read as tags letter sizes. `salt` tells the cells' panel from the
/// totals' panel. Whether anything changed.
fn format_controls(ui: &mut Ui, salt: &'static str, index: usize, fmt: &mut schedule::FieldFormat, has_units: bool, sizes: bool) -> bool {
    let mut edited = false;
    Grid::new((salt, "grid", index))
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .min_col_width(140.0)
        .max_col_width(230.0)
        .show(ui, |ui| {
            let l = ui.label(t("Decimal places"));
            let current = fmt.decimals.map_or_else(|| t("Use project settings").to_string(), |d| d.to_string());
            let c = ComboBox::from_id_salt((salt, "decimals", index))
                .selected_text(current)
                .width(180.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(fmt.decimals.is_none(), t("Use project settings")).clicked() && fmt.decimals.is_some() {
                        fmt.decimals = None;
                        edited = true;
                    }
                    for d in 0..=schedule::MAX_DECIMALS {
                        if ui.selectable_label(fmt.decimals == Some(d), d.to_string()).clicked() && fmt.decimals != Some(d) {
                            fmt.decimals = Some(d);
                            edited = true;
                        }
                    }
                });
            c.response.labelled_by(l.id);
            ui.end_row();

            if has_units {
                let l = ui.label(t("Units")).on_hover_text(t(
                    "Show units writes the unit in the cell and removes it from the heading; Hide units writes it in the heading (its symbol as in the project); Use project settings follows Show units in values in Manage > Project Units for the quantity, hiding units in cells and heading alike when that is off.",
                ));
                let current = match fmt.show_units {
                    None => t("Use project settings"),
                    Some(true) => t("Show units"),
                    Some(false) => t("Hide units"),
                };
                let c = ComboBox::from_id_salt((salt, "units", index))
                    .selected_text(current)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        let choices: [(Option<bool>, &str); 3] = [
                            (None, "Use project settings"),
                            (Some(true), "Show units"),
                            (Some(false), "Hide units"),
                        ];
                        for (value, label) in choices {
                            if ui.selectable_label(fmt.show_units == value, t(label)).clicked() && fmt.show_units != value {
                                fmt.show_units = value;
                                edited = true;
                            }
                        }
                    });
                c.response.labelled_by(l.id);
                ui.end_row();
            }

            ui.label("");
            let mut thousands = fmt.thousands.unwrap_or(false);
            if ui.checkbox(&mut thousands, t("Thousands separator")).changed() {
                fmt.thousands = thousands.then_some(true);
                edited = true;
            }
            ui.end_row();

            if sizes {
                ui.label("");
                let mut raised = fmt.feet_inches.unwrap_or(false);
                let r = ui
                    .checkbox(&mut raised, t("Feet and small inches"))
                    .on_hover_text(t("Writes 3'-0\" as 3⁰, the way window and door sizes are lettered."));
                if r.changed() {
                    fmt.feet_inches = raised.then_some(true);
                    edited = true;
                }
                ui.end_row();
            }
        });
    if has_units {
        ui.add(
            egui::Label::new(
                RichText::new(t(
                    "Show units puts the unit in the cell and removes it from the heading; Hide units puts it in the heading (its symbol as in the project); Use project settings follows Show units in values in Manage > Project Units for the quantity, hiding units in cells and heading alike when that is off.",
                ))
                .weak(),
            )
            .wrap(),
        );
    }
    edited
}

impl BimApp {
    /// View > Schedules > Schedule/Quantities: a ready-made schedule, or a category and a name. OK makes the schedule and
    /// opens it; one by category opens its properties on Fields too, a ready-made one having nothing left to choose.
    pub(crate) fn new_schedule_window(&mut self, ctx: &Context) {
        // Back from Project Parameters, with what was picked there.
        if self.parameter_manager.is_none()
            && let Some(d) = self.new_schedule_after.take()
        {
            self.new_schedule = Some(d.again(&self.session.model));
        }
        let Some(mut d) = self.new_schedule.take() else { return };
        let (mut ok, mut cancel, mut parameters) = (false, false, false);
        let model = Arc::clone(&self.session.model);
        // A row of the list, picked across its whole width.
        let wide = |ui: &mut Ui, on: bool, name: &str| {
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| ui.selectable_label(on, name)).inner
        };
        let r =
            Modal::new(UiId::unique("new-schedule"), t("New Schedule")).icon(crate::icons::Icon::Schedule).width(760.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(230.0);
                            ScrollArea::vertical().id_salt("new-schedule-list").max_height(330.0).auto_shrink([false, false]).show(
                                ui,
                                |ui| {
                                    ui.label(RichText::new(t("Ready-made")).color(pal().muted));
                                    for ready in ready_made::ALL.iter().filter(|r| r.offered()) {
                                        let set = ready_made::set_of(ready);
                                        // Those made together are one entry, where the first of them is.
                                        if set.is_some_and(|set| !set.starts_at(ready)) {
                                            continue;
                                        }
                                        let (picked, name, there) = match set {
                                            Some(set) => (
                                                d.set.as_ref().is_some_and(|s| std::ptr::eq(s.set, set)),
                                                set.name,
                                                set.each().all(|r| d.there.contains(&r.key)),
                                            ),
                                            None => (
                                                d.ready.as_ref().is_some_and(|(r, _)| r.key == ready.key),
                                                ready.name,
                                                d.there.contains(&ready.key),
                                            ),
                                        };
                                        let r = wide(ui, picked, t(name));
                                        if there {
                                            let at = r.rect.right_center() - vec2(8.0, 0.0);
                                            let font = egui::TextStyle::Body.resolve(ui.style());
                                            ui.painter().text(at, Align2::RIGHT_CENTER, t("In project"), font, pal().muted);
                                        }
                                        if r.clicked() {
                                            match set {
                                                // Clicked again, by a double click too, its ticks stay.
                                                Some(_) if picked => {}
                                                Some(set) => d.pick_set(&model, set),
                                                None => d.pick_ready(&model, ready),
                                            }
                                        }
                                        ok |= r.double_clicked();
                                    }
                                    ui.separator();
                                    ui.label(RichText::new(t("By category")).color(pal().muted));
                                    // Multi-Category first, as Revit's list has it; the rest as the window names them.
                                    for cat in std::iter::once(schedule::MULTI).chain(new_schedule_categories()) {
                                        let r = wide(ui, d.category == Some(cat), &lang::category(cat, true));
                                        if r.clicked() {
                                            d.pick_category(&model, cat);
                                        }
                                        ok |= r.double_clicked();
                                    }
                                },
                            );
                        });
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            // Each of several has its own name.
                            if let Some(set) = &mut d.set {
                                parameters = schedule_set(ui, set);
                                return;
                            }
                            let l = ui.label(t("Name:"));
                            ui.add(TextEdit::singleline(&mut d.name).desired_width(300.0)).labelled_by(l.id);
                            ui.add_space(8.0);
                            if let Some((ready, plan)) = &d.ready {
                                parameters = ready_made_sample(ui, ready, plan, &d.name);
                            }
                        });
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok |= ui.add_enabled(d.makes(), crate::popup::primary(t("OK"))).clicked();
                        ok |= ui.input(|i| i.key_pressed(Key::Enter));
                    });
                });
            });
        if ok && !cancel && d.makes() {
            if match &d.set {
                Some(set) => self.make_schedule_set(set),
                None => self.make_new_schedule(&d),
            } {
                return;
            }
            d.refused = Some(self.status.text.clone());
        }
        if parameters {
            self.parameter_manager = Some(crate::parameters::ParameterManager::new(&model));
            self.new_schedule_after = Some(d);
            return;
        }
        // Refused, it stays open, the status saying why, to be named again; given up, there's nothing more to say.
        if !(cancel || r.should_close()) {
            self.new_schedule = Some(d);
        } else if d.refused.is_some_and(|why| why == self.status.text) {
            self.status = Status::default();
        }
    }

    /// Make the ticked schedules of `picked`, all in one step to undo, and open the first. Whether it could.
    fn make_schedule_set(&mut self, picked: &PickedSet) -> bool {
        let on: Vec<&SetRow> = picked.rows.iter().filter(|r| r.on).collect();
        let made = self.run_all(picked.set.name, "schedule", on.iter().map(|r| json!({"template": r.ready.key})).collect());
        let sheets: Vec<Sheet> = made.iter().filter_map(|v| v["id"].as_u64()).map(Sheet::Table).collect();
        for (sheet, row) in sheets.iter().zip(&on) {
            self.schedule_notes.retain(|n| n.sheet != *sheet);
            self.schedule_notes.extend(ScheduleNote::new(*sheet, row.ready, &row.plan));
        }
        if let Some(first) = sheets.first() {
            self.open_sheet(*first);
        }
        !sheets.is_empty()
    }

    /// Make the schedule New Schedule's `d` says and open it. Whether it could.
    fn make_new_schedule(&mut self, d: &NewSchedule) -> bool {
        let name = d.name.trim().to_string();
        let made = match (&d.ready, d.category) {
            // Under its own name it is made or fills the one there; under another, only a new one, never one there is.
            (Some((ready, plan)), _) if name == plan.name => self.run("schedule", json!({"template": ready.key})),
            (Some((ready, _)), _) => {
                if schedule::builtin(Some(&name), None).is_some() || self.session.model.view_named(&name).is_some() {
                    self.status = Status { text: tf("There's a view named {} already", &[&name]), error: true, folders: Vec::new() };
                    return false;
                }
                self.run("schedule", json!({"template": ready.key, "name": name}))
            }
            (None, Some(cat)) => self.run("schedule", json!({"name": name, "category": cat})),
            (None, None) => None,
        };
        let Some(made) = made else { return false };
        let sheet = match (schedule::builtin(Some(&name), None), made["id"].as_u64()) {
            (Some((cat, _)), _) => crate::SCHEDULES.iter().find(|(c, _)| *c == cat).map(|(c, _)| Sheet::Schedule(c)),
            (None, Some(id)) => Some(Sheet::Table(id)),
            (None, None) => None,
        };
        if let Some(sheet) = sheet {
            self.open_sheet(sheet);
            if d.ready.is_none() {
                self.schedule_dialog = Some(ScheduleDialog::default());
            }
            self.schedule_notes.retain(|n| n.sheet != sheet);
            self.schedule_notes.extend(d.ready.as_ref().and_then(|(ready, plan)| ScheduleNote::new(sheet, ready, plan)));
        }
        true
    }

    /// Over the schedule on screen, `sc`: what a ready-made one had to leave out, the way to Project Parameters, and the
    /// column once there can be one. Whether it was added: `sc` is then the schedule before.
    pub(crate) fn schedule_note(&mut self, ui: &mut Ui, sc: &bimcraft_core::model::Schedule) -> bool {
        let Some(at) = self.schedule_notes.iter().position(|n| n.sheet == self.sheet) else { return false };
        let note = &mut self.schedule_notes[at];
        note.refresh(&self.session.model, sc);
        if note.lines.is_empty() && note.offer.is_none() {
            return false;
        }
        let (mut seen, mut parameters, mut add) = (false, false, false);
        ui.add_space(6.0);
        Frame::new().fill(ui.visuals().faint_bg_color).stroke(Stroke::new(1.0, pal().border)).inner_margin(8.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    for line in &note.lines {
                        ui.label(RichText::new(line).color(pal().error));
                    }
                    if let Some((names, _)) = &note.offer {
                        let listed = names.join(", ");
                        ui.label(match names.len() {
                            1 => tf("{} can be a column now.", &[&listed]),
                            _ => tf("{} can be columns now.", &[&listed]),
                        });
                    }
                    if !note.lines.is_empty() {
                        parameters = ui.link(t("Project Parameters")).clicked();
                    }
                });
                ui.add_space(12.0);
                add = note.offer.is_some() && ui.button(t("Add Column")).clicked();
                seen = ui.button(t("Dismiss")).clicked();
            });
        });
        if add && let Some((_, fields)) = &note.offer {
            let p = json!({"template": note.ready.key, "name": sc.name, "fields": fields});
            self.run("schedule", p);
        }
        if seen {
            self.schedule_notes.remove(at);
        }
        if parameters {
            self.parameter_manager = Some(crate::parameters::ParameterManager::new(&self.session.model));
        }
        add
    }

    /// Schedule Properties, for the schedule on screen: its Fields (its category's, and calculated
    /// ones, in order, their headings and totals), its Filter and its Sorting/Grouping, as Revit's
    /// tabs have them. Each change is a `schedule` command, undone like any other.
    pub(crate) fn schedule_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_dialog.take() else { return };
        if d.tab == 3 {
            d.tab = 0;
        }
        let Some((made, sc)) = self.shown_schedule() else { return };
        let model = Arc::clone(&self.session.model);
        let units = model.units;
        let cat = sc.category();
        let available = schedule::belongs::all(&model, &cat);
        let mut fields: Vec<Field> = if sc.fields.is_empty() { schedule::defaults(&cat) } else { sc.fields.clone() };
        let kind_of = |fields: &[Field], name: &str| -> schedule::Kind {
            match fields.iter().find(|f| f.name == name && f.formula.is_some()) {
                Some(f) => f.kind.unwrap_or_default(),
                None => available.iter().find(|(n, _)| n == name).map_or(schedule::Kind::Text, |(_, k)| *k),
            }
        };
        // Every field there is to filter and sort by: its category's, then the calculated ones.
        let names: Vec<String> =
            available.iter().map(|(n, _)| n.clone()).chain(fields.iter().filter(|f| f.formula.is_some()).map(|f| f.name.clone())).collect();
        let key = made.unwrap_or(0);
        let mut change: Option<Value> = None;
        let mut close = false;
        let r = Modal::new(UiId::unique("schedule-properties"), tf("Schedule Properties: {}", &[&sc.name])).icon(crate::icons::Icon::Schedule).width(990.0).show(ctx, |ui| {
            ui.add_space(6.0);
            // The tabs sit above the one scrolling body: they stay fixed and clickable whatever the tab or its scroll.
            ui.horizontal(|ui| {
                for (i, label) in SCHEDULE_TABS {
                    let r = ui
                        .push_id(("schedule-properties-tab", i), |ui| ui.selectable_label(d.tab == i, t(label)))
                        .inner;
                    // Switch on press inside the tab as well as on click: a ComboBox popup left open in Appearance or
                    // another layer consuming the release click must not swallow the tab switch.
                    let pressed = ui.input(|i| {
                        i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| r.rect.contains(p))
                    });
                    if (r.clicked() || pressed) && d.tab != i {
                        d.tab = i;
                        ui.ctx().request_repaint();
                    }
                }
            });
            ui.separator();
            // A fixed-height body keeps the dialog's height and top edge still while tabs and sub-tabs change; longer
            // content scrolls inside it and shorter content leaves room instead of shrinking the window.
            let body_height = (crate::popup::body_room(ui) - 38.0).clamp(160.0, 660.0);
            ScrollArea::vertical()
                .id_salt(("schedule-tab-body", d.tab))
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                match d.tab {
                    0 | 3 => {
                        let list_height = (body_height - 62.0).max(120.0);
                        let (mut add, mut drop) = (false, false);
                        ui.horizontal_top(|ui| {
                            let did = crate::schedwindow::list(ui, &model, &cat, &fields, &available, &mut d.scheduled, &mut d.source, &mut d.columns, list_height);
                            match did {
                                Some(crate::schedwindow::Did::Picked) => d.format_open = false,
                                Some(crate::schedwindow::Did::Removed(i)) if i < fields.len() && fields.len() > 1 => {
                                    fields.remove(i);
                                    d.scheduled = Some(i.min(fields.len() - 1));
                                    change = Some(json!({"fields": fields}));
                                }
                                Some(crate::schedwindow::Did::Moved { from, to }) if from < fields.len() && to < fields.len() => {
                                    let f = fields.remove(from);
                                    fields.insert(to, f);
                                    d.scheduled = Some(to);
                                    change = Some(json!({"fields": fields}));
                                }
                                Some(crate::schedwindow::Did::Added(name)) => {
                                    // A tick put back brings its column back as it was, where it stood.
                                    let at = match d.columns.back(&name) {
                                        Some((at, was)) => {
                                            let at = at.min(fields.len());
                                            fields.insert(at, was);
                                            at
                                        }
                                        None => {
                                            fields.push(Field { name, ..Field::default() });
                                            fields.len() - 1
                                        }
                                    };
                                    d.scheduled = Some(at);
                                    change = Some(json!({"fields": fields}));
                                }
                                Some(crate::schedwindow::Did::TakenOut(name)) if fields.len() > 1 => {
                                    if let Some(at) = fields.iter().position(|f| f.name == name) {
                                        d.columns.keep(at, fields.remove(at));
                                    }
                                    d.scheduled = None;
                                    change = Some(json!({"fields": fields}));
                                }
                                Some(crate::schedwindow::Did::Calculated) => {
                                    d.calculated = Some((String::new(), schedule::Kind::Number, String::new()));
                                }
                                _ => {}
                            }
                            ui.add_space(6.0);
                            // The column picked: all that is its own, its heading and its cells side by side. It scrolls
                            // by itself, so the list of columns stays where it is.
                            ui.vertical(|ui| {
                                ui.set_width(SCHEDULE_COLUMN_PANEL);
                            ScrollArea::vertical().id_salt("schedule-column").max_height(body_height - 6.0).auto_shrink([false, false]).show(ui, |ui| {
                                ui.set_width(SCHEDULE_COLUMN_PANEL - 14.0);
                        if let Some((name, kind, formula)) = &mut d.calculated {
                            ui.add_space(6.0);
                            ui.label(RichText::new(t("Calculated Value")).strong());
                            Grid::new("calculated").num_columns(2).spacing(vec2(12.0, 6.0)).min_col_width(130.0).show(ui, |ui| {
                                let l = ui.label(t("Name"));
                                ui.add(TextEdit::singleline(name).desired_width(240.0)).labelled_by(l.id);
                                ui.end_row();
                                let l = ui.label(t("Type"));
                                let now = RESULTS.iter().find(|(k, _)| k == kind).map_or("Number", |(_, n)| n);
                                    let c =
                                        ComboBox::from_id_salt("calculated-kind").selected_text(t(now)).width(160.0).show_ui(ui, |ui| {
                                    for (k, label) in RESULTS {
                                        ui.selectable_value(kind, k, t(label));
                                    }
                                });
                                c.response.labelled_by(l.id);
                                ui.end_row();
                                let l = ui.label(t("Formula"));
                                ui.add(TextEdit::singleline(formula).desired_width(240.0).hint_text("Area * 120")).labelled_by(l.id);
                                ui.end_row();
                                ui.label("");
                                ui.weak(counted_in(Some(schedule::reckon::FormulaUnits::of(&model))));
                                ui.end_row();
                            });
                            ui.horizontal(|ui| {
                                    add = ui
                                        .add_enabled(!name.trim().is_empty() && !formula.trim().is_empty(), crate::popup::primary(t("OK")))
                                        .clicked();
                                drop = ui.button(t("Cancel")).clicked();
                            });
                        }
                                if d.calculated.is_some() {
                                    return;
                                }
                                if fields.is_empty() {
                                    ui.label(t("This schedule has no fields."));
                                    return;
                                }
                                let picked = d.scheduled.filter(|i| *i < fields.len()).unwrap_or(0);
                                d.scheduled = Some(picked);
                                let i = picked;
                                let kind = kind_of(&fields, &fields[i].name);
                                let numeric = kind.numeric();
                                let has_units = kind.has_units();
                                let imperial_length = kind == schedule::Kind::Length && model.units.imperial();
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(schedfields::named(&fields[i].name)).strong().size(15.0));
                                    ui.label(RichText::new(t(crate::schedwindow::kind_word(kind))).color(pal().muted));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .button(t("Reset field"))
                                    .on_hover_text(t(
                                        "Resets the selected field to its defaults: heading, text, formatting, orientation, alignment, width, text type, borders, visibility, calculation and multiple values. Formula and result type are kept.",
                                    ))
                                    .clicked()
                                {
                                    let old = fields[picked].clone();
                                    fields[picked] = Field { name: old.name.clone(), formula: old.formula, kind: old.kind, ..Field::default() };
                                    let mut rules = sc.conditional.clone();
                                    rules.retain(|r| r.field != old.name);
                                    let mut payload = serde_json::Map::new();
                                    payload.insert("fields".into(), json!(fields));
                                    payload.insert("conditional".into(), json!(rules));
                                    change = Some(Value::Object(payload));
                                    d.format_open = false;
                                }
                                if ui.button(t("Copy formatting to all fields")).clicked() {
                                    let src = fields[picked].clone();
                                    let numeric_of = |f: &Field| {
                                        kind_of(&fields, &f.name).numeric()
                                    };
                                    let kinds: Vec<schedule::Kind> = fields.iter().map(|f| kind_of(&fields, &f.name)).collect();
                                    let numeric: Vec<bool> = fields.iter().map(numeric_of).collect();
                                    let src_numeric = numeric.get(picked).copied().unwrap_or(false);
                                    for (j, f) in fields.iter_mut().enumerate() {
                                        if j == picked {
                                            continue;
                                        }
                                        f.alignment = src.alignment;
                                        f.heading_alignment = src.heading_alignment;
                                        f.heading_orientation = src.heading_orientation;
                                        f.cell_orientation = src.cell_orientation;
                                        f.vertical_alignment = src.vertical_alignment;
                                        f.heading_vertical_alignment = src.heading_vertical_alignment;
                                        f.width_mm = src.width_mm;
                                        f.text_type = src.text_type.clone();
                                        f.heading_text_type = src.heading_text_type.clone();
                                        f.cell_text_type = src.cell_text_type.clone();
                                        f.heading_case = src.heading_case;
                                        f.cell_case = src.cell_case;
                                        f.border_line_style = src.border_line_style.clone();
                                        f.heading_border_line_style = src.heading_border_line_style.clone();
                                        f.cell_border_line_style = src.cell_border_line_style.clone();
                                        f.border_pen = src.border_pen;
                                        f.border_weight_mm = src.border_weight_mm;
                                        f.prefix = src.prefix.clone();
                                        f.suffix = src.suffix.clone();
                                        if src_numeric && numeric.get(j).copied().unwrap_or(false) {
                                            // Feet and small inches are a length's alone, and a unit its own kind's: the core
                                            // refuses them of another.
                                            let shared = |fmt: &Option<schedule::FieldFormat>| {
                                                let mut fmt = fmt.clone()?;
                                                if kinds.get(j) != Some(&schedule::Kind::Length) {
                                                    fmt.feet_inches = None;
                                                }
                                                if kinds.get(j) != kinds.get(picked) {
                                                    fmt.unit = None;
                                                }
                                                (!fmt.is_empty()).then_some(fmt)
                                            };
                                            f.format = shared(&src.format);
                                            f.total_format = shared(&src.total_format);
                                        }
                                    }
                                    change = Some(json!({"fields": fields}));
                                }
                                    });
                                });
                                if fields[i].formula.is_some() {
                                    Grid::new("schedule-field-formula").num_columns(2).spacing(vec2(10.0, 6.0)).min_col_width(96.0).show(ui, |ui| {
                                if let Some(formula) = fields[i].formula.clone() {
                                    let l = ui.label(t("Formula"));
                                    if let Some(typed) = self.field(ui, key, &format!("formula.{i}"), formula, l.id, "") {
                                        fields[i].formula = Some(typed.trim().to_string());
                                        change = Some(json!({"fields": fields}));
                                    }
                                    ui.end_row();
                                    if schedfields::of_row(ui, &mut fields[i]) {
                                        change = Some(json!({"fields": fields}));
                                    }
                                    // What the formula's bare numbers count, and an older one put in the project's units.
                                    ui.label("");
                                    ui.horizontal(|ui| {
                                        ui.weak(counted_in(fields[i].units));
                                        if fields[i].units.is_none() && ui.button(t("Use Project Units")).clicked() {
                                            fields[i].units = Some(schedule::reckon::FormulaUnits::of(&model));
                                            change = Some(json!({"fields": fields}));
                                        }
                                    });
                                    ui.end_row();
                                }
                                    });
                                }
                                // The column's heading and its cells can each use their own text type; the older
                                // whole-column `text_type` is kept as a fallback for both.
                                let legacy_tt = fields[i].text_type.clone();
                                let heading_tt = fields[i].heading_text_type.clone().or_else(|| legacy_tt.clone());
                                let cell_tt = fields[i].cell_text_type.clone().or_else(|| legacy_tt.clone());
                                let half = ((SCHEDULE_COLUMN_PANEL - 14.0 - 16.0) / 2.0).floor();
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(half);
                                        crate::schedwindow::section(ui, t("Heading"));
Grid::new("schedule-field-heading").num_columns(2).spacing(vec2(10.0, 6.0)).min_col_width(96.0).show(ui, |ui| {
                                            let l = ui.label(t("Heading"));
                                            let now = fields[i].heading.clone().unwrap_or_else(|| schedfields::named(&fields[i].name));
                                            if let Some(typed) = self.field(ui, key, &format!("format-heading.{i}"), now, l.id, "") {
                                                let typed = typed.trim();
                                                fields[i].heading =
                                                    (!typed.is_empty() && typed != fields[i].name).then(|| typed.to_string());
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();

                                            if schedule::register::is(&cat, &fields[i]) {
                                                use schedule::register::Register;
                                                let l = ui.label(t(msg!("Columns Headed by"))).on_hover_text(t(msg!(
                                                    "Each revision has a column, headed by its description or its date. The heading above stands over them all."
                                                )));
                                                let word = |r: Register| match r {
                                                    Register::Description => msg!("Revision Description"),
                                                    Register::Date => msg!("Revision Date"),
                                                };
                                                let now = fields[i].register.unwrap_or_default();
                                                let c = ComboBox::from_id_salt(("schedule-register", i))
                                                    .selected_text(t(word(now)))
                                                    .width(180.0)
                                                    .show_ui(ui, |ui| {
                                                        for by in Register::ALL {
                                                            if ui.selectable_label(now == by, t(word(by))).clicked() && now != by {
                                                                fields[i].register = Some(by);
                                                                change = Some(json!({"fields": fields}));
                                                            }
                                                        }
                                                    });
                                                c.response.labelled_by(l.id);
                                                ui.end_row();
                                            }

                                            let l = ui.label(t(msg!("Heading Above"))).on_hover_text(t(msg!(
                                                "A heading over this one. Columns side by side with the same one share it."
                                            )));
                                            let now = fields[i].over.clone().unwrap_or_default();
                                            if let Some(typed) = self.field(ui, key, &format!("format-over.{i}"), now, l.id, "") {
                                                let typed = typed.trim();
                                                fields[i].over = (!typed.is_empty()).then(|| typed.to_string());
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();
                                            let l = ui.label(t("Alignment")).on_hover_text(t(msg!(
                                                "Left, centre or right, and top, middle or bottom, for this column's heading. With none pressed it follows the schedule, whose setting is outlined.")));
                                            let _ = l;
                                            ui.horizontal(|ui| {
                                                let look = &sc.appearance;
                                                let cells = fields[i].alignment.or(look.cell.alignment).unwrap_or_default();
                                                let own = look.heading.alignment.unwrap_or(cells);
                                                if let Some(v) = crate::schedwindow::choices(ui, t("Heading alignment"), &ACROSS, fields[i].heading_alignment, own) {
                                                    fields[i].heading_alignment = v;
                                                    change = Some(json!({"fields": fields}));
                                                }
                                                ui.add_space(6.0);
                                                let own = look.heading.vertical_alignment.or(look.cell.vertical_alignment).or(look.vertical_alignment).unwrap_or_default();
                                                if let Some(v) = crate::schedwindow::choices(ui, t("Heading vertical alignment"), &UPRIGHT, fields[i].heading_vertical_alignment, own) {
                                                    fields[i].heading_vertical_alignment = v;
                                                    change = Some(json!({"fields": fields}));
                                                }
                                            });
                                            ui.end_row();
                                            let l = ui.label(t("Orientation")).on_hover_text(t(
                                                "Vertical turns this column's heading on its side. Use schedule setting follows the Heading orientation in Appearance.",
                                            ));
                                            let current = match fields[i].heading_orientation {
                                                None => "Use schedule setting",
                                                Some(schedule::HeadingOrientation::Horizontal) => "Horizontal",
                                                Some(schedule::HeadingOrientation::Vertical) => "Vertical",
                                            };
                                            let c = ComboBox::from_id_salt(("schedule-heading-orientation", i))
                                                .selected_text(if fields[i].heading_orientation.is_some() { t(current).to_string() } else { of_schedule(t(match sc.appearance.heading.orientation.or(sc.appearance.heading_orientation).unwrap_or_default() { schedule::HeadingOrientation::Horizontal => "Horizontal", schedule::HeadingOrientation::Vertical => "Vertical" })) })
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    for (value, label) in [
                                                        (None, "Use schedule setting"),
                                                        (Some(schedule::HeadingOrientation::Horizontal), "Horizontal"),
                                                        (Some(schedule::HeadingOrientation::Vertical), "Vertical"),
                                                    ] {
                                                        if ui.selectable_label(fields[i].heading_orientation == value, t(label)).clicked()
                                                            && fields[i].heading_orientation != value
                                                        {
                                                            fields[i].heading_orientation = value;
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
                                            let l = ui.label(t("Text Type")).on_hover_text(t(
                                                "The text type this column's heading alone is lettered in. Use schedule text type follows the Heading zone Text Type in Appearance, then the schedule's Default Text Type.",
                                            ));
                                            let current = heading_tt.as_deref().map_or_else(
                                                || of_schedule(sc.appearance.heading.text_type.as_deref().or(sc.text_type.as_deref()).map_or_else(|| t("Built-in lettering"), |n| t(n))),
                                                |n| t(n).to_string(),
                                            );
                                            let c = ComboBox::from_id_salt(("schedule-field-heading-text-type", i))
                                                .selected_text(current)
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(heading_tt.is_none(), t("Use schedule text type"))
                                                        .clicked()
                                                        && heading_tt.is_some()
                                                    {
                                                        let old = fields[i].text_type.take();
                                                        if fields[i].cell_text_type.is_none() {
                                                            fields[i].cell_text_type = old;
                                                        }
                                                        fields[i].heading_text_type = None;
                                                        change = Some(json!({"fields": fields}));
                                                    }
                                                    for name in model.text_types.keys() {
                                                        if ui
                                                            .selectable_label(heading_tt.as_deref() == Some(name.as_str()), name)
                                                            .clicked()
                                                            && heading_tt.as_deref() != Some(name.as_str())
                                                        {
                                                            let old = fields[i].text_type.take();
                                                            if fields[i].cell_text_type.is_none() {
                                                                fields[i].cell_text_type = old;
                                                            }
                                                            fields[i].heading_text_type = Some(name.clone());
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
                                            let l = ui.label(t("Case")).on_hover_text(t(
                                                "Letters this column's heading as typed, in capitals or in lowercase on the sheet. Use schedule setting follows Heading > Case in Appearance.",
                                            ));
                                            let current = match fields[i].heading_case {
                                                None => "Use schedule setting",
                                                Some(schedule::TextCase::AsTyped) => "As typed",
                                                Some(schedule::TextCase::Upper) => "Uppercase",
                                                Some(schedule::TextCase::Lower) => "Lowercase",
                                            };
                                            let c = ComboBox::from_id_salt(("schedule-field-heading-case", i))
                                                .selected_text(if fields[i].heading_case.is_some() { t(current).to_string() } else { of_schedule(t(match sc.appearance.heading.case.or(sc.appearance.heading_case).unwrap_or_default() { schedule::TextCase::AsTyped => "As typed", schedule::TextCase::Upper => "Uppercase", schedule::TextCase::Lower => "Lowercase" })) })
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    for (value, label) in [
                                                        (None, "Use schedule setting"),
                                                        (Some(schedule::TextCase::AsTyped), "As typed"),
                                                        (Some(schedule::TextCase::Upper), "Uppercase"),
                                                        (Some(schedule::TextCase::Lower), "Lowercase"),
                                                    ] {
                                                        if ui
                                                            .selectable_label(fields[i].heading_case == value, t(label))
                                                            .clicked()
                                                            && fields[i].heading_case != value
                                                        {
                                                            fields[i].heading_case = value;
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
});
                                    });
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.set_width(half);
                                        crate::schedwindow::section(ui, t(msg!("Cells")));
Grid::new("schedule-field-cells").num_columns(2).spacing(vec2(10.0, 6.0)).min_col_width(96.0).show(ui, |ui| {
                                            let l = ui.label(t("Alignment")).on_hover_text(t(msg!(
                                                "Left, centre or right, and top, middle or bottom, for this column's cells. With none pressed it follows the schedule, whose setting is outlined.")));
                                            let _ = l;
                                            ui.horizontal(|ui| {
                                                let look = &sc.appearance;
                                                let own = look.cell.alignment.unwrap_or_default();
                                                if let Some(v) = crate::schedwindow::choices(ui, t("Alignment"), &ACROSS, fields[i].alignment, own) {
                                                    fields[i].alignment = v;
                                                    change = Some(json!({"fields": fields}));
                                                }
                                                ui.add_space(6.0);
                                                let own = look.cell.vertical_alignment.or(look.vertical_alignment).unwrap_or_default();
                                                if let Some(v) = crate::schedwindow::choices(ui, t("Vertical alignment"), &UPRIGHT, fields[i].vertical_alignment, own) {
                                                    fields[i].vertical_alignment = v;
                                                    change = Some(json!({"fields": fields}));
                                                }
                                            });
                                            ui.end_row();
                                            let l = ui.label(t("Orientation")).on_hover_text(t(
                                                "Vertical turns this column's cell text on its side. Use schedule setting follows the Cells orientation in Appearance.",
                                            ));
                                            let current = match fields[i].cell_orientation {
                                                None => "Use schedule setting",
                                                Some(schedule::HeadingOrientation::Horizontal) => "Horizontal",
                                                Some(schedule::HeadingOrientation::Vertical) => "Vertical",
                                            };
                                            let c = ComboBox::from_id_salt(("schedule-cell-orientation", i))
                                                .selected_text(if fields[i].cell_orientation.is_some() { t(current).to_string() } else { of_schedule(t(match sc.appearance.cell.orientation.unwrap_or_default() { schedule::HeadingOrientation::Horizontal => "Horizontal", schedule::HeadingOrientation::Vertical => "Vertical" })) })
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    for (value, label) in [
                                                        (None, "Use schedule setting"),
                                                        (Some(schedule::HeadingOrientation::Horizontal), "Horizontal"),
                                                        (Some(schedule::HeadingOrientation::Vertical), "Vertical"),
                                                    ] {
                                                        if ui.selectable_label(fields[i].cell_orientation == value, t(label)).clicked()
                                                            && fields[i].cell_orientation != value
                                                        {
                                                            fields[i].cell_orientation = value;
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
                                            let l = ui.label(t("Text Type")).on_hover_text(t(
                                                "The text type this column's cells and totals alone are lettered in. Use schedule text type follows the Cells zone Text Type in Appearance, then the schedule's Default Text Type.",
                                            ));
                                            let current = cell_tt.as_deref().map_or_else(
                                                || of_schedule(sc.appearance.cell.text_type.as_deref().or(sc.text_type.as_deref()).map_or_else(|| t("Built-in lettering"), |n| t(n))),
                                                |n| t(n).to_string(),
                                            );
                                            let c = ComboBox::from_id_salt(("schedule-field-cell-text-type", i))
                                                .selected_text(current)
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(cell_tt.is_none(), t("Use schedule text type"))
                                                        .clicked()
                                                        && cell_tt.is_some()
                                                    {
                                                        let old = fields[i].text_type.take();
                                                        if fields[i].heading_text_type.is_none() {
                                                            fields[i].heading_text_type = old;
                                                        }
                                                        fields[i].cell_text_type = None;
                                                        change = Some(json!({"fields": fields}));
                                                    }
                                                    for name in model.text_types.keys() {
                                                        if ui
                                                            .selectable_label(cell_tt.as_deref() == Some(name.as_str()), name)
                                                            .clicked()
                                                            && cell_tt.as_deref() != Some(name.as_str())
                                                        {
                                                            let old = fields[i].text_type.take();
                                                            if fields[i].heading_text_type.is_none() {
                                                                fields[i].heading_text_type = old;
                                                            }
                                                            fields[i].cell_text_type = Some(name.clone());
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
                                            let l = ui.label(t("Case")).on_hover_text(t(
                                                "Letters this column's cells as typed, in capitals or in lowercase on the sheet. Use schedule setting follows Cells > Case in Appearance.",
                                            ));
                                            let current = match fields[i].cell_case {
                                                None => "Use schedule setting",
                                                Some(schedule::TextCase::AsTyped) => "As typed",
                                                Some(schedule::TextCase::Upper) => "Uppercase",
                                                Some(schedule::TextCase::Lower) => "Lowercase",
                                            };
                                            let c = ComboBox::from_id_salt(("schedule-field-cell-case", i))
                                                .selected_text(if fields[i].cell_case.is_some() { t(current).to_string() } else { of_schedule(t(match sc.appearance.cell.case.unwrap_or_default() { schedule::TextCase::AsTyped => "As typed", schedule::TextCase::Upper => "Uppercase", schedule::TextCase::Lower => "Lowercase" })) })
                                                .width(176.0)
                                                .show_ui(ui, |ui| {
                                                    for (value, label) in [
                                                        (None, "Use schedule setting"),
                                                        (Some(schedule::TextCase::AsTyped), "As typed"),
                                                        (Some(schedule::TextCase::Upper), "Uppercase"),
                                                        (Some(schedule::TextCase::Lower), "Lowercase"),
                                                    ] {
                                                        if ui.selectable_label(fields[i].cell_case == value, t(label)).clicked()
                                                            && fields[i].cell_case != value
                                                        {
                                                            fields[i].cell_case = value;
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();
                                            let l = ui.label(t("Prefix")).on_hover_text(t(
                                                "Text put before each non-empty cell of this field, whatever it holds (text, numbers, yes/no); total rows included.",
                                            ));
                                            let current = fields[i].prefix.clone().unwrap_or_default();
                                            if let Some(typed) = self.field(ui, key, &format!("field-prefix.{i}"), current, l.id, "") {
                                                fields[i].prefix = (!typed.is_empty()).then_some(typed);
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();

                                            let l = ui.label(t("Suffix")).on_hover_text(t(
                                                "Text put after each non-empty cell of this field, whatever it holds (text, numbers, yes/no); total rows included.",
                                            ));
                                            let current = fields[i].suffix.clone().unwrap_or_default();
                                            if let Some(typed) = self.field(ui, key, &format!("field-suffix.{i}"), current, l.id, "") {
                                                fields[i].suffix = (!typed.is_empty()).then_some(typed);
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();
});
                                    });
                                });
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(half);
                                        crate::schedwindow::section(ui, t(msg!("Column")));
Grid::new("schedule-field-column").num_columns(2).spacing(vec2(10.0, 6.0)).min_col_width(96.0).show(ui, |ui| {
                                            let l = ui.label(t(msg!("Column width")));
                                            if let Some(width) =
                                                opt_paper(self, ui, key, &format!("format-width.{i}"), fields[i].width_mm, l.id, "auto", model.units)
                                            {
                                                fields[i].width_mm = width;
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();

                                            if field_border_style(
                                                ui,
                                                &model,
                                                &mut fields[i],
                                                i,
                                                0,
                                                "Heading Border Line Style",
                                                "A line style of the project draws this column's heading borders (its top, left, right and the line under the heading): its pen, colour and dash pattern. Use table lines keeps the table rules.",
                                            ) {
                                                change = Some(json!({"fields": fields}));
                                            }
                                            if field_border_style(
                                                ui,
                                                &model,
                                                &mut fields[i],
                                                i,
                                                1,
                                                "Cells Border Line Style",
                                                "A line style of the project draws this column's cell borders (its left and right, the line under the heading, between rows and at the bottom, totals included): its pen, colour and dash pattern. Use table lines keeps the table rules.",
                                            ) {
                                                change = Some(json!({"fields": fields}));
                                            }

                                            let l = ui.label(t("Border Width (mm)")).on_hover_text(t(
                                                "Opaque width on paper overriding the line style's pen (or the table rules without one) for this column's own cell borders only.",
                                            ));
                                            if let Some(width) = opt_number(
                                                self,
                                                ui,
                                                key,
                                                &format!("format-border-width.{i}"),
                                                fields[i].border_weight_mm,
                                                l.id,
                                                "auto",
                                            ) {
                                                fields[i].border_weight_mm = width;
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();

                                            let l = ui.label(t("Hidden field"));
                                            let mut hidden = fields[i].hidden;
                                            let r = ui.checkbox(&mut hidden, "");
                                            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, hidden, t("Hidden field")));
                                            if r.labelled_by(l.id).changed() {
                                                fields[i].hidden = hidden;
                                                change = Some(json!({"fields": fields}));
                                            }
                                            ui.end_row();
});
                                    });
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.set_width(half);
                                        crate::schedwindow::section(ui, t(msg!("Values")));
Grid::new("schedule-field-values").num_columns(2).spacing(vec2(10.0, 6.0)).min_col_width(96.0).show(ui, |ui| {
                                            let l = ui
                                                .label(t("Calculation"))
                                                .on_hover_text(t(
                                                    "No calculation shows each row's value. Calculate totals sums this numeric field over each group and in the totals row. Calculate middle shows the arithmetic mean (average) there instead.",
                                                ));
                                            ui.add_enabled_ui(numeric, |ui| {
                                                if schedfields::calculation(ui, i, &mut fields[i], l.id) {
                                                    change = Some(json!({"fields": fields}));
                                                }
                                            });
                                            ui.end_row();
                                            if schedfields::shown_as(ui, i, &mut fields[i], kind) {
                                                change = Some(json!({"fields": fields}));
                                            }

                                            let l = ui.label(t("Multiple values indication")).on_hover_text(t(
                                                "What a grouped row shows when its cells hold different values. It affects grouped schedules only: when Itemize every instance is on in Sorting/Grouping, every row is one element.",
                                            ));
                                            let mode = match &fields[i].varies {
                                                None => 0,
                                                Some(schedule::Varies::Varies) => 1,
                                                Some(schedule::Varies::Custom(_)) => 2,
                                            };
                                            let mode_label = match mode {
                                                0 => "Use project settings",
                                                1 => "Display as <varies>",
                                                _ => "Display custom text",
                                            };
                                            let c = ComboBox::from_id_salt(("schedule-varies", i))
                                                .selected_text(t(mode_label))
                                                .width(150.0)
                                                .show_ui(ui, |ui| {
                                                    for (m, label) in [
                                                        (0, "Use project settings"),
                                                        (1, "Display as <varies>"),
                                                        (2, "Display custom text"),
                                                    ] {
                                                        if ui.selectable_label(mode == m, t(label)).clicked() && m != mode {
                                                            fields[i].varies = match m {
                                                                0 => None,
                                                                1 => Some(schedule::Varies::Varies),
                                                                _ => Some(schedule::Varies::Custom(match &fields[i].varies {
                                                                    Some(schedule::Varies::Custom(text)) => text.clone(),
                                                                    _ => String::new(),
                                                                })),
                                                            };
                                                            change = Some(json!({"fields": fields}));
                                                        }
                                                    }
                                                });
                                            c.response.labelled_by(l.id);
                                            ui.end_row();

                                            if let Some(schedule::Varies::Custom(text)) = fields[i].varies.clone() {
                                                let l = ui.label(t("Custom text")).on_hover_text(t(
                                                    "Text shown in grouped cells whose values differ, when Display custom text is chosen.",
                                                ));
                                                if let Some(typed) = self.field(ui, key, &format!("varies.{i}"), text, l.id, "") {
                                                    fields[i].varies = Some(schedule::Varies::Custom(typed));
                                                    change = Some(json!({"fields": fields}));
                                                }
                                                ui.end_row();
                                            }

                                            ui.label("");
                                            ui.add_enabled_ui(numeric, |ui| {
                                                if ui.button(t("Field formatting…")).clicked() {
                                                    d.format_open = !d.format_open;
                                                }
                                            });
                                            ui.end_row();
});
                                    });
                                });
                                    if d.format_open {
                                        ui.add_space(4.0);
                                        Frame::new()
                                            .fill(pal().surface)
                                            .stroke(Stroke::new(1.0, pal().border))
                                            .inner_margin(Margin::same(10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new("↳").color(pal().muted));
                                                    ui.label(RichText::new(t("Field Formatting")).strong());
                                                    ui.label(RichText::new(tf("for {}", &[&fields[i].name])).weak());
                                                });
                                                if numeric {
                                                    let mut fmt = fields[i].format.clone().unwrap_or_default();
                                                    if format_controls(ui, "schedule-cells-format", i, &mut fmt, has_units, imperial_length) {
                                                        fields[i].format = (!fmt.is_empty()).then_some(fmt);
                                                        change = Some(json!({"fields": fields}));
                                                    }
                                                }
                                            });
                                    }
                                crate::schedwindow::section(ui, &tf("Conditional formats for {}", &[&fields[picked].name]));
                                {
                                let picked_name = fields[picked].name.clone();
                                let kind = kind_of(&fields, &picked_name);
                                let mut rules = sc.conditional.clone();
                                let mut edited = false;
                                let mut gone = None;
                                for (ri, r) in rules.iter_mut().enumerate() {
                                    if r.field != picked_name {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        let l = ui.label(t("When"));
                                        let current = OPS.iter().find(|(op, _)| *op == r.op).map_or("", |(_, name)| *name);
                                        let c = ComboBox::from_id_salt(("cond-op", ri)).selected_text(t(current)).width(140.0).show_ui(
                                            ui,
                                            |ui| {
                                                for (op, label) in ops(kind) {
                                                    if ui.selectable_label(r.op == op, t(label)).clicked() && r.op != op {
                                                        let mut f = Filter { op, ..as_filter(r) };
                                                        schedfields::fit(&mut f, kind);
                                                        (r.op, r.value, r.to) = (op, f.value, f.to);
                                                        edited = true;
                                                    }
                                                }
                                            },
                                        );
                                        c.response.labelled_by(l.id);
                                        let l = ui.label(t("Value"));
                                        let several = matches!(r.op, Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf);
                                        if several {
                                            let mut f = as_filter(r);
                                            if self.filter_list(ui, key, 1000 + ri, &mut f, kind, units, l.id) {
                                                r.value = f.value;
                                                edited = true;
                                            }
                                        }
                                        let current = match (&r.value, r.value.as_f64()) {
                                            (Value::Null, _) => String::new(),
                                            (Value::String(s), _) => s.clone(),
                                            (_, Some(x)) if kind == schedule::Kind::Power => measured(units.power(x), false),
                                            (_, Some(x)) if kind == schedule::Kind::Airflow => measured(units.airflow(x), false),
                                            (v, _) => v.to_string(),
                                        };
                                        if !several
                                            && let Some(typed) = self.field(ui, key, &format!("cond-value.{ri}"), current, l.id, "")
                                            && let Ok(v) = filter_value(kind, &typed, units)
                                        {
                                            r.value = v;
                                            edited = true;
                                        }
                                        ui.label(t("Text"));
                                        let mut text_color = r.text_color;
                                        if opt_color(ui, &mut text_color, [0, 0, 0]) {
                                            r.text_color = text_color;
                                            edited = true;
                                        }
                                        ui.label(t("Fill"));
                                        let mut background = r.background;
                                        if opt_color(ui, &mut background, [255, 255, 255]) {
                                            r.background = background;
                                            edited = true;
                                        }
                                        if ui.checkbox(&mut r.bold, t("Bold")).changed() {
                                            edited = true;
                                        }
                                        if ui.checkbox(&mut r.row, t(msg!("Whole row"))).changed() {
                                            edited = true;
                                        }
                                        if crate::schedwindow::cross(ui, t("Remove")).clicked() {
                                            gone = Some(ri);
                                        }
                                    });
                                }
                                if let Some(ri) = gone {
                                    rules.remove(ri);
                                    edited = true;
                                }
                                if ui.button(t("Add Rule")).clicked() {
                                    rules.push(schedule::ConditionalFormat {
                                        field: picked_name.clone(),
                                        op: Op::Greater,
                                        value: json!(0),
                                        background: Some([255, 235, 150]),
                                        ..Default::default()
                                    });
                                    edited = true;
                                }
                                if edited {
                                    change = Some(json!({"conditional": rules}));
                                }
                                }
                            });
                            });
                        });
                        if drop {
                            d.calculated = None;
                        }
                        if add && let Some((name, kind, formula)) = d.calculated.clone() {
                            let mut with = fields.clone();
                            with.push(Field {
                                name: name.trim().to_string(),
                                formula: Some(formula.trim().to_string()),
                                kind: Some(kind),
                                ..Field::default()
                            });
                            change = Some(json!({"fields": with}));
                        }
                    }
                    1 => {
                        crate::schedwindow::section(ui, t(msg!("Filters")));
                        let mut filters: Vec<Filter> = sc.filters.clone();
                        let mut matching = sc.matching;
                        if self.filter_rows(ui, key, &mut filters, Some(&mut matching), &names, &|n| kind_of(&fields, n), units) {
                            change = Some(json!({"filters": filters, "match": matching}));
                        }
                        crate::schedwindow::section(ui, t(msg!("What it lists")));
                        if let Some(v) = crate::schedscope::scope(ui, &model, &sc) {
                            change = Some(v);
                        }
                        if let Some(v) = self.listed_alone(ui, &sc) {
                            change = Some(v);
                        }
                        if schedule::shows_in_plans(&cat)
                            && let Some(v) = visible_in(ui, key, &model, &cat, sc.visible_in.as_ref())
                        {
                            change = Some(json!({"visible_in": v}));
                        }
                    }
                    2 => {
                        let mut sort: Vec<Sort> = sc.sort.clone();
                        let mut edited = false;
                        crate::schedwindow::section(ui, t(msg!("Sort and group")));
                        {
                            // A sort is two lines: what it sorts by, which way and what its groups say; then the rarer choices.
                            let mut gone = None;
                            for (i, s) in sort.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    let caption = ui.add_sized(vec2(64.0, ui.spacing().interact_size.y), egui::Label::new(t(if i == 0 { msg!("Sort by:") } else { msg!("Then by:") })));
                                    let c = ComboBox::from_id_salt(("sort-field", i)).selected_text(schedfields::named(&s.field)).width(170.0).show_ui(
                                        ui,
                                        |ui| {
                                        for n in &names {
                                            if ui.selectable_label(*n == s.field, schedfields::named(n)).clicked() && *n != s.field {
                                                s.field = n.clone();
                                                edited = true;
                                            }
                                        }
                                        },
                                    );
                                c.response.labelled_by(caption.id);
                                let now = if s.descending { msg!("Descending") } else { msg!("Ascending") };
                                let c = ComboBox::from_id_salt(("sort-way", i)).selected_text(t(now)).width(120.0).show_ui(ui, |ui| {
                                    for (down, label) in [(false, "Ascending"), (true, "Descending")] {
                                        if ui.selectable_label(s.descending == down, t(label)).clicked() && s.descending != down {
                                            s.descending = down;
                                            edited = true;
                                        }
                                    }
                                });
                                c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Order")));
                                    ui.add_space(8.0);
                                    let tip = msg!("A line over the rows that share this value, which says it.");
                                    edited |= ui.checkbox(&mut s.header, t(msg!("Header"))).on_hover_text(t(tip)).changed();
                                    let tip = msg!("A line under them with their totals, of the fields that are totalled.");
                                    edited |= ui.checkbox(&mut s.footer, t(msg!("Footer"))).on_hover_text(t(tip)).changed();
                                    ui.add_enabled_ui(s.header || s.footer, |ui| {
                                        let tip = msg!("How many elements the group has, after its name.");
                                        edited |= ui.checkbox(&mut s.count, t(msg!("Show count"))).on_hover_text(t(tip)).changed();
                                    });
                                    s.count &= s.header || s.footer;
                                    ui.add_space(8.0);
                                    if crate::schedwindow::cross(ui, t("Remove")).clicked() {
                                        gone = Some(i);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.add_space(64.0 + ui.spacing().item_spacing.x);
                                    edited |= self.sort_more(ui, key, i, s);
                                });
                                ui.add_space(6.0);
                            }
                            if let Some(i) = gone {
                                sort.remove(i);
                                edited = true;
                            }
                        }
                        if ui.button(t("Add Sort")).clicked()
                            && let Some(first) = fields.first()
                        {
                            sort.push(Sort { field: first.name.clone(), ..Sort::default() });
                            edited = true;
                        }
                        if edited {
                            change = Some(json!({"sort": sort}));
                        }
                        crate::schedwindow::section(ui, t(msg!("Rows and totals")));
                        ui.horizontal_wrapped(|ui| {
                        let mut every = !sc.grouped;
                        if ui.checkbox(&mut every, t("Itemize every instance")).changed() {
                            change = Some(json!({"grouped": !every}));
                        }
                        let mut grand = !sc.no_grand_total;
                        let r = ui.checkbox(&mut grand, t(msg!("Grand totals")));
                        if r.on_hover_text(t(msg!("The totals of every row, at the end. Fields are totalled in Fields, by their Calculation."))).changed() {
                            change = Some(json!({"grand_total": grand}));
                        }
                        ui.add_enabled_ui(!sc.no_grand_total, |ui| {
                            let mut count = sc.grand_count;
                            let r = ui.checkbox(&mut count, t(msg!("Grand total says how many")));
                            if r.on_hover_text(t(msg!("How many elements the schedule lists, after the word for the total."))).changed() {
                                change = Some(json!({"grand_count": count}));
                            }
                        });
                        let mut shown = sc.calculate == schedule::Calculate::Shown;
                        let r = ui.checkbox(&mut shown, t("Calculate with the numbers shown"));
                        if r.on_hover_text(t("Totals and formulas take each number as its column shows it, so they can be checked by hand.")).changed() {
                            change = Some(json!({"calculate": if shown { "shown" } else { "exact" }}));
                        }
                        if sc.category() == "window" {
                            let mut units = sc.by_unit;
                            if ui.checkbox(&mut units, t("One Row for Joined Windows")).on_hover_text(t("Windows joined into one are one row")).changed() {
                                change = Some(json!({"by_unit": units}));
                            }
                        }
                        });
                    }
                    _ => {
                        let mut app = sc.appearance.clone();
                        let mut app_edited = false;
                        let mut apply_style: Option<String> = None;
                        let mut save_style: Option<String> = None;
                        let mut titles_change: Option<Value> = None;
                        let mut text_type_change: Option<Value> = None;
                        let mut border_line_style_change: Option<Option<String>> = None;
                        let mut border_width_change: Option<Option<f64>> = None;
                        let mut reset_tab: Option<usize> = None;
                        let mut reset_zone: Option<usize> = None;
                        let mut totals_fields_changed = false;
                        let mut total_label_change: Option<Option<String>> = None;
                        // One piece of the page: 0 the named styles and the title's lines, 1 the lettering of each zone,
                        // 2 the table's sizes, 3 its lines. Each but the first ends with the button that resets it.
                        let mut piece = |ui: &mut Ui, piece: usize| {
                            d.appearance_tab = piece.saturating_sub(1);
                            ui.push_id(("schedule-appearance-part", piece), |ui| {
                        match d.appearance_tab {
                            0 => {
                                if piece == 0 {
                                ui.horizontal(|ui| {
                                    // The style it follows is the one picked, until another is.
                                    if d.style_pick.is_empty()
                                        && let Some(followed) = &sc.style
                                    {
                                        d.style_pick = followed.clone();
                                    }
                                    let current = if d.style_pick.is_empty() { t("(none)").to_string() } else { d.style_pick.clone() };
                                    let l = ui.label(t(msg!("Style")));
                                    let picker = ComboBox::from_id_salt("schedule-style-pick").selected_text(current).width(170.0).show_ui(
                                        ui,
                                        |ui| {
                                            for name in model.schedule_styles.keys() {
                                                ui.selectable_value(&mut d.style_pick, name.clone(), name);
                                            }
                                        },
                                    );
                                    picker.response.labelled_by(l.id);
                                    if ui.add_enabled(!d.style_pick.is_empty(), Button::new(t("Apply style"))).clicked() {
                                        apply_style = Some(d.style_pick.clone());
                                    }
                                    self.schedule_styles(ui, &model, made, &sc, &mut d.style_pick);
                                    let l = ui.label(t("Save as"));
                                    ui.add(TextEdit::singleline(&mut d.style_name).desired_width(140.0)).labelled_by(l.id);
                                    if ui.add_enabled(!d.style_name.trim().is_empty(), Button::new(t("Save style"))).clicked() {
                                        save_style = Some(d.style_name.trim().to_string());
                                    }
                                });
                                if let Some(lines) = crate::schedstyle::lines(ui, &sc) {
                                    titles_change = Some(lines);
                                }
                                if let Some(layout) = crate::schedstyle::layout(ui, &sc) {
                                    titles_change = Some(layout);
                                }
                                } else {
                                ui.horizontal(|ui| {
                                    let default_label = t("Built-in lettering");
                                    let current =
                                        sc.text_type.as_deref().map_or_else(|| default_label.to_string(), |n| t(n).to_string());
                                    let l = ui.label(t("Default Text Type")).on_hover_text(t(
                                        "The text type every column is lettered in unless the field sets its own Text Type in Fields.",
                                    ));
                                    let c = ComboBox::from_id_salt("schedule-default-text-type")
                                        .selected_text(current)
                                        .width(220.0)
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_label(sc.text_type.is_none(), default_label).clicked()
                                                && sc.text_type.is_some()
                                            {
                                                text_type_change = Some(Value::Null);
                                            }
                                            for name in model.text_types.keys() {
                                                if ui
                                                    .selectable_label(sc.text_type.as_deref() == Some(name.as_str()), name)
                                                    .clicked()
                                                    && sc.text_type.as_deref() != Some(name.as_str())
                                                {
                                                    text_type_change = Some(json!(name));
                                                }
                                            }
                                        });
                                    c.response.labelled_by(l.id);
                                });
                                ui.add_space(6.0);
                                // Every zone at once, a row each: none is behind a tab.
                                Grid::new("schedule-zones").num_columns(8).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                                    ui.label("");
                                    for (head, tip) in [
                                        ("Orientation", "Horizontal writes the text across; Vertical turns it a quarter turn counter-clockwise, reading bottom to top."),
                                        ("Alignment", ""),
                                        ("Vertical alignment", ""),
                                        ("Text Type", "The project text type this zone is lettered in: its font, size, bold/italic/underline, width factor and colour."),
                                        ("Case", "Letters this zone as typed, in capitals or in lowercase. It applies to the sheet and PDF; a unit symbol keeps the project's own lettering."),
                                        ("Background", ""),
                                    ] {
                                        let l = ui.label(RichText::new(t(head)).weak());
                                        if !tip.is_empty() {
                                            l.on_hover_text(t(tip));
                                        }
                                    }
                                    ui.end_row();
                                    for z in 0..4usize {
                                        let zone = schedule_zone(z);
                                        let name = t(["Title", "Heading", "Cells", "Totals"][z]);
                                        let legacy_orientation = if zone == schedule::Zone::Heading { app.heading_orientation } else { None };
                                        let legacy_title_alignment = if zone == schedule::Zone::Title { app.title_alignment } else { None };
                                        let legacy_vertical = if zone == schedule::Zone::Cell { app.vertical_alignment } else { None };
                                        let legacy_case = if zone == schedule::Zone::Heading { app.heading_case } else { None };
                                        let style = app.zone_mut(zone);
                                        let l = ui.label(RichText::new(name).strong());
                                        if zone == schedule::Zone::Total {
                                            l.on_hover_text(t("The Totals style formats the totals row, which appears only when a field has Calculation set to Calculate totals."));
                                        }
                                        let turned = style.orientation.or(legacy_orientation).unwrap_or_default();
                                        let turns = [(schedule::HeadingOrientation::Horizontal, "Horizontal"), (schedule::HeadingOrientation::Vertical, "Vertical")];
                                        let current = turns.iter().find(|(v, _)| *v == turned).map_or("Horizontal", |(_, n)| n);
                                        let c = ComboBox::from_id_salt(("schedule-zone-orientation", z)).selected_text(t(current)).width(110.0).show_ui(ui, |ui| {
                                            for (value, label) in turns {
                                                if ui.selectable_label(turned == value, t(label)).clicked() && style.orientation != Some(value) {
                                                    style.orientation = Some(value);
                                                    app_edited = true;
                                                }
                                            }
                                        });
                                        let said = format!("{name}: {}", t("Orientation"));
                                        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, said.as_str()));
                                        let default_align = if zone == schedule::Zone::Title { schedule::Alignment::Center } else { schedule::Alignment::Left };
                                        let across = style.alignment.or(legacy_title_alignment).unwrap_or(default_align);
                                        if let Some(v) = crate::schedwindow::choices(ui, &format!("{name}: {}", t("Alignment")), &ACROSS, Some(across), default_align) {
                                            style.alignment = v;
                                            app_edited = true;
                                        }
                                        let upright = style.vertical_alignment.or(legacy_vertical).unwrap_or_default();
                                        if let Some(v) = crate::schedwindow::choices(ui, &format!("{name}: {}", t("Vertical alignment")), &UPRIGHT, Some(upright), Default::default()) {
                                            style.vertical_alignment = v;
                                            app_edited = true;
                                        }
                                        let current = style.text_type.as_deref().map_or_else(|| t("Use schedule text type").to_string(), |n| t(n).to_string());
                                        let c = ComboBox::from_id_salt(("schedule-zone-text-type", z)).selected_text(current).width(180.0).show_ui(ui, |ui| {
                                            if ui.selectable_label(style.text_type.is_none(), t("Use schedule text type")).clicked() && style.text_type.is_some() {
                                                style.text_type = None;
                                                app_edited = true;
                                            }
                                            for text in model.text_types.keys() {
                                                if ui.selectable_label(style.text_type.as_deref() == Some(text.as_str()), text).clicked()
                                                    && style.text_type.as_deref() != Some(text.as_str())
                                                {
                                                    style.text_type = Some(text.clone());
                                                    app_edited = true;
                                                }
                                            }
                                        });
                                        let said = format!("{name}: {}", t("Text Type"));
                                        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, said.as_str()));
                                        let cased = style.case.or(legacy_case).unwrap_or_default();
                                        let cases = [(schedule::TextCase::AsTyped, "As typed"), (schedule::TextCase::Upper, "Uppercase"), (schedule::TextCase::Lower, "Lowercase")];
                                        let current = cases.iter().find(|(v, _)| *v == cased).map_or("As typed", |(_, n)| n);
                                        let c = ComboBox::from_id_salt(("schedule-zone-case", z)).selected_text(t(current)).width(110.0).show_ui(ui, |ui| {
                                            for (value, label) in cases {
                                                if ui.selectable_label(cased == value, t(label)).clicked() && style.case != Some(value) {
                                                    style.case = Some(value);
                                                    app_edited = true;
                                                }
                                            }
                                        });
                                        let said = format!("{name}: {}", t("Case"));
                                        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, said.as_str()));
                                        let mut background = style.background;
                                        if opt_color(ui, &mut background, [255, 255, 255]) {
                                            style.background = background;
                                            app_edited = true;
                                        }
                                        if ui
                                            .button(t("Reset"))
                                            .on_hover_text(t(msg!("Resets this zone only: its text type, orientation, alignment, vertical alignment, case and background, and what it alone has below (Show title, Wrap text, the stripes).")))
                                            .clicked()
                                        {
                                            reset_tab = Some(0);
                                            reset_zone = Some(z);
                                        }
                                        ui.end_row();
                                    }
                                });
                                ui.add_space(6.0);
                                // What one zone alone has: the title shown or not, the cells' wrapping and stripes, the totals' wording.
                                ui.horizontal_top(|ui| {
                                    for z in [0usize, 2, 3] {
                                        let zone = schedule_zone(z);
                                        ui.vertical(|ui| {
                                            if z < 3 {
                                                ui.set_width(if z == 0 { 110.0 } else { 300.0 });
                                            }
                                match zone {
                                    schedule::Zone::Title => {
                                        let mut show_title = app.title_visible.unwrap_or(true);
                                        if ui.checkbox(&mut show_title, t("Show title")).changed() {
                                            app.title_visible = Some(show_title);
                                            app_edited = true;
                                        }
                                    }
                                    schedule::Zone::Heading => {}
                                    schedule::Zone::Cell => {
                                        ui.horizontal(|ui| {
                                            let mut wrap = app.wrap.unwrap_or(false);
                                            if ui.checkbox(&mut wrap, t("Wrap text")).changed() {
                                                app.wrap = Some(wrap);
                                                app_edited = true;
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(t("Row stripe"));
                                            let mut stripe = app.stripe;
                                            if opt_color(ui, &mut stripe, [235, 235, 235]) {
                                                app.stripe = stripe;
                                                app_edited = true;
                                            }
                                            ui.label(t(msg!("and the rows between")));
                                            let mut other = app.stripe_other;
                                            if opt_color(ui, &mut other, [250, 250, 250]) {
                                                app.stripe_other = other;
                                                app_edited = true;
                                            }
                                        });
                                    }
                                    schedule::Zone::Total => {
                                        ui.add_space(8.0);
                                        ui.label(RichText::new(t("Totals formatting")).strong());
                                        let total_fields: Vec<usize> = fields
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, f)| f.total || f.middle)
                                            .map(|(i, _)| i)
                                            .collect();
                                        if total_fields.is_empty() {
                                            ui.label(
                                                RichText::new(t(
                                                    "The totals row appears when a field's Calculation is Calculate totals or Calculate middle (Fields).",
                                                ))
                                                .weak(),
                                            );
                                        } else {
                                            Grid::new("schedule-total-label")
                                                .num_columns(2)
                                                .spacing(vec2(12.0, 6.0))
                                                .min_col_width(140.0)
                                                .max_col_width(230.0)
                                                .show(ui, |ui| {
                                                    let total_tip = t(
                                                        "Words the first empty cell of the totals row. The row appears because a field's Calculation is set to Calculate totals.",
                                                    );
                                                    let l = ui.label(t("Total label")).on_hover_text(total_tip);
                                                    let current = sc.total_label.clone().unwrap_or_default();
                                                    if let Some(typed) = self.field(ui, key, "total_label", current, l.id, "") {
                                                        let trimmed = typed.trim();
                                                        total_label_change =
                                                            Some((!trimmed.is_empty()).then_some(trimmed.to_string()));
                                                    }
                                                    ui.end_row();
                                                });
                                            let picked = d
                                                .total_field
                                                .filter(|i| total_fields.contains(i))
                                                .or_else(|| total_fields.first().copied())
                                                .unwrap_or(0);
                                            d.total_field = Some(picked);
                                            ui.horizontal(|ui| {
                                                ui.label(t("Field"));
                                                let current = t(&fields[picked].name).to_string();
                                                ComboBox::from_id_salt("schedule-total-field")
                                                    .selected_text(current)
                                                    .width(200.0)
                                                    .show_ui(ui, |ui| {
                                                        for &j in &total_fields {
                                                            if ui
                                                                .selectable_label(picked == j, t(&fields[j].name))
                                                                .clicked()
                                                                && picked != j
                                                            {
                                                                d.total_field = Some(j);
                                                            }
                                                        }
                                                    });
                                            });
                                            let kind = kind_of(&fields, &fields[picked].name);
                                            let numeric = kind.numeric();
                                            let has_units =
                                                kind.has_units();
                                            let imperial_length = kind == schedule::Kind::Length && model.units.imperial();
                                            if numeric {
                                                let mut sep = fields[picked].total_format.is_some();
                                                if ui
                                                    .checkbox(&mut sep, t("Separate format for totals"))
                                                    .on_hover_text(t(
                                                        "When on, the totals/middle row uses its own format instead of the cells' format. The row is shown when Calculation is Calculate totals or Calculate middle.",
                                                    ))
                                                    .changed()
                                                {
                                                    fields[picked].total_format = if sep {
                                                        Some(fields[picked].format.clone().unwrap_or_default())
                                                    } else {
                                                        None
                                                    };
                                                    totals_fields_changed = true;
                                                }
                                                if let Some(mut fmt) = fields[picked].total_format.clone()
                                                    && format_controls(ui, "schedule-total-format", picked, &mut fmt, has_units, imperial_length)
                                                {
                                                    fields[picked].total_format = (!fmt.is_empty()).then_some(fmt);
                                                    totals_fields_changed = true;
                                                }
                                            } else {
                                                ui.label(
                                                    RichText::new(t("Only number, length, area and volume fields calculate totals.")).weak(),
                                                );
                                            }
                                        }
                                    }
                                }
                                        });
                                        ui.add_space(12.0);
                                    }
                                });
                                }
                            }
                            1 => {
                                Grid::new("schedule-appearance-table")
                                    .num_columns(2)
                                    .spacing(vec2(12.0, 6.0))
                                    .min_col_width(140.0)
                                    .max_col_width(230.0)
                                    .show(ui, |ui| {
                                        for (label, key_name, value, hint) in [
                                            (msg!("Title height"), "title-height", &mut app.title_height_mm, "auto"),
                                            (msg!("Heading height"), "heading-height", &mut app.heading_height_mm, "auto"),
                                            (msg!("Row height"), "row-height", &mut app.row_height_mm, "auto"),
                                            (msg!("Total height"), "total-height", &mut app.total_height_mm, "auto"),
                                            (msg!("Cell padding"), "cell-padding", &mut app.cell_padding_mm, "auto"),
                                        ] {
                                            let l = ui.label(t(label));
                                            if let Some(v) =
                                                opt_paper(self, ui, key, &format!("appearance-{key_name}"), *value, l.id, hint, model.units)
                                            {
                                                *value = v;
                                                app_edited = true;
                                            }
                                            ui.end_row();
                                        }
                                    });
                            }
                            _ => {
                                Grid::new("schedule-lines-defaults")
                                    .num_columns(2)
                                    .spacing(vec2(12.0, 6.0))
                                    .min_col_width(140.0)
                                    .max_col_width(230.0)
                                    .show(ui, |ui| {
                                        let current = sc
                                            .border_line_style
                                            .as_deref()
                                            .map_or_else(|| t("Standard rule pens").to_string(), |n| t(n).to_string());
                                        let l = ui.label(t("Border Line Style")).on_hover_text(t(
                                            "The line style (pen, colour and dash pattern) every table line draws in when it has no style of its own. Each line can set its own Line Style below.",
                                        ));
                                        let c = ComboBox::from_id_salt("schedule-border-line-style")
                                            .selected_text(current)
                                            .width(220.0)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(sc.border_line_style.is_none(), t("Standard rule pens"))
                                                    .clicked()
                                                    && sc.border_line_style.is_some()
                                                {
                                                    border_line_style_change = Some(None);
                                                }
                                                for name in model.line_styles.keys() {
                                                    if ui
                                                        .selectable_label(
                                                            sc.border_line_style.as_deref() == Some(name.as_str()),
                                                            t(name),
                                                        )
                                                        .clicked()
                                                        && sc.border_line_style.as_deref() != Some(name.as_str())
                                                    {
                                                        border_line_style_change = Some(Some(name.clone()));
                                                    }
                                                }
                                            });
                                        c.response.labelled_by(l.id);
                                        ui.end_row();

                                        let l = ui.label(t("Border Width")).on_hover_text(t(
                                            "The width on paper every table line draws at when it has no width of its own. Each line can set its own width below.",
                                        ));
                                        let current = sc.border_weight_mm.map_or_else(String::new, |w| format!("{w}"));
                                        if let Some(typed) = self.field(ui, key, "border_weight_mm", current, l.id, "mm") {
                                            let trimmed = typed.trim();
                                            if trimmed.is_empty() {
                                                border_width_change = Some(None);
                                            } else if let Ok(w) = trimmed.parse::<f64>() {
                                                border_width_change = Some(Some(w));
                                            }
                                        }
                                        ui.end_row();
                                    });
                                ui.add_space(6.0);
                                // Every line at once, a row each: its style, its weight and whether it is drawn.
                                Grid::new("schedule-rules").num_columns(4).spacing(vec2(12.0, 6.0)).min_col_width(64.0).show(ui, |ui| {
                                    ui.label("");
                                    ui.label(RichText::new(t("Line Style")).weak()).on_hover_text(t(
                                        "A line style of the project draws this rule in: its pen, colour and dash pattern. Use all-lines style follows the Border Line Style above.",
                                    ));
                                    ui.label(RichText::new(t("Weight (mm)")).weak());
                                    ui.label(RichText::new(t(msg!("Drawn"))).weak());
                                    ui.end_row();
                                    for (r, label, tip) in [
                                        (
                                            0,
                                            "Frame",
                                            "The border around the heading, cells and totals below the title. Its bottom, left and right lines can be switched on or off below; its top line is the Title's bottom line.",
                                        ),
                                        (
                                            1,
                                            "Title",
                                            "The line under the title. Its top, left and right border lines can be switched off below.",
                                        ),
                                        (2, "Header", "The line under the column headings."),
                                        (3, "Rows", "The lines between body rows."),
                                        (4, "Columns", "The lines between columns."),
                                        (
                                            5,
                                            "Totals",
                                            "The line above the totals row. It appears only when a field has Calculation set to Calculate totals.",
                                        ),
                                    ] {
                                        let l = ui.label(t(label)).on_hover_text(t(tip));
                                        let rule = schedule_rule(&mut app.rules, r);
                                        let current = rule
                                            .line_style
                                            .as_deref()
                                            .map_or_else(|| t("Use all-lines style").to_string(), |n| t(n).to_string());
                                        let c = ComboBox::from_id_salt(("schedule-rule-line-style", r)).selected_text(current).width(170.0).show_ui(ui, |ui| {
                                            if ui.selectable_label(rule.line_style.is_none(), t("Use all-lines style")).clicked() && rule.line_style.is_some() {
                                                rule.line_style = None;
                                                app_edited = true;
                                            }
                                            for name in model.line_styles.keys() {
                                                if ui.selectable_label(rule.line_style.as_deref() == Some(name.as_str()), t(name)).clicked()
                                                    && rule.line_style.as_deref() != Some(name.as_str())
                                                {
                                                    rule.line_style = Some(name.clone());
                                                    app_edited = true;
                                                }
                                            }
                                        });
                                        let said = format!("{}: {}", t(label), t("Line Style"));
                                        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, said.as_str()));
                                        if let Some(w) = opt_number(self, ui, key, &format!("rule-weight.{r}"), rule.weight_mm, l.id, "auto") {
                                            rule.weight_mm = w;
                                            app_edited = true;
                                        }
                                        ui.horizontal(|ui| match r {
                                            0 => {
                                                let base = app.rules.frame.shown(true);
                                                let mut bottom = app.rules.frame_edges.bottom_shown(base);
                                                if ui.checkbox(&mut bottom, t("Bottom line")).changed() {
                                                    app.rules.frame_edges.bottom = Some(bottom);
                                                    app_edited = true;
                                                }
                                                let mut left = app.rules.frame_edges.left_shown(base);
                                                if ui.checkbox(&mut left, t("Left line")).changed() {
                                                    app.rules.frame_edges.left = Some(left);
                                                    app_edited = true;
                                                }
                                                let mut right = app.rules.frame_edges.right_shown(base);
                                                if ui.checkbox(&mut right, t("Right line")).changed() {
                                                    app.rules.frame_edges.right = Some(right);
                                                    app_edited = true;
                                                }
                                            }
                                            1 => {
                                                let mut top = app.rules.title_edges.top_shown();
                                                if ui.checkbox(&mut top, t("Top line")).changed() {
                                                    app.rules.title_edges.top = Some(top);
                                                    app_edited = true;
                                                }
                                                let mut bottom = app.rules.title.shown(true);
                                                if ui.checkbox(&mut bottom, t("Bottom line")).changed() {
                                                    app.rules.title.visible = Some(bottom);
                                                    app_edited = true;
                                                }
                                                let mut left = app.rules.title_edges.left_shown();
                                                if ui.checkbox(&mut left, t("Left line")).changed() {
                                                    app.rules.title_edges.left = Some(left);
                                                    app_edited = true;
                                                }
                                                let mut right = app.rules.title_edges.right_shown();
                                                if ui.checkbox(&mut right, t("Right line")).changed() {
                                                    app.rules.title_edges.right = Some(right);
                                                    app_edited = true;
                                                }
                                            }
                                            _ => {
                                                let rule = schedule_rule(&mut app.rules, r);
                                                let mut visible = rule.shown(true);
                                                if ui.checkbox(&mut visible, t("Visible")).changed() {
                                                    rule.visible = Some(visible);
                                                    app_edited = true;
                                                }
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                            }
                        }
                        if piece > 1 {
                        let (reset_label, reset_tip) = match d.appearance_tab {
                            1 => ("Reset Table", "Resets the four row heights and cell padding."),
                            _ => (
                                "Reset Lines",
                                "Resets all line rules, the frame and title border lines and the fallback border line style and width.",
                            ),
                        };
                        if ui.button(t(reset_label)).on_hover_text(t(reset_tip)).clicked() {
                            reset_tab = Some(d.appearance_tab);
                        }
                        }
                            });
                        };
                        crate::schedwindow::section(ui, t("Styles"));
                        piece(ui, 0);
                        crate::schedwindow::section(ui, t(msg!("Text")));
                        piece(ui, 1);
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(290.0);
                                crate::schedwindow::section(ui, t("Table"));
                                piece(ui, 2);
                                if let Some(zero) = crate::schedwindow::suppress_zero(ui, sc.suppress_zero) {
                                    change = Some(json!({"suppress_zero": zero}));
                                }
                            });
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                crate::schedwindow::section(ui, t("Lines"));
                                piece(ui, 3);
                            });
                        });
                        if let Some(z) = reset_zone {
                            d.zone = z;
                        }
                        let mut payload = serde_json::Map::new();
                        match reset_tab {
                            Some(0) => {
                                let mut cleared = app.clone();
                                match schedule_zone(d.zone) {
                                    schedule::Zone::Title => {
                                        cleared.title = schedule::TextStyle::default();
                                        cleared.title_alignment = None;
                                        cleared.title_visible = None;
                                    }
                                    schedule::Zone::Heading => {
                                        cleared.heading = schedule::TextStyle::default();
                                        cleared.heading_case = None;
                                        cleared.heading_orientation = None;
                                    }
                                    schedule::Zone::Cell => {
                                        cleared.cell = schedule::TextStyle::default();
                                        cleared.vertical_alignment = None;
                                        cleared.wrap = None;
                                        cleared.stripe = None;
                                        cleared.stripe_other = None;
                                    }
                                    schedule::Zone::Total => cleared.total = schedule::TextStyle::default(),
                                }
                                payload.insert("appearance".into(), json!(cleared));
                            }
                            Some(1) => {
                                let mut cleared = app.clone();
                                cleared.title_height_mm = None;
                                cleared.heading_height_mm = None;
                                cleared.row_height_mm = None;
                                cleared.total_height_mm = None;
                                cleared.cell_padding_mm = None;
                                payload.insert("appearance".into(), json!(cleared));
                            }
                            Some(_) => {
                                let mut cleared = app.clone();
                                cleared.rules = schedule::Rules::default();
                                payload.insert("appearance".into(), json!(cleared));
                                payload.insert("border_line_style".into(), Value::Null);
                                payload.insert("border_pen".into(), Value::Null);
                                payload.insert("border_weight_mm".into(), Value::Null);
                            }
                            None => {
                                if app_edited {
                                    payload.insert("appearance".into(), json!(app));
                                }
                                if totals_fields_changed {
                                    payload.insert("fields".into(), json!(fields));
                                }
                                if let Some(label) = total_label_change {
                                    payload.insert("total_label".into(), json!(label));
                                }
                                if let Some(tt) = text_type_change {
                                    payload.insert("text_type".into(), tt);
                                }
                                if let Some(style) = border_line_style_change {
                                    payload.insert("border_line_style".into(), style.map_or(Value::Null, |n| json!(n)));
                                }
                                if let Some(width) = border_width_change {
                                    payload.insert("border_weight_mm".into(), json!(width));
                                }
                                if let Some(name) = apply_style {
                                    payload.insert("style".into(), json!(name));
                                }
                                if let Some(name) = save_style {
                                    payload.insert("save_style".into(), json!(name));
                                }
                            }
                        }
                        if let Some(Value::Object(more)) = titles_change {
                            payload.extend(more);
                        }
                        if !payload.is_empty() {
                            change = Some(Value::Object(payload));
                        }
                    }
                }
                    });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
            });
        });
        if let Some(mut p) = change {
            p["name"] = json!(sc.name);
            let done = self.run("schedule", p).is_some();
            if done {
                // A software window draws only when asked: the frame that saw the click still drew the old model.
                ctx.request_repaint();
                if d.calculated.is_some() && d.tab == 0 {
                    d.calculated = None;
                }
            }
        }
        if !(close || r.should_close()) {
            self.schedule_dialog = Some(d);
        }
    }
}

#[cfg(test)]
mod type_list {
    use super::*;

    #[test]
    fn curtain_walls_go_in_a_section_of_their_own_and_the_rest_keep_their_order() {
        let names: Vec<String> = ["Generic", "Glazed", "Exterior", "Storefront"].map(String::from).to_vec();
        let sections = type_sections(&names, |n| matches!(n, "Glazed" | "Storefront"));
        assert_eq!(
            sections,
            vec![
                (Some("Walls"), vec!["Generic".to_string(), "Exterior".to_string()]),
                (Some("Curtain Walls"), vec!["Glazed".to_string(), "Storefront".to_string()]),
            ]
        );
    }

    #[test]
    fn with_no_curtain_wall_the_list_has_no_headings() {
        let names: Vec<String> = ["Generic", "Exterior"].map(String::from).to_vec();
        assert_eq!(type_sections(&names, |_| false), vec![(None, names.clone())]);
    }

    #[test]
    fn a_wall_type_is_a_curtain_wall_s_when_it_writes_a_pattern() {
        assert!(!is_curtain_json(&json!({"thickness": 200.0})));
        assert!(!is_curtain_json(&json!({"thickness": 200.0, "curtain": null})));
        assert!(is_curtain_json(&json!({"thickness": 200.0, "curtain": {"horizontal": {}}})));
    }
}

#[cfg(test)]
mod roof_angle_tests {
    use super::*;

    #[test]
    fn roof_angle_text_preserves_the_exact_pitch_and_degree_suffix() {
        for pitch in [roof_pitch("6:12").unwrap(), 23.123456789012345, 0.0, 75.0] {
            let displayed = shown(RoofPitch, &json!(pitch), &Format::of(&Model::new("Roof"), true));
            assert_eq!(displayed, format!("{pitch}°"));
            assert_eq!(roof_pitch(&displayed).unwrap().to_bits(), pitch.to_bits());
        }
    }

    #[test]
    fn roof_angles_accept_degrees_ratios_and_percentages_with_the_same_limits() {
        let six_in_twelve = roof_pitch("6:12").unwrap();
        for typed in ["6/12", "50%", "26.56505117707799°", " 26.56505117707799 ° "] {
            assert_eq!(roof_pitch(typed).unwrap().to_bits(), six_in_twelve.to_bits(), "{typed}");
        }
        for typed in ["76°", "-1°", "NaN°", "inf°", "6:12°", "50%°", "0:12", "0%", "400%"] {
            assert_eq!(roof_pitch(typed), None, "{typed}");
        }
        assert_eq!(roof_pitch("0°"), Some(0.0));
    }
}

#[cfg(test)]
mod cumulative_measurement_tests {
    use super::*;

    #[test]
    fn combined_field_sums_cumulative_lengths_areas_volumes_and_weights() {
        let lines = vec![Arc::new(json!({"length": 1500.0})), Arc::new(json!({"length": 2750.0}))];
        assert_eq!(combined_field(&lines, "length", LengthShown), json!(4250.0));

        // Equal values also sum across multi-selection (two 3000 mm walls = 6000 mm total).
        let equal_walls = vec![
            Arc::new(json!({"length": 3000.0, "thickness": 200.0, "area_m2": 9.0, "volume_m3": 1.8})),
            Arc::new(json!({"length": 3000.0, "thickness": 200.0, "area_m2": 9.0, "volume_m3": 1.8})),
        ];
        assert_eq!(combined_field(&equal_walls, "length", LengthShown), json!(6000.0));
        assert_eq!(combined_field(&equal_walls, "area_m2", AreaShown), json!(18.0));
        assert_eq!(combined_field(&equal_walls, "volume_m3", VolumeShown), json!(3.6));
        // Per-element dimensions never sum: shared thickness stays 200.0, differing thickness goes blank.
        assert_eq!(combined_field(&equal_walls, "thickness", LengthShown), json!(200.0));
        let diff_thickness = vec![Arc::new(json!({"thickness": 200.0})), Arc::new(json!({"thickness": 300.0}))];
        assert_eq!(combined_field(&diff_thickness, "thickness", LengthShown), Value::Null);

        // Rooms: Area, Perimeter, Volume sum; if any room lacks a finite value (e.g., unenclosed), stay blank.
        let rooms = vec![
            Arc::new(json!({"area_m2": 12.5, "perimeter_m": 15.0, "rebar_kg": 40.0, "rebar_ratio": 100.0})),
            Arc::new(json!({"area_m2": 18.25, "perimeter_m": 17.5, "rebar_kg": 60.0, "rebar_ratio": 120.0})),
        ];
        assert_eq!(combined_field(&rooms, "area_m2", AreaShown), json!(30.75));
        assert_eq!(combined_field(&rooms, "perimeter_m", MetresShown), json!(32.5));
        assert_eq!(combined_field(&rooms, "rebar_kg", Weight), json!(100.0));
        assert_eq!(combined_field(&rooms, "rebar_ratio", Ratio), Value::Null);

        let mixed_null = vec![Arc::new(json!({"area_m2": 12.5})), Arc::new(json!({"area_m2": null}))];
        assert_eq!(combined_field(&mixed_null, "area_m2", AreaShown), Value::Null);

        // Edge cases: empty, single element, omitted key, non-allowlisted key, Mm2Shown, path_m/curb_m, and overflow.
        assert_eq!(combined_field(&[], "length", LengthShown), Value::Null);
        assert_eq!(combined_field(&lines[..1], "length", LengthShown), json!(1500.0));
        let omitted = vec![Arc::new(json!({"area_m2": 12.5})), Arc::new(json!({}))];
        assert_eq!(combined_field(&omitted, "area_m2", AreaShown), Value::Null);
        let non_allowlisted_metres = vec![Arc::new(json!({"other_m": 1.0})), Arc::new(json!({"other_m": 2.0}))];
        assert_eq!(combined_field(&non_allowlisted_metres, "other_m", MetresShown), Value::Null);
        let openings = vec![
            Arc::new(json!({"values": {"Opening Area": 1_800_000.0}, "path_m": 10.0, "curb_m": 4.0})),
            Arc::new(json!({"values": {"Opening Area": 2_200_000.0}, "path_m": 15.0, "curb_m": 6.0})),
        ];
        assert_eq!(combined_field(&openings, "values.Opening Area", Mm2Shown), json!(4_000_000.0));
        assert_eq!(combined_field(&openings, "path_m", MetresShown), json!(25.0));
        assert_eq!(combined_field(&openings, "curb_m", MetresShown), json!(10.0));
        let overflow = vec![Arc::new(json!({"length": f64::MAX})), Arc::new(json!({"length": f64::MAX}))];
        assert_eq!(combined_field(&overflow, "length", LengthShown), Value::Null);
    }
}

/// A shared nested instance's Properties (T6b): its family, its type and the component it is part of, which it goes with.
fn nested_instance(ui: &mut Ui, model: &bimcraft_core::model::Model, n: &bimcraft_core::nested_elements::NestedElement) {
    ui.label(egui::RichText::new(t("Shared Nested Instance")).strong());
    ui.add_space(4.0);
    let host = match model.elements.get(n.host) {
        Some(Element::Component(c)) => format!("{} : {}", c.family, c.type_name),
        _ => String::new(),
    };
    // Three levels down and deeper: the shared instance it is part of (a knob, of its handle), by family and type.
    let within = match model.nested_parent(n).and_then(|id| model.elements.get(id)) {
        Some(Element::Nested(p)) => Some(format!("{} : {}", p.family, p.type_name)),
        _ => None,
    };
    egui::Grid::new("nested-instance").num_columns(2).striped(true).show(ui, |ui| {
        for (name, value) in [(t("Family"), n.family.as_str()), (t("Type"), n.type_name.as_str()), (t("Host"), host.as_str())] {
            ui.label(name);
            ui.label(value);
            ui.end_row();
        }
        if let Some(within) = &within {
            let l = ui.label(t("Nested in"));
            ui.label(within).labelled_by(l.id);
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.label(egui::RichText::new(t("It goes with its host: move the host, or change the instance in its family.")).weak());
}

/// Whether a read-only measurement row sums across a multi-selection rather than going blank when elements differ.
/// Uses an explicit allowlist of additive lengths, areas, volumes, and weights so per-element dimensions (thickness,
/// width, height, radius, elevation, ratios) are never summed.
fn cumulative(key: &str, kind: Kind) -> bool {
    match kind {
        LengthShown => key == "length",
        MetresShown => matches!(key, "perimeter_m" | "path_m" | "curb_m"),
        AreaShown => matches!(key, "area_m2" | "plan_area_m2" | "openings_area_m2" | "formwork_m2" | "gross_floor_area_m2"),
        Mm2Shown => key == "values.Opening Area",
        VolumeShown => matches!(key, "volume_m3" | "cut_m3" | "fill_m3" | "net_cut_fill_m3" | "excavation_m3"),
        Weight => key == "rebar_kg",
        _ => false,
    }
}

/// The value shown for row `(key, kind)` across `all` selected elements: cumulative measurements sum when every
/// element carries a finite number; every other field shows the shared value or `Null` (blank) when elements differ.
fn combined_field(all: &[Arc<Value>], key: &str, kind: Kind) -> Value {
    let Some(first) = all.first() else { return Value::Null };
    if all.len() > 1 && cumulative(key, kind) {
        let mut total = 0.0;
        for e in all {
            match field_of(e, key, kind).as_f64() {
                Some(n) if n.is_finite() => total += n,
                _ => return Value::Null,
            }
        }
        return if total.is_finite() { json!(total) } else { Value::Null };
    }
    let one = field_of(first, key, kind);
    let shared = all.iter().skip(1).all(|e| field_of(e, key, kind) == one);
    if shared { one } else { Value::Null }
}

/// The category a selected element is counted under: a detail item's is Detail Items, as Revit's, though it is an annotation
/// symbol to the model; another's, its parameters' category.
fn shown_category<'m>(model: &'m Model, e: &'m Element) -> &'m str {
    match e {
        Element::Annotation(a) if model.families.get(&a.family).is_some_and(|f| f.is_detail_item()) => "detailitem",
        _ => bimcraft_core::graphics::named_category(model, e),
    }
}
