//! Pick Edges in the family document: a Sweep's or a Swept Blend's path taken from edges of the family's other forms
//! (`sweep.path`, `family::route`), which it then follows as they change size, over any faces, in place of lines drawn on one
//! plane. It is a mode inside the sweep's own, as Sketch Path is, with its own Finish and Cancel. The edge under the pointer is
//! lit, `Tab` takes the whole edge of one of its faces, then of the other; a click adds what is lit, or lets it go. Reference
//! lines are picked the same way, so a path may be laid out over several planes with them. Other Face
//! stands the profile on the other of the first edge's two faces. The edges and the path are worked out once for each change of
//! the draft and kept: a moved pointer and a turned camera only read them.
use super::sketch::{FormSketch, Part};
use super::*;
use crate::icons::Icon;
use crate::ribbon;
use bimcraft_core::family::faces::FormFace;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::route::{Along, Edge, EdgeRef, PathLeg, Route, loop_of, turned_ref};
use bimcraft_core::family::{Frame, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use egui::Pos2;

/// How near the pointer an edge is taken, in points.
const REACH: f32 = 8.0;

/// How much farther than the nearest an edge may be, in points, and be taken for being in front of it.
const LEVEL: f64 = 1.5;

/// An edge as a leg names it, and where it runs.
type Named = (EdgeRef, Edge);

/// What there is to pick: the forms' edges, and the reference lines, each where it runs.
#[derive(Default)]
struct Offered {
    edges: Vec<Named>,
    lines: Vec<(Guid, [[f64; 3]; 2])>,
}

impl Offered {
    /// What is at place `i`, edges first, as a leg follows it.
    fn at(&self, i: usize) -> Option<Along> {
        match self.edges.get(i) {
            Some((r, _)) => Some(Along::Edge(r.clone())),
            None => self.lines.get(i - self.edges.len()).map(|l| Along::Line(l.0)),
        }
    }

    /// The edge `r` names, whichever way round.
    fn named(&self, r: &EdgeRef) -> Option<&Named> {
        self.edges.iter().find(|e| e.0 == *r || turned_ref(&e.0, &e.1).0 == *r)
    }

    /// Where `leg` runs, and whether it closes.
    fn run(&self, leg: &Along) -> Option<(&[[f64; 3]], bool)> {
        match leg {
            Along::Edge(r) => self.named(r).map(|(_, e)| (e.points.as_slice(), e.closed)),
            Along::Line(g) => self.lines.iter().find(|l| l.0 == *g).map(|l| (l.1.as_slice(), false)),
            Along::Drawn { .. } => None,
        }
    }

    /// All of it, in the order of its places.
    fn runs(&self) -> impl Iterator<Item = (&[[f64; 3]], bool)> {
        self.edges.iter().map(|(_, e)| (e.points.as_slice(), e.closed)).chain(self.lines.iter().map(|l| (l.1.as_slice(), false)))
    }
}

/// Where a point of the model shows, and how near the eye it is, larger nearer.
pub(crate) type Shown<'a> = &'a dyn Fn([f64; 3]) -> Option<(Pos2, f64)>;

/// The path of the sweep being made, where it follows edges.
#[derive(Default)]
pub(crate) struct Follow {
    pub(crate) legs: Vec<PathLeg>,
    /// Which face of the first leg's edge the profile stands on.
    pub(crate) on_face: Option<FormFace>,
    /// Pick Edges is open.
    pub(crate) picking: bool,
    /// What is under the pointer, and how many times Tab was pressed over it.
    over: Option<(Along, usize)>,
    /// What there is to pick, and what it was worked out for.
    offered: Option<(u64, Offered)>,
    /// The path its legs make, or why they make none, and what it was worked out for.
    route: Option<(u64, Result<Route, String>)>,
    /// How many times either was worked out.
    #[cfg(test)]
    worked: usize,
}

impl Follow {
    /// Whether the path is edges rather than lines drawn.
    pub(crate) fn follows(&self) -> bool {
        !self.legs.is_empty()
    }

    /// The edges let go, for a path drawn in their place.
    pub(crate) fn let_go(&mut self) {
        self.legs.clear();
        self.on_face = None;
        self.route = None;
    }

    /// The path, where its legs make one.
    pub(crate) fn route(&self) -> Option<&Route> {
        self.route.as_ref()?.1.as_ref().ok()
    }

    /// Why it can't be swept along, if it can't.
    pub(crate) fn problem(&self) -> Option<String> {
        if !self.follows() {
            return Some(t("pick at least one edge.").to_string());
        }
        self.route.as_ref()?.1.as_ref().err().cloned()
    }

    /// The plane its profile is drawn on, a Swept Blend's second with `end`.
    pub(crate) fn frame(&self, kind: FormKind, end: bool) -> Option<Frame> {
        self.route()?.frames(kind).into_iter().nth(usize::from(end))
    }

    #[cfg(test)]
    pub(crate) fn worked(&self) -> usize {
        self.worked
    }

    fn offered(&self) -> Option<&Offered> {
        self.offered.as_ref().map(|o| &o.1)
    }

    /// Whether Other Face has a face to change: the first leg runs along an edge.
    fn on_an_edge(&self) -> bool {
        matches!(self.legs.first(), Some(PathLeg { along: Along::Edge(_), .. }))
    }

    /// Whether the profile leans off the faces further along, and standing it on the first edge's other face would lay it flat.
    pub(super) fn cured(&self) -> bool {
        self.route().is_some_and(Route::other_face_lies_flat)
    }

    /// The Options Bar of a sweep: how many edges its path follows, and how far the profile leans off them.
    pub(super) fn options(&self, ui: &mut Ui) {
        if !self.follows() {
            return;
        }
        ui.label(tf("Edges: {}", &[&self.legs.len().to_string()]));
        let leans = self.route().map(Route::leans).unwrap_or_default();
        if let Some((_, turn)) = leans.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
            ui.separator();
            let tip = t(
                "The path leaves its first plane, so further on the profile stands turned off the faces that meet there. It is carried from the first edge picked, without twisting.",
            );
            ui.label(tf("Profile turned up to {}°", &[&format!("{turn:.0}")])).on_hover_text(tip);
        }
    }

    /// Which leg follows `what`, whichever way round it names an edge's faces.
    fn leg_of(&self, what: &Along) -> Option<usize> {
        let other = match what {
            Along::Edge(r) => self.offered()?.named(r).map(|(r, e)| [r.clone(), turned_ref(r, e).0]),
            _ => None,
        };
        let same = |l: &PathLeg| match (&l.along, &other) {
            (Along::Edge(e), Some(ways)) => ways.contains(e),
            (along, _) => along == what,
        };
        self.legs.iter().position(same)
    }

    /// What a click takes with the pointer over `what` after `tabs` presses of Tab: it alone, or for an edge the whole edge of
    /// its first face, or of its other one.
    fn taken(&self, what: &Along, tabs: usize) -> Vec<Along> {
        let mut ways = vec![vec![what.clone()]];
        if let (Along::Edge(r), Some(o)) = (what, self.offered())
            && let Some((r, e)) = o.named(r)
        {
            for start in [r.clone(), turned_ref(r, e).0] {
                let round = loop_of(&o.edges, &start);
                if round.len() > 1 {
                    ways.push(round.into_iter().map(Along::Edge).collect());
                }
            }
        }
        let n = ways.len();
        ways.swap_remove(tabs % n)
    }

    /// Whether the path runs the other way along a leg than `was`, the legs' ids and the path before, had it.
    fn turned_from(&self, was: &(Vec<Guid>, Route)) -> bool {
        let Some(now) = self.route() else { return false };
        let way = |r: &Route, leg: usize| {
            let i = r.legs.iter().position(|l| *l == leg)?;
            let (a, b) = (r.points.get(i)?, r.points.get((i + 1) % r.points.len())?);
            Some([b[0] - a[0], b[1] - a[1], b[2] - a[2]])
        };
        let both = self.legs.iter().enumerate().find_map(|(k, l)| Some((k, was.0.iter().position(|g| *g == l.guid)?)));
        both.and_then(|(k, old)| Some((way(now, k)?, way(&was.1, old)?)))
            .is_some_and(|(a, b)| a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < 0.0)
    }

    /// How nearly the profile stands on path `now` as on `was`, the legs' ids and the path before, along the first leg both have:
    /// 2 where just so, less the more it is turned.
    fn stands_as(&self, now: &Route, was: &(Vec<Guid>, Route)) -> Option<f64> {
        let (k, old) = self.legs.iter().enumerate().find_map(|(k, l)| Some((k, was.0.iter().position(|g| *g == l.guid)?)))?;
        let (a, b) = (now.stands_on(k)?, was.1.stands_on(old)?);
        Some(a.iter().flatten().zip(b.iter().flatten()).map(|(x, y)| x * y).sum())
    }

    /// `picks` added to the path, or let go where it follows them all already.
    fn click(&mut self, picks: Vec<Along>) {
        let first = self.legs.first().map(|l| l.guid);
        let places: Vec<Option<usize>> = picks.iter().map(|p| self.leg_of(p)).collect();
        if places.iter().all(Option::is_some) {
            let gone: std::collections::BTreeSet<usize> = places.into_iter().flatten().collect();
            let mut i = 0;
            self.legs.retain(|_| {
                i += 1;
                !gone.contains(&(i - 1))
            });
        } else {
            let new = picks.into_iter().zip(places).filter(|(_, at)| at.is_none()).map(|(p, _)| p);
            self.legs.extend(new.map(|p| PathLeg { guid: Guid::new(), ..PathLeg::new(p) }));
        }
        // Another edge first: the profile stands on the face that is named first.
        if self.legs.first().map(|l| l.guid) != first {
            self.on_face = match self.legs.first().map(|l| &l.along) {
                Some(Along::Edge(e)) => Some(e.between[0].clone()),
                _ => None,
            };
        }
    }
}

/// The place of what is nearest `at` within reach; of those about as near, the one in front.
fn under(offered: &Offered, at: Pos2, shown: Shown) -> Option<usize> {
    let p = P2(f64::from(at.x), f64::from(at.y));
    let mut found: Vec<(f64, f64, usize)> = Vec::new();
    for (i, (points, closed)) in offered.runs().enumerate() {
        let on: Vec<Option<(P2, f64)>> =
            points.iter().map(|q| shown(*q).map(|(s, near)| (P2(f64::from(s.x), f64::from(s.y)), near))).collect();
        let n = on.len();
        let segments = if closed { n } else { n.saturating_sub(1) };
        let nearest = (0..segments)
            .filter_map(|k| {
                let ((a, za), (b, zb)) = (on[k]?, on[(k + 1) % n]?);
                let (d, len) = (b - a, a.dist(b));
                let along = if len > 1e-9 { (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
                Some((p.dist(a + d * along), za + (zb - za) * along))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, near)) = nearest.filter(|(d, _)| *d <= f64::from(REACH)) {
            found.push((d, near, i));
        }
    }
    let least = found.iter().map(|f| f.0).min_by(f64::total_cmp)?;
    found.into_iter().filter(|f| f.0 <= least + LEVEL).max_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.2)
}

/// `points` drawn as a line where they show, round to the first with `closed`.
fn draw(painter: &egui::Painter, points: &[[f64; 3]], closed: bool, shown: Shown, stroke: Stroke) {
    let round = points.first().filter(|_| closed);
    let line: Vec<Pos2> = points.iter().chain(round).filter_map(|p| shown(*p)).map(|(at, _)| at).collect();
    painter.add(egui::Shape::line(line, stroke));
}

impl FamilyEditor {
    /// Whether the sweep being made follows edges.
    pub(crate) fn follows_edges(&self) -> bool {
        self.sketch.as_ref().is_some_and(|s| s.kind.swept() && s.follow.follows())
    }

    /// Pick Edges: its mode opened, in {3D}, where every face shows. A path drawn before stays until an edge is picked.
    pub(crate) fn pick_edges(&mut self) {
        let Some(s) = self.sketch.as_ref().filter(|s| s.parent()) else { return };
        let had = (s.follow.legs.clone(), s.follow.on_face.clone());
        self.open_part(Part::Main, false);
        if let Some(s) = self.sketch.as_mut() {
            s.set_tool(None, false);
            (s.follow.legs, s.follow.on_face) = had;
            (s.follow.picking, s.follow.over) = (true, None);
        }
        self.views.show(None);
        self.refresh_path();
    }

    /// The edges to pick and the path they make worked out again, where the draft or the picks changed.
    pub(super) fn refresh_path(&mut self) {
        let Some(s) = self.sketch.as_ref().filter(|s| s.kind.swept() && (s.follow.picking || s.follow.follows())) else { return };
        let values = self.values();
        let family = self.family();
        let mut h = DefaultHasher::new();
        family.as_ref().ok().map(|f| serde_json::to_string(f).unwrap_or_default()).hash(&mut h);
        format!("{values:?}").hash(&mut h);
        let draft = h.finish();
        format!("{:?}{:?}{:?}", s.host, s.follow.legs, s.follow.on_face).hash(&mut h);
        let path = h.finish();
        let offered = s.follow.offered.as_ref().is_none_or(|e| e.0 != draft).then(|| {
            let Ok(f) = family.as_ref() else { return (draft, Offered::default()) };
            let up = [0.0, 0.0, 1.0];
            let lines = f.flexed(&values).map(|f| f.lines.iter().map(|l| (l.guid, [l.start, l.end])).collect()).unwrap_or_default();
            (draft, Offered { edges: f.followable(&values, s.index, up), lines })
        });
        let route = s.follow.route.as_ref().is_none_or(|r| r.0 != path).then(|| (path, self.route_picked(&values)));
        if let Some(s) = self.sketch.as_mut() {
            #[cfg(test)]
            {
                s.follow.worked += usize::from(offered.is_some()) + usize::from(route.is_some());
            }
            s.follow.offered = offered.or(s.follow.offered.take());
            s.follow.route = route.or(s.follow.route.take());
        }
    }

    fn route_picked(&self, values: &BTreeMap<String, Val>) -> Result<Route, String> {
        let (index, form, _) = self.sketched_form_with(&[])?;
        let guid = form.guid;
        let f = self.family_with_form(index, form)?;
        let i = f.forms.iter().position(|x| x.guid == guid).unwrap_or_default();
        f.followed_path(i, values)
    }

    /// The profile left standing as it did on `was`, the legs' ids and the path before a click, where its first edge was let go and
    /// another sets how it stands: on whichever of that edge's faces turns it least, and a Swept Blend's two at their ends.
    fn keep_standing(&mut self, was: &(Vec<Guid>, Route)) {
        let Some(s) = self.sketch.as_ref() else { return };
        let first = s.follow.legs.first();
        if first.map(|l| l.guid) != was.0.first().copied()
            && let Some(Along::Edge(e)) = first.map(|l| l.along.clone())
        {
            let values = self.values();
            let mut best: Option<(f64, FormFace)> = None;
            for face in e.between {
                if let Some(s) = self.sketch.as_mut() {
                    s.follow.on_face = Some(face.clone());
                }
                let as_before = self.sketch.as_ref().zip(self.route_picked(&values).ok()).and_then(|(s, r)| s.follow.stands_as(&r, was));
                if let Some(like) = as_before.filter(|x| best.as_ref().is_none_or(|b| *x > b.0)) {
                    best = Some((like, face));
                }
            }
            if let Some(s) = self.sketch.as_mut() {
                s.follow.on_face = best.map(|b| b.1).or_else(|| match s.follow.legs.first().map(|l| &l.along) {
                    Some(Along::Edge(e)) => Some(e.between[0].clone()),
                    _ => None,
                });
            }
            self.refresh_path();
        }
        if let Some(s) = self.sketch.as_mut()
            && s.follow.turned_from(was)
        {
            s.swap_ends();
        }
    }

    /// Other Face: the profile stood on the other of the two faces that meet along the first edge. The path runs the other way
    /// round then, so a Swept Blend's two profiles change places to stay at the ends they were at.
    pub(crate) fn other_face(&mut self) {
        let Some(s) = self.sketch.as_mut() else { return };
        let Some(Along::Edge(e)) = s.follow.legs.first().map(|l| &l.along) else { return };
        let [a, b] = &e.between;
        s.follow.on_face = Some(if s.follow.on_face.as_ref() == Some(b) { a.clone() } else { b.clone() });
        s.swap_ends();
        self.refresh_path();
    }

    /// The path's edges in a view, `shown` putting the model's points on screen; and, with Pick Edges open, the one under the
    /// pointer, Tab's and the click's, and the profile where it will stand. True there: nothing else of the sketch is drawn or
    /// taken.
    pub(super) fn path_edges_in_view(&mut self, response: &egui::Response, painter: &egui::Painter, shown: Shown) -> bool {
        self.refresh_path();
        let Some(s) = self.sketch.as_mut().filter(|s| s.kind.swept()) else { return false };
        let look = crate::style::canvas_pal();
        let picking = s.follow.picking;
        if picking {
            // The reference lines there are to pick, which {3D} shows none of itself.
            for (_, ends) in s.follow.offered().iter().flat_map(|o| &o.lines) {
                draw(painter, ends, false, shown, Stroke::new(1.5, super::sketch::REFERENCE));
            }
            let tab = response.ctx.input(|i| i.key_pressed(egui::Key::Tab));
            let over = response.hover_pos().zip(s.follow.offered()).and_then(|(at, o)| o.at(under(o, at, shown)?));
            let was = s.follow.over.take();
            let taken = over.map(|what| {
                let tabs = was.filter(|(w, _)| *w == what).map_or(0, |(_, n)| n) + usize::from(tab);
                let taken = s.follow.taken(&what, tabs);
                s.follow.over = Some((what, tabs));
                taken
            });
            for (points, closed) in taken.iter().flatten().filter_map(|p| s.follow.offered()?.run(p)) {
                draw(painter, points, closed, shown, Stroke::new(5.0, look.hover));
            }
            if let Some(taken) = taken.filter(|_| response.clicked()) {
                let was = s.follow.route().map(|r| (s.follow.legs.iter().map(|l| l.guid).collect(), r.clone()));
                s.take_edges(taken);
                self.refresh_path();
                if let Some(was) = was {
                    self.keep_standing(&was);
                }
            }
            if let Some(s) = self.sketch.as_mut() {
                s.track();
            }
            self.refresh_path();
        }
        let Some(s) = self.sketch.as_ref() else { return picking };
        let stroke = Stroke::new(3.0, look.accent);
        match s.follow.route() {
            Some(r) => draw(painter, &r.points, r.closed, shown, stroke),
            // Not one chain yet: each leg where it is.
            None => {
                for (points, closed) in s.follow.legs.iter().filter_map(|l| s.follow.offered()?.run(&l.along)) {
                    draw(painter, points, closed, shown, stroke);
                }
            }
        }
        if picking {
            self.profiles_on(painter, shown);
        }
        picking
    }

    /// The profiles of the sweep being made, on their planes: the families' picked, or a mark where one is to be drawn.
    fn profiles_on(&mut self, painter: &egui::Painter, shown: Shown) {
        if !self.follows_edges() {
            return;
        }
        for (f, lines) in self.other_parts() {
            for line in lines {
                let points: Vec<[f64; 3]> = line.iter().map(|q| f.point(*q, 0.0)).collect();
                draw(painter, &points, false, shown, Stroke::new(1.5, super::sketch::GHOST));
            }
        }
        let picked = self.picked_outlines();
        for (f, shape) in self.profile_planes().into_iter().zip(&picked) {
            let at = |q: P2| shown(f.point(q, 0.0)).map(|(p, _)| p);
            let scale = at(P2(0.0, 0.0)).zip(at(P2(100.0, 0.0))).map_or(0.1, |(a, b)| f64::from(a.distance(b)) / 100.0);
            match shape {
                Some(shape) => super::sketch::paint_picked(painter, &at, shape),
                None => super::sketch::mark_profile_plane(painter, &at, scale),
            }
        }
    }

    /// Why the forms and reference lines `gone` can't be deleted together, if a sweep that stays follows one of them.
    pub(super) fn followed_refusal(&self, gone: &[Guid]) -> Option<String> {
        let follows = |f: &FormText| !gone.contains(&f.original.guid) && f.original.follows().any(|g| gone.contains(&g));
        let i = self.forms.iter().position(follows)?;
        Some(tf(
            "Form {}'s path follows what is picked: delete it too, or give it another path first. To hide the form it follows, turn its Visible off.",
            &[&(i + 1).to_string()],
        ))
    }
}

impl FormSketch {
    /// A Swept Blend's two profiles in each other's place, its path running the other way round.
    fn swap_ends(&mut self) {
        if self.kind == FormKind::SweptBlend {
            self.profiles.swap(0, 1);
            self.outlines.swap(0, 1);
            self.parts.swap(Part::Profile as usize, Part::End as usize);
        }
    }

    /// A click on `picks`: the path follows them, in place of any lines drawn for it.
    fn take_edges(&mut self, picks: Vec<Along>) {
        self.follow.click(picks);
        if self.follow.follows() && self.part == Part::Main && !self.sketch.lines.is_empty() {
            self.sketch.lines.clear();
            self.sketch.changed();
        }
    }
}

impl BimApp {
    /// The Path panel of a sweep: Other Face, there from the start and greyed until the path runs along an edge.
    pub(super) fn path_edges_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let on = ed.sketch.as_ref().is_some_and(|s| s.follow.on_an_edge());
        let mut other = false;
        ribbon::panel(ui, msg!("Path"), |ui| {
            let tip = msg!("Other Face: stand the profile on the other face that meets along the first edge picked");
            ui.add_enabled_ui(on, |ui| {
                other = crate::big_button(ui, Icon::OtherFace, msg!("Other Face"), false, tip)
                    .on_disabled_hover_text(t("Other Face: for a path that starts along a form's edge. Pick Edges first."))
                    .clicked();
            });
        });
        if other {
            ed.other_face();
        }
    }
}
