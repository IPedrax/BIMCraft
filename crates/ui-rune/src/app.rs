//! The window's state and what its handlers do: the hub of this front end, and the one place it meets the core. It reads
//! `session.model`, draws it with `render::draw`, picks with `Drawing::pick`, and changes the model only through
//! `Session::execute`. It holds no widget: the elements are `ui`'s, so everything here is tested without a window.

use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::MAX_POINTS;
use bimcraft_core::render::{self, Drawing};
use rune::{Live, Pixels, TextEdit};
use serde_json::{Value, json};

use crate::camera::Camera;
use crate::keys::Typed;
use crate::orbit::Orbit;
use crate::paper::Paper;
use crate::profile::Profile;
use crate::project::{self, Source, Start};
use crate::sched::Grid;
use crate::section::Cut;
use crate::select::{self, How, Rubber};
use crate::snapping::{Landing, Snapper};
use crate::status;
use crate::tooling::Tooling;
use crate::views::{self, ViewKind, Views};

pub mod assistant;
pub mod autosave;
mod browser;
mod clip;
mod control;
mod cowork;
pub mod dialogs;
pub mod discipline;
mod export;
mod family;
mod framing;
mod groups;
pub mod guard;
mod keys;
pub mod library;
mod open;
mod orbit;
mod orbit_box;
mod orbit_camera;
mod orbit_fly;
mod orbit_handles;
mod paper;
mod revit;
mod schedule;
mod section;
mod section_levels;
pub mod settings;
pub mod start;
pub mod swap;
mod tempview;
pub mod types;
mod underlay;
pub mod updater;
mod viewgraphics;
pub mod workplane;

/// How near a click or a hover must be to a line to take it, points.
const REACH: f32 = 4.0;
/// How far a press may travel and still be a click, points.
pub const CLICK: f32 = 4.0;
/// The canvas's size before the first layout says it, points.
const FIRST_SIZE: (f32, f32) = (900.0, 640.0);
/// The steps Previous Pan/Zoom keeps.
const STEPS: usize = 20;
/// How long the camera must be still, seconds, before the plan on screen, moved through the live offset and scale, is drawn exactly.
pub const SETTLE: f64 = 0.15;
/// How long the wheel's zoom takes to ease to its target in `Live`, seconds: a notch applied at once is a jump of a quarter of the
/// plan's size, and eased over these frames it reads as a zoom. Below `SETTLE`, so the exact drawing still comes `SETTLE` after the
/// last notch, as tests and the camera rely on.
const ZOOM_TIME: f64 = 0.12;

/// How the plan reaches the screen: as Rune shapes (strokes and polygons the renderer draws), or as the core's own raster of it
/// (`render::raster`, tiny-skia on the CPU) shown as one image. `BIMCRAFT_RUNE_PLAN=pixels` picks the second: it is what a machine
/// with no graphics card may do better at, and the measurement in docs/areas/rune-ui.md compares the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlanMode {
    #[default]
    Shapes,
    Pixels,
}

impl PlanMode {
    pub fn from_env() -> PlanMode {
        match std::env::var("BIMCRAFT_RUNE_PLAN").as_deref() {
            Ok("pixels") => PlanMode::Pixels,
            _ => PlanMode::Shapes,
        }
    }
}

/// How the plan follows the camera. `Exact` asks the core to draw it again for every wheel notch and pan step. `Live` moves the last
/// drawing through Rune's live offset and scale and draws it exactly once the camera is still, and the wheel eases the scale to its
/// target over `ZOOM_TIME` instead of jumping. Both open in `Live` now (2026-12-08); `BIMCRAFT_RUNE_CAMERA=exact` keeps the old path.
/// Measured with no graphics card (docs/areas/rune-ui.md): on Windows' software adapter `Live` costs a twenty-fifth of `Exact` on a
/// wheel notch over the house; on Linux's software Vulkan path it was mixed, and the GL path now used on a card made `Live` the
/// default here too. To be measured again on the Linux CPU renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraMode {
    Exact,
    #[default]
    Live,
}

impl CameraMode {
    pub fn from_env() -> CameraMode {
        CameraMode::pick(std::env::var("BIMCRAFT_RUNE_CAMERA").ok().as_deref())
    }

    /// What `BIMCRAFT_RUNE_CAMERA` says, else `Live`.
    pub fn pick(asked: Option<&str>) -> CameraMode {
        match asked {
            Some("exact") => CameraMode::Exact,
            _ => CameraMode::Live,
        }
    }
}

pub struct App {
    pub session: Session,
    pub profile: Profile,
    /// The ribbon's tab, an index of `tools::TOOLS`.
    pub tab: usize,
    /// The model's levels, by id and name: what the browser lists.
    pub levels: Vec<(Id, String)>,
    pub mode: PlanMode,
    /// Whether the camera moves the last drawing or has the core draw it again (`CameraMode`).
    pub cam: CameraMode,
    /// The plan as an image, in [`PlanMode::Pixels`]: replaced whenever the plan is drawn again, shown without the view re-running.
    pub pixels: Pixels,
    /// The view on screen (`views`); `level` is the level a plan view stands on, or the last one shown while another kind of view is up.
    pub view: ViewKind,
    /// What the Project Browser lists, and the name of the view shown.
    pub views: Views,
    /// The text typed in the Project Browser's search.
    pub views_find: TextEdit,
    /// The section or elevation shown, with the thread that makes its picture (`section.rs`).
    pub cut: Cut,
    /// The letters of a shortcut typed and waiting for the next (`keys.rs`).
    pub letters: Typed,
    /// The text of the last copy, for a system clipboard that has lost it; what waits to go on the system clipboard; the paste asked of
    /// it; and a paste by hand waiting for its click, as the text it will paste (`app/clip.rs`).
    pub clip_text: Option<String>,
    pub clip_out: Option<String>,
    /// The plugins of the user's folder, put in the session's registry (`app/plugins.rs`), and the thread still reading them.
    pub plugin_host: bimcraft_plugin::Plugins,
    plugin_job: Option<std::sync::mpsc::Receiver<bimcraft_plugin::Plugins>>,
    /// The ribbon's tabs after the built-in ones: PyAddins' (with the buttons made of scripts) and the plugins' (with a button for each of their panels),
    /// and how many times they were made again. The PyAddins folder the buttons are read from (`app/pyaddins.rs`).
    pub plugin_tabs: Vec<bimcraft_plugin::RibbonTab>,
    pub plugin_rev: u64,
    pyaddin_store: Option<bimcraft_pyaddins::Store>,
    /// What the dialogs that keep it typed the last time, by their own keys (`Host::keep_texts`): not kept past the window.
    pub dialog_memory: std::collections::BTreeMap<String, Vec<String>>,
    /// The project was replaced while a discipline dialog was out working: it is not put back (`app/discipline.rs`).
    discipline_stale: bool,
    pyaddin_buttons: Vec<bimcraft_pyaddins::store::Button>,
    pub paste_asked: Option<crate::clip::Mode>,
    pub pasting: Option<String>,
    /// The underlay of the plan shown, drawn through the camera, and whether it is over the plan's lines (`app/underlay.rs`).
    pub underlaid: Option<(Drawing, bool)>,
    /// What each view hides, isolates or reveals for now: the window's, never the project's (`app/tempview.rs`).
    pub tempview: crate::tempview::Views,
    /// Co-Work: the session and the dialog's boxes (`cowork.rs`, `app/cowork.rs`).
    pub cowork: crate::cowork::State,
    /// The agents' door: the control port, and what Settings keeps of it (`control.rs`, `app/control.rs`).
    pub agents: crate::control::State,
    /// The 3D view shown, with the thread that makes its picture (`orbit.rs`).
    pub orbit: Orbit,
    /// The sheet shown, with the thread that paints it (`paper.rs`).
    pub paper: Paper,
    /// The schedule shown, as a grid (`sched.rs`).
    pub grid: Grid,
    /// Revit files: the reader the program gave the window, the file being read, and the last import's report (`revit.rs`, `app/revit.rs`).
    pub revit: crate::revit::State,
    pub level: Option<Id>,
    pub level_name: String,
    pub camera: Camera,
    /// The camera `drawing` was made for. The plan on screen is that drawing, shown through `live_offset` and `live_scale` while the
    /// camera moves, and drawn again (exactly) once the camera has been still for [`SETTLE`].
    drawn: Camera,
    /// Where the drawn plan is on the canvas now: offset in points from where it was drawn, and scale. Rune moves it without running
    /// the view again (`El::live_offset`, `live_scale`, bound by the plan). Rune makes a `Live` of 128-bit atomics, which every
    /// platform it runs on has.
    pub live_offset: Live<[f32; 2]>,
    pub live_scale: Live<f32>,
    /// The window's clock when the camera last moved without drawing again; none while the plan on screen is exact.
    live_since: Option<f64>,
    /// Where the wheel is taking the scale in `Live`, the point it zooms about, and the scale and clock it started from; none when
    /// the camera has arrived. `Exact` zooms at once, so this stays none there.
    zoom_goal: Option<f64>,
    zoom_anchor: (f32, f32),
    zoom_from: f64,
    zoom_started: f64,
    /// The window's clock as the last handler saw it, seconds (`tick`).
    now: f64,
    /// The plan canvas's size, points: what `render::draw` is asked for, taken from the layout.
    pub size: (f32, f32),
    fitted: bool,
    /// The camera has been moved by a person: a resize no longer frames the plan again.
    moved: bool,
    pub drawing: Option<Drawing>,
    /// Counts the drawings made: what the canvas's kept shapes are keyed by.
    pub revision: u64,
    pub hovered: Option<Id>,
    /// Everything drawn under the pointer in the order `Drawing::pick_all` prefers it, and which of them Tab has reached: the one
    /// that is hovered, and that a click takes.
    pub under: Vec<Id>,
    cycle: usize,
    /// The box being dragged out over the plan, while the press that makes it is held.
    pub rubber: Option<Rubber>,
    /// Zoom In Region is armed: the next box dragged out over the plan is zoomed to, and selects nothing.
    pub region: bool,
    /// The press on an element, with nothing in hand, that is the selection's drag once it goes past a click (`app/dragmove.rs`).
    pub moving: Option<dragmove::Moving>,
    /// How the plan was looked at before each zoom command (not the wheel or a pan), the newest last: what Previous Pan/Zoom goes back to.
    history: Vec<Camera>,
    /// The tool picked in the Tools palette, by its id in `tools::TOOLS`.
    pub tool: Option<&'static str>,
    /// What snaps are in force, and the guide held (`snapping`).
    pub snapper: Snapper,
    /// Where a pick at the pointer would land, while a tool is in hand: what the plan has there, and the guides that hold the point.
    pub landing: Option<Landing>,
    /// The points a tool in hand has had picked, in model millimetres: the chain the plan shows, which guides and angle steps run from.
    /// The tool takes each as it is picked (`app/tooling.rs`, which says what it makes and when the points go).
    pub picked: Vec<P2>,
    /// Shift is held as the pointer moves: a pick keeps its step from the last point horizontal or vertical.
    pub square: bool,
    /// What the Draw panel has set for the tools that take a shape (`tooling.rs`).
    pub tooling: Tooling,
    pub selection: Vec<Id>,
    /// The pointer over the plan, points from its top left.
    pub cursor: Option<(f32, f32)>,
    /// The Properties palette: what it shows for the selection, and the text being typed into it (`app/properties.rs`).
    pub palette: Palette,
    /// The Options Bar of the tool in hand: what it sets and the text typed into its fields (`app/options.rs`).
    pub bar: Bar,
    /// The length and angle typed while a tool has a point picked (`app/reading.rs`).
    pub typed: crate::reading::Typed,
    /// The temporary dimensions of the element selected alone, each with the number being typed into it (`app/tempdim.rs`).
    pub temp: Vec<tempdim::TempField>,
    /// A command's refusal, as the core says it.
    pub message: Option<String>,
    /// Find and the generic command form, the modal dialogs (`app/dialogs.rs`).
    pub dialogs: dialogs::Dialogs,
    /// The user's `settings.json`: what it holds of ours and where it is (`app/settings.rs`).
    pub prefs: settings::Prefs,
    /// The updater, once the desktop has attached one: none in a window made by a test, so no test phones home (`app/updater.rs`).
    pub updater: Option<updater::Slot>,
    /// The model as it was when the project was opened or last saved: the project is modified when the session's is another (`app/updater.rs`).
    pub saved_model: std::sync::Arc<bimcraft_core::model::Model>,
    /// The close guard's question, the recovery copies (`app/guard.rs`, `app/autosave.rs`) and the swap warning (`app/swap.rs`).
    pub guard: guard::Guard,
    pub autosave: autosave::Autosave,
    pub swapping: swap::Swapping,
    /// The Assistant: its panel, the provider, the model and the key it holds, and the chat once the desktop has given it a network
    /// (`assistant.rs`, `app/assistant.rs`).
    pub assistant: crate::assistant::State,
    /// The Family Editor's documents, and the one the window shows, if any (`family/`, `app/family.rs`).
    pub families: crate::family::Families,
    /// Framing systems: the contour being drawn, the member being placed by two clicks, and the rule Frame chose last
    /// (`framing.rs`, `app/framing.rs`).
    pub framing: crate::framing::Framing,
    /// How far the press now dragging has been followed, points.
    followed: (f32, f32),
}

impl App {
    pub fn new(session: Session) -> App {
        let saved_model = std::sync::Arc::clone(&session.model);
        let mut app = App {
            session,
            profile: Profile::default(),
            tab: 0,
            levels: Vec::new(),
            mode: PlanMode::from_env(),
            cam: CameraMode::from_env(),
            pixels: Pixels::new(),
            view: ViewKind::default(),
            views: Views::default(),
            views_find: TextEdit::new(""),
            cut: Cut::new(),
            letters: Typed::default(),
            clip_text: None,
            clip_out: None,
            plugin_host: bimcraft_plugin::Plugins::empty(),
            plugin_job: None,
            plugin_tabs: plugins::tabs_of(&bimcraft_plugin::Plugins::empty(), &[]),
            plugin_rev: 0,
            pyaddin_store: None,
            dialog_memory: std::collections::BTreeMap::new(),
            discipline_stale: false,
            pyaddin_buttons: Vec::new(),
            paste_asked: None,
            pasting: None,
            underlaid: None,
            tempview: crate::tempview::Views::default(),
            cowork: crate::cowork::State::default(),
            agents: crate::control::State::default(),
            orbit: Orbit::new(),
            paper: Paper::new(),
            grid: Grid::default(),
            revit: crate::revit::State::default(),
            level: None,
            level_name: String::new(),
            camera: Camera { cx: 0.0, cy: 0.0, scale: 0.1, angle: 0.0 },
            drawn: Camera { cx: 0.0, cy: 0.0, scale: 0.1, angle: 0.0 },
            live_offset: Live::new([0.0, 0.0]),
            live_scale: Live::new(1.0),
            live_since: None,
            zoom_goal: None,
            zoom_anchor: (0.0, 0.0),
            zoom_from: 0.0,
            zoom_started: 0.0,
            now: 0.0,
            size: FIRST_SIZE,
            fitted: false,
            moved: false,
            drawing: None,
            revision: 0,
            hovered: None,
            under: Vec::new(),
            cycle: 0,
            rubber: None,
            region: false,
            moving: None,
            history: Vec::new(),
            tool: None,
            snapper: Snapper::default(),
            landing: None,
            picked: Vec::new(),
            square: false,
            tooling: Tooling::default(),
            selection: Vec::new(),
            cursor: None,
            palette: Palette::new(),
            bar: Bar::new(),
            typed: crate::reading::Typed::default(),
            temp: Vec::new(),
            message: None,
            dialogs: dialogs::Dialogs::default(),
            prefs: settings::Prefs::default(),
            updater: None,
            saved_model,
            guard: guard::Guard::default(),
            autosave: autosave::Autosave::default(),
            swapping: swap::Swapping::default(),
            assistant: crate::assistant::State::default(),
            families: crate::family::Families::default(),
            framing: crate::framing::Framing::default(),
            followed: (0.0, 0.0),
        };
        app.settle();
        app.cowork_unchanged();
        app
    }

    /// The window as the arguments ask: the project, and the profile it is drawn in.
    pub fn start(start: &Start) -> App {
        let (session, why) = project::load(&start.source);
        let mut app = App::new(session);
        app.profile = start.profile;
        app.message = why;
        // A Revit file or a family named at the start is opened once the window is up (`project::load` left it alone).
        if let Source::File(path) = &start.source
            && project::opens_later(path)
        {
            app.open_later(path.clone());
        }
        app
    }

    /// The sample house (the engine's own script).
    pub fn sample() -> App {
        App::start(&Start::default())
    }

    /// After the model may have changed: the level it draws is one the model has, what is selected still exists, and the plan is
    /// drawn again.
    fn settle(&mut self) {
        let model = &self.session.model;
        let levels = model.levels();
        let kept = self.level.filter(|l| levels.iter().any(|(id, _)| id == l));
        let first = kept.or_else(|| levels.first().map(|(id, _)| *id));
        // The view on screen stays while the model has it; a plan view says its level.
        let view = views::keep(model, self.view, first);
        let (level, name) = match views::level_of(model, view).or(first) {
            Some(id) => (Some(id), levels.iter().find(|(l, _)| *l == id).map(|(_, l)| l.name.clone()).unwrap_or_default()),
            None => (None, String::new()),
        };
        if level != self.level || view != self.view {
            (self.fitted, self.moved) = (false, false);
        }
        (self.level, self.level_name, self.view) = (level, name, view);
        self.views.rebuild(&self.session.model, view);
        self.levels = levels.iter().map(|(id, l)| (*id, l.name.clone())).collect();
        self.selection.retain(|id| self.session.model.elements.get(*id).is_some());
        self.hovered = self.hovered.filter(|id| self.session.model.elements.get(*id).is_some());
        self.under.retain(|id| self.session.model.elements.get(*id).is_some());
        self.cycle = self.cycle.min(self.under.len().saturating_sub(1));
        self.refresh();
        self.fit();
        self.redraw();
        self.snapper.forget();
        self.reland();
    }

    /// Frames the view when it is first shown, or shown again at another size.
    fn fit(&mut self) {
        if !self.fitted
            && let Some(view) = views::fit(&self.session.model, self.view, self.size.0 as u32, self.size.1 as u32)
        {
            self.camera = Camera::from_view(view);
            self.fitted = true;
        }
    }

    /// Draws the level for the camera and canvas as they are.
    pub fn redraw(&mut self) {
        self.drawn = self.camera;
        self.live_offset.set([0.0, 0.0]);
        self.live_scale.set(1.0);
        self.live_since = None;
        let model = self.tempview_model();
        self.drawing = views::draw(&model, self.view, self.camera.view(self.size.0, self.size.1));
        self.underlaid = self.underlay_drawing();
        self.revision += 1;
        if let (PlanMode::Pixels, Some(d)) = (self.mode, &self.drawing) {
            let view = self.camera.view(self.size.0, self.size.1);
            if let Ok(rgba) = render::raster(d, view.width, view.height, 1.0, (0.0, 0.0), None) {
                self.pixels.set(view.width, view.height, rgba);
            }
        }
    }

    fn refresh(&mut self) {
        self.refresh_panel();
        self.refresh_dims();
        // What is selected is tinted in a section's picture, and a command may have changed what a view shows.
        self.follow_view();
    }

    /// The canvas has laid out at `w` x `h` points.
    pub fn resize(&mut self, w: f32, h: f32) {
        if !(w.is_finite() && h.is_finite()) || w < 2.0 || h < 2.0 || ((w - self.size.0).abs() < 0.5 && (h - self.size.1).abs() < 0.5) {
            return;
        }
        self.size = (w, h);
        // The first real size frames the plan; once a person has moved the camera a resize keeps what it looks at.
        if !self.moved {
            self.fitted = false;
        }
        self.fit();
        self.redraw();
    }

    /// How much bigger the plan on screen is than the drawing: 1 while it is exact.
    fn live_k(&self) -> f32 {
        if self.live_since.is_some() { (self.camera.scale / self.drawn.scale) as f32 } else { 1.0 }
    }

    /// A point of the canvas as the drawing has it: the same while the plan on screen is exact; while the camera moves, the drawing is
    /// shown scaled about the canvas's middle and moved so its old middle is where the camera has it now.
    fn drawn_at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        if self.live_since.is_none() {
            return (x, y);
        }
        let (w, h) = self.size;
        let at = self.camera.view(w, h).px(P2(self.drawn.cx, self.drawn.cy));
        let k = self.live_k();
        ((x - at.0) / k + w / 2.0, (y - at.1) / k + h / 2.0)
    }

    /// The element nearest a point of the canvas, within [`REACH`].
    pub fn pick(&self, x: f32, y: f32) -> Option<Id> {
        self.drawing.as_ref()?.pick(self.drawn_at((x, y)), REACH / self.live_k())
    }

    /// The pointer is at `x`, `y` over the plan. A press and its release at the same spot report the pointer again: it has not moved, so
    /// what Tab chose among what lies there stays chosen.
    pub fn hover(&mut self, x: f32, y: f32) {
        let at = (x.is_finite() && y.is_finite()).then_some((x, y));
        if at.is_some() && at == self.cursor {
            return;
        }
        self.cursor = at;
        self.cowork_pointer(at);
        self.rehover();
    }

    /// What lies under the pointer, as the plan on screen has it now: the nearest is hovered until Tab goes on.
    fn rehover(&mut self) {
        self.under = match (self.cursor, &self.drawing) {
            (Some(at), Some(d)) => d.pick_all(self.drawn_at(at), REACH / self.live_k()),
            _ => Vec::new(),
        };
        self.cycle = 0;
        self.hovered = self.under.first().copied();
        self.reland();
    }

    /// Where a pick at the pointer would land, with a tool in hand: nowhere without one, or with the pointer off the plan.
    fn reland(&mut self) {
        // The Options Bar and the palette follow the tool in hand.
        self.sync_bar();
        let (Some(_), Some(at), Some(level)) = (self.tool, self.cursor, self.level) else {
            self.landing = None;
            return;
        };
        let view = self.camera.view(self.size.0, self.size.1);
        self.landing = self.snapper.land(&self.session.model, level, &view, at, &self.picked, self.square);
    }

    pub fn leave(&mut self) {
        (self.cursor, self.hovered, self.cycle, self.landing) = (None, None, 0, None);
        self.under.clear();
        self.cowork_pointer(None);
    }

    /// Tab (`back` for Shift+Tab): on to the next element under the pointer, which a click then takes. False when fewer than two lie
    /// there, so the key is free for something else.
    pub fn step(&mut self, back: bool) -> bool {
        let n = self.under.len();
        if n < 2 {
            return false;
        }
        self.cycle = if back { (self.cycle + n - 1) % n } else { (self.cycle + 1) % n };
        self.hovered = self.under.get(self.cycle).copied();
        true
    }

    /// Escape: gives up a drag of the selection or a level's grip held, else disarms Zoom In Region, else gives up a snap override waiting for its point, else closes the palette's open list, else gives up the points picked, else puts down the tool in hand, else clears the selection. False
    /// when there was nothing to do.
    pub fn escape(&mut self) -> bool {
        // A framing contour or a member being placed is given up first.
        if self.framing_outline_cancel() || self.framing_place_cancel() {
            return true;
        }
        // A drag of the selection is given up first, the selection as it was.
        if self.drag_move_cancel() {
            return true;
        }
        if std::mem::take(&mut self.region) {
            return true;
        }
        // A paste waiting for its click is given up first.
        if self.pasting.take().is_some() {
            return true;
        }
        // A grip of the 3D view's section box that is held is let go, the box as it was.
        if self.orbit_grip_cancel() {
            return true;
        }
        // Move begun in a section gives its first point back, and a level's grip that is held is let go, the level as it was.
        if self.cut.base.take().is_some() || self.section_level_cancel() {
            return true;
        }
        // What is typed is given up first.
        if self.typed_escape() {
            return true;
        }
        // A snap override waiting for its point goes before the palette's list and the points picked, leaving what is drawn.
        if self.snapper.once.take().is_some() {
            self.reland();
            return true;
        }
        // An open list of the palette closes first.
        if self.palette.open.take().is_some() {
            return true;
        }
        if !self.picked.is_empty() {
            self.picked.clear();
            self.reland();
            return true;
        }
        if self.tool.take().is_some() {
            self.landing = None;
            self.sync_bar();
            return true;
        }
        let some = !self.selection.is_empty();
        self.selection.clear();
        self.refresh();
        some
    }

    /// The pointer's place on the plan in model millimetres.
    pub fn cursor_mm(&self) -> Option<(f64, f64)> {
        let (x, y) = self.cursor?;
        let p = self.camera.view(self.size.0, self.size.1).mm((x, y));
        (p.0.is_finite() && p.1.is_finite()).then_some((p.0, p.1))
    }

    /// The wheel: closer (`factor` above 1) about the pointer.
    pub fn zoom(&mut self, x: f32, y: f32, factor: f32) {
        self.zoom_goal = None;
        self.camera.zoom_about((x, y), self.size, f64::from(factor));
        self.moved = true;
        self.glide();
    }

    /// The wheel in `Live`: the scale heads to `factor` times the one it is heading to, about the pointer, and [`poll`] eases it to
    /// there a frame at a time. A notch applied at once is a jump; this is the smooth zoom the egui canvas had, where the wheel's
    /// delta was smoothed over frames.
    pub fn zoom_smooth(&mut self, x: f32, y: f32, factor: f32) {
        if !(x.is_finite() && y.is_finite()) || !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let from = self.camera.scale;
        let goal = (self.zoom_goal.unwrap_or(from) * f64::from(factor)).clamp(crate::camera::MIN_SCALE, crate::camera::MAX_SCALE);
        if (goal - from).abs() <= from.abs() * 1e-12 {
            self.zoom_goal = None;
            return;
        }
        self.zoom_goal = Some(goal);
        self.zoom_anchor = (x, y);
        self.zoom_from = from;
        self.zoom_started = self.now;
        // A zoom-out farther than the live layer reaches (the canvas plus `BASE_MARGIN` each side) draws the goal view now, so the
        // elements the wider view brings in are there through the move, not only when it settles.
        let reach = 1.0 + 2.0 * f64::from(crate::paint::BASE_MARGIN);
        if self.cam == CameraMode::Live && goal < from && goal * reach < self.drawn.scale {
            let mut wider = self.camera;
            wider.zoom_about((x, y), self.size, goal / from);
            let current = self.camera;
            self.camera = wider;
            self.redraw();
            self.camera = current;
            self.glide();
        }
    }

    /// One frame of [`zoom_smooth`]: the scale eases to its goal, the point under the pointer staying under it, and the live
    /// transform follows without the plan being drawn again. True while it is still on its way.
    pub fn zoom_tick(&mut self) -> bool {
        let Some(goal) = self.zoom_goal else { return false };
        // A clock that has not moved yet still gets the first frame's step, so a headless frame makes progress.
        let elapsed = (self.now - self.zoom_started).max(1.0 / 60.0);
        let t = (elapsed / ZOOM_TIME).clamp(0.0, 1.0);
        let current = self.camera.scale;
        // Ease-out: most of the way at once, the rest settling.
        let eased = 1.0 - (1.0 - t).powi(3);
        let next = if t >= 1.0 { goal } else { self.zoom_from + (goal - self.zoom_from) * eased };
        if next != current {
            self.camera.zoom_about(self.zoom_anchor, self.size, next / current);
            self.moved = true;
            self.glide();
            // The exact drawing still comes `SETTLE` after the last notch, not after the easing: the notch is when the camera was
            // asked to move.
            self.live_since = Some(self.zoom_started);
        }
        if t >= 1.0 {
            self.zoom_goal = None;
        }
        t < 1.0
    }

    /// The window's clock, seconds, as a handler or `poll` sees it: what a camera move is stamped with.
    pub fn tick(&mut self, now: f64) {
        if now.is_finite() {
            self.now = now;
        }
    }

    /// The camera moved (a wheel notch, a pan): the plan on screen follows through the live offset and scale, which costs no drawing, and
    /// is drawn exactly once the camera is still (`settle_if_still`).
    fn glide(&mut self) {
        if self.cam == CameraMode::Exact {
            return self.redraw();
        }
        let (w, h) = self.size;
        let k = self.camera.scale / self.drawn.scale;
        let at = self.camera.view(w, h).px(P2(self.drawn.cx, self.drawn.cy));
        if !(k.is_finite() && k > 0.0 && at.0.is_finite() && at.1.is_finite()) {
            return self.redraw();
        }
        self.live_scale.set(k as f32);
        self.live_offset.set([at.0 - w / 2.0, at.1 - h / 2.0]);
        self.live_since = Some(self.now);
    }

    /// Draws the plan exactly now, if the camera has moved since it was drawn.
    pub fn settle_view(&mut self) {
        self.settle_camera();
    }

    /// Draws the plan exactly if the camera has been still for [`SETTLE`]; true when it did.
    pub fn settle_if_still(&mut self) -> bool {
        let due = self.live_since.is_some_and(|since| self.now - since >= SETTLE);
        if due {
            self.settle_camera();
        }
        due
    }

    /// Ends a camera move: draws exactly if the drawing is of another camera, else only clears the live transform (a zoom-out
    /// past the layer redraws its goal at once, so the camera is already the drawing when the move ends).
    fn settle_camera(&mut self) {
        if self.live_since.is_none() {
            return;
        }
        if self.camera == self.drawn {
            self.live_scale.set(1.0);
            self.live_offset.set([0.0, 0.0]);
            self.live_since = None;
        } else {
            self.redraw();
        }
        self.rehover();
    }

    /// Seconds until the plan on screen must be drawn exactly, when it waits for the camera to be still.
    pub fn settle_in(&self) -> Option<f64> {
        self.live_since.map(|since| (since + SETTLE - self.now).max(0.0))
    }

    /// Notes how the plan is looked at, before a zoom command changes it: a step, unless it is the last one already.
    fn remember(&mut self) {
        if self.history.last() != Some(&self.camera) {
            self.history.push(self.camera);
        }
        if self.history.len() > STEPS {
            self.history.remove(0);
        }
    }

    /// Zoom to Fit: the level framed again.
    pub fn zoom_fit(&mut self) {
        self.zoom_goal = None;
        match self.view {
            ViewKind::Section(_) => return self.section_fit(),
            ViewKind::Sheet(_) => return self.paper_fit(),
            ViewKind::View3D(_) => return self.orbit_fit(),
            _ => {}
        }
        self.remember();
        (self.fitted, self.moved) = (false, false);
        self.fit();
        self.redraw();
    }

    /// The zoom buttons: closer (`factor` above 1) or farther, about the middle of the canvas.
    pub fn zoom_by(&mut self, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.zoom_goal = None;
        match self.view {
            ViewKind::Section(_) => return self.section_zoom_by(factor),
            ViewKind::Sheet(_) => return self.paper_zoom_by(factor),
            ViewKind::View3D(_) => return self.orbit_zoom_by(factor),
            _ => {}
        }
        self.remember();
        self.camera.zoom_about((self.size.0 / 2.0, self.size.1 / 2.0), self.size, factor);
        self.moved = true;
        self.redraw();
    }

    /// Zoom In Region over the box from `a` to `b`: it fills the canvas, and the region is disarmed. False for a box with no size.
    pub fn zoom_region(&mut self, a: (f32, f32), b: (f32, f32)) -> bool {
        let Some(camera) = self.camera.region(a, b, self.size) else { return false };
        self.zoom_goal = None;
        self.remember();
        (self.camera, self.moved, self.region) = (camera, true, false);
        self.redraw();
        true
    }

    /// Arms Zoom In Region, or puts it down when it is armed.
    pub fn arm_region(&mut self) {
        self.region = !self.region;
    }

    /// Previous Pan/Zoom: back to how the plan was looked at before the last zoom command. False with nothing to go back to.
    pub fn previous(&mut self) -> bool {
        let Some(camera) = self.history.pop() else { return false };
        self.zoom_goal = None;
        (self.camera, self.moved) = (camera, true);
        self.redraw();
        true
    }

    /// A press on the plan starts a drag.
    pub fn grab(&mut self) {
        self.followed = (0.0, 0.0);
    }

    /// The pointer has travelled `dx`, `dy` points since the press: the plan follows it.
    pub fn drag(&mut self, dx: f32, dy: f32) {
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        self.zoom_goal = None;
        self.camera.pan(dx - self.followed.0, dy - self.followed.1, self.size);
        (self.followed, self.moved) = ((dx, dy), true);
        self.glide();
    }

    /// The primary button is dragging, from `from` to `to`: with nothing in hand it drags out a box over the plan; with a tool in
    /// hand the plan follows, as the tools do not take the button yet.
    pub fn sweep(&mut self, from: (f32, f32), to: (f32, f32)) {
        if ![from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite()) {
            return;
        }
        // A press that landed on an element is the selection's drag, not a box.
        if self.drag_move_sweep(from, to) {
            return;
        }
        if self.region {
            // A region has no crossing: the box is drawn as a window whichever way it is dragged.
            if (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
                self.rubber = Some(Rubber { from: (from.0.min(to.0), from.1.min(to.1)), to: (from.0.max(to.0), from.1.max(to.1)) });
            }
        } else if self.tool.is_some() {
            // ponytail: shortcut: a tool in hand pans on the primary button, the middle one's job, until the tools take it (slice 3.3).
            // A press that hardly moves is a click, which picks a point: the plan must not slip under it.
            if (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
                self.drag(to.0 - from.0, to.1 - from.1);
            }
        } else if (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            self.rubber = Some(Rubber { from, to });
        }
    }

    /// The press that was dragging a box is given up (Escape, or the pointer taken away): nothing is selected.
    pub fn cancel_press(&mut self) {
        self.rubber = None;
        self.drag_move_cancel();
        self.moving = None;
    }

    /// The press that began at `from` ended at `to`: a click if it hardly moved, which picks; else the box it dragged out takes what
    /// it holds, or what it touches when it went right to left. `how` says what is done with what was taken.
    pub fn release(&mut self, from: (f32, f32), to: (f32, f32), how: How) {
        let band = self.rubber.take();
        if ![from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite()) {
            self.moving = None;
            return;
        }
        self.settle_view();
        if self.drag_move_release(from, to) {
            return;
        }
        if self.region {
            // A click leaves it armed; a box zooms to what it holds.
            if band.is_some() {
                self.zoom_region(from, to);
            }
        } else if (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            if self.paste_at(to) {
                // The click put the paste down.
            } else if self.tool.is_some() {
                let before = self.picked.len();
                self.pick_point(to.0, to.1);
                if self.picked.len() > before {
                    self.tool_took_point();
                }
            } else {
                self.select_at(to.0, to.1, how);
            }
        } else if band.is_some() {
            let r = Rubber { from, to };
            let found = self.drawing.as_ref().map(|d| d.in_box(r.from, r.to, r.crossing())).unwrap_or_default();
            select::apply(&mut self.selection, found, how);
            self.refresh();
        }
    }

    /// A click with a tool in hand picks the point the pointer lands on (what the plan has there, or a guide, else the nearest 10 mm),
    /// at most [`MAX_POINTS`] of them. The pointer is taken to be where the click is.
    pub fn pick_point(&mut self, x: f32, y: f32) {
        self.hover(x, y);
        if let Some(l) = &self.landing
            && self.picked.len() < MAX_POINTS
        {
            self.picked.push(l.at);
            self.reland();
        }
    }

    /// Selects these elements (ids that no longer exist drop out when the model next changes).
    pub fn select(&mut self, ids: Vec<Id>) {
        self.selection = ids;
        self.refresh();
    }

    /// Takes what is at the point into the selection, or nothing. Where the pointer has been hovering the element Tab reached is the
    /// one a click takes, not merely the nearest.
    pub fn select_at(&mut self, x: f32, y: f32, how: How) {
        let hovering = self.cursor.is_some_and(|(cx, cy)| (cx - x).abs() < 0.5 && (cy - y).abs() < 0.5);
        let found = if hovering { self.hovered } else { self.pick(x, y) };
        select::apply(&mut self.selection, found.into_iter().collect(), how);
        self.refresh();
    }

    /// Runs a command; a refusal is kept for the status bar and changes nothing.
    fn run(&mut self, name: &str, params: &Value) -> bool {
        match self.exec(name, params) {
            Ok(_) => {
                self.message = None;
                self.settle();
                true
            }
            Err(refusal) => {
                self.message = Some(refusal);
                false
            }
        }
    }

    /// Shows another level's plan, framed (`open_view`: the selection stays).
    pub fn set_level(&mut self, id: Id) {
        if self.levels.iter().any(|(l, _)| *l == id) {
            self.open_view(ViewKind::Plan(id));
        }
    }

    /// Opens the ribbon's tab `i` of `tools::TOOLS`, if there is one.
    pub fn set_tab(&mut self, i: usize) {
        if i < crate::tools::TOOLS.len() + self.plugin_tabs.len() {
            self.tab = i;
        }
    }

    /// Picks the tool with this id, or puts it down when it is the one in hand; an id the palette does not have picks nothing.
    pub fn set_tool(&mut self, id: &str) {
        let picked = crate::tools::id_of(id);
        self.tool = if picked == self.tool { None } else { picked };
        self.picked.clear();
        // A framing contour or a member being placed is another tool: it goes.
        self.framing.outline = None;
        self.framing.place = None;
        self.cut.base = None;
        // An override typed was for a point of the tool that was in hand.
        self.snapper.once = None;
        self.reland();
    }

    /// Opens the project at `path`, framed on its first level. While a Revit file is being read nothing is opened: what came in would be
    /// replaced when the read ends (the box over the window says what the window is doing).
    pub fn open_path(&mut self, path: std::path::PathBuf) -> bool {
        if self.importing() {
            return false;
        }
        // A Revit file is read on a thread of its own and comes in as a new project (`app/revit.rs`); a family opens in a document of its own,
        // the project left as it is.
        if crate::revit::is_revit(&path) {
            return self.open_revit(&path);
        }
        if bimcraft_core::files::is_family(&path) {
            return self.open_family_file(&path);
        }
        // Not `run`, which settles at once: the project that came in would be drawn once through what the last one hid for now.
        // The window has asked about unsaved changes before it gets here; without the flag `open` would save or refuse (#719).
        match self.exec("open", &json!({ "path": path.to_string_lossy(), "discard_current": true })) {
            Ok(_) => {
                self.message = None;
                if self.session.path.is_some() {
                    self.note_recent(&path);
                }
                self.forget_old_project();
                self.settle();
                true
            }
            Err(refusal) => {
                self.message = Some(refusal);
                false
            }
        }
    }

    /// Whether the project has a file to save to.
    pub fn has_file(&self) -> bool {
        self.session.path.is_some()
    }

    pub fn save(&mut self) -> bool {
        let saved = self.run("save", &json!({}));
        if saved {
            self.mark_saved();
            self.autosave_saved();
        }
        saved
    }

    pub fn save_as(&mut self, path: std::path::PathBuf) -> bool {
        // The text the core is given: a name that is not text is not a crash (`json!` unwraps what it cannot serialise).
        let text = path.to_string_lossy().into_owned();
        let saved = self.run("save", &json!({ "path": text }));
        // An export (an `.ifc`, a template, a picture) writes its file and leaves the project as it was: only a save makes the file the
        // project's, so only a save is marked as saved, noted as recent and takes the recovery copy away.
        if saved && self.session.path.as_deref() == Some(std::path::Path::new(&text)) {
            self.mark_saved();
            self.note_recent(&path);
            self.autosave_saved();
        }
        saved
    }

    pub fn delete_selection(&mut self) -> bool {
        !self.selection.is_empty() && self.run("delete", &json!({"ids": self.selection}))
    }

    pub fn undo(&mut self) -> bool {
        self.run("undo", &json!({}))
    }

    pub fn redo(&mut self) -> bool {
        self.run("redo", &json!({}))
    }

    /// The status bar's line.
    pub fn status(&self) -> String {
        let line = self.status_line();
        // A snap override waiting for its point is said before the rest of the line, which a message would otherwise hide.
        let line = match self.snapper.note() {
            Some(note) => format!("{note}   |   {line}"),
            None => line,
        };
        // The letters of a shortcut waiting for the next come first.
        if self.letters.is_empty() { line } else { format!("{}   |   {line}", self.letters.text()) }
    }

    fn status_line(&self) -> String {
        let hovered = self.hovered.and_then(|id| self.session.model.elements.get(id).map(|e| (e.category(), id)));
        let reading = self.reading_line();
        status::line(&status::Facts {
            level: &self.views.title,
            cursor: self.cursor_mm(),
            hovered,
            selected: self.selection.len(),
            tool: self.tool.and_then(crate::tools::label),
            message: reading.as_deref().or(self.message.as_deref()),
        })
    }
}

mod actions;
mod dragmove;
mod grips;
mod menu;
mod options;
mod plugins;
mod properties;
mod pyaddins;
mod reading;
pub use options::Bar;
pub use properties::Palette;
mod tempdim;
mod tooling;
mod viewgrips;

#[cfg(test)]
mod tests;
