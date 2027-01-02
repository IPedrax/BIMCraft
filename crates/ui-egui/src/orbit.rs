//! The 3D view: the core's picture of the model (`view3d::Scene`), orbited, panned and zoomed as
//! in Revit. Shift and the middle button orbit, round the point under the pointer where the drag began; the middle button
//! pans; the wheel zooms toward the point under the cursor. A hand with no middle button (a Mac's trackpad or mouse) turns the
//! view with the user's orbit key and the primary button ([`OrbitModifier`], Settings > Graphics). A selected window slides on its straight host,
//! with Shift holding its sill; a selected straight wall moves from its location line. Another primary drag in Modify
//! is a selection box, as in a plan, and
//! never turns the view (`Scene::in_box`: from the left what lies wholly inside, from the right what it touches; the sketch's
//! lines while sketching); with Shift held it adds to the selection. A
//! click picks the element the picture shows there, and so does a press let go quickly, however
//! far the hand went with it (`Canvas::quick_press`): the camera it turned goes back. A level
//! selected alone has a grip at the middle of each edge of its plane, which a drag moves over it. A section box is drawn
//! round what it keeps, with a grip on each face in Modify that a drag moves along its axis (`section_box.rs`). An Edit
//! Boundary begun here is sketched here, on the element's plane (`sketch3d.rs`): its clicks are the sketch's.
//! With Shape Editing's tools, the selected floor's points and corners have grips that drag their heights, and clicks
//! land on its top (`shape.rs`). The drawing tools (walls, runs, columns, components) take their points on the level face under
//! the cursor, snapped as that level's plan snaps; a run's ends may lie on two faces, and climb from one to the other.
//! The scene and the card's mesh are made on a worker (`view_worker.rs`), an edit's from the scene before; meanwhile the view
//! shows the last picture, then faded with what it waits for.
//!
//! What any 3D view needs is the `Orbit`'s: `input` reads the frame (the triad's widget first), `zoom` and `navigate` move the
//! camera, `paint` draws the picture on the card or the processor with what picks in it, and the ViewCube is drawn from a camera
//! alone. The project's tools (grips, the section box, shape editing, sketching, dimensions, the work plane) stay in
//! `BimApp::view3d`, between them.

pub(crate) mod by_camera;
mod downspouts;
mod fascias;
pub(crate) use fascias::FROM_PROFILES;
mod gutters;
mod openings;
mod placement;
mod sweep_edit;
pub(crate) use sweep_edit::ReturnOptions;
pub(crate) mod reveals;
mod revision_clouds;
mod sweeps;
pub(crate) use reveals::RevealUi;
mod tools3d;
mod wall_drag;
use placement::PlacementDrag;

use std::sync::{Arc, Weak};

use bimcraft_i18n::msg;

use bimcraft_core::dims3d;
use bimcraft_core::geom::{self, P2};
use bimcraft_core::graphics::{Look, VisualStyle};
use bimcraft_core::handles::{self, Handle, wall_drag::Stretch};
use bimcraft_core::model::{Axonometric, Dimension3D, Element, FaceRole, Id, Model, Ref3, TOL, ViewCamera};
use bimcraft_core::render::{self, Rgb};
use bimcraft_core::snap::{self, Found, Kind, Reach, Snaps};
use bimcraft_core::view3d;
use bimcraft_core::view3d::background::Background;
use bimcraft_core::view3d::gpu::{CapPicker, Hit, Mesh, Patched};
use bimcraft_core::view3d::shadow::ShadowMap;
use bimcraft_core::view3d::{
    AZIMUTH, Camera, CapSource, Caps, ELEVATION, Image, MAX_SIDE, P3, PictureScale, PlaneMark, STEEPEST, Scene, Surface, box_grips,
    move_box_face, on_floor_top, shape_pick_3d, shape_snap_3d,
};
use bimcraft_core::workplane::{CursorPlane, Frame, cursor_plane};
use egui::{
    Align, Color32, ColorImage, Layout, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder,
    pos2, vec2,
};
use serde_json::json;

use crate::canvas::{BoxTakes, PICK, SNAP, click_modifiers, color};
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::project_tab;
use crate::sketch3d::Plane;
use crate::style::{canvas_pal, pal};
use crate::triad::Ask;
use crate::workplane::Picking;
use crate::{BimApp, Sheet, Status, Tool, icon_button};

/// What a picture is of: the model, the camera, the elements tinted, the ground it is drawn on (which says whether it is dark
/// too), whether the card drew it, the section box it is cut to while one is dragged, and the caps it shows.
type Shot = (Arc<Model>, Camera, Vec<(Id, Rgb)>, Color32, bool, Option<(P3, P3)>, Option<Arc<Caps>>, PictureScale);

/// A model's mesh for the card, or why the card can't draw it.
pub(crate) type Meshed = (Arc<Model>, Result<Arc<Mesh>, String>);

/// What the machine's memory is, where it can be read (none in the tests): bytes free, and bytes in all less what the app
/// already holds (the model, the plans, the window).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Memory {
    free: u64,
    room: u64,
}

/// What a model's 3D view needs of the machine's memory, said to the user: it holds every element of the model, however
/// big, so a model past what is free is shown whole and slowly, and only one past all the machine has isn't made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Heavy {
    /// About what the 3D view takes, bytes ([`view3d::estimate`]); what the machine had free; and what it has in all less
    /// what the app already held.
    pub(crate) needs: u64,
    pub(crate) free: u64,
    pub(crate) room: u64,
}

impl Heavy {
    /// Whether the machine has too little memory in all to hold the view beside what the app holds: making it would run the
    /// machine out of memory, which the system answers by killing the app, so it isn't made and the user is told why.
    fn too_big(&self) -> bool {
        self.needs > self.room
    }

    /// What the user is told.
    fn words(&self) -> String {
        let (needs, free, room) =
            (bimcraft_core::memory::bytes(self.needs), bimcraft_core::memory::bytes(self.free), bimcraft_core::memory::bytes(self.room));
        if self.too_big() {
            crate::lang::tf(
                "This model's 3D view needs about {}, more than the {} of memory this machine has beside the open project, so it isn't drawn. Nothing is left out of a 3D view to make it fit.",
                &[&needs, &room],
            )
        } else {
            crate::lang::tf(
                "This model's 3D view needs about {}, more than the {} free: every element is shown, and the machine may be slow while it makes room.",
                &[&needs, &free],
            )
        }
    }
}

/// What of a 3D view decides the camera the window shows: its stored camera, lens, oblique preset and angles. A change
/// outside the hand (a command, undo) makes the view stand from the model afresh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Built {
    pub id: Option<Id>,
    pub camera: Option<ViewCamera>,
    pub lens: Option<f64>,
    pub oblique: Option<view3d::ObliqueView>,
    pub axonometric: Option<Axonometric>,
    pub azimuth: f64,
    pub elevation: f64,
}

pub(crate) fn built_key(model: &Model, view: Option<Id>) -> Built {
    match view.and_then(|id| model.elements.get(id)) {
        Some(Element::View3D(v)) => Built {
            id: view,
            camera: v.camera,
            lens: v.lens(),
            oblique: view3d::ObliqueView::from_view(v),
            axonometric: v.axonometric,
            azimuth: v.azimuth,
            elevation: v.elevation,
        },
        _ => Built { id: None, camera: None, lens: None, oblique: None, axonometric: None, azimuth: AZIMUTH, elevation: ELEVATION },
    }
}

/// The camera a 3D view is fitted through in the window: its own perspective camera, its oblique preset, its parallel
/// camera (keeping its target) or its parallel framing, over what its look shows clipped to its section box.
fn view_fit_camera(scene: &Scene, model: &Model, view: Option<Id>, width: u32, height: u32, lens: Option<f64>, look: &Look) -> Camera {
    // The default `{3D}` view is stored as `view = None` by the 3D tab.
    let view = view.or_else(|| model.default_3d());
    let key = view.map(|id| model.guid(id)).unwrap_or_default();
    let points = bimcraft_core::render::revision_points_3d(model, key, look.section_box());
    let fit = |azimuth, elevation, lens, oblique| {
        let base = Camera { azimuth, elevation, scale: 1.0, target: [0.0; 3], width, height, lens, oblique };
        scene.fit_from_with_points(base, look, &points)
    };
    if let Some(v) = view.and_then(|id| match model.elements.get(id) {
        Some(Element::View3D(v)) => Some(v),
        _ => None,
    }) {
        if v.lens().is_some() {
            return view3d::placed_camera(v, width, height).unwrap_or_else(|| fit(v.azimuth, v.elevation, v.lens(), None));
        }
        if let Some(cam) = view3d::placed_camera(v, width, height) {
            if v.parallel_frame.is_some() {
                return cam;
            }
            if v.active_camera().is_some() {
                return scene.fit_from_target_with_points(cam, look, &points);
            }
        }
        return fit(v.azimuth, v.elevation, None, view3d::ObliqueView::from_view(v));
    }
    fit(AZIMUTH, ELEVATION, lens, None)
}

struct SceneJob {
    /// The machine's memory, asked when the whole scene is made afresh.
    memory: Option<Memory>,
    model: Arc<Model>,
    /// The 3D view it is drawn as (none: the default `{3D}`), whose look the mesh is made in and the camera fitted by.
    view: Option<Id>,
    scene: Option<Arc<Scene>>,
    /// The scene of a model before this one, which an edit brings up to date instead of making the whole scene again.
    from: Option<(Arc<Model>, Arc<Scene>)>,
    /// On the card, the scene and mesh of a model before this one, which an edit's patch is drawn over (`view3d::Patch`):
    /// the scene and mesh are kept as they are, and only the patch made, unless the edit reaches too much.
    patch_over: Option<(Arc<Model>, Arc<Scene>, Arc<Mesh>)>,
    width: u32,
    height: u32,
    lens: Option<f64>,
    card: bool,
    /// Whether the view has no camera yet, so the worker fits one: a view with one keeps it, and fitting a big scene is
    /// two passes over every triangle thrown away.
    fit: bool,
}

struct SceneDone {
    /// When its scene was made afresh: what the view needs of a machine with less memory free than that (none: it has room).
    heavy: Option<Option<Heavy>>,
    model: Arc<Model>,
    view: Option<Id>,
    /// The scene of every element, or why it wasn't made: too big for all the memory the machine has.
    scene: Result<Arc<Scene>, String>,
    /// The camera fitted to the scene, when the job asked for one.
    fitted: Option<Camera>,
    mesh: Option<Result<Arc<Mesh>, String>>,
    /// An edit's patch over `mesh`, which is then the mesh of `base`'s scene (`scene`), drawn for `model`.
    patched: Option<Arc<Patched>>,
    base: Option<(Arc<Model>, Arc<Scene>)>,
    /// The shadows the card draws `model` with, where its view casts them: the scene's map, or the patch's.
    shadow: Option<Arc<ShadowMap>>,
}

/// An edit's patch over the scene and mesh of a model before the job's, drawn for the job's model: the scene and mesh as they
/// are, the patch's mesh and its pick hierarchy made. None where the edit reaches too much, the look changed or the patch
/// can't be drawn over the mesh (the whole scene is made instead); `Err(())` when cancelled.
fn patch_scene(job: &SceneJob, cancel: &crate::view_worker::Cancel) -> Result<Option<SceneDone>, ()> {
    let Some((base_model, base, mesh)) = job.patch_over.as_ref().filter(|_| job.card && job.scene.is_none() && !job.fit) else {
        return Ok(None);
    };
    // A change of light alone keeps the mesh: the card is handed the light as it draws (`Orbit::paint`).
    let look = Look::of_3d_view(&job.model, job.view);
    if !look.same_but_light(&Look::of_3d_view(base_model, job.view)) {
        return Ok(None);
    }
    let cancelled = || cancel.cancelled();
    let patch = match base.patch(base_model, &job.model, &cancelled) {
        view3d::Patched::Some(patch) => patch,
        view3d::Patched::Whole => return Ok(None),
        view3d::Patched::Cancelled => return Err(()),
    };
    let own = match Mesh::patch(mesh, &patch, &look, &cancelled) {
        Ok(Some(own)) => own,
        Ok(None) => return Err(()),
        Err(_) => return Ok(None),
    };
    // The shadows of the model as edited: the scene's own map after a change of light, the patch's after an edit.
    let shadow = cast_by(&look, &|toward| base.shadow_map_over(&look, toward, &patch, &job.model, &cancelled));
    if cancelled() {
        return Err(());
    }
    let patched = Patched::new(Arc::clone(mesh), Arc::new(own), patch.gone);
    if !patched.prepare_picking_cancellable(&cancelled) {
        return Err(());
    }
    Ok(Some(SceneDone {
        heavy: None,
        model: Arc::clone(&job.model),
        view: job.view,
        scene: Ok(Arc::clone(base)),
        fitted: None,
        mesh: Some(Ok(Arc::clone(mesh))),
        patched: Some(Arc::new(patched)),
        base: Some((Arc::clone(base_model), Arc::clone(base))),
        shadow,
    }))
}

/// The shadow map the card draws a view that looks as `look` with, which `make` makes for a light: made here, on the
/// worker, so the interface's thread only hands the card what the scene keeps. None for a view that casts none.
fn cast_by(look: &Look, make: &dyn Fn([f64; 3]) -> Option<Arc<ShadowMap>>) -> Option<Arc<ShadowMap>> {
    match look.lit() {
        view3d::light::Lit::From(toward) if look.casts_shadows() => make(toward),
        _ => None,
    }
}

fn build_scene(job: SceneJob, cancel: &crate::view_worker::Cancel) -> Option<SceneDone> {
    // An edit on the card: its patch over the scene and mesh kept, which costs what it touched.
    if let Some(done) = patch_scene(&job, cancel).ok()? {
        return Some(done);
    }
    // A scene made afresh is of every element: what it needs is said where it is more than the machine has free, and one
    // past all the memory the machine has isn't made, with why.
    let fresh = job.scene.is_none() && job.from.is_none();
    let heavy = job
        .memory
        .filter(|_| fresh)
        .map(|m| Some(Heavy { needs: view3d::estimate(&job.model), free: m.free, room: m.room }).filter(|h| h.needs > h.free));
    if let Some(h) = heavy.flatten().filter(Heavy::too_big) {
        return Some(SceneDone {
            heavy,
            model: job.model,
            view: job.view,
            scene: Err(h.words()),
            fitted: None,
            mesh: None,
            patched: None,
            base: None,
            shadow: None,
        });
    }
    let scene = match (job.scene, job.from) {
        (Some(scene), _) => scene,
        (None, Some((model, scene))) => Arc::new(scene.update_for_view_cancellable(&model, &job.model, job.view, &|| cancel.cancelled())?),
        (None, None) => Arc::new(Scene::new_for_view_cancellable(&job.model, job.view, &|| cancel.cancelled())?),
    };
    if cancel.cancelled() {
        return None;
    }
    let look = Look::of_3d_view(&job.model, job.view);
    let fitted = job.fit.then(|| view_fit_camera(&scene, &job.model, job.view, job.width, job.height, job.lens, &look));
    if cancel.cancelled() {
        return None;
    }
    let mesh = if job.card {
        match Mesh::new_cancellable(&scene, &look, &|| cancel.cancelled()) {
            Ok(Some(mesh)) => Some(Ok(Arc::new(mesh))),
            Ok(None) => return None,
            Err(error) => Some(Err(error)),
        }
    } else {
        None
    };
    if let Some(Ok(mesh)) = &mesh
        && !mesh.prepare_picking_cancellable(&|| cancel.cancelled())
    {
        return None;
    }
    if cancel.cancelled() {
        return None;
    }
    // What snapping near the pointer looks through (the Measure tool's, a 3D dimension's), made beside the view as it shows,
    // not at the first move of the pointer over a big model: Modify's goes without it until it is made (`Scene::picks_ready`).
    // Here where no thread can be had.
    let picks = Arc::clone(&scene);
    if std::thread::Builder::new().name("bimcraft-3d-picks".into()).spawn(move || picks.ready_for_picks()).is_err() {
        scene.ready_for_picks();
    }
    // The card's shadows are the scene's map, which it keeps for every camera.
    let shadow = mesh.as_ref().and_then(|_| cast_by(&look, &|toward| scene.shadow_map(&look, toward, &|| cancel.cancelled())));
    if cancel.cancelled() {
        return None;
    }
    Some(SceneDone { heavy, model: job.model, view: job.view, scene: Ok(scene), fitted, mesh, patched: None, base: None, shadow })
}

/// Seconds a camera remains still before chord refinement starts.
const SETTLE: f64 = 0.2;

#[derive(Clone, Copy, PartialEq)]
struct RefineAt {
    cam: Camera,
    cut: Option<(P3, P3)>,
    card: bool,
}

#[derive(Clone)]
struct RefineJob {
    model: Arc<Model>,
    scene: Arc<Scene>,
    before: Option<Arc<Model>>,
    view: Option<Id>,
    at: RefineAt,
}

impl RefineJob {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.model, &other.model) && Arc::ptr_eq(&self.scene, &other.scene) && self.view == other.view && self.at == other.at
    }
}

struct RefineDone {
    source: RefineJob,
    scene: Arc<Scene>,
    mesh: Option<Arc<Mesh>>,
    shadow: Option<Arc<ShadowMap>>,
}

fn refine_scene(job: RefineJob, cancel: &crate::view_worker::Cancel) -> Option<RefineDone> {
    let cancelled = || cancel.cancelled();
    let look = Look::of_3d_view(&job.model, job.view);
    let sight = look.clone().with_section_box(job.at.cut);
    let scene = match &job.before {
        Some(before) => job.scene.refined_after_cancellable(before, &job.model, &job.at.cam, &sight, &cancelled),
        None => job.scene.refined_cancellable(&job.model, &job.at.cam, &sight, &cancelled),
    }?;
    let mesh = if job.at.card {
        let mesh = Mesh::new_cancellable(&scene, &look, &cancelled).ok()??;
        if !mesh.prepare_picking_cancellable(&cancelled) {
            return None;
        }
        Some(Arc::new(mesh))
    } else {
        None
    };
    let shadow = mesh.as_ref().and_then(|_| cast_by(&look, &|toward| scene.shadow_map(&look, toward, &cancelled)));
    scene.ready_for_picks();
    (!cancelled()).then(|| RefineDone { source: job, scene: Arc::new(scene), mesh, shadow })
}

/// How many of their points the 3D view draws at most, unless the user said (Settings > Graphics): on the card, and on the processor.
/// The same since the processor draws points side by side on every thread (`view3d::raster_points`): ten million took 24 ms there
/// on 32 threads, three million 21.
pub(crate) const DETAIL_CARD: usize = 10_000_000;
pub(crate) const DETAIL_PROCESSOR: usize = 10_000_000;

/// A cap source follows the model and, when its geometry is refined, the scene that supplies its chord bands.
#[derive(Clone)]
struct CapOf {
    model: Arc<Model>,
    refined: Option<Weak<Scene>>,
}

impl CapOf {
    fn same_scene(&self, other: &Self) -> bool {
        match (&self.refined, &other.refined) {
            (None, None) => true,
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            _ => false,
        }
    }
}

type Capped = (CapOf, (P3, P3), Arc<CapPicker>);

/// The caps of a section box: of which model, cut from the solids found before where they are still the model's, and the box.
struct CapJob {
    of: CapOf,
    refined: Option<Arc<Scene>>,
    /// The 3D view whose box it is (none: the default `{3D}`).
    view: Option<Id>,
    source: Option<Arc<CapSource>>,
    cut: (P3, P3),
}

struct CapDone {
    of: CapOf,
    view: Option<Id>,
    source: Arc<CapSource>,
    cut: (P3, P3),
    caps: Arc<CapPicker>,
}

/// The caps of a job's box, as its 3D view fills them: its solids found, unless the job has them, and each face cut.
fn build_caps(job: CapJob, cancel: &crate::view_worker::Cancel) -> Option<CapDone> {
    let source = match job.source {
        Some(source) => source,
        None => Arc::new(match &job.refined {
            Some(scene) => CapSource::from_scene_cancellable(scene, &job.of.model, &|| cancel.cancelled())?,
            None => CapSource::new_for_view_cancellable(&job.of.model, job.view, &|| cancel.cancelled())?,
        }),
    };
    if cancel.cancelled() {
        return None;
    }
    let look = Look::of_3d_view(&job.of.model, job.view).with_section_box(Some(job.cut));
    let caps = Arc::new(source.caps_in(&job.of.model, job.view.or_else(|| job.of.model.default_3d()), &look));
    let caps = Arc::new(CapPicker::new(caps, &|| cancel.cancelled())?);
    (!cancel.cancelled()).then_some(CapDone { of: job.of, view: job.view, source, cut: job.cut, caps })
}

struct FitJob {
    model: Arc<Model>,
    /// The 3D view it is fitted as (none: the default `{3D}`).
    view: Option<Id>,
    scene: Arc<Scene>,
    from: Camera,
    camera: Camera,
}

struct FitDone {
    model: Arc<Model>,
    scene: Arc<Scene>,
    from: Camera,
    target: Camera,
    camera: Camera,
}

fn fit_scene(job: FitJob, cancel: &crate::view_worker::Cancel) -> Option<FitDone> {
    if cancel.cancelled() {
        return None;
    }
    let look = Look::of_3d_view(&job.model, job.view);
    let key = job.view.or_else(|| job.model.default_3d()).map(|id| job.model.guid(id)).unwrap_or_default();
    let points = bimcraft_core::render::revision_points_3d(&job.model, key, look.section_box());
    let camera = job.scene.fit_from_with_points(job.camera, &look, &points);
    (!cancel.cancelled()).then_some(FitDone { model: job.model, scene: job.scene, from: job.from, target: job.camera, camera })
}

/// What picks in the picture on screen: the processor's own picture, or the mesh the card drew it from (with its tints and the
/// section box it was cut to).
enum Picker {
    Image(Image),
    Mesh(Arc<Mesh>, Vec<(Id, Rgb)>, Option<(P3, P3)>, Option<Arc<CapPicker>>),
    /// A mesh with an edit's patch over it.
    Patched(Arc<Patched>, Vec<(Id, Rgb)>, Option<(P3, P3)>, Option<Arc<CapPicker>>),
}

impl Picker {
    /// What the picture shows at pixel `(x, y)`, taken through `cam`.
    fn at(&self, cam: &Camera, x: f64, y: f64) -> Option<Hit> {
        match self {
            Picker::Image(i) => Some(Hit { id: i.pick(x, y)?, face: i.face(x, y).unwrap_or("") }),
            Picker::Mesh(m, tints, cut, caps) => m.pick_capped(cam, tints, *cut, caps.as_deref(), (x, y)),
            Picker::Patched(p, tints, cut, caps) => p.pick_capped(cam, tints, *cut, caps.as_deref(), (x, y)),
        }
    }

    /// The surface the picture shows at pixel `at`, taken through `cam`, and the point on it there; the processor's picture
    /// finds it in `scene`, the one it was drawn from (none while the picture on screen is of another model).
    fn surface(&self, scene: Option<&Scene>, cam: &Camera, at: (f64, f64)) -> Option<Surface> {
        match self {
            Picker::Image(i) => scene?.surface_in(i, cam, at),
            Picker::Mesh(m, tints, cut, caps) => m.surface_capped(cam, tints, *cut, caps.as_deref(), at),
            Picker::Patched(p, tints, cut, caps) => p.surface_capped(cam, tints, *cut, caps.as_deref(), at),
        }
    }
}

/// How the view shows while its scene or mesh is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Waiting {
    /// The last picture as it was, as a short wait shouldn't flicker.
    Quiet,
    /// The last picture faded, with the words over it.
    Faded,
    /// No picture yet: the words on the paper.
    Bare,
}

impl Waiting {
    /// How a wait `elapsed` long shows: with a last `picture` or none, and whether it has something to say `now`.
    pub(crate) fn after(elapsed: std::time::Duration, picture: bool, now: bool) -> Waiting {
        match (picture, now || elapsed >= WAIT_QUIET) {
            (false, _) => Waiting::Bare,
            (true, false) => Waiting::Quiet,
            (true, true) => Waiting::Faded,
        }
    }
}

/// How long a wait shows the last picture as it was, before it fades and says why.
const WAIT_QUIET: std::time::Duration = std::time::Duration::from_millis(200);

/// How long editing pauses under a big patch before the 3D view's scene is made whole on the worker (`Orbit::compact`).
const COMPACT: std::time::Duration = std::time::Duration::from_millis(1500);

/// The share of its base mesh (one part in this many of its triangles, or of the elements it draws) from which a patch is
/// big: made whole once editing pauses. A smaller patch is kept as long as the view is: it costs a frame nothing, while
/// making a big model's scene whole costs seconds of every core (15 to 20 on the 100-storey tower on an eight-core
/// processor), as much memory again as the scene and the mesh hold, and on a card with no room for two meshes the wait for
/// the upload. An edit's patch is of every element changed since its base, so it grows with each edit until it is big.
const BIG_PATCH: usize = 32;

/// Whether `p` is big ([`BIG_PATCH`]): a share of its base's triangles made again, or of its elements gone from it.
pub(crate) fn big(p: &Patched) -> bool {
    p.patch.triangles().saturating_mul(BIG_PATCH) >= p.base.triangles() || p.gone.len().saturating_mul(BIG_PATCH) >= p.base.owners.len()
}

/// `slot` set to `value`, what it held let go off the interface's thread ([`crate::view_worker::drop_later`]).
fn let_go<T: Send + 'static>(slot: &mut Option<T>, value: Option<T>) {
    if let Some(old) = std::mem::replace(slot, value) {
        crate::view_worker::drop_later(old);
    }
}
/// How much of the paper lies over the last picture in a longer wait.
const WAIT_FADE: u8 = 150;

/// The key that, held with the primary button, orbits a 3D view: a hand with no middle button (a Mac's trackpad or mouse) has no
/// other way, and the middle button's own gesture (Shift and the middle button) is not one a trackpad can make. The user's choice
/// (Settings > Graphics); `Off` leaves the primary button to the view's tools. `Command` is the Mac's ⌘ (`mac_cmd`, which is false
/// elsewhere), so the default stands inert off a Mac until the user picks another key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbitModifier {
    Off,
    Option,
    Control,
    Command,
    Shift,
}

impl Default for OrbitModifier {
    /// Command (the key a trackpad's user reaches for); inert off a Mac, where it is not a key.
    fn default() -> Self {
        OrbitModifier::Command
    }
}

impl OrbitModifier {
    pub const ALL: [OrbitModifier; 5] =
        [OrbitModifier::Off, OrbitModifier::Option, OrbitModifier::Control, OrbitModifier::Command, OrbitModifier::Shift];

    /// What the interface calls it.
    pub fn name(self) -> &'static str {
        match self {
            OrbitModifier::Off => "Off",
            OrbitModifier::Option => "Option ⌥",
            OrbitModifier::Control => "Control ⌃",
            OrbitModifier::Command => "Command ⌘",
            OrbitModifier::Shift => "Shift ⇧",
        }
    }

    /// What the settings file keeps it as.
    pub fn key(self) -> &'static str {
        match self {
            OrbitModifier::Off => "off",
            OrbitModifier::Option => "option",
            OrbitModifier::Control => "control",
            OrbitModifier::Command => "command",
            OrbitModifier::Shift => "shift",
        }
    }

    pub fn from_key(key: &str) -> Option<OrbitModifier> {
        OrbitModifier::ALL.into_iter().find(|m| m.key() == key)
    }

    /// Whether the key is held this frame. `Option` is the Mac's ⌥, `Command` the Mac's ⌘.
    pub fn held(self, modifiers: &egui::Modifiers) -> bool {
        match self {
            OrbitModifier::Off => false,
            OrbitModifier::Option => modifiers.alt,
            OrbitModifier::Control => modifiers.ctrl,
            OrbitModifier::Command => modifiers.mac_cmd,
            OrbitModifier::Shift => modifiers.shift,
        }
    }
}

/// What the hand, the wheel and the navigation triad did over a 3D view in a frame, read as the frame begins.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Input {
    /// Where the view is, in points, and the pixels a point holds; the picture's size, pixels.
    pub(crate) rect: Rect,
    pub(crate) ppp: f32,
    pub(crate) size: (u32, u32),
    /// The pointer over the view (none off it, or over the triad), how far two fingers on a trackpad pan it, points
    /// (`scrolling.rs`), the wheel's and a pinch's zoom, Shift and Alt (Option on a Mac) held, and where the pointer was last, on
    /// the view or off it.
    pub(crate) hover: Option<Pos2>,
    pub(crate) slid: egui::Vec2,
    native_turn: Option<bool>,
    pub(crate) wheel: f32,
    pub(crate) pinch: f32,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    /// Whether the user's orbit key (Settings > Graphics; ⌘ on a Mac by default) is held this frame.
    pub(crate) orbit: bool,
    pub(crate) latest: Option<Pos2>,
    /// What a click on the triad asked for, and what the view house was asked for (a click, a drag, its menu).
    pub(crate) asked: Option<Ask>,
    pub(crate) house: Option<crate::view_house::Ask>,
    /// The 3D mouse's cap off rest, while the window has focus (the wheel is left alone meanwhile: 3DxWare may make wheel turns
    /// of the cap), and how long a frame lasts, seconds.
    pub(crate) motion: Option<crate::spacemouse::Motion>,
    pub(crate) frame: f64,
}

impl Input {
    /// The frame's input over a view in `rect` that draws in points, a pixel a point (the adaptive modelling view's), its widget's
    /// `response`; with no triad, and `modifier` the user's orbit key.
    pub(crate) fn in_points(ui: &Ui, rect: Rect, response: &egui::Response, modifier: OrbitModifier) -> Input {
        Input::read(ui, rect, response, 1.0, None, None, modifier)
    }

    /// The frame's input over a view in `rect`, `ppp` pixels a point, its widget's `response`; `asked`, what the triad was;
    /// `device`, the 3D mouse's cap, which counts only while the window has focus; and `modifier`, the user's orbit key.
    fn read(
        ui: &Ui,
        rect: Rect,
        response: &egui::Response,
        ppp: f32,
        asked: Option<Ask>,
        device: Option<crate::spacemouse::Motion>,
        modifier: OrbitModifier,
    ) -> Input {
        let side = |v: f32| ((v * ppp).round().max(1.0) as u32).min(MAX_SIDE);
        let (slid, wheel) = crate::scrolling::read(ui);
        let native_turn = crate::scrolling::native_turn(ui.ctx());
        let (hover, pinch, (shift, alt), orbit, latest, focused, frame) = ui.input(|i| {
            let hover = i.pointer.hover_pos().filter(|_| response.hovered());
            let held = (i.modifiers.shift, i.modifiers.alt);
            let orbit = modifier.held(&i.modifiers);
            (hover, i.zoom_delta(), held, orbit, i.pointer.latest_pos(), i.focused, f64::from(i.stable_dt))
        });
        if hover.is_some() {
            crate::scrolling::over_3d(ui.ctx());
        }
        let motion = device.filter(|_| focused);
        let (slid, wheel) = if motion.is_some() { (egui::Vec2::ZERO, 0.0) } else { (slid, wheel) };
        let size = (side(rect.width()), side(rect.height()));
        Input { rect, ppp, size, hover, slid, native_turn, wheel, pinch, shift, alt, orbit, latest, asked, house: None, motion, frame }
    }

    /// Screen point `p` as a pixel of the picture.
    pub(crate) fn px(&self, p: Pos2) -> (f64, f64) {
        (f64::from((p.x - self.rect.min.x) * self.ppp), f64::from((p.y - self.rect.min.y) * self.ppp))
    }
}

/// What a frame's navigation left: the camera, whether the hand and the wheel let it be, and a selection box let go (where it
/// began and ended).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Nav {
    pub(crate) cam: Camera,
    pub(crate) settled: bool,
    pub(crate) selected_box: Option<(Pos2, Pos2)>,
}

/// The mesh a picture is drawn from on the card, once the card holds it.
pub(crate) enum OnCard {
    /// The mesh (none: the picture is the processor's), and why the card was given up this frame, if it was.
    Ready(Option<Arc<Mesh>>, Option<Status>),
    /// Still going up to the card: the view waits.
    Loading,
}

/// Where an agent asked a 3D view to go (`agent_show.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked {
    /// The box from its least corner to its greatest.
    Box(P3, P3),
    /// All the view shows.
    Fit,
    /// The fit asked for is being worked out.
    Fitting,
}

/// What a picture shows: the model and its scene, the camera, the tints, the work plane's marks, the section box it is cut
/// to (`dragged` while one of its grips is, a picture tells by that too, else `cut`, the model's) and the `caps` that fill what
/// the box cuts, once made.
pub(crate) struct Shown<'a> {
    pub(crate) model: &'a Arc<Model>,
    pub(crate) scene: &'a Scene,
    pub(crate) cam: Camera,
    pub(crate) tints: &'a [(Id, Rgb)],
    pub(crate) marks: &'a [PlaneMark],
    pub(crate) dragged: Option<(P3, P3)>,
    pub(crate) cut: Option<(P3, P3)>,
    pub(crate) caps: Option<Arc<CapPicker>>,
    /// How much of the view's pixels the processor draws: half while the camera moves, full at rest. The card always draws
    /// the view's own size.
    pub(crate) scale: PictureScale,
}

/// The window shares the device, so the CPU-rendered picture may reach the screen only after restart.
pub(crate) fn card_failed(e: &str) -> Status {
    if e.starts_with(crate::gpu::LOST) {
        return crate::updates::failed(
            crate::lang::t("The graphics card stopped responding: restart BIMCraft to draw the 3D view again").to_string(),
        );
    }
    crate::updates::failed(crate::lang::tf("The graphics card couldn't draw the 3D view ({}): it is drawn on the processor", &[e]))
}

/// What a selection box asked the scene with: its corners, the camera, and the scene and model shown.
type BoxAsked = (Pos2, Pos2, Camera, [usize; 2]);

/// The 3D view between frames.
pub struct Orbit {
    /// `None` until the view first shows, which fits it to the model.
    pub(crate) camera: Option<Camera>,
    /// Where the view showed last, in points, and the pixels a point holds.
    pub(crate) rect: Rect,
    pub(crate) ppp: f32,
    /// What part of the screen's own pixels a point that is: 1, but in a view wider than the largest picture.
    coarse: f64,
    /// The scene of the model shown last, in the 3D view or a section's.
    pub(crate) scene: Option<(Arc<Model>, Arc<Scene>)>,
    /// The view whose phase/filter produced `scene`.
    scene_view: Option<Id>,
    scene_generation: u64,
    pending_tab: Option<(Pos2, bool)>,
    /// What the model shown needs of a machine with less memory free than that: said over the view, which shows it whole.
    pub(crate) heavy: Option<Heavy>,
    /// The box round the scene shown, found once as it is put in place: what the work plane is drawn over.
    extent: Option<(P3, P3)>,
    /// The scene of a model before, kept while the scene of the model now is made from it.
    last: Option<(Arc<Model>, Arc<Scene>)>,
    /// An edit's patch on the card over the mesh shown (`mesh`), which with the scene (`scene`) is then of `base`'s model:
    /// both stand for the model now until the patch is big ([`big`]), editing pauses for [`COMPACT`] and the scene is made
    /// whole on the worker.
    pub(crate) patched: Option<Arc<Patched>>,
    /// The shadow map the card draws the view's shadows from, as the worker made it with the scene or the patch.
    pub(crate) shadow: Option<Arc<ShadowMap>>,
    base: Option<(Arc<Model>, Arc<Scene>)>,
    pub(crate) patched_at: Option<std::time::Instant>,
    /// The model the scene is being made whole for, under a patch.
    compacting: Option<Arc<Model>>,
    /// A scene and mesh made for the card while another mesh is drawn there: held until the card has it beside that one
    /// (`card_mesh`), which is drawn meanwhile, with its patch, and never a wait for the upload.
    whole: Option<SceneDone>,
    whole_ready: bool,
    /// What picks in the picture on screen, and what the picture is of.
    picker: Option<Picker>,
    shown: Option<Shot>,
    /// The processor's picture as it is shown before the work plane is laid over it, and the marks the picture on screen has:
    /// a change of marks alone lays them again, without drawing the picture anew.
    unmarked: Option<Vec<u8>>,
    /// The picture of the view's background as a texture, by the picture's id, and its size in px: painted under the card's
    /// picture.
    backdrop: Option<(String, egui::TextureHandle, [usize; 2])>,
    marked: Option<Vec<PlaneMark>>,
    /// The processor's picture as a texture; and whether the card's is the one on screen.
    texture: Option<TextureHandle>,
    pub(crate) on_card: bool,
    /// The mesh of the scene shown last, for the card: or why it can't draw it.
    pub(crate) mesh: Option<Meshed>,
    worker: Option<crate::view_worker::Latest<SceneJob, SceneDone>>,
    pub(crate) requested: Option<Arc<Model>>,
    requested_card: bool,
    /// Whether a job asked of the worker for the model shown is still to come back with a camera fitted to it.
    fitting: bool,
    pub(crate) loading_error: Option<String>,
    /// How big the last picture was drawn, points, which a wait shows it at.
    picture_size: Option<egui::Vec2>,
    fit_worker: Option<crate::view_worker::Latest<FitJob, FitDone>>,
    fit_target: Option<Camera>,
    fit_requested: Option<Camera>,
    fit_from: Option<Camera>,
    /// What an agent asked this view to go to (`agent_show.rs`), until it has a camera to bring there.
    pub(crate) asked: Option<Asked>,
    /// The camera an agent left: the project's own is written over once the user's hand moves on from it, never by the agent.
    lent: Option<Camera>,
    /// A drag under way: whether it orbits (else it pans), where the pointer was last, and the model point it orbits about,
    /// the one under the pointer where it began (none: the target).
    drag: Option<(bool, Pos2, Option<P3>)>,
    /// What an orbit turns about rather than the point under the pointer: the middle of what is selected, set by the view
    /// for the frame a drag begins in (`Scene::orbit_pivot`), none while nothing selected is in the picture.
    pub(crate) about: Option<P3>,
    /// A selection box being dragged with Shift and the primary button: where it began.
    pub(crate) select: Option<Pos2>,
    /// What that box would change in the selection, were it let go now: lit while it is dragged.
    pub(crate) boxed: Vec<Id>,
    /// What that box takes, and what it was asked with.
    box_found: Option<(BoxAsked, Vec<Id>)>,
    /// The camera as that drag found it, for a drag that turns out a click.
    before: Option<Camera>,
    /// A selected level's grip being dragged: the level, and which edge of its plane (as
    /// `geom::edge_grips` orders them).
    grip: Option<(Id, usize)>,
    /// The section box's grip under the pointer, in Modify: which face.
    pub(crate) hot_grip: Option<usize>,
    /// What the view is showing while its scene or mesh is made, and since when it has been waiting.
    pub(crate) waiting: Option<Waiting>,
    pub(crate) waiting_since: Option<std::time::Instant>,
    /// Holds a scene being made back, for a test to see the view wait.
    pub(crate) hold_build: bool,
    /// Whether a scene is made on the worker; where it is asked for in the tests, but for one of the worker.
    pub(crate) in_background: bool,
    /// A section box's grip being dragged: which face (as `view3d::box_grips` orders them), and where the drag began.
    boxing: Option<(usize, Pos2)>,
    /// A shaped floor's point or corner being dragged up or down: where it is in plan and in the model, and where the drag
    /// began.
    lift: Option<(Vec<P2>, P3, Pos2)>,
    /// The view and the camera its model held when the picture on screen was built from it or written back as: a difference
    /// means the camera changed elsewhere (dragged on a plan, a command, undo), so the picture stands from the model anew.
    pub(crate) built: Option<Built>,
    /// The 3D view it shows (none: the default `{3D}`, as a family's view does): what it hides, its filters and template,
    /// its section box. Set by [`Orbit::show_view`].
    pub(crate) view: Option<Id>,
    /// Each room's solid as the model shown last has it: its outline, bottom and top. Found once for each model.
    pub(crate) rooms: Option<(Arc<Model>, std::collections::BTreeMap<Id, RoomSolid>)>,
    /// The last point a drawing tool clicked here, in plan, and the plane it went on: a wall chain under way stays on it, and
    /// a run's end falls back to it where nothing is under the cursor.
    plane: Option<(P2, CursorPlane)>,
    /// While the Wall tool places a point in the 3D view, the base offset its walls take there: the height of the face they
    /// stand on over their level, which `BimApp::wall_params` puts in.
    pub(crate) wall_base: Option<f64>,
    /// Where the pointer was over the navigation triad in the last frame (`triad.rs`).
    pub(crate) triad: crate::triad::Over,
    /// Which gizmo the view shows in its corner, the house or the triad (its owner sets it from Settings each frame), and
    /// where it stood in the last frame's input.
    pub(crate) gizmo: crate::view_house::Gizmo,
    pub(crate) nav: Option<crate::view_house::Nav>,
    /// Where the pointer was over the view house in the last frame (`view_house.rs`), and the camera's glide a click on it
    /// began: its turn, then (`glide_fit`, once the fit is worked out) its zoom to fit.
    pub(crate) house: crate::view_house::Over,
    pub(crate) glide: Option<crate::view_house::Glide>,
    glide_fit: bool,
    /// What the Aligned Dimension tool has picked in the 3D view so far: its references, before a click places its line.
    pub(crate) dim3: Vec<Ref3>,
    pub(crate) dim_witness: Option<(Id, usize, Ref3)>,
    placement_drag: Option<PlacementDrag>,
    /// The door or window the Door or Window tool would place where the cursor is (`openings.rs`).
    opening: Option<openings::OpeningAim>,
    /// Whether the wall under the pointer doesn't face the section or the elevation the pointer is in.
    opening_end_on: bool,
    /// The heights a section's or an elevation's windows can take, kept till the model or the view is another.
    opening_heights: Option<openings::Heights>,
    /// The face Place on Face would place on in the section or the elevation the pointer is in, and where on it.
    placing_face: Option<(Id, FaceRole, P3)>,
    /// The sweep the Wall: Sweep tool would add where the cursor is (`sweeps.rs`).
    sweep: Option<sweeps::SweepAim>,
    /// The eave the Roof: Fascia tool would give or take a fascia where the cursor is (`fascias.rs`).
    fascia: Option<fascias::FasciaAim>,
    /// The eave the Roof: Gutter tool would give or take a gutter where the cursor is (`gutters.rs`).
    gutter: Option<gutters::GutterAim>,
    /// The edge a click just hung a gutter on, until the cursor leaves it: it doesn't light as one to take off meanwhile.
    gutter_fresh: Option<[P3; 2]>,
    /// The gutter under the pointer in Modify, lit in place of its roof; Tab goes on to the roof.
    gutter_hot: Option<(Id, usize)>,
    /// The gutter under the pointer that Tab went on from, to its roof, until the pointer leaves it.
    gutter_passed: Option<(Id, usize)>,
    /// Where the Roof: Downspout tool would put a downspout (`downspouts.rs`).
    downspout: Option<downspouts::DownspoutAim>,
    /// What the sweep tools of Modify | Wall Sweeps have under the cursor (`sweep_edit.rs`).
    sweep_edit: sweep_edit::Hover,
    /// How a section or an elevation saw the pointer when a tool last looked: a click says why an edge there is not taken.
    missed: Option<by_camera::Missed>,
    /// Move's or Copy's base point, as clicked in the 3D view: where a move on a plane facing the camera goes up from.
    base3: Option<P3>,
    /// The picture's size the camera was fitted to, while nothing has moved it since: a view that fits itself again as it is
    /// resized (a family's {3D}) looks at it.
    pub(crate) fitted: Option<(u32, u32)>,
    /// Which view this is to the card, which keeps one mesh of another view's beside its own (`Gpu::hold_for`).
    slot: u64,
    /// What its processor picture's texture is called.
    pub(crate) name: &'static str,
    /// Whether a drag with the primary button orbits (a hand without a middle button), where it has nothing else to do: the family
    /// views', which have no selection box to give it. The project's 3D view's primary button boxes, and never moves the camera.
    pub(crate) hand_orbits: bool,
    /// The user's orbit key (Settings > Graphics): held with the primary button it orbits this view, for a hand with no middle
    /// button. Set from the settings by whoever drives the view; the default is the platform's.
    pub(crate) modifier: OrbitModifier,
    /// The handle of the selected wall or column being dragged: the element, which, its place and where the drag began.
    pub(crate) handle: Option<(Id, Handle, P3, Pos2)>,
    wall_end_lock: Option<wall_drag::Lock>,
    /// The handle under the pointer.
    pub(crate) hot_handle: Option<Handle>,
    /// The Measure tool in the 3D view: the chain of points clicked, and whether it is done (closed back to its start, or ended
    /// with Enter); the next click begins another.
    pub(crate) chain: Vec<P3>,
    pub(crate) chain_done: Option<bool>,
    /// What the section box's caps are cut from, and for which model; the caps last made, of which model and box; the worker
    /// that makes them, and what was asked of it.
    cap_source: Option<(CapOf, Arc<CapSource>)>,
    caps: Option<Capped>,
    cap_worker: Option<crate::view_worker::Latest<CapJob, CapDone>>,
    caps_requested: Option<(CapOf, (P3, P3))>,
    /// Fly mode, while the view flies (`fly.rs`); and whether the window holds the pointer for it.
    pub(crate) fly: Option<crate::fly::Fly>,
    pub(crate) fly_held: bool,
    /// The nodes of indexed scans streamed in as the camera moves (`stream.rs`), and which of them the picture on screen was
    /// drawn with: the card's nodes' version, or how many the processor's had come in.
    pub(crate) stream: crate::stream::Stream,
    painted_nodes: Option<(bool, u64)>,
    /// How many of those points it draws at most (Settings > Graphics): none for [`DETAIL_CARD`] or [`DETAIL_PROCESSOR`].
    pub(crate) detail_most: Option<u32>,
    pub(crate) refines: bool,
    still: Option<(RefineAt, f64)>,
    refine_asked: Option<RefineJob>,
    refine_worker: Option<crate::view_worker::Latest<RefineJob, RefineDone>>,
    staged_refinement: Option<RefineDone>,
    revision_clouds: revision_clouds::Clouds,
}

/// The next view's slot on the card.
static NEXT_SLOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A room as the 3D view draws it: its outline in plan (an unbounded one's square), swept from `bottom` to `top`.
type RoomSolid = (Vec<P2>, f64, f64);

impl Default for Orbit {
    fn default() -> Orbit {
        Orbit {
            camera: None,
            rect: Rect::ZERO,
            ppp: 1.0,
            coarse: 1.0,
            scene: None,
            scene_view: None,
            scene_generation: 0,
            pending_tab: None,
            heavy: None,
            extent: None,
            last: None,
            patched: None,
            shadow: None,
            base: None,
            patched_at: None,
            compacting: None,
            whole: None,
            whole_ready: false,
            picker: None,
            shown: None,
            revision_clouds: revision_clouds::Clouds::default(),
            unmarked: None,
            backdrop: None,
            marked: None,
            texture: None,
            on_card: false,
            mesh: None,
            worker: None,
            requested: None,
            requested_card: false,
            fitting: false,
            loading_error: None,
            picture_size: None,
            fit_worker: None,
            fit_target: None,
            fit_requested: None,
            fit_from: None,
            asked: None,
            lent: None,
            drag: None,
            about: None,
            select: None,
            boxed: Vec::new(),
            box_found: None,
            before: None,
            grip: None,
            hot_grip: None,
            waiting: None,
            waiting_since: None,
            hold_build: false,
            in_background: !cfg!(test),
            boxing: None,
            lift: None,
            built: None,
            view: None,
            rooms: None,
            plane: None,
            wall_base: None,
            triad: Default::default(),
            house: Default::default(),
            gizmo: Default::default(),
            nav: None,
            glide: None,
            glide_fit: false,
            dim3: Vec::new(),
            dim_witness: None,
            placement_drag: None,
            opening: None,
            opening_end_on: false,
            opening_heights: None,
            placing_face: None,
            sweep: None,
            downspout: None,
            fascia: None,
            gutter: None,
            gutter_fresh: None,
            gutter_hot: None,
            gutter_passed: None,
            sweep_edit: Default::default(),
            missed: None,
            base3: None,
            fitted: None,
            slot: NEXT_SLOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            name: "view3d",
            hand_orbits: false,
            modifier: OrbitModifier::default(),
            handle: None,
            wall_end_lock: None,
            hot_handle: None,
            chain: Vec::new(),
            chain_done: None,
            cap_source: None,
            caps: None,
            cap_worker: None,
            caps_requested: None,
            fly: None,
            fly_held: false,
            stream: crate::stream::Stream::default(),
            painted_nodes: None,
            detail_most: None,
            refines: !cfg!(test),
            still: None,
            refine_asked: None,
            refine_worker: None,
            staged_refinement: None,
        }
    }
}

/// Where a tool drawing in the 3D view aims for pixel `at`, through `cam`, before it snaps: on `held`, the plane of a wall
/// chain under way; else on the work plane of `under`, the surface the view shows there; with nothing there, on `fallback`
/// (the plane a run's start went on), else on the ground.
fn aim(
    m: &Model,
    cam: &Camera,
    at: (f64, f64),
    held: Option<CursorPlane>,
    fallback: Option<CursorPlane>,
    under: Option<Surface>,
) -> Option<(P3, CursorPlane)> {
    let plane = match (held, fallback, under) {
        (Some(p), ..) => p,
        (None, Some(p), None) => p,
        (None, _, under) => cursor_plane(m, cam, at, under)?,
    };
    Some((cam.on_plane(at, plane.z)?, plane))
}

/// The level plane through the point of the ground the line of sight meets at `under`: a toposolid's top, or a
/// sub-division's, at whatever slope, on the toposolid's level. None for anything else, or for its side or its underside.
fn ground_plane(m: &Model, under: Surface) -> Option<CursorPlane> {
    let ground = m.ground_of(under.id).filter(|_| under.normal[2] > 0.05)?;
    let level = m.elements.id(m.level_of(m.elements.get(ground)?)?)?;
    let z = under.at[2];
    let offset = ((z - m.elevation(level)) * 1e3).round() / 1e3 + 0.0;
    z.is_finite().then(|| CursorPlane { on: under.id, level, offset, z: m.elevation(level) + offset })
}

/// Where a point aimed at `q` on `plane`, at pixel `at` (`ppp` pixels a point), lands: snapped as its level's plan snaps
/// (`snap::snap`: ends, middles, crossings, guides from `from`, else the nearest 10 mm), within as many mm of it as the snap's
/// points cover on the plane there.
#[allow(clippy::too_many_arguments)]
fn snap3d(m: &Model, cam: &Camera, at: (f64, f64), ppp: f32, q: P3, plane: CursorPlane, from: &[P2], square: bool, o: &Snaps) -> Found {
    let per_px = cam
        .on_plane((at.0 + 1.0, at.1), plane.z)
        .map(|r| (r[0] - q[0]).hypot(r[1] - q[1]))
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0 / cam.scale.max(1e-9));
    let reach = Reach { point: SNAP * f64::from(ppp) * per_px, line: f64::from(PICK) * f64::from(ppp) * per_px };
    snap::snap(m, plane.level, P2(q[0], q[1]), reach, from, square, o)
}

/// What the Aligned Dimension tool picks at pixel `at` of the 3D view through `cam` (`ppp` pixels a point): a corner seen within
/// the snap's reach, else an edge within a pick's (the point of it nearest), else the point of `under`, the face there.
fn dim_ref(scene: &Scene, cam: &Camera, at: (f64, f64), under: Option<Surface>, ppp: f32, look: &Look) -> Option<Ref3> {
    let micron = |q: P3| q.map(|v| (v * 1e3).round() / 1e3 + 0.0);
    if let Some(c) = scene.corner_near(cam, at, SNAP * f64::from(ppp), look) {
        return Some(Ref3 { at: micron(c), edge: None });
    }
    if let Some(([a, b], q)) = scene.edge_near(cam, at, f64::from(PICK) * f64::from(ppp), look) {
        return Some(Ref3 { at: q.map(f64::round), edge: Some([micron(a), micron(b)]) });
    }
    under.map(|s| Ref3 { at: s.at.map(f64::round), edge: None })
}

/// Whether Attach Top/Base takes element `id`: a roof or a floor.
pub(crate) fn attach_target(m: &Model, id: Id) -> bool {
    use bimcraft_core::model::Element;
    // A roof or a floor; or the ground, a toposolid of its own, which a wall's base stands on.
    matches!(m.elements.get(id), Some(Element::Roof(_) | Element::Floor(_)))
        || matches!(m.elements.get(id), Some(Element::Toposolid(t)) if t.host.is_none())
}

/// A handle of the wall or column selected, as a section box's are drawn: an arrow up or down the screen for its top or base, a
/// square for its ends or place. In the accent while held, in the hover colour under the pointer.
/// Handle `h` at `q`, an arrow along `arrow` (up from a top, down from a base, out of a scope box's side) where it has one,
/// else a square.
#[allow(clippy::too_many_arguments)]
fn draw_handle(
    p: &egui::Painter,
    cam: &Camera,
    h: Handle,
    q: P3,
    arrow: Option<P3>,
    held: Option<Handle>,
    hot: Option<Handle>,
    screen: impl Fn(P3) -> Pos2,
) {
    let at = screen(q);
    if !at.is_finite() {
        return;
    }
    let (k, held, hot) = (0, (held == Some(h)).then_some(0), (hot == Some(h)).then_some(0));
    let (fill, outline) = crate::section_box::grip_colours(k, held, hot);
    let stroke = Stroke::new(1.5, outline);
    if let Some(dir) = arrow {
        let step = 1.0 / cam.scale.max(1e-12);
        let out = [0, 1, 2].map(|k| q[k] + dir[k] * step);
        let d = screen(out) - at;
        if d.length() >= 0.25 {
            crate::section_box::arrow(p, at, d.normalized(), fill, stroke);
            return;
        }
    }
    let r = Rect::from_center_size(at, vec2(9.0, 9.0));
    p.rect_filled(r, 1.0, fill);
    p.rect_stroke(r, 1.0, stroke, StrokeKind::Middle);
}

/// Whether point `b` is on chain point `a` as the cursor sees it: the same point, or within a snap of it on screen.
fn closes(cam: &Camera, a: P3, b: P3, ppp: f32) -> bool {
    let ((x0, y0, _), (x1, y1, _)) = (cam.project(a), cam.project(b));
    a == b || (x1 - x0).hypot(y1 - y0) <= SNAP * f64::from(ppp)
}

/// Where the Measure tool lands at pixel `at`: what a dimension would pick there, or the middle of the edge when the cursor is
/// that near it. Any point of the model, whatever the work plane.
fn measure_point(scene: &Scene, cam: &Camera, at: (f64, f64), under: Option<Surface>, ppp: f32, look: &Look) -> Option<Ref3> {
    let mut r = dim_ref(scene, cam, at, under, ppp, look)?;
    if let Some([a, b]) = r.edge {
        let mid = [0, 1, 2].map(|k| f64::midpoint(a[k], b[k]));
        let (x, y, _) = cam.project(mid);
        if (x - at.0).hypot(y - at.1) <= SNAP * f64::from(ppp) {
            r.at = mid;
        }
    }
    Some(r)
}

/// A chain of measured points, a dot at each and the line between, each segment's length at its middle; then by its last point
/// (or `to`, the point the cursor is on while it grows) its total and, closed in one plane, its area. `closed` draws its way
/// back to its start.
fn draw_chain(p: &egui::Painter, m: &bimcraft_core::model::Model, points: &[P3], closed: bool, screen: &dyn Fn(P3) -> Pos2) {
    let n = points.len();
    if n == 0 {
        return;
    }
    let on: Vec<Pos2> = points.iter().map(|q| screen(*q)).collect();
    if on.iter().any(|q| !q.is_finite()) {
        return;
    }
    let edges = if closed { n } else { n.saturating_sub(1) };
    for i in 0..edges {
        let (a, b) = (on[i], on[(i + 1) % n]);
        p.line_segment([a, b], Stroke::new(2.0, pal().accent));
        if edges > 1 {
            let long = dims3d::reading(points[i], points[(i + 1) % n]).0;
            crate::canvas::tag(p, a + (b - a) * 0.5 + vec2(0.0, -6.0), egui::Align2::CENTER_BOTTOM, m.length(long));
        }
    }
    for q in &on {
        p.circle_filled(*q, 3.5, pal().accent);
    }
    if n < 2 {
        return;
    }
    let (total, area) = dims3d::chain_reading(points, closed);
    let mut text = if edges > 1 { tf("Total {}", &[&m.with_unit(total)]) } else { m.with_unit(total) };
    if edges == 1 {
        let [x, y, z] = dims3d::reading(points[0], points[1]).1.map(|d| m.length(d));
        text = format!("{text}\nΔX {x}  ΔY {y}  ΔZ {z}");
    }
    if let Some(a) = area {
        let (area, unit) = m.area(a);
        text = format!("{text}\n{}", tf("Area {}", &[&format!("{area:.2} {unit}")]));
    } else if closed {
        text = format!("{text}\n{}", t("No area: its points aren't in one plane"));
    }
    let at = if closed { on[0] } else { on[n - 1] };
    crate::canvas::tag(p, at + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, text);
}

/// Whether `tool` draws in the 3D view on the face under the cursor. A pipe, a duct, a cable tray or a conduit is drawn on
/// the active work plane instead (`route_draw.rs`).
fn draws_on_faces(tool: &Tool) -> bool {
    !crate::route_draw::routes(tool)
        && matches!(tool, Tool::Wall(_) | Tool::Run(..) | Tool::Column | Tool::Stand(_) | Tool::Component | Tool::Fixture(_))
}

/// The point the tool's next goes on from, in plan: a wall chain's last, a run's start.
fn base_point(tool: &Tool) -> Option<P2> {
    match tool {
        Tool::Wall(chain) => chain.last().copied(),
        Tool::Run(_, start) => *start,
        _ => None,
    }
}

/// A room as a see-through solid, drawn over the 3D view's picture in the selection's colour: its outline swept from its
/// bottom to its top (`Model::room_span`), its faces filled faintly and its edges drawn. Nothing of it behind the eye.
/// A selected one stronger than one only shown.
fn room_solid(p: &egui::Painter, (outline, bottom, top): &RoomSolid, selected: bool, screen: &dyn Fn(P3) -> Pos2) {
    let (bottom, top) = (*bottom, *top);
    let n = outline.len();
    if n < 3 || top.partial_cmp(&bottom) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    let low: Vec<Pos2> = outline.iter().map(|q| screen([q.0, q.1, bottom])).collect();
    let high: Vec<Pos2> = outline.iter().map(|q| screen([q.0, q.1, top])).collect();
    if low.iter().chain(&high).any(|q| !q.is_finite()) {
        return;
    }
    let accent = canvas_pal().accent;
    let (alpha, width) = if selected { (34, 1.5) } else { (14, 0.75) };
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha);
    let mut mesh = egui::Mesh::default();
    let mut tri = |a: Pos2, b: Pos2, c: Pos2| {
        let i = mesh.vertices.len() as u32;
        for q in [a, b, c] {
            mesh.colored_vertex(q, fill);
        }
        mesh.add_triangle(i, i + 1, i + 2);
    };
    for [a, b, c] in geom::triangulate(outline) {
        if a.max(b).max(c) < n {
            tri(low[a], low[b], low[c]);
            tri(high[a], high[b], high[c]);
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        tri(low[i], low[j], high[j]);
        tri(low[i], high[j], high[i]);
    }
    p.add(egui::Shape::mesh(mesh));
    let edge = Stroke::new(width, accent);
    p.add(egui::Shape::closed_line(low.clone(), edge));
    p.add(egui::Shape::closed_line(high.clone(), edge));
    for (a, b) in low.iter().zip(&high) {
        p.line_segment([*a, *b], edge);
    }
}

/// Where model point `p` shows on screen, in a view in `rect` through `cam`, `ppp` pixels a point.
fn on_screen(cam: &Camera, rect: Rect, ppp: f32, p: [f64; 3]) -> Pos2 {
    let (x, y, _) = cam.project(p);
    rect.min + vec2(x as f32 / ppp, y as f32 / ppp)
}

/// The view house's menu in the project's 3D view `active`: whether it is in perspective, the active axonometric preset,
/// whether it is the un-oriented default 3D view, and the views of `model` it can be oriented to (`orient::targets`), a
/// level twice, as its floor plan and its ceiling plan, with the one it currently matches. `drawn` is `model` with its links.
pub(crate) fn house_menu(model: &Model, drawn: &Model, active: Option<Id>) -> crate::view_house::Menu {
    use bimcraft_core::orient::{Kind, orient, targets};
    let view = active.and_then(|id| match model.elements.get(id) {
        Some(bimcraft_core::model::Element::View3D(v)) => Some(v),
        _ => None,
    });
    let perspective = view.is_some_and(|v| v.perspective.is_some_and(|p| p.on));
    let azimuth = view.map_or(AZIMUTH, |v| v.azimuth);
    let elevation = view.map_or(ELEVATION, |v| v.elevation);
    let oblique = view.and_then(|v| v.oblique);
    let parallel = view.is_none_or(|v| v.lens().is_none());
    let isometric_elevation = 0.5f64.sqrt().atan().to_degrees();
    let isometric = (azimuth + 45.0).abs() <= 1e-2 && (elevation - isometric_elevation).abs() <= 1e-2;
    let axonometric = if !parallel {
        None
    } else if let Some(kind) = oblique {
        Some(kind.as_str())
    } else if let Some(kind) = view.and_then(|v| v.axonometric) {
        match kind {
            bimcraft_core::model::Axonometric::Isometric if !isometric => Some("free"),
            other => Some(other.as_str()),
        }
    } else if isometric {
        Some("isometric")
    } else {
        Some("free")
    };
    let default_orientation = view.is_none_or(|v| {
        v.camera.is_none()
            && v.oblique.is_none()
            && v.axonometric.is_none()
            && v.section_box.is_none_or(|b| !b.on)
            && (v.azimuth - AZIMUTH).abs() < 1e-6
            && (v.elevation - ELEVATION).abs() < 1e-6
    });
    let boxed = view.and_then(|v| v.section_box.filter(|b| b.on).map(|b| (b.min, b.max)));
    let near_box = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
    let matches = |target: &crate::view_house::Target| match *target {
        crate::view_house::Target::View(id, ceiling) => {
            if oblique.is_some() {
                return false;
            }
            let Some(o) = orient(model, drawn, id, ceiling) else { return false };
            if (azimuth - o.azimuth).abs() >= 1e-6 || (elevation - o.elevation.clamp(-STEEPEST, STEEPEST)).abs() >= 1e-6 {
                return false;
            }
            match o.section_box {
                Some((lo, hi)) => boxed.is_some_and(|(a, b)| near_box(a, lo) && near_box(b, hi)),
                None => true,
            }
        }
        crate::view_house::Target::Look(..) => false,
    };
    let mut views = Vec::new();
    let mut current = None;
    for (kind, id, name) in targets(model, active) {
        let target = crate::view_house::Target::View(id, kind == Kind::CeilingPlan);
        if current.is_none() && matches(&target) {
            current = Some(target);
        }
        views.push((kind, name, target));
    }
    crate::view_house::Menu { perspective: Some(perspective), axonometric, default_orientation, views, current, gizmo: Default::default() }
}

pub(crate) fn rgb(c: Color32) -> Rgb {
    Rgb(c.r(), c.g(), c.b())
}

/// What tests read of a view's picture.
impl Orbit {
    /// The camera the view was last drawn with.
    pub(crate) fn camera(&self) -> Option<Camera> {
        self.camera
    }

    /// How many of the camera's pixels a point of the window is.
    pub(crate) fn pixels(&self) -> f64 {
        f64::from(self.ppp)
    }

    /// The element under pixel `at`, and the point of it there.
    pub(crate) fn under(&self, at: (f64, f64)) -> Option<(Id, P3)> {
        let scene = self.scene.as_ref().map(|(_, s)| s.as_ref());
        let hit = self.picker.as_ref()?.surface(scene, &self.camera?, at)?;
        Some((hit.id, hit.at))
    }
}

impl Orbit {
    /// The scale of the picture on screen, for a test of what a moving camera draws.
    #[cfg(test)]
    pub(crate) fn shown_scale(&self) -> Option<PictureScale> {
        self.shown.as_ref().map(|shot| shot.7)
    }

    /// Whether the card's mesh of the picture on screen draws element `id`: none while there is no mesh.
    #[cfg(test)]
    pub(crate) fn mesh_shows(&self, id: Id) -> Option<bool> {
        let (_, mesh) = self.mesh.as_ref()?;
        mesh.as_ref().ok().map(|m| m.owners.iter().any(|o| o.id == id))
    }

    /// The tints the picture on screen was drawn with: what is lit, under the pointer and greyed.
    #[cfg(test)]
    pub(crate) fn tints_shown(&self) -> Vec<(Id, Rgb)> {
        self.shown.as_ref().map(|s| s.2.clone()).unwrap_or_default()
    }
}

impl Orbit {
    /// A family's view, whose processor picture's texture is called `name`, and whose primary button orbits ([`hand_orbits`](Self::hand_orbits)).
    pub(crate) fn named(name: &'static str) -> Orbit {
        Orbit { name, hand_orbits: true, ..Orbit::default() }
    }

    /// The camera brought to the box from `lo` to `hi`, looking the way it does, with room round it and no closer than a 2 m cube
    /// fills the view.
    pub(crate) fn show(&mut self, lo: P3, hi: P3) {
        let Some(cam) = self.camera else { return };
        let across = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt().max(2000.0);
        let scale = (0.7 * f64::from(cam.width.min(cam.height)) / across).clamp(1e-6, 50.0);
        let target = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
        if scale.is_finite() && target.iter().all(|x: &f64| x.is_finite()) {
            self.camera = Some(Camera { scale, target, ..cam });
        }
    }

    /// Zoom to Fit: all the view shows of its model, from where the camera is, fitted on the worker.
    pub(crate) fn fit(&mut self) {
        if let Some(c) = self.camera {
            self.fit_target = Some(c);
            self.fit_requested = None;
            self.fit_from = None;
        }
    }

    /// Goes where an agent asked, now that there is a camera; and notes the camera it leaves as lent. A frame's picture is prepared,
    /// a fit's included, before this.
    fn go_asked(&mut self) {
        if self.camera.is_none() {
            return;
        }
        match self.asked.take() {
            Some(Asked::Box(lo, hi)) => {
                self.cancel_fit();
                self.glide = None;
                self.show(lo, hi);
                self.lent = self.camera;
            }
            Some(Asked::Fit) => {
                self.glide = None;
                self.fit();
                self.asked = Some(Asked::Fitting);
            }
            Some(Asked::Fitting) if self.fitting() => self.asked = Some(Asked::Fitting),
            Some(Asked::Fitting) => self.lent = self.camera,
            None => {}
        }
    }

    /// Whether `cam` is the one an agent left, whatever size the picture has been given since.
    fn is_lent(&self, cam: &Camera) -> bool {
        self.lent.is_some_and(|l| {
            let now = cam.sized(l.width, l.height, l.lens);
            let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(1.0);
            now.target.iter().zip(l.target).all(|(a, b)| near(*a, b))
                && near(now.azimuth, l.azimuth)
                && near(now.elevation, l.elevation)
                && (now.scale / l.scale - 1.0).abs() <= 1e-6
        })
    }

    /// Whether a fit asked for (Zoom to Fit, Home) is still to come.
    pub(crate) fn fitting(&self) -> bool {
        self.fit_target.is_some()
    }

    /// `cam`, of a picture in `rect` at `ppp` pixels a point, zoomed by the wheel and turned or panned by the middle button (Shift
    /// orbits, Alt and the primary button stand in for it) over `response`, a widget lying over the view's own (Zoom In Region's),
    /// as [`zoom`](Self::zoom) and [`navigate`](Self::navigate) do over the view's, about what `scene` shows. The primary button
    /// alone is that widget's.
    pub(crate) fn wheel_and_middle(
        &mut self,
        ui: &Ui,
        rect: Rect,
        ppp: f32,
        response: &egui::Response,
        cam: Camera,
        scene: Option<&Scene>,
    ) -> Camera {
        let input = Input::read(ui, rect, response, ppp, None, None, self.modifier);
        let cam = self.zoom(ui.ctx(), &input, cam, scene);
        let held = response.dragged_by(PointerButton::Primary) && !input.alt && !input.orbit;
        self.navigate(ui, response, &input, cam, held, false, false, scene).cam
    }

    /// The hand let go: a drag turning or panning the view, or a selection box, ended without its release being seen (the widget
    /// it was over, Zoom In Region's, is gone).
    pub(crate) fn let_go(&mut self) {
        self.drag = None;
        self.before = None;
        self.select = None;
    }

    /// A fit asked for and not yet done, given up: the camera is being set otherwise (Previous Pan/Zoom), and the fit must not
    /// come back over it.
    pub(crate) fn cancel_fit(&mut self) {
        self.fit_worker = None;
        self.fit_target = None;
        self.fit_requested = None;
        self.fit_from = None;
    }

    /// Home: the camera turned to Revit's default orientation and fitted over the model on the worker, through `lens`.
    pub(crate) fn home(&mut self, lens: Option<f64>) {
        if let Some(c) = self.camera {
            self.fit_target = Some(Camera { azimuth: AZIMUTH, elevation: ELEVATION, lens, oblique: None, ..c });
            self.fit_requested = None;
            self.fit_from = None;
        }
    }

    /// What the picture on screen shows at screen point `at` (`input` the frame's), through `cam`.
    pub(crate) fn hit(&self, input: &Input, cam: &Camera, at: Pos2) -> Option<Hit> {
        let (x, y) = input.px(at);
        self.picker.as_ref()?.at(cam, x, y)
    }

    /// The surface the picture shows at `at` through `cam`, and the point on it there; `scene` the one it was drawn from, which
    /// the processor's picture needs.
    pub(crate) fn surface_at(&self, input: &Input, cam: &Camera, at: Pos2, scene: Option<&Scene>) -> Option<Surface> {
        self.picker.as_ref()?.surface(scene, cam, input.px(at))
    }

    /// Whether the hand is turning or panning the view.
    pub(crate) fn turning(&self) -> bool {
        self.drag.is_some()
    }

    /// A face click belongs to the last picture, even while the view house moves the camera.
    pub(crate) fn pick_camera(&self, model: &Arc<Model>, size: (u32, u32)) -> Option<Camera> {
        let shot = self.shown.as_ref()?;
        (Arc::ptr_eq(&shot.0, model) && (shot.1.width, shot.1.height) == size).then_some(shot.1)
    }

    /// Whether the picture on screen is of `model`.
    pub(crate) fn shows(&self, model: &Arc<Model>) -> bool {
        self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, model))
    }

    /// The view in `rect` while its scene or mesh is made, on `p`: the last picture, still at first so that a short wait doesn't
    /// flicker, then faded with `words` over it. With none yet, or with something wrong (`now`), the words at once.
    pub(crate) fn wait(&mut self, ctx: &egui::Context, p: &egui::Painter, card: &crate::gpu::Card, rect: Rect, words: &str, now: bool) {
        p.rect_filled(rect, 0.0, color(render::PAPER));
        let since = *self.waiting_since.get_or_insert_with(std::time::Instant::now);
        let picture = match self.picture_size {
            Some(size) if self.on_card => card.gpu.as_ref().and_then(|g| g.texture()).map(|id| (id, size)),
            Some(size) => self.texture.as_ref().map(|t| (t.id(), size)),
            None => None,
        };
        if let Some((id, size)) = picture {
            p.image(id, Rect::from_min_size(rect.min, size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let shown = Waiting::after(since.elapsed(), picture.is_some(), now);
        self.waiting = Some(shown);
        if shown == Waiting::Quiet {
            ctx.request_repaint_after(WAIT_QUIET);
        } else {
            if shown == Waiting::Faded {
                let c = color(render::PAPER);
                p.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), WAIT_FADE));
            }
            let galley = p.layout_no_wrap(words.to_string(), egui::FontId::proportional(14.0), pal().text);
            let at = rect.center() - galley.size() / 2.0;
            let card = Rect::from_min_size(at, galley.size()).expand2(vec2(12.0, 7.0));
            p.rect(card, 6.0, pal().surface, Stroke::new(1.0, pal().border), StrokeKind::Inside);
            p.galley(at, galley, pal().text);
        }
    }

    /// The box round the scene shown, of every solid in it: none before there is one.
    pub(crate) fn extent(&self) -> Option<(P3, P3)> {
        self.extent.filter(|_| self.scene.is_some())
    }

    /// Whether a worker is making its scene, its fit or its caps.
    pub(crate) fn busy(&self) -> bool {
        use crate::view_worker::Latest;
        self.worker.as_ref().is_some_and(Latest::busy)
            || self.fit_worker.as_ref().is_some_and(Latest::busy)
            || self.cap_worker.as_ref().is_some_and(Latest::busy)
            || self.refine_worker.as_ref().is_some_and(Latest::busy)
            || self.staged_refinement.is_some()
            || self.revision_clouds.busy()
    }

    /// The picture background `b` names, as a texture, made once for each picture.
    fn backdrop_texture(&mut self, ctx: &egui::Context, model: &Model, b: &Background) -> Option<(egui::TextureHandle, [usize; 2])> {
        let id = b.picture()?;
        if let Some((held, texture, size)) = &self.backdrop
            && held == id
        {
            return Some((texture.clone(), *size));
        }
        let (w, h, rgb) = model.images.get(id)?.pixels();
        let image = ColorImage::from_rgb([w, h], rgb);
        let texture = ctx.load_texture(format!("{}-backdrop", self.name), image, TextureOptions::LINEAR);
        self.backdrop = Some((id.to_string(), texture.clone(), [w, h]));
        Some((texture, [w, h]))
    }

    pub(crate) fn placement_drag_active(&self) -> bool {
        self.placement_drag.is_some()
    }

    pub(crate) fn cancel_placement_drag(&mut self) {
        self.placement_drag = None;
    }

    /// Show 3D view `view` of `model` (none: the default `{3D}`). Another view looks as its own graphics say, so the mesh, the
    /// caps and the picture made for the one before are made again; its scene, which no view's graphics change, is kept. The
    /// default view named by its id once it is made is the same view.
    pub(crate) fn show_view(&mut self, model: &Model, view: Option<Id>) {
        let shown = |v: Option<Id>| {
            v.filter(|v| matches!(model.elements.get(*v), Some(bimcraft_core::model::Element::View3D(_)))).or_else(|| model.default_3d())
        };
        if shown(self.view) == shown(view) {
            return;
        }
        self.view = view;
        self.suspend();
        self.unpatch();
        self.requested = None;
        self.requested_card = false;
        self.mesh = None;
        self.picker = None;
        self.shown = None;
        self.caps = None;
        let_go(&mut self.cap_source, None);
        self.caps_requested = None;
        self.cap_worker = None;
    }

    /// What the 3D view it shows looks like, in `model`.
    pub(crate) fn look(&self, model: &Model) -> Look {
        Look::of_3d_view(model, self.view)
    }

    pub(crate) fn suspend(&mut self) {
        self.revision_clouds = revision_clouds::Clouds::default();
        self.pending_tab = None;
        self.dim_witness = None;
        self.handle = None;
        self.wall_end_lock = None;
        self.cancel_placement_drag();
        self.refine_worker = None;
        self.refine_asked = None;
        let_go(&mut self.staged_refinement, None);
        self.still = None;
        self.worker = None;
        self.requested = None;
        self.fit_worker = None;
        self.fit_target = None;
        self.fit_requested = None;
        self.fit_from = None;
        self.fitting = false;
        self.asked = None;
    }

    /// A model that differs from the last only in its section box, or in what the scene doesn't draw (a camera view's camera
    /// written back, a 3D dimension), has its scene and its mesh: a box is asked of them as they are drawn and picked, so there
    /// is nothing to make again, or to wait for.
    fn keep_for_a_new_box(&mut self, model: &Arc<Model>) {
        let Some((before, scene)) = &self.scene else { return };
        if Arc::ptr_eq(before, model) || !bimcraft_core::view3d::scene_kept_in(before, model, self.view) {
            return;
        }
        let scene = Arc::clone(scene);
        self.scene_generation = self.scene_generation.wrapping_add(1);
        self.scene = Some((Arc::clone(model), scene));
        if let Some((held, _)) = &mut self.mesh {
            *held = Arc::clone(model);
        }
        self.requested = Some(Arc::clone(model));
    }

    /// The caps of section box `cut` on `model`: those made already, else asked of the worker (with the solids found for a model
    /// they are still the solids of, so a box moved only cuts its faces again); none until they come back.
    pub(crate) fn caps_for(&mut self, ctx: &egui::Context, model: &Arc<Model>, cut: (P3, P3)) -> Option<Arc<CapPicker>> {
        let refined = self.scene.as_ref().filter(|(m, scene)| Arc::ptr_eq(m, model) && scene.refined_count() > 0).map(|(_, scene)| scene);
        let of = CapOf { model: Arc::clone(model), refined: refined.map(Arc::downgrade) };
        let view = self.view;
        let same =
            |other: &CapOf| other.same_scene(&of) && (Arc::ptr_eq(&other.model, model) || view3d::scene_kept_in(&other.model, model, view));
        if let Some(done) = self.cap_worker.as_ref().and_then(crate::view_worker::Latest::take)
            && done.view == view
            && same(&done.of)
        {
            self.cap_source = Some((done.of.clone(), done.source));
            self.caps = Some((done.of, done.cut, done.caps));
        }
        if let Some((held, c, caps)) = &mut self.caps
            && *c == cut
            && same(held)
        {
            *held = of;
            return Some(Arc::clone(caps));
        }
        if !self.caps_requested.as_ref().is_some_and(|(held, c)| held.same_scene(&of) && Arc::ptr_eq(&held.model, model) && *c == cut) {
            let source = self.cap_source.as_ref().filter(|(held, _)| same(held)).map(|(_, s)| Arc::clone(s));
            let job = CapJob { of: of.clone(), view, source, refined: refined.cloned(), cut };
            self.caps_requested = Some((of, cut));
            if cfg!(test) {
                let done = build_caps(job, &crate::view_worker::Cancel::default())?;
                self.cap_source = Some((done.of.clone(), done.source));
                self.caps = Some((done.of, done.cut, Arc::clone(&done.caps)));
                return Some(done.caps);
            }
            let wake = ctx.clone();
            let worker = self.cap_worker.get_or_insert_with(|| crate::view_worker::Latest::new(build_caps, move || wake.request_repaint()));
            worker.request(job);
        }
        if let Some(worker) = &self.cap_worker {
            // A worker that fails leaves the box hollow, as it was before caps.
            let _ = worker.start();
            let _ = worker.take_error();
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        None
    }

    /// The caps the picture on screen shows, and the scene it was drawn from.
    #[cfg(test)]
    pub(crate) fn caps_shown(&self) -> (Option<Arc<Caps>>, Option<Arc<Scene>>) {
        (self.shown.as_ref().and_then(|s| s.6.clone()), self.scene.as_ref().map(|(_, s)| Arc::clone(s)))
    }

    /// Install a whole snapshot at once, so the picture and its picker cannot refer to different models.
    /// The scene of `model` (and its mesh, for a `card`) made or brought up to date on the worker, and a camera fitted to it
    /// through `lens` while the view has none (a view the user sent home, or opened anew): whether both are ready to draw.
    pub(crate) fn prepare(
        &mut self,
        ctx: &egui::Context,
        model: &Arc<Model>,
        (width, height): (u32, u32),
        lens: Option<f64>,
        card: bool,
    ) -> bool {
        if std::mem::take(&mut self.whole_ready)
            && let Some(done) = self.whole.take()
            && Arc::ptr_eq(&done.model, model)
            && done.view == self.view
        {
            self.install_now(done);
        }
        if let Some(done) = self.worker.as_ref().and_then(crate::view_worker::Latest::take)
            && Arc::ptr_eq(&done.model, model)
            && done.view == self.view
        {
            self.install(done);
        }
        // A cached scene is reusable only for the same model and the same 3D view.
        // Different phases/filters can change hosted-opening and wall-join geometry.
        let current = self.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, model) && self.scene_view == self.view);
        let needs_mesh = card && (!current || !self.mesh.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, model)));
        if (!current || needs_mesh || self.camera.is_none())
            && (!self.requested.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                || (needs_mesh && !self.requested_card)
                // A view refused for the machine's memory says why, and isn't asked again until the model changes.
                || (self.camera.is_none() && !self.fitting && self.loading_error.is_none()))
        {
            // What the machine has free and in all, where it can be read (not in the tests): what a model's whole scene
            // needs is said against it.
            let memory = bimcraft_core::memory::free()
                .zip(bimcraft_core::memory::pressure())
                .map(|(free, p)| Memory { free, room: p.total.saturating_sub(bimcraft_core::memory::used().unwrap_or(0) as u64) });
            let job = SceneJob {
                memory,
                model: Arc::clone(model),
                view: self.view,
                // Do not pass a scene from another view as an already-built scene.
                scene: self
                    .scene
                    .as_ref()
                    .filter(|(m, _)| Arc::ptr_eq(m, model) && self.scene_view == self.view)
                    .map(|(_, s)| Arc::clone(s)),
                // Incremental updates may reuse a scene only when it was built for this same view.
                // A different phase/filter requires a fresh scene, not an update of the previous view.
                from: if current {
                    None
                } else if self.scene_view == self.view {
                    self.base.clone().or_else(|| self.scene.clone()).or_else(|| self.last.clone())
                } else {
                    None
                },
                // An edit on the card is a patch over the scene and mesh made last, while they are of one model
                // and of this view.
                patch_over: if current || !needs_mesh || self.camera.is_none() || self.scene_view != self.view {
                    None
                } else {
                    self.patch_base()
                },
                width,
                height,
                lens,
                card: needs_mesh,
                fit: self.camera.is_none(),
            };
            if !current {
                self.refine_worker = None;
                self.refine_asked = None;
                self.still = None;
                if self.scene_view != self.view {
                    // Another view's scene, mesh and picker are not this view's picture: nothing of them stays drawn.
                    let old = self.scene.take().or_else(|| self.last.take());
                    let_go(&mut self.last, old);
                    let_go(&mut self.mesh, None);
                    self.picker = None;
                    self.shown = None;
                }
                // An edit in the same view: the scene before, its mesh and its picker stay drawn, turned and picked
                // until the worker brings the scene up to date (`install`).
                self.fit_worker = None;
                self.fit_target = None;
                self.fit_requested = None;
                self.fit_from = None;
            }
            self.loading_error = None;
            self.fitting = true;
            if self.hold_build {
            } else if !self.in_background {
                if let Some(done) = build_scene(job, &crate::view_worker::Cancel::default()) {
                    self.install(done);
                }
            } else {
                let wake = ctx.clone();
                let worker =
                    self.worker.get_or_insert_with(|| crate::view_worker::Latest::new(build_scene, move || wake.request_repaint()));
                worker.request(job);
            }
            self.requested = Some(Arc::clone(model));
            self.requested_card = card;
        }
        self.compact(ctx, model, (width, height), lens, card);
        // `fitting`: a job asked for only to stand the view (opened again, its scene made already) is one to start too.
        if (self.fitting || !self.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, model)) || needs_mesh || self.compacting.is_some())
            && let Some(worker) = &self.worker
        {
            if let Err(error) = worker.start() {
                self.loading_error = Some(error);
            }
            if let Some(error) = worker.take_error() {
                self.loading_error = Some(error);
            }
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        // The scene before an edit is drawn until the model's own comes.
        self.camera.is_some() && self.scene.is_some()
    }

    /// The scene and mesh an edit's patch is drawn over: those made last, while the mesh is of the scene's model.
    fn patch_base(&self) -> Option<(Arc<Model>, Arc<Scene>, Arc<Mesh>)> {
        let (model, scene) = self.base.clone().or_else(|| self.scene.clone())?;
        match &self.mesh {
            Some((m, Ok(mesh))) if self.patched.is_some() || Arc::ptr_eq(m, &model) => Some((model, scene, Arc::clone(mesh))),
            _ => None,
        }
    }

    /// The patch let go: the scene and the mesh stand for their own model again, which the next frame makes up to date whole.
    fn unpatch(&mut self) {
        if let Some(base) = self.base.take() {
            if let Some((m, _)) = &mut self.mesh {
                *m = Arc::clone(&base.0);
            }
            let_go(&mut self.scene, Some(base));
            let_go(&mut self.picker, None);
            let_go(&mut self.shown, None);
        }
        let_go(&mut self.patched, None);
        self.patched_at = None;
        self.compacting = None;
        let_go(&mut self.whole, None);
        self.whole_ready = false;
        self.requested = None;
    }

    /// Under a big patch ([`big`]), once editing has paused for [`COMPACT`] (and only on the card, which draws the patch): the
    /// scene of `model` made whole on the worker, from the scene the patch is over, while the patch is drawn.
    fn compact(&mut self, ctx: &egui::Context, model: &Arc<Model>, (width, height): (u32, u32), lens: Option<f64>, card: bool) {
        let Some(patched) = &self.patched else { return };
        if !card {
            self.unpatch();
            return;
        }
        if !big(patched) {
            return;
        }
        let ours = self.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, model));
        if !ours || self.compacting.as_ref().is_some_and(|m| Arc::ptr_eq(m, model)) || self.hold_build {
            return;
        }
        let waited = self.patched_at.map_or(COMPACT, |t| t.elapsed());
        if waited < COMPACT {
            ctx.request_repaint_after(COMPACT - waited);
            return;
        }
        let job = SceneJob {
            memory: None,
            model: Arc::clone(model),
            view: self.view,
            scene: None,
            from: self.base.clone(),
            patch_over: None,
            width,
            height,
            lens,
            card: true,
            fit: false,
        };
        self.compacting = Some(Arc::clone(model));
        if cfg!(test) {
            if let Some(done) = build_scene(job, &crate::view_worker::Cancel::default()) {
                self.install(done);
            }
        } else {
            let wake = ctx.clone();
            let worker = self.worker.get_or_insert_with(|| crate::view_worker::Latest::new(build_scene, move || wake.request_repaint()));
            worker.request(job);
        }
    }

    /// What the worker made for a model, in place: its scene, its mesh if it made one, and its fitted camera if the view has none.
    fn install(&mut self, done: SceneDone) {
        // A mesh for the card while one is drawn there waits to be sent up beside it.
        let drawn = self.camera.is_some() && self.scene.is_some() && matches!(self.mesh, Some((_, Ok(_))));
        if drawn && done.patched.is_none() && matches!(done.mesh, Some(Ok(_))) {
            self.whole = Some(done);
            self.whole_ready = false;
            return;
        }
        self.install_now(done);
    }

    /// What it replaces (a big model's scene, mesh and patch) is let go off the interface's thread.
    fn install_now(&mut self, done: SceneDone) {
        let_go(&mut self.whole, None);
        self.whole_ready = false;
        if self.camera.is_none()
            && let Some(fitted) = done.fitted
        {
            self.camera = Some(fitted);
            self.fitted = Some((fitted.width, fitted.height));
        }
        // What a scene made afresh needs is said again; an edit's keeps what was said.
        if let Some(heavy) = done.heavy {
            self.heavy = heavy;
        }
        self.fitting = false;
        let scene = match done.scene {
            Ok(scene) => scene,
            Err(why) => {
                self.loading_error = Some(why);
                return;
            }
        };
        // An edit's patch over the scene and mesh kept, or the scene made (whole or brought up to date), which lets a patch go.
        if done.patched.is_some() {
            self.patched_at = Some(std::time::Instant::now());
            self.picker = None;
            self.shown = None;
        } else {
            self.patched_at = None;
        }
        let_go(&mut self.patched, done.patched);
        let_go(&mut self.base, done.base);
        self.shadow = done.shadow;
        self.compacting = None;
        match done.mesh {
            Some(mesh) => let_go(&mut self.mesh, Some((Arc::clone(&done.model), mesh))),
            // The mesh of the scene before, kept while this one was made, is of another model.
            None if !self.mesh.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, &done.model)) => let_go(&mut self.mesh, None),
            None => {}
        }
        // The picture and its picker were of the scene before: drawn again from this one.
        if !self.scene.as_ref().is_some_and(|(_, s)| Arc::ptr_eq(s, &scene)) {
            let_go(&mut self.picker, None);
            let_go(&mut self.shown, None);
        }
        self.extent = scene.bounds();
        self.scene_generation = self.scene_generation.wrapping_add(1);
        self.scene_view = done.view;
        let_go(&mut self.scene, Some((done.model, scene)));
        let_go(&mut self.last, None);
    }

    pub(crate) fn prepare_fit(&mut self, ctx: &egui::Context, model: &Arc<Model>) -> Option<String> {
        if self.fit_from.is_some_and(|from| self.camera != Some(from)) {
            self.glide_fit = false;
            self.fit_worker = None;
            self.fit_target = None;
            self.fit_requested = None;
            self.fit_from = None;
        }
        if let Some(done) = self.fit_worker.as_ref().and_then(crate::view_worker::Latest::take)
            && self.fit_requested == Some(done.target)
        {
            if self.camera == Some(done.from)
                && Arc::ptr_eq(&done.model, model)
                && self.scene.as_ref().is_some_and(|(_, scene)| Arc::ptr_eq(scene, &done.scene))
            {
                // After a turn the view house asked for, the fit glides in too.
                if std::mem::take(&mut self.glide_fit) {
                    self.glide = Some(crate::view_house::Glide { from: done.from, to: done.camera, done: 0.0, then_fit: false });
                } else {
                    self.camera = Some(done.camera);
                }
            }
            self.fit_target = None;
            self.fit_requested = None;
            self.fit_from = None;
        }
        let (Some(target), Some(from), Some((_, scene))) = (self.fit_target, self.camera, &self.scene) else { return None };
        if self.fit_requested != Some(target) {
            let job = FitJob { model: Arc::clone(model), view: self.view, scene: Arc::clone(scene), from, camera: target };
            if cfg!(test) {
                if let Some(done) = fit_scene(job, &crate::view_worker::Cancel::default()) {
                    self.camera = Some(done.camera);
                    self.fit_target = None;
                    self.glide_fit = false;
                }
                return None;
            }
            let wake = ctx.clone();
            let worker = self.fit_worker.get_or_insert_with(|| crate::view_worker::Latest::new(fit_scene, move || wake.request_repaint()));
            worker.request(job);
            self.fit_requested = Some(target);
            self.fit_from = Some(from);
        }
        if let Some(worker) = &self.fit_worker {
            if let Err(error) = worker.start() {
                return Some(error);
            }
            if let Some(error) = worker.take_error() {
                self.fit_target = None;
                self.fit_requested = None;
                self.fit_from = None;
                return Some(error);
            }
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        None
    }
    /// The frame's input over the view in `rect` (its navigation bar's corner at `nav`), `response` its widget's: the view house's
    /// widget (left of `nav`, its menu's views asked of `menu` while it is open) and the triad's (left of the house) laid over the
    /// view's first, so a click or a drag on either is its own and the model behind never sees it.
    /// `device` is the 3D mouse's cap, which counts only while the window has focus.
    pub(crate) fn input(
        &mut self,
        ui: &Ui,
        rect: Rect,
        response: &egui::Response,
        nav: crate::view_house::Nav,
        device: Option<crate::spacemouse::Motion>,
        menu: &dyn Fn() -> crate::view_house::Menu,
    ) -> Input {
        // The one gizmo that shows: the house, or the triad where it would stand; each has the same right-click menu.
        self.nav = Some(nav);
        let (asked, house) = match self.gizmo {
            crate::view_house::Gizmo::House => {
                self.triad = Default::default();
                (None, self.house_input(ui, nav.canvas, nav.corner, menu).0)
            }
            crate::view_house::Gizmo::Triad => {
                self.house = Default::default();
                self.triad_input(ui, nav.canvas, nav.corner, menu)
            }
        };
        // A view wider than the largest picture has fewer pixels a point than the screen, so that what is picked in the picture and
        // drawn over it stays on it; the camera counts in them, so what it shows keeps its size on screen as the window widens.
        let screen = ui.ctx().pixels_per_point();
        let ppp = crate::section_worker::density(f64::from(screen), f64::from(rect.width()), f64::from(rect.height()));
        let coarse = ppp / f64::from(screen);
        if coarse != self.coarse {
            let by = coarse / self.coarse;
            for cam in [&mut self.camera, &mut self.fit_target].into_iter().flatten() {
                cam.scale *= by;
            }
            self.coarse = coarse;
        }
        let mut input = Input::read(ui, rect, response, ppp as f32, asked, device, self.modifier);
        input.house = house;
        (self.rect, self.ppp) = (rect, input.ppp);
        input
    }

    /// Where the view house stands in view `rect`, left of `nav` (the navigation bar's corner).
    #[cfg(test)]
    pub(crate) fn house_rect(rect: Rect, nav: Pos2) -> Option<Rect> {
        crate::view_house::rect(rect, nav)
    }

    /// The camera turned to look from `azimuth` and `elevation`, gliding there from `from`, and then fitted over the model.
    pub(crate) fn turn_to(&mut self, from: Camera, azimuth: f64, elevation: f64) {
        let to = Camera { azimuth, elevation: elevation.clamp(-view3d::STEEPEST, view3d::STEEPEST), oblique: None, ..from };
        self.cancel_fit();
        self.glide = Some(crate::view_house::Glide { from, to, done: 0.0, then_fit: true });
    }

    /// The glide under way, a frame on: the camera it gives, or none when there is none. One that arrives fits the model, gliding
    /// again to the fit once it is worked out.
    fn glide_frame(&mut self, ui: &Ui) -> Option<Camera> {
        let mut g = self.glide?;
        let ctx = ui.ctx();
        // As long as the interface's animations take: none where they are off (the tests').
        let length = crate::view_house::GLIDE * f64::from(ui.style().animation_time) / (1.0 / 12.0);
        let dt = ctx.input(|i| f64::from(i.stable_dt)).clamp(0.0, 0.1);
        g.done = if length <= 1e-6 { 1.0 } else { g.done + dt / length };
        let cam = g.at();
        if g.done >= 1.0 {
            self.glide = None;
            if g.then_fit {
                self.camera = Some(g.to);
                self.fit();
                self.glide_fit = true;
            }
            return Some(g.to);
        }
        self.glide = Some(g);
        ctx.request_repaint();
        Some(cam)
    }

    /// `cam` panned by two fingers on a trackpad (turned, with Shift), and zoomed by the wheel and a pinch, a notch (about 50
    /// points) a fifth, toward what the picture on screen shows under the cursor (found in `scene`, the one it was drawn from; none
    /// while it is of another model), else toward the cursor.
    /// Then the 3D mouse's cap moves it, and asks for the next frame.
    pub(crate) fn zoom(&self, ctx: &egui::Context, input: &Input, mut cam: Camera, scene: Option<&Scene>) -> Camera {
        if let Some(at) = input.hover {
            if input.slid != egui::Vec2::ZERO {
                cam = if input.native_turn.unwrap_or(input.shift) {
                    // As Shift and the middle button's drag does: round what is selected, else the point under the pointer.
                    let under = || self.picker.as_ref()?.surface(scene, &cam, input.px(at)).map(|s| s.at);
                    let pivot = self.about.or_else(under).unwrap_or(cam.target);
                    cam.orbit_about(-f64::from(input.slid.x) * 0.4, f64::from(input.slid.y) * 0.4, pivot)
                } else {
                    cam.pan(input.px(at), input.px(at + input.slid))
                };
                ctx.request_repaint();
            }
            let factor = (f64::from(input.wheel) * 0.004).exp() * f64::from(input.pinch);
            if factor.is_finite() && factor != 1.0 {
                let factor = factor.clamp(0.2, 5.0);
                cam = match self.picker.as_ref().and_then(|p| p.surface(scene, &cam, input.px(at))) {
                    Some(s) => cam.zoom_about(factor, s.at),
                    None => cam.zoom(factor, input.px(at)),
                };
                // The wheel and a pinch are one frame of movement: the next frame shows the full picture.
                ctx.request_repaint();
            }
        }
        if let Some(motion) = input.motion {
            cam = crate::spacemouse::navigate(cam, motion, input.frame);
            ctx.request_repaint();
        }
        cam
    }

    /// The hand's drag, from `cam` (zoomed already): Shift and the middle button orbit, 0.4° a point, round the point under the
    /// pointer where the drag began (found in `scene` as [`zoom`](Self::zoom) finds it; the target, where nothing is); the
    /// middle button alone pans. The primary button drags a selection box with `boxes`, and orbits only where
    /// [`hand_orbits`](Self::hand_orbits): the project's 3D view never moves the camera with it. The user's orbit key
    /// (Settings > Graphics; ⌘ on a Mac by default) and the primary button orbit, one key, for a hand with no middle button; Alt
    /// (Option on a Mac) and the primary button are the middle button, as before (#459).
    /// A drag that a view's tool `held` this frame (a grip's) is the tool's. A drag that turns out a `quick` click puts the camera
    /// back. Then a click on the triad's end turns the camera to look from that side. The camera is the view's from here on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn navigate(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        input: &Input,
        mut cam: Camera,
        held: bool,
        boxes: bool,
        quick: bool,
        scene: Option<&Scene>,
    ) -> Nav {
        if response.drag_started()
            && !held
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let (primary, middle) = (response.dragged_by(PointerButton::Primary), response.dragged_by(PointerButton::Middle));
            // The user's orbit key and the primary button turn the view (a hand with no middle button); a Mac's Option and the
            // primary button stand in for the middle button (#459).
            let turns = primary && input.orbit;
            let (primary, middle) = (primary && !input.alt && !turns, middle || (primary && input.alt) || turns);
            if primary && boxes {
                self.select = Some(origin);
            } else if (primary && self.hand_orbits) || middle {
                let orbit = (primary && self.hand_orbits) || input.shift || turns;
                // Round what is selected, while that is in the picture; else round the point under the pointer.
                let pivot = orbit
                    .then(|| self.about.or_else(|| self.picker.as_ref()?.surface(scene, &cam, input.px(origin)).map(|s| s.at)))
                    .flatten();
                self.drag = Some((orbit, origin, pivot));
                self.before = Some(cam);
            }
        }
        // A box egui drags no more, its view left with the button down, is no box when the view comes back.
        if !response.dragged() && !response.drag_stopped() {
            self.select = None;
        }
        let mut selected_box = None;
        if response.drag_stopped()
            && let Some(from) = self.select.take()
            && !quick
            && let Some(to) = input.latest
        {
            selected_box = Some((from, to));
        }
        if let (Some((orbit, last, pivot)), Some(now)) = (self.drag, input.latest)
            && response.dragged()
        {
            let d = now - last;
            let (around, up) = (-f64::from(d.x) * 0.4, f64::from(d.y) * 0.4);
            cam = if orbit { cam.orbit_about(around, up, pivot.unwrap_or(cam.target)) } else { cam.pan(input.px(last), input.px(now)) };
            self.drag = Some((orbit, now, pivot));
        }
        if response.drag_stopped() {
            self.drag = None;
            // A click made on the move: the camera the hand turned meanwhile goes back.
            if let (true, Some(before)) = (quick, self.before.take()) {
                cam = before;
            }
        }
        // A click on one of the triad's ends turns the camera to look from that side (or from the opposite one, if it does already).
        if let Some(Ask::Turn(end)) = input.asked {
            cam = bimcraft_core::triad::turned(cam, end);
        }
        // The hand, the wheel and the triad take the camera from a glide the view house began.
        let moved = self.drag.is_some()
            || input.slid != egui::Vec2::ZERO
            || input.wheel != 0.0
            || input.pinch != 1.0
            || input.motion.is_some()
            || input.asked.is_some();
        match input.house {
            Some(crate::view_house::Ask::Look(azimuth, elevation)) => self.turn_to(cam, azimuth, elevation),
            // A drag on the house orbits round the middle of what the view shows, as the hand's does.
            Some(crate::view_house::Ask::Turn(d)) => {
                self.glide = None;
                let pivot = self.extent().map_or(cam.target, |(lo, hi)| std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0));
                cam = cam.orbit_about(-f64::from(d.x) * 0.4, f64::from(d.y) * 0.4, pivot);
            }
            _ if moved => self.glide = None,
            _ => {}
        }
        if let Some(glided) = self.glide_frame(ui) {
            cam = glided;
        }
        self.camera = Some(cam);
        // The hand, the wheel and the 3D mouse have let the camera be.
        let settled = self.drag.is_none()
            && self.glide.is_none()
            && input.slid == egui::Vec2::ZERO
            && input.wheel == 0.0
            && input.pinch == 1.0
            && input.motion.is_none();
        Nav { cam, settled, selected_box }
    }

    /// Update the refinement for the settled camera before taking the snapshot used to draw.
    pub(crate) fn refine(
        &mut self,
        ctx: &egui::Context,
        model: &Arc<Model>,
        settled: Option<(Camera, Option<(P3, P3)>)>,
        may_swap: bool,
        card: &mut crate::gpu::Card,
        card_ready: bool,
    ) {
        let steady = self.refines && self.scene_view == self.view && self.whole.is_none() && self.fit_target.is_none();
        let job = settled.filter(|_| steady).and_then(|(cam, cut)| {
            let (current, scene) = self.scene.as_ref().filter(|(m, _)| Arc::ptr_eq(m, model))?;
            Some(RefineJob {
                model: Arc::clone(current),
                scene: Arc::clone(scene),
                before: self.base.as_ref().map(|(before, _)| Arc::clone(before)),
                view: self.view,
                at: RefineAt { cam, cut, card: card_ready },
            })
        });
        if self.refine_asked.as_ref().is_some_and(|asked| job.as_ref().is_none_or(|job| !asked.same(job))) {
            self.refine_worker = None;
            self.refine_asked = None;
        }
        if self.staged_refinement.as_ref().is_some_and(|done| job.as_ref().is_none_or(|job| !done.source.same(job)))
            && let Some(done) = self.staged_refinement.take()
        {
            if let (Some(mesh), Some(gpu)) = (&done.mesh, &mut card.gpu) {
                gpu.cancel_upload_for(mesh);
            }
            crate::view_worker::drop_later(done);
        }
        let Some(job) = job else {
            self.still = None;
            return;
        };
        let now = ctx.input(|i| i.time);
        if self.still.is_none_or(|(at, _)| at != job.at) {
            self.still = Some((job.at, now));
        }
        let elapsed = now - self.still.map_or(now, |(_, since)| since);
        if elapsed < SETTLE {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE - elapsed));
            return;
        }
        if self.refine_asked.is_none() {
            let wake = ctx.clone();
            let worker =
                self.refine_worker.get_or_insert_with(|| crate::view_worker::Latest::new(refine_scene, move || wake.request_repaint()));
            worker.request(job.clone());
            self.refine_asked = Some(job.clone());
        }
        if let Some(worker) = &self.refine_worker {
            let _ = worker.start();
            let _ = worker.take_error();
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            if let Some(done) = worker.take().filter(|done| done.source.same(&job)) {
                self.staged_refinement = Some(done);
            }
        }
        if !may_swap {
            if self.staged_refinement.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            return;
        }
        let Some(done) = self.staged_refinement.take() else { return };
        if !cfg!(test)
            && let (Some(mesh), Some(gpu)) = (&done.mesh, card.gpu.as_mut().filter(|_| card_ready))
        {
            if gpu.hold_for(self.slot) {
                self.shown = None;
            }
            if self.mesh.as_ref().and_then(|(_, mesh)| mesh.as_ref().ok()).is_some_and(|old| !gpu.holds_mesh(old)) {
                self.staged_refinement = Some(done);
                return;
            }
            match gpu.preload_refinement(ctx, mesh) {
                Ok(true) => {}
                Ok(false) => {
                    self.staged_refinement = Some(done);
                    return;
                }
                Err(_) => {
                    gpu.cancel_upload_for(mesh);
                    crate::view_worker::drop_later(done);
                    return;
                }
            }
        }
        self.refine_asked = Some(RefineJob { scene: Arc::clone(&done.scene), before: None, ..job });
        self.install_now(SceneDone {
            heavy: None,
            model: Arc::clone(model),
            view: self.view,
            scene: Ok(done.scene),
            fitted: None,
            mesh: done.mesh.map(Ok),
            patched: None,
            base: None,
            shadow: done.shadow,
        });
        if !card_ready {
            let_go(&mut self.mesh, None);
            self.requested = None;
        }
        ctx.request_repaint();
    }

    /// The mesh the card draws the picture from, where the card is `ready` and the mesh is made: put on the card off the
    /// interface's thread first (meanwhile [`OnCard::Loading`]). Check for device loss even when the picture is unchanged.
    pub(crate) fn card_mesh(&mut self, ctx: &egui::Context, card: &mut crate::gpu::Card, ready: bool) -> OnCard {
        let mut failed = card.take_loss().map(card_failed);
        // Another view's mesh on the card is set aside, and this one's brought back: the picture on the card is not this view's.
        if let Some(gpu) = card.gpu.as_mut()
            && gpu.hold_for(self.slot)
        {
            self.shown = None;
        }
        // A scene and mesh held for the card: sent up beside the mesh drawn, and installed the next frame once there.
        let held = match self.whole.as_ref().map(|d| &d.mesh) {
            Some(Some(Ok(next))) if !self.whole_ready => Some(Arc::clone(next)),
            _ => None,
        };
        match (card.gpu.as_mut().filter(|_| !cfg!(test)), &held) {
            // An error: no room for both, so it is sent up in place of the one drawn, as any mesh is.
            (Some(gpu), Some(next)) => self.whole_ready |= gpu.preload(ctx, Some(next)).unwrap_or(true),
            (Some(_), None) => {}
            (None, _) => self.whole_ready |= held.is_some(),
        }
        if self.whole_ready {
            ctx.request_repaint();
        }
        let mut mesh = match (ready && card.gpu.is_some()).then(|| self.mesh.as_ref().map(|(_, m)| m)).flatten() {
            Some(Ok(mesh)) => Some(Arc::clone(mesh)),
            _ => None,
        };
        if let (Some(mesh_to_upload), Some(gpu)) = (mesh.as_ref(), card.gpu.as_mut())
            && !cfg!(test)
        {
            match gpu.prepare_upload(ctx, mesh_to_upload) {
                Ok(true) => {}
                Ok(false) => return OnCard::Loading,
                Err(e) => {
                    failed = Some(card_failed(card.give_up(e)));
                    mesh = None;
                }
            }
        }
        if self.whole.is_none()
            && self.staged_refinement.is_none()
            && let Some(gpu) = &mut card.gpu
        {
            let _ = gpu.preload(ctx, None);
        }
        // Why not, where the mesh says; a card that failed keeps what it said.
        if !card.failed {
            let why = (card.wanted && mesh.is_none()).then(|| self.mesh.as_ref().and_then(|(_, m)| m.as_ref().err().cloned())).flatten();
            if card.note != why {
                card.note = why;
            }
        }
        OnCard::Ready(mesh, failed)
    }

    /// How many points of the scans' indexes the picture draws at most: the user's, else the card's or the processor's.
    fn nodes_most(&self, on_card: bool) -> usize {
        self.detail_most.map_or(if on_card { DETAIL_CARD } else { DETAIL_PROCESSOR }, |n| n as usize)
    }

    /// The nodes of `model`'s indexed scans streamed for the picture through `cam` (`stream.rs`): ranked again as the camera, the
    /// model or the look changes, read by the loaders, and on the card (`gpu`, drawing `mesh`) sent up a few a frame. What the
    /// picture is drawn with: on the card, the version of the nodes it draws; on the processor, how many nodes have come in for
    /// it. Nothing at all where no scan has its index open.
    fn stream_nodes(
        &mut self,
        ctx: &egui::Context,
        model: &Arc<Model>,
        cam: Camera,
        reboxed: Option<(P3, P3)>,
        mesh: Option<&Arc<Mesh>>,
        gpu: Option<&mut crate::gpu::Gpu>,
    ) -> Option<(bool, u64)> {
        if !crate::stream::Stream::wanted_in(model) {
            self.stream.reset();
            if let Some(gpu) = gpu {
                gpu.node_packing(None);
            }
            return None;
        }
        let view = self.view;
        match (mesh, gpu) {
            (Some(mesh), Some(gpu)) => {
                let most = self.nodes_most(true);
                // Another view's nodes were on the card since: those held of this one's are gone with them.
                if gpu.node_packing(self.stream.pack()) {
                    self.stream.ask_again();
                }
                self.stream.frame(ctx, model, view, &cam, reboxed, most, crate::stream::On::Card(mesh), &|k| gpu.has_node(k));
                gpu.node_packing(self.stream.pack());
                let (ready, wanted) = self.stream.waiting();
                gpu.upload_nodes(ready, wanted, crate::stream::FRAME_BYTES);
                if self.stream.busy() {
                    ctx.request_repaint();
                }
                Some((true, gpu.draw_nodes(self.stream.wanted())))
            }
            _ => {
                let most = self.nodes_most(false);
                self.stream.frame(ctx, model, view, &cam, reboxed, most, crate::stream::On::Processor, &|_| false);
                Some((false, self.stream.shown(ctx)))
            }
        }
    }

    /// The picture of `shot` on `p`, over the view's ground: drawn on the card from `mesh` where there is one, else on the
    /// processor, and with it what picks in it ([`Picker`]). It is drawn again only where what it shows has changed; the work
    /// plane's marks alone are laid again over it as it was. A card that fails is given up and the processor draws: what to say.
    pub(crate) fn paint(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        card: &mut crate::gpu::Card,
        mesh: Option<&Arc<Mesh>>,
        shot: Shown<'_>,
    ) -> Option<Status> {
        let Shown { model, scene, cam, tints, marks: plane_marks, dragged: reboxed, cut: boxed, caps: cap_picker, scale } = shot;
        let caps = cap_picker.as_deref().map(|picker| Arc::clone(picker.caps()));
        // The card draws the view's own size; only the processor's picture is made at `scale`.
        let scale = if mesh.is_some() && card.gpu.is_some() { PictureScale::Full } else { scale };
        let mut failed = None;
        // What shows where nothing is drawn: the card leaves it clear and it is painted under, the processor paints it in.
        let backdrop = crate::background::of(model, self.view);
        if let Some(gpu) = card.gpu.as_mut() {
            gpu.see_through = !backdrop.is_none();
        }
        // The nodes of indexed scans streamed in as the camera moves: drawn with the mesh on the card, or by the processor.
        let on_card = mesh.filter(|_| card.gpu.is_some());
        let nodes = self.stream_nodes(ctx, model, cam, reboxed, on_card, card.gpu.as_mut());
        let same_nodes = self.painted_nodes == nodes;
        // The ground, which a canvas colour of the user's changes without making the drawing dark or light.
        let dark = color(render::PAPER);
        let same_caps = |held: &Option<Arc<Caps>>| match (held, &caps) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !matches!(&self.shown, Some((m, c, t, k, g, b, h, s)) if Arc::ptr_eq(m, model) && *c == cam && t.as_slice() == tints && *k == dark && *g == mesh.is_some() && *b == reboxed && same_caps(h) && *s == scale && same_nodes)
        {
            self.painted_nodes = nodes;
            // The card's picture, if it makes one; the processor's if not, and if the card fails it for good.
            let (mut drawn, mut exact) = (false, true);
            if let (Some(mesh), Some(gpu)) = (mesh, card.gpu.as_mut()) {
                gpu.swapped_ink = crate::style::canvas_dark();
                plane_marks.clone_into(&mut gpu.marks);
                // The model's box, whichever the mesh was made under.
                let cut = reboxed.or(boxed);
                // An edit's patch over this mesh, drawn and picked with it.
                let patched = self.patched.as_ref().filter(|p| Arc::ptr_eq(&p.base, mesh));
                gpu.set_patch(patched);
                // The view's light as the model has it now: the mesh may have been made under another.
                let look = self.look(model);
                gpu.light = Some(look.lit());
                // Its shadows, from the map the worker made with the scene or the patch: none while the view casts none.
                gpu.shadow = self.shadow.clone().filter(|_| look.casts_shadows());
                match gpu.draw_capped(mesh, &cam, tints, rgb(color(render::PAPER)), cut, caps.as_ref()) {
                    Ok(whole) => {
                        self.picker = Some(match patched {
                            Some(p) => Picker::Patched(Arc::clone(p), tints.to_vec(), cut, cap_picker.clone()),
                            None => Picker::Mesh(Arc::clone(mesh), tints.to_vec(), cut, cap_picker.clone()),
                        });
                        self.marked = Some(plane_marks.to_vec());
                        (drawn, exact) = (true, whole);
                    }
                    Err(e) => {
                        failed = Some(card_failed(card.give_up(e)));
                    }
                }
            }
            self.on_card = drawn;
            if !drawn {
                // As the view shown says: what it hides, and the colours it draws in.
                let look = self.look(model);
                let look = if reboxed.is_some() { look.dragging_section_box(reboxed) } else { look };
                // The nodes the indexes' cache holds of those the picture wants; the loaders read the rest.
                let detail = nodes.map(|_| view3d::scan_detail(model, &cam, &look, self.nodes_most(false), false)).unwrap_or_default();
                let mut image = scene.render_detailed_scaled(&cam, tints, &look, &detail, scale);
                // Caps, marks and picking are the full picture's: a stand-in while the camera moves is only for showing.
                if scale.is_full()
                    && let Some(caps) = &caps
                {
                    image.capped(&cam, caps, tints, &look);
                }
                backdrop.paint(&mut image, &model.images, &cam);
                // The model shaded as ever, on the theme's ground: only the background is paper white.
                let ground = color(render::PAPER);
                let (rgba, _) = image.rgba.as_chunks::<4>();
                // Hidden line and wireframe are drawn as a section is, dark in the dark theme: paper and ink swap.
                let lines = look.style() != VisualStyle::Shaded;
                let shown: Vec<u8> = rgba
                    .iter()
                    .flat_map(|&[r, g, b, _]| {
                        match [r, g, b] {
                            _ if lines => color(Rgb(r, g, b)),
                            [255, 255, 255] => ground,
                            _ => Color32::from_rgb(r, g, b),
                        }
                        .to_array()
                    })
                    .collect();
                // The work plane is laid over it below.
                (self.unmarked, self.marked) = (Some(shown), None);
                self.picker = Some(Picker::Image(image));
                // Half is a stand-in while the camera moves, not the view's own picture.
                exact = scale.is_full();
            }
            let scale = if drawn { PictureScale::Full } else { scale };
            // A picture that stands in, or whose exact surfaces are on their way, is drawn again next frame until it is exact.
            // A half picture is kept, so holding the camera still does not draw it again; once the camera rests, the stored
            // scale no longer matches and the full picture is drawn once.
            self.shown = (exact || !drawn).then(|| (Arc::clone(model), cam, tints.to_vec(), dark, drawn, reboxed, caps.clone(), scale));
            // The card's stand-in asks again until its exact surfaces come. A half picture asks nothing: the input that moved
            // the camera brings the frame that draws the full one, and a still half picture must not keep the window repainting.
            if !exact && drawn {
                ctx.request_repaint();
            }
        }
        // The work plane laid over the picture again where only it has changed (the patch lit, Show turned on): over the
        // processor's picture as it was before, or by the card, which draws the surfaces it has again only if it must.
        if self.marked.as_deref() != Some(plane_marks) {
            if self.on_card {
                if let (Some(mesh), Some(gpu)) = (mesh, card.gpu.as_mut()) {
                    plane_marks.clone_into(&mut gpu.marks);
                    if let Err(e) = gpu.draw_capped(mesh, &cam, tints, rgb(color(render::PAPER)), reboxed.or(boxed), caps.as_ref()) {
                        failed = Some(card_failed(card.give_up(e)));
                        self.shown = None;
                        ctx.request_repaint();
                    }
                }
            } else if let (Some(Picker::Image(image)), Some(base)) = (&self.picker, &self.unmarked) {
                // The work plane's marks are in the view's pixels: on a half picture they would land at the wrong scale, and
                // the picture is only shown until the camera rests, when the full one takes them again.
                let full = image.is_full();
                let rgba = if full {
                    let mut rgba = base.clone();
                    image.mark(&mut rgba, &cam, plane_marks);
                    rgba
                } else {
                    base.clone()
                };
                let pixels = rgba.as_chunks::<4>().0.iter().map(|&[r, g, b, _]| Color32::from_rgb(r, g, b)).collect();
                let pixels = ColorImage::new([image.width as usize, image.height as usize], pixels);
                // A half picture is stretched over the view, so its texels blend rather than step.
                let options = if full { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                match &mut self.texture {
                    Some(t) => t.set(pixels, options),
                    None => self.texture = Some(ctx.load_texture(self.name, pixels, options)),
                }
            }
            self.marked = Some(plane_marks.to_vec());
        }
        (self.waiting, self.waiting_since) = (None, None);
        let rect = self.rect;
        self.picture_size = Some(rect.size());
        if self.on_card && !backdrop.is_none() {
            let picture = self.backdrop_texture(ctx, model, &backdrop);
            // The horizon of elevation 0, on screen, as the camera shows it.
            let horizon = (bimcraft_core::view3d::background::horizon_y(&cam) / f64::from(self.ppp)) as f32 + rect.top();
            crate::background::paint(p, rect, &backdrop, picture.as_ref().map(|(t, s)| (t, *s)), color(render::PAPER), Some(horizon));
        } else {
            p.rect_filled(rect, 0.0, color(render::PAPER));
        }
        let shown = if self.on_card { card.gpu.as_ref().and_then(|g| g.texture()) } else { self.texture.as_ref().map(|t| t.id()) };
        if let Some(id) = shown {
            p.image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        failed
    }
}

impl BimApp {
    /// Where model point `p` shows on screen, in the 3D view as last shown.
    pub fn screen3(&self, p: P3) -> Pos2 {
        let o = &self.orbit;
        match o.camera {
            Some(c) => {
                let (x, y, _) = c.project(p);
                o.rect.min + vec2(x as f32 / o.ppp, y as f32 / o.ppp)
            }
            None => o.rect.center(),
        }
    }

    /// Where point `p` of the family open shows on screen, in its {3D} as last shown (its axes are the scratch model's).
    pub fn family_screen3(&self, p: P3) -> Option<Pos2> {
        let o = &self.active_family()?.orbit;
        o.camera.map(|c| on_screen(&c, o.rect, o.ppp, p))
    }

    /// Zoom to Fit: all the view shows of the model, from where the camera is.
    pub(crate) fn fit3d(&mut self) {
        self.orbit.fit();
    }

    /// Paint (PT): the face clicked of element `id` takes the material in the Options Bar, or with `remove` loses its paint.
    pub(crate) fn paint_face(&mut self, id: bimcraft_core::model::Id, face: Option<&'static str>, remove: bool) {
        let Some(face) = face else {
            self.status = Status { text: crate::lang::t("there's no face to paint there").into(), error: true, folders: Vec::new() };
            return;
        };
        let material = match (remove, self.painting()) {
            (true, _) => serde_json::Value::Null,
            (false, Some(n)) => json!(n),
            (false, None) => return,
        };
        self.run("paint", json!({"id": id, "face": face, "material": material}));
    }

    /// Paint or Remove Paint clicked in a section or an elevation on surface `on`, which paint names `face`: empty where it has no
    /// name for it, none on a cut. A component's face where its family names one, else the element's. Says what it did, as the
    /// view may not show it: it draws a surface's pattern, not its colour.
    pub(crate) fn paint_seen(&mut self, m: &Model, on: view3d::Surface, face: Option<&'static str>) {
        let remove = self.tool == Tool::Unpaint;
        let Some(face) = face else {
            let text = t("The section cuts it there, and a cut has no face to paint: click a face it shows beyond the line.");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        };
        let before = self.session.history().len();
        // A face of no form of its family (an adaptive component's, an imported mesh's) takes paint on the whole of it.
        match m.component_face(on.id, on.at, on.normal).filter(|at| !at.form.is_nil()) {
            Some(at) => self.paint_component_face(on.id, at, remove),
            None => self.paint_face(on.id, Some(face).filter(|f| !f.is_empty()), remove),
        }
        if self.session.history().len() == before {
            return;
        }
        let text = match self.painting() {
            _ if remove => t("The paint is off that face.").to_string(),
            Some(name) if bimcraft_core::render::paint_shows_in_section(&self.session.model, &name) => {
                tf("Painted with {}.", &[name.as_str()])
            }
            Some(name) => tf(
                "Painted with {}. It has no surface pattern, which is all this view shows of a material: a 3D view shows its color.",
                &[name.as_str()],
            ),
            None => return,
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// Paint (PT) on component `id`: the face `at` of it clicked takes the material in the Options Bar, painted on the shared
    /// nested instance it is part of where it is one's; with `remove`, that face's paint comes off, or, where it has
    /// none of its own, the whole component's, as Remove Paint took off before.
    pub(crate) fn paint_component_face(&mut self, id: bimcraft_core::model::Id, at: bimcraft_core::paint::FaceAt, remove: bool) {
        let model = Arc::clone(&self.session.model);
        if model.component_nested_cut_face(id, &at) {
            return;
        }
        // An imported object's material parts can have form GUIDs after a library sync. They still
        // belong to one imported object, so a click paints the whole component as before.
        if let Some(bimcraft_core::model::Element::Component(c)) = model.elements.get(id)
            && model.families.get(&c.family).and_then(|f| f.family_at(&at.nested)).is_some_and(|f| f.source.is_some())
        {
            self.paint_face(id, Some("all"), remove);
            return;
        }
        let Some((target, rest)) = model.face_owner(id, &at.nested) else { return };
        let own = matches!(model.elements.get(id), Some(bimcraft_core::model::Element::Component(c))
            if c.face_paint.iter().any(|p| p.form == at.form && p.nested == at.nested && p.face == at.face));
        if remove && !own {
            self.paint_face(id, Some("all"), true);
            return;
        }
        let material = match (remove, self.painting()) {
            (true, _) => serde_json::Value::Null,
            (false, Some(n)) => json!(n),
            (false, None) => return,
        };
        let mut params = json!({"id": target, "form": at.form, "face": at.face, "material": material});
        if !rest.is_empty() {
            params["nested"] = json!(rest);
        }
        self.run("paint", params);
    }

    /// A drawing tool's click in the 3D view, its point `q` on work plane `plane`: the Wall tool's next point, its walls going
    /// on the plane's level with their base on the plane (`place`, as in a plan); a run's start, then its end, each as high
    /// as the face it was clicked on (a brace, from one face up to another); a column, a structural column, a footing or a
    /// component standing on the plane.
    fn draw3d(&mut self, q: P3, plane: CursorPlane) {
        let at = P2(q[0], q[1]);
        let m = Arc::clone(&self.session.model);
        match self.tool.clone() {
            Tool::Wall(_) => {
                self.orbit.wall_base = Some(plane.offset);
                self.place(plane.level, at);
                self.orbit.wall_base = None;
            }
            Tool::Run(_, start) => {
                // Its start's plane, where it was clicked here; else the end's.
                let from = self.orbit.plane.filter(|(p, _)| Some(*p) == start).map_or(plane, |(_, p)| p);
                let micron = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
                self.place_run_lifted(from.level, at, (from.offset, micron(plane.z - m.elevation(from.level))));
            }
            Tool::Column => self.place_column(plane.level, at, plane.offset),
            Tool::Stand(category) => self.place_stand_lifted(plane.level, at, category, plane.offset),
            Tool::Component | Tool::Fixture(_) => {
                if self.placing_annotation().is_some() {
                    self.status = Status {
                        text: t("Annotation symbols go on a sheet or a flat view: open one from the Project Browser.").into(),
                        error: true,
                        folders: Vec::new(),
                    };
                } else if self.placing_detail_item().is_some() {
                    self.status = Status {
                        text: t("Detail items go in a plan, a section, an elevation or a callout: open one from the Project Browser.")
                            .into(),
                        error: true,
                        folders: Vec::new(),
                    };
                } else if let Some((family, ty)) = self.placing() {
                    let p = json!({"family": family, "type": ty, "at": [at.0, at.1], "level": plane.level, "offset": plane.offset,
                                   "angle": self.component_angle});
                    if !self.place_on_the_ground(&p, m.ground_of(plane.on)) {
                        self.place_component(p, plane.z);
                    }
                }
            }
            _ => {}
        }
        self.orbit.plane = Some((at, plane));
    }

    /// The Aligned Dimension tool's click in the 3D view at pixel `at` through `cam`, `r` what it picks there: its first and
    /// second references, then where its line goes, which places it (`dimension_3d`) and says how long it is.
    fn dim3_click(&mut self, cam: &Camera, at: (f64, f64), r: Option<Ref3>) {
        let picks = std::mem::take(&mut self.orbit.dim3);
        match (picks.as_slice(), r) {
            (&[a, b], _) => {
                let (p, q) = bimcraft_core::dims3d::ends([a, b]);
                let Some(on) = bimcraft_core::dims3d::line_through(cam, p, q, at) else {
                    self.status = Status {
                        text: t("The view runs along the dimension: turn it to place its line.").into(),
                        error: true,
                        folders: Vec::new(),
                    };
                    self.orbit.dim3 = picks;
                    return;
                };
                let mut params = json!({"refs": [a, b], "at": on.map(f64::round)});
                if let Some(v) = self.active_3d() {
                    params["view"] = json!(v);
                }
                if let Some(made) = self.run("dimension_3d", params) {
                    let long = self.session.model.with_unit(made["length"].as_f64().unwrap_or(0.0));
                    self.status = Status { text: tf("Aligned dimension: {}", &[&long]), error: false, folders: Vec::new() };
                }
            }
            (_, None) => {
                self.status = Status {
                    text: t("Pick a corner, an edge or a face of the model to dimension.").into(),
                    error: true,
                    folders: Vec::new(),
                };
                self.orbit.dim3 = picks;
            }
            (_, Some(r)) => {
                self.orbit.dim3 = picks;
                self.orbit.dim3.push(r);
            }
        }
    }

    /// What the tool on needs under the cursor in the 3D view and found none of there: a level face to stand on or to take
    /// its points on.
    fn needs_face(&self) -> String {
        let title = match &self.tool {
            Tool::Wall(_) => Some(msg!("Place Wall")),
            Tool::Column => Some(msg!("Place Column")),
            Tool::Run(..) | Tool::Stand(_) => crate::structure::title(&self.tool),
            Tool::Component => Some(msg!("Place Component")),
            Tool::Fixture(key) => crate::mep::fixture(key).map(|f| f.title),
            _ => None,
        };
        let title = title.map(t).unwrap_or_default();
        if matches!(self.tool, Tool::Wall(_) | Tool::Run(..)) {
            tf(
                "{}: in the 3D view its points go on a level face (the top of a floor, a column, a flat roof or a level): point at one",
                &[title],
            )
        } else {
            tf(
                "{}: in the 3D view it stands on a level face (the top of a floor, a flat roof or a level) or on a toposolid: point at one",
                &[title],
            )
        }
    }

    /// The 3D view, filling `ui`.
    pub(crate) fn view3d(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.canvas.track(ui, &response);
        self.press_connector(ui, &response, &|q| P2(q[0], q[1]));
        // What the hand, the wheel, the 3D mouse and the navigation triad did; what the triad asks for is done below. The 3D
        // mouse's cap, while it is held off rest (`spacemouse.rs`), moves the camera when this is the active view and the window
        // has focus; a 3D view drawn beside the active one it leaves alone, as the hand does.
        let nav_corner = self.nav_corner(rect);
        let device = self.space_mouse.as_ref().and_then(crate::spacemouse::SpaceMouse::motion).filter(|_| !self.passive);
        // The view house's menu: the project's views to orient to, and whether the view is in perspective.
        let active = self.active_3d();
        let views_model = Arc::clone(&self.session.model);
        let drawn = self.session.seen();
        let gizmo = self.gizmos.project;
        self.orbit.gizmo = gizmo;
        let menu = move || crate::view_house::Menu { gizmo, ..house_menu(&views_model, &drawn, active) };
        let nav = crate::view_house::Nav { canvas: rect, corner: nav_corner };
        let mut input = self.orbit.input(ui, rect, &response, nav, device, &menu);
        // The press or the wheel that made a floating 3D view the active one is its own, its widget a frame too new to be hit.
        if input.hover.is_none() && self.canvas.woken(ui) {
            input.hover = ui.input(|i| i.pointer.hover_pos()).filter(|at| rect.contains(*at));
        }
        // Fly mode: the keys fly it, the mouse turns it and the wheel sets the speed (`fly.rs`); a dialog keeps the keys.
        let flying = self.orbit.fly.is_some() && !self.passive;
        let fly_keys = if flying && !self.keys_taken(ui.ctx()) { crate::fly::Keys::held(ui.ctx()) } else { crate::fly::Keys::default() };
        let fly_look = if flying { crate::fly::look(ui.ctx()) } else { egui::Vec2::ZERO };
        let fly_wheel = if flying { input.slid.y + input.wheel } else { 0.0 };
        let input = if flying { Input { slid: egui::Vec2::ZERO, wheel: 0.0, pinch: 1.0, ..input } } else { input };
        let Input { ppp, size: (w, h), hover, wheel, pinch, shift, latest, asked, .. } = input;
        let px = |p: Pos2| input.px(p);
        let mut model = self.view_model();
        // A release can arrive while the renderer is still building the previous pointer position.
        // Handle capture first, then draw the validated trial through the existing scene worker.
        let placement_captured = self.orbit.placement_drag_active();
        if let Some(mut drag) = self.orbit.placement_drag.take()
            && self.tool == Tool::Modify
            && self.selection == [drag.id]
            && Arc::ptr_eq(&drag.base, &model)
            && ui.input(|i| i.focused)
            && let (Some(camera), Some(now)) = (self.orbit.camera, crate::canvas::primary_release(ui).or(latest))
        {
            // Native pointer events carry the modifiers at mouse-up, even when keyboard
            // and mouse changes are grouped into one frame.
            drag.update(&camera, px(now), click_modifiers(ui).shift, &self.session);
            self.status = match drag.model() {
                Err(reason) => Status { text: reason.clone(), error: true, folders: Vec::new() },
                Ok(_) => Status::default(),
            };
            if ui.input(|i| i.pointer.primary_released()) {
                if rect.contains(now)
                    && let Some((cmd, params)) = drag.commit()
                {
                    self.run(cmd, params);
                    model = self.view_model();
                }
            } else if ui.input(|i| i.pointer.primary_down()) {
                if let Ok(preview) = drag.model() {
                    model = Arc::clone(preview);
                }
                self.orbit.placement_drag = Some(drag);
            }
        }
        // What a click of a tool that picks by the camera would do under the cursor.
        let on_view = hover.filter(|at| rect.contains(*at)).map(px);
        if !placement_captured {
            self.dormer_hover_3d(on_view);
        }
        // What it finds is every pane's: a 3D view beside the active view leaves it alone.
        if !placement_captured && !self.passive {
            self.camera_hover_3d(&model, on_view);
        }
        // Move, Copy, Rotate, Mirror and Level: the point a click takes.
        let edit_point = self.edit_point(&model, on_view, shift);
        let editing = self.edits_3d();
        // An Edit Boundary begun here: its lines on the element's plane, a drag from a picked one's end holding its grip.
        let sketch_z = self.sketch_surface();
        let last = self.orbit.camera.map(|c| Camera { width: w, height: h, ..c });
        let held = self.sketch3d_grab(ui, &response, sketch_z.zip(last).map(|(surface, cam)| Plane { cam, rect, ppp, surface }));
        // Pick in View, taking the work plane's surface or points: clicks are its, not the selection's.
        let picking = self.work_plane_picking().is_some();
        // The work plane's patch, in Modify while nothing is sketched: a click on it opens the Work Plane dialog.
        let patch = (self.tool == Tool::Modify && self.sketch.is_none() && self.roof_edge_edit.is_none() && !picking)
            .then(|| self.work_plane_ring(last, rect, ppp))
            .flatten();
        let (modify, demolish, selection) = (self.tool == Tool::Modify, self.tool == Tool::Demolish, self.selection.clone());
        let (paint, unpaint) = (self.tool == Tool::Paint, self.tool == Tool::Unpaint);
        let attaching = self.tool == Tool::Attach;
        // Join Roofs: the roof selected, which runs into the one clicked.
        let joining = if self.tool == Tool::JoinRoofs { self.selected_roof() } else { None };
        // Excavate picks what digs the ground in the 3D view as in a plan.
        let digging = match &self.tool {
            Tool::Excavate(ground, _) => Some(*ground),
            _ => None,
        };
        // A Site tool that takes points of the ground takes them here too; the points it holds are marked.
        let site_tool = self.site_tool_3d() && sketch_z.is_none();
        let site_marks = if site_tool { self.site_marks_3d() } else { Vec::new() };
        // Trim/Extend in the 3D view takes walls as a plan does, at the point of the face clicked.
        let trimming = matches!(self.tool, Tool::Trim(_) | Tool::TrimTo { .. }) && self.sketch.is_none();
        let trim_first = match self.tool {
            Tool::Trim(Some((first, _))) | Tool::TrimTo { boundary: Some(first), .. } => Some(first),
            _ => None,
        };
        // The floor being shaped, with Shape Editing's tools: its points and corners where its top is, which Modify Sub
        // Elements' grips drag up or down; Add Point and Add Split Line click on its top.
        let shaping = self.shaping().and_then(|id| model.shapeable(id).ok());
        let lifting = shaping.is_some() && self.tool == Tool::ModifySubElements;
        let split_start = match self.tool {
            Tool::AddSplitLine(start) => start,
            _ => None,
        };
        let adding = shaping.is_some() && matches!(self.tool, Tool::AddPoint | Tool::AddRemovePoint | Tool::AddSplitLine(_));
        // How high above the level a click would land: Add Point's point as the Options Bar says, a split line's end on the top.
        let (point_tool, along) = (self.tool == Tool::AddPoint, self.shape_along);
        let (add_remove, add_remove_z) =
            (self.tool == Tool::AddRemovePoint, model.units.parse(self.site.points_elevation.trim()).unwrap_or(0.0));
        let offset = model.units.parse(&self.shape_offset).unwrap_or(0.0);
        let typed_z = model.units.parse(&self.shape_z);
        let base = self.shape_base;
        // Modify Sub Elements' selection, shown only while it's on.
        let picked = if self.tool == Tool::ModifySubElements { self.shape_picked.clone() } else { Vec::new() };
        let shaped = self.shaping();
        // Its marks, what can be picked of it and its contours, kept while the model stays; and how high its top lies.
        let kept = shaped.zip(shaping.as_ref()).map(|(id, f)| self.shape_cache.marks(&model, id, f));
        let tops = shaping.as_ref().map(|f| model.shape_tops(f));
        // Where the floor's top is over plan point `q`; an edge's middle, between its ends.
        let top_at = |q: P2| -> Option<P3> { Some([q.0, q.1, tops.as_ref()?(q)]) };
        let anchor = |ends: &[P2]| -> Option<P3> {
            let tops: Vec<P3> = ends.iter().filter_map(|q| top_at(*q)).collect();
            let n = tops.len().max(1) as f64;
            (!tops.is_empty()).then(|| [0, 1, 2].map(|k| tops.iter().map(|t| t[k]).sum::<f64>() / n))
        };
        // The 3D view on screen: a camera view stands where its camera looks from; the default is fitted over the model,
        // and its lens is the one it is seen through.
        let active = self.active_3d();
        let three_d = active.and_then(|id| match self.session.model.elements.get(id) {
            Some(bimcraft_core::model::Element::View3D(v)) => Some(v),
            _ => None,
        });
        let lens = three_d.and_then(bimcraft_core::model::View3D::lens);
        let stored = three_d.and_then(|v| v.camera);
        // A parallel camera without a stored framing, or an oblique preset without one, has its scale fitted over the
        // visible clipped model by the worker; everything else stored is installed directly.
        let installed_camera = three_d.and_then(|v| {
            if v.lens().is_none() && v.parallel_frame.is_none() && (v.active_camera().is_some() || v.oblique.is_some()) {
                None
            } else {
                bimcraft_core::view3d::placed_camera(v, w, h)
            }
        });
        let snaps = self.snaps_now();
        let route = self.route_in_space(&self.session.model, active);
        // The points a drawing tool's next snaps from (guides, perpendiculars), as in a plan.
        let from: Vec<P2> = match (&self.tool, self.shape()) {
            (Tool::Wall(chain), crate::draw::Shape::Line) => chain.clone(),
            (Tool::Wall(chain), _) if chain.len() < 2 => chain.clone(),
            (Tool::Run(_, start), _) => start.iter().copied().collect(),
            _ => Vec::new(),
        };
        // Place on Face: the Component tool placing a work plane-based family on the face clicked.
        let placing_on_face =
            matches!(self.tool, Tool::Component) && (self.placing_sprinkler() || self.placing_valve() || self.placing_on_a_face());
        // Site's points the view shows, and which is selected: read before the view's state is borrowed.
        let shown_points = self.points_in_3d();
        // A sweep or a fascia picked is lit alone, over its wall or its roof (`sweep_edit.rs`, `fascias.rs`), which neither the
        // selection's tint nor the hover's takes.
        let mut lit_ids = self.lit_in_3d();
        let lit_alone = self.parts_lit_alone();
        lit_ids.extend_from_slice(self.coordination_lights(active));
        // In Edit Group only the group's own lights and picks, and the rest is greyed.
        let (scope, pick_mode) = (self.session.group_scope(), self.group_pick());
        let box_takes = self.box_takes();
        let box_selected = self.section_box_selected().is_some();
        // Linked 3D View's box, which the project doesn't hold, is only drawn.
        let own_box =
            active.is_some_and(|v| self.session.model.section_box(v).is_some()) && self.temporary().is_none_or(|t| t.section_box.is_none());
        // Paste from Clipboard: the view's work plane it is put on, and the box of what's pasted, in plan.
        let pasting = self.tool == Tool::Paste && sketch_z.is_none() && !picking;
        // The eyedropper or the syringe, while its keys are held: a click is its own, whatever tool is in hand.
        let transfer = self.transfer_keys(click_modifiers(ui));
        let paste_plane = pasting.then(|| model.work_plane(active).resolve(&model).ok()).flatten();
        let paste_box = paste_plane.and_then(|_| self.paste_extent(&bimcraft_core::clipboard::Frame::ThreeD));
        let current_built = built_key(&model, active);
        let o = &mut self.orbit;
        o.detail_most = self.scan_points;
        (o.rect, o.ppp) = (rect, ppp);
        o.show_view(&model, active);
        // The camera changed elsewhere than by the hand in this view (dragged on a plan, a command, undo): the picture stands
        // from the model afresh, so the old one it showed isn't written back over the change.
        let elsewhere = match o.built {
            None => false,
            Some(old) => {
                let has_camera = old.camera.is_some() || current_built.camera.is_some();
                let turned = old.oblique != current_built.oblique
                    || old.axonometric != current_built.axonometric
                    || old.azimuth != current_built.azimuth
                    || old.elevation != current_built.elevation;
                if has_camera {
                    old.id != current_built.id || old.camera != current_built.camera || old.lens != current_built.lens || turned
                } else {
                    // Without a stored camera a lens change keeps the view's eye where the hand and Properties left it
                    // (`Camera::sized`); a change of direction or oblique preset stands it from the model anew.
                    turned
                }
            }
        };
        if elsewhere
            && o.camera.is_some()
            && o.drag.is_none()
            && input.slid == egui::Vec2::ZERO
            && wheel == 0.0
            && pinch == 1.0
            && input.motion.is_none()
        {
            o.camera = None;
        }
        // The view stands from the model anew: a camera view where its camera looks from, which needs no fitting; another is
        // fitted over the model on the worker, with its scene.
        if o.camera.is_none() {
            o.built = Some(current_built);
            o.camera = installed_camera;
        }
        o.keep_for_a_new_box(&model);
        // The card keeps the mesh of the scene before an edit, which is drawn until the model's own is made.
        if o.scene.is_none()
            && let Some(gpu) = &mut self.card.gpu
        {
            gpu.forget_mesh();
        }
        let card_ready = self.card.ready().is_some();
        if !o.prepare(ui.ctx(), &model, (w, h), lens, card_ready) {
            if !self.passive {
                self.project_tab.clear();
            }
            let error = o.loading_error.clone();
            self.wait3d(ui, rect, error.as_deref().unwrap_or(crate::lang::t("Building 3D view…")), error.is_some());
            return;
        }
        if let Some(error) = o.prepare_fit(ui.ctx(), &model) {
            self.status = Status { text: crate::lang::tf("Could not fit the 3D view: {}", &[&error]), error: true, folders: Vec::new() };
        }
        if o.asked.is_some() {
            o.go_asked();
            ui.ctx().request_repaint();
        }
        // A model needing more memory than the machine has free is shown whole all the same: the view says so, plainly.
        if let Some(heavy) = o.heavy {
            let pal = crate::style::pal();
            // Over the picture, below the view's tabs, as wide as reads easily.
            egui::Area::new(egui::Id::unique("heavy-3d-note"))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.left_top() + vec2(12.0, 44.0))
                .constrain_to(rect)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(pal.surface)
                        .stroke(egui::Stroke::new(1.5, pal.error))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_max_width(rect.width() * 0.6);
                            ui.label(egui::RichText::new(heavy.words()).size(13.0).color(pal.text));
                        });
                });
        }
        if let Some(fly) = o.fly.filter(|_| flying) {
            crate::fly::banner(ui.ctx(), rect, &crate::fly::speed_text(model.units, fly.speed));
        }
        // A prepared view has both; without them there's nothing to draw this frame.
        let (Some((_, scene)), Some(camera)) = (o.scene.as_ref(), o.camera) else { return };
        let scene = Arc::clone(scene);
        let scene: &Scene = &scene;
        // Through the view's lens while it's in perspective: the eye stays where it stood as the lens or the picture changes.
        let mut cam = camera.sized(w, h, lens);
        // What the picture on screen shows at a point, as the view picks: its scene is this model's while it's of this model.
        let fresh = o.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, &model));
        let surface = |picker: &Option<Picker>, cam: &Camera, at: Pos2| picker.as_ref()?.surface(fresh.then_some(scene), cam, px(at));
        // The wheel and a pinch zoom toward what's under the cursor; the 3D mouse moves the camera.
        if !placement_captured {
            if input.native_turn == Some(true) && input.slid != egui::Vec2::ZERO {
                o.about = scene.orbit_pivot(&cam, &self.selection);
            }
            cam = o.zoom(ui.ctx(), &input, cam, fresh.then_some(scene));
        }
        if let Some(fly) = o.fly.as_mut().filter(|_| flying) {
            *fly = fly.wheeled(fly_wheel);
            cam = crate::fly::step(cam, *fly, fly_keys, fly_look, input.frame);
            if fly_keys.moving() {
                ui.ctx().request_repaint();
            }
        }
        let m = &self.session.model;
        let wp = m.work_plane(m.default_3d()).resolve(m).ok();
        let patch_seen = |picker: &Option<Picker>, cam: &Camera, at: Pos2| {
            let on = wp.and_then(|f| cam.on(px(at), f.origin, f.normal));
            match (on, surface(picker, cam, at)) {
                (None, _) => false,
                (Some(q), Some(s)) => {
                    let z = cam.project(q).2;
                    cam.project(s.at).2 <= z + cam.slack(bimcraft_core::view3d::MARK_SLACK, z)
                }
                (Some(_), None) => true,
            }
        };
        let on_patch = |picker: &Option<Picker>, cam: &Camera, at: Pos2| {
            patch.is_some_and(|ring| crate::workplane::on_patch(&ring, at)) && patch_seen(picker, cam, at)
        };
        // A level selected alone has a grip at the middle of each edge of its plane: a drag from one
        // moves that edge over the plane, rather than turning the view.
        let level = match selection.as_slice() {
            &[id] if modify => model.level(id).and_then(|l| Some((id, l.elevation, model.level_extent(id)?))),
            _ => None,
        };
        if let Some((id, z, extent)) = level
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(k) = geom::edge_grips(extent).iter().position(|g| on_screen(&cam, rect, ppp, [g.0, g.1, z]).distance(origin) <= 8.0)
        {
            o.grip = Some((id, k));
        }
        if !level.is_some_and(|(id, ..)| o.grip.is_some_and(|(g, _)| g == id)) {
            o.grip = None;
        }
        // Where the held grip's edge is now: over the level's plane, under the pointer, to 10 mm.
        let regripped = match (level, o.grip, latest) {
            (Some((_, z, extent)), Some((_, k)), Some(now)) => cam.on_plane(px(now), z).map(|p| {
                let round = |v: f64| (v / 10.0).round() * 10.0;
                geom::move_edge(extent, k, P2(round(p[0]), round(p[1])))
            }),
            _ => None,
        };
        let mut moved = None;
        if response.drag_stopped()
            && let (Some((id, _)), Some(to)) = (o.grip.take(), regripped)
            && !self.canvas.quick()
        {
            moved = Some((id, to));
        }
        // The section box, while it's on; in Modify a drag from one of its grips moves that face along its axis, and the view
        // shows the cut as it goes. The command runs when the drag ends.
        let look3 = o.look(&model);
        let boxed = look3.section_box();
        // Its frame and grips, unless the view hides them (Hide in View, as Revit's): it is cut all the same.
        let frame = active
            .or_else(|| model.default_3d())
            .filter(|_| boxed.is_some())
            .and_then(|v| bimcraft_core::graphics::section_box_frame(&model, v));
        let framed = boxed.filter(|_| frame.is_some());
        if let Some(b) = framed
            && modify
            && o.grip.is_none()
            && !held
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(k) = crate::section_box::grip_at(b, origin, |p| on_screen(&cam, rect, ppp, p))
        {
            o.boxing = Some((k, origin));
        }
        if framed.is_none() {
            o.boxing = None;
        }
        let reboxed = match (boxed, o.boxing, latest) {
            (Some(b), Some((k, from)), Some(now)) => {
                let grip = box_grips(b).get(k).copied().unwrap_or_default();
                Some(move_box_face(b, k, cam.along(k / 2, grip, px(from), px(now)).unwrap_or(0.0)))
            }
            _ => None,
        };
        let mut boxed_to = None;
        if response.drag_stopped()
            && let (Some(_), Some(to)) = (o.boxing.take(), reboxed)
            && !self.canvas.quick()
        {
            boxed_to = Some(to);
        }
        // The grip under the pointer shows it: a press there moves that face, not the view.
        o.hot_grip = framed
            .filter(|_| modify && o.grip.is_none() && o.boxing.is_none() && o.drag.is_none())
            .and_then(|b| crate::section_box::grip_at(b, hover?, |p| on_screen(&cam, rect, ppp, p)));
        // The wall or column selected alone has handles: its ends or its place, and arrows on its top and under its base. A drag
        // from one changes that, and the command runs when the drag ends (`handles.rs`).
        let single = match selection.as_slice() {
            // A sweep picked is what's selected, not its wall: the wall's handles stay away.
            &[id] if modify && !lifting && sketch_z.is_none() && self.sweep_sel.is_none() && self.reveal.sel.is_none() => Some(id),
            _ => None,
        };
        let wall_line = single.filter(|id| !picking && self.sketch.is_none() && self.session.model.wall(*id).is_some()).and_then(|id| {
            let wall = model.wall(id)?;
            if wall.arc != 0.0 || wall.attach_base.is_some() {
                return None;
            }
            let line = handles::location_line(&model, id);
            let [a, b] = line.as_slice() else { return None };
            Some((id, *a, *b))
        });
        let line_at = |cam: &Camera, pos: Pos2| {
            let (id, a, b) = wall_line?;
            let start = on_screen(cam, rect, ppp, a);
            let end = on_screen(cam, rect, ppp, b);
            if !start.is_finite() || !end.is_finite() || crate::sketch3d::to_segment(pos, start, end) > PICK {
                return None;
            }
            Some((id, cam.on_plane(px(pos), a[2])?))
        };
        let own_handles = single.map(|id| handles::of(&model, id)).unwrap_or_default();
        let handle_at = |cam: &Camera, at: Pos2| {
            own_handles.iter().find(|(_, q)| on_screen(cam, rect, ppp, *q).distance(at) <= crate::section_box::GRIP + 2.0).copied()
        };
        if let Some(id) = single
            && o.grip.is_none()
            && o.boxing.is_none()
            && !held
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some((h, q)) = handle_at(&cam, origin)
        {
            o.handle = Some((id, h, q, origin));
            o.wall_end_lock = None;
        }
        if !o.handle.is_some_and(|(id, ..)| Some(id) == single)
            || ui.input(|i| !i.focused || i.key_pressed(egui::Key::Escape) || !(i.pointer.primary_down() || i.pointer.primary_released()))
        {
            o.handle = None;
            o.wall_end_lock = None;
        }
        let stretch = o.handle.and_then(|(id, h, ..)| Stretch::of(&model, id, h));
        // Arrows move on a plumb line. Wall ends on their plane have their own length and wall-reference detents.
        // A captured handle can travel beyond a click within one short frame.
        let released_handle = o.handle.is_some() && response.drag_stopped_by(PointerButton::Primary);
        let handle_at_release = if released_handle { crate::canvas::primary_release(ui).or(latest) } else { latest };
        let held_to = match (o.handle, handle_at_release) {
            (Some((_, _, q, _)), Some(now)) if let Some(stretch) = &stretch => cam.on_plane(px(now), q[2]).and_then(|at| {
                let distance = |at: P2| on_screen(&cam, rect, ppp, [at.0, at.1, q[2]]).distance(now);
                wall_drag::Lock::update(
                    &mut o.wall_end_lock,
                    stretch,
                    P2(at[0], at[1]),
                    self.wall_end_drag,
                    snaps.alignment_tolerance,
                    |id| look3.shows(id),
                    distance,
                )
                .map(|at| (at, q[2]))
            }),
            (Some((_, h, q, from)), Some(now)) if h.vertical() => cam.along(2, q, px(from), px(now)).map(|by| {
                let reach = f64::from(crate::section_box::GRIP) / cam.scale.max(1e-9);
                (P2(q[0], q[1]), handles::settled(&model, (q[2] + by).round(), reach))
            }),
            (Some((id, _, q, _)), Some(now)) => cam.on_plane(px(now), q[2]).map(|at| {
                let level = model.elements.get(id).and_then(|e| model.level_of(e)).and_then(|g| model.elements.id(g));
                let landed = level.map(|level| {
                    let plane = CursorPlane { on: id, level, offset: 0.0, z: q[2] };
                    snap3d(&model, &cam, px(now), ppp, at, plane, &[], shift, &snaps).at
                });
                (landed.unwrap_or(P2(at[0], at[1])), q[2])
            }),
            _ => None,
        };
        let mut handled = None;
        if released_handle
            && let (Some((id, h, _, origin)), Some((to, z))) = (o.handle.take(), held_to)
            && (!self.canvas.quick() || handle_at_release.is_some_and(|p| p.distance(origin) > 4.))
        {
            handled = handles::command(&model, id, h, to, z);
            if matches!(h, Handle::Start | Handle::End)
                && model.wall(id).is_some()
                && let Some((_, params)) = &mut handled
            {
                params["keep_wall_connections"] = json!(true);
            }
        }
        if o.handle.is_none() {
            o.wall_end_lock = None;
        }
        // A selected sweep's end grips (`sweep_edit.rs`): a drag along the wall moves that end, shortening or lengthening it.
        let sweep_grips = sweep_edit::grips(&model, self.sweep_sel.filter(|_| modify));
        let free = o.grip.is_none() && o.handle.is_none() && o.boxing.is_none() && o.drag.is_none() && !held;
        let to = |g: &sweep_edit::Grip, at: Pos2| cam.on_plane(px(at), g.at[2]).map(|q| g.offset_to(q));
        // The drag's state is every pane's: a 3D view beside the active view leaves it alone.
        let mut drag = || o.sweep_edit.drag(ui, &response, &sweep_grips, free, &|q| on_screen(&cam, rect, ppp, q), &to);
        let sweep_extent = if self.passive { None } else { drag() };
        o.hot_handle = if o.grip.is_none() && o.boxing.is_none() && o.drag.is_none() && o.handle.is_none() {
            hover.and_then(|at| handle_at(&cam, at)).map(|(h, _)| h)
        } else {
            None
        };
        // A drag from a grip of the floor being shaped raises or lowers that point or corner, to the millimetre; the command
        // runs when the drag ends.
        if lifting
            && o.grip.is_none()
            && o.boxing.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let off = |p: &P3| on_screen(&cam, rect, ppp, *p).distance(origin);
            // A selected point's or edge's ▲ or ▼ takes all of it; else the grip there.
            let arrows = picked.iter().find_map(|s| {
                let at = anchor(&s.ends())?;
                let c = on_screen(&cam, rect, ppp, at);
                let near = [c + vec2(-12.0, -9.0), c + vec2(-12.0, 9.0)].iter().any(|g| g.distance(origin) <= 9.0);
                near.then(|| (s.ends(), at, origin))
            });
            o.lift = arrows.or_else(|| {
                let handles = kept.iter().flat_map(|k| &k.picks.handles);
                handles.filter(|(_, p)| off(p) <= 8.0).min_by(|a, b| off(&a.1).total_cmp(&off(&b.1))).map(|(q, p)| (vec![*q], *p, origin))
            });
        }
        if !lifting {
            o.lift = None;
        }
        let lift_held = o.lift.is_some();
        let lifted_by = match (&o.lift, latest) {
            (Some((_, at, from)), Some(now)) => cam.along(2, *at, px(*from), px(now)).map(f64::round),
            _ => None,
        };
        // While it's dragged, the floor as it would be with those points or corners there.
        let preview = match (&shaping, &o.lift, lifted_by) {
            (Some(f), Some((qs, ..)), Some(by)) => {
                crate::shape::raised_all(&model, f, qs, by).map(|shape| bimcraft_core::model::Floor { shape, ..f.clone() })
            }
            _ => None,
        };
        let mut raise = None;
        if response.drag_stopped()
            && let Some((qs, ..)) = o.lift.take()
            && !self.canvas.quick()
        {
            raise = lifted_by.map(|by| (qs, by));
        }
        let still = o.lift.is_some();
        // The hand's drag turns or pans the view (Shift and the middle button, the middle button), unless a grip or the sketch
        // holds it; the primary button boxes, in Modify (the sketch's lines while sketching). A click on the triad's end turns it too.
        let witness_look = o.look(&model).with_section_box(reboxed.or(boxed));
        let witness = single.and_then(|id| match model.elements.get(id) {
            Some(Element::Dimension3D(d))
                if active.is_some_and(|v| model.same(v, d.view)) && witness_look.shows(id) && !model.is_pinned(id) =>
            {
                Some((id, d))
            }
            _ => None,
        });
        if !ui.input(|i| i.focused && (i.pointer.primary_down() || i.pointer.primary_released()))
            || o.dim_witness.is_some_and(|(id, i, r)| !witness.is_some_and(|(own, d)| own == id && d.refs[i] == r))
        {
            o.dim_witness = None;
        }
        let grips = witness.map(|(_, d)| {
            let (a, b) = dims3d::measured(d);
            let (x, y) = dims3d::line(d);
            [[a, x], [b, y]].map(|pair| pair.map(|q| on_screen(&cam, rect, ppp, q)))
        });
        if let (Some((id, d)), Some(grips)) = (witness, grips)
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(i) = grips.iter().position(|pair| pair.iter().any(|p| p.distance(origin) <= 6.0))
        {
            o.dim_witness = Some((id, i, d.refs[i]));
        }
        let witness_preview = o.dim_witness.and_then(|(_, i, old)| {
            let (id, d) = witness?;
            let at = latest.filter(|at| rect.contains(*at))?;
            // The same model edges as Measure. An edge midpoint measures as a point.
            let mut r = measure_point(scene, &cam, px(at), None, ppp, &witness_look)?;
            if let Some([a, b]) = r.edge
                && r.at == [0, 1, 2].map(|k| f64::midpoint(a[k], b[k]))
            {
                r.edge = None;
            }
            if old == r {
                return None;
            }
            let mut next = d.clone();
            next.refs[i] = r;
            (dims3d::length(&next) > TOL).then_some((id, next, r))
        });
        let witness_held = o.dim_witness.is_some();
        if response.drag_stopped()
            && o.dim_witness.take().is_some()
            && let Some((id, next, _)) = &witness_preview
            && !self.canvas.quick()
        {
            handled = Some(("dimension_3d", json!({"id": id, "refs": next.refs})));
        }
        let grabbed = o.grip.is_some()
            || o.boxing.is_some()
            || o.handle.is_some()
            || released_handle
            || held
            || o.lift.is_some()
            || o.sweep_edit.grip.is_some()
            || witness_held;
        if response.drag_started_by(PointerButton::Primary)
            && !grabbed
            && !placement_captured
            && !picking
            && self.sketch.is_none()
            && self.roof_edge_edit.is_none()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && !on_patch(&o.picker, &cam, origin)
            && o.revision_cloud_at(&model, (cam, reboxed.or(boxed)), origin, &selection).is_none()
            && !active.is_some_and(|v| {
                let marks = dims3d::marks(&model, v, &cam, &Look::of_3d(&model), dims3d::SCREEN * f64::from(ppp));
                dims3d::pick(&marks, px(origin), f64::from(PICK) * f64::from(ppp)).is_some()
            })
        {
            let grabbed = single
                .and_then(|id| surface(&o.picker, &cam, origin).filter(|s| s.id == id))
                .and_then(|hit| PlacementDrag::window(&model, hit, &cam, px(origin)));
            let grabbed = grabbed.or_else(|| {
                let (id, grab) = line_at(&cam, origin)?;
                PlacementDrag::wall(&model, id, grab)
            });
            if let Some(drag) = grabbed {
                o.placement_drag = Some(drag);
                ui.ctx().request_repaint();
            }
        }
        // An orbit begun with something selected turns about it: asked as the drag begins, and forgotten once no drag is on.
        if response.drag_started() {
            o.about = scene.orbit_pivot(&cam, &self.selection);
        } else if !response.dragged() {
            o.about = None;
        }
        let Nav { cam, settled, selected_box } = o.navigate(
            ui,
            &response,
            &input,
            cam,
            grabbed || placement_captured || o.placement_drag.is_some(),
            modify && self.roof_edge_edit.is_none(),
            self.canvas.quick(),
            fresh.then_some(scene),
        );
        // A box let go: what it picks, as the picture is now.
        let boxed_ids = selected_box
            .filter(|_| sketch_z.is_none() && self.roof_edge_edit.is_none())
            .map(|(from, to)| scene.in_box(&cam, px(from), px(to), to.x < from.x, &o.look(&model)))
            // The scene before an edit may hold what the edit removed.
            .map(|ids| ids.into_iter().filter(|id| model.elements.contains_key(*id)).collect::<Vec<_>>());
        let section_box = reboxed.or(boxed);
        let moving = !settled || o.select.is_some() || reboxed.is_some();
        let may_swap =
            !response.clicked() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released() || i.key_pressed(egui::Key::Tab));
        o.refine(ui.ctx(), &model, (!moving).then_some((cam, section_box)), may_swap, &mut self.card, card_ready);
        let Some((_, scene)) = &o.scene else { return };
        let drawn = Arc::clone(scene);
        let scene = &*drawn;
        let fresh = o.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, &model));
        let surface = |picker: &Option<Picker>, cam: &Camera, at: Pos2| picker.as_ref()?.surface(fresh.then_some(scene), cam, px(at));
        // On the card when the user asked for it and it can draw what the view shows; else on the processor.
        let mesh = match o.card_mesh(ui.ctx(), &mut self.card, card_ready) {
            OnCard::Loading => {
                self.wait3d(ui, rect, crate::lang::t("Loading 3D view onto the card…"), false);
                return;
            }
            OnCard::Ready(mesh, failed) => {
                if let Some(status) = failed {
                    self.status = status;
                }
                mesh
            }
        };
        let look3 = o.look(&model).with_section_box(section_box);
        let revision_view = active.map_or_else(bimcraft_core::ids::Guid::default, |id| model.guid(id));
        o.revision_clouds.watch(&model, revision_view, &look3);
        let revisions_moving = o.revision_clouds.moving(
            ui.ctx(),
            cam,
            moving
                || matches!(input.house, Some(crate::view_house::Ask::Turn(_)))
                || flying && (fly_keys.moving() || fly_look != egui::Vec2::ZERO),
        );
        let cut_now = section_box.filter(|_| self.cut_fills_3d && look3.style() != VisualStyle::Wireframe);
        let caps = cut_now.and_then(|cut| o.caps_for(ui.ctx(), &model, cut));
        // The processor's temporary half-resolution picture leaves the caps hollow while a grip moves.
        let scale = if moving { PictureScale::Half } else { PictureScale::Full };
        let shown_caps = caps.as_deref().filter(|_| scale.is_full() || mesh.is_some() && self.card.gpu.is_some());
        let reach = f64::from(PICK) * f64::from(ppp);
        // What a pick near the pointer looks through is made on another thread, seconds on a big model: until it is there the
        // pointer lights what its pixel shows, and never makes the window wait for it. Then what is near it shows.
        let picks_ready = scene.picks_ready();
        if !picks_ready && hover.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        // Paint, Remove Paint and Trim act on the face under the pointer: a line has none, so a line or an edge near the pointer
        // is not picked for them. For Attach it is only where it is of what Attach takes.
        let lines_pick = picks_ready && !(paint || unpaint || trimming);
        // Under an edit's patch the scene is the one before it: what the edit made again is not where that has it.
        let unpatched = o.patched.as_ref().map(|p| look3.clone().without(&p.gone));
        let near_look = unpatched.as_ref().unwrap_or(&look3);
        let pick = |picker: &Option<Picker>, at: Pos2| {
            let (x, y) = px(at);
            // A scope box's edges are too fine and dashed to click on their pixels: near one, it is picked, unless what the
            // picture shows there stands in front of it.
            let edge = view3d::box_at(&model, &cam, &look3, (x, y), reach)
                .filter(|(_, z)| surface(picker, &cam, at).is_none_or(|s| cam.project(s.at).2 <= z + cam.slack(1.5, *z)));
            edge.map(|(id, _)| Hit { id, face: "" })
                .or_else(|| {
                    // A model line or an edge near the pointer is picked as in a plan, unless what the pixel shows hides it.
                    let hit = picker.as_ref().and_then(|p| p.at(&cam, x, y));
                    let under = hit.as_ref().map(|h| (h.id, surface(picker, &cam, at).map_or(f64::INFINITY, |s| cam.project(s.at).2)));
                    let line = lines_pick.then(|| scene.line_at(&model, &cam, (x, y), reach, near_look, under)).flatten();
                    match line.map(|c| c.owner).filter(|id| !attaching || attach_target(&model, *id)) {
                        Some(id) if hit.as_ref().is_none_or(|h| h.id != id) => Some(Hit { id, face: "" }),
                        _ => hit,
                    }
                })
                // The scene before an edit is drawn while the model's own is made: what the edit removed isn't picked.
                .filter(|hit| model.elements.contains_key(hit.id))
        };
        // The view's dimensions, as the core draws them through this camera: over the picture, whichever painter drew it, and
        // picked where they are drawn.
        let marks = active.map(|v| dims3d::marks(&model, v, &cam, &look3, dims3d::SCREEN * f64::from(ppp))).unwrap_or_default();
        let dim_at = |at: Pos2| dims3d::pick(&marks, px(at), f64::from(PICK) * f64::from(ppp));
        let points: Vec<_> = shown_points.into_iter().map(|(pt, q)| (pt, on_screen(&cam, rect, ppp, q))).collect();
        let point_at = |at: Pos2| points.iter().filter(move |(_, p)| p.distance(at) <= 10.0).filter_map(|(pt, _)| pt.id(&model));
        // On the frame of the section box, the box is what a click takes, not what stands behind it.
        let on_frame = |at: Pos2| {
            modify
                && transfer.is_none()
                && own_box
                && sketch_z.is_none()
                && !picking
                && self.roof_edge_edit.is_none()
                && shaped.is_none()
                && box_takes == BoxTakes::Selects
                && framed.is_some_and(|b| crate::section_box::on_edge(&cam, b, at, |q| on_screen(&cam, rect, ppp, q)))
                && point_at(at).next().is_none()
                && dim_at(at).is_none()
        };
        let hot_frame =
            hover.is_some_and(on_frame) && o.drag.is_none() && o.select.is_none() && o.hot_grip.is_none() && o.hot_handle.is_none();
        let revision_frame = (cam, section_box);
        let cloud_pickable = modify
            && fresh
            && !revisions_moving
            && o.hot_grip.is_none()
            && o.hot_handle.is_none()
            && sketch_z.is_none()
            && self.roof_edge_edit.is_none()
            && !picking;
        let cloud_hover = hover
            .filter(|_| cloud_pickable && o.drag.is_none() && o.select.is_none())
            .and_then(|at| o.revision_cloud_at(&model, revision_frame, at, &selection));
        let overlay = hover
            .filter(|_| modify && o.drag.is_none() && o.select.is_none() && sketch_z.is_none() && self.roof_edge_edit.is_none() && !picking)
            .and_then(|at| point_at(at).next().or_else(|| dim_at(at)).or(cloud_hover));
        let hovered = hover
            .filter(|_| {
                overlay.is_none()
                    && (transfer.is_some() || modify || demolish || paint || unpaint || attaching || joining.is_some() || trimming || digging.is_some())
                    && o.drag.is_none()
                    // Under a selection box nothing lies under the pointer: the box lights what it takes.
                    && o.select.is_none()
                    && o.hot_grip.is_none()
                    && o.hot_handle.is_none()
                    && !hot_frame
                    && (transfer.is_some() || sketch_z.is_none())
                    && !picking
            })
            .and_then(|at| pick(&o.picker, at))
            .map(|h| h.id)
            .filter(|id| !attaching || attach_target(&model, *id))
            .filter(|id| joining.is_none_or(|roof| model.roof_join_refusal(roof, *id).is_none()))
            .filter(|id| {
                digging.is_none_or(|ground| bimcraft_core::site::excavate::refusal(&model, ground, model.guid(ground), *id).is_none())
            })
            .filter(|id| !trimming || model.wall(*id).is_some());
        let hovered = overlay.or(hovered);
        // On the selected curtain wall under the cursor, Tab goes through its parts there; on the selected railing, through
        // its rails, posts, balusters and panels there.
        let tab = ui.input(|i| i.key_pressed(egui::Key::Tab));
        let (hooked, back) =
            if self.passive { (false, false) } else { (std::mem::take(&mut self.tab_cycle), std::mem::take(&mut self.face_cycle)) };
        let cycling = modify && sketch_z.is_none() && self.roof_edge_edit.is_none() && !picking && !self.passive;
        let pending = o.pending_tab.take().filter(|(at, _)| Some(*at) == hover);
        let reverse = pending.map_or(back || shift, |(_, reverse)| reverse);
        let mut tabbed = (hooked || back || tab || pending.is_some()) && !self.passive && hover.is_some();
        tabbed = tabbed && !(modify && self.reveal.tab());
        let current_picker = if let (Some(mesh), Some(_)) = (&mesh, &self.card.gpu) {
            match &o.picker {
                Some(Picker::Mesh(m, _, cut, cap)) => {
                    Arc::ptr_eq(m, mesh) && *cut == section_box && cap.as_ref().map(Arc::as_ptr) == caps.as_ref().map(Arc::as_ptr)
                }
                Some(Picker::Patched(p, _, cut, cap)) => {
                    Arc::ptr_eq(&p.base, mesh)
                        && o.patched.as_ref().is_some_and(|q| Arc::ptr_eq(p, q))
                        && *cut == section_box
                        && cap.as_ref().map(Arc::as_ptr) == caps.as_ref().map(Arc::as_ptr)
                }
                _ => false,
            }
        } else {
            o.shown.as_ref().is_some_and(|s| {
                Arc::ptr_eq(&s.0, &model)
                    && s.1 == cam
                    && !s.4
                    && s.5 == reboxed
                    && s.7 == scale
                    && (!scale.is_full() || s.6.as_ref().map(Arc::as_ptr) == caps.as_deref().map(|p| Arc::as_ptr(p.caps())))
            })
        };
        if cycling && tabbed && !current_picker {
            // Paint installs the picker for this projection after the hover and Tab handling.
            o.pending_tab = hover.map(|at| (at, reverse));
            tabbed = false;
            ui.ctx().request_repaint();
        }
        let cycle_ready = cycling && current_picker;
        if cycle_ready {
            let frame = project_tab::Frame::Orbit(active, cam, o.scene_generation, section_box, shown_caps.is_some());
            self.project_tab.track(&model, frame, hover.map(px), hovered);
        } else if !self.passive {
            self.project_tab.clear();
        }
        let advancing = cycling && self.project_tab.advancing_owners();
        let mut finished_parts = false;
        // Tab's chain of the lines under the pointer: their axes projected as the picture shows them.
        let chaining = cycling && self.sketch.is_none() && !advancing;
        let (chain_under, chain_lines) = if chaining && (tabbed || self.canvas.chain_active) {
            let drawn: std::collections::BTreeSet<Id> = scene.ids().collect();
            let lines = crate::chain::lines3d(&model, &drawn);
            let under = hover
                .map(|at| {
                    let (cx, cy) = px(at);
                    let reach = f64::from(PICK) * f64::from(ppp);
                    let mut near = Vec::new();
                    for line in &lines {
                        let Some([a, b]) = cam.in_front(line.ends.a, line.ends.b) else { continue };
                        let (x1, y1, _) = cam.project(a);
                        let (x2, y2, _) = cam.project(b);
                        if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
                            continue;
                        }
                        let d = crate::sketch3d::to_segment(
                            Pos2::new(cx as f32, cy as f32),
                            Pos2::new(x1 as f32, y1 as f32),
                            Pos2::new(x2 as f32, y2 as f32),
                        );
                        if f64::from(d) <= reach {
                            near.push((line.key, f64::from(d)));
                        }
                    }
                    crate::chain::order_3d(&model, near)
                })
                .unwrap_or_default();
            (under, lines)
        } else {
            (Vec::new(), Vec::new())
        };
        if self.canvas.chain_active && modify {
            let members = self.canvas.chain_members();
            if !chain_under.iter().any(|id| members.contains(id)) {
                self.canvas.chain_clear();
            }
        }
        // On a framed wall under the cursor, Tab goes through its members the cursor's ray passes through, nearest first.
        let mut member_tabbed = false;
        if tabbed
            && !advancing
            && let (Some(at), Some(id)) = (hover, hovered)
            && let Some(id) = crate::framing_members::tab_wall(&model, &selection, Some(id), self.tool == Tool::Modify)
        {
            let list = crate::framing_members::on_ray(&model, id, cam.point_at(px(at), 0.0), cam.point_at(px(at), 1000.0));
            if !list.is_empty() {
                member_tabbed = true;
                self.framing_member = crate::framing_members::next_member(self.framing_member.as_ref(), id, &list);
                finished_parts = self.framing_member.is_none();
                if self.framing_member.is_some() {
                    self.selection = vec![id];
                }
            }
        }
        let railing_tabbed = tabbed
            && !advancing
            && !member_tabbed
            && hover.is_some_and(|at| {
                let Some(id) = crate::railingtype::railing_alone(&model, &selection).filter(|id| hovered == Some(*id)) else {
                    return false;
                };
                let Some(Element::Railing(rl)) = model.elements.get(id) else { return false };
                let sight = cam.sight(px(at));
                let list = bimcraft_core::railings::parts_on_ray(&model, rl, sight[0], sight[1]);
                if list.is_empty() {
                    return false;
                }
                self.railing_part = crate::railingtype::next_part(self.railing_part.as_ref(), id, &list);
                finished_parts = self.railing_part.is_none();
                self.selection = vec![id];
                true
            });
        let mut curtain_tabbed = false;
        if tabbed
            && !advancing
            && !railing_tabbed
            && !member_tabbed
            && let (Some(at), Some(id)) = (hover, hovered)
            && crate::curtain::tab_wall(&model, &selection, &[id], Some(id), self.tool == Tool::Modify) == Some(id)
            && let Some(w) = model.wall(id)
            && let Some((along, up)) = bimcraft_core::curtain::on_plane(&model, w, cam.point_at(px(at), 0.0), cam.point_at(px(at), 1000.0))
        {
            let reach = crate::curtain::REACH.max(f64::from(crate::canvas::PICK) * wall_mm_per_pixel(&cam, &model, w, along, up));
            let list = self.curtain_laid.of(&model, id).at(along, up, reach);
            // As the 3D view on screen draws them, a camera view's own graphics included.
            let list = match active {
                Some(view) => crate::curtain::shown_parts(&model, view, list),
                None => list,
            };
            self.curtain_part = crate::curtain::next_part(self.curtain_part, id, &list);
            curtain_tabbed = !list.is_empty();
            finished_parts = curtain_tabbed && self.curtain_part.is_none();
            self.curtain_more.clear();
            if self.curtain_part.is_some() {
                self.selection = vec![id];
            }
        }
        let project_nested = |p: [f64; 3]| {
            let (x, y, _) = cam.project(p);
            (x.is_finite() && y.is_finite()).then_some((x as f32 / ppp, y as f32 / ppp))
        };
        let candidates = |front| {
            let Some(at) = hover else { return (vec![front], Vec::new()) };
            let pixel = px(at);
            // The lines and edges near the pointer that it sees, nearest first, before what lies along its ray.
            let near = picks_ready.then(|| scene.pointer_candidates(&cam, pixel, reach, near_look)).into_iter().flatten().map(|c| c.owner);
            let overlay = point_at(at).chain(dims3d::pick_all(&marks, pixel, reach)).chain(cloud_hover).chain(near).collect();
            let detail = view3d::scan_detail(&model, &cam, &look3, o.nodes_most(mesh.is_some()), false);
            let caps = shown_caps.map(|p| p.caps().as_ref());
            let tints = o.shown.as_ref().map(|s| s.2.as_slice()).unwrap_or_default();
            let geometry = scene.pick_all(&cam, pixel, &look3, caps, tints, reach, &detail);
            let local = (at.x - rect.min.x, at.y - rect.min.y);
            project_tab::candidates(front, overlay, geometry, |host| crate::nested_tab::at(&model, host, local, PICK, &project_nested))
        };
        // Finish the tangent chains before reaching other projected owners.
        if tabbed && chaining && self.curtain_part.is_none() && !curtain_tabbed && !railing_tabbed && !member_tabbed {
            if self.canvas.chain_wraps(reverse) && self.project_tab.has_alternates(candidates) {
                self.canvas.chain_clear();
                if !self.status.error {
                    self.status = Status::default();
                }
            } else if self.canvas.chain_active {
                self.canvas.chain_advance(reverse);
            } else if !chain_under.is_empty() {
                let list = crate::chain::candidates3d(&chain_under, 64, |_| chain_lines.clone());
                if list.iter().any(crate::chain::Candidate::is_chain) || !self.project_tab.has_alternates(candidates) {
                    self.canvas.chain_start(list, 0, reverse);
                }
            }
            let n = self.canvas.chain_members().len();
            if n > 1 {
                (self.chain_note, self.status) = crate::chain_said(crate::chain::status(n, self.canvas.chain_truncated()));
            }
        }
        if cycling && tabbed && !self.canvas.chain_active && (finished_parts || !curtain_tabbed && !railing_tabbed && !member_tabbed) {
            if finished_parts {
                self.project_tab.finish_parts(candidates);
            } else {
                self.project_tab.advance(reverse, candidates);
            }
            ui.ctx().request_repaint();
        }
        let hovered = self.canvas.chain_seed().or_else(|| if cycle_ready { self.project_tab.current() } else { hovered });
        // The floor or roof being shaped is drawn as it is, not in the selection's colour: edit mode's marks are what's lit.
        // A group selected lights its members, and one under the pointer (as a click would take it) does too; a curtain wall
        // selected stays as it is drawn, for the part Tab picks to be seen on it.
        let mut hover_lit: Vec<Id> =
            if modify { crate::groups::hover_lit(&model, hovered, scope.as_ref(), pick_mode) } else { hovered.into_iter().collect() };
        // A wall's sweep under the pointer lights alone, as Revit preselects it (`sweep_edit.rs` paints it); Tab goes on to the
        // wall. So does a roof's fascia (`fascias.rs`), Tab going on to the roof.
        // A roof's gutter too: what a click takes is what lights (`by_camera.rs`). Another pane's stands while it has the pointer.
        if !self.passive {
            let hosts = o.light_parts(&model, hovered, modify, tabbed);
            hover_lit.retain(|id| !hosts.contains(&Some(*id)));
            // A reveal under the pointer lights the same way, its strip in place of its wall (`reveals.rs`).
            if let Some(wall) = self.reveal.light(hovered, modify && hosts[0].is_none()) {
                hover_lit.retain(|id| *id != wall);
            }
        }
        for id in self.canvas.chain_members() {
            if !hover_lit.contains(&id) {
                hover_lit.push(id);
            }
        }
        // While a selection box is dragged, what it would take, were it let go here, is lit: found as it is on release.
        let boxing = o
            .select
            .zip(latest)
            .filter(|(from, to)| from != to && sketch_z.is_none() && self.roof_edge_edit.is_none() && self.canvas.holds(ui));
        // Asked again only when the box, the camera or what is shown is not the last frame's.
        o.box_found = boxing.map(|(from, to)| {
            let asked = (from, to, cam, [std::ptr::from_ref(scene) as usize, Arc::as_ptr(&model) as usize]);
            let found = match o.box_found.take() {
                Some((before, found)) if before == asked => found,
                _ => {
                    let found = scene.in_box(&cam, px(from), px(to), to.x < from.x, &o.look(&model));
                    crate::groups::picks(&model, &found, scope.as_ref(), pick_mode, true)
                }
            };
            (asked, found)
        });
        o.boxed = match &o.box_found {
            Some((_, found)) => crate::canvas::box_lights(&model, &self.selection, found, box_takes, click_modifiers(ui)),
            None => Vec::new(),
        };
        if boxing.is_some() {
            hover_lit.clone_from(&o.boxed);
        }
        let boxed_set: std::collections::HashSet<Id> = o.boxed.iter().copied().collect();
        let tinted = crate::curtain::tinted_selection(&model, &lit_ids);
        let mut tints: Vec<(Id, Rgb)> = tinted
            .iter()
            .chain(trim_first.iter())
            .filter(|id| Some(**id) != shaped && !boxed_set.contains(id))
            .map(|id| (*id, rgb(canvas_pal().accent)))
            .chain(
                hover_lit
                    .iter()
                    .filter(|id| self.roof_edge_edit.is_none() && (boxing.is_some() || !lit_ids.contains(id)))
                    // Nor the wall of a sweep picked: the sweep is what's lit.
                    .filter(|id| !lit_alone.contains(&Some(**id)))
                    .map(|id| (*id, rgb(canvas_pal().hover))),
            )
            .filter(|(id, _)| !matches!(model.elements.get(*id), Some(Element::RevisionCloud(_))))
            .collect();
        if revisions_moving {
            let lit: std::collections::HashSet<Id> = tints.iter().map(|(id, _)| *id).collect();
            let revision = rgb(canvas_pal().error);
            tints.extend(o.revision_clouds.moving_ids().iter().filter(|id| !lit.contains(id)).map(|&id| (id, revision)));
        }
        let lit_now: Vec<Id> = tints.iter().map(|(id, _)| *id).collect();
        tints.extend(crate::groups::greyed(&model, scope.as_ref(), &lit_now).into_iter().map(|id| (id, crate::groups::grey())));
        // The work plane and its patch, drawn into the picture so what stands in front of them hides them: the plane while it's
        // being set, shown (Show) or a new outline is sketched on it; the patch in Modify, lit while the pointer is on it where
        // it is seen.
        let new_sketch =
            self.sketch.as_ref().filter(|sk| sk.plan == crate::Sheet::View3D).and_then(|sk| sk.frame.or(sk.surface.map(Frame::from)));
        let planed = self.work_plane.is_some() || self.show_work_plane || new_sketch.is_some();
        let patch_lit = hover.is_some_and(|at| on_patch(&o.picker, &cam, at));
        let plane_marks = crate::workplane::marks(m, &cam, ppp, planed, new_sketch, patch.is_some(), patch_lit, o.extent());
        // The picture, on the card or the processor, and what picks in it.
        let p = ui.painter_at(rect);
        let shot = Shown { model: &model, scene, cam, tints: &tints, marks: &plane_marks, dragged: reboxed, cut: boxed, caps, scale };
        if let Some(status) = o.paint(ui.ctx(), &p, &mut self.card, mesh.as_ref(), shot) {
            self.status = status;
        }
        if fresh {
            o.paint_revision_regions(&p, revision_frame, &selection, hovered, revisions_moving);
            if !revisions_moving {
                o.paint_revision_clouds(&p, &mut self.card, &model, revision_frame, (&selection, hovered), self.thin);
            }
        }
        let on_view = |(x, y): (f32, f32)| rect.min + vec2(x / ppp, y / ppp);
        let draw_marks = |marks: &[dims3d::Mark], ink: &dyn Fn(Id, Rgb) -> Color32| {
            for mk in marks {
                p.add(egui::Shape::line(
                    mk.pts.iter().copied().map(on_view).collect(),
                    Stroke::new(mk.width / ppp, ink(mk.owner, mk.color)),
                ));
            }
        };
        if cycling && let Some(at) = hover {
            self.project_tab.draw(&p, at, |q| on_view((q.0 as f32, q.1 as f32)));
        }
        crate::nested_tab::outline(&p, &model, hovered, &selection, &project_nested, |(x, y)| rect.min + vec2(x, y));
        draw_marks(&marks, &|owner, c| {
            if selection.contains(&owner) {
                canvas_pal().accent
            } else if hovered == Some(owner) {
                canvas_pal().hover
            } else {
                color(c)
            }
        });
        for at in grips.into_iter().flatten().flatten().filter(|at| at.is_finite()) {
            p.circle_filled(at, 3.5, pal().accent);
        }
        if let Some((id, next, r)) = witness_preview {
            draw_marks(&dims3d::marks_of(&model, id, &next, &cam, dims3d::SCREEN * f64::from(ppp)), &|_, _| pal().accent);
            if let Some(edge) = r.edge {
                let edge = edge.map(|q| on_screen(&cam, rect, ppp, q));
                if edge.iter().all(|at| at.is_finite()) {
                    p.line_segment(edge, Stroke::new(2.0, pal().accent));
                }
            } else {
                let at = on_screen(&cam, rect, ppp, r.at);
                if at.is_finite() {
                    p.circle_stroke(at, 5.0, Stroke::new(2.0, pal().accent));
                }
            }
        }
        // The Aligned Dimension tool: what a click would pick, and once two are picked, the dimension its line would make.
        let dimming = matches!(self.tool, Tool::Dimension(..)) && sketch_z.is_none() && !picking;
        if !dimming {
            o.dim3.clear();
        }
        let dim_pick = |at: Pos2| dim_ref(scene, &cam, px(at), surface(&o.picker, &cam, at), ppp, &look3);
        // Specify Coordinates at a Point: the corner, edge or face a click would take, as a dimension's end snaps.
        let specifying = self.tool == Tool::SpecifyPoint && sketch_z.is_none() && !picking;
        if let Some(r) = hover.filter(|_| specifying && o.drag.is_none()).and_then(dim_pick) {
            let q = on_screen(&cam, rect, ppp, r.at);
            if let Some([a, b]) = r.edge {
                p.line_segment([on_screen(&cam, rect, ppp, a), on_screen(&cam, rect, ppp, b)], Stroke::new(3.0, pal().accent));
            }
            p.circle_stroke(q, 5.0, Stroke::new(1.5, pal().accent));
            if let Some(d) = &self.coordinates_dialog {
                crate::canvas::tag(&p, q + vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, d.pick_label());
            }
        }
        // The point of the work plane under the cursor, to the nearest 10 mm across: where a paste's middle goes.
        let paste_point = |at: Pos2| {
            let f = paste_plane?;
            cam.on(px(at), f.origin, f.normal).map(|q| [(q[0] / 10.0).round() * 10.0, (q[1] / 10.0).round() * 10.0, q[2]])
        };
        if let Some(at) = hover.filter(|_| o.drag.is_none())
            && let Some([lo, hi]) = paste_box
            && let Some(q) = paste_point(at)
        {
            let c = P2(q[0], q[1]) - (lo + hi) * 0.5;
            let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(|k| on_screen(&cam, rect, ppp, [k.0 + c.0, k.1 + c.1, q[2]]));
            p.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.5, pal().accent)));
            p.circle_stroke(on_screen(&cam, rect, ppp, q), 4.0, Stroke::new(1.5, pal().accent));
        }
        if let Some(at) = hover.filter(|_| dimming && o.drag.is_none()) {
            let accent = Stroke::new(1.5, pal().accent);
            let screen = |q: P3| on_screen(&cam, rect, ppp, q);
            match o.dim3.as_slice() {
                &[a, b] => {
                    let (from, to) = dims3d::ends([a, b]);
                    if let Some(on) = dims3d::line_through(&cam, from, to, px(at)) {
                        let type_name = bimcraft_core::dims::default_type(&model.dimension_types, bimcraft_core::model::DimKind::Aligned);
                        let d = Dimension3D {
                            view: Default::default(),
                            refs: [a, b],
                            at: on,
                            type_name: type_name.cloned().unwrap_or_default(),
                        };
                        draw_marks(&dims3d::marks_of(&model, 0, &d, &cam, dims3d::SCREEN * f64::from(ppp)), &|_, _| pal().accent);
                    }
                }
                picked => {
                    for r in picked {
                        p.circle_filled(screen(r.at), 3.5, pal().accent);
                    }
                    if let Some(r) = dim_pick(at) {
                        if let Some([a, b]) = r.edge {
                            p.line_segment([screen(a), screen(b)], Stroke::new(3.0, pal().accent));
                        }
                        p.circle_stroke(screen(r.at), 5.0, accent);
                        if let Some(first) = picked.first() {
                            p.extend(egui::Shape::dashed_line(&[screen(first.at), screen(r.at)], accent, 6.0, 4.0));
                        }
                    }
                }
            }
        }
        // The Measure tool: what a click would take, snapped to the model wherever that is, and the ruler, begun or laid.
        let measuring = matches!(self.tool, Tool::Measure(_)) && sketch_z.is_none() && !picking;
        let measure_pick = |at: Pos2| measure_point(scene, &cam, px(at), surface(&o.picker, &cam, at), ppp, &look3);
        if measuring {
            let screen = |q: P3| on_screen(&cam, rect, ppp, q);
            let aim = hover.filter(|_| o.drag.is_none()).and_then(measure_pick);
            // The chain so far, and on to the point under the cursor while it grows.
            let growing = o.chain_done.is_none() && !o.chain.is_empty();
            match aim.filter(|_| growing) {
                Some(r) => {
                    let mut chain = o.chain.clone();
                    // Back on its first point, it would close.
                    let closing = chain.len() >= 3 && closes(&cam, chain[0], r.at, ppp);
                    if !closing {
                        chain.push(r.at);
                    }
                    draw_chain(&p, &model, &chain, closing, &screen);
                }
                None => draw_chain(&p, &model, &o.chain, o.chain_done == Some(true), &screen),
            }
            if let Some(r) = aim {
                if let Some([a, b]) = r.edge {
                    p.line_segment([screen(a), screen(b)], Stroke::new(3.0, pal().accent));
                }
                p.circle_stroke(screen(r.at), 5.0, Stroke::new(1.5, pal().accent));
            }
        }
        // Rooms aren't seen in 3D but while selected: then a see-through solid in the selection's colour, from their bottom to
        // their top, over their boundary (an unbounded one's square).
        // With Rooms shown in the view's Visibility/Graphics (they are off in every new 3D view), all of them so.
        let all_rooms =
            active.and_then(|v| bimcraft_core::graphics::graphics_of(&model, v)).is_some_and(|g| g.resolved(&model).shows_in_3d("room"));
        let look = all_rooms.then(|| o.look(&model));
        if !o.rooms.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, &model)) {
            o.rooms = None;
        }
        let solids = &mut o.rooms.get_or_insert_with(|| (Arc::clone(&model), std::collections::BTreeMap::new())).1;
        let selected: std::collections::HashSet<Id> = selection.iter().copied().collect();
        // With rooms hidden, only the selection can hold one: a tower's million elements aren't walked on every frame.
        let rooms: Vec<Id> = match look {
            Some(_) => {
                model.elements.iter().filter(|(_, e)| matches!(e, bimcraft_core::model::Element::Room(_))).map(|(id, _)| *id).collect()
            }
            None => selected.iter().copied().collect::<std::collections::BTreeSet<Id>>().into_iter().collect(),
        };
        for id in rooms {
            let shown = selected.contains(&id) || look.as_ref().is_some_and(|l| l.shows(id));
            if let (true, Some(bimcraft_core::model::Element::Room(r))) = (shown, model.elements.get(id)) {
                let solid = solids.entry(id).or_insert_with(|| {
                    let (bottom, top) = model.room_span(r);
                    (model.room_outline(r).0, bottom, top)
                });
                room_solid(&p, solid, selected.contains(&id), &|q: P3| on_screen(&cam, rect, ppp, q));
            }
        }
        // The selected level's grips, and its plane as the held one would leave it.
        if let Some((_, z, extent)) = level {
            let shown = if o.grip.is_some() { regripped.unwrap_or(extent) } else { extent };
            let at = |q: P2| on_screen(&cam, rect, ppp, [q.0, q.1, z]);
            if o.grip.is_some() {
                let [lo, hi] = shown;
                let ring = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(at).to_vec();
                p.add(egui::Shape::closed_line(ring, Stroke::new(1.5, pal().accent)));
            }
            for g in geom::edge_grips(shown).into_iter().filter(|g| at(*g).is_finite()) {
                let r = Rect::from_center_size(at(g), vec2(9.0, 9.0));
                p.rect_filled(r, 1.0, pal().surface);
                p.rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
            }
        }
        // The section box's frame, as the held grip would leave it.
        let projected = cam.projected();
        let screen = |p: P3| {
            let (x, y, _) = projected(p);
            rect.min + vec2(x as f32 / ppp, y as f32 / ppp)
        };
        // A curtain wall selected shows by its outline, and the part Tab has picked, and the one it would go to, on it.
        if self.curtain_part.is_none() {
            for w in selection.iter().filter_map(|i| model.wall(*i).filter(|_| crate::curtain::is_curtain(&model, *i))) {
                let ring = bimcraft_core::curtain::outline_on_face(&model, w).iter().map(|q| screen(*q)).collect();
                crate::curtain::mark_wall(&p, ring);
            }
        }
        let under_cursor = crate::curtain::wall_to_tab(&model, &self.selection, &self.tool)
            .filter(|_| !cycling || !self.project_tab.advancing_owners())
            .zip(hover)
            .and_then(|(id, at)| {
                let w = model.wall(id)?;
                let (along, up) = bimcraft_core::curtain::on_plane(&model, w, cam.point_at(px(at), 0.0), cam.point_at(px(at), 1000.0))?;
                let reach = crate::curtain::REACH.max(f64::from(crate::canvas::PICK) * wall_mm_per_pixel(&cam, &model, w, along, up));
                let list = self.curtain_laid.of(&model, id).at(along, up, reach);
                Some((
                    id,
                    match active {
                        Some(view) => crate::curtain::shown_parts(&model, view, list),
                        None => list,
                    },
                ))
            });
        self.curtain_aim = under_cursor.and_then(|(id, list)| crate::curtain::next_part(self.curtain_part, id, &list));
        if let Some((id, part)) = self.curtain_aim {
            let l = self.curtain_laid.of(&model, id);
            for ring in model.wall(id).map_or_else(Vec::new, |w| bimcraft_core::curtain::face_rings(&l, &model, w, part)) {
                crate::curtain::mark_part(&p, ring.iter().map(|q| screen(*q)).collect(), false);
            }
        }
        if let Some((id, first)) = self.curtain_part {
            let l = self.curtain_laid.of(&model, id);
            for part in std::iter::once(first).chain(self.curtain_more.iter().copied().filter(|a| *a != first)) {
                for ring in model.wall(id).map_or_else(Vec::new, |w| bimcraft_core::curtain::face_rings(&l, &model, w, part)) {
                    crate::curtain::mark_part(&p, ring.iter().map(|q| screen(*q)).collect(), true);
                }
            }
        }
        // The framing member a Tab would go to under the cursor, and the one it has picked: their edges.
        self.framing_aim = crate::framing_members::tab_wall(&model, &self.selection, hovered, self.tool == Tool::Modify)
            .zip(hover)
            .and_then(|(id, at)| {
                let list = crate::framing_members::on_ray(&model, id, cam.point_at(px(at), 0.0), cam.point_at(px(at), 1000.0));
                crate::framing_members::next_member(self.framing_member.as_ref(), id, &list)
            });
        for (member, picked) in [(self.framing_aim.clone(), false), (self.framing_member.clone(), true)] {
            if let Some((id, k)) = member {
                let edges: Vec<[egui::Pos2; 2]> =
                    crate::framing_members::edges(&model, id, &k).into_iter().map(|[a, b]| [screen(a), screen(b)]).collect();
                crate::framing_members::mark_edges(&p, &edges, picked);
            }
        }
        // The column or beam side whose finish is being set in its dialog: that face lit and
        // named in 3D, as on the plan.
        if let Some((id, side, phase)) = &self.member_face_lit
            && let Some(e) = model.elements.get(*id)
            && let Some(face) = model.member_side_face(e, Some(phase), *side)
        {
            let ring: Vec<egui::Pos2> = face.quad.iter().map(|q| screen(*q)).collect();
            let mid = ring.iter().fold(egui::Vec2::ZERO, |a, q| a + q.to_vec2()) / ring.len() as f32;
            crate::properties::mark_member_face(&p, ring, *side, egui::pos2(mid.x, mid.y));
        }
        // The part of a railing Tab has picked.
        crate::railingtype::mark_part(&p, &model, self.railing_part.as_ref(), &self.selection, |q| {
            let at = screen(q);
            at.is_finite().then_some(at)
        });
        // The Curtain Grid tool: where the cursor would place a line on the wall's plane.
        let face_wall = match self.tool {
            Tool::CurtainGrid { wall, .. } | Tool::CurtainSegment { wall } => Some(wall),
            Tool::Move(_) => self.curtain_part.filter(|(_, at)| at.is_grid()).map(|(id, _)| id),
            _ => None,
        };
        let face_at = |at: Pos2| {
            bimcraft_core::curtain::on_plane(&model, model.wall(face_wall?)?, cam.point_at(px(at), 0.0), cam.point_at(px(at), 1000.0))
        };
        if matches!(self.tool, Tool::CurtainGrid { .. }) {
            let aim = hover.and_then(face_at);
            self.curtain_hover = crate::curtain::grid_aim(&model, &self.tool, aim);
            if let Some((id, at, way)) = self.curtain_hover
                && let Some(w) = model.wall(id)
            {
                let [a, b] = bimcraft_core::curtain::line_on_face(&model, w, way, at);
                p.line_segment([screen(a), screen(b)], egui::Stroke::new(2.0, pal().accent));
            }
        }
        if matches!(self.tool, Tool::CurtainSegment { .. }) {
            let aim = hover.and_then(face_at);
            self.curtain_segment_hover = crate::curtain::segment_aim(&model, &self.tool, aim);
            if let Some((id, at)) = self.curtain_segment_hover
                && let Some([a, b]) = model.wall(id).and_then(|w| bimcraft_core::curtain::segment_on_face(&model, w, at))
            {
                p.line_segment([screen(a), screen(b)], egui::Stroke::new(3.0, pal().accent));
            }
        }
        if let Some(b) = reboxed.or(framed)
            && let Some(over) = &frame
        {
            let lit = match (box_selected, hot_frame) {
                (true, _) => crate::section_box::Lit::Selected,
                (_, true) => crate::section_box::Lit::Hovered,
                _ => crate::section_box::Lit::No,
            };
            crate::section_box::draw(&p, &cam, b, modify, (o.boxing.map(|(k, _)| k), o.hot_grip), (over, lit), screen);
        }
        // The others in a Co-Work session: what they selected, and where they look from.
        crate::cowork::paint_3d(&p, &self.cowork, &mut self.cowork_seen, &model, scene, &|q: P3| on_screen(&cam, rect, ppp, q));
        // The held handle's element as it would stand, and its height beside the arrow; then the handles, where they are now.
        if let (Some((id, h, ..)), Some((to, z))) = (o.handle, held_to) {
            for ring in handles::preview(&model, id, h, to, z) {
                let ring: Vec<Pos2> = ring.into_iter().map(&screen).filter(|q| q.is_finite()).collect();
                p.add(egui::Shape::closed_line(ring, Stroke::new(1.5, pal().accent)));
            }
            let at = screen([to.0, to.1, z]);
            if h.vertical() && at.is_finite() {
                crate::canvas::tag(&p, at + vec2(14.0, -8.0), egui::Align2::LEFT_BOTTOM, model.with_unit(z));
            }
            if let Some(stretch) = &stretch
                && at.is_finite()
            {
                let length = model.with_unit(stretch.length(to));
                let detail = match o.wall_end_lock {
                    Some(wall_drag::Lock::Reference(r)) => {
                        let guide = r.guide.map(|q| screen([q.0, q.1, z]));
                        if guide.iter().all(|q| q.is_finite()) {
                            p.extend(egui::Shape::dashed_line(&guide, Stroke::new(2.0, pal().accent), 6.0, 4.0));
                        }
                        p.circle_stroke(at, 6.0, Stroke::new(2.0, pal().accent));
                        match r.clearance {
                            Some(gap) => tf("Wall clearance {}", &[&model.with_unit(gap)]),
                            None => t("Aligned to wall").to_string(),
                        }
                    }
                    Some(wall_drag::Lock::Length { major, .. }) => {
                        p.circle_stroke(at, if major { 8.0 } else { 5.0 }, Stroke::new(if major { 3.0 } else { 2.0 }, pal().accent));
                        String::new()
                    }
                    None => String::new(),
                };
                let label = if detail.is_empty() { length } else { format!("{length} · {detail}") };
                crate::canvas::tag(&p, at + vec2(14.0, -8.0), egui::Align2::LEFT_BOTTOM, label);
            }
        }
        if let Some(id) = single.filter(|_| o.placement_drag.is_none()) {
            placement::selected_window(&p, &model, id, screen, |at| pick(&o.picker, at).is_some_and(|hit| hit.id == id));
        }
        // A selected wall's location line, as a plan shows it, along its base.
        if let Some(id) = single {
            let line: Vec<Pos2> = handles::location_line(&model, id).into_iter().map(&screen).filter(|q| q.is_finite()).collect();
            let hot =
                o.handle.is_none() && o.hot_handle.is_none() && o.hot_grip.is_none() && hover.is_some_and(|at| line_at(&cam, at).is_some());
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            p.extend(egui::Shape::dashed_line(&line, Stroke::new(if hot { 3.0 } else { 1.5 }, pal().accent), 8.0, 5.0));
        }
        for (h, q) in &own_handles {
            let arrow = single.and_then(|id| handles::arrow(&model, id, *h));
            draw_handle(&p, &cam, *h, *q, arrow, o.handle.map(|(_, held, ..)| held), o.hot_handle, screen);
        }
        // The drawing tools take their points on the face under the cursor (`workplane`), snapped as its level's plan snaps:
        // a wall chain under way on the plane its first point found, a run's end on the face it is clicked on (where there is
        // none, the plane of its start). The point is shown as a plan shows a snap, and the wall or run from the point before.
        let drawing = draws_on_faces(&self.tool) && sketch_z.is_none();
        let last3 = o.plane.filter(|(q, _)| base_point(&self.tool) == Some(*q));
        let held = last3.filter(|_| matches!(self.tool, Tool::Wall(_))).map(|(_, p)| p);
        let fallback = last3.filter(|_| matches!(self.tool, Tool::Run(..))).map(|(_, p)| p);
        let standing = matches!(self.tool, Tool::Component | Tool::Fixture(_));
        let aimed = |picker: &Option<Picker>, at: Pos2| -> Option<(P3, CursorPlane, Found)> {
            let under = picker.as_ref().and_then(|k| k.surface(Some(scene), &cam, px(at)));
            // A component stands on the ground however it slopes; the other tools take level faces.
            let ground = under.filter(|_| standing).and_then(|u| Some((u.at, ground_plane(&model, u)?)));
            let (q, plane) = match ground {
                Some(found) => found,
                None => aim(&model, &cam, px(at), held, fallback, under)?,
            };
            let f = snap3d(&model, &cam, px(at), ppp, q, plane, &from, shift, &snaps);
            Some(([f.at.0, f.at.1, plane.z], plane, f))
        };
        if let Some((q, plane, found)) = hover.filter(|_| drawing && o.drag.is_none()).and_then(|at| aimed(&o.picker, at))
            && let at = screen(q)
            && at.is_finite()
        {
            // The point before, at the height of the plane it went on.
            let before = base_point(&self.tool).map(|b| [b.0, b.1, last3.map_or(plane.z, |(_, p)| p.z)]);
            if let Some(b) = before
                && let from = screen(b)
                && from.is_finite()
            {
                p.line_segment([from, at], Stroke::new(1.0, pal().accent));
                let long = P2(b[0], b[1]).dist(P2(q[0], q[1])).hypot(q[2] - b[2]);
                crate::canvas::tag(&p, at + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, model.with_unit(long));
            }
            let diamond = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|d| at + d).to_vec();
            p.add(egui::Shape::closed_line(diamond, Stroke::new(2.0, pal().accent)));
            // What it snapped to, of which element; a free point, the face it's on.
            let (kind, of) = match found.kind {
                Kind::Free => (Kind::Nearest, Some(plane.on)),
                k => (k, found.source),
            };
            let name = match of.and_then(|id| Some((id, model.elements.get(id)?))) {
                Some((id, e)) => tf("{} of {} {}", &[t(kind.name()), &crate::lang::category(e.category(), false), &id.to_string()]),
                None => t(kind.name()).to_string(),
            };
            crate::canvas::tag(&p, at + vec2(12.0, 14.0), egui::Align2::LEFT_TOP, name);
        }
        // A pipe, a duct, a cable tray or a conduit goes on the active work plane, whatever its angle.
        let routed = |at: Pos2| {
            let r = route.as_ref()?.as_ref().ok()?;
            r.land(
                &model,
                &cam,
                px(at),
                f64::from(ppp),
                shift,
                &|id| look3.shows(id),
                crate::connectors::marked(&self.routing, &self.tool, at, r.carrier),
            )
        };
        if let Some(Ok(r)) = &route
            && let Some(l) = hover.filter(|_| sketch_z.is_none() && o.drag.is_none()).and_then(routed)
        {
            r.show(&p, &model, l, &screen);
        }
        // Where a click lands on the floor being shaped, in plan: a point or corner within reach of it, else on an edge within
        // reach (the edge, to light up), else its top there.
        let snapped = |at: Pos2| -> Option<(P2, Option<[P3; 2]>, Option<bimcraft_core::view3d::ShapeSnap>)> {
            let f = shaping.as_ref()?;
            shape_snap_3d(&model, f, &cam, px(at), 8.0 * f64::from(ppp))
                .map(|(q, e, k)| (q, e, Some(k)))
                .or_else(|| on_floor_top(&model, f, &cam, px(at)).map(|q| (q, None, None)))
        };
        let landing = |at: Pos2| snapped(at).map(|(q, ..)| q);
        // What a click there would pick, lit: a point or an edge.
        let lit = hover
            .filter(|_| lifting && o.lift.is_none())
            .and_then(|h| crate::shape::Sub::of(&kept.as_ref()?.picks.in_3d(&cam, px(h), 8.0 * f64::from(ppp))));
        let mut labels: Vec<(Pos2, P2, Vec<P2>, String)> = Vec::new();
        // Pick New Host on a component: the face under the pointer, looking through the component and its nested parts.
        let rehosting = self.rehost.as_ref().filter(|_| self.tool == Tool::PickNewHost && sketch_z.is_none() && !picking);
        let rehosting = rehosting.and_then(|r| Some((r, r.own()?)));
        let new_host = |picker: &Option<Picker>, at: Pos2| {
            let (r, own) = rehosting?;
            let under = surface(picker, &cam, at);
            let under = if under.is_some_and(|s| own.contains(&s.id)) { scene.surface_past(&cam, px(at), &look3, own) } else { under };
            Some(r.in_space(under))
        };
        if let (Some((r, _)), Some(at)) = (rehosting, hover.filter(|_| o.drag.is_none()))
            && let Some(aimed) = new_host(&o.picker, at)
        {
            match aimed.and_then(|params| r.ghost(&params)) {
                Ok(ghost) => openings::paint_component(&p, &ghost, &screen),
                Err(why) => crate::canvas::tag(&p, at + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, why),
            }
        }
        if let (Some(f), Some(height)) = (&shaping, &tops) {
            // The creases the drag would leave where they'd be others, dashed over the ones there are, and the contours.
            if let (Some(id), Some(now), Some(held)) = (shaped, &kept, &preview) {
                let kept = self.shape_cache.change(&model, id, now, f, held);
                let seen = |[a, b]: &[P3; 2]| Some([screen(*a), screen(*b)]).filter(|[a, b]| a.is_finite() && b.is_finite());
                for e in kept.change.creases.iter().filter_map(seen) {
                    p.extend(egui::Shape::dashed_line(&e, Stroke::new(1.5, pal().accent), 6.0, 4.0));
                }
                for e in kept.change.contours.iter().filter_map(seen) {
                    p.line_segment(e, Stroke::new(2.0, pal().accent));
                }
            }
            // Its points, edges, split lines and creases as edit mode colours them; the grip under the cursor lit, the
            // selection thick.
            if let Some(kept) = &kept {
                crate::shape::draw_marks(&p, &kept.marks, screen, &picked, lit);
            }
            let held: Vec<P2> = o.lift.as_ref().map(|(qs, ..)| qs.clone()).unwrap_or_default();
            let by = lifted_by.unwrap_or(0.0);
            // A selected point's offset from the top as it would be without the shape, as Revit dimensions it: plumb, an
            // arrow at each end, the distance beside it.
            for s in &picked {
                let crate::shape::Sub::Point(q) = *s else { continue };
                let (flat, up) = (model.floor_top(f).at(q), model.shape_height(f, q));
                if up.abs() < 0.5 {
                    continue;
                }
                let (a, b) = (screen([q.0, q.1, flat]), screen([q.0, q.1, flat + up]));
                if !(a.is_finite() && b.is_finite()) || a.distance(b) < 12.0 {
                    continue;
                }
                // Left of its ▲/▼, clear of its label on the right.
                let (a, b) = (a + vec2(-26.0, 0.0), b + vec2(-26.0, 0.0));
                p.line_segment([a, b], Stroke::new(1.0, pal().accent));
                for (tip, from) in [(a, b), (b, a)] {
                    let u = (tip - from).normalized();
                    let n = vec2(-u.y, u.x) * 3.0;
                    p.add(egui::Shape::convex_polygon(vec![tip, tip - u * 7.0 + n, tip - u * 7.0 - n], pal().accent, Stroke::NONE));
                }
                crate::canvas::tag(&p, a + (b - a) * 0.5 + vec2(-6.0, 0.0), egui::Align2::RIGHT_CENTER, model.length(up.abs()));
            }
            // What's held, where the drag takes it.
            for at in held.iter().filter_map(|q| top_at(*q)) {
                let (from, to) = (screen(at), screen([at[0], at[1], at[2] + by]));
                if from.is_finite() && to.is_finite() {
                    p.line_segment([from, to], Stroke::new(1.5, pal().accent));
                    p.circle_filled(to, 5.5, pal().accent);
                }
            }
            // Each point's height beside it, and the selection's (an edge's at its middle, ▲/▼ beside it): a click on one
            // types it; a held one's follows the drag.
            // Only those in sight, and none but the selection's when they are too many to read.
            let sight = rect.expand(40.0);
            let mut items: Vec<(P2, Vec<P2>)> = f
                .shape
                .points
                .iter()
                .filter(|x| sight.contains(screen([x.at.0, x.at.1, height(x.at)])))
                .map(|x| (x.at, vec![x.at]))
                .collect();
            if items.len() > crate::shape::LABELS {
                items.clear();
            }
            for s in &picked {
                if !items.iter().any(|(q, _)| q.dist(s.at()) <= TOL) {
                    items.push((s.at(), s.ends()));
                }
            }
            for (q, ends) in items {
                let Some(at) = anchor(&ends) else { continue };
                let is_held = !held.is_empty() && ends.iter().all(|e| held.iter().any(|h| h.dist(*e) <= TOL));
                let lift = if is_held { by } else { 0.0 };
                let to = screen([at[0], at[1], at[2] + lift]);
                if !to.is_finite() {
                    continue;
                }
                let text = crate::shape::heights_text(&model, f, height, &ends, base, lift);
                if is_held {
                    crate::canvas::tag(&p, to + vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, text);
                } else {
                    labels.push((to + vec2(8.0, -8.0), q, ends.clone(), text));
                }
                if lifting && picked.iter().any(|s| s.at().dist(q) <= TOL) {
                    crate::shape::arrows(&p, to);
                }
            }
            // Where a click would add a point, or end the split line begun; the edge it snaps to lit.
            if adding && let Some((q, edge, kind)) = hover.and_then(snapped) {
                if let Some([a, b]) = edge {
                    let (a, b) = (screen(a), screen(b));
                    if a.is_finite() && b.is_finite() {
                        p.line_segment([a, b], Stroke::new(3.0, pal().accent));
                    }
                }
                if let Some(at) = top_at(q) {
                    let to = screen(at);
                    let surface = at[2] - base.at(&model, f, q);
                    let z = if add_remove {
                        add_remove_z
                    } else {
                        match (point_tool, along) {
                            (true, true) => surface + offset,
                            (true, false) => typed_z.unwrap_or(surface),
                            _ => surface,
                        }
                    };
                    crate::canvas::tag(&p, to + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, model.length(z));
                    match split_start.and_then(top_at) {
                        Some(start) => {
                            p.line_segment([screen(start), to], Stroke::new(1.5, pal().accent));
                        }
                        None if kind.is_none() => {
                            p.circle_stroke(to, 4.0, Stroke::new(1.5, pal().accent));
                        }
                        None => {}
                    }
                    if let Some(kind) = kind {
                        crate::shape::snap_marker(&p, to, kind);
                    }
                }
            }
        }
        // A click on a grip picks nothing behind it.
        let click = response.clicked().then(|| response.interact_pointer_pos()).flatten().or(self.canvas.quick_press());
        // Drawn out of a connector: let go where the run goes.
        let click = if self.canvas.pull.on() { self.canvas.pull.let_go(&self.tool, ui.ctx()) } else { click };
        let click = click.filter(|_| !placement_captured && !released_handle);
        let click = click.filter(|at| !framed.is_some_and(|b| modify && crate::section_box::grip_at(b, *at, screen).is_some()));
        let click = click.filter(|at| handle_at(&cam, *at).is_none());
        let cloud_hit = click.filter(|_| cloud_pickable).and_then(|at| o.revision_cloud_at(&model, revision_frame, at, &selection));
        // One on its frame selects the box; with Ctrl or Shift, which add to a selection of elements, it goes to what's behind.
        let on_box = cloud_hit.is_none() && click.is_some_and(on_frame) && click_modifiers(ui).is_none();
        let click = click.filter(|_| !on_box);
        let patched = cloud_hit.is_none() && click.is_some_and(|at| on_patch(&o.picker, &cam, at));
        let click = click.filter(|_| !patched);
        // Shape Editing's clicks are the floor's, not the picture's; one on a height label is the label's.
        let label_rects: Vec<Rect> =
            labels.iter().map(|(at, _, _, text)| crate::shape::label_rect(ui, *at, text).expand2(vec2(18.0, 2.0))).collect();
        let shape_click = click.filter(|at| shaping.is_some() && !label_rects.iter().any(|r| r.contains(*at)));
        let shape_reach = 8.0 * f64::from(ppp);
        let landed = shape_click.map(|at| (landing(at), px(at)));
        let click = click.filter(|_| shaping.is_none());
        let transferred = click.filter(|_| transfer.is_some()).map(|at| dim_at(at).or_else(|| pick(&o.picker, at).map(|h| h.id)));
        let click = click.filter(|_| transfer.is_none());
        // While sketching here a click is the sketch's, with what's under it for Pick Walls and Pick Lines.
        let under = click.filter(|_| sketch_z.is_some()).and_then(|at| pick(&o.picker, at)).map(|h| h.id);
        // A dimension's lines and revision annotations are picked before what the picture shows under them.
        // Site's points the view shows, as marks over the picture; a click on one picks it before what's under it.
        for (pt, c) in &points {
            let lit = pt.id(&model).is_some_and(|id| lit_ids.contains(&id) || hovered == Some(id));
            crate::coordinates::paint_point(&p, *c, *pt, lit);
        }
        let chooses_owner = cycling && self.project_tab.advancing_owners();
        let point_hit = click
            .filter(|_| modify && sketch_z.is_none() && self.roof_edge_edit.is_none() && !picking)
            .and_then(|at| point_at(at).find(|id| !chooses_owner || Some(at) != hover || hovered == Some(*id)));
        let clicked = click.filter(|_| sketch_z.is_none() && !picking && point_hit.is_none()).map(|at| {
            if chooses_owner && Some(at) == hover {
                hovered
            } else {
                dim_at(at).filter(|_| modify).or(cloud_hit).or_else(|| pick(&o.picker, at).map(|h| h.id))
            }
        });

        // A Site tool's click: the plan point of what the picture shows there, or of the lowest level's plane where it
        // shows nothing, and how many mm a few pixels are there.
        let site_point = |at: Pos2| -> Option<P2> {
            let on = surface(&o.picker, &cam, at).map(|s| s.at).or_else(|| {
                let ground = model.levels().first().map(|(_, l)| l.elevation)?;
                cam.on_plane(px(at), ground)
            })?;
            Some(P2(on[0], on[1]))
        };
        let site_click = click.filter(|_| site_tool).map(|at| {
            let q = site_point(at);
            let reach = q.zip(site_point(at + vec2(12.0, 0.0))).map_or(500.0, |(a, b)| a.dist(b).clamp(1.0, 5000.0));
            (q, reach)
        });
        // The points a Site tool holds, marked where they are.
        for q in site_marks {
            let c = on_screen(&cam, rect, ppp, q);
            p.circle_filled(c, 4.0, crate::style::pal().accent);
            p.circle_stroke(c, 5.0, egui::Stroke::new(1.0, Color32::WHITE));
        }
        let dim_click = click.filter(|_| dimming).map(|at| (px(at), dim_pick(at)));
        let measure_click = click.filter(|_| measuring).map(measure_pick);
        // Where on the face a Trim click is: the side of the wall it keeps.
        let trim_at = click.filter(|_| trimming).and_then(|at| surface(&o.picker, &cam, at)).map(|s| s.at);
        let specify_click = click.filter(|_| specifying).and_then(dim_pick);
        let paste_click = click.filter(|_| pasting).map(paste_point);
        // The face of what's clicked, as paint names the faces of an element.
        let face = click.and_then(|at| pick(&o.picker, at).map(|h| h.face).filter(|f| !f.is_empty()));
        // A component's face under the click, as its family names it: what Paint paints of it.
        let component_face = click.filter(|_| paint || unpaint).and_then(|at| {
            let under = surface(&o.picker, &cam, at)?;
            Some((under.id, model.component_face(under.id, under.at, under.normal)?))
        });
        // Place on Face: the face under the click, of what hosts components, by its role.
        let on_face = drawing && placing_on_face;
        let face_target = click.filter(|_| on_face).map(|at| {
            let under = o.picker.as_ref().and_then(|k| k.surface(Some(scene), &cam, px(at)));
            under.and_then(|u| Some((u.id, model.face_role(u.id, u.at, u.normal)?, u.at)))
        });
        let routed_to = click.filter(|_| route.is_some()).and_then(routed);
        let host_click = click.filter(|_| rehosting.is_some()).and_then(|at| new_host(&o.picker, at));
        let target = click.filter(|_| drawing && !on_face).and_then(|at| aimed(&o.picker, at));
        let roof_edge_hit =
            click.and_then(|at| self.roof_edge_edit.as_ref().and_then(|edit| edit.hit(at, |q| on_screen(&cam, rect, ppp, q))));
        if let Some(edit) = &self.roof_edge_edit {
            edit.paint(&p, |q| on_screen(&cam, rect, ppp, q), hover);
        }
        // What an edit tool's click is on: the element and the point of it.
        let edit_hit = click.filter(|_| editing).and_then(|at| surface(&o.picker, &cam, at)).map(|s| (s.id, s.at));
        // Array: the cursor on the work plane, what is under it for a path, and whether this frame clicked.
        let arraying = matches!(self.tool, Tool::Array(_));
        let array_under = hover.filter(|_| arraying).and_then(|at| pick(&o.picker, at)).map(|h| h.id);
        let array_at = hover.filter(|at| arraying && rect.contains(*at)).map(px);
        // What Array's point snaps to: a corner or an edge seen near the cursor, as Measure's does.
        let array_snap = array_at.and_then(|at| measure_point(scene, &cam, at, None, ppp, &look3)).map(|r| (r.at, r.edge));
        let array_click = arraying && clicked.is_some();
        if let (Some(transfer), Some(found)) = (transfer, transferred) {
            self.transfer_click(transfer, found);
        }
        if on_box {
            self.pick_up(Vec::new(), egui::Modifiers::NONE);
            self.section_box_sel = active;
            if self.section_box_selected().is_some() {
                self.raise_context();
            }
        }
        match clicked {
            Some(_) if self.roof_edge_edit.is_some() => self.roof_edge_pick(roof_edge_hit, click_modifiers(ui)),
            Some(_) if self.curtain_face_tool() => {
                let on = click.and_then(face_at);
                self.curtain_face_click(on);
            }
            // A member of a group is picked as its group, as in a plan.
            Some(found) if modify => {
                let chain = self.canvas.chain_members();
                // A dormer cut by its outline, over the roof and the wall that meet there.
                let found = if found.is_some() && found == cloud_hit {
                    found
                } else {
                    click.and_then(|at| self.dormer_cut_under(px(at))).or(found)
                };
                let picked: Vec<Id> = if chain.is_empty() { found.into_iter().collect() } else { chain };
                let found = self.group_picks(&model, &picked, true);
                self.pick_up(found.clone(), click_modifiers(ui));
                self.part_pick_up(&model, &found);
                self.canvas.chain_clear();
                // The second of two clicks on it edits it.
                if response.double_clicked() && !click_modifiers(ui).any() {
                    self.open_double_clicked();
                }
            }
            Some(Some(id)) if demolish => self.demolish(id),
            // A face of no form of its family (an adaptive component's, an imported mesh's) takes paint on the whole of it.
            Some(Some(id)) if paint || unpaint => match component_face.filter(|(on, at)| *on == id && !at.form.is_nil()) {
                Some((_, at)) => self.paint_component_face(id, at, unpaint),
                None => self.paint_face(id, face, unpaint),
            },
            // Nothing under the cursor: nothing to take down, or to paint.
            Some(None) if demolish || paint || unpaint => {}
            Some(_) if on_face => match face_target.flatten() {
                Some((id, face, at)) => self.place_component_on_face(id, face, at),
                None => {
                    self.status = Status {
                        text: t("Pick a face of a wall, a floor, a ceiling or a roof to place it on.").into(),
                        error: true,
                        folders: Vec::new(),
                    }
                }
            },
            Some(_) if route.is_some() && sketch_z.is_none() => {
                if let Some(route) = route {
                    self.place_routed_in_space(route, routed_to);
                }
            }
            Some(_) if drawing && !self.tool_works_in(Sheet::View3D) => {
                self.click_elsewhere(Sheet::View3D);
            }
            Some(_) if drawing => match target {
                Some((q, plane, _)) => self.draw3d(q, plane),
                None => self.status = Status { text: self.needs_face(), error: true, folders: Vec::new() },
            },
            Some(_) if dimming || measuring || specifying || pasting || host_click.is_some() => {}
            Some(Some(id)) if attaching && attach_target(&model, id) => self.attach_to(id),
            Some(on) if joining.is_some() => self.join_roof_to(on),
            Some(Some(id)) if digging.is_some() => self.excavate_pick(id),
            Some(_) if digging.is_some() => {}
            Some(Some(id)) if trimming && model.wall(id).is_some() => {
                let on = trim_at.map_or_else(|| model.wall(id).map_or(P2(0.0, 0.0), |w| (w.start + w.end) * 0.5), |q| P2(q[0], q[1]));
                self.trim_click(Some(id), on);
            }
            Some(_) if trimming => {}
            Some(_) if attaching => {}
            Some(_) if site_tool => {
                if let Some((q, reach)) = site_click {
                    self.site_click_3d(q, reach);
                }
            }
            // `align_material.rs` takes its own clicks.
            Some(_) if self.tool == Tool::AlignMaterial => {}
            Some(on) if self.tool == Tool::DormerCut => self.dormer_cut_click(on.is_some()),
            Some(_) if by_camera::picks_by_camera(&self.tool) => self.camera_click(None),
            Some(_) if arraying => {}
            Some(_) if editing => self.edit_click(edit_point, edit_hit),
            Some(_) => self.click_unplaced(Sheet::View3D),
            None => {}
        }
        if let Some(params) = host_click {
            self.rehost_commit(params);
        }
        if let Some(r) = specify_click {
            self.specify_at(r.at);
        }
        match paste_click {
            Some(Some(q)) => self.paste_at3(q),
            Some(None) => {
                self.status = Status {
                    text: t("click on the work plane, where the view doesn't run along it").into(),
                    error: true,
                    folders: Vec::new(),
                }
            }
            None => {}
        }
        if let Some(id) = point_hit {
            self.pick_up(vec![id], click_modifiers(ui));
        }
        if let Some((at, r)) = dim_click {
            self.dim3_click(&cam, at, r);
        }
        match measure_click {
            Some(Some(r)) => {
                let o = &mut self.orbit;
                // A chain done, the click begins another; back on the first point of three or more, it closes.
                if o.chain_done.take().is_some() {
                    o.chain.clear();
                }
                if o.chain.len() >= 3 && closes(&cam, o.chain[0], r.at, ppp) {
                    o.chain_done = Some(true);
                } else if o.chain.last() != Some(&r.at) {
                    o.chain.push(r.at);
                }
            }
            Some(None) => {
                self.status =
                    Status { text: t("Pick a corner, an edge or a face of the model to measure.").into(), error: true, folders: Vec::new() }
            }
            None => {}
        }
        // The selection box being dragged, and what one let go picks.
        if let (Some(from), Some(now)) = (self.orbit.select, latest) {
            let local = |q: Pos2| (q.x - rect.min.x, q.y - rect.min.y);
            p.extend(crate::canvas::box_shapes(rect, local(from), local(now)));
        }
        if let Some(found) = boxed_ids {
            let found = self.group_picks(&model, &found, true);
            self.pick_up(found, click_modifiers(ui));
        }
        if let Some(surface) = sketch_z {
            let plane = Plane { cam, rect, ppp, surface };
            if let Some((from, to)) = selected_box {
                self.sketch3d_box(&plane, from, to, click_modifiers(ui));
            }
            self.sketch3d(ui, &response, &p, plane, click.filter(|_| !picking), under, tabbed);
        }
        if let Some(ring) = patch.filter(|_| patch_lit) {
            let name = self.work_plane_name();
            crate::workplane::name_patch(&p, ring, &name);
        }
        if patched {
            self.open_work_plane();
        }
        self.paint_dormer_cut(&p, &screen);
        if self.tool == Tool::AlignMaterial {
            let rays = |at: Pos2| {
                let on = cam.point_at(px(at), 0.0);
                let from = cam.eye().unwrap_or_else(|| cam.point_at(px(at), 1e6));
                vec![(from, std::array::from_fn(|k| on[k] - from[k]))]
            };
            let hit = hover.filter(|at| rect.contains(*at)).and_then(|at| {
                let o = &self.orbit;
                o.picker.as_ref()?.surface(o.scene.as_ref().map(|(_, s)| s.as_ref()), &cam, px(at))
            });
            let seen = |_: Pos2| match hit {
                Some(s) => crate::align_material::Seen::At(s.id, s.at, s.normal),
                None => crate::align_material::Seen::Only(None),
            };
            self.align_material_in(ui, &response, &p, &crate::align_material::Eyes { rays: &rays, screen: &screen, seen: &seen });
        }
        self.paint_by_camera(&p, &screen, !self.passive);
        self.paint_sweep_edit(ui, &p, &screen, Some(&(&cam).into()));
        let marks = self.connector_marks(ui, &model, hovered, None, &|q| Some(screen(q)).filter(|at| at.is_finite()));
        crate::connectors::paint(&p, &marks, hover);
        // The edit tool's point, the shadow of what it would move and the line to it; on a plane facing the camera, a word saying so.
        if editing {
            self.paint_edit(&p, edit_point, &screen);
            self.paint_facing(&p, rect);
        }
        if arraying {
            self.array_3d(&p, &cam, (array_at, array_snap), array_under, array_click, &screen);
        }
        // What a Pick of the work plane would take.
        let m = &self.session.model;
        if let (Some(picking), Some((_, scene))) = (self.work_plane_picking(), &self.orbit.scene) {
            let look = Look::of_3d_view(m, self.active_3d());
            let aim = |at: Pos2| crate::workplane::aim(scene, &cam, px(at), picking, &look, ppp);
            if let Picking::Points(picked) = picking {
                for q in picked {
                    p.circle_filled(screen(*q), 4.0, pal().accent);
                }
            }
            if let Some(a) = hover.and_then(aim) {
                crate::workplane::draw_aim(&p, &a, screen);
            }
            if let Some(at) = click {
                let aimed = aim(at);
                self.work_plane_pick(aimed);
            }
        }
        // A right click on Tab's chain takes it before the menu opens, as a click does.
        if response.secondary_clicked() {
            let chain = self.canvas.chain_members();
            if !chain.is_empty() {
                self.pick_up(chain, egui::Modifiers::NONE);
                self.canvas.chain_clear();
            }
            let at = response.interact_pointer_pos();
            self.right_click_railing(&model, |rl| {
                let at = at?;
                let sight = cam.sight(px(at));
                bimcraft_core::railings::point_on_ray(&model, rl, sight[0], sight[1])
            });
        }
        if response.secondary_clicked() {
            self.truss_here = None;
        }
        self.context_menu(&response);
        if let Some((id, [lo, hi])) = moved {
            self.run("modify", json!({"id": id, "extent": [[lo.0, lo.1], [hi.0, hi.1]]}));
        }
        // The box of the view shown, which is the one drawn.
        if let Some((lo, hi)) = boxed_to {
            let mut params = json!({"min": lo, "max": hi});
            if let Some(v) = active {
                params["view"] = json!(v);
            }
            self.run("section_box", params);
        }
        if let Some(params) = sweep_extent {
            self.run("wall_sweep_extent", params);
        }
        if let Some((command, params)) = handled {
            self.run(command, params);
        }
        // This view's drag's preview, while it lasts; a plan's is its own.
        if lift_held {
            self.shape_preview = preview.filter(|_| still);
        }
        if shaping.is_none() {
            self.shape_label_edit = None;
        }
        for (at, q, ends, text) in labels {
            self.shape_label(ui, at, q, &ends, &text);
        }
        if let Some((qs, by)) = raise {
            self.shape_raise_all(&qs, by);
        }
        if let Some((landed, at)) = landed {
            match (&self.tool, landed) {
                (Tool::ModifySubElements, _) => {
                    let mods = click_modifiers(ui);
                    self.shape_select(|f| shape_pick_3d(&model, f, &cam, at, shape_reach), mods.shift || mods.command);
                }
                (Tool::AddPoint, Some(q)) => self.shape_add_point(q),
                (Tool::AddRemovePoint, Some(q)) => self.shape_add_or_remove_point(q),
                (Tool::AddSplitLine(_), Some(q)) => self.shape_split(q),
                _ => self.status = Status { text: crate::lang::t("click on the floor's top").into(), error: true, folders: Vec::new() },
            }
        }
        if let (Some(drag), Some(cam)) = (&self.orbit.placement_drag, self.orbit.camera) {
            drag.outline(&p, |q| on_screen(&cam, rect, self.orbit.ppp, q));
        }
        self.nav_bar3d(ui, &p, rect);
        // The view house or the navigation triad, over the picture whichever painter made it; Alt and a click on the triad sets
        // the work plane.
        let nav = crate::view_house::Nav { canvas: rect, corner: self.nav_corner(rect) };
        self.orbit.nav_draw(&p, nav, &cam, &self.house_colours);
        match asked {
            Some(Ask::Plane(end)) => self.triad_plane(end, cam.target),
            Some(Ask::Level) => self.triad_level(),
            _ => {}
        }
        if let Some(ask) = input.house {
            self.house_asked(ask, cam);
        }
        // A camera view remembers where the hand, the wheel and the 3D mouse left it: once they let it be, its eye and target are written
        // back, so leaving the view and returning comes back to the same place (and Properties shows them). A view drawn
        // beside the active one (a floating window) writes nothing: the hand is working in the active view. A flight is written
        // once fly mode ends, as one step to undo.
        if settled
            && self.orbit.fly.is_none()
            && !self.passive
            && !self.orbit.is_lent(&cam)
            && stored.is_some()
            && built_key(&self.session.model, active) == current_built
            && let (Some(eye), Some(lens)) = (cam.eye(), lens)
            && let Some(id) = active
        {
            let stored = match self.session.model.elements.get(id) {
                Some(bimcraft_core::model::Element::View3D(v)) => v.camera,
                _ => None,
            };
            let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
            if !stored.is_some_and(|c| near(c.eye, eye) && near(c.target, cam.target))
                && self.write_camera(json!({"view": id, "eye": eye, "target": cam.target, "lens": lens}))
            {
                // What the model holds now is what the picture shows.
                self.orbit.built = Some(built_key(&self.session.model, Some(id)));
            }
        }
        // A parallel camera or oblique view remembers where the hand panned and how far it zoomed as its parallel framing,
        // keeping its direction from the camera or oblique preset.
        if settled
            && self.orbit.fly.is_none()
            && !self.passive
            && !self.orbit.is_lent(&cam)
            && lens.is_none()
            && built_key(&self.session.model, active) == current_built
            && let Some(id) = active
            && let Some(bimcraft_core::model::Element::View3D(v)) = self.session.model.elements.get(id)
            && v.lens().is_none()
            && (v.active_camera().is_some() || v.oblique.is_some())
            && let Some(cam) = self.orbit.camera
            && cam.scale.is_finite()
            && cam.scale > 0.0
        {
            let height = f64::from(cam.height.max(1)) / cam.scale;
            let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 0.01_f64.max(y.abs() * 1e-4));
            let same =
                v.parallel_frame.is_some_and(|f| near(f.target, cam.target) && (f.height - height).abs() <= height.abs() * 1e-4 + 0.001);
            if height.is_finite()
                && (0.001..=bimcraft_core::model::MAX_COORD).contains(&height)
                && cam.target.iter().all(|x| x.is_finite() && x.abs() <= bimcraft_core::model::MAX_COORD)
                && !same
                && self.run("modify", json!({"id": id, "parallel_frame": {"target": cam.target, "height": height}})).is_some()
            {
                self.orbit.built = Some(built_key(&self.session.model, Some(id)));
            }
        }
    }

    /// Home View: a camera view back where its camera stands; another turned to Revit's default orientation and fitted over
    /// the model on the worker, the picture as it was meanwhile.
    /// What the view house asked of the project's 3D view, beyond a turn or a drag (which `navigate` did): Home, Zoom to Fit,
    /// Perspective or Parallel, Orient to View (`orient_to_view`, which cuts the view to what the other view shows), House
    /// Colors. `cam` is the camera on screen.
    pub(crate) fn house_asked(&mut self, ask: crate::view_house::Ask, cam: Camera) {
        use crate::view_house::{Ask as House, Target};
        let view = self.active_3d().map_or(json!("{3D}"), |id| json!(id));
        match ask {
            House::Home => self.home3d(),
            House::Fit => self.fit(),
            House::Perspective(on) => {
                self.run("perspective", json!({"view": view, "on": on}));
            }
            House::Axonometric(kind) => {
                self.run("axonometric", json!({"view": view, "kind": kind}));
            }
            House::Default3D => {
                let reset = self.active_3d().is_none_or(|id| {
                    self.run(
                        "modify",
                        json!({
                            "id": id, "azimuth": AZIMUTH, "elevation": ELEVATION, "camera": null,
                            "parallel_frame": null, "oblique": null, "oblique_angle": null, "oblique_scale": null,
                            "axonometric": null, "section_box": null
                        }),
                    )
                    .is_some()
                });
                if reset {
                    self.orbit.camera = None;
                    self.orbit.built = None;
                }
            }
            House::Orient(Target::View(to, ceiling)) => {
                if let Some(r) = self.run("orient_to_view", json!({"view": view, "to": to, "ceiling": ceiling}))
                    && let (Some(azimuth), Some(elevation)) = (r["azimuth"].as_f64(), r["elevation"].as_f64())
                {
                    self.orbit.turn_to(cam, azimuth, elevation);
                }
            }
            House::Orient(Target::Look(azimuth, elevation)) => self.orbit.turn_to(cam, azimuth, elevation),
            House::Look(azimuth, elevation) => {
                // Clicking a ViewCube side on an oblique view leaves the oblique projection for an ordinary parallel
                // view from that side.
                let oblique = self.active_3d().and_then(|id| match self.session.model.elements.get(id) {
                    Some(bimcraft_core::model::Element::View3D(v)) => Some((v.lens().is_none(), v.oblique.is_some())),
                    _ => None,
                });
                if oblique == Some((true, true)) {
                    self.run("axonometric", json!({"view": view, "kind": "free", "azimuth": azimuth, "elevation": elevation}));
                }
                self.orbit.turn_to(cam, azimuth, elevation);
            }
            House::Colours => self.house_colours_open = true,
            House::Gizmo(gizmo) => self.gizmos.project = gizmo,
            House::Turn(_) => {}
        }
    }

    pub(crate) fn home3d(&mut self) {
        let view = self.active_3d().and_then(|id| match self.session.model.elements.get(id) {
            Some(bimcraft_core::model::Element::View3D(v)) => Some((v.camera, v.lens())),
            _ => None,
        });
        match (view, self.orbit.camera) {
            (Some((Some(_), Some(_))), _) | (_, None) => {
                self.orbit.camera = None;
                self.orbit.built = None;
            }
            (view, Some(_)) => self.orbit.home(view.and_then(|(_, l)| l)),
        }
    }

    /// The view while its scene or mesh is made: the last picture, still at first so that a short wait doesn't flicker, then faded
    /// with `words` over it, and its bar as ever. With none yet, or with something wrong (`now`), the words at once.
    fn wait3d(&mut self, ui: &mut Ui, rect: Rect, words: &str, now: bool) {
        let p = ui.painter_at(rect);
        self.orbit.wait(ui.ctx(), &p, &self.card, rect, words, now);
        if let (Some(drag), Some(cam)) = (&self.orbit.placement_drag, self.orbit.camera) {
            drag.outline(&p, |q| on_screen(&cam, rect, self.orbit.ppp, q));
        }
        self.nav_bar3d(ui, &p, rect);
    }

    /// The navigation bar, at the view's top right: Home (Revit's default orientation), fit, zoom.
    fn nav_bar3d(&mut self, ui: &mut Ui, p: &egui::Painter, rect: Rect) {
        // The Archicad workspace puts navigation on the view control bar, where one exists.
        if crate::style::archicad() && self.graphic_view().is_some() {
            return;
        }
        let bar = Rect::from_min_size(self.nav_corner(rect), vec2(32.0, 104.0));
        self.canvas.bar = bar;
        p.rect(bar, 6.0, pal().surface, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink(3.0)).layout(Layout::top_down(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if icon_button(ui, Icon::View3D, "Home View").clicked() {
                self.home3d();
            }
            if icon_button(ui, Icon::Fit, "Zoom to Fit").clicked() {
                self.fit3d();
            }
            for (icon, label, factor) in [(Icon::ZoomIn, "Zoom In", 1.25), (Icon::ZoomOut, "Zoom Out", 0.8)] {
                if icon_button(ui, icon, label).clicked()
                    && let Some(c) = self.orbit.camera
                {
                    self.orbit.camera = Some(c.zoom(factor, (f64::from(c.width) / 2.0, f64::from(c.height) / 2.0)));
                }
            }
        });
    }
}

/// How many mm of wall `w`'s face, near `along` and `up` on it, one pixel of a 3D view covers: for reaching a thin line from afar.
fn wall_mm_per_pixel(
    cam: &bimcraft_core::view3d::Camera,
    m: &bimcraft_core::model::Model,
    w: &bimcraft_core::model::Wall,
    along: f64,
    up: f64,
) -> f64 {
    let f = bimcraft_core::curtain::surface(m, w);
    let point = |a: f64| f.at(a, up, 0.0);
    let (x0, y0, _) = cam.project(point(along));
    let (x1, y1, _) = cam.project(point(along + 100.0));
    let pixels = (x1 - x0).hypot(y1 - y0);
    if pixels.is_finite() && pixels > 1e-6 { 100.0 / pixels } else { 1.0 }
}

#[cfg(test)]
mod edits {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn refine3d_discards_a_worker_result_for_a_camera_that_moved() {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(
            r#"family {"name":"Drum", "types":{"T":{}}, "forms":[{"sketch":[{"centre":[0,0],"radius":800}],"to":2000}]}
               component {"family":"Drum","type":"T","at":[0,0]}"#,
        )
        .unwrap();
        let model = s.model;
        let scene = Arc::new(Scene::new(&model));
        let near = Camera {
            target: [0.0, 0.0, 1000.0],
            azimuth: -90.0,
            elevation: 0.0,
            scale: 2.0,
            width: 400,
            height: 300,
            lens: None,
            oblique: None,
        };
        let far = Camera { target: [50_000.0, 0.0, 1000.0], ..near };
        let mut orbit = Orbit { refines: true, scene: Some((Arc::clone(&model), Arc::clone(&scene))), ..Orbit::default() };
        let ctx = egui::Context::default();
        let mut card = crate::gpu::Card::default();
        let (entered, enter) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        orbit.refine_worker = Some(crate::view_worker::Latest::new(
            move |job, cancel| {
                // Hold a completed result to exercise the generation check on arrival.
                let made = refine_scene(job, cancel);
                entered.send(made.is_some()).ok()?;
                wait.recv_timeout(Duration::from_secs(20)).ok()?;
                made
            },
            || {},
        ));
        let mut frame = |time, cam| {
            let mut output = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| {
                orbit.refine(ui.ctx(), &model, Some((cam, None)), true, &mut card, false);
            });
            output.textures_delta.clear();
        };
        frame(0.0, near);
        frame(0.5, near);
        assert!(enter.recv_timeout(Duration::from_secs(20)).unwrap(), "the close camera made a refinement");
        frame(0.6, far);
        release.send(()).unwrap();
        frame(1.0, far);
        assert!(Arc::ptr_eq(&orbit.scene.unwrap().1, &scene));
    }

    #[test]
    fn after_an_edit_the_worker_brings_the_last_scene_up_to_date_and_draws_the_whole_scene_s_picture() {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [2000, 0]}
               floor {}"#,
        )
        .unwrap();
        let before = Arc::clone(&s.model);
        let scene = Arc::new(Scene::new(&before));
        let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
        s.execute("move", &json!({"ids": [wall], "by": [0, -500]})).unwrap();
        let after = Arc::clone(&s.model);
        let (send, receive) = mpsc::channel();
        let worker = crate::view_worker::Latest::new(build_scene, move || {
            let _ = send.send(());
        });
        worker.request(SceneJob {
            memory: None,
            model: Arc::clone(&after),
            view: None,
            scene: None,
            from: Some((before, scene)),
            patch_over: None,
            width: 320,
            height: 240,
            lens: None,
            card: false,
            fit: false,
        });
        worker.start().unwrap();
        let done = loop {
            receive.recv_timeout(Duration::from_secs(60)).unwrap();
            assert!(worker.take_error().is_none());
            if let Some(done) = worker.take() {
                break done;
            }
        };
        let whole = Scene::new(&after);
        assert!(Arc::ptr_eq(&done.model, &after));
        assert!(done.fitted.is_none(), "a view with a camera keeps it, so the worker fits none");
        let cam = whole.fit(AZIMUTH, ELEVATION, 320, 240);
        assert_eq!(done.scene.unwrap().render(&cam, &[]).png().unwrap(), whole.render(&cam, &[]).png().unwrap());
    }

    /// What the worker makes of `model` afresh on a machine with `memory`.
    fn made_with(model: &Arc<Model>, memory: Memory) -> SceneDone {
        let (send, receive) = mpsc::channel();
        let worker = crate::view_worker::Latest::new(build_scene, move || {
            let _ = send.send(());
        });
        worker.request(SceneJob {
            memory: Some(memory),
            model: Arc::clone(model),
            view: None,
            scene: None,
            from: None,
            patch_over: None,
            width: 320,
            height: 240,
            lens: None,
            card: false,
            fit: true,
        });
        worker.start().unwrap();
        loop {
            receive.recv_timeout(Duration::from_secs(60)).unwrap();
            assert!(worker.take_error().is_none());
            if let Some(done) = worker.take() {
                break done;
            }
        }
    }

    #[test]
    fn a_model_bigger_than_the_memory_free_is_shown_whole_and_said_to_be_and_one_past_all_of_it_is_refused_with_why() {
        let mut s = bimcraft_core::engine::Session::new();
        s.execute("tower", &json!({"storeys": 2, "plate": "small"})).unwrap();
        let model = Arc::clone(&s.model);
        let needs = view3d::estimate(&model);
        let whole = Scene::new(&model);
        let cam = whole.fit(AZIMUTH, ELEVATION, 320, 240);
        let picture = whole.render(&cam, &[]).png().unwrap();

        // Room to spare: the whole scene, nothing said.
        let roomy = made_with(&model, Memory { free: needs * 10, room: needs * 20 });
        assert_eq!(roomy.heavy, Some(None));
        assert_eq!(roomy.scene.unwrap().render(&cam, &[]).png().unwrap(), picture);

        // Less free than it needs, though the machine has it: every element all the same, and the view says so.
        let tight = made_with(&model, Memory { free: needs / 4, room: needs * 2 });
        let heavy = tight.heavy.flatten().unwrap();
        assert!(!heavy.too_big());
        assert!(heavy.words().contains("every element is shown"), "{}", heavy.words());
        assert_eq!(tight.scene.unwrap().render(&cam, &[]).png().unwrap(), picture, "nothing is left out");

        // More than the machine has beside the project: not made, and the user is told why; never a part of it.
        let over = made_with(&model, Memory { free: needs / 8, room: needs / 2 });
        assert!(over.heavy.flatten().unwrap().too_big());
        let why = over.scene.err().unwrap();
        assert!(why.contains("isn't drawn") && why.contains("Nothing is left out"), "{why}");
        assert!(over.fitted.is_none() && over.mesh.is_none());
    }

    #[test]
    fn the_worker_makes_the_mesh_of_the_3d_view_asked_for_as_its_own_graphics_say() {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               camera {"name": "Walk", "eye": [4000, -8000, 1500], "target": [4000, 3000, 1500]}
               graphics {"view": "Walk", "hide": ["walls"]}"#,
        )
        .unwrap();
        let walk = s
            .model
            .elements
            .iter()
            .find_map(|(id, e)| matches!(e, bimcraft_core::model::Element::View3D(v) if v.name == "Walk").then_some(*id))
            .unwrap();
        let model = Arc::clone(&s.model);
        let made = |view: Option<Id>| {
            let (send, receive) = mpsc::channel();
            let worker = crate::view_worker::Latest::new(build_scene, move || {
                let _ = send.send(());
            });
            let job = SceneJob {
                memory: None,
                model: Arc::clone(&model),
                view,
                scene: None,
                from: None,
                patch_over: None,
                width: 320,
                height: 240,
                lens: None,
                card: true,
                fit: true,
            };
            worker.request(job);
            worker.start().unwrap();
            loop {
                receive.recv_timeout(Duration::from_secs(60)).unwrap();
                assert!(worker.take_error().is_none());
                if let Some(done) = worker.take() {
                    break done;
                }
            }
        };
        let triangles = |done: &SceneDone| match &done.mesh {
            Some(Ok(mesh)) => mesh.vertices.len() + mesh.shape_vertices.len(),
            _ => panic!("no mesh"),
        };
        let (own, default) = (made(Some(walk)), made(None));
        assert_eq!((own.view, default.view), (Some(walk), None), "each comes back for the view it was asked for");
        assert!(
            triangles(&own) < triangles(&default),
            "the camera view hides its walls: {} against {}",
            triangles(&own),
            triangles(&default)
        );
    }
}

#[cfg(test)]
mod worker_measurements {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore]
    fn tower_on_a_card_that_holds_little() {
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let model = bimcraft_core::sample::tower::annotated(bimcraft_core::sample::tower::Plate::REFERENCE, 10).unwrap();
        let scene = bimcraft_core::view3d::Scene::new(&model);
        let look = Look::of_3d(&model);
        let mesh = Arc::new(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
        let fitted = scene.fit_in(30.0, 30.0, 1920, 1080, &look);
        eprintln!("{} MB of vertices of their own, in {} groups", (mesh.vertices.len() * 44) >> 20, mesh.groups.len());
        eprintln!(
            "on the card: shapes {} MB, copies {} MB ({}), copies' planes {} MB, texels {} MB, owners {} MB",
            (mesh.shape_vertices.len() * 44) >> 20,
            (mesh.instances.len() * 60) >> 20,
            mesh.instances.len(),
            (mesh.instance_planes.len() * 4) >> 20,
            (mesh.texels.len() * 4) >> 20,
            (mesh.owners.len() * 32) >> 20
        );
        for (chunk, room) in [(256u64, u64::MAX >> 20), (16, 64), (16, 32)] {
            let Some(mut gpu) = crate::gpu::headless() else { return };
            gpu.vertex_bytes = chunk << 20;
            gpu.card_bytes = if room == u64::MAX >> 20 { u64::MAX } else { room << 20 };
            let t = Instant::now();
            gpu.draw(&mesh, &fitted, &[], bimcraft_core::render::PAPER).unwrap();
            gpu.wait();
            eprintln!("{chunk} MB buffers, room for {room} MB: first frame {:.0} ms", ms(t));
            let mut frames = Vec::new();
            for i in 0..30 {
                let cam = Camera { azimuth: fitted.azimuth + f64::from(i) * 3.0, ..fitted };
                let t = Instant::now();
                gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                if i >= 5 {
                    frames.push(ms(t));
                }
            }
            frames.sort_by(f64::total_cmp);
            eprintln!(
                "  moving: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms",
                frames[frames.len() / 2],
                frames[frames.len() * 95 / 100],
                frames[frames.len() - 1]
            );
            let cam = Camera { azimuth: fitted.azimuth + 100.0, ..fitted };
            let (t, mut settle, mut worst) = (Instant::now(), 0, 0.0f64);
            loop {
                let one = Instant::now();
                let whole = gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                worst = worst.max(ms(one));
                settle += 1;
                if whole {
                    break;
                }
            }
            eprintln!("  settling: {settle} frames, {:.0} ms in all, the longest {worst:.1} ms", ms(t));
        }
        // A wireframe's lines, the most of a view the card holds.
        let mut session = bimcraft_core::engine::Session::new();
        session.model = model.into();
        session.execute("visual_style", &serde_json::json!({"style": "wireframe"})).unwrap();
        let look = Look::of_3d(&session.model);
        let mesh = Arc::new(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
        eprintln!("wireframe: {} MB of lines", (mesh.wires.len() * 28) >> 20);
        for (chunk, room) in [(256u64, u64::MAX >> 20), (16, 64), (16, 32)] {
            let Some(mut gpu) = crate::gpu::headless() else { return };
            gpu.vertex_bytes = chunk << 20;
            gpu.card_bytes = if room == u64::MAX >> 20 { u64::MAX } else { room << 20 };
            gpu.draw(&mesh, &fitted, &[], bimcraft_core::render::PAPER).unwrap();
            gpu.wait();
            let mut frames = Vec::new();
            for i in 0..30 {
                let cam = Camera { azimuth: fitted.azimuth + f64::from(i) * 3.0, ..fitted };
                let t = Instant::now();
                gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                if i >= 5 {
                    frames.push(ms(t));
                }
            }
            frames.sort_by(f64::total_cmp);
            eprintln!(
                "{chunk} MB buffers, room for {room} MB: moving median {:.1} ms, worst {:.1} ms",
                frames[frames.len() / 2],
                frames[frames.len() - 1]
            );
            let cam = Camera { azimuth: fitted.azimuth + 100.0, ..fitted };
            let (t, mut settle, mut worst) = (Instant::now(), 0, 0.0f64);
            loop {
                let one = Instant::now();
                let whole = gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                worst = worst.max(ms(one));
                settle += 1;
                if whole {
                    break;
                }
            }
            eprintln!("  settling: {settle} frames, {:.0} ms in all, the longest {worst:.1} ms", ms(t));
        }
    }

    #[test]
    #[ignore]
    fn tower_with_a_scan_on_the_card() {
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let mut session = bimcraft_core::engine::Session::new();
        session.model = bimcraft_core::sample::tower::annotated(bimcraft_core::sample::tower::Plate::REFERENCE, 10).unwrap().into();
        // As many points as a picture draws, on a sheet across the tower's plate.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan.xyz");
        let mut text = String::new();
        for i in 0..2000 {
            for k in 0..1000 {
                text += &format!("{} {} {} 220 30 30\n", f64::from(i) * 0.04, f64::from(k) * 0.06, f64::from((i + k) % 7) * 0.5);
            }
        }
        std::fs::write(&path, text).unwrap();
        session.execute("point_cloud", &serde_json::json!({"path": path, "at": [0, 0]})).unwrap();
        let Some(mut gpu) = crate::gpu::headless() else { return };
        let scene = bimcraft_core::view3d::Scene::new(&session.model);
        let look = Look::of_3d(&session.model);
        let t = Instant::now();
        let mesh = Arc::new(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
        eprintln!("mesh {:.0} ms, {} triangles, {} points", ms(t), mesh.triangles(), mesh.dots.len());
        let t = Instant::now();
        mesh.prepare_picking();
        eprintln!("picking hierarchies: {:.0} ms", ms(t));
        let fitted = scene.fit_in(30.0, 30.0, 1920, 1080, &look);
        let t = Instant::now();
        gpu.draw(&mesh, &fitted, &[], bimcraft_core::render::PAPER).unwrap();
        gpu.wait();
        eprintln!("first frame, with the upload: {:.0} ms", ms(t));
        let inside = bimcraft_core::view3d::inside(&session.model, Camera { lens: Some(bimcraft_core::view3d::LENS), ..fitted });
        let plain = gpu.budget;
        for (name, base, budget) in
            [("whole, moving", fitted, plain), ("whole, all of it a frame", fitted, usize::MAX), ("inside", inside, plain)]
        {
            gpu.budget = budget;
            let mut frames = Vec::new();
            for i in 0..30 {
                let cam = Camera { azimuth: base.azimuth + f64::from(i) * 3.0, ..base };
                let t = Instant::now();
                gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                if i >= 5 {
                    frames.push(ms(t));
                }
            }
            frames.sort_by(f64::total_cmp);
            eprintln!("frame, {name}: median {:.1} ms, p95 {:.1} ms", frames[frames.len() / 2], frames[frames.len() * 95 / 100]);
        }
        let t = Instant::now();
        for i in 0..100 {
            std::hint::black_box(mesh.pick(&fitted, &[], 400.0 + f64::from(i) * 10.0, 540.0));
        }
        eprintln!("pick: {:.3} ms each", ms(t) / 100.0);
        let t = Instant::now();
        std::hint::black_box(scene.render_in(&fitted, &[], &look));
        eprintln!("the processor's picture: {:.0} ms", ms(t));
        // The points alone.
        let mut alone = bimcraft_core::engine::Session::new();
        alone.execute("point_cloud", &serde_json::json!({"path": path, "at": [0, 0]})).unwrap();
        let scene = bimcraft_core::view3d::Scene::new(&alone.model);
        let look = Look::of_3d(&alone.model);
        let mesh = Arc::new(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
        let fitted = scene.fit_in(30.0, 30.0, 1920, 1080, &look);
        gpu.budget = plain;
        gpu.draw(&mesh, &fitted, &[], bimcraft_core::render::PAPER).unwrap();
        gpu.wait();
        let mut frames = Vec::new();
        for i in 0..30 {
            let cam = Camera { azimuth: fitted.azimuth + f64::from(i) * 3.0, ..fitted };
            let t = Instant::now();
            gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
            gpu.wait();
            if i >= 5 {
                frames.push(ms(t));
            }
        }
        frames.sort_by(f64::total_cmp);
        eprintln!("frame, the points alone: median {:.1} ms, p95 {:.1} ms", frames[frames.len() / 2], frames[frames.len() * 95 / 100]);
    }

    #[test]
    #[ignore]
    fn tower_in_the_styles_of_lines() {
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let mut session = bimcraft_core::engine::Session::new();
        let storeys = std::env::var("STOREYS").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
        session.model = bimcraft_core::sample::tower::annotated(bimcraft_core::sample::tower::Plate::REFERENCE, storeys).unwrap().into();
        let Some(mut gpu) = crate::gpu::headless() else { return };
        let t = Instant::now();
        let scene = bimcraft_core::view3d::Scene::new(&session.model);
        eprintln!("scene: {:.0} ms", ms(t));
        for style in ["hidden_line", "wireframe"] {
            session.execute("visual_style", &serde_json::json!({"style": style})).unwrap();
            let look = Look::of_3d(&session.model);
            let t = Instant::now();
            let mesh = Arc::new(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
            eprintln!("{style}: mesh {:.0} ms, {} triangles, {} lines", ms(t), mesh.triangles(), mesh.wires.len());
            if std::env::var("MESH_ONLY").is_ok() {
                let t = Instant::now();
                std::hint::black_box(bimcraft_core::view3d::gpu::Mesh::new(&scene, &look).unwrap());
                eprintln!("  mesh again, its edges kept: {:.0} ms", ms(t));
                let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
                eprintln!("  {}", status.lines().filter(|l| l.starts_with("VmHWM")).collect::<String>());
                continue;
            }
            let t = Instant::now();
            mesh.prepare_picking();
            eprintln!("  picking hierarchy: {:.0} ms", ms(t));
            let fitted = scene.fit_in(30.0, 30.0, 1920, 1080, &look);
            let t = Instant::now();
            gpu.draw(&mesh, &fitted, &[], bimcraft_core::render::PAPER).unwrap();
            gpu.wait();
            eprintln!("  first frame, with the upload: {:.0} ms", ms(t));
            let inside = bimcraft_core::view3d::inside(&session.model, Camera { lens: Some(bimcraft_core::view3d::LENS), ..fitted });
            let wall = session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id);
            let tinted: Vec<(Id, Rgb)> = wall.into_iter().map(|id| (id, Rgb(255, 160, 0))).collect();
            for (name, base, tints) in
                [("whole", fitted, &[][..]), ("whole, a wall selected", fitted, &tinted[..]), ("inside", inside, &[][..])]
            {
                let mut frames = Vec::new();
                for i in 0..30 {
                    let cam = Camera { azimuth: base.azimuth + f64::from(i) * 3.0, ..base };
                    let t = Instant::now();
                    while !gpu.draw(&mesh, &cam, tints, bimcraft_core::render::PAPER).unwrap() {}
                    gpu.wait();
                    if i >= 5 {
                        frames.push(ms(t));
                    }
                }
                frames.sort_by(f64::total_cmp);
                eprintln!("  frame, {name}: median {:.1} ms, p95 {:.1} ms", frames[frames.len() / 2], frames[frames.len() * 95 / 100]);
            }
            let t = Instant::now();
            for i in 0..100 {
                std::hint::black_box(mesh.pick(&fitted, &[], 400.0 + f64::from(i) * 10.0, 540.0));
            }
            eprintln!("  pick: {:.3} ms each", ms(t) / 100.0);
            let t = Instant::now();
            std::hint::black_box(scene.render_in(&fitted, &[], &look));
            eprintln!("  the processor's picture: {:.0} ms", ms(t));
            if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
                eprintln!(
                    "  {}",
                    status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")).collect::<Vec<_>>().join(", ")
                );
            }
        }
    }

    #[test]
    #[ignore = "measures the annotated ten-storey tower in release"]
    fn tower_scene_and_upload_leave_the_requesting_thread_free() {
        let model = Arc::new(bimcraft_core::sample::tower::annotated(bimcraft_core::sample::tower::Plate::REFERENCE, 10).unwrap());
        let model_for_inside = Arc::clone(&model);
        let (send, receive) = mpsc::channel();
        let worker = crate::view_worker::Latest::new(build_scene, move || {
            let _ = send.send(());
        });
        let started = Instant::now();
        worker.request(SceneJob {
            memory: None,
            model,
            view: None,
            scene: None,
            from: None,
            patch_over: None,
            width: 1920,
            height: 1080,
            lens: None,
            card: true,
            fit: true,
        });
        worker.start().unwrap();
        eprintln!("scene request and start: {:.2} ms", started.elapsed().as_secs_f64() * 1000.0);
        let done = loop {
            receive.recv_timeout(Duration::from_secs(120)).unwrap();
            if let Some(error) = worker.take_error() {
                panic!("scene worker: {error}");
            }
            if let Some(done) = worker.take() {
                break done;
            }
        };
        eprintln!("scene, fit, mesh and picking hierarchy complete: {:.2} s", started.elapsed().as_secs_f64());
        let mesh = done.mesh.unwrap().unwrap();
        let Some(mut gpu) = crate::gpu::headless() else { return };
        let ctx = egui::Context::default();
        let started = Instant::now();
        assert!(!gpu.prepare_upload(&ctx, &mesh).unwrap());
        eprintln!("upload request and start: {:.2} ms", started.elapsed().as_secs_f64() * 1000.0);
        loop {
            if gpu.prepare_upload(&ctx, &mesh).unwrap() {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(120), "upload did not finish");
            std::thread::sleep(Duration::from_millis(16));
        }
        eprintln!("upload complete: {:.2} s", started.elapsed().as_secs_f64());
        let unique: usize = mesh.shapes.iter().map(|s| s.vertices.len() / 3).sum();
        eprintln!(
            "{} triangles drawn: {} of their own, {} copies of {} shapes ({unique} triangles)",
            mesh.triangles(),
            mesh.vertices.len() / 3,
            mesh.instances.len(),
            mesh.shapes.len()
        );
        eprintln!("{} groups of their own triangles, and {} copies each on its own", mesh.groups.len(), mesh.instances.len());
        // Frames as an orbit draws them, timed back to back once the card is awake: the whole tower, then nearer, then from inside.
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let fitted = done.fitted.expect("the job asked for a camera");
        let corner = [fitted.target[0] - 15000.0, fitted.target[1] - 10000.0, fitted.target[2]];
        let inside = bimcraft_core::view3d::inside(&model_for_inside, Camera { lens: Some(bimcraft_core::view3d::LENS), ..fitted });
        for (name, base, cull) in [
            ("whole, all drawn", fitted, false),
            ("4x nearer, all drawn", Camera { scale: fitted.scale * 4.0, target: corner, ..fitted }, false),
            ("inside, all drawn", inside, false),
            ("whole", fitted, true),
            ("4x nearer", Camera { scale: fitted.scale * 4.0, target: corner, ..fitted }, true),
            ("16x nearer", Camera { scale: fitted.scale * 16.0, target: corner, ..fitted }, true),
            ("inside", inside, true),
            ("nothing", Camera { target: [fitted.target[0] + 1e7, fitted.target[1], fitted.target[2]], ..fitted }, true),
        ] {
            gpu.cull = cull;
            let mut frames = Vec::new();
            let mut drawn = 0usize;
            for i in 0..40 {
                let cam = Camera { azimuth: base.azimuth + f64::from(i) * 3.0, ..base };
                let t = Instant::now();
                gpu.draw(&mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
                gpu.wait();
                if i >= 5 {
                    frames.push(ms(t));
                }
                if i == 0 {
                    let t = Instant::now();
                    for _ in 0..20 {
                        std::hint::black_box(mesh.visible(&cam));
                    }
                    let seen = mesh.visible(&cam);
                    eprintln!("  visible: {:.2} ms, {} runs of own, {} of copies", ms(t) / 21.0, seen.vertices.len(), seen.instances.len());
                    let own: usize = seen.vertices.iter().map(|r| r.len() / 3).sum();
                    let copies: usize = seen.instances.iter().map(|r| r.len()).sum();
                    drawn = own + copies;
                }
            }
            frames.sort_by(f64::total_cmp);
            eprintln!(
                "frame, {name}: median {:.1} ms, p95 {:.1} ms; drawn {drawn} of {} triangles and copies",
                frames[frames.len() / 2],
                frames[frames.len() * 95 / 100],
                mesh.vertices.len() / 3 + mesh.instances.len()
            );
        }
        // A section box: a storey's height through the middle, half the tower across, and a face dragged a little each frame.
        gpu.cull = true;
        let (o, far) = (mesh.origin, 1e7);
        let storey = ([o[0] - far, o[1] - far, o[2]], [o[0] + far, o[1] + far, o[2] + 3700.0]);
        let half = ([o[0] - far, o[1] - far, o[2] - far], [o[0], o[1] + far, o[2] + far]);
        for (name, cut, drags) in [("a storey", storey, false), ("half the tower", half, false), ("a face dragged", half, true)] {
            let mut frames = Vec::new();
            for i in 0..40 {
                let cam = if drags { fitted } else { Camera { azimuth: fitted.azimuth + f64::from(i) * 3.0, ..fitted } };
                let at = if drags { ([cut.0[0], cut.0[1], cut.0[2]], [cut.1[0] + f64::from(i) * 200.0, cut.1[1], cut.1[2]]) } else { cut };
                let t = Instant::now();
                gpu.draw_cut(&mesh, &cam, &[], bimcraft_core::render::PAPER, Some(at)).unwrap();
                gpu.wait();
                if i >= 5 {
                    frames.push(ms(t));
                }
            }
            frames.sort_by(f64::total_cmp);
            let seen = mesh.visible_cut(&fitted, Some(cut));
            eprintln!(
                "frame, section box, {name}: median {:.1} ms, p95 {:.1} ms; drawn {} of {} triangles",
                frames[frames.len() / 2],
                frames[frames.len() * 95 / 100],
                mesh.cost(&seen),
                mesh.triangles()
            );
        }
        let t = Instant::now();
        for i in 0..100 {
            std::hint::black_box(mesh.pick(&fitted, &[], 400.0 + f64::from(i) * 10.0, 540.0));
        }
        eprintln!("pick: {:.3} ms each", ms(t) / 100.0);
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            eprintln!("{}", status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")).collect::<Vec<_>>().join(", "));
        }
    }
}
