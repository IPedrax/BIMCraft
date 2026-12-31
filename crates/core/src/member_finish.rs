//! Finish layers on a structural column's and a beam's sides, by project phase
//! ([`MemberComposition`]): each side's stack grows outward from the structural face, which
//! stands where it was drawn, the finishes of two sides meeting at the corner on the diagonal
//! between the core corner and the finished corner — no overlap, no gap, layer by layer. A
//! finish stops at an obstacle (a wall, a column, another beam, a floor) instead of running
//! into it, and a face held against one is offered no finish at all. No snapshot, exactly the
//! bare member of before.

use std::borrow::Cow;

use crate::geom::{self, P2};
use crate::model::{
    Element, Function, Id, Layer, LayerStatus, MemberComposition, MemberSide, Model, SideComposition, TOL, classify_layers, heading,
};
use crate::runs::Geom;
use crate::walls::{self, Plane};

/// One layer of one side as it stands in a phase, with the pieces of it that stand clear of
/// obstacles. `flat` is its place among the member's layers in side order, which is how the
/// material priorities name it.
#[derive(Clone, Debug)]
pub struct Band {
    pub side: MemberSide,
    pub layer: Layer,
    /// What the layer is in the phase the band was made for: existing, new or demolished.
    pub status: LayerStatus,
    pub flat: usize,
    pub pieces: Vec<Piece>,
}

/// A piece of a band: a column's, a ring in plan between two planes; a beam's, its section
/// polygon (across, up from the centre line, mm) carried along `line`, the beam's (a segment's
/// own, of a type of several), from `from` to `to` mm in plan from its start.
#[derive(Clone, Debug)]
pub enum Piece {
    Column {
        ring: Vec<P2>,
        bottom: Plane,
        top: Plane,
    },
    Beam {
        line: Geom,
        section: Vec<P2>,
        from: f64,
        to: f64,
    },
    /// Of a member that leans, bows or is cut its own way: its section carried along its line.
    Shaped(crate::member_axis::Loft),
}

impl Band {
    /// Its volume, mm³, of the pieces that stand.
    pub fn volume(&self) -> f64 {
        let mut out = 0.0;
        for piece in &self.pieces {
            out += match piece {
                Piece::Column { ring, bottom, top } => {
                    let c = ring.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / ring.len().max(1) as f64);
                    geom::area(ring).abs() * (top.at(c) - bottom.at(c)).max(0.0)
                }
                Piece::Beam { line, section, from, to } => {
                    let slope = if line.plan_length() > TOL { line.length() / line.plan_length() } else { 1.0 };
                    geom::area(section).abs() * (to - from).max(0.0) * slope
                }
                Piece::Shaped(solid) => solid.volume(),
            };
        }
        out
    }
}

/// One side's finished face, for an editor to light while that side is being set: where it
/// stands in plan (a segment for a vertical face, the footprint ring for a beam's soffit
/// or its top, which plan sees from above), its quad in space, and the plan direction it
/// faces (zero for the horizontal faces, which face down and up).
#[derive(Clone, Debug)]
pub struct MemberFace {
    pub plan: Vec<P2>,
    pub quad: Vec<[f64; 3]>,
    pub outward: P2,
}

/// A band's rectangle before its corners are cut, and one corner cut: the corner, the
/// diagonal's direction and which side of it stands.
type BandRect = [(f64, f64); 4];
type Clip = (P2, P2, f64);

/// An obstacle a finish stops at: its outline in plan and the heights it reaches.
struct Obstacle {
    ring: Vec<P2>,
    z: (f64, f64),
}

impl Model {
    /// The sides element `e` may be clad on, empty for anything but a column or a beam.
    pub fn member_sides(&self, e: &Element) -> &'static [MemberSide] {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => &MemberSide::COLUMN,
            Element::Beam(_) => &MemberSide::BEAM,
            _ => &[],
        }
    }

    /// Why `e` takes no finish layers in this version, if it takes none: only a structural
    /// column and a beam do, and only a rectangular section with no steel profile — an
    /// architectural column, a footing, a round or profiled section and every other run stay
    /// bare for now.
    pub fn member_finish_refusal(&self, e: &Element) -> Option<String> {
        match e {
            Element::StructuralColumn(_) => {
                let t = self.column_type(e)?;
                if t.round {
                    return Some("a round column takes no finish layers in this version".into());
                }
                if t.profile.is_some() {
                    return Some("a steel-profile column takes no finish layers in this version".into());
                }
                None
            }
            Element::Beam(r) => {
                if r.start.dist(r.end) <= TOL {
                    return Some("an upright beam takes no finish layers in this version".into());
                }
                let t = self.run_type(e)?;
                if t.round {
                    return Some("a round beam takes no finish layers in this version".into());
                }
                if t.profile.is_some() {
                    return Some("a steel-profile beam takes no finish layers in this version".into());
                }
                if r.roll != 0.0 {
                    return Some("a beam turned about its own axis takes no finish layers in this version".into());
                }
                None
            }
            Element::Column(_) => Some("an architectural column takes no finish layers in this version".into()),
            Element::Footing(_) => Some("a footing takes no finish layers".into()),
            _ => Some(format!("a {} takes no finish layers", e.category())),
        }
    }

    /// Why member `id` takes no finish layers, its imported shape included: while another
    /// program's shape is what is drawn, a finish of this one's would stand beside it, not on it.
    pub fn member_finish_refusal_at(&self, id: Id, e: &Element) -> Option<String> {
        if e.imported().is_some() && crate::imported::live(self, id).is_some() {
            return Some("a member drawn in an imported shape takes no finish layers until it is edited back to its own".into());
        }
        self.member_finish_refusal(e)
    }

    /// Whether a finish can go round `e`, its type's ([`crate::segments::MemberFinish`]) or its own: a column or a beam of a
    /// plain section, rectangular or round.
    fn takes_finish(&self, e: &Element) -> bool {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => {
                self.column_type(e).is_some_and(|t| t.profile.is_none() && t.family.is_none())
            }
            Element::Beam(r) => r.start.dist(r.end) > TOL && self.run_type(e).is_some_and(|t| t.profile.is_none() && t.family.is_none()),
            _ => false,
        }
    }

    /// `e`'s finish snapshots, empty for anything that carries none.
    pub fn member_compositions<'a>(&self, e: &'a Element) -> &'a [MemberComposition] {
        match e {
            Element::StructuralColumn(c) => &c.compositions,
            Element::Beam(r) => &r.compositions,
            _ => &[],
        }
    }

    /// The phase a member's finish is read in: `phase`, or the last phase where a consumer has
    /// no view. None in a project of no phases.
    pub fn member_phase<'a>(&'a self, phase: Option<&'a str>) -> Option<&'a str> {
        phase.or_else(|| self.phases.last().map(String::as_str))
    }

    /// `side`'s layers on `e` as they stand in `phase` (none: the last phase): its snapshot's in force there, else its type's
    /// finish, the same on every side but a beam's top, which carries the slab and stays bare.
    pub fn member_layers_at<'a>(&'a self, e: &'a Element, phase: Option<&str>, side: MemberSide) -> Cow<'a, [Layer]> {
        let own = self.member_compositions(e);
        if let Some(phase) = self.member_phase(phase)
            && MemberComposition::snapshot_at(own, &self.phases, phase).is_some()
        {
            return MemberComposition::layers_at(own, &self.phases, phase, side);
        }
        self.type_finish(e).filter(|_| side != MemberSide::Top && self.takes_finish(e)).map_or(Cow::Borrowed(&[]), |l| Cow::Owned(vec![l]))
    }

    /// What each of `side`'s layers on `e` is in `phase` (none: the last phase), in the
    /// order [`Model::member_layers_at`] gives them: existing, new or demolished
    /// ([`classify_layers`]). The classification is read in the snapshot's own phase,
    /// against that side's build-up standing at the end of the phase before it — itself,
    /// where the snapshot is in the first phase, so a finish clad there as drawn is
    /// existing work there. Inherited into a later phase, a finish laid in the snapshot's phase stands
    /// as existing there, mark and all; a member with no snapshot in force is bare,
    /// existing in every phase, as it is today.
    pub fn member_layer_statuses_at(&self, e: &Element, phase: Option<&str>, side: MemberSide) -> Vec<LayerStatus> {
        let layers = self.member_layers_at(e, phase, side);
        let Some(phase) = self.member_phase(phase) else {
            return vec![LayerStatus::Existing; layers.len()];
        };
        let Some(snapshot) = MemberComposition::snapshot_at(self.member_compositions(e), &self.phases, phase).filter(|c| c.phase == phase)
        else {
            return vec![LayerStatus::Existing; layers.len()];
        };
        let _ = snapshot;
        let at = self.phases.iter().position(|p| p == phase).unwrap_or(0);
        if at == 0 {
            // The first phase has nothing standing before it: a snapshot there is the
            // finish as drawn, existing work throughout unless a layer is marked
            // demolished or new. Classifying it against a bare side would call every
            // existing finish new work in the Existing plan.
            return classify_layers(&layers, &layers);
        }
        let previous: Cow<[Layer]> = match at.checked_sub(1).and_then(|before| self.phases.get(before)) {
            Some(before) => self.member_layers_at(e, Some(before), side),
            None => Cow::Borrowed(&[]),
        };
        classify_layers(&layers, &previous)
    }

    /// Every layer `e` carries in `phase`, in side order: how the material priorities and the
    /// 3D skins name them, the core itself being none of them. Of a type of several segments, one segment's after another's.
    pub fn member_layers_flat(&self, e: &Element, phase: Option<&str>) -> Vec<Layer> {
        let of = |e: &Element| -> Vec<Layer> {
            if !self.takes_finish(e) {
                return Vec::new();
            }
            self.member_sides(e).iter().flat_map(|side| self.member_layers_at(e, phase, *side).into_owned()).collect()
        };
        self.member_parts(e).iter().flat_map(|part| of(part)).collect()
    }

    /// How thick `side`'s whole stack on `e` is in `phase`, mm.
    pub fn member_side_thickness(&self, e: &Element, phase: Option<&str>, side: MemberSide) -> f64 {
        self.member_layers_at(e, phase, side).iter().map(|l| l.thickness.max(0.0)).sum()
    }

    /// Whether `e` carries any finish at all in `phase`.
    pub fn member_clad(&self, e: &Element, phase: Option<&str>) -> bool {
        let clad =
            |e: &Element| self.takes_finish(e) && self.member_sides(e).iter().any(|side| self.member_side_thickness(e, phase, *side) > TOL);
        // A bare member's are never made: most are.
        (self.is_built_up(e) || !self.member_compositions(e).is_empty()) && self.member_parts(e).iter().any(|part| clad(part))
    }

    /// How far `e`'s finish reaches past its core in `phase` on its thickest side, mm: 0 for a bare one.
    pub fn member_reach(&self, e: &Element, phase: Option<&str>) -> f64 {
        let parts = self.member_parts(e);
        let of = |p: &Element| self.member_sides(p).iter().map(|side| self.member_side_thickness(p, phase, *side)).fold(0.0, f64::max);
        parts.iter().filter(|p| self.takes_finish(p)).map(|p| of(p)).fold(0.0, f64::max)
    }

    /// How thick `side`'s stack on `e` is at its thickest in any snapshot, mm: what a box round
    /// the member in no phase in particular must reach.
    pub fn member_max_side_thickness(&self, e: &Element, side: MemberSide) -> f64 {
        let of_type = match self.segment_count(e) {
            // A type's finish leaves a beam's top bare.
            _ if side == MemberSide::Top => 0.0,
            0 | 1 => self.type_finish(e).map_or(0.0, |l| l.thickness),
            _ => self.member_parts(e).iter().filter_map(|p| self.type_finish(p)).map(|l| l.thickness).fold(0.0, f64::max),
        };
        self.member_compositions(e)
            .iter()
            .flat_map(|c| c.sides.iter().filter(|s| s.side == side))
            .map(|s| s.layers.iter().map(|l| l.thickness.max(0.0)).sum())
            .fold(of_type, f64::max)
    }

    /// The obstacles round member `id` that stand in `phase`: walls, columns, beams and floors
    /// made by then and not yet taken down. A demolished one still stands in its demolition
    /// phase, so a face against it is free only from the next phase on. Only what reaches the
    /// member's finished outline is looked at closely, so a houseful of walls costs a box each,
    /// not an outline each. A neighbour member is met at its finished face.
    fn member_obstacles(&self, id: Id, phase: Option<&str>) -> Vec<Obstacle> {
        let Some(e) = self.elements.get(id) else { return Vec::new() };
        let target = match e {
            Element::Column(_) | Element::StructuralColumn(_) => geom::ring_box(&self.column_finished_outline(e, phase), 5.0),
            Element::Beam(_) => geom::ring_box(&self.beam_finished_footprint(e, phase), 5.0),
            _ => return Vec::new(),
        };
        let near = |b: [f64; 4]| b[0] <= target[2] && target[0] <= b[2] && b[1] <= target[3] && target[1] <= b[3];
        let at = self.member_phase(phase).and_then(|p| self.phases.iter().position(|n| n == p));
        let stands = |e: &Element| at.is_none_or(|at| crate::phasing::status(self, e, at).is_some());
        let mut out = Vec::new();
        for (&other, e) in self.elements.iter() {
            if other == id || !stands(e) {
                continue;
            }
            // A rough box first: a wall's axis grown past its joins, a column's place grown by
            // its section, a beam's footprint, a floor's boundary.
            let rough = match e {
                Element::Wall(w) => {
                    let grow = self.thickness(w) + w.arc.abs() + 1000.0;
                    geom::ring_box(&[w.start, w.end], grow)
                }
                Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
                    let t = self.column_type(e);
                    let grow = t.map_or(1000.0, |t| t.width + t.depth)
                        + MemberSide::COLUMN.iter().map(|side| self.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
                    geom::ring_box(&[c.at], grow)
                }
                Element::Beam(_) => geom::ring_box(&self.beam_finished_footprint(e, phase), 1.0),
                Element::Floor(f) => geom::ring_box(&f.boundary, 1.0),
                _ => continue,
            };
            if !near(rough) {
                continue;
            }
            // Each segment of a stacked column or beam is in the way where it stands.
            for part in self.member_parts(e) {
                let e: &Element = &part;
                // shortcut: a finish isn't stopped by a member that leans or bows, nor its own by anything.
                if self.is_shaped(e) {
                    continue;
                }
                let (ring, z) = match e {
                    Element::Wall(w) => (walls::outline(self, other), (self.base_z(w), self.top_z(w))),
                    Element::Footing(_) => (self.column_outline(e), self.column_span(e)),
                    Element::Column(_) | Element::StructuralColumn(_) => (self.column_finished_outline(e, phase), self.column_span(e)),
                    Element::Beam(_) => match self.run_geom(e) {
                        Some(g) => {
                            let (lo, hi) = g.z_span();
                            let below = self.member_side_thickness(e, phase, MemberSide::Bottom);
                            let above = self.member_side_thickness(e, phase, MemberSide::Top);
                            (self.beam_finished_footprint(e, phase), (lo - below, hi + above))
                        }
                        None => continue,
                    },
                    Element::Floor(f) => {
                        let top = self.floor_top_at(f, phase);
                        let c = f.boundary.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / f.boundary.len().max(1) as f64);
                        (f.boundary.clone(), (top.at(c) - self.floor_depth_at(f, phase), top.at(c)))
                    }
                    _ => continue,
                };
                if ring.len() >= 3 && z.1 > z.0 && near(geom::ring_box(&ring, 1.0)) {
                    out.push(Obstacle { ring, z });
                }
            }
        }
        out
    }

    /// The sides of member `id` held against a wall or a floor in `phase`: offered no finish.
    /// Held is the face covered along its length by an obstacle reaching over the member's
    /// height there — a beam crossing a column's face holds only where it crosses, not the
    /// whole face, and a floor slab at a column's foot holds nothing.
    pub fn member_held_sides(&self, id: Id, phase: Option<&str>) -> Vec<MemberSide> {
        let Some(e) = self.elements.get(id) else { return Vec::new() };
        if self.member_finish_refusal_at(id, e).is_some() {
            return Vec::new();
        }
        let obstacles = self.member_obstacles(id, phase);
        let mut held = Vec::new();
        for &side in self.member_sides(e) {
            if self.side_held(e, side, &obstacles) {
                held.push(side);
            }
        }
        held
    }

    fn side_held(&self, e: &Element, side: MemberSide, obstacles: &[Obstacle]) -> bool {
        if self.is_shaped(e) {
            return false;
        }
        // The face as a segment in plan, its outward normal, and the heights it spans.
        let (a, b, out, z) = match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                let Some(t) = self.column_type(e) else { return false };
                let (u, v) = (heading(c.angle), heading(c.angle).perp());
                let (w, d) = (t.width / 2.0, t.depth / 2.0);
                let (p, q, n) = match side {
                    MemberSide::Right => (c.at + u * w - v * d, c.at + u * w + v * d, u),
                    MemberSide::Left => (c.at - u * w + v * d, c.at - u * w - v * d, u * -1.0),
                    MemberSide::Back => (c.at + v * d + u * w, c.at + v * d - u * w, v),
                    MemberSide::Front => (c.at - v * d - u * w, c.at - v * d + u * w, v * -1.0),
                    MemberSide::Bottom | MemberSide::Top => return false,
                };
                (p, q, n, self.column_span(e))
            }
            Element::Beam(_) => {
                let Some(g) = self.run_geom(e) else { return false };
                let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                let way = (b - a).unit();
                let n = way.perp();
                let half = g.width / 2.0;
                match side {
                    MemberSide::Left => (a + n * half, b + n * half, n, g.z_span()),
                    MemberSide::Right => (b - n * half, a - n * half, n * -1.0, g.z_span()),
                    // The soffit is held where what is under it meets it along the beam — a
                    // wall it rests on, a floor whose top is its soffit — and the top where
                    // what is over it meets it: the floor it carries, a wall standing on it.
                    // Either face standing free is offered its finish, as a column's are.
                    MemberSide::Bottom | MemberSide::Top => {
                        let (lo, hi) = g.z_span();
                        let at = if side == MemberSide::Bottom { lo } else { hi };
                        return obstacles.iter().any(|o| {
                            o.z.1 >= at - 1.0
                                && o.z.0 <= at + 1.0
                                && [0.25, 0.5, 0.75].iter().all(|t| geom::contains(&o.ring, a + (b - a) * *t))
                        });
                    }
                    _ => return false,
                }
            }
            _ => return false,
        };
        obstacles.iter().any(|o| {
            // Covering the member's height at the face, not merely crossing it.
            o.z.0 <= z.0 + 1.0
                && o.z.1 >= z.1 - 1.0
                && [0.1, 0.3, 0.5, 0.7, 0.9].iter().all(|t| geom::contains(&o.ring, a + (b - a) * *t + out * 2.0))
        })
    }

    /// A column's finished outline in plan in `phase`: its core grown by each side's stack, round every segment
    /// of a stacked one. The bare outline where it carries no finish, and for anything else.
    pub fn column_finished_outline(&self, e: &Element, phase: Option<&str>) -> Vec<P2> {
        self.column_grown(e, &|e, side| self.member_side_thickness(e, phase, side))
    }

    fn column_grown(&self, e: &Element, thick: &dyn Fn(&Element, MemberSide) -> f64) -> Vec<P2> {
        let (Element::Column(c) | Element::StructuralColumn(c), Some(t)) = (e, self.column_type(e)) else {
            return self.column_outline(e);
        };
        if c.segment.is_none() && !t.segments.is_empty() {
            return geom::hull(self.member_parts(e).iter().flat_map(|p| self.column_grown(p, thick)).collect());
        }
        let thick = |side| thick(e, side);
        if !self.takes_finish(e) || MemberSide::COLUMN.iter().all(|side| thick(*side) <= TOL) {
            return self.column_outline(e);
        }
        if t.round {
            let r = t.width / 2.0 + MemberSide::COLUMN.iter().map(|side| thick(*side)).fold(0.0, f64::max);
            return (0..ROUND).map(|i| c.at + heading(f64::from(i) * 360.0 / f64::from(ROUND)) * r).collect();
        }
        let (u, v) = (heading(c.angle), heading(c.angle).perp());
        let (x0, x1) = (-t.width / 2.0 - thick(MemberSide::Left), t.width / 2.0 + thick(MemberSide::Right));
        let (y0, y1) = (-t.depth / 2.0 - thick(MemberSide::Front), t.depth / 2.0 + thick(MemberSide::Back));
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].into_iter().map(|(a, b)| c.at + u * a + v * b).collect()
    }

    /// A column's outline grown by each side's thickest stack in any snapshot: what a box round it in no phase in
    /// particular must reach.
    pub fn column_max_finished_outline(&self, e: &Element) -> Vec<P2> {
        self.column_grown(e, &|e, side| self.member_max_side_thickness(e, side))
    }

    /// A beam's finished footprint in plan in `phase`: its core strip grown by each side's
    /// stack and carried to its physical ends (its extensions). The bare footprint where it
    /// carries no finish, and for anything else.
    pub fn beam_finished_footprint(&self, e: &Element, phase: Option<&str>) -> Vec<P2> {
        let (Element::Beam(r), Some(g)) = (e, self.run_geom(e)) else {
            return self.run_geom(e).map_or_else(Vec::new, |g| g.footprint());
        };
        if self.is_shaped(e) {
            return self.member_footprint(e, self.member_reach(e, phase));
        }
        if !self.member_clad(e, phase) {
            return g.footprint();
        }
        // A stacked one's reaches to its widest segment's finished faces.
        if r.segment.is_none() && self.segment_count(e) > 1 {
            return geom::hull(self.member_parts(e).iter().flat_map(|p| self.beam_finished_footprint(p, phase)).collect());
        }
        let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
        let way = (b - a).unit();
        let n = way.perp();
        let plan = if g.length() > TOL { g.plan_length() / g.length() } else { 1.0 };
        let (from, to) = (-r.start_extension * plan, g.plan_length() + r.end_extension * plan);
        let (left, right) = (
            g.width / 2.0 + self.member_side_thickness(e, phase, MemberSide::Left),
            g.width / 2.0 + self.member_side_thickness(e, phase, MemberSide::Right),
        );
        [a + way * from - n * right, a + way * to - n * right, a + way * to + n * left, a + way * from + n * left].to_vec()
    }

    /// `side`'s finished face on `e` in `phase` — the structural face grown by that side's
    /// stack there, run to the finished corners or the beam's physical ends — for an editor
    /// to light while the side is being set, so which face is which is seen, not remembered.
    /// A held side's face is still its face: lighting it shows what is held. None for a
    /// member or a side that takes no finish.
    pub fn member_side_face(&self, e: &Element, phase: Option<&str>, side: MemberSide) -> Option<MemberFace> {
        if self.member_finish_refusal(e).is_some() || !self.member_sides(e).contains(&side) {
            return None;
        }
        let thick = |side| self.member_side_thickness(e, phase, side);
        match e {
            Element::StructuralColumn(c) => {
                let t = self.column_type(e)?;
                let (u, v) = (heading(c.angle), heading(c.angle).perp());
                let (x0, x1) = (-t.width / 2.0 - thick(MemberSide::Left), t.width / 2.0 + thick(MemberSide::Right));
                let (y0, y1) = (-t.depth / 2.0 - thick(MemberSide::Front), t.depth / 2.0 + thick(MemberSide::Back));
                let (a, b, outward) = match side {
                    MemberSide::Right => ((x1, y0), (x1, y1), u),
                    MemberSide::Left => ((x0, y1), (x0, y0), u * -1.0),
                    MemberSide::Back => ((x1, y1), (x0, y1), v),
                    MemberSide::Front => ((x0, y0), (x1, y0), v * -1.0),
                    MemberSide::Bottom | MemberSide::Top => return None,
                };
                let plan: Vec<P2> = [a, b].into_iter().map(|(x, y)| c.at + u * x + v * y).collect();
                let (z0, z1) = self.column_span(e);
                let quad =
                    vec![[plan[0].0, plan[0].1, z0], [plan[1].0, plan[1].1, z0], [plan[1].0, plan[1].1, z1], [plan[0].0, plan[0].1, z1]];
                Some(MemberFace { plan, quad, outward })
            }
            Element::Beam(r) => {
                let g = self.run_geom(e)?;
                let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                let way = (b - a).unit();
                let n = way.perp();
                let plan_scale = if g.length() > TOL { g.plan_length() / g.length() } else { 1.0 };
                let (from, to) = (-r.start_extension * plan_scale, g.plan_length() + r.end_extension * plan_scale);
                let (left, right) = (g.width / 2.0 + thick(MemberSide::Left), g.width / 2.0 + thick(MemberSide::Right));
                let (z0, z1) = g.z_span();
                let soffit = z0 - thick(MemberSide::Bottom);
                let top = z1 + thick(MemberSide::Top);
                let at = |along: f64, across: f64, z: f64| {
                    let q = a + way * along + n * across;
                    [q.0, q.1, z]
                };
                match side {
                    MemberSide::Left | MemberSide::Right => {
                        let across = if side == MemberSide::Left { left } else { -right };
                        let plan = vec![a + way * from + n * across, a + way * to + n * across];
                        let quad = vec![at(from, across, soffit), at(to, across, soffit), at(to, across, top), at(from, across, top)];
                        Some(MemberFace { plan, quad, outward: n * across.signum() })
                    }
                    MemberSide::Bottom | MemberSide::Top => {
                        let plan = self.beam_finished_footprint(e, phase);
                        let z = if side == MemberSide::Bottom { soffit } else { top };
                        let quad = vec![at(from, -right, z), at(to, -right, z), at(to, left, z), at(from, left, z)];
                        Some(MemberFace { plan, quad, outward: P2(0.0, 0.0) })
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Member `id`'s finish bands in `phase`, each layer's pieces standing clear of obstacles.
    /// Empty where it carries no finish, which is every member without a snapshot.
    pub fn member_bands(&self, id: Id, phase: Option<&str>) -> Vec<Band> {
        let Some(e) = self.elements.get(id) else { return Vec::new() };
        // While another program's shape is what is drawn, a finish of this one's would stand beside it, not on it.
        if !self.member_clad(e, phase) || e.imported().is_some() && crate::imported::live(self, id).is_some() {
            return Vec::new();
        }
        let obstacles = self.member_obstacles(id, phase);
        let mut out: Vec<Band> = Vec::new();
        let mut before = 0;
        for part in self.member_parts(e) {
            let e: &Element = &part;
            if !self.takes_finish(e) {
                continue;
            }
            let mut own = match e {
                Element::Column(_) | Element::StructuralColumn(_) => self.column_bands(e, phase, &obstacles),
                Element::Beam(_) => self.beam_bands(e, phase, &obstacles),
                _ => Vec::new(),
            };
            // Its layers' places run on from the segment's before it, as `member_layers_flat` has them.
            own.iter_mut().for_each(|b| b.flat += before);
            before += self.member_sides(e).iter().map(|side| self.member_layers_at(e, phase, *side).len()).sum::<usize>();
            out.append(&mut own);
        }
        out
    }

    fn column_bands(&self, e: &Element, phase: Option<&str>, obstacles: &[Obstacle]) -> Vec<Band> {
        let (Element::Column(c) | Element::StructuralColumn(c)) = e else { return Vec::new() };
        let Some(t) = self.column_type(e) else { return Vec::new() };
        let (u, v) = (heading(c.angle), heading(c.angle).perp());
        let (w, d) = (t.width / 2.0, t.depth / 2.0);
        let total = |side| self.member_side_thickness(e, phase, side);
        let (lt, rt, ft, bt) = (total(MemberSide::Left), total(MemberSide::Right), total(MemberSide::Front), total(MemberSide::Back));
        let span = self.column_span(e);
        let bounds = walls::column_bounds(self, c);
        let mut out = Vec::new();
        let mut flat = 0;
        for &side in &MemberSide::COLUMN {
            let layers = self.member_layers_at(e, phase, side);
            let statuses = self.member_layer_statuses_at(e, phase, side);
            let mut at = 0.0;
            for (index, layer) in layers.iter().enumerate() {
                let (a, b) = (at, at + layer.thickness.max(0.0));
                at = b;
                let this = flat;
                flat += 1;
                if b - a <= TOL {
                    continue;
                }
                // The band in the column's frame, run past both corners and cut back by each
                // corner's diagonal: the two sides' finishes share the diagonal, so neither
                // overlaps the other nor leaves the corner empty, whatever their thicknesses.
                let (rect, clips): (BandRect, [Clip; 2]) = match side {
                    MemberSide::Right => (
                        [(w + a, -d - ft), (w + b, -d - ft), (w + b, d + bt), (w + a, d + bt)],
                        [(P2(w, d), P2(rt, bt), -1.0), (P2(w, -d), P2(rt, -ft), 1.0)],
                    ),
                    MemberSide::Left => (
                        [(-w - b, -d - ft), (-w - a, -d - ft), (-w - a, d + bt), (-w - b, d + bt)],
                        [(P2(-w, d), P2(-lt, bt), 1.0), (P2(-w, -d), P2(-lt, -ft), -1.0)],
                    ),
                    MemberSide::Back => (
                        [(-w - lt, d + a), (w + rt, d + a), (w + rt, d + b), (-w - lt, d + b)],
                        [(P2(w, d), P2(rt, bt), 1.0), (P2(-w, d), P2(-lt, bt), -1.0)],
                    ),
                    MemberSide::Front => (
                        [(-w - lt, -d - b), (w + rt, -d - b), (w + rt, -d - a), (-w - lt, -d - a)],
                        [(P2(w, -d), P2(rt, -ft), -1.0), (P2(-w, -d), P2(-lt, -ft), 1.0)],
                    ),
                    MemberSide::Bottom | MemberSide::Top => continue,
                };
                let mut ring: Vec<P2> = rect.into_iter().map(|(x, y)| P2(x, y)).collect();
                for (corner, dir, sign) in clips {
                    ring = clip_half(&ring, corner, dir, sign);
                }
                // Round a circle, each side has the quarter that faces its way.
                if t.round {
                    let middle = match side {
                        MemberSide::Right => 0.0,
                        MemberSide::Back => 90.0,
                        MemberSide::Left => 180.0,
                        _ => 270.0,
                    };
                    ring = sector((w + a, w + b), middle - 45.0, middle + 45.0);
                }
                if self.is_shaped(e) {
                    let pieces = self.member_loft(e, &ring).into_iter().map(Piece::Shaped).collect();
                    out.push(Band { side, layer: layer.clone(), status: statuses[index], flat: this, pieces });
                    continue;
                }
                let ring: Vec<P2> = ring.into_iter().map(|q| c.at + u * q.0 + v * q.1).collect();
                if ring.len() < 3 {
                    continue;
                }
                // Standing clear of obstacles: one reaching over the whole height cuts the
                // band in plan; one crossing part of it (a beam, a low wall, a floor) notches
                // only the heights it reaches.
                let mut pieces: Vec<(Vec<P2>, Option<f64>, Option<f64>)> = vec![(ring, None, None)];
                for o in obstacles {
                    if o.z.1 <= span.0 + TOL || o.z.0 >= span.1 - TOL {
                        continue;
                    }
                    let mut next = Vec::new();
                    for (ring, lo, hi) in pieces {
                        let (z0, z1) = (lo.unwrap_or(span.0), hi.unwrap_or(span.1));
                        if o.z.0 <= z0 + TOL && o.z.1 >= z1 - TOL {
                            next.extend(walls::minus(&[ring], &o.ring).into_iter().map(|r| (r, lo, hi)));
                        } else {
                            if o.z.0 > z0 + TOL {
                                next.push((ring.clone(), lo, Some(o.z.0.min(z1))));
                            }
                            if o.z.1 < z1 - TOL {
                                next.push((ring.clone(), Some(o.z.1.max(z0)), hi));
                            }
                            let mid_lo = Some(o.z.0.max(z0));
                            let mid_hi = Some(o.z.1.min(z1));
                            next.extend(walls::minus(&[ring], &o.ring).into_iter().map(|r| (r, mid_lo, mid_hi)));
                        }
                    }
                    pieces = next;
                }
                let mut standing = Vec::new();
                for (ring, lo, hi) in pieces.into_iter().filter(|(ring, ..)| ring.len() >= 3 && geom::area(ring).abs() > TOL) {
                    // The column's own bounds where the piece runs the whole height, so an
                    // attached column's finish follows what its top follows; flat cuts where
                    // an obstacle notched it.
                    let bottoms = match lo {
                        None => bounds.0.parts(ring),
                        Some(z) => vec![(ring, Plane::flat(z))],
                    };
                    for (ring, bottom) in bottoms {
                        let tops = match hi {
                            None => bounds.1.parts(ring),
                            Some(z) => vec![(ring, Plane::flat(z))],
                        };
                        standing.extend(tops.into_iter().map(|(ring, top)| Piece::Column { ring, bottom, top }));
                    }
                }
                let pieces = standing;
                out.push(Band { side, layer: layer.clone(), status: statuses[index], flat: this, pieces });
            }
        }
        out
    }

    fn beam_bands(&self, e: &Element, phase: Option<&str>, obstacles: &[Obstacle]) -> Vec<Band> {
        let (Element::Beam(r), Some(g)) = (e, self.run_geom(e)) else { return Vec::new() };
        let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
        let way = (b - a).unit();
        let n = way.perp();
        let length = g.plan_length();
        let (w, d) = (g.width / 2.0, g.depth / 2.0);
        let total = |side| self.member_side_thickness(e, phase, side);
        let (lt, rt, bt, tt) = (total(MemberSide::Left), total(MemberSide::Right), total(MemberSide::Bottom), total(MemberSide::Top));
        let z = g.z_span();
        let mut out = Vec::new();
        let mut flat = 0;
        for &side in &MemberSide::BEAM {
            let layers = self.member_layers_at(e, phase, side);
            let statuses = self.member_layer_statuses_at(e, phase, side);
            let mut at = 0.0;
            for (index, layer) in layers.iter().enumerate() {
                let (lo, hi) = (at, at + layer.thickness.max(0.0));
                at = hi;
                let this = flat;
                flat += 1;
                if hi - lo <= TOL {
                    continue;
                }
                // The band in the section (across, up), run past the corners and cut back
                // by their diagonals, as a column's are in plan: the four sides share the
                // four diagonals, so no corner overlaps and none is left empty, whatever
                // the thicknesses.
                let (rect, clips): (BandRect, Vec<Clip>) = match side {
                    MemberSide::Left => (
                        [(w + lo, -d - bt), (w + hi, -d - bt), (w + hi, d + tt), (w + lo, d + tt)],
                        vec![(P2(w, -d), P2(lt, -bt), 1.0), (P2(w, d), P2(lt, tt), -1.0)],
                    ),
                    MemberSide::Right => (
                        [(-w - hi, -d - bt), (-w - lo, -d - bt), (-w - lo, d + tt), (-w - hi, d + tt)],
                        vec![(P2(-w, -d), P2(-rt, -bt), -1.0), (P2(-w, d), P2(-rt, tt), 1.0)],
                    ),
                    MemberSide::Bottom => (
                        [(-w - rt, -d - hi), (w + lt, -d - hi), (w + lt, -d - lo), (-w - rt, -d - lo)],
                        vec![(P2(w, -d), P2(lt, -bt), -1.0), (P2(-w, -d), P2(-rt, -bt), 1.0)],
                    ),
                    MemberSide::Top => (
                        [(-w - rt, d + lo), (w + lt, d + lo), (w + lt, d + hi), (-w - rt, d + hi)],
                        vec![(P2(w, d), P2(lt, tt), 1.0), (P2(-w, d), P2(-rt, tt), -1.0)],
                    ),
                    _ => continue,
                };
                let mut section: Vec<P2> = rect.into_iter().map(|(x, y)| P2(x, y)).collect();
                for (corner, dir, sign) in clips {
                    section = clip_half(&section, corner, dir, sign);
                }
                // Round a circle the finish goes all the way about: a side has from its top down to the quarter under it.
                if g.round {
                    let (from, to) = match side {
                        MemberSide::Left => (-45.0, 90.0),
                        MemberSide::Right => (90.0, 225.0),
                        _ => (225.0, 315.0),
                    };
                    section = sector((w + lo, w + hi), from, to);
                }
                if section.len() < 3 {
                    continue;
                }
                if self.is_shaped(e) {
                    let pieces = self.member_loft(e, &section).into_iter().map(Piece::Shaped).collect();
                    out.push(Band { side, layer: layer.clone(), status: statuses[index], flat: this, pieces });
                    continue;
                }
                // Along the beam it stops at an obstacle: the stretches whose footprint the
                // obstacle covers, at heights the band reaches, come out.
                let (x0, x1) = section.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                let band_z = match side {
                    MemberSide::Bottom => (z.0 - bt, z.0),
                    MemberSide::Top => (z.1, z.1 + tt),
                    _ => (z.0 - bt, z.1 + tt),
                };
                // To its physical ends: an extension carries the finish with the core, a cut
                // back takes it back. Extensions are along the axis, so in plan they are
                // shortened by the slope.
                let plan = if g.length() > TOL { length / g.length() } else { 1.0 };
                let mut stretches = vec![(-r.start_extension * plan, length + r.end_extension * plan)];
                for o in obstacles {
                    if o.z.1 <= band_z.0 + TOL || o.z.0 >= band_z.1 - TOL {
                        continue;
                    }
                    // The obstacle in the beam's frame, cut to the band's strip across it.
                    let local: Vec<P2> = o.ring.iter().map(|q| P2((*q - a).dot(way), (*q - a).dot(n))).collect();
                    let strip = clip_half(&local, P2(0.0, x0), P2(1.0, 0.0), 1.0);
                    let strip = clip_half(&strip, P2(0.0, x1), P2(1.0, 0.0), -1.0);
                    if strip.len() < 3 {
                        continue;
                    }
                    let (s0, s1) = strip.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                    stretches = stretches
                        .into_iter()
                        .flat_map(|(from, to)| {
                            let mut keep = Vec::new();
                            if s0 > from + TOL {
                                keep.push((from, s0.min(to)));
                            }
                            if s1 < to - TOL {
                                keep.push((s1.max(from), to));
                            }
                            keep.into_iter().filter(|(from, to)| to - from > TOL)
                        })
                        .collect();
                }
                let pieces = stretches.into_iter().map(|(from, to)| Piece::Beam { line: g, section: section.clone(), from, to }).collect();
                out.push(Band { side, layer: layer.clone(), status: statuses[index], flat: this, pieces });
            }
        }
        out
    }
}

/// How many corners a round column's finished outline has, as its bare one has.
const ROUND: u32 = 24;

/// The part of a ring between radii `(a, b)` from `from` to `to` degrees, counter-clockwise, in corners a round section has
/// ones at, but where it starts and ends between two.
fn sector((a, b): (f64, f64), from: f64, to: f64) -> Vec<P2> {
    let step = 360.0 / f64::from(ROUND);
    let n = ((to - from) / step).round().max(1.0) as u32;
    let at = |i: u32| heading(from + (to - from) * f64::from(i) / f64::from(n));
    (0..=n).map(|i| at(i) * b).chain((0..=n).rev().map(|i| at(i) * a)).collect()
}

/// `ring` cut to the side of the line through `corner` along `dir` that `sign` names: the
/// points whose cross product with `dir` has that sign, the line itself kept. A zero `dir`
/// (no finish on the neighbouring side) cuts along the face itself, which is the same rule.
fn clip_half(ring: &[P2], corner: P2, dir: P2, sign: f64) -> Vec<P2> {
    if ring.is_empty() {
        return Vec::new();
    }
    let dir = if dir.length() <= TOL { P2(1.0, 0.0) } else { dir };
    let value = |q: P2| dir.cross(q - corner) * sign;
    let mut out = Vec::new();
    for (p, q) in geom::ring_edges(ring) {
        let (vp, vq) = (value(p), value(q));
        if vp >= -1e-9 {
            out.push(p);
        }
        if (vp < 0.0) != (vq < 0.0) && (vp - vq).abs() > 1e-12 {
            out.push(p + (q - p) * (vp / (vp - vq)));
        }
    }
    out
}

/// One sitting of configuring a member's finishes, in whatever order the designer
/// visits its phases and sides: there is no right sequence in a project whose phases
/// live in one file. Only a phase the designer actually changed from what it was
/// seeded with is held as edited; a phase merely looked at is seeded afresh every time
/// it is entered, from the phases edited so far and the snapshots already in the model.
/// So a finish marked demolished in Demolition is out of New Construction's list
/// whether Existing was edited first, New Construction was looked at first, or the
/// demolition was marked before anything else — a finish marked new in one phase is
/// seeded into the next with the mark off, existing work there — and a finish the
/// designer added in a later phase stands as they made it, whichever phase they go on
/// to edit. Clearing a phase's snapshot is an edit like any other, held until Apply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberCompositionDraft {
    /// The phases changed in this sitting: a composition each, or none where the
    /// phase's snapshot is to be removed.
    edited: Vec<(String, Option<MemberComposition>)>,
    /// What the phase being shown was seeded with, before any edit made there: leaving
    /// it unchanged holds nothing, leaving it changed holds the edit.
    shown: Option<MemberComposition>,
    /// The finish the member's type gives it, which stands on its sides wherever no snapshot is in force.
    of_type: Option<Layer>,
}

impl MemberCompositionDraft {
    /// A sitting on element `e`, its type's finish standing under the snapshots.
    pub fn over(model: &Model, e: &Element) -> Self {
        Self { of_type: model.type_finish(e).filter(|_| model.takes_finish(e)), ..Self::default() }
    }

    /// The snapshots in force in this sitting: the model's, with the phases edited so
    /// far standing in for theirs. `without` leaves that phase's edit out, as seeding
    /// it does.
    fn effective(&self, compositions: &[MemberComposition], without: Option<&str>) -> Vec<MemberComposition> {
        let mut out: Vec<MemberComposition> = compositions
            .iter()
            .filter(|c| !self.edited.iter().any(|(phase, _)| phase == &c.phase && Some(phase.as_str()) != without))
            .cloned()
            .collect();
        out.extend(
            self.edited.iter().filter(|(phase, _)| Some(phase.as_str()) != without).filter_map(|(_, composition)| composition.clone()),
        );
        out
    }

    /// `phase`'s composition as it stands once the other phases edited so far are taken
    /// into account: every side's layers there, a finish demolished in an earlier phase
    /// gone from it and a finish marked new there seeded with the mark off.
    fn seed(&self, compositions: &[MemberComposition], phases: &[String], sides: &[MemberSide], phase: &str) -> MemberComposition {
        let effective = self.effective(compositions, Some(phase));
        // With no snapshot in force the type's finish stands, as `member_layers_at` has it.
        let of_type = self.of_type.as_ref().filter(|_| MemberComposition::snapshot_at(&effective, phases, phase).is_none());
        MemberComposition {
            phase: phase.into(),
            sides: sides
                .iter()
                .map(|side| SideComposition {
                    side: *side,
                    layers: match of_type {
                        Some(layer) if *side != MemberSide::Top => vec![layer.clone()],
                        _ => MemberComposition::layers_at(&effective, phases, phase, *side).into_owned(),
                    },
                })
                .filter(|side| !side.layers.is_empty())
                .collect(),
        }
    }

    /// The layers to show on `side` in `phase`: the edit made there earlier in this
    /// sitting where there is one, else what stands there once the phases edited so far
    /// are taken into account.
    pub fn enter(
        &mut self,
        compositions: &[MemberComposition],
        phases: &[String],
        sides: &[MemberSide],
        phase: &str,
        side: MemberSide,
    ) -> Vec<Layer> {
        let seed = self.seed(compositions, phases, sides, phase);
        self.shown = Some(seed.clone());
        let standing = match self.edited.iter().find(|(p, _)| p == phase) {
            Some((_, Some(composition))) => composition.clone(),
            Some((_, None)) => seed,
            None => seed,
        };
        standing.sides.iter().find(|s| s.side == side).map(|s| s.layers.clone()).unwrap_or_default()
    }

    /// Leaving `side` in `phase` with `layers` as it now stands — on every side not
    /// held, where `all` says so: changed from its seed, the phase is held as edited in
    /// this sitting; unchanged, nothing is held for it, so entering it again seeds it
    /// afresh from the phases edited by then.
    pub fn leave(&mut self, sides: &[MemberSide], phase: &str, side: MemberSide, layers: Vec<Layer>, all: bool, held: &[MemberSide]) {
        let seed = self.shown.clone().unwrap_or(MemberComposition { phase: phase.into(), sides: Vec::new() });
        let mut candidate = match self.edited.iter().find(|(p, _)| p == phase) {
            Some((_, Some(composition))) => composition.clone(),
            _ => seed.clone(),
        };
        for &candidate_side in sides {
            if candidate_side != side && !(all && !held.contains(&candidate_side)) {
                continue;
            }
            candidate.sides.retain(|s| s.side != candidate_side);
            if !layers.is_empty() {
                candidate.sides.push(SideComposition { side: candidate_side, layers: layers.clone() });
            }
        }
        candidate.sides.sort_by_key(|s| sides.iter().position(|side| *side == s.side).unwrap_or(usize::MAX));
        self.edited.retain(|(p, _)| p != phase);
        if candidate != seed {
            self.edited.push((phase.into(), Some(candidate)));
        }
        self.shown = None;
    }

    /// Removing `phase`'s snapshot in this sitting, held until Apply like any edit.
    pub fn clear(&mut self, phase: &str) {
        self.edited.retain(|(p, _)| p != phase);
        self.edited.push((phase.into(), None));
        self.shown = None;
    }

    /// Whether a phase at or before `phase` was edited in this sitting.
    pub fn edited_at_or_before(&self, phases: &[String], phase: &str) -> bool {
        let at = phases.iter().position(|p| p == phase);
        self.edited.iter().any(|(p, _)| phases.iter().position(|n| n == p) <= at)
    }

    /// The phases edited in this sitting, in phase order, for Apply to write: a
    /// composition each, or none where the snapshot is to be removed. A phase merely
    /// looked at is not among them and is never written.
    pub fn edited_in_phase_order(&self, phases: &[String]) -> Vec<(String, Option<MemberComposition>)> {
        let mut edited = self.edited.clone();
        edited.sort_by_key(|(phase, _)| phases.iter().position(|p| p == phase).unwrap_or(usize::MAX));
        edited
    }
}

/// Why a finish layer may not stand in a snapshot, if it may not: finishes only, the section
/// being the core a snapshot never adjusts, and a real thickness.
pub fn layer_refusal(layer: &Layer) -> Option<String> {
    if layer.function == Function::Structure {
        return Some("a member composition holds finishes only; the section is the structure and a snapshot does not adjust it".into());
    }
    if layer.variable || layer.framed {
        return Some("a finish layer is neither a variable layer nor a framing layer".into());
    }
    if !layer.thickness.is_finite() || layer.thickness < 0.0 {
        return Some("a finish layer's thickness is a finite number of mm, not negative".into());
    }
    None
}
