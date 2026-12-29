//! The one entry of the tools that pick by a view's camera: Wall: Sweep, Wall: Reveal, Roof: Fascia, Gutter and Downspout, and
//! the tools of Modify | Wall Sweeps and | Fascias, Door and Window. The 3D view (`orbit.rs`) and the sections and elevations (`section.rs`)
//! both say what they show and where the pointer is ([`Aim`]), and hand the hover, the paint and the click here: a tool
//! wired in here works in all of them, and none has a hover or a click of its own for one of them.
//!
//! In a plan, seen from straight above, only the tools of a sweep and of a fascia already picked work so ([`BimApp::camera_hover_plan`]).
//!
//! What a section or an elevation adds is in the aim, not in the tools: its [`Sight`] is cut to what it shows and takes no
//! edge seen end on or from behind. A click on such an edge says so (`BimApp::on_an_edge_turned_away`) rather than end the tool.

use super::*;
use bimcraft_core::view3d::{Sight, Surface};

/// The surface under the pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct On {
    pub(crate) id: Id,
    pub(crate) at: P3,
    /// Of a wall: whether it is its exterior face, not its interior one.
    pub(crate) exterior: bool,
    /// Which way the surface looks there, toward the eye; none where only which face it is was asked.
    pub(crate) normal: Option<P3>,
}

impl On {
    /// A surface under the pointer: of a wall, on its exterior face where it is left of the wall's centre, as a sweep's faces go.
    pub(crate) fn of(m: &Model, Surface { id, at, normal }: Surface) -> On {
        let exterior =
            m.wall(id).is_some_and(|w| bimcraft_core::walls::Axis::of(w).project(P2(at[0], at[1])).1 >= bimcraft_core::walls::centre(m, w));
        On { id, at, exterior, normal: Some(normal) }
    }

    /// The face of it a component or an opening goes on, where `sight` looks at that face: none of an edge, of an end, or of a wall
    /// a section cuts across, through which it sees the wall's far end.
    pub(super) fn face(&self, m: &Model, sight: &Sight) -> Option<FaceRole> {
        let n = self.normal?;
        let role = m.face_role(self.id, self.at, n)?;
        let Some(w) = m.wall(self.id) else { return Some(role) };
        let axis = bimcraft_core::walls::Axis::of(w);
        let along = axis.tangent(axis.project(P2(self.at[0], self.at[1])).0);
        let n = P2(n[0], n[1]);
        // A mitred end looks half along the wall.
        (n.dot(along).abs() < 0.5 && sight.faces(n)).then_some(role)
    }

    /// The face of a wall `shown` that the ray from `a` through `b` meets first, as a section or an elevation looks.
    pub(crate) fn wall_on_ray(m: &Model, a: P3, b: P3, shown: &dyn Fn(Id) -> bool) -> Option<On> {
        bimcraft_core::walls::sweeps::wall_on_ray(m, a, b, shown).map(|(id, at, exterior)| On { id, at, exterior, normal: None })
    }
}

/// What a view tells the tools that pick by its camera.
pub(crate) struct Aim<'a> {
    pub(crate) model: &'a Model,
    /// The section or the elevation; none, the 3D view.
    pub(crate) view: Option<Id>,
    pub(crate) sight: Sight,
    /// The pointer's pixel, as the sight counts them; none off the view.
    pub(crate) at: Option<(f64, f64)>,
    pub(crate) on: Option<On>,
    /// Whether the view shows an element.
    pub(crate) shown: &'a dyn Fn(Id) -> bool,
}

/// How a section or an elevation saw the pointer when a tool last looked, for a click that finds nothing.
pub(crate) type Missed = (Sight, (f64, f64));

/// Whether `tool` is one of these: its clicks go to [`BimApp::camera_click`].
pub(crate) fn picks_by_camera(tool: &Tool) -> bool {
    matches!(
        tool,
        Tool::WallSweep
            | Tool::WallReveal
            | Tool::Fascia
            | Tool::Gutter
            | Tool::Downspout
            | Tool::SweepReturns { .. }
            | Tool::SweepWalls { .. }
            | Tool::FasciaSegments { .. }
            | Tool::Door
            | Tool::Window
    )
}

/// Whether `tool` asks what surface is under the pointer ([`Aim::on`]): the others pick edges.
pub(crate) fn wants_surface(tool: &Tool) -> bool {
    matches!(
        tool,
        Tool::Modify | Tool::WallSweep | Tool::WallReveal | Tool::SweepReturns { .. } | Tool::SweepWalls { .. } | Tool::Door | Tool::Window
    )
}

impl Orbit {
    /// Modify's sweep, fascia or gutter under the pointer on element `hovered`: it lights alone and a click takes it, till Tab
    /// (`tabbed`) goes on to its wall or roof. Those whose part lights, which don't light themselves.
    pub(crate) fn light_parts(&mut self, m: &Model, hovered: Option<Id>, modify: bool, tabbed: bool) -> [Option<Id>; 2] {
        let under = &self.sweep_edit;
        let on_sweep = sweep_edit::hovered_sweep(m, hovered, under).or_else(|| fascias::hovered(m, hovered, under)).filter(|_| modify);
        let on_gutter = gutters::hovered_gutter(m, hovered, under).filter(|_| modify);
        if tabbed && on_sweep.is_some() {
            self.sweep_edit.passed = on_sweep;
        }
        if self.sweep_edit.passed != on_sweep {
            self.sweep_edit.passed = None;
        }
        self.sweep_edit.hot = on_sweep.filter(|_| self.sweep_edit.passed.is_none());
        if tabbed && on_gutter.is_some() {
            self.gutter_passed = on_gutter;
        }
        if self.gutter_passed != on_gutter {
            self.gutter_passed = None;
        }
        self.gutter_hot = on_gutter.filter(|_| self.gutter_passed.is_none());
        [self.sweep_edit.hot.map(|(wall, _)| wall), self.gutter_hot.map(|(roof, _)| roof)]
    }

    /// Tab was pressed: with a sweep, a fascia or a gutter lit it goes on to its wall or roof, before anything else there.
    /// Whether it did.
    pub(crate) fn tab_parts(&mut self) -> bool {
        let (part, gutter) = (self.sweep_edit.hot.take(), self.gutter_hot.take());
        self.sweep_edit.passed = part.or(self.sweep_edit.passed);
        self.gutter_passed = gutter.or(self.gutter_passed);
        part.is_some() || gutter.is_some()
    }
}

impl BimApp {
    /// [`Self::camera_hover`] in the 3D view showing `base`, the pointer at pixel `at`.
    pub(super) fn camera_hover_3d(&mut self, base: &Model, at: Option<(f64, f64)>) {
        let o = &mut self.orbit;
        let Some(cam) = o.camera else {
            (o.sweep, o.fascia, o.gutter, o.downspout) = (None, None, None, None);
            return;
        };
        let scene = o.scene.as_ref().map(|(_, s)| s.as_ref());
        let on = at.filter(|_| wants_surface(&self.tool)).and_then(|at| o.picker.as_ref()?.surface(scene, &cam, at));
        let look = picks_by_camera(&self.tool).then(|| o.look(base));
        let shown = |id| look.as_ref().is_none_or(|l| l.shows(id));
        let on = on.map(|s| On::of(base, s));
        self.camera_hover(&Aim { model: base, view: None, sight: Sight::from(&cam), at, on, shown: &shown });
    }

    /// [`Self::camera_hover`] in a plan drawn through `view`, looking straight down on it, for the tools of a sweep and of a fascia
    /// picked: the pointer at pixel `at`, on wall `wall`. The others place on what a plan doesn't show, and aren't asked.
    pub(crate) fn camera_hover_plan(
        &mut self,
        model: &Model,
        view: &bimcraft_core::render::View,
        at: Option<(f32, f32)>,
        wall: Option<Id>,
    ) {
        let point = |id: Id, sweep: Option<(Id, usize)>| {
            let q = view.mm(at?);
            let z = sweep.and_then(|(w, i)| model.wall(w).and_then(|w| Some(model.base_z(w) + w.sweeps.get(i)?.height)));
            Some(On { id, at: [q.0, q.1, z.unwrap_or_default()], exterior: true, normal: None })
        };
        let on = match self.tool {
            // An end is found by how near it is, whatever is under the pointer.
            Tool::SweepReturns { wall, sweep } => point(wall, Some((wall, sweep))),
            Tool::SweepWalls { wall: from, sweep } => wall.and_then(|id| point(id, Some((from, sweep)))),
            Tool::FasciaSegments { .. } => None,
            _ => return,
        };
        let sight = Sight::from(&bimcraft_core::render::plan_camera(view));
        let at = at.map(|(x, y)| (f64::from(x), f64::from(y)));
        self.camera_hover(&Aim { model, view: None, sight, at, on, shown: &|_| true });
    }

    /// What those tools have picked, and what a click would do, over a plan.
    pub(crate) fn paint_by_camera_plan(&mut self, ui: &Ui, p: &egui::Painter, view: &bimcraft_core::render::View, origin: Pos2) {
        let screen = |q: P3| {
            let (x, y) = view.px(P2(q[0], q[1]));
            origin + vec2(x, y)
        };
        self.paint_parts_in_plan(p, &screen);
        if self.passive {
            return;
        }
        match self.tool {
            Tool::FasciaSegments { .. } => self.paint_fascia(p, &screen),
            Tool::SweepReturns { .. } => {
                let hover = ui.input(|i| i.pointer.hover_pos());
                self.paint_sweep_edit(ui, p, &screen, hover, None);
            }
            _ => {}
        }
    }

    /// What a click would do in the view of `aim`, for the tool in hand.
    pub(crate) fn camera_hover(&mut self, aim: &Aim) {
        self.sweep_hover(aim);
        self.fascia_hover(aim);
        self.gutter_hover(aim);
        self.downspout_hover(aim);
        self.hold_sweep_height(aim.model);
        self.sweep_edit_hover(aim);
        self.reveal_hover(aim);
        self.opening_hover(aim);
        self.face_hover(aim);
        self.orbit.missed = aim.at.filter(|_| aim.sight.is_cut()).map(|at| (aim.sight, at));
    }

    /// Place on Face in a section or an elevation: the face under the pointer, of what hosts components. The 3D view finds its own
    /// at the click.
    fn face_hover(&mut self, aim: &Aim) {
        let placing = aim.sight.is_cut() && self.placing_on_a_face();
        self.orbit.placing_face = aim.on.filter(|_| placing).and_then(|on| Some((on.id, on.face(aim.model, &aim.sight)?, on.at)));
    }

    /// A click of Place on Face in a section or an elevation: the component on the face [`Self::face_hover`] found.
    pub(crate) fn place_on_face_aimed(&mut self) {
        match self.orbit.placing_face.take() {
            Some((id, face, at)) => self.place_component_on_face(id, face, at),
            None => {
                let text = t("Pick a face of a wall, a floor, a ceiling or a roof to place it on.");
                self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            }
        }
    }

    /// Whether the pointer is on an edge the tool would take in the 3D view, but which section or elevation `view` sees end on,
    /// from behind or not at all. Asked at a click alone: it looks at every roof again.
    fn on_an_edge_turned_away(&self, view: Id) -> bool {
        let Some((sight, at)) = self.orbit.missed else { return false };
        let model = &self.session.model;
        let look = bimcraft_core::graphics::Look::of(model, view);
        let aim = &Aim { model, view: Some(view), sight, at: Some(at), on: None, shown: &|id| look.shows(id) };
        let o = &self.orbit;
        match self.tool {
            Tool::Fascia if o.fascia.is_none() => fascias::on_an_edge(aim, at, None),
            Tool::FasciaSegments { roof, .. } if o.fascia.is_none() => fascias::on_an_edge(aim, at, Some(roof)),
            Tool::Gutter if o.gutter.is_none() => gutters::on_an_edge(aim, at),
            Tool::Downspout if o.downspout.is_none() => downspouts::on_an_edge(aim, at),
            _ => false,
        }
    }

    /// What of these is selected or under the pointer, over the picture, and what a click would do where this is the view the
    /// pointer is in (`aimed`).
    pub(crate) fn paint_by_camera(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2, aimed: bool) {
        self.paint_reveal(p, screen);
        self.paint_fascia_selected(p, screen);
        self.paint_gutter_selected(p, screen);
        if aimed {
            self.paint_sweep(p, screen);
            self.paint_fascia(p, screen);
            self.paint_gutter(p, screen);
            self.paint_downspout(p, screen);
            self.paint_opening(p, screen);
            // Place on Face: the point of the face it goes on.
            if let Some((.., at)) = self.orbit.placing_face {
                p.circle(screen(at), 4.0, pal().accent, Stroke::new(1.0, pal().surface));
            }
        }
    }

    /// A click of the tool in hand where [`Self::camera_hover`] aimed it, in section or elevation `view` or in the 3D view.
    pub(crate) fn camera_click(&mut self, view: Option<Id>) {
        if view.is_some_and(|view| self.on_an_edge_turned_away(view)) {
            let text = t("This edge doesn't face this view: click it in the elevation or the section it faces, or in a 3D view.");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        }
        match self.tool {
            Tool::WallSweep => self.place_sweep_held(),
            Tool::WallReveal => self.place_reveal(),
            Tool::Fascia => self.place_fascia(),
            Tool::FasciaSegments { .. } => self.fascia_segments_click(),
            Tool::Gutter => self.place_gutter(),
            Tool::Downspout => self.place_downspout(),
            Tool::SweepReturns { .. } => self.sweep_return_click(),
            Tool::SweepWalls { .. } => self.sweep_walls_click(),
            Tool::Door | Tool::Window => self.place_opening_aimed(view),
            _ => {}
        }
    }

    /// A Modify click picked `picked`: the sweep, the reveal, the fascia or the gutter under the pointer is selected with its
    /// wall or its roof.
    pub(crate) fn part_pick_up(&mut self, base: &Model, picked: &[Id]) {
        self.sweep_pick_up(base, picked);
        self.reveal_pick_up(picked);
        self.fascia_pick_up(base, picked);
        self.gutter_pick_up(base, picked);
    }

    /// The walls and roofs a part of which is picked: the part is lit alone, over them.
    pub(crate) fn parts_lit_alone(&self) -> [Option<Id>; 2] {
        [self.sweep_in_hand().or(self.reveal.sel).map(|(wall, _)| wall), self.fascia_lit_alone().or(self.gutter_sel).map(|(roof, _)| roof)]
    }
}
