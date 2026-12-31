//! The connectors of a component, shown on it and drawn from: each a round mark at the end of a short line out of the component,
//! an arrow in it the way its water or air goes, its name beside it, filled once something is joined there. They show on a
//! component selected alone, in a plan, a section and the 3D view, and on what the pointer is over while a pipe, a duct, a tray
//! or a conduit is drawn. Pressing one starts the run at the connector, its height and its size: drag to where it goes, or let
//! go and click there. The core says what the connectors are (`bimcraft_core::routing::offered`).
//!
//! The area: `docs/areas/routing.md` ("Connectors of a component").

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::routing::Carrier;
use bimcraft_core::routing::draw::Caught;
use bimcraft_core::routing::offered::{Offered, offered};
use bimcraft_core::snap::Kind;
use bimcraft_core::view3d::P3;
use bimcraft_core::{family::Flow, model::Element};
use egui::{Align2, FontId, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, vec2};

use crate::canvas::inside;
use crate::lang::{t, tc};
use crate::routing::RoutingUi;
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Tool};

/// A mark's radius, how far its middle stands off its connector, and how near a press comes to it, points.
const R: f32 = 8.0;
const OFF: f32 = 26.0;
const HIT: f32 = 10.0;
/// How far a press moves before it is a drag, points.
const MOVED: f32 = 6.0;

/// A point of the model to where it shows on screen; none, behind the eye.
pub(crate) type Screen<'a> = &'a dyn Fn(P3) -> Option<Pos2>;

/// A connector's mark on screen: where the connector is, where its mark is, and the way out of the component.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub(crate) of: Offered,
    pub(crate) from: Pos2,
    pub(crate) at: Pos2,
    way: Vec2,
}

/// The connectors last worked out: of which model and component.
pub(crate) type Kept = std::cell::RefCell<Option<(usize, Id, Arc<Vec<Offered>>)>>;

/// The marks on screen now, and the component they are on: a press and a click find them here.
pub(crate) type Laid = std::cell::RefCell<Option<(Id, Vec<Mark>)>>;

/// `all`'s marks through `screen`: each off its connector along the way it faces (up the screen, where that is toward the eye),
/// those that would lie on each other moved apart, side by side. `shown` is where a view shows one that isn't where it is, as a
/// valve box's symbol does.
pub(crate) fn lay(all: &[Offered], shown: &dyn Fn(&Offered) -> Option<P2>, screen: Screen) -> Vec<Mark> {
    let mut out: Vec<Mark> = all
        .iter()
        .filter_map(|o| {
            let at = shown(o).map_or(o.at, |p| [p.0, p.1, o.at[2]]);
            let from = screen(at).filter(|p| p.is_finite())?;
            let to = screen(std::array::from_fn(|i| at[i] + o.dir[i] * 100.0)).filter(|p| p.is_finite());
            let across = screen([at[0] + 100.0, at[1], at[2]]).zip(screen([at[0], at[1] + 100.0, at[2]]));
            // Shorter than a fifth of what the same length is across the view, it faces the eye.
            let least = across.map_or(1e-3, |(a, b)| (a.distance(from).max(b.distance(from)) * 0.2).max(1e-3));
            let d = to.map(|p| p - from).filter(|d| d.length() > least);
            let way = d.map_or(vec2(0.0, -1.0), |d| d / d.length());
            Some(Mark { of: o.clone(), from, at: from + way * OFF, way })
        })
        .collect();
    let apart = 2.0 * R + 4.0;
    let mut left: Vec<usize> = (0..out.len()).collect();
    while let Some(&first) = left.first() {
        // Those that face the same way as it, and their places along the line square to that.
        let way = out[first].way;
        let side = vec2(-way.y, way.x);
        let (mut row, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|i| out[**i].way.dot(way) > 0.95);
        left = rest;
        let along = |m: &Mark| m.at.to_vec2().dot(side);
        row.sort_by(|a, b| along(&out[*a]).total_cmp(&along(&out[*b])));
        // Runs of marks nearer than they can be, each spread about its own middle.
        let mut groups: Vec<(f32, Vec<usize>)> = Vec::new();
        for i in row {
            groups.push((along(&out[i]), vec![i]));
            while let [.., (a, ga), (b, gb)] = groups.as_slice() {
                if *b - *a >= apart * (ga.len() + gb.len()) as f32 / 2.0 {
                    break;
                }
                let (na, nb) = (ga.len() as f32, gb.len() as f32);
                let mid = (a * na + b * nb) / (na + nb);
                let all: Vec<usize> = ga.iter().chain(gb).copied().collect();
                groups.truncate(groups.len() - 2);
                groups.push((mid, all));
            }
        }
        for (mid, group) in groups.iter().filter(|(_, g)| g.len() > 1) {
            for (k, i) in group.iter().enumerate() {
                let to = mid + (k as f32 - (group.len() as f32 - 1.0) / 2.0) * apart;
                let by = to - along(&out[*i]);
                out[*i].at += side * by;
            }
        }
    }
    out
}

/// The mark a press at `at` is on, the nearest.
pub(crate) fn hit(marks: &[Mark], at: Pos2) -> Option<&Mark> {
    marks.iter().filter(|m| m.at.distance(at) <= HIT).min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at)))
}

/// What a mark says: a box's outlet its slot and zone, another its name; with `whole`, its size and whether it is joined.
fn says(o: &Offered, whole: bool) -> String {
    let name = match &o.slot {
        Some((n, zone)) => format!("{n}: {zone}"),
        // Water's, not a power outlet.
        None => match o.name.as_str() {
            "Inlet" => tc("connector", "Inlet").to_string(),
            "Outlet" => tc("connector", "Outlet").to_string(),
            own => t(own).to_string(),
        },
    };
    if !whole {
        return name;
    }
    let size = o.size.map(|s| s.shown()).unwrap_or_default();
    let joined = if o.joined { tc("connector", "connected") } else { tc("connector", "open") };
    [name, size, joined.to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `marks` drawn: the one under `pointer` lit and said whole; the others' names where there is room for them.
pub(crate) fn paint(p: &Painter, marks: &[Mark], pointer: Option<Pos2>) {
    let (ink, paper) = (canvas_pal().accent, canvas_pal().surface);
    let lit = pointer.and_then(|at| hit(marks, at)).map(|k| (k.of.id, k.of.index));
    for k in marks {
        let on = lit == Some((k.of.id, k.of.index));
        let end = k.at - (k.at - k.from).normalized() * R;
        if k.at.distance(k.from) > R {
            p.line_segment([k.from, end], Stroke::new(1.5, ink));
        }
        p.circle_filled(k.from, 2.5, ink);
        let (fill, arrow) = if k.of.joined { (ink, paper) } else { (paper, ink) };
        p.circle(k.at, if on { R + 2.0 } else { R }, fill, Stroke::new(if on { 2.5 } else { 1.5 }, ink));
        // The way it goes: out of the component, into it, or either.
        let way = match k.of.flow {
            Flow::Out => Some(k.way),
            Flow::In => Some(-k.way),
            Flow::Both => None,
        };
        match way {
            Some(d) => {
                // Twice as long as wide, so that its tip is plain at any slant.
                let side = vec2(-d.y, d.x) * 2.8;
                let back = k.at - d * 4.6;
                p.add(Shape::convex_polygon(vec![k.at + d * 6.4, back + side, back - side], arrow, Stroke::NONE));
            }
            None => {
                p.circle_filled(k.at, 2.5, arrow);
            }
        }
    }
    // The one under the pointer first, so its name is never the one left out.
    let mut order: Vec<&Mark> = marks.iter().collect();
    order.sort_by_key(|k| lit != Some((k.of.id, k.of.index)));
    let mut taken: Vec<Rect> = marks.iter().map(|k| Rect::from_center_size(k.at, Vec2::splat(2.0 * R))).collect();
    for k in order {
        let on = lit == Some((k.of.id, k.of.index));
        let galley = p.layout_no_wrap(says(&k.of, on), FontId::proportional(12.0), canvas_pal().accent);
        // Past the mark, the way it faces.
        let anchor = k.at + k.way * (R + 5.0);
        let align = match (k.way.x, k.way.y) {
            (x, _) if x > 0.5 => Align2::LEFT_CENTER,
            (x, _) if x < -0.5 => Align2::RIGHT_CENTER,
            (_, y) if y > 0.0 => Align2::CENTER_TOP,
            _ => Align2::CENTER_BOTTOM,
        };
        let rect = inside(align.anchor_size(anchor, galley.size()), p.clip_rect()).expand2(vec2(3.0, 1.0));
        if !on && taken.iter().any(|r| r.intersects(rect)) {
            continue;
        }
        taken.push(rect);
        p.rect_filled(rect, 2.0, pal().surface.gamma_multiply(0.9));
        p.galley(rect.min + vec2(3.0, 1.0), galley, pal().accent);
    }
}

/// The connector of `carrier` whose mark is at `at` on screen, where a run is being drawn with `tool`: a click on the mark is on
/// it. Not the one the run under way starts at.
pub(crate) fn marked(routing: &RoutingUi, tool: &Tool, at: Pos2, carrier: Carrier) -> Option<Caught> {
    let laid = routing.laid.borrow();
    let k = laid.as_ref().and_then(|(_, l)| hit(l, at))?;
    let start = routing.from.as_ref().is_some_and(|f| matches!(tool, Tool::Run(_, Some(_))) && f.at == k.of.at);
    (k.of.carrier == carrier && !start).then_some(Caught { at: k.of.at, id: k.of.id, kind: Kind::Connector })
}

impl BimApp {
    fn offers(&self, m: &Arc<Model>, id: Id) -> Arc<Vec<Offered>> {
        let at = Arc::as_ptr(m) as usize;
        if let Some((a, i, kept)) = self.routing.offered.borrow().as_ref()
            && (*a, *i) == (at, id)
        {
            return Arc::clone(kept);
        }
        let made = Arc::new(offered(m, id));
        *self.routing.offered.borrow_mut() = Some((at, id, Arc::clone(&made)));
        made
    }

    /// The component whose connectors show: the one selected alone, with Modify; what the pointer is over (`hovered`), where a
    /// carrier is drawn.
    fn offering(&self, m: &Model, hovered: Option<Id>) -> Option<Id> {
        if self.sketch.is_some() {
            return None;
        }
        let id = match (&self.tool, self.selection.as_slice()) {
            (Tool::Modify, &[id]) => id,
            // Over a valve in a box, all the box's.
            (tool, _) if crate::route_draw::routes(tool) => {
                let id = hovered?;
                bimcraft_core::irrigation::boxes::seat(m, id).map_or(id, |s| s.id)
            }
            _ => return None,
        };
        matches!(m.elements.get(id), Some(Element::Component(_))).then_some(id)
    }

    /// The marks this frame shows through `screen`, `hovered` being what the pointer is over: kept for the next press or click.
    /// With the pointer gone from the component to one of its marks, they stay.
    /// `plan`: the scale of the plan they are in, whose symbols say where they show.
    pub(crate) fn connector_marks(&self, ui: &Ui, m: &Arc<Model>, hovered: Option<Id>, plan: Option<f64>, screen: Screen) -> Vec<Mark> {
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let stays = self.routing.laid.borrow().as_ref().filter(|(_, l)| pointer.is_some_and(|at| hit(l, at).is_some())).map(|(id, _)| *id);
        let of = if self.passive { None } else { self.offering(m, stays.or(hovered)) };
        let shown = |o: &Offered| bimcraft_core::irrigation::symbol::shown_at(m, o.id, o.index, plan?);
        let made = of.map(|id| (id, lay(&self.offers(m, id), &shown, screen)));
        let marks = made.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        *self.routing.laid.borrow_mut() = made;
        marks
    }

    /// A press on a mark on screen, with Modify: the tool that draws from it, begun there. `mark` is where the view has a point of
    /// the model.
    pub(crate) fn press_connector(&mut self, ui: &Ui, response: &Response, mark: &dyn Fn(P3) -> P2) {
        if self.passive || self.tool != Tool::Modify || !ui.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
            return;
        }
        let Some(at) = ui.input(|i| i.pointer.interact_pos()).filter(|at| response.rect.contains(*at) && response.contains_pointer())
        else {
            return;
        };
        let found = self.routing.laid.borrow().as_ref().and_then(|(_, l)| hit(l, at).map(|k| k.of.clone()));
        if let Some(of) = found {
            self.draw_from(&of, mark(of.at));
            self.canvas.pull = Pull::at(at);
        }
    }

    /// The tool that draws from connector `o` turned on, its run begun there; `mark` its place as the view has it.
    pub(crate) fn draw_from(&mut self, o: &Offered, mark: P2) {
        let category = o.category();
        // A type for what it carries, unless one was picked by hand.
        let own = self.types.get(category).is_some_and(|now| self.routing.given.get(category) != Some(now));
        if let Some(name) = o.type_name(&self.session.model).filter(|_| !own) {
            self.routing.given.insert(category, name.clone());
            self.types.insert(category, name);
        }
        self.set_tool(Tool::Run(category, None));
        self.begin_from(category, o, mark);
    }
}

/// A press on a connector's mark, until the button comes up: where it went down, and where it came up once dragged.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pull(Option<Pos2>);

impl Pull {
    pub(crate) fn at(at: Pos2) -> Pull {
        Pull(Some(at))
    }

    pub(crate) fn on(&self) -> bool {
        self.0.is_some()
    }

    /// The click a press on a mark comes to this frame: where a drag from it was let go; none for a press let go where it was,
    /// which leaves the run begun for a click to end, and once `tool` has no run under way (Escape, while dragging).
    pub(crate) fn let_go(&self, tool: &Tool, ctx: &egui::Context) -> Option<Pos2> {
        let from = self.0.filter(|_| matches!(tool, Tool::Run(_, Some(_))))?;
        let (up, now) = ctx.input(|i| (i.pointer.primary_released(), i.pointer.interact_pos().or(i.pointer.latest_pos())));
        now.filter(|now| up && now.distance(from) >= MOVED)
    }
}
