//! The family window's handles in the app (slice 7): a press on a shape handle, a pivot's grip or a handle in {3D} holds it, the pointer
//! takes it along its way (nothing is written), the button let go commits what it came to as one step, Escape gives it up; Pivot's tool and
//! click. The press that is none of theirs goes on to the view's own handlers. What a handle is and what a drag comes to is
//! `family::handles`'s; this reaches the document shown and says what was refused in the strip.

use bimcraft_core::family::PivotAt;
use bimcraft_core::family::PivotPoint;
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;

use crate::app::{App, CLICK};
use crate::family::dims::Tool;
use crate::family::dims::geom::{V, v};
use crate::family::handles::shape::{SNAP, dot3};
use crate::family::handles::{Gesture, Grip, Held, What, enabled, h3d, pivot};
use crate::family::select::{How, Pt};

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl App {
    fn family_say_handle(&mut self, said: Option<String>) {
        if let Some(why) = said {
            self.message = Some(why);
        }
    }

    /// The primary button over the plan or elevation shown: a handle or a grip pressed is held, followed and committed; a click is the
    /// dimensions' or a pivot's when a tool is in hand or a padlock, the EQ toggle or a dimension is under it. True when it was taken, so the
    /// view's own handlers (a click that picks, a box) leave it.
    pub fn family_gesture(&mut self, g: Gesture, from: Pt, to: Pt, how: How) -> bool {
        if !finite(from) || !finite(to) || self.families.active_doc().is_none_or(|d| d.scene.on) {
            return false;
        }
        let taken = match g {
            Gesture::Down => self.handle_down(from),
            Gesture::Move => self.handle_move(to),
            Gesture::Up => self.handle_up(from, to),
            Gesture::Cancel => self.families.active_doc_mut().is_some_and(|d| d.cancel_held()),
        };
        if taken {
            self.family_refresh();
            return true;
        }
        if g != Gesture::Up {
            return false;
        }
        // A Create or Modify tool in hand (slice 6) takes the clicks: a dimension under it is not picked, a padlock does not wait. So does a
        // drag of the selection it has begun, even one let go back within a click of its start: its release makes or drops it.
        if self.families.active_doc().is_some_and(|d| d.tools.hand.is_some() || d.tools.moving.is_some()) {
            return false;
        }
        let tool = self.families.active_doc().and_then(|d| d.dims.tool);
        if (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            // A drag with a tool in hand is no click and draws no box.
            if tool.is_some() {
                self.family_cancel();
                return true;
            }
            return false;
        }
        let taken = match tool {
            Some(Tool::Pivot(g)) => self.family_pivot_click(g, to),
            _ => self.family_dims_click(to, how),
        };
        // The press this click ends was slice 6's too, as far as it went (it selected what lay under it): nothing is left held for Escape.
        if let Some(doc) = self.families.active_doc_mut().filter(|_| taken) {
            doc.tools.pressed = None;
        }
        taken
    }

    /// A press at `from`: the grip or the shape handle under it, held.
    fn handle_down(&mut self, from: Pt) -> bool {
        let p = v(from.0, from.1);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if !enabled(doc) || doc.handles.held.is_some() {
            return false;
        }
        let Some((which, view)) = doc.views.current().map(|m| (m.which, m.lines.view)) else { return false };
        if let Some(grip) = doc.handles.shown.grip_at(p) {
            doc.handles.held = Some(Held::new(What::Grip(grip), [0.0; 3], 0, p, Some((which, view)), V::default()));
            return true;
        }
        let Some(h) = doc.handles.shown.shape_at(&view, p).cloned() else { return false };
        let Some(i) = doc.selected_form() else { return false };
        let held = Held::new(What::Edge(h.clone()), h.way, i, p, Some((which, view)), V::default());
        let reach = f64::from(SNAP) / view.scale.max(1e-9);
        let said = doc.hold(held, h.param.as_deref(), h.blocked.as_deref(), reach).err();
        self.family_say_handle(said);
        true
    }

    /// Where the pointer at `at` is in the family's axes, as the view the drag began in shows it (`from`: where the button went down).
    fn held_points(&self, from: Pt, at: Pt) -> Option<([f64; 3], [f64; 3])> {
        let doc = self.families.active_doc()?;
        let (which, view) = doc.handles.held.as_ref()?.view?;
        let made = doc.views.current().filter(|m| m.which == which)?;
        let st = &made.staged;
        Some((st.from_view(which, view.mm(from)), st.from_view(which, view.mm(at))))
    }

    /// The pointer at `to`: the handle held is taken along its way.
    fn handle_move(&mut self, to: Pt) -> bool {
        let Some(held) = self.families.active_doc().and_then(|d| d.handles.held.as_ref()) else { return false };
        let (from, way, grip) = ((held.from.x, held.from.y), held.way, matches!(held.what, What::Grip(_)));
        let points = self.held_points(from, to);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        // The view it began in is shown no longer: given up.
        let Some((a, b)) = points else {
            doc.cancel_held();
            return true;
        };
        if let Some(h) = doc.handles.held.as_mut() {
            h.now = v(to.0, to.1);
        }
        if grip {
            return true;
        }
        let said = doc.move_held(dot3(sub3(b, a), way));
        self.family_say_handle(said);
        true
    }

    /// The button let go at `to`: the handle held is committed. A press that hardly moved is no drag.
    fn handle_up(&mut self, from: Pt, to: Pt) -> bool {
        let Some(held) = self.families.active_doc().and_then(|d| d.handles.held.as_ref()) else { return false };
        let grip = if let What::Grip(g) = held.what { Some(g) } else { None };
        let origin = (held.from.x, held.from.y);
        let points = self.held_points(origin, to);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let hardly = (to.0 - from.0).hypot(to.1 - from.1) <= CLICK;
        let (Some((a, b)), false) = (points, hardly) else {
            doc.cancel_held();
            return true;
        };
        let which = doc.handles.held.as_ref().and_then(|h| h.view).map(|(w, _)| w);
        let said = match grip {
            Some(Grip::Rotate(g)) => {
                doc.cancel_held();
                doc.drag_grip(pivot::GripMove::Rotate(g, b)).err()
            }
            Some(Grip::End(g, spot)) => {
                doc.cancel_held();
                doc.drag_grip(pivot::GripMove::End(g, spot, sub3(b, a))).err()
            }
            None => match doc.finish_held(which.map(|_| b)) {
                Ok(lock) => {
                    doc.dims.align_lock = lock;
                    None
                }
                Err(why) => Some(why),
            },
        };
        self.family_say_handle(said);
        true
    }

    /// Escape: a handle held, a tool in hand, Align's padlock waiting are given up. False when there was none.
    pub fn family_cancel_drag(&mut self) -> bool {
        let held = self.families.active_doc_mut().is_some_and(|d| d.cancel_held());
        let dropped = self.family_drop_dims();
        held || dropped
    }

    /// Pivot (Modify | Reference Lines, Modify | Reference Planes): the next click in the view pins the line or plane selected.
    pub fn family_pivot_tool(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut().filter(|d| !d.scene.on && !d.sketching()) else { return false };
        let Some(g) = doc.pivot_candidate() else { return false };
        doc.tool_down();
        doc.dims.drop_tools();
        doc.dims.tool = Some(Tool::Pivot(g));
        self.family_refresh();
        true
    }

    /// Remove Pivot, on the line or plane selected.
    pub fn family_remove_pivot(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let Some(g) = doc.pivot_candidate() else { return };
        let said = doc.remove_pivot(g).err();
        self.family_say_handle(said);
        self.family_refresh();
    }

    /// Pivot's click at `at`: the line or plane `g` pinned to the point there (a crossing of planes, a line's end, a sketch's point, else the
    /// click's own).
    fn family_pivot_click(&mut self, g: Guid, at: Pt) -> bool {
        let Some(doc) = self.families.active_doc() else { return false };
        let Some(made) = doc.views.current() else { return false };
        let screen = |q: P2| {
            let (x, y) = made.lines.view.px(q);
            v(x, y)
        };
        let q = made.lines.view.mm(at);
        let pinned: Option<(PivotPoint, PivotAt)> =
            pivot::picked(&made.family, &made.values, &made.staged, made.which, g, q, &screen, made.lines.view.scale);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        doc.dims.tool = None;
        let said = match pinned {
            Some((to, at)) => doc.set_pivot(g, to, at).err(),
            None => Some(crate::lang::t("It is no longer there.").to_string()),
        };
        self.family_say_handle(said);
        self.family_refresh();
        true
    }

    /// The primary button over {3D}: a handle pressed there is held, followed along its arrow and committed; the camera leaves it. True when
    /// it was taken.
    pub fn family_scene_gesture(&mut self, g: Gesture, from: Pt, to: Pt) -> bool {
        if !finite(from) || !finite(to) || self.families.active_doc().is_none_or(|d| !d.scene.on) {
            return false;
        }
        let taken = match g {
            Gesture::Down => self.scene_down(from),
            Gesture::Move | Gesture::Up => self.scene_follow(g, to),
            Gesture::Cancel => self.families.active_doc_mut().is_some_and(|d| d.cancel_held()),
        };
        if taken {
            self.family_refresh();
        }
        taken
    }

    /// A press at `from` over {3D}: the handle under it, held; a refused one is held too, doing nothing.
    fn scene_down(&mut self, from: Pt) -> bool {
        let p = v(from.0, from.1);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if doc.handles.held.is_some() {
            return false;
        }
        let (Some(cam), Some(i)) = (doc.scene.camera(), doc.selected_form()) else { return false };
        let project = |q: [f64; 3]| {
            let (x, y, _) = cam.project(q);
            (x.is_finite() && y.is_finite()).then(|| v(x as f32, y as f32))
        };
        let shown = h3d::on_screen(doc.handles.shown.three.clone(), &project, &cam);
        let hit = shown
            .into_iter()
            .map(|(at, per_mm, h)| ((at - p).length(), per_mm, h))
            .filter(|x| x.0 <= h3d::REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, per_mm, h)) = hit else { return false };
        let what = match &h.grab {
            h3d::Grab::Edge(edge) => What::Edge(edge.clone()),
            h3d::Grab::End(end) => What::End(*end),
        };
        let scale = f64::from(per_mm.length());
        let reach = if scale > 1e-9 { f64::from(SNAP) / scale } else { 0.0 };
        let held = Held::new(what, h.way, i, p, None, per_mm);
        let said = doc.hold(held, h.param.as_deref(), h.blocked.as_deref(), reach).err();
        self.family_say_handle(said);
        true
    }

    /// The pointer at `to` over {3D}, the button still down (`Move`) or let go (`Up`): the handle held is taken along its arrow, and written
    /// once the button is up.
    fn scene_follow(&mut self, g: Gesture, to: Pt) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(held) = doc.handles.held.as_mut() else { return false };
        held.now = v(to.0, to.1);
        let along = held.per_mm.length_sq();
        let raw = (along > 1e-12).then(|| f64::from((held.now - held.from).dot(held.per_mm) / along));
        let mut said = raw.and_then(|r| doc.move_held(r));
        if g == Gesture::Up {
            said = doc.finish_held(None).err().or(said);
        }
        self.family_say_handle(said);
        true
    }
}
