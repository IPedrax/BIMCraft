//! Fascias (Revit's Roof: Fascia): a profile family's cross-section carried along a roof's level eaves and up its gables
//! ([`rake`]). Each is the roof's
//! own (`Roof::fascias`), names the edges of its footprint it runs along, and is worked out from the roof whenever it is drawn,
//! so it follows the roof's footprint, overhang, slope, level and offset.
//!
//! Its origin sits on the roof's outer edge (the footprint's edge, plumb) at the underside of the roof's build-up, or at its
//! top (`at: top`): so a cornice drawn under its origin hangs under the deck, and the deck and its finish run over it. The
//! profile's +x points out from the roof, its +y up, as every profile stands out from its host. On a roof with a two cut
//! (`Roof::rafter_cut`) the bottom origin is the foot of its cut face, and on a Two Cut - Square the profile lies square to
//! the slope, on that face ([`eave_origin`]).
//!
//! Two fascia runs mitre where their ends meet when they are the same fascia: the same profile family and type, flip and
//! offsets, their origins at the same place (x, y and z). They may be runs of one fascia, of two on one roof, or of fascias
//! on two roofs. That is the only rule, as in Revit, and there is no switch for it: anything else is cut square to the run.

use serde::{Deserialize, Serialize};

use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Element, Model, RafterCut, Roof, TOL};
use crate::view3d::{P3, Sight};
use crate::walls::sweeps::Built;

pub mod level;
pub mod rake;
pub(crate) mod starters;

pub use rake::{Kind, RakeCut, edge_kind};

/// How many fascias one roof holds.
pub const MAX_FASCIAS: usize = 64;
/// The most triangles a roof's fascias make together, as many as a family may have: past it, the fascias after are left out.
pub const MAX_FASCIA_TRIANGLES: usize = crate::family::MAX_TRIANGLES;

/// Where on a roof's edge a fascia's origin sits, as Revit's two edges of a roof's eave: at the underside of its build-up
/// (the deck's), or at its top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FasciaAt {
    #[default]
    Bottom,
    Top,
}

/// The lines on a roof's eave a fascia's origin may sit on, as Revit picks a roof's edges: its underside and its top.
pub const ORIGINS: [FasciaAt; 2] = [FasciaAt::Bottom, FasciaAt::Top];

/// A fascia type, as Revit's Fascia type: the profile family's type its fascias carry (`profile`, `profile_type`) and their
/// `material` (none, the roof's look). Its fascias place it; the Type Selector picks it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FasciaType {
    pub profile: String,
    pub profile_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl FasciaType {
    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let FasciaType { profile, profile_type, material } = self;
        crate::names::profile(profile, profile_type, f);
        crate::names::material(material, crate::names::Slot::MATERIAL, f);
    }
}

/// A fascia along a roof's eaves: of fascia type `type_name` ([`FasciaType`]: its profile and material), along the
/// footprint's `edges` (numbered as `gables` numbers them), its origin on the roof's edge at its underside (or top, `at`),
/// moved `horizontal` mm out from the edge and `vertical` mm up, mirrored across its y axis when `flip` (Revit's Flip About
/// Vertical Axis) and across its x axis when `upside_down` (Flip About Horizontal Axis), turned `angle` degrees about its
/// origin (Revit's Angle: counter-clockwise with +x out and +y up), and marked `mark` (Revit's Mark).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fascia {
    /// Its id and GUID, as a part's: given when it's made, kept while it stays where it is in the roof's list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    #[serde(rename = "type")]
    pub type_name: String,
    pub edges: Vec<usize>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub horizontal: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub vertical: f64,
    #[serde(default, skip_serializing_if = "is_bottom")]
    pub at: FasciaAt,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upside_down: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// How the lower ends of its boards up a gable are cut, and how far the level plane of a horizontal cut is moved up from the
    /// roof's corner, mm. A run along an eave has neither.
    #[serde(default, skip_serializing_if = "is_vertical")]
    pub rake_cut: RakeCut,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rake_cut_offset: f64,
    /// What it does along a gable's edge: up the slope with the roof, or level round the corner of the eave.
    #[serde(default, skip_serializing_if = "goes_with_the_roof")]
    pub gable: GableRun,
    /// How far a level return goes from the roof's corner, mm; none, to the wall behind it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_length: Option<f64>,
}

/// What a fascia does along a gable's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GableRun {
    /// It follows the roof's edge: up each slope to the peak.
    #[default]
    Roof,
    /// The eave's fascia returns: level from the corner to the wall behind, or as far as `return_length` says.
    Return,
}

impl GableRun {
    /// Both, with the name a command gives each.
    pub const ALL: [(GableRun, &str); 2] = [(GableRun::Roof, "roof"), (GableRun::Return, "return")];
}

fn goes_with_the_roof(g: &GableRun) -> bool {
    *g == GableRun::Roof
}

/// The longest level return a command takes, mm; it is held to its edge's length and [`MAX_FASCIA_OFFSET`] past it.
pub const MAX_RETURN: f64 = 100_000.0;

fn is_vertical(c: &RakeCut) -> bool {
    *c == RakeCut::Vertical
}

/// How far a fascia's origin may stand off its edge, either way and up or down, in mm.
pub const MAX_FASCIA_OFFSET: f64 = 3000.0;

/// The most degrees a fascia's `angle` turns either way.
pub const MAX_FASCIA_ANGLE: f64 = 360.0;

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

fn is_bottom(a: &FasciaAt) -> bool {
    *a == FasciaAt::Bottom
}

impl crate::library::HasPart for Fascia {
    fn ident(&mut self) -> (&mut Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl Fascia {
    /// Whether it and `o` are the same fascia, so their runs mitre where their origins meet. Their rake cuts don't count: an
    /// eave has none, and one edge up a gable takes a board once, however it is cut.
    fn same(&self, o: &Fascia) -> bool {
        self.type_name == o.type_name
            && self.flip == o.flip
            && self.upside_down == o.upside_down
            && (self.angle - o.angle).abs() <= 1e-9
            && self.at == o.at
            && (self.horizontal - o.horizontal).abs() <= TOL
            && (self.vertical - o.vertical).abs() <= TOL
    }
}

/// Why edge `k` of roof `r` can't carry a fascia, if it can't: a roof by extrusion or a shaped one has no level eaves by its
/// footprint, an edge it hasn't, and a gable's upright edge is a rake.
pub fn not_an_eave(m: &Model, r: &Roof, k: usize) -> Option<String> {
    if r.extrusion.is_some() {
        return Some("a roof by extrusion has no eaves by footprint for a fascia yet".into());
    }
    if r.slope == 0.0 && !r.shape.is_empty() {
        return Some("a flat roof with a shape has no level eaves for a fascia yet; `reset_shape` it first".into());
    }
    let n = r.edges().count();
    if k >= n {
        return Some(format!("edge {k} isn't one of its {n} edges (0 to {})", n.saturating_sub(1)));
    }
    if r.slope != 0.0 {
        match m.roof_uprights(r) {
            Ok(up) if up.get(k) == Some(&true) => {
                return Some(format!("edge {k} is a gable's upright edge, a rake, not a level eave"));
            }
            Ok(_) => {}
            Err(e) => return Some(e),
        }
    }
    None
}

/// The level eaves of roof `r`: the edges of its footprint a fascia may run along, as `gables` numbers them.
pub fn eaves(m: &Model, r: &Roof) -> Vec<usize> {
    (0..r.edges().count()).filter(|k| not_an_eave(m, r, *k).is_none()).collect()
}

/// The eaves of roof `r`, by its edges' numbers, each the way a fascia runs along it: the roof on its left, so the profile's +x
/// (out from the roof) is to its right. As far along its edge as its own slope reaches (`Model::eave_extents`).
pub(crate) fn edge_runs(m: &Model, r: &Roof) -> Vec<Option<(P2, P2)>> {
    m.eave_extents(r).into_iter().zip(turned(r)).map(|(run, turned)| run.map(|(a, b)| if turned { (b, a) } else { (a, b) })).collect()
}

/// Whether each edge of roof `r` has the roof on its right as the footprint was drawn. The roof is inside its boundary and
/// outside its courtyards: on the left of a boundary turning counter-clockwise and of a courtyard turning clockwise.
fn turned(r: &Roof) -> impl Iterator<Item = bool> + '_ {
    std::iter::once((&r.boundary, true))
        .chain(r.courtyards.iter().map(|c| (c, false)))
        .flat_map(|(ring, outer)| std::iter::repeat_n((crate::geom::area(ring) < 0.0) == outer, ring.len()))
}

/// Which way out from the roof an eave run looks ([`edge_runs`]), in plan.
pub(crate) fn outward((a, b): (P2, P2)) -> P2 {
    (b - a).unit().perp() * -1.0
}

/// Where on a roof's eave the profile of a fascia (or anything else hung along it) has its origin, before its own offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EaveOrigin {
    /// How high it stands, mm.
    pub z: f64,
    /// How far in from the footprint's edge it stands, mm: the foot of a Two Cut - Square face, else none.
    pub inward: f64,
    /// How far the profile turns toward the roof, degrees: a Two Cut - Square eave's slope, so it lies on the face, else none.
    pub tilt: f64,
}

/// The origin on the eave of roof `r`'s edge `k`, at its underside or its top (`at`), as its Rafter Cut ends it. A plumb
/// eave: its underside, or its top plumb over it. Two Cut - Plumb: the foot of its plumb face, Fascia Depth down from the
/// top, or the top. Two Cut - Square: the foot of its square face or its top, turned square to the slope. The one place that
/// says where an eave is, for all that hangs from it.
pub(crate) fn eave_origin(m: &Model, r: &Roof, k: usize, at: FasciaAt) -> EaveOrigin {
    let under = m.eave_height(r, k);
    let thick = m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
    let slope = if r.slope == 0.0 { 0.0 } else { r.edge_slopes().get(k).copied().unwrap_or(r.slope) };
    let (sin, cos) = (slope.to_radians().sin(), slope.to_radians().cos().max(1e-6));
    let top = under + thick / cos;
    // A flat roof's edge is never cut (`Model::roof_eave_cuts`). A depth past the thickness cuts no more than all of it.
    let cut = if slope == 0.0 { RafterCut::Plumb } else { r.rafter_cut };
    let depth = r.fascia_depth.max(0.0);
    let level = |z| EaveOrigin { z, inward: 0.0, tilt: 0.0 };
    match (cut, at) {
        (RafterCut::Plumb, FasciaAt::Bottom) => level(under),
        (RafterCut::Plumb | RafterCut::TwoCutPlumb, FasciaAt::Top) => level(top),
        (RafterCut::TwoCutPlumb, FasciaAt::Bottom) => level(top - depth.min(thick / cos)),
        (RafterCut::TwoCutSquare, FasciaAt::Top) => EaveOrigin { z: top, inward: 0.0, tilt: slope },
        (RafterCut::TwoCutSquare, FasciaAt::Bottom) => {
            let d = depth.min(thick);
            EaveOrigin { z: top - d * cos, inward: d * sin, tilt: slope }
        }
    }
}

/// The Fascia Depth a roof's eave starts with when a two cut is first chosen for it: as deep as the first fascia it has, else
/// half its thickness, to 10 mm (1/2" in an imperial project), never past its thickness. So the cut shows a face to fasten to,
/// not a knife edge.
pub fn first_depth(m: &Model, r: &Roof) -> f64 {
    let thick = m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
    let board = r.fascias.iter().find_map(|f| {
        let t = m.types.fascia.get(&f.type_name)?;
        let regions = m.families.get(&t.profile)?.profile_regions(&t.profile_type, &Default::default()).ok()?;
        let (lo, hi) = regions.iter().flat_map(|g| g.outer.iter()).fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
        (hi - lo > TOL && (hi - lo).is_finite()).then_some(hi - lo)
    });
    let step = if m.units.imperial() { 12.7 } else { 10.0 };
    board.unwrap_or_else(|| ((thick / 2.0 / step).round() * step).max(step)).min(thick)
}

/// One straight run of a fascia: the edge it runs along from `a` to `b`, and where on that eave its origin is. The run stays
/// on the footprint's edge, so its corners mitre as a plumb eave's; its profile stands in from it.
#[derive(Clone, Copy)]
struct Run {
    a: P2,
    b: P2,
    on: EaveOrigin,
    ends: [End; 2],
}

/// How a run ends.
#[derive(Clone, Copy)]
enum End {
    /// At a corner of the roof: mitred with the same fascia where one meets it, else square, `past` mm on.
    Corner { past: f64 },
    /// In the plane of this normal, meeting nothing: a bend up a gable, a wall, a return's free end.
    Cut(P3),
}

/// Fascia `f`'s level runs on roof `r`: one for each of its edges that is a level eave of the roof now (one that isn't, a roof
/// edited under it, is left out until it is again), and its level pieces along the gables ([`level`]).
fn runs(m: &Model, r: &Roof, f: &Fascia) -> Vec<Run> {
    let along = edge_runs(m, r);
    let ends = [End::Corner { past: 0.0 }; 2];
    f.edges
        .iter()
        .filter(|k| not_an_eave(m, r, **k).is_none())
        .filter_map(|k| {
            let (a, b) = along.get(*k).copied().flatten()?;
            let on = eave_origin(m, r, *k, f.at);
            Some(crate::dormer_cut::past_notches(r, a, b).into_iter().map(move |(a, b)| Run { a, b, on, ends }))
        })
        .flatten()
        .chain(level::runs(m, r, f).0)
        .collect()
}

/// The runs of every fascia the same as `f` that could meet one of its ends: roof `r`'s own first, then those on the roofs
/// whose footprint's box touches `r`'s (a run's ends are corners of its footprint, so a roof that doesn't touch has none to
/// meet). Gathered once for a fascia, so building every roof grows with the roofs near each, not with the square of their
/// number.
fn partners(m: &Model, r: &Roof, f: &Fascia) -> Vec<Run> {
    let mine = crate::geom::ring_box(&r.boundary, TOL);
    let touches = |o: &Roof| {
        let b = crate::geom::ring_box(&o.boundary, 0.0);
        b[0] <= mine[2] && mine[0] <= b[2] && b[1] <= mine[3] && mine[1] <= b[3]
    };
    // A roof's own corners come first, so two roofs sharing an edge or a corner each mitre round their own.
    let mut out: Vec<Run> = r.fascias.iter().filter(|g| g.same(f)).flat_map(|g| runs(m, r, g)).collect();
    for rid in m.rare("roof") {
        let Some(Element::Roof(o)) = m.elements.get(rid) else { continue };
        if std::ptr::eq(o, r) || !o.fascias.iter().any(|g| g.same(f)) || !touches(o) {
            continue;
        }
        for g in o.fascias.iter().filter(|g| g.same(f)) {
            out.extend(runs(m, o, g));
        }
    }
    out
}

/// The way the run among `partners` that meets a run going way `d` end to end at `at`, its origin `on` the same place on its
/// eave (as high, as far in, turned as far), runs, if one does: the
/// first found, `partners` putting the roof's own first. `ends_here` looks for one whose run ends at `at` (it comes before),
/// else one that starts there. A run going back along the same line (another roof's, on an edge the two share) is no corner.
fn meeting(partners: &[Run], at: P2, on: EaveOrigin, d: P2, ends_here: bool) -> Option<P2> {
    partners.iter().find_map(|run| {
        let (end, how) = if ends_here { (run.b, run.ends[1]) } else { (run.a, run.ends[0]) };
        if matches!(how, End::Cut(_)) {
            return None;
        }
        let e = (run.b - run.a).unit();
        let back = e.0 * d.0 + e.1 * d.1 < -0.99;
        let same = (run.on.z - on.z).abs() <= TOL && (run.on.inward - on.inward).abs() <= TOL && (run.on.tilt - on.tilt).abs() <= 1e-6;
        (end.dist(at) <= TOL && same && !back).then_some(e)
    })
}

impl Run {
    /// The way the same fascia's run goes that meets its start (`end` 0) or its end (1), if one does.
    fn met(&self, near: &[Run], end: usize) -> Option<P2> {
        if matches!(self.ends.get(end), Some(End::Cut(_))) {
            return None;
        }
        meeting(near, if end == 0 { self.a } else { self.b }, self.on, (self.b - self.a).unit(), end == 0)
    }
}

/// How far a fascia's section reaches from its origin: in from the roof's edge and out, down and up.
struct Section {
    lo: f64,
    hi: f64,
    bottom: f64,
    top: f64,
}

/// Fascia `f`'s section, its profile placed as its offsets, angle and flips say, and how far it reaches.
fn section(m: &Model, f: &Fascia) -> Result<(Vec<Region>, Section), String> {
    let t = m.types.fascia.get(&f.type_name).ok_or("no fascia type")?;
    let fam = m.families.get(&t.profile).ok_or("no profile")?;
    let regions: Vec<Region> = fam.profile_regions(&t.profile_type, &Default::default())?;
    // Upside down is mirrored across x: the same as mirrored across y and turned half round.
    let angle = f.angle + if f.upside_down { 180.0 } else { 0.0 };
    let upright = crate::family::profile::placed(regions, P2(f.horizontal, f.vertical), angle, f.flip != f.upside_down);
    if upright.iter().all(|g| g.outer.is_empty()) {
        return Err("no profile".into());
    }
    let reach = reach(&upright);
    Ok((upright, reach))
}

/// How far a section of `regions` reaches from its origin.
fn reach(regions: &[Region]) -> Section {
    let (lo, hi, bottom, top) = regions
        .iter()
        .flat_map(|g| g.outer.iter())
        .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(lo, hi, b, t), q| (lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)));
    Section { lo, hi, bottom, top }
}

/// An eave's section as it stands there: in from the edge and turned square to the slope where the eave's cut is.
fn on_eave(upright: &[Region], on: EaveOrigin) -> Vec<Region> {
    match on {
        EaveOrigin { inward: 0.0, tilt: 0.0, .. } => upright.to_vec(),
        on => crate::family::profile::placed(upright.to_vec(), P2(-on.inward, 0.0), -on.tilt, false),
    }
}

/// Fascia `f` of roof `r`, worked out: one piece for each run, its ends mitred where the same fascia meets them, else square.
pub(crate) fn mesh(m: &Model, r: &Roof, f: &Fascia) -> Result<Vec<Built>, String> {
    let t = m.types.fascia.get(&f.type_name).ok_or("no fascia type")?;
    let (upright, whole) = section(m, f)?;
    let near = partners(m, r, f);
    let mut out = Vec::new();
    for run in runs(m, r, f) {
        let regions = on_eave(&upright, run.on);
        let Section { lo, hi, bottom, top } = reach(&regions);
        let d = (run.b - run.a).unit();
        let [mut start, mut end] = run.frames(run.met(&near, 0), run.met(&near, 1));
        // A run whose mitres can't be swept (they cross on a short run) is cut square, so it is built, not the whole
        // fascia lost.
        let tris = match crate::family::forms::sweep_cut(&regions, &[start, end]) {
            Ok(t) => t,
            Err(_) => {
                [start, end] = Run { ends: [End::Corner { past: 0.0 }; 2], ..run }.frames(None, None);
                crate::family::forms::sweep_cut(&regions, &[start, end])?
            }
        };
        // Its outline from above: a cut that leans takes the farther of its top and its bottom.
        let corner = |(at, x, y): (P3, P3, P3), q: f64, on: f64| {
            let lean = P2(y[0], y[1]).dot(d) * on;
            P2(at[0], at[1]) + P2(x[0], x[1]) * q + d * (on * (lean * bottom).max(lean * top))
        };
        let mut footprint = vec![corner(start, lo, -1.0), corner(end, lo, 1.0), corner(end, hi, 1.0), corner(start, hi, -1.0)];
        if crate::geom::area(&footprint) < 0.0 {
            footprint.reverse();
        }
        out.push(Built { tris, material: t.material.clone(), footprint, arc: None, bottom: run.on.z + bottom, top: run.on.z + top });
    }
    for run in rake::runs(m, r, f) {
        out.push(run.built(&upright, (whole.lo, whole.hi), &t.material)?);
    }
    Ok(out)
}

/// The corners of the first of roof `r`'s fascias that runs along its level eave `k`, if one does: each point of its placed
/// profile's outlines (offsets, angle and flips taken, and in from the edge and turned as the eave's cut has it, as it is
/// built), as how far out from the roof's edge it stands and how high. Each is a horizontal edge of the fascia along the eave,
/// which a gutter can hang on ([`crate::gutter`]).
pub(crate) fn corners(m: &Model, r: &Roof, k: usize) -> Vec<(f64, f64)> {
    if not_an_eave(m, r, k).is_some() {
        return Vec::new();
    }
    r.fascias
        .iter()
        .filter(|f| f.edges.contains(&k))
        .find_map(|f| {
            let t = m.types.fascia.get(&f.type_name)?;
            let regions = m.profile_outline(&t.profile, &t.profile_type)?.ok()?.to_vec();
            let (angle, flip) = (f.angle + if f.upside_down { 180.0 } else { 0.0 }, f.flip != f.upside_down);
            let on = eave_origin(m, r, k, f.at);
            let regions = on_eave(&crate::family::profile::placed(regions, P2(f.horizontal, f.vertical), angle, flip), on);
            let out: Vec<(f64, f64)> = regions.iter().flat_map(|g| g.outer.iter()).map(|q| (q.0, on.z + q.1)).collect();
            (!out.is_empty() && out.iter().all(|q| q.0.is_finite() && q.1.is_finite())).then_some(out)
        })
        .unwrap_or_default()
}

/// How long fascia `n` of roof `id` is (Revit's Length): its origin's path, along each run it builds, out to its mitres, and up
/// each rake from cut to cut.
pub fn length(m: &Model, id: Id, n: usize) -> f64 {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return 0.0 };
    let Some(f) = r.fascias.get(n) else { return 0.0 };
    let near = partners(m, r, f);
    runs(m, r, f)
        .into_iter()
        .map(|run| {
            let [(a, xa, _), (b, xb, _)] = run.frames(run.met(&near, 0), run.met(&near, 1));
            // Its offsets turn with it on a square face, as its profile does.
            let (sin, cos) = run.on.tilt.to_radians().sin_cos();
            let out = f.horizontal * cos + f.vertical * sin - run.on.inward;
            let at = |p: P3, x: P3| P2(p[0] + x[0] * out, p[1] + x[1] * out);
            at(a, xa).dist(at(b, xb))
        })
        .chain(rake::runs(m, r, f).iter().map(rake::RakeRun::length))
        .sum()
}

/// Roof `id`'s fascias worked out ([`Built`], a piece for each run): those that can't be built left out, and those past
/// [`MAX_FASCIA_TRIANGLES`] together.
pub(crate) fn built(m: &Model, id: Id) -> Vec<Built> {
    built_each(m, id).into_iter().flat_map(|(_, b)| b).collect()
}

/// Roof `id`'s fascias worked out, each by its index in the roof's `fascias` with its pieces: what IFC writes a product of
/// each. Those that can't be built are left out, and those past [`MAX_FASCIA_TRIANGLES`] together, as [`built`] leaves them.
pub(crate) fn built_each(m: &Model, id: Id) -> Vec<(usize, Vec<Built>)> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
    let mut total = 0;
    let mut out = Vec::new();
    for (i, b) in r.fascias.iter().enumerate().filter_map(|(i, f)| Some((i, mesh(m, r, f).ok()?))) {
        total += b.iter().map(|x| x.tris.len()).sum::<usize>();
        if total > MAX_FASCIA_TRIANGLES {
            break;
        }
        out.push((i, b));
    }
    out
}

/// Which of roof `id`'s fascias point `p` lies on, within `reach` mm (at most 1 m) of one of its triangles: the nearest, as
/// a click in a 3D view selects a fascia rather than its roof. None off them all, or of a point not finite.
pub fn which(m: &Model, id: Id, p: P3, reach: f64) -> Option<usize> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return None };
    if !reach.is_finite() || p.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let reach = reach.clamp(0.0, 1000.0);
    let mut best: Option<(f64, usize)> = None;
    for (i, f) in r.fascias.iter().enumerate() {
        let Ok(pieces) = mesh(m, r, f) else { continue };
        for t in pieces.iter().flat_map(|b| b.tris.iter()) {
            let miss = tri_distance(p, t);
            if miss <= reach && best.is_none_or(|(d, _)| miss < d) {
                best = Some((miss, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

/// How far point `p` is from triangle `t`: to its plane where it stands over the triangle, else to its nearest side.
pub(crate) fn tri_distance(p: P3, t: &[P3; 3]) -> f64 {
    let sub = |a: P3, b: P3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: P3, b: P3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let seg = |a: P3, b: P3| {
        let ab = sub(b, a);
        let l = dot(ab, ab);
        let k = if l > 0.0 { (dot(sub(p, a), ab) / l).clamp(0.0, 1.0) } else { 0.0 };
        let q = [a[0] + ab[0] * k, a[1] + ab[1] * k, a[2] + ab[2] * k];
        let d = sub(p, q);
        dot(d, d).sqrt()
    };
    let [a, b, c] = *t;
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n);
    if nn > 0.0 {
        // Inside all three sides: the distance to the plane.
        let inside = [(a, b), (b, c), (c, a)].iter().all(|&(u, v)| dot(cross(sub(v, u), sub(p, u)), n) >= 0.0);
        if inside {
            return dot(sub(p, a), n).abs() / nn.sqrt();
        }
    }
    seg(a, b).min(seg(b, c)).min(seg(c, a))
}

/// How many triangles roof `id`'s fascias would make together, uncapped: what a command checks against
/// [`MAX_FASCIA_TRIANGLES`] before it adds one.
pub(crate) fn triangles(m: &Model, id: Id) -> usize {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return 0 };
    r.fascias.iter().filter_map(|f| mesh(m, r, f).ok()).flatten().map(|b| b.tris.len()).sum()
}

/// What fascia `f` would be on roof `id` were it added: its triangles, as a tool shows one before the click.
pub fn preview(m: &Model, id: Id, f: &Fascia) -> Vec<[P3; 3]> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
    mesh(m, r, f).map(|b| b.into_iter().flat_map(|b| b.tris).collect()).unwrap_or_default()
}

/// How many level pieces of fascia `n` of roof `id` are left out, too short for the joints of its profile.
pub(crate) fn left_out(m: &Model, id: Id, n: usize) -> usize {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return 0 };
    r.fascias.get(n).map_or(0, |f| level::runs(m, r, f).1)
}

/// The level eave of the roofs `shown` nearest plan point `p`, within `within` mm: the roof's id and the edge's number, what
/// the Fascia tool picks.
pub fn eave_near(m: &Model, p: P2, within: f64, shown: &dyn Fn(Id) -> bool) -> Option<(Id, usize)> {
    let mut best: Option<(f64, Id, usize)> = None;
    for rid in m.rare("roof") {
        let Some(Element::Roof(r)) = m.elements.get(rid) else { continue };
        if !shown(rid) {
            continue;
        }
        let along = edge_runs(m, r);
        for k in eaves(m, r) {
            let Some((a, b)) = along.get(k).copied().flatten() else { continue };
            let d = crate::geom::dist_to_segment(p, a, b);
            if d <= within && best.is_none_or(|(bd, ..)| d < bd) {
                best = Some((d, rid, k));
            }
        }
    }
    best.map(|(_, id, k)| (id, k))
}

/// A straight stretch of a line a fascia's origin runs along on a roof's edge ([`edge_lines`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgeLine {
    pub edge: usize,
    pub at: FasciaAt,
    pub line: [P3; 2],
    /// Whether the edge is a level eave, not a gable's.
    pub eave: bool,
}

/// Every line a fascia could hang from on roof `id`, edge by edge and at each of [`ORIGINS`]: a level eave's one, or a gable's, one
/// for each pitch. Worked out from the roof's faces, so kept with the model until an edit: the Fascia tool asks every roof's at
/// each move of the pointer.
pub(crate) fn edge_lines(m: &Model, id: Id) -> std::sync::Arc<Vec<EdgeLine>> {
    m.derived.fascia_lines(m, id, || {
        #[cfg(test)]
        LINES_MADE.with(|n| n.set(n.get() + 1));
        let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
        let (level, along) = (eaves(m, r), edge_runs(m, r));
        let faces = if level.len() < r.edges().count() { rake::Faces::of(m, r) } else { None };
        let up = faces.as_ref().and_then(|_| m.roof_uprights(r).ok()).unwrap_or_default();
        let edges = (0..r.edges().count()).flat_map(|k| ORIGINS.map(|at| (k, at)));
        edges
            .flat_map(|(k, at)| {
                let eave = level.contains(&k);
                let lines = match &faces {
                    _ if eave => along.get(k).copied().flatten().map(|run| line_on(m, r, k, run, at)).into_iter().collect(),
                    Some(faces) if up.get(k) == Some(&true) => stretches(&faces.lines(r, k, at)),
                    _ => Vec::new(),
                };
                lines.into_iter().map(move |line| EdgeLine { edge: k, at, line, eave })
            })
            .collect()
    })
}

#[cfg(test)]
thread_local! {
    /// How many roofs' [`edge_lines`] this thread has worked out.
    pub(crate) static LINES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The eave edge `k` of roof `id` in the model, at the height a fascia with its origin `at` would stand: what a tool
/// highlights under the cursor.
pub fn eave_line(m: &Model, id: Id, k: usize, at: FasciaAt) -> Option<[P3; 2]> {
    edge_lines(m, id).iter().find(|l| l.eave && (l.edge, l.at) == (k, at)).map(|l| l.line)
}

/// The line of a fascia's origin `at` on edge `k` of roof `r`, whose eave runs along `run`.
fn line_on(m: &Model, r: &Roof, k: usize, (a, b): (P2, P2), at: FasciaAt) -> [P3; 2] {
    let on = eave_origin(m, r, k, at);
    // The roof is on the run's left.
    let shift = (b - a).unit().perp() * on.inward;
    let ((a, b), z) = ((a + shift, b + shift), on.z);
    [[a.0, a.1, z], [b.0, b.1, z]]
}

/// The line of edge `k` of roof `id` a fascia with its origin `at` would run along, straight stretch by stretch: a level eave's
/// one, or a gable's, one for each pitch. Empty where it can carry none.
pub fn edge_line(m: &Model, id: Id, k: usize, at: FasciaAt) -> Vec<[P3; 2]> {
    edge_lines(m, id).iter().filter(|l| (l.edge, l.at) == (k, at)).map(|l| l.line).collect()
}

fn stretches(lines: &[Vec<P3>]) -> Vec<[P3; 2]> {
    lines.iter().flat_map(|l| l.windows(2).map(|w| [w[0], w[1]])).collect()
}

/// The line of a level eave or a gable's edge nearest pixel `at` of a view as `sight` sees it (a 3D view by its camera, a section
/// or an elevation cut to what it shows), within `within` pixels, of the roofs `shown`: the
/// roof's id, the edge's number and the line on its edge ([`ORIGINS`]: its underside or its top, as Revit's two edges),
/// what the Fascia tool picks there. Of two as near, the nearer the camera.
pub fn eave_at(
    m: &Model,
    sight: impl Into<Sight>,
    at: (f64, f64),
    within: f64,
    shown: &dyn Fn(Id) -> bool,
) -> Option<(Id, usize, FasciaAt)> {
    let sight = sight.into();
    let mut best: Option<(f64, f64, Id, usize, FasciaAt)> = None;
    for rid in m.rare("roof") {
        let Some(Element::Roof(r)) = m.elements.get(rid).filter(|_| shown(rid)) else { continue };
        // Which edges the view sees from outside the roof ([`Sight::faces`]): a 3D view takes them all.
        let sides = |((a, b), turned)| sight.faces(outward(if turned { (b, a) } else { (a, b) }));
        let faces: Vec<bool> = if sight.is_cut() { r.edges().zip(turned(r)).map(sides).collect() } else { Vec::new() };
        for EdgeLine { edge: k, at: line, line: ends, .. } in edge_lines(m, rid).iter().copied() {
            let Some([p, q]) = sight.line(ends).filter(|_| faces.get(k).copied().unwrap_or(true)) else { continue };
            let (a, b, c) = (P2(p.0, p.1), P2(q.0, q.1), P2(at.0, at.1));
            let gap = crate::geom::dist_to_segment(c, a, b);
            let near = p.2.max(q.2);
            if gap <= within && best.is_none_or(|(bg, bn, ..)| gap < bg - 0.5 || (gap <= bg + 0.5 && near > bn)) {
                best = Some((gap, near, rid, k, line));
            }
        }
    }
    best.map(|(.., id, k, line)| (id, k, line))
}

/// How near an edge, in pixels, the cursor is right on it: it is the edge meant, whichever the run is on.
const RIGHT_ON: f64 = 3.0;

/// Whether a click at pixel `at`, which found the edge `found`, goes to the edge `same` of that eave instead, the one the run
/// is on: not where the cursor is right on `found`, nor where `same` is far off (three times the reach `within`).
pub(crate) fn keeps_to(sight: &Sight, at: (f64, f64), within: f64, found: &[[P3; 2]], same: &[[P3; 2]]) -> bool {
    let gap = |line: &[[P3; 2]]| {
        let gaps = line.iter().map(|s| {
            let [p, q] = s.map(|p| sight.project(p));
            crate::geom::dist_to_segment(P2(at.0, at.1), P2(p.0, p.1), P2(q.0, q.1))
        });
        gaps.fold(f64::NAN, f64::min)
    };
    // A line that doesn't project (NaN) is on neither side.
    gap(found) > RIGHT_ON && gap(same) <= 3.0 * within
}

/// What a click at pixel `at` hangs a fascia of type `type_name` from: the eave [`eave_at`] finds, but on the line of it the
/// fascia `current` the clicks go on with is on, and with none on its underside, so that the fascias of neighbouring eaves
/// meet at the corner. Right on its other line, or where that line has a fascia of the type already, which the click takes
/// off, it is the line found.
pub fn eave_for(
    m: &Model,
    sight: impl Into<Sight>,
    at: (f64, f64),
    within: f64,
    shown: &dyn Fn(Id) -> bool,
    type_name: &str,
    current: Option<(Id, crate::ids::Guid)>,
) -> Option<(Id, usize, FasciaAt)> {
    let sight = sight.into();
    let (id, k, line) = eave_at(m, sight, at, within, shown)?;
    let found = Some((id, k, line));
    let Some(Element::Roof(r)) = m.elements.get(id) else { return found };
    let run = current.filter(|(roof, _)| *roof == id).and_then(|(_, guid)| r.fascias.iter().find(|f| f.guid == guid));
    let same = run.filter(|f| f.type_name == type_name).map_or(FasciaAt::Bottom, |f| f.at);
    let has = r.fascias.iter().any(|f| f.type_name == type_name && f.at == line && f.edges.contains(&k));
    if same == line || has {
        return found;
    }
    let keeps = keeps_to(&sight, at, within, &edge_line(m, id, k, line), &edge_line(m, id, k, same));
    if keeps { Some((id, k, same)) } else { found }
}

/// Edges `edges` of roof `old`, numbered again for `new`, the same roof after a command changed its footprint. Where the
/// footprint has as many edges as it had and the command moved it (moved, turned, mirrored, a point dragged), the same
/// numbers, so a fascia travels with its edge. Where the command gave the outline again (`redrawn`: Edit Boundary, a
/// boundary set), by where they lie: an edge keeps its number while the edge of that number still lies along it or none
/// does, and else takes the edge along it now (the same outline given from another line). Where the count changed, each
/// takes every new edge along it (both halves of one cut in two, one edge for two made one), and one that is gone is left
/// out. Gutters and anything else that names a roof's edges by number keeps them with it.
pub fn remap_edges(old: &Roof, new: &Roof, edges: &[usize], redrawn: bool) -> Vec<usize> {
    let was: Vec<(P2, P2)> = old.edges().collect();
    let now: Vec<(P2, P2)> = new.edges().collect();
    if was.len() == now.len() && !redrawn {
        return edges.to_vec();
    }
    // Whether `(c, d)` lies along `(a, b)`: on its line, and overlapping it.
    let along = |(a, b): (P2, P2), (c, d): (P2, P2)| {
        let len = a.dist(b);
        if len <= TOL {
            return false;
        }
        let u = (b - a) * (1.0 / len);
        let off = |p: P2| ((p - a).0 * u.1 - (p - a).1 * u.0).abs();
        let at = |p: P2| (p - a).0 * u.0 + (p - a).1 * u.1;
        let (s, t) = (at(c).min(at(d)), at(c).max(at(d)));
        off(c) <= TOL && off(d) <= TOL && t > TOL && s < len - TOL && t - s > TOL
    };
    let mut out: Vec<usize> = Vec::new();
    for &k in edges {
        let Some(&e) = was.get(k) else { continue };
        // Either lies along the other: a half of the edge, or the edge it is now a part of.
        let found: Vec<usize> = now.iter().enumerate().filter(|(_, n)| along(e, **n) || along(**n, e)).map(|(i, _)| i).collect();
        let found = if was.len() != now.len() {
            found
        } else if found.is_empty() || found.contains(&k) {
            vec![k]
        } else {
            found
        };
        for i in found {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    out
}

/// `fascias` of a roof whose edges are numbered again as it follows its walls: `from` says, for each edge now, which it was.
/// Each keeps to its own; one left on none goes, and an edge two came to that are the same fascia is the first's.
pub(crate) fn carried(fascias: &[Fascia], from: &[Vec<usize>]) -> Vec<Fascia> {
    carried_edges(fascias, from, |f| &f.edges, Fascia::same).map(|(f, edges)| Fascia { edges, ..f.clone() }).collect()
}

/// What [`carried`] makes of anything that names a roof's `edges` by number, a gutter too: each of `all` left on some with its
/// edges now, an edge the first's of two that are the `same`.
pub(crate) fn carried_edges<'a, T>(
    all: &'a [T],
    from: &[Vec<usize>],
    edges_of: impl Fn(&T) -> &Vec<usize>,
    same: impl Fn(&T, &T) -> bool,
) -> impl Iterator<Item = (&'a T, Vec<usize>)> {
    let mut out: Vec<(&T, Vec<usize>)> = Vec::with_capacity(all.len());
    for f in all {
        // In the order it names them, as it had them.
        let mut edges: Vec<usize> = Vec::new();
        for k in edges_of(f) {
            for (j, _) in from.iter().enumerate().filter(|(_, was)| was.contains(k)) {
                if !edges.contains(&j) && !out.iter().any(|(o, on)| same(o, f) && on.contains(&j)) {
                    edges.push(j);
                }
            }
        }
        if !edges.is_empty() {
            out.push((f, edges));
        }
    }
    out.into_iter()
}

/// After a command: the fascias of each roof it changed the footprint of numbered again for its edges now
/// ([`remap_edges`], `redrawn` where the command gave a roof's outline again); a fascia left on none goes.
pub(crate) fn keep(s: &mut crate::engine::Session, before: &Model, redrawn: bool) {
    let changed: Vec<(Id, Roof)> = s
        .model
        .rare("roof")
        .into_iter()
        .filter_map(|id| {
            let Some(Element::Roof(now)) = s.model.elements.get(id) else { return None };
            let Some(Element::Roof(old)) = before.elements.get(id) else { return None };
            let moved = old.boundary != now.boundary || old.courtyards != now.courtyards;
            (moved && !now.fascias.is_empty()).then(|| (id, old.clone()))
        })
        .collect();
    let mut dropped = false;
    for (id, old) in changed {
        let Some(Element::Roof(now)) = s.model.elements.get(id) else { continue };
        let edges: Vec<Vec<usize>> = now.fascias.iter().map(|f| remap_edges(&old, now, &f.edges, redrawn)).collect();
        if now.fascias.iter().zip(&edges).all(|(f, e)| f.edges == *e) {
            continue;
        }
        if let Some(Element::Roof(r)) = s.model_mut().elements.get_mut(id) {
            for (f, e) in r.fascias.iter_mut().zip(edges) {
                f.edges = e;
            }
            let n = r.fascias.len();
            r.fascias.retain(|f| !f.edges.is_empty());
            dropped |= r.fascias.len() < n;
        }
    }
    // A fascia gone takes its id and GUID out of the library.
    if dropped && !s.model.library_in_step() {
        s.model_mut().sync_library();
    }
}

/// Why the project's fascia types can't be, if they can't: a profile that isn't a profile family of the project's, a type it
/// hasn't or one with no outline, a material the library hasn't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.fascia {
        let what = format!("fascia type `{name}`");
        let fam = m
            .families
            .get(&t.profile)
            .ok_or_else(|| format!("{what}: there's no family `{}`; load a profile family (`category: profile`) first", t.profile))?;
        if !fam.is_profile() {
            return Err(format!("{what}: `{}` isn't a profile family (`category: profile`)", t.profile));
        }
        if !fam.types.contains_key(&t.profile_type) {
            let names: Vec<&str> = fam.types.keys().map(String::as_str).collect();
            return Err(format!("{what}: profile `{}` has no type `{}` (there are: {})", t.profile, t.profile_type, names.join(", ")));
        }
        match fam.profile_regions(&t.profile_type, &Default::default()) {
            Ok(g) if !g.is_empty() => {}
            Ok(_) => {
                return Err(format!(
                    "{what}: profile `{}` type `{}` has no outline yet; draw its profile first",
                    t.profile, t.profile_type
                ));
            }
            Err(e) => return Err(format!("{what}: profile `{}` type `{}` doesn't make an outline: {e}", t.profile, t.profile_type)),
        }
        if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
            return Err(format!("{what}: material `{}` isn't in the library; add it with `material`", t.material));
        }
    }
    Ok(())
}

/// Why roof `r`'s fascias can't be, if they can't: too many, a number out of the model's limits, an edge named twice or
/// none, a profile that isn't a profile family of the project's or a type it hasn't, a material the library hasn't. An edge
/// that can carry no fascia now (the roof edited under it) is no error: that run isn't built until it can again.
pub(crate) fn check(m: &Model, r: &Roof, who: &str) -> Result<(), String> {
    if r.fascias.is_empty() {
        return Ok(());
    }
    if r.fascias.len() > MAX_FASCIAS {
        return Err(format!("{who}: it has {} fascias; a roof holds up to {MAX_FASCIAS}", r.fascias.len()));
    }
    for (i, f) in r.fascias.iter().enumerate() {
        let what = format!("{who} fascia {i}");
        for (k, v) in [("horizontal", f.horizontal), ("vertical", f.vertical)] {
            if !v.is_finite() || v.abs() > MAX_FASCIA_OFFSET {
                return Err(format!(
                    "{what}: `{k}` is an offset in mm from the roof's edge, -{MAX_FASCIA_OFFSET} to {MAX_FASCIA_OFFSET}, not {v}"
                ));
            }
        }
        // As in Revit, an eave takes the same fascia once: another type, or the same at another offset, is another fascia.
        if let Some((j, k)) = r.fascias[..i]
            .iter()
            .enumerate()
            .filter(|(_, o)| o.same(f))
            .find_map(|(j, o)| f.edges.iter().find(|k| o.edges.contains(k)).map(|k| (j, *k)))
        {
            return Err(format!("{what}: edge {k} has this fascia already (fascia {j}); add the edge to that one instead"));
        }
        if !f.angle.is_finite() || f.angle.abs() > MAX_FASCIA_ANGLE {
            return Err(format!("{what}: `angle` is in degrees, from -{MAX_FASCIA_ANGLE} to {MAX_FASCIA_ANGLE}, not {}", f.angle));
        }
        if !f.rake_cut_offset.is_finite() || f.rake_cut_offset.abs() > MAX_FASCIA_OFFSET {
            return Err(format!(
                "{what}: `rake_cut_offset` is a height in mm from the roof's corner, -{MAX_FASCIA_OFFSET} to {MAX_FASCIA_OFFSET}, not {}",
                f.rake_cut_offset
            ));
        }
        if let Some(l) = f.return_length.filter(|l| !(1.0..=MAX_RETURN).contains(l)) {
            return Err(format!(
                "{what}: `return_length` is in mm from the roof's corner, 1 to {MAX_RETURN}, or null for to the wall, not {l}"
            ));
        }
        if f.mark.chars().count() > crate::model::MAX_TEXT {
            return Err(format!("{what}: `mark` is at most {} characters", crate::model::MAX_TEXT));
        }
        if f.edges.is_empty() || f.edges.len() > crate::model::MAX_ROOF_POINTS {
            return Err(format!("{what}: it runs along 1 to {} of the roof's edges", crate::model::MAX_ROOF_POINTS));
        }
        for (n, k) in f.edges.iter().enumerate() {
            if f.edges[..n].contains(k) {
                return Err(format!("{what}: edge {k} is named twice"));
            }
        }
        if !m.types.fascia.contains_key(&f.type_name) {
            let names: Vec<&str> = m.types.fascia.keys().map(String::as_str).collect();
            let there = if names.is_empty() { "the project has none".to_string() } else { format!("there are: {}", names.join(", ")) };
            return Err(format!(
                "{what}: there's no fascia type `{}` ({there}); make one with `type {{category: fascia, name, profile, profile_type}}`, \
                 or `fascia_starters` for plain boards",
                f.type_name
            ));
        }
    }
    Ok(())
}
