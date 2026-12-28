//! A selected straight wall's temporary dimensions on a plan: across it, to what stands parallel on either side, and along it,
//! its length as the rooms on each side have it. Each witness line has a grip: a click takes it to the next line of its wall,
//! Tab shows that line first, and a drag takes it to any it may stand on. A button by each number makes that dimension a
//! permanent one. What they measure and where they may stand is the core's (`bimcraft_core::placing`). A pick is the window's
//! own, no edit of the project, and lasts while the wall is selected; the next wall's dimensions open where it was.

use bimcraft_core::ids::Guid;
use bimcraft_core::placing::{Between, Chain, Closing, Habit, Part, Placing, Station, Stop};

use super::*;

/// How far a grip reaches round its middle, px.
const REACH: f32 = 8.0;
/// How far from its dimension a grip stands on its witness line, px, and how far from another on the same line.
const BESIDE: f32 = 9.0;
const NEXT: f32 = 12.0;
/// How far the pointer may stray, px, and still rest where it clicked a grip.
const REST: f32 = 4.0;
/// How near a line a grip being dragged goes to it, px, with nothing to measure to right under the pointer.
const CATCH: f32 = 28.0;
/// How far from the wall's face its length is drawn, px, and from a broken length its whole.
const OUT: f32 = 20.0;
const WHOLE: f32 = 34.0;
/// How near along the wall the pointer brings up the grip of a wall that meets it, px.
const NEAR: f32 = 26.0;
/// The shortest that is drawn, px, and the shortest with room for its button between its grips.
const LEAST: f32 = 24.0;
const SHORT: f32 = 48.0;

/// The end of a temporary dimension a grip is of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// Of the dimension to the left (0) or to the right (1), the end on the selected wall.
    Own(usize),
    /// Its other end.
    Far(usize),
    /// Of the length on the left side or not, what closes it at the wall's start (0) or its end (1).
    Closing(bool, usize),
    /// Of the length on the left side or not, both references of a wall that meets the selected one between.
    Between(bool, Guid),
}

/// Where an end is put.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Line(Reference),
    /// A wall between, by both its references.
    Both(Stop),
}

#[derive(Default)]
pub(crate) struct Witnesses {
    /// The selected wall the rest is of.
    of: Option<Id>,
    /// Where its dimensions opened: what is picked now is for the walls selected after it.
    habit: Habit,
    /// Its dimensions to the left and to the right as they were when it was selected: they go on measuring to the same,
    /// whatever is nearest where the wall comes to.
    opened: [Option<Placing>; 2],
    /// The same two, where they were picked.
    placings: [Option<Placing>; 2],
    /// The ends of its length that were picked.
    length: Vec<(End, On)>,
    /// The grips as they were drawn last, in every view that shows them.
    grips: Vec<Grip>,
    held: Option<Held>,
    /// What Tab shows for the grip under the pointer, for a click to take.
    step: Option<(End, On)>,
    /// The grip clicked last and where the pointer was: it goes to its line, and while the pointer rests there and the plan
    /// isn't zoomed or moved under it, Tab and a click are still that grip's.
    stay: Option<Stay>,
    /// A Tab pressed with a grip held, for its drag to take.
    tab: bool,
    /// Whether a length that says the same on both sides is drawn on the right. Chosen once, not to change sides as it is zoomed.
    turned: Option<bool>,
}

#[derive(Clone, Copy)]
struct Stay {
    of: End,
    at: Pos2,
    /// Where that is on the plan.
    on: P2,
}

#[derive(Clone, Copy)]
struct Grip {
    at: Pos2,
    of: End,
    on: On,
}

/// A grip being dragged, and where it would be let go.
#[derive(Clone, Copy)]
struct Held {
    of: End,
    over: Option<On>,
    /// `over` was stepped to with Tab, or is where the grip was taken: kept while the pointer stays by `at`.
    stepped: bool,
    at: Pos2,
}

impl Witnesses {
    pub(super) fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Lets go of a grip being dragged, or of what Tab shows for one: its dimension stays as it was. Whether there was either.
    pub(crate) fn cancel(&mut self) -> bool {
        self.step.take().is_some() | self.held.take().is_some()
    }

    /// Whether the pointer at `q` is on a grip: what is under it isn't lit then, only the line the grip is of.
    pub(super) fn on_grip(&self, q: Pos2) -> bool {
        self.of.is_some() && self.grip_at(q).is_some()
    }

    /// The grip the pointer at `q` is on: the one clicked there last, else the nearest within reach.
    fn grip_at(&self, q: Pos2) -> Option<Grip> {
        if let Some(stay) = self.stay.filter(|s| s.at.distance(q) <= REST) {
            return self.grips.iter().find(|g| g.of == stay.of).copied();
        }
        let near = |g: &Grip| g.at.distance(q);
        self.grips.iter().filter(|g| near(g) <= REACH).min_by(|a, b| near(a).total_cmp(&near(b))).copied()
    }

    /// What Tab shows for `end`.
    fn stepped(&self, end: End) -> Option<On> {
        self.step.filter(|(of, _)| *of == end).map(|(_, on)| on)
    }

    /// Where the grip of `end`, being dragged, would be let go.
    fn over(&self, end: End) -> Option<On> {
        self.held.filter(|h| h.of == end).and_then(|h| h.over)
    }
}

#[cfg(test)]
impl Canvas {
    pub(crate) fn cycled(&self) -> usize {
        self.cycle
    }

    /// Whether Tab shows a line for a witness line's grip.
    pub(crate) fn witness_stepped(&self) -> bool {
        self.witnesses.step.is_some()
    }
}

/// The plan a wall's dimensions are drawn on.
struct Board<'a> {
    m: &'a Model,
    v: &'a View,
    rect: Rect,
    p: Painter,
    id: Id,
    wall: &'a Wall,
    /// The way the wall runs on screen, and the way to its left.
    along: Vec2,
    left: Vec2,
    /// How long the wall is on screen.
    length: f32,
    /// Where the pointer is.
    pointer: Option<Pos2>,
    /// The plan as it is drawn, to light its lines.
    shown: (&'a Drawing, Place),
}

impl<'a> Board<'a> {
    /// None for a wall too short on screen to dimension.
    fn new(ui: &Ui, m: &'a Model, v: &'a View, rect: Rect, id: Id, shown: (&'a Drawing, Place)) -> Option<Board<'a>> {
        let wall = m.wall(id)?;
        let screen = |q: P2| pos(rect.min, v.px(q));
        let (along, left) =
            (screen(wall.end) - screen(wall.start), screen(wall.start + (wall.end - wall.start).perp()) - screen(wall.start));
        let pointer = ui.input(|i| i.pointer.hover_pos());
        (along.length() >= LEAST).then(|| Board {
            m,
            v,
            rect,
            p: ui.painter_at(rect),
            id,
            wall,
            along: along.normalized(),
            left: left.normalized(),
            length: along.length(),
            pointer,
            shown,
        })
    }

    fn screen(&self, q: P2) -> Pos2 {
        pos(self.rect.min, self.v.px(q))
    }

    fn mm(&self, q: Pos2) -> P2 {
        self.v.mm((q.x - self.rect.min.x, q.y - self.rect.min.y))
    }

    fn px(&self, mm: f64) -> f32 {
        (mm * self.v.scale) as f32
    }

    /// Room for the number `text`.
    fn size(&self, text: &str) -> Vec2 {
        self.p.layout_no_wrap(text.to_string(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0)
    }

    /// Whether the pointer is by the stretch from `a` to `b` of the wall, `reach` px past either of its ends, and between `out`
    /// px from it toward `n`.
    fn by(&self, (a, b): (Pos2, Pos2), n: Vec2, reach: f32, out: std::ops::RangeInclusive<f32>) -> bool {
        self.pointer.is_some_and(|q| {
            let along = (q - a).dot(self.along);
            (-reach..=(b - a).dot(self.along) + reach).contains(&along) && out.contains(&(q - a).dot(n))
        })
    }
}

/// How far `size` reaches along `u`.
fn extent(size: Vec2, u: Vec2) -> f32 {
    (size.x * u.x).abs() + (size.y * u.y).abs()
}

/// A dimension to make permanent: what its button is called, what it measures and a point of the screen its line goes through.
/// The lengths on the wall's two sides may measure the same: `left` tells them apart.
struct Permanent {
    left: bool,
    label: String,
    refs: Vec<Reference>,
    through: Pos2,
}

/// A wall's length on one side, as it is drawn.
struct Run {
    chain: Chain,
    at: Vec<Station>,
    /// The way from the wall to it, and how far from the wall's middle it is.
    n: Vec2,
    off: f32,
    /// How far from there it stands made permanent, and its whole.
    clear: f32,
    whole: f32,
    /// Its number is typed: it is unbroken, and the wall's own length moves what closes it.
    typed: bool,
}

impl Run {
    fn broken(&self) -> bool {
        self.at.len() > 2
    }

    /// Whether the stretch between two stations is the thickness of a wall between.
    fn thick(&self, from: &Station, to: &Station) -> bool {
        self.broken() && from.part == to.part
    }
}

/// `p` with its `end` on `on`.
fn put(p: Placing, end: End, on: On) -> Placing {
    match (end, on) {
        (End::Own(_), On::Line(r)) => Placing { own: r.face, ..p },
        (End::Far(_), On::Line(to)) => Placing { to, ..p },
        _ => p,
    }
}

/// The wall between of `chains` that `end` is of.
fn between(chains: &[Chain], end: End) -> Option<&Between> {
    let End::Between(left, wall) = end else { return None };
    chains.iter().find(|c| c.left == left)?.between.iter().find(|x| x.wall == wall)
}

/// What closes one of `chains`, that `end` is of.
fn closing(chains: &[Chain], end: End) -> Option<&Closing> {
    let End::Closing(left, n) = end else { return None };
    chains.iter().find(|c| c.left == left)?.ends.get(n)
}

/// What an end is called where it is: two lines that lie on each other are told apart by it.
fn name(m: &Model, on: On) -> String {
    match on {
        On::Line(r) => reference_name(m, &r),
        On::Both(Stop::Near | Stop::Far) => face_name(Face::Left),
        On::Both(Stop::CoreNear | Stop::CoreFar) => face_name(Face::CoreLeft),
        On::Both(Stop::Centre) => face_name(Face::Centre),
    }
}

/// What a line a witness line stands on is called by the pointer, a temporary dimension's and a placed one's alike.
pub(super) fn reference_name(m: &Model, r: &Reference) -> String {
    match m.elements.id(r.id).and_then(|id| m.elements.get(id)) {
        Some(Element::Grid(g)) => tf("Grid {}", &[&g.name]),
        Some(e) if !matches!(e, Element::Wall(_)) => crate::lang::category(e.category(), false),
        _ => face_name(r.face),
    }
}

fn face_name(face: Face) -> String {
    let name = match face {
        Face::Centre => t("Wall Centreline"),
        Face::CoreCentre => t("Center of core"),
        Face::Layer(_) => t("Layer Face"),
        face if face.of_layers() => t("Core Face"),
        _ => t("Wall Face"),
    };
    name.to_string()
}

/// The dimension-line button that makes a temporary dimension a permanent one, `ticks` across it.
fn permanent_icon(p: &Painter, icon: Rect, ticks: &[f32], ink: Color32) {
    p.rect_filled(icon, 3.0, pal().surface);
    p.rect_stroke(icon, 3.0, Stroke::new(1.0, ink), StrokeKind::Inside);
    let y = icon.center().y;
    let (left, right) = (icon.left() + 4.0, icon.right() - 4.0);
    p.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(1.0, ink));
    for x in ticks.iter().map(|t| left + (right - left) * t) {
        p.line_segment([pos2(x, y - 3.0), pos2(x, y + 3.0)], Stroke::new(1.0, ink));
    }
}

/// What is picked, and by which end.
impl BimApp {
    /// Whether a plan shows a selected wall's temporary dimensions.
    pub(crate) fn wall_grips_shown(&self) -> bool {
        let &[id] = self.selection.as_slice() else { return false };
        matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_)) && self.session.model.wall(id).is_some_and(|w| w.arc == 0.0)
    }

    /// Forgets what was picked for a wall that is no longer the selection.
    pub(super) fn witnesses_track(&mut self) {
        if self.canvas.witnesses.of.is_some_and(|id| self.selection != [id]) {
            self.canvas.witnesses = Witnesses::default();
        }
    }

    /// Wall `id`'s dimensions are the ones shown: another's picks are forgotten, and these open where the last ones were put.
    fn witnesses_of(&mut self, m: &Model, id: Id) {
        if self.canvas.witnesses.of != Some(id) {
            let habit = self.wall_witnesses;
            self.canvas.witnesses = Witnesses { of: Some(id), habit, opened: m.wall_placings(id, &habit), ..Witnesses::default() };
        }
    }

    /// The left and the right dimension of the wall: where they were picked, while that still holds, else as they were opened,
    /// while what they measure to is still on that side, else as they would open now.
    fn placings(&self, m: &Model, id: Id) -> [Option<Placing>; 2] {
        let w = &self.canvas.witnesses;
        let [left, right] = m.wall_placings(id, &w.habit);
        let [a, b] = w.placings.map(|p| p.filter(|p| m.placed(id, p).is_some()));
        let [c, d] = w.opened.map(|p| p.filter(|p| m.on_its_side(id, p)));
        [a.or(c).or(left), b.or(d).or(right)]
    }

    /// The wall's length on each side, its ends where they were picked, and one being dragged where it would be let go.
    fn chains(&self, m: &Model, id: Id) -> Vec<Chain> {
        let w = &self.canvas.witnesses;
        let mut chains = m.wall_chains(id, &w.habit);
        let held = w.held.and_then(|h| Some((h.of, h.over?)));
        for (end, on) in w.length.iter().copied().chain(held) {
            if !self.stands(m, id, &chains, end).contains(&on) {
                continue;
            }
            for c in &mut chains {
                match (end, on) {
                    (End::Closing(left, n), On::Line(at)) if left == c.left => {
                        if let Some(end) = c.ends.get_mut(n) {
                            end.at = at;
                        }
                    }
                    (End::Between(left, wall), On::Both(stop)) if left == c.left => {
                        c.between.iter_mut().filter(|x| x.wall == wall).for_each(|x| x.stop = stop);
                    }
                    _ => {}
                }
            }
        }
        chains
    }

    /// Where `end` goes in turn, in the order the lines stand; `chains` are the wall's lengths. A far end is dragged to what
    /// else is parallel to the wall besides.
    fn stands(&self, m: &Model, id: Id, chains: &[Chain], end: End) -> Vec<On> {
        let lines = |refs: Vec<Reference>| refs.into_iter().map(On::Line).collect();
        match end {
            End::Own(n) | End::Far(n) => {
                let placings = self.placings(m, id);
                let both = placings.iter().all(Option::is_some);
                let p = placings.get(n).copied().flatten();
                p.map(|p| lines(m.placing_references(id, &p, matches!(end, End::Own(_)), both))).unwrap_or_default()
            }
            End::Closing(..) => closing(chains, end).map(|x| lines(m.closing_references(x))).unwrap_or_default(),
            End::Between(..) => between(chains, end).map(|x| m.between_stops(x).into_iter().map(On::Both).collect()).unwrap_or_default(),
        }
    }

    /// Where `end` goes after `on`; from where it can't go back to, the first.
    fn after(&self, m: &Model, id: Id, end: End, on: On) -> Option<On> {
        let all = self.stands(m, id, &self.chains(m, id), end);
        all.iter().position(|x| *x == on).and_then(|i| all.get(i + 1)).or(all.first()).copied()
    }

    /// What `end` measures to where it is on `on`.
    fn measured(&self, m: &Model, id: Id, end: End, on: On) -> Vec<Reference> {
        match on {
            On::Line(r) => vec![r],
            On::Both(stop) => {
                let Some(mut x) = between(&self.chains(m, id), end).copied() else { return Vec::new() };
                x.stop = stop;
                m.between_references(&x).to_vec()
            }
        }
    }

    /// Puts `end` of the wall's dimensions on `on`. The next wall's open there too, but where only this one has such a line.
    fn pick(&mut self, m: &Model, id: Id, end: End, on: On) {
        match (end, on) {
            (End::Own(n) | End::Far(n), _) => {
                let Some(p) = self.placings(m, id).get(n).copied().flatten().map(|p| put(p, end, on)) else { return };
                m.keep_placing(id, &p, matches!(end, End::Own(_)), &mut self.wall_witnesses);
                self.keep(n, p);
                return;
            }
            (End::Closing(left, n), On::Line(at)) => {
                let chains = m.wall_chains(id, &Habit::default());
                let Some((chain, mut x)) = chains.iter().find(|c| c.left == left).zip(closing(&chains, end).copied()) else { return };
                x.at = at;
                m.keep_closing(id, chain, n, &x, &mut self.wall_witnesses);
            }
            (_, On::Both(stop)) => self.wall_witnesses.between = stop,
            (End::Between(..), On::Line(_)) => return,
        }
        self.canvas.witnesses.length.retain(|(of, _)| *of != end);
        self.canvas.witnesses.length.push((end, on));
    }

    /// Keeps `p` as the wall's dimension to its left (0) or its right (1).
    fn keep(&mut self, n: usize, p: Placing) {
        if let Some(slot) = self.canvas.witnesses.placings.get_mut(n) {
            *slot = Some(p);
        }
    }

    /// Tab with the pointer on a grip shows where it goes next, which a click then takes; with one held, it is the drag's.
    /// Whether the Tab was a grip's.
    pub(super) fn witness_tab(&mut self, ui: &Ui, tabbed: bool) -> bool {
        self.witnesses_track();
        let w = &mut self.canvas.witnesses;
        if w.held() {
            w.tab |= tabbed;
            return tabbed;
        }
        let Some(id) = w.of.filter(|_| self.tool == Tool::Modify) else { return false };
        let pointer = ui.input(|i| i.pointer.hover_pos());
        // With the button down, by where it was pressed: a drag starts only once the pointer has left there.
        let rests = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_down())).or(pointer);
        w.stay = w.stay.filter(|s| rests.is_some_and(|q| s.at.distance(q) <= REST));
        let grip = pointer.and_then(|q| w.grip_at(q));
        // Left alone, what was shown is forgotten.
        w.step = w.step.filter(|(of, _)| grip.is_some_and(|g| g.of == *of));
        let Some(grip) = grip.filter(|_| tabbed) else { return false };
        let on = w.stepped(grip.of).unwrap_or(grip.on);
        let m = Arc::clone(&self.session.model);
        self.canvas.witnesses.step = self.after(&m, id, grip.of, on).map(|on| (grip.of, on));
        true
    }

    /// A drag from a witness line's grip: it goes to the line nearest the pointer, Tab to the next in the order they stand, and
    /// let go in the open it stays as it was. Whether the pointer is the grip's this frame.
    pub(super) fn witness_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, v: &View, d: &Drawing) -> bool {
        self.witnesses_track();
        let w = &mut self.canvas.witnesses;
        let tabbed = std::mem::take(&mut w.tab);
        let Some(id) = w.of.filter(|_| self.tool == Tool::Modify) else { return false };
        if response.drag_started_by(PointerButton::Primary)
            && self.canvas.grip.is_none()
            && self.dim_edit.is_none()
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            w.held = w.grip_at(at).map(|g| Held { of: g.of, over: Some(w.stepped(g.of).unwrap_or(g.on)), stepped: true, at });
            (w.step, w.stay) = (None, None);
        }
        let Some(mut held) = w.held else { return false };
        let m = Arc::clone(&self.session.model);
        if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
            let (order, nearest) =
                if rect.contains(q) { self.under(&m, id, held.of, v, d, (q - rect.min).to_pos2()) } else { (Vec::new(), None) };
            let on = held.over.and_then(|on| order.iter().position(|x| *x == on));
            held.stepped &= on.is_some() && held.at.distance(q) <= NEXT;
            held.over = match on {
                Some(i) if tabbed => {
                    (held.stepped, held.at) = (true, q);
                    order.get(i + 1).or(order.first()).copied()
                }
                Some(_) if held.stepped => held.over,
                _ => nearest,
            };
        }
        if response.drag_stopped() {
            self.canvas.witnesses.held = None;
            if let Some(on) = held.over {
                self.pick(&m, id, held.of, on);
            }
        } else {
            self.canvas.witnesses.held = response.dragged().then_some(held);
        }
        true
    }

    /// Where `end` may be let go with the pointer at `at` of the view, in the order the lines stand, and the nearest of them. One
    /// on a wall it can't leave has that wall's lines, wherever along them the pointer is.
    fn under(&self, m: &Model, id: Id, end: End, v: &View, d: &Drawing, at: Pos2) -> (Vec<On>, Option<On>) {
        let (px, p) = ((at.x, at.y), v.mm((at.x, at.y)));
        if let End::Far(n) = end {
            // What is right under the pointer, else what is near it.
            let found = |reach: f32| m.placings_under(id, &d.pick_all_kept(px, reach), p, f64::from(reach) / v.scale, self.dim_prefer);
            let (mut order, nearest) = Some(found(2.0 * PICK)).filter(|x| x.1.is_some()).unwrap_or_else(|| found(CATCH));
            // By where it stands now, Tab goes on as a click does.
            let now = self.placings(m, id).get(n).copied().flatten();
            if now.is_some_and(|p| order.contains(&p.to)) {
                for on in self.stands(m, id, &[], end) {
                    if let On::Line(r) = on
                        && !order.contains(&r)
                    {
                        order.push(r);
                    }
                }
            }
            return (order.into_iter().map(On::Line).collect(), nearest.map(On::Line));
        }
        let order = self.stands(m, id, &self.chains(m, id), end);
        let off = |on: &On| {
            let lines = self.measured(m, id, end, *on).into_iter().filter_map(|r| m.reference_line(&r).ok());
            lines.map(|(a, b)| (p - a).cross((b - a).unit()).abs()).fold(f64::MAX, f64::min)
        };
        let nearest = order.iter().map(|on| (off(on), *on)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, on)| on);
        (order, nearest)
    }
}

/// What is drawn.
impl BimApp {
    /// Selected straight wall `id`'s temporary dimensions.
    pub(super) fn wall_witnesses(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, id: Id, shown: (&Drawing, Place)) {
        self.witnesses_of(m, id);
        self.canvas.witnesses.grips.retain(|g| !rect.contains(g.at));
        let Some(b) = Board::new(ui, m, v, rect, id, shown) else { return };
        self.wall_lengths(ui, &b);
        self.wall_dimensions(ui, &b);
    }

    /// Its dimensions to its left and its right, square to it an eighth of its length from its middle: there whatever else is
    /// drawn there, not to move as the plan is zoomed.
    fn wall_dimensions(&mut self, ui: &mut Ui, b: &Board) {
        if self.canvas.witnesses.held.is_some_and(|h| matches!(h.of, End::Far(_))) {
            self.witness_marks(b);
        }
        let mut first: Option<P2> = None;
        let mut spots: Vec<Pos2> = Vec::new();
        for (n, p) in self.placings(b.m, b.id).into_iter().enumerate() {
            let Some(mut p) = p else { continue };
            let mut picked = self.canvas.witnesses.placings.get(n).is_some_and(Option::is_some);
            for end in [End::Own(n), End::Far(n)] {
                if let Some(on) = self.canvas.witnesses.over(end) {
                    (p, picked) = (put(p, end, on), true);
                }
            }
            let Some(at) = b.m.placed(b.id, &p) else { continue };
            let (from, to) = (b.screen(at.from), b.screen(at.from + at.toward * at.distance));
            // One too short to draw is left out, unless it was picked: its references may lie on each other, and a length typed
            // there takes them apart.
            if from.distance(to) < LEAST && !picked {
                continue;
            }
            // Both picked on one side of the wall: the second as far the other way from its middle.
            let aside = if first.is_some_and(|toward| toward.dot(at.toward) > 0.0) { -0.125 } else { 0.125 };
            let off = b.length * aside;
            // The grips are on their lines, all on one hand of the dimension; one that would lie on any other stands farther out.
            let mut clear = |q: Pos2| {
                let mut places = (0..6u8).map(|k| q - b.along * NEXT * f32::from(k));
                let at = places.find(|q| spots.iter().all(|s| s.distance(*q) >= NEXT - 1.0)).unwrap_or(q);
                spots.push(at);
                at
            };
            let own = clear(from + b.along * (off - BESIDE));
            let far = clear(to + b.along * (off - BESIDE));
            first = first.or(Some(at.toward));
            for (line, grip) in [(from, own), (to, far)] {
                b.p.line_segment([line + b.along * off, grip], Stroke::new(1.0, pal().accent));
            }
            let me = Reference::line(b.m.guid(b.id), p.own);
            self.wall_dimension(ui, b, n, &p, (from, to, off));
            for (k, (of, grip, r)) in [(End::Own(n), own, me), (End::Far(n), far, p.to)].into_iter().enumerate() {
                let on = On::Line(r);
                let label = tf("Witness line {}: {}", &[&(2 * n + k + 1).to_string(), &name(b.m, on)]);
                self.witness_grip(ui, b, Grip { at: grip, of, on }, &label);
            }
        }
    }

    /// What a far end being dragged is most often put on: the walls and the grids parallel to this one, marked over the plan.
    fn witness_marks(&self, b: &Board) {
        for (r, (from, to)) in b.m.placing_marks(b.id) {
            let wall = b.m.elements.id(r.id).and_then(|id| b.m.wall(id));
            // Faint, a wall's hatch to be read through it.
            let (width, shade) = wall.map_or((2.0, 0.35), |w| (b.px(b.m.thickness(w)).max(3.0), 0.12));
            b.p.line_segment([b.screen(from), b.screen(to)], Stroke::new(width, canvas_pal().accent.gamma_multiply(shade)));
        }
    }

    /// Its dimension `p`, to its left (0) or its right (1), drawn `off` along it from `from` to `to`. A length typed there moves
    /// the wall, never what it is measured to. One there is a permanent dimension of isn't said twice: that one's is typed.
    fn wall_dimension(&mut self, ui: &mut Ui, b: &Board, n: usize, p: &Placing, (from, to, off): (Pos2, Pos2, f32)) {
        let refs = [Reference::line(b.m.guid(b.id), p.own), p.to];
        let Some(at) = b.m.placed(b.id, p).filter(|_| self.permanent_between(b.m, &refs[0], &refs[1]).is_none()) else { return };
        let number = dimension_line(&b.p, from, to, b.along, off);
        // One with no room for its button between its grips has it farther out, the shorter the farther.
        let number = number + b.along * 18.0 * ((SHORT - from.distance(to)) / (SHORT - LEAST)).clamp(0.0, 1.0);
        // Where what it measures to doesn't run as far as the dimension, a fine line from its end.
        if let Ok((s, e)) = b.m.reference_line(&p.to) {
            let far = to + b.along * off;
            let foot = b.screen(s + (e - s) * geom::param_on_segment(b.mm(far), s, e));
            if foot.distance(far) > 1.0 {
                b.p.line_segment([foot, far], Stroke::new(0.5, pal().accent));
            }
        }
        let text = b.m.length(at.distance);
        let number = Rect::from_center_size(number, b.size(&text));
        if at.distance > TOL {
            let u = (b.wall.end - b.wall.start).unit();
            let room = b.m.dimension_room(at.toward, u, self.paper_scale(b.m));
            let along = b.m.clear_along(b.id, at.toward.dot(u.perp()) > 0.0, f64::from(off) / b.v.scale, room);
            let through = from + b.along * b.px(along);
            let label = tf("Make Dimension Permanent: {}", &[&text]);
            self.permanent_button(ui, b, number, &Permanent { left: false, label, refs: refs.to_vec(), through });
        }
        let Some(typed) = self.dimension_number(ui, number, (b.id, n + 1), &text) else { return };
        if let Some(length) = self.typed_distance(b.m, typed, |x| x >= 0.0) {
            let by = at.toward * (at.distance - length);
            // What it was typed for stays what is measured, whatever is nearest where the wall comes to.
            if by.length() <= 1e-6 || self.run("move", json!({"ids": [b.id], "by": point(by)})).is_some() {
                self.keep(n, *p);
            }
        }
    }

    /// Its length on each side.
    fn wall_lengths(&mut self, ui: &mut Ui, b: &Board) {
        let mut line = 0;
        for chain in self.chains(b.m, b.id) {
            let Some(run) = self.wall_run(b, chain) else { continue };
            self.run_stretches(ui, b, &run);
            if run.broken() {
                self.run_whole(ui, b, &run);
            }
            self.run_grips(ui, b, &run, &mut line);
        }
    }

    /// Where `chain` is drawn: on its side, or when it says the same on both, on the one away from the middle of the view, which
    /// is outside for an outside wall. One that is typed goes to the wall's other side from a permanent dimension of it.
    fn wall_run(&mut self, b: &Board, chain: Chain) -> Option<Run> {
        let at = b.m.chain_stations(b.id, &chain)?;
        let (first, last) = (at.first()?, at.last()?);
        let (a, z) = (b.screen(first.on), b.screen(last.on));
        let mut n = if chain.left { b.left } else { -b.left };
        if chain.both {
            let middle = a + (z - a) / 2.0 - b.rect.center();
            let inward = (middle + n).length() < (middle - n).length();
            if *self.canvas.witnesses.turned.get_or_insert(inward) {
                n = -n;
            }
        }
        // Its own length moves an end of its own, and a wall joined there square to it; not the side of one that runs past.
        let moves = |(i, end): (usize, &Closing)| end.at.point.is_some() || walls::joined_perpendicular(b.m, b.id, i == 1).is_some();
        let typed = at.len() == 2 && chain.ends.iter().enumerate().all(moves);
        if typed && self.permanent_between(b.m, &first.at, &last.at).is_some_and(|q| (b.screen(q) - a).dot(n) > 0.0) {
            n = -n;
        }
        let face = b.px(b.m.thickness(b.wall) / 2.0);
        let u = (b.wall.end - b.wall.start).unit();
        let out = if n.dot(b.left) > 0.0 { u.perp() } else { u.perp() * -1.0 };
        let (behind, ahead) = b.m.dimension_room(u, out, self.paper_scale(b.m));
        let (behind, ahead) = (b.px(behind), b.px(ahead));
        // Made permanent, its numbers stand clear of the wall, whichever side of the line they are on.
        let clear = face + OUT.max(behind);
        Some(Run { chain, at, n, off: face + OUT, clear, whole: clear + WHOLE.max(behind + ahead), typed })
    }

    /// The stretches of `run`, each with its number at its middle and its button. One a permanent dimension says isn't said
    /// again, but where it is typed.
    fn run_stretches(&mut self, ui: &mut Ui, b: &Board, run: &Run) {
        let left = run.chain.left;
        let long = |k: usize| Some(b.screen(run.at.get(k)?.on).distance(b.screen(run.at.get(k + 1)?.on)));
        let short = |k: usize| long(k).is_some_and(|px| px < LEAST);
        for (k, (from, to)) in run.at.iter().zip(run.at.iter().skip(1)).enumerate() {
            if !run.typed && self.permanent_between(b.m, &from.at, &to.at).is_some() {
                continue;
            }
            let (pa, pb) = (b.screen(from.on), b.screen(to.on));
            let mut number = dimension_line(&b.p, pa, pb, run.n, run.off);
            let length = from.on.dist(to.on);
            let text = b.m.length(length);
            let size = b.size(&text);
            // A wall's thickness has no room for its number between its faces: it is always said farther out, clear of its
            // neighbours'. Where these are too short to be said, from afar, it isn't either: they would lie on each other.
            let thick = run.thick(from, to);
            if run.broken() && if thick { k > 0 && short(k - 1) || short(k + 1) } else { short(k) } {
                continue;
            }
            if thick {
                number += run.n * extent(size, run.n);
            }
            let number = Rect::from_center_size(number, size);
            let label = if run.broken() { tf("Make Dimension Permanent: {}", &[&text]) } else { t("Make Dimension Permanent").to_string() };
            let refs = vec![from.at, to.at];
            if !run.typed {
                self.length_text(ui, b, number, &text, (left, &refs));
            }
            self.permanent_button(ui, b, number, &Permanent { left, label, refs, through: pa + run.n * run.clear });
            // Each side's own: the two may both be typed.
            let key = if run.chain.left { 0 } else { 3 };
            if run.typed
                && let Some(typed) = self.dimension_number(ui, number, (b.id, key), &text)
                && let Some(new) = self.typed_distance(b.m, typed, |x| x > 0.0)
            {
                // The wall's own length is the one shown and what lies past the faces it is shown between.
                self.run("wall_length", json!({"id": b.id, "value": Axis::of(b.wall).length() + new - length}));
            }
        }
    }

    /// The whole of broken `run`, past it and past the numbers of the walls between, said at its middle whatever is there. With
    /// the pointer on it, a button that makes it permanent and one that makes the broken one so, as one dimension. It goes once
    /// both are.
    fn run_whole(&mut self, ui: &mut Ui, b: &Board, run: &Run) {
        let (Some(first), Some(last)) = (run.at.first(), run.at.last()) else { return };
        let stretches = || run.at.iter().zip(run.at.iter().skip(1));
        let said = |from: &Station, to: &Station| self.permanent_between(b.m, &from.at, &to.at).is_some();
        if said(first, last) && stretches().all(|(from, to)| said(from, to)) {
            return;
        }
        let (pa, pb) = (b.screen(first.on), b.screen(last.on));
        let text = b.m.length(first.on.dist(last.on));
        let size = b.size(&text);
        let thick = stretches().filter(|(from, to)| run.thick(from, to));
        let numbers = thick.map(|(from, to)| extent(b.size(&b.m.length(from.on.dist(to.on))), run.n)).fold(0.0, f32::max) * 1.5;
        let out = run.off + WHOLE.max(numbers + 15.0).max(numbers + extent(size, run.n) / 2.0 + 4.0);
        let number = Rect::from_center_size(dimension_line(&b.p, pa, pb, run.n, out), size);
        let ends = vec![first.at, last.at];
        let left = run.chain.left;
        self.length_text(ui, b, number, &text, (left, &ends));
        let row = number.center() + vec2(0.0, size.y / 2.0 + 10.0);
        let one = Permanent { left, label: tf("Make Dimension Permanent: {}", &[&text]), refs: ends, through: pa + run.n * run.whole };
        let all = Permanent {
            left,
            label: t("Make All Its Dimensions Permanent").to_string(),
            refs: run.at.iter().map(|s| s.at).collect(),
            through: pa + run.n * run.clear,
        };
        let by = number.union(Rect::from_center_size(row, vec2(48.0, 16.0))).expand(2.0);
        let seen = b.pointer.is_some_and(|q| by.contains(q)) && !self.canvas.witnesses.held();
        for (dx, ticks, make) in [(-13.0, &[0.0, 1.0][..], one), (13.0, &[0.0, 0.45, 0.6, 1.0][..], all)] {
            let icon = Rect::from_center_size(row + vec2(dx, 0.0), vec2(22.0, 16.0));
            self.permanent_icon_button(ui, b, icon, if seen { ticks } else { &[] }, &make);
        }
    }

    /// The grips of `run`: one at each end that is another wall's, and one for each wall between, seen while the pointer is by it.
    /// They are counted on from `line`.
    fn run_grips(&mut self, ui: &mut Ui, b: &Board, run: &Run, line: &mut usize) {
        let left = run.chain.left;
        let [start, end] = &run.chain.ends;
        let closing = |n: usize, x: &Closing| (Part::End(n), End::Closing(left, n), On::Line(x.at));
        let between = |(i, x): (usize, &Between)| (Part::Between(i), End::Between(left, x.wall), On::Both(x.stop));
        let ends = [closing(0, start)].into_iter().chain(run.chain.between.iter().enumerate().map(between)).chain([closing(1, end)]);
        for (part, of, on) in ends {
            // The wall's own end has nowhere to go.
            if matches!(on, On::Line(r) if r.point.is_some()) {
                continue;
            }
            *line += 1;
            let of_part = |s: &Station| s.part == part;
            let (Some(i), Some(j)) = (run.at.iter().position(of_part), run.at.iter().rposition(of_part)) else { continue };
            let (Some(from), Some(to)) = (run.at.get(i), run.at.get(j)) else { continue };
            let (pa, pb) = (b.screen(from.on), b.screen(to.on));
            let at = pa + (pb - pa) / 2.0 + run.n * self.grip_out(b, run, i, j);
            let shown = matches!(part, Part::End(_))
                || b.by((pa, pb), run.n, NEAR, 0.0..=run.off + 60.0)
                || self.canvas.witnesses.held.is_some_and(|h| h.of == of);
            if shown {
                let label = tf("Length witness line {}: {}", &[&line.to_string(), &name(b.m, on)]);
                self.witness_grip(ui, b, Grip { at, of, on }, &label);
            }
        }
    }

    /// How far from the wall's middle the grip of stations `i` to `j` of `run` stands: by its line, or by a stretch there made
    /// permanent, on that one's line, clear of its numbers.
    fn grip_out(&self, b: &Board, run: &Run, i: usize, j: usize) -> f32 {
        let permanent = |k: usize| {
            let (from, to) = (run.at.get(k)?, run.at.get(k + 1)?);
            let q = self.permanent_between(b.m, &from.at, &to.at)?;
            Some((b.screen(q) - b.screen(from.on)).dot(run.n)).filter(|out| *out > 0.0)
        };
        let beside = if run.typed { None } else { (i.saturating_sub(1)..=j).find_map(permanent) };
        beside.unwrap_or(run.off - BESIDE)
    }

    /// The scale a dimension put in this plan is drawn at.
    fn paper_scale(&self, m: &Model) -> f64 {
        self.plan_key().map_or_else(|| m.units.default_scale(), |key| bimcraft_core::graphics::scale_of(m, key))
    }

    /// A point of the permanent dimension this plan shows from `a` to `b`.
    fn permanent_between(&self, m: &Model, a: &Reference, b: &Reference) -> Option<P2> {
        m.dimension_between(self.plan_key()?, matches!(self.sheet, Sheet::Ceiling(_)), a, b)
    }

    /// What was typed for a dimension, as a length that is `fit` for it; else the status bar says it isn't one.
    fn typed_distance(&mut self, m: &Model, typed: Option<String>, fit: impl Fn(f64) -> bool) -> Option<f64> {
        let typed = typed?;
        let length = m.units.parse(&typed).filter(|x| fit(*x));
        if length.is_none() {
            self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() };
        }
        length
    }

    /// A length on the wall's left side or not, between `refs`, that is shown, not typed.
    fn length_text(&mut self, ui: &Ui, b: &Board, at: Rect, text: &str, (left, refs): (bool, &[Reference])) {
        let r = ui.interact(at, ui.scope_id().with(("temporary length", b.id, left, format!("{refs:?}"))), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, tf("Temporary dimension {}", &[text])));
        b.p.rect_filled(at, 2.0, pal().surface);
        b.p.text(at.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), pal().accent);
        if r.contains_pointer() {
            self.over_dimension_control = true;
        }
    }

    /// The button under a temporary dimension's `number`, seen while the pointer is by it.
    fn permanent_button(&mut self, ui: &Ui, b: &Board, number: Rect, make: &Permanent) {
        let icon = Rect::from_center_size(number.center() + vec2(0.0, number.height() / 2.0 + 10.0), vec2(22.0, 16.0));
        let by = b.pointer.is_some_and(|q| number.union(icon).expand(2.0).contains(q));
        let ticks: &[f32] = if by && !self.canvas.witnesses.held() { &[0.0, 1.0] } else { &[] };
        self.permanent_icon_button(ui, b, icon, ticks, make);
    }

    /// A button that makes `make` a permanent dimension, locked at nothing. With no `ticks` to draw it stands there unseen.
    fn permanent_icon_button(&mut self, ui: &Ui, b: &Board, icon: Rect, ticks: &[f32], make: &Permanent) {
        // By all it measures: two that say the same number may start from the same line.
        let key = ("permanent dimension", b.id, make.left, &make.label, format!("{:?}", make.refs));
        let r = ui.interact(icon, ui.scope_id().with(key), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &make.label));
        if r.hovered() {
            self.over_dimension_control = true;
        }
        if !ticks.is_empty() {
            permanent_icon(&b.p, icon, ticks, if r.hovered() { pal().hover } else { pal().accent_ink });
        }
        if r.on_hover_text(&make.label).clicked() {
            self.run("dimension", json!({"refs": make.refs, "at": point(b.mm(make.through))}));
        }
    }

    /// Grip `g`, called `label`: under the pointer or dragged, the lines it is on, or would go to, are marked and named.
    fn witness_grip(&mut self, ui: &mut Ui, b: &Board, g: Grip, label: &str) {
        let key = ("witness line", b.id, format!("{:?}", g.of));
        // Gone on from under the pointer that rests where it clicked it, it is still taken there, and no other is.
        let stay = self.canvas.witnesses.stay.filter(|s| b.screen(s.on).distance(s.at) <= 1.0);
        self.canvas.witnesses.stay = stay;
        let (at, sense) = match stay {
            Some(s) if s.of == g.of => (s.at, Sense::click()),
            Some(_) => (g.at, Sense::hover()),
            None => (g.at, Sense::click()),
        };
        let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(12.0)), ui.scope_id().with(key), sense);
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let w = &self.canvas.witnesses;
        let held = w.held.is_some_and(|h| h.of == g.of);
        let step = w.stepped(g.of).filter(|_| !held);
        let lit = if w.held() { w.over(g.of).is_some() } else { hit.hovered() && stay.is_none_or(|s| s.of == g.of) };
        if lit || held {
            self.over_dimension_control = true;
        }
        if lit {
            let on = step.unwrap_or(g.on);
            // Two lines in one place go by the name Prefer gives.
            let called = match on {
                On::Line(r) => On::Line(b.m.as_preferred(r, self.dim_prefer)),
                on => on,
            };
            // The drawing's own line, lit; a thin one where none is drawn, as down a wall's middle.
            for r in self.measured(b.m, b.id, g.of, on) {
                if !light(&b.p, b.m, None, b.shown.1, b.shown.0, &r, self.thin, canvas_pal().hover)
                    && let Ok((from, to)) = b.m.reference_line(&r)
                {
                    b.p.line_segment([b.screen(from), b.screen(to)], Stroke::new(2.0, canvas_pal().hover));
                }
            }
            let at = if held { ui.input(|i| i.pointer.latest_pos()).unwrap_or(g.at) } else { g.at };
            tag(&b.p, at + vec2(14.0, -14.0), Align2::LEFT_BOTTOM, name(b.m, called));
        }
        // Hollow on the drawing's own ground, so it reads as a thing to take and not as a tick; filled and larger under the pointer.
        let ink = canvas_pal();
        let (size, fill, edge) = if lit { (6.0, ink.accent, ink.surface) } else { (4.0, ink.surface, ink.accent) };
        b.p.circle(g.at, size, fill, Stroke::new(1.8, edge));
        // Dragged in the open, it goes with the pointer, its line with it, and the one where it stands stays to come back to.
        if held {
            ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if held
            && !lit
            && let Some(q) = ui.input(|i| i.pointer.latest_pos())
        {
            let line = [q - b.along * 60.0, q + b.along * 60.0];
            b.p.extend(Shape::dashed_line(&line, Stroke::new(1.5, ink.accent), 6.0, 4.0));
            b.p.circle(q, 6.0, ink.accent, Stroke::new(1.8, ink.surface));
        }
        // A click takes what Tab shows, else goes on to the next.
        let pointed = hit.contains_pointer();
        if hit.on_hover_cursor(egui::CursorIcon::Grab).clicked()
            && let Some(on) = step.or_else(|| self.after(b.m, b.id, g.of, g.on))
        {
            self.canvas.witnesses.step = None;
            self.canvas.witnesses.stay = b.pointer.filter(|_| pointed).map(|q| Stay { of: g.of, at: q, on: b.mm(q) });
            self.pick(b.m, b.id, g.of, on);
        }
        self.canvas.witnesses.grips.push(g);
    }
}
