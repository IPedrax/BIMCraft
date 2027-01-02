//! The 3D view: the model as solids (walls with their doors and windows cut out, floor slabs and
//! ceilings with the shafts through them cut out, door and window panels, columns, stairs' steps, roofs' slopes) in an axonometric projection, as Revit's default 3D view shows it. A
//! depth buffer keeps the nearest surface at each pixel; faces are shaded by how they turn to
//! the light, and an edge is drawn wherever the plane a pixel shows changes, so coplanar faces
//! (joined walls' tops, a face's triangles) read as one. The picture keeps which element each
//! pixel shows, for picking. Sections and elevations use the same pictures, clipped at their
//! line and in hidden line, and cut the same solids.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use crate::geom::{self, P2};
use crate::graphics::{Look, Phased, Plants, VisualStyle};
use crate::model::{Element, Id, Layer, Model, Oblique, TOL};
use crate::paint;
use crate::render::{PAPER, Rgb, clip};
use crate::stairs;
use crate::texture::Sampler;
use crate::walls::{self, Axis, Plane};

pub mod background;
pub mod gpu;

// Tests turn the pool off, on their own thread, to compare a picture drawn on every core with one drawn on one.
#[cfg(test)]
thread_local! {
    static SERIAL_RENDERING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Shared CPU rendering workers, bounded so background work leaves input and I/O capacity.
pub(crate) fn render_pool() -> Option<&'static rayon::ThreadPool> {
    #[cfg(test)]
    if SERIAL_RENDERING.with(|serial| serial.get()) {
        return None;
    }
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(1, usize::from).saturating_sub(1).clamp(1, 8);
        rayon::ThreadPoolBuilder::new().num_threads(n).thread_name(|n| format!("bimcraft-render-{n}")).build().ok()
    })
    .as_ref()
}

/// The smallest picture, in pixels, whose bands the render pool is asked to draw: below it the pool costs more than it saves.
/// Small windows and scenes asked for the pool before, and went without.
const POOL_PIXELS: usize = 64 * 64;

/// A model point in mm: x east, y north, z up.
pub type P3 = [f64; 3];

/// Revit's default 3D view looks from the south-east, from above.
pub const AZIMUTH: f64 = -45.0;
pub const ELEVATION: f64 = 30.0;
/// A military or cavalier oblique projection's defaults: its axis from horizontal, degrees, and the scale along its depth
/// (Cavalier) or height (Military), where 1 is true length and 0.5 a cabinet-like depth.
pub const OBLIQUE_ANGLE: f64 = 45.0;
pub const OBLIQUE_SCALE: f64 = 1.0;
pub const MIN_OBLIQUE_ANGLE: f64 = -360.0;
pub const MAX_OBLIQUE_ANGLE: f64 = 360.0;
pub const MIN_OBLIQUE_SCALE: f64 = 0.0;
pub const MAX_OBLIQUE_SCALE: f64 = 10.0;
/// The steepest the camera looks, degrees up or down: the top view straight down, the bottom view straight up. Its axes hold
/// there, its right being level whatever its elevation.
pub const STEEPEST: f64 = 90.0;
/// The largest picture, in px a side.
pub const MAX_SIDE: u32 = 4096;

/// How much of the view's pixels a processor picture is made from: all of them at rest, half of them on each axis while the
/// camera moves. A half picture is stretched over the view, so it covers the same model with a quarter of the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureScale {
    Full,
    Half,
}

impl PictureScale {
    /// The picture's size for a view of `(w, h)` pixels: the same, or half, at least one pixel a side.
    pub fn size(self, (w, h): (u32, u32)) -> (u32, u32) {
        match self {
            PictureScale::Full => (w.max(1), h.max(1)),
            PictureScale::Half => ((w / 2).max(1), (h / 2).max(1)),
        }
    }

    /// Whether this is the view's own size.
    pub fn is_full(self) -> bool {
        self == PictureScale::Full
    }

    /// `cam` looking at the same model through the same lens, but taking a picture of this scale's size.
    fn camera(self, cam: &Camera) -> Camera {
        if self.is_full() {
            return *cam;
        }
        let (w, h) = self.size((cam.width, cam.height));
        let mut scaled = cam.sized(w, h, cam.lens);
        // A parallel camera's scale is pixels per mm, so a smaller picture must take fewer pixels per mm; `sized` keeps it.
        if cam.focal().is_none() {
            scaled.scale = cam.scale * f64::from(w) / f64::from(cam.width.max(1));
        }
        scaled
    }
}
/// Where faces meet.
pub const EDGE: Rgb = Rgb(48, 48, 48);
/// What a level's plane is outlined in.
const DATUM: Rgb = Rgb(60, 100, 150);
const WALL: Rgb = Rgb(236, 236, 232);
const SLAB: Rgb = Rgb(214, 214, 210);
/// A curb with no material of its own: concrete's grey.
const CURB: Rgb = Rgb(186, 186, 182);
/// A stair's headroom, the room clear over it, seen through.
const HEADROOM: Rgb = Rgb(110, 165, 230);
const DOOR: Rgb = Rgb(198, 168, 128);
const GLASS: Rgb = Rgb(166, 200, 228);
const ROOF: Rgb = Rgb(176, 118, 96);
const CEILING: Rgb = Rgb(244, 242, 236);
const MASS: Rgb = Rgb(158, 190, 224);
const RAIL: Rgb = Rgb(120, 122, 128);
/// A beam, a footing, a structural column made of nothing the library has.
const STRUCTURE: Rgb = Rgb(182, 184, 190);
/// Steel, darker than the concrete round it.
const REBAR: Rgb = Rgb(92, 96, 104);
/// Insulation of no material, a glass wool's yellow.
const INSULATION: Rgb = Rgb(236, 224, 160);
/// A component's form made of nothing the library has.
const COMPONENT: Rgb = Rgb(214, 204, 188);
/// What may be built on a property, seen through.
const BUILDABLE: Rgb = Rgb(96, 170, 120);

/// Room around a fitted model, px.
const MARGIN: f64 = 30.0;

/// How a 3D view draws its edges and shadows, as Revit's Graphic Display Options: the lines where its surfaces meet (in
/// Shaded; Hidden Line always draws them), a silhouette `silhouette` px wide round what stands in front of what is further off
/// or of nothing (0 for none), and ambient shadows, the soft dark where faces meet inside a corner.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayOptions {
    #[serde(default = "shown")]
    pub edges: bool,
    #[serde(default, skip_serializing_if = "is_none")]
    pub silhouette: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambient_shadows: bool,
    /// Eye-dome lighting: a scan's points shaded where they lie behind their neighbours on the screen, so its edges read without
    /// normals (Boucheny's, as Potree and CloudCompare draw it). On unless turned off, as theirs is: a file says so only when off.
    #[serde(default = "shown", skip_serializing_if = "is_shown")]
    pub eye_dome: bool,
    /// Cast shadows (`view3d/shadow.rs`): what stands between the view's light and a face darkens it. Off unless turned
    /// on, and nothing is cast by the viewer's light.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cast_shadows: bool,
    /// Where its light comes from (`view3d/light.rs`): the viewer's unless set, and a file says so only then.
    #[serde(default, skip_serializing_if = "light::Light::is_viewer")]
    pub light: light::Light,
}

fn shown() -> bool {
    true
}

fn is_shown(on: &bool) -> bool {
    *on
}

fn is_none(px: &u32) -> bool {
    *px == 0
}

impl Default for DisplayOptions {
    fn default() -> DisplayOptions {
        DisplayOptions {
            edges: true,
            silhouette: 0,
            ambient_shadows: false,
            eye_dome: true,
            cast_shadows: false,
            light: light::Light::Viewer,
        }
    }
}

impl DisplayOptions {
    pub fn is_default(&self) -> bool {
        *self == DisplayOptions::default()
    }
}

/// The widest silhouette, px.
pub const MAX_SILHOUETTE: u32 = 10;
/// How far apart in depth two neighbouring pixels on different planes must be for a silhouette between them: four pixels'
/// worth, more than the slope of any face but one seen nearly edge on.
const OUTLINE_GAP: f64 = 4.0;
/// Where ambient shadows look round a pixel for what rises toward the eye about it: the pixels across from each other at
/// these offsets, on four lines through it at two reaches (the card's `AMBIENT` is the same).
const AMBIENT: [(i32, i32); 8] = [(12, 0), (0, 12), (8, 8), (8, -8), (6, 0), (0, 6), (4, 4), (4, -4)];
/// A neighbour further off in depth than this many pixels' worth a pixel is on something else (in front, or behind), not
/// the corner the pixel is in.
const AMBIENT_REACH: f64 = 4.0;
/// How dark the deepest ambient shadow is: the share of the light it takes.
const AMBIENT_DARK: f64 = 0.6;

pub(crate) fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(crate) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { mul(a, 1.0 / l) } else { [0.0; 3] }
}

/// A triangle of an element's surface; on a curved one, which (its element's, and which of its
/// curved surfaces: a wall's outside or inside, a component's by its first triangle's place in the
/// scene), so the facets read as one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tri {
    pub(crate) p: [P3; 3],
    owner: Id,
    color: Rgb,
    /// The skin of its material ([`skin`]): in the low 22 bits the texture over its colour, one more than where the material
    /// is in the library, 0 for none; in the next 2 the part of a curtain wall it is of ([`part_of`]), 0 for none; in the high
    /// 8, how see-through the material is, percent, and in the highest whether it is in its system's colour ([`SYSTEM`]).
    tex: u32,
    pub(crate) curve: Option<(Id, usize)>,
    /// The flat face of its element's mesh it is a triangle of, as `facets` numbers one; none on a curved surface, which
    /// `curve` names, and none where the mesh gave it no face. Two faces in one plane are two, so what a pick and a work plane
    /// take is the face clicked, not every triangle lying level with it.
    face: Option<u32>,
    /// Its form's Visibility Settings, packed with its component's x axis ([`crate::family::visibility::packed`]); 0 for
    /// anything drawn in every view.
    vis: u32,
    /// What part of its element it is, where the element has parts a view shows apart (a stair's: [`StairPart::tag`]);
    /// 0, the whole.
    part: u8,
    /// Where it is of a component's face painted (its own paint in the project, the whole component's, or its family's),
    /// one more than where that material is in the library; 0, unpainted. What a section's picture reads of the frontmost
    /// triangle to draw the face's surface pattern. It lies in what was the struct's padding: a triangle is no bigger.
    paint: u32,
}

impl Default for Tri {
    fn default() -> Tri {
        Tri { p: [[0.0; 3]; 3], owner: 0, color: Rgb(0, 0, 0), tex: 0, curve: None, face: None, vis: 0, part: 0, paint: 0 }
    }
}

/// The bits of a skin that hold the texture.
const TEXTURE: u32 = 0x003f_ffff;
/// The bits of a skin that say which part of a curtain wall it is on, so a view hides and paints panels and mullions apart
/// though the triangle's owner is their wall, at no cost to a triangle's size.
const PART: u32 = 0x00c0_0000;
const PANEL: u32 = 0x0040_0000;
const MULLION: u32 = 0x0080_0000;
/// Both part bits together: no curtain wall part, but a floor layer marked demolished in the
/// phase the scene was built for. Only that layer's triangles carry it, so a view paints the
/// layer with the demolished override and the rest of the floor as it stands — never the whole
/// floor for one layer coming down.
const DEMOLISHED_LAYER: u32 = PART;
/// A run or a fitting in its system's colour, which its edges take too where a view draws lines alone ([`Tri::edge`]): the
/// skin's high bit, which how see-through it is (0 to 100) never reaches.
const SYSTEM: u32 = 0x8000_0000;

/// The part of a curtain wall a skin is on, if any.
fn part_of(tex: u32) -> Option<crate::curtain::PartKind> {
    match tex & PART {
        PANEL => Some(crate::curtain::PartKind::Panel),
        MULLION => Some(crate::curtain::PartKind::Mullion),
        _ => None,
    }
}

impl Tri {
    /// The texture over its colour, 0 for none.
    fn texture(&self) -> u32 {
        self.tex & TEXTURE
    }

    /// How see-through its material makes it, percent.
    fn clearness(&self) -> u8 {
        ((self.tex & !SYSTEM) >> 24).min(100) as u8
    }

    /// How see-through it is in `look`: as much as its material, or the view makes it, whichever is more. A view's own
    /// override counts only where it changes the picture.
    pub(crate) fn alpha(&self, look: &Look) -> u8 {
        let view = if look.is_plain() { 0 } else { look.transparency_of(self.curtain_part(), self.owner) };
        let demolished = if self.demolished_layer() && !look.is_plain() { look.demolished().map_or(0, |o| o.transparency) } else { 0 };
        let new = if self.new_layer() && !look.is_plain() { look.new_work().map_or(0, |o| o.transparency) } else { 0 };
        self.clearness().max(view).max(demolished).max(new)
    }

    /// Whether it is of a floor layer marked demolished in the scene's phase.
    fn demolished_layer(&self) -> bool {
        self.tex & PART == DEMOLISHED_LAYER
    }

    /// Whether it is of a finish layer new in the scene's phase.
    fn new_layer(&self) -> bool {
        self.vis & crate::family::visibility::NEW_LAYER != 0
    }

    /// The part of a curtain wall it is of, if any.
    fn curtain_part(&self) -> Option<crate::curtain::PartKind> {
        part_of(self.tex)
    }

    /// Whether `look` draws it: its element and the part of it it is (a stair's, by its tag), and if it's a curtain wall's
    /// part, that part.
    fn seen_in(&self, look: &Look) -> bool {
        look.shows_part(self.owner, self.part)
            && look.forms_show(self.vis, false)
            && self.curtain_part().is_none_or(|k| look.shows_curtain_part(k))
            // A demolished layer where the phase filter doesn't display demolished work: the
            // layer alone is left out, the floor under it stands.
            && !(self.demolished_layer() && look.demolished().is_none())
            // A new layer where the filter doesn't display new work: left out alike.
            && !(self.new_layer() && look.new_work().is_none())
    }

    /// The colour `look` shades it in: a demolished layer's in the demolished override's fill,
    /// under whatever fill the view gives the floor itself.
    fn surface(&self, look: &Look) -> Rgb {
        let status = if self.demolished_layer() {
            look.demolished()
        } else if self.new_layer() {
            look.new_work()
        } else {
            None
        };
        if let Some(o) = status
            && !look.filled(self.owner)
            && let Some([r, g, b]) = o.projection.fill.or(o.projection.color)
        {
            let c = Rgb(r, g, b);
            return if o.halftone || look.halftone(self.owner) { look.fade().apply(c) } else { c };
        }
        look.surface_of(
            self.curtain_part(),
            self.owner,
            look.bloom_of(self.owner, self.part).map_or(self.color, |f| crate::site::season::tint(self.color, f)),
        )
    }

    /// Whose projection its edges are: its element's, and the row of Visibility/Graphics its part has.
    fn projected_key(&self) -> ProjectedKey {
        use crate::graphics::{RAILING_SUBS, STAIR_SUBS, StairPart, part_row};
        let railing = || RAILING_SUBS.get(usize::from(self.part).checked_sub(STAIR_SUBS.len() + 1)?).copied();
        let sub = self.curtain_part().map(part_row).or(StairPart::of_tag(self.part).map(StairPart::key)).or_else(railing);
        (self.owner, sub)
    }

    /// The colour of its edges in `look`: a demolished layer's in the demolished override's line
    /// colour, under whatever the view gives the floor itself. Else dark unless the view says; with `lines`, in a picture of
    /// lines alone (hidden line, wireframe, a section's), a run's or a fitting's its system's colour, as in plan.
    fn edge(&self, look: &Look, lines: bool) -> Rgb {
        let base = if lines && self.tex & SYSTEM != 0 { self.color } else { EDGE };
        let status = if self.demolished_layer() {
            look.demolished()
        } else if self.new_layer() {
            look.new_work()
        } else {
            None
        };
        if let Some(o) = status
            && let Some([r, g, b]) = o.projection.color
            && look.edge(self.owner, base) == base
        {
            let c = Rgb(r, g, b);
            return if o.halftone || look.halftone(self.owner) { look.fade().apply(c) } else { c };
        }
        look.sub_edge(self.owner, self.part).unwrap_or_else(|| look.edge_of(self.curtain_part(), self.owner, base))
    }
}

/// A wall's plan frame: its start, along it, and square to it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    o: P2,
    u: P2,
    n: P2,
}

impl Frame {
    /// A box from `a.0` to `a.1` along, `c.0` to `c.1` across and `z.0` to `z.1` up.
    fn cuboid(&self, out: &mut Vec<Tri>, owner: Id, (color, tex): (Rgb, u32), a: (f64, f64), c: (f64, f64), z: (f64, f64)) {
        let at = |a: f64, c: f64, z: f64| {
            let p = self.o + self.u * a + self.n * c;
            [p.0, p.1, z]
        };
        let v = [
            at(a.0, c.0, z.0),
            at(a.1, c.0, z.0),
            at(a.1, c.1, z.0),
            at(a.0, c.1, z.0),
            at(a.0, c.0, z.1),
            at(a.1, c.0, z.1),
            at(a.1, c.1, z.1),
            at(a.0, c.1, z.1),
        ];
        for [i, j, k, l] in [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]] {
            out.push(Tri { p: [v[i], v[j], v[k]], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
            out.push(Tri { p: [v[i], v[k], v[l]], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
        }
    }
}

/// A solid of the model: a box (a door's leaf, a window's glass, a stair's step); a slab: a flat
/// face, level or sloped, and what lies up to `rise` mm above it (a floor, a column, a roof's
/// slope); a prism: a ring in plan from one plane up to another (a wall's part; of a curved wall,
/// with its centre and its centre line's radius, its faces being one surface each); or triangles
/// (a component's form, which sections show and don't cut; a round run's tube, convex, which they do, as `cut` says): a round
/// one's sides, past `caps`, are one curved surface; any other's facets that turn little where they meet are ([`facets`]). A
/// `shared` round mesh shades and draws as one surface with the other strips of a lofted curved wall. On a straight wall,
/// `shared` joins a cut piece's flat faces to the uncut pieces by plane. Its curved reveals keep their own surfaces.
#[derive(Clone, PartialEq)]
pub(crate) enum Solid {
    Box {
        owner: Id,
        color: Rgb,
        tex: u32,
        frame: Frame,
        a: (f64, f64),
        c: (f64, f64),
        z: (f64, f64),
    },
    Slab {
        owner: Id,
        color: Rgb,
        tex: u32,
        face: Vec<P3>,
        rise: f64,
        vis: u32,
    },
    Prism {
        owner: Id,
        color: Rgb,
        tex: u32,
        ring: Vec<P2>,
        bottom: Plane,
        top: Plane,
        curve: Option<(P2, f64)>,
        part: u8,
        vis: u32,
    },
    /// `details` carries per-triangle paint or an analytic surface for a wall sweep.
    Mesh {
        owner: Id,
        color: Rgb,
        tex: u32,
        tris: Vec<[P3; 3]>,
        caps: usize,
        round: bool,
        shared: bool,
        cut: bool,
        vis: u32,
        part: u8,
        details: Option<Arc<MeshDetails>>,
        /// Its triangles past `caps` are one face, each shaded flat: a toposolid's top without Smooth Shading, whose folds
        /// show in its shading and draw as lines only as its Folding Lines ([`strokes_of_element`]), never as edges.
        flat_top: bool,
    },
}

#[derive(PartialEq)]
pub(crate) enum MeshDetails {
    /// Per-triangle colour, texture and material override ([`Tri::paint`]).
    Paint(Vec<(Rgb, u32, u32)>),
    Sweep(Box<walls::sweeps::cuts::ArcSweep>),
    /// Of a piece cut out of a curved wall, each triangle's curved surface as [`curve_tag`] writes it, 0 on a flat one: the
    /// wall's strips, each cut by itself, still make one face, with no line where one meets the next.
    Curves(Vec<u32>),
    /// Of a piece that stronger materials cut ([`weave`]): which layer of its element it is, none of one that has none, and
    /// each triangle's curved surface as [`MeshDetails::Curves`] has it, nothing where all are flat.
    Skin {
        layer: Option<usize>,
        curves: Vec<u32>,
    },
}

/// The first number of a curved surface that a void leaves in a wall, past any triangle's place in an element's mesh.
const VOID_CURVES: usize = usize::MAX / 2;

/// A curved surface's number in its element ([`Tri::curve`]) as a tag cutting carries ([`crate::csg::subtract_tagged`]): a
/// curved wall's inside 1 and its outside 2 (a wall's prism numbers them 0 and 1: [`Solid::tris`]), a void's from 3 on; 0 is none.
fn curve_tag(curve: Option<(Id, usize)>) -> u32 {
    match curve {
        Some((_, k)) if k < 2 => k as u32 + 1,
        Some((_, k)) => k.checked_sub(VOID_CURVES).and_then(|k| u32::try_from(k).ok()).unwrap_or(0),
        None => 0,
    }
}

/// The number [`curve_tag`] wrote `tag` for.
fn tagged_curve(tag: u32) -> Option<usize> {
    match tag {
        0 => None,
        1 | 2 => Some(tag as usize - 1),
        _ => VOID_CURVES.checked_add(tag as usize),
    }
}

/// The curved surfaces of a piece's triangles, where it is one cut out of a curved wall.
fn curves_of(details: Option<&MeshDetails>) -> &[u32] {
    match details {
        Some(MeshDetails::Curves(curves) | MeshDetails::Skin { curves, .. }) => curves,
        _ => &[],
    }
}

/// `curves` for the piece they are of; none where it had none to begin with.
fn curved(curves: Vec<u32>) -> Option<Arc<MeshDetails>> {
    curves.iter().any(|c| *c != 0).then(|| Arc::new(MeshDetails::Curves(curves)))
}

/// Triangles, each with its curved surface's tag.
type Tagged = (Vec<[P3; 3]>, Vec<u32>);

/// Closed mesh `tris` parted by closed mesh `slab`: what lies in it and what lies out of it, each triangle keeping its tag, or
/// `slab`'s where that cut it.
fn parted(
    tris: &[[P3; 3]],
    tags: &[u32],
    (slab, slab_tags): (&[[P3; 3]], &[u32]),
    meter: &mut crate::csg::Meter,
) -> Result<(Tagged, Tagged), String> {
    let outside = crate::csg::subtract_tagged(tris, tags, slab, slab_tags, meter)?;
    let inside = if outside.0.is_empty() {
        (tris.to_vec(), tags.to_vec())
    } else {
        crate::csg::subtract_tagged(tris, tags, &outside.0, &outside.1, meter)?
    };
    Ok((inside, outside))
}

/// The colour and texture of each triangle of family piece `piece`, where its form paints some of its faces: a painted
/// face's in its material's, the rest in `own`. None where none is painted.
fn piece_skins(m: &Model, piece: &crate::family::Piece, own: (Rgb, u32)) -> Option<Arc<MeshDetails>> {
    if piece.paint.is_empty() || piece.faces.len() != piece.tris.len() {
        return None;
    }
    let looks: Vec<Option<(Rgb, u32)>> =
        piece.paint.iter().map(|name| m.materials.get(name).map(|x| (Rgb(x.color[0], x.color[1], x.color[2]), skin(m, name)))).collect();
    if looks.iter().all(Option::is_none) {
        return None;
    }
    let (r, t) = own;
    Some(Arc::new(MeshDetails::Paint(
        piece.faces.iter().map(|k| looks.get(*k as usize).copied().flatten().map_or((r, t, 0), |(c, x)| (c, x, 0))).collect(),
    )))
}

impl Scene {
    /// How many triangles it has.
    pub(crate) fn triangles(&self) -> u32 {
        u32::try_from(self.tris.len()).unwrap_or(u32::MAX)
    }

    /// What triangle `i` is a part of, if it has one.
    pub(crate) fn face_of(&self, i: u32) -> Option<TriFace> {
        let t = self.tris.get(i as usize)?;
        Some(TriFace {
            owner: t.owner,
            corners: t.p,
            plane: self.planes.get(i as usize).copied()?,
            face: self.faces.get(i as usize).unwrap_or(""),
            paint: t.paint,
            curved: t.curve.is_some(),
            trim: t.vis & crate::family::visibility::SWEEP != 0 || crate::family::visibility::framing(t.vis) == Some(true),
        })
    }
}

/// A triangle of a scene as part of its element: the element, its corners, the number of its plane, the face it is on as
/// paint names it, the material it is painted as a component's face ([`Tri::paint`]), whether it is of a curved surface, and
/// whether it is a wall's sweep, a roof's fascia or a framing member.
pub(crate) struct TriFace {
    pub(crate) owner: Id,
    pub(crate) corners: [P3; 3],
    pub(crate) plane: u32,
    pub(crate) face: &'static str,
    pub(crate) paint: u32,
    pub(crate) curved: bool,
    pub(crate) trim: bool,
}

/// A flat face a section's picture shows whose material has a surface pattern: its element, where the material is in the
/// library, and its triangles.
#[derive(Clone, Debug)]
pub(crate) struct PatternedFace {
    pub(crate) owner: Id,
    pub(crate) material: u32,
    pub(crate) tris: Vec<[P3; 3]>,
}

/// The patterned faces a picture shows, and which of them each value of its `hit` is of.
#[derive(Debug, Default)]
pub(crate) struct Surfaces {
    pub(crate) list: Vec<PatternedFace>,
    pub(crate) of: HashMap<u32, u32>,
}

/// The patterned faces of a card's scene, and which each element's plane is.
pub(crate) type PlaneSurfaces = (Vec<PatternedFace>, HashMap<(Id, u32), u32>);

/// One more than where material `name` is in the library; 0 where it isn't.
fn ordinal(m: &Model, name: &str) -> u32 {
    m.materials.keys().position(|k| k == name).map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
}

/// The colour and texture of each triangle of component `c`'s piece `piece`, and the material it is painted: a face the
/// project paints in its material, else the whole component's `all`, else the family's paint, else `own` (and 0). None where
/// nothing of it is painted. [`painted`] leaves components to this.
fn component_skins(m: &Model, c: &crate::model::Component, piece: &crate::family::Piece, own: (Rgb, u32)) -> Option<Arc<MeshDetails>> {
    let look = |name: &str| m.materials.get(name).map(|x| (Rgb(x.color[0], x.color[1], x.color[2]), skin(m, name), ordinal(m, name)));
    // Surfaces created by a project void have no family face key. Only the whole occurrence's
    // paint can cover them, just as on a piece without any face tags.
    let all = c.params.get(paint::KEY).and_then(|p| p.get("all")).and_then(serde_json::Value::as_str).and_then(look);
    if piece.faces.len() != piece.tris.len() {
        return Some(Arc::new(MeshDetails::Paint(vec![all?; piece.tris.len()])));
    }
    let names = crate::paint::piece_paint(c, piece);
    let looks: Vec<Option<(Rgb, u32, u32)>> = names.iter().map(|n| n.as_deref().and_then(look)).collect();
    if all.is_none() && looks.iter().all(Option::is_none) {
        return None;
    }
    let fallback = all.unwrap_or((own.0, own.1, 0));
    Some(Arc::new(MeshDetails::Paint(piece.faces.iter().map(|k| looks.get(*k as usize).copied().flatten().unwrap_or(fallback)).collect())))
}

/// Retained geometry with per-snapshot appearance. Copying prepared work shares
/// triangle/outline storage; applying paint happens only when making a scene.
#[derive(Clone)]
pub(crate) enum Prepared {
    Owned(Solid),
    Shared { geometry: Arc<Solid>, paint: Option<(Rgb, u32)> },
}

impl From<Solid> for Prepared {
    fn from(solid: Solid) -> Self {
        Self::Owned(solid)
    }
}

impl std::ops::Deref for Prepared {
    type Target = Solid;
    fn deref(&self) -> &Solid {
        match self {
            Self::Owned(solid) => solid,
            Self::Shared { geometry, .. } => geometry,
        }
    }
}

impl Prepared {
    /// Whether it is `solid`, painted as it is.
    pub(crate) fn is(&self, solid: &Solid) -> bool {
        match self {
            Self::Owned(own) => own == solid,
            Self::Shared { geometry, paint: None } => **geometry == *solid,
            Self::Shared { .. } => self.painted() == *solid,
        }
    }

    fn painted(&self) -> Solid {
        let mut solid = (**self).clone();
        if let Self::Shared { paint: Some((color, tex)), .. } = self {
            match &mut solid {
                Solid::Box { color: c, tex: t, .. }
                | Solid::Slab { color: c, tex: t, .. }
                | Solid::Prism { color: c, tex: t, .. }
                | Solid::Mesh { color: c, tex: t, .. } => (*c, *t) = (*color, *tex),
            }
        }
        solid
    }
}

/// Preserve the uncached renderer's original contiguous storage. Cached preparation
/// may mix owned and shared geometry without converting the full oracle's buffer.
pub(crate) enum PreparedSolids {
    Owned(Vec<Solid>),
    Cached(Vec<Prepared>),
}

impl PreparedSolids {
    fn slices(&self, range: std::ops::Range<usize>) -> (&[Solid], &[Prepared]) {
        match self {
            Self::Owned(solids) => (solids.get(range).unwrap_or_default(), &[]),
            Self::Cached(solids) => (&[], solids.get(range).unwrap_or_default()),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Owned(solids) => solids.len(),
            Self::Cached(solids) => solids.len(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Solid> {
        self.in_range(0..self.len())
    }

    /// Where element `id`'s are, they being in the order of the elements that own them.
    pub(crate) fn of_owner(&self, id: Id) -> std::ops::Range<usize> {
        fn of<T>(v: &[T], owner: impl Fn(&T) -> Id, id: Id) -> std::ops::Range<usize> {
            v.partition_point(|s| owner(s) < id)..v.partition_point(|s| owner(s) <= id)
        }
        match self {
            Self::Owned(v) => of(v, Solid::owner, id),
            Self::Cached(v) => of(v, |p| p.owner(), id),
        }
    }

    /// Each of `edits` made: the solids in its range, the ranges in order and apart, replaced by its own.
    pub(crate) fn splice(&mut self, edits: Vec<(std::ops::Range<usize>, Vec<Solid>)>) {
        fn splice<T>(v: &mut Vec<T>, edits: Vec<(std::ops::Range<usize>, Vec<Solid>)>, make: impl Fn(Solid) -> T) {
            // As many as there were, each in place.
            if edits.iter().all(|(r, new)| r.len() == new.len()) {
                for (r, new) in edits {
                    for (slot, s) in v.get_mut(r).unwrap_or_default().iter_mut().zip(new) {
                        *slot = make(s);
                    }
                }
                return;
            }
            // Else all moved once into a list of the new length.
            let grown: usize = edits.iter().map(|(_, new)| new.len()).sum();
            let old = std::mem::take(v);
            let mut out = Vec::with_capacity(old.len() + grown);
            let (mut it, mut at) = (old.into_iter(), 0);
            for (r, new) in edits {
                out.extend(it.by_ref().take(r.start.saturating_sub(at)));
                it.by_ref().take(r.len()).for_each(drop);
                out.extend(new.into_iter().map(&make));
                at = r.end.max(at);
            }
            out.extend(it);
            *v = out;
        }
        match self {
            Self::Owned(v) => splice(v, edits, |s| s),
            Self::Cached(v) => splice(v, edits, Prepared::Owned),
        }
    }

    /// Whether those in `range` are `solids`.
    pub(crate) fn are(&self, range: std::ops::Range<usize>, solids: &[Solid]) -> bool {
        let (owned, cached) = self.slices(range);
        if !owned.is_empty() {
            return owned == solids;
        }
        cached.len() == solids.len() && cached.iter().zip(solids).all(|(p, s)| p.is(s))
    }

    pub(crate) fn in_range(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = &Solid> {
        let (owned, cached) = self.slices(range);
        owned.iter().chain(cached.iter().map(|s| &**s))
    }

    pub(crate) fn painted(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = Solid> {
        let (owned, cached) = self.slices(range);
        owned.iter().cloned().chain(cached.iter().map(Prepared::painted))
    }
}

mod caps;
pub mod face_align;
#[cfg(test)]
mod face_align_tests;
mod fragments;
mod lay;
#[cfg(test)]
mod lay_tests;
pub mod light;
mod mend;
mod patch;
#[cfg(test)]
mod patch_tests;
mod picking;
pub mod shadow;
mod sight;
pub use patch::{Patch, Patched};
pub use picking::{PickCandidate, PointerCandidate, PointerKind};
pub use sight::Sight;
mod refine;
#[cfg(test)]
mod refine_tests;
#[cfg(test)]
mod run_on_tests;
mod screen;
mod tris;
pub(crate) mod update;
pub(crate) mod weave;
#[cfg(test)]
mod weave_odd_tests;
#[cfg(test)]
pub(crate) mod weave_tests;
pub use caps::{CapSource, CapTri, Caps};
pub use fragments::{FragmentStats, SectionCache};
pub(crate) use update::{Kept, Made as MadeAgain, Reach, draws, made_again};

pub(crate) type PreparedMade = (Vec<Prepared>, Vec<(Id, Vec<P3>)>, Vec<Option<[P3; 2]>>);

/// A level slab: `ring` from `z.0` up to `z.1`.
/// The plane through three points with their heights; none when they're in a line in plan.
fn plane3((a, za): (P2, f64), (b, zb): (P2, f64), (c, zc): (P2, f64)) -> Option<Plane> {
    let (u, v) = (b - a, c - a);
    let den = u.cross(v);
    if den.abs() < 1e-9 {
        return None;
    }
    let (du, dv) = (zb - za, zc - za);
    // g · u = du, g · v = dv.
    let g = P2((du * v.1 - dv * u.1) / den, (dv * u.0 - du * v.0) / den);
    Some(Plane { z: za - g.dot(a), g })
}

fn slab(owner: Id, (color, tex): (Rgb, u32), ring: &[P2], z: (f64, f64)) -> Solid {
    Solid::Slab { owner, color, tex, face: ring.iter().map(|p| [p.0, p.1, z.0]).collect(), rise: z.1 - z.0, vis: 0 }
}

/// The triangles of the box through `c`, its corners counter-clockwise: four at its bottom, then four at its top.
fn box_triangles(c: &[P3; 8]) -> Vec<[P3; 3]> {
    let quad = |a: usize, b: usize, e: usize, d: usize| [[c[a], c[b], c[e]], [c[a], c[e], c[d]]];
    let faces = [quad(0, 3, 2, 1), quad(4, 5, 6, 7), quad(0, 1, 5, 4), quad(1, 2, 6, 5), quad(2, 3, 7, 6), quad(3, 0, 4, 7)];
    faces.into_iter().flatten().collect()
}

/// A framing system's box in the model: its host's, its path's, its members', or its own `at` point. None where it has
/// nothing to place it by.
fn system_box(m: &Model, sys: &crate::model::FramingSystem) -> Option<([f64; 3], [f64; 3])> {
    if sys.envelope.is_some() || sys.outline.is_some() {
        return m.framing_system_box(sys);
    }
    let mut pts: Vec<P3> = Vec::new();
    let mut z: Option<(f64, f64)> = None;
    if let Some(host) = sys.host.and_then(|g| m.elements.id(g)) {
        match m.elements.get(host) {
            Some(Element::Wall(w)) => {
                let ring = walls::outline(m, host);
                pts.extend(ring.iter().map(|q| [q.0, q.1, m.base_z(w)]));
                pts.extend(ring.iter().map(|q| [q.0, q.1, m.top_z(w)]));
            }
            Some(Element::Floor(f)) => {
                z = Some((m.elevation(f.level), m.elevation(f.level) + m.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness)));
                pts.extend(f.boundary.iter().map(|q| [q.0, q.1, 0.0]));
            }
            Some(Element::Roof(r)) => {
                z = Some((m.elevation(r.level), m.elevation(r.level) + m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness)));
                pts.extend(m.roof_outline(r).iter().map(|q| [q.0, q.1, 0.0]));
            }
            Some(Element::Ceiling(c)) => {
                z = Some(m.ceiling_heights(c));
                pts.extend(c.boundary.iter().map(|q| [q.0, q.1, 0.0]));
            }
            _ => {}
        }
    }
    if pts.is_empty()
        && let Some([a, b]) = sys.path
    {
        z = Some((0.0, 300.0));
        pts = vec![[a.0, a.1, 0.0], [b.0, b.1, 0.0]];
    }
    if pts.is_empty() {
        for g in &sys.members {
            if let Some(Element::FramingMember(mb)) = m.elements.get(*g) {
                pts.extend(mb.corners());
            }
        }
    }
    if pts.is_empty() {
        let [x, y] = sys.at.unwrap_or([0.0, 0.0]);
        z = Some((0.0, 300.0));
        let at = P2(x, y);
        pts.extend(
            [at + P2(-300.0, -300.0), at + P2(300.0, -300.0), at + P2(300.0, 300.0), at + P2(-300.0, 300.0)]
                .into_iter()
                .map(|q| [q.0, q.1, 0.0]),
        );
    }
    let first = *pts.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in &pts {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    // Its level says how high it lies, whatever gives its contour.
    if let Some((bottom, top)) = crate::framing::beams::heights(m, sys) {
        (lo[2], hi[2]) = (bottom, top);
    } else if let Some((bottom, top)) = z {
        lo[2] = lo[2].min(bottom);
        hi[2] = hi[2].max(top);
    }
    // A point or a line still needs a box a person can see: at least a hand's width each way.
    for i in 0..3 {
        if hi[i] - lo[i] < 100.0 {
            let mid = (lo[i] + hi[i]) / 2.0;
            lo[i] = mid - 50.0;
            hi[i] = mid + 50.0;
        }
    }
    Some((lo, hi))
}

/// The triangles of a framing system's contour: thin rods along the dashed box through `lo` and `hi`.
fn system_solids(m: &Model, owner: Id, sys: &crate::model::FramingSystem) -> Vec<Solid> {
    let Some((lo, hi)) = system_box(m, sys) else { return Vec::new() };
    let color = Rgb(72, 120, 190);
    let mut tris = Vec::new();
    let corners = [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ];
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
        let (a, b) = (corners[a], corners[b]);
        // Four dashes an edge, each with a gap after it.
        for k in 0..4 {
            let t0 = k as f64 / 4.0;
            let t1 = t0 + 0.6 / 4.0;
            let p = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t0);
            let q = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t1);
            tris.extend(rod_triangles(p, q, 7.0));
        }
    }
    vec![Solid::Mesh {
        owner,
        color,
        tex: 0,
        tris,
        caps: 0,
        round: false,
        shared: false,
        cut: false,
        vis: 0,
        part: 0,
        flat_top: false,
        details: None,
    }]
}

/// A square rod of radius `r` between two points, as triangles.
fn rod_triangles(a: P3, b: P3, r: f64) -> Vec<[P3; 3]> {
    let axis = unit(sub(b, a));
    let up = if axis[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let w = unit(cross(up, axis));
    let d = cross(axis, w);
    let mut c = [[0.0; 3]; 8];
    for (i, p) in [a, b].into_iter().enumerate() {
        for (k, (sw, sd)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
            c[i * 4 + k] =
                [p[0] + w[0] * r * sw + d[0] * r * sd, p[1] + w[1] * r * sw + d[1] * r * sd, p[2] + w[2] * r * sw + d[2] * r * sd];
        }
    }
    box_triangles(&c)
}

fn plan(face: &[P3]) -> Vec<P2> {
    face.iter().map(|p| P2(p[0], p[1])).collect()
}

impl Solid {
    /// About how many triangles' room it takes kept, as [`crate::derived::Derived::grooved`] counts them.
    pub(crate) fn kept_size(&self) -> usize {
        match self {
            Solid::Mesh { tris, .. } => tris.len(),
            Solid::Prism { ring: points, .. } => points.len(),
            Solid::Slab { face, .. } => face.len(),
            Solid::Box { .. } => 1,
        }
    }

    pub(crate) fn owner(&self) -> Id {
        match self {
            Solid::Box { owner, .. } | Solid::Slab { owner, .. } | Solid::Prism { owner, .. } | Solid::Mesh { owner, .. } => *owner,
        }
    }

    /// Its triangles, as the scene would take them.
    pub(crate) fn triangles(&self) -> Vec<[P3; 3]> {
        let mut made = Vec::new();
        self.tris(&mut made);
        made.into_iter().map(|t| t.p).collect()
    }

    /// What part of its element it is (a stair's, by its tag); 0, the whole.
    pub(crate) fn part(&self) -> u8 {
        match self {
            Solid::Prism { part, .. } | Solid::Mesh { part, .. } => *part,
            _ => 0,
        }
    }

    /// Whether `look` draws it: its element, and if it's a curtain wall's part, that part.
    pub(crate) fn seen_in(&self, look: &Look) -> bool {
        let (Solid::Box { tex, .. } | Solid::Slab { tex, .. } | Solid::Prism { tex, .. } | Solid::Mesh { tex, .. }) = self;
        look.shows_part(self.owner(), self.part()) && part_of(*tex).is_none_or(|k| look.shows_curtain_part(k))
    }

    #[cfg(test)]
    pub(crate) fn color(&self) -> Rgb {
        match self {
            Solid::Box { color, .. } | Solid::Slab { color, .. } | Solid::Prism { color, .. } | Solid::Mesh { color, .. } => *color,
        }
    }

    /// Its form's Visibility Settings, packed ([`crate::family::visibility::packed`]), or a framed wall's piece's mark
    /// ([`crate::family::visibility::MEMBER`], `FRAMED`): 0 for anything drawn in every view.
    pub(crate) fn vis(&self) -> u32 {
        match self {
            Solid::Mesh { vis, .. } | Solid::Prism { vis, .. } | Solid::Slab { vis, .. } => *vis,
            _ => 0,
        }
    }

    /// Of a piece that stronger materials cut ([`weave`]), which layer of its element it is, none of one that has none; none
    /// for any other solid.
    pub(crate) fn skin(&self) -> Option<Option<usize>> {
        match self {
            Solid::Mesh { details: Some(details), .. } => match details.as_ref() {
                MeshDetails::Skin { layer, .. } => Some(*layer),
                _ => None,
            },
            _ => None,
        }
    }

    /// From its bottom to its top.
    pub(crate) fn heights(&self) -> (f64, f64) {
        match self {
            Solid::Box { z, .. } => *z,
            Solid::Slab { face, rise, .. } => {
                let (lo, hi) = face.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
                (lo, hi + rise)
            }
            Solid::Prism { ring, bottom, top, .. } => {
                ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(bottom.at(*q)), hi.max(top.at(*q))))
            }
            Solid::Mesh { tris, .. } => tris.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2]))),
        }
    }

    /// Its bottom and top over plan point `q`.
    pub(crate) fn z_at(&self, q: P2) -> (f64, f64) {
        match self {
            Solid::Box { z, .. } => *z,
            Solid::Slab { face, rise, .. } => {
                // The face's plane, by Newell's normal, over `q`.
                let n = face.iter().zip(face.iter().cycle().skip(1)).fold([0.0; 3], |n, (a, b)| add(n, cross(*a, *b)));
                let o = face.first().copied().unwrap_or_default();
                let z = if n[2].abs() > 1e-9 { o[2] - (n[0] * (q.0 - o[0]) + n[1] * (q.1 - o[1])) / n[2] } else { o[2] };
                (z, z + rise)
            }
            Solid::Prism { bottom, top, .. } => (bottom.at(q), top.at(q)),
            // Its triangles' heights over `q`, lowest and highest; off it, all of it.
            Solid::Mesh { tris, .. } => {
                let zs = tris.iter().filter_map(|[a, b, c]| {
                    let (pa, pb, pc) = (P2(a[0], a[1]), P2(b[0], b[1]), P2(c[0], c[1]));
                    let det = (pb - pa).cross(pc - pa);
                    if det.abs() < 1e-9 {
                        return None;
                    }
                    let (u, v) = ((q - pa).cross(pc - pa) / det, (pb - pa).cross(q - pa) / det);
                    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]))
                });
                let (lo, hi) = zs.fold((f64::MAX, f64::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
                if lo <= hi { (lo, hi) } else { self.heights() }
            }
        }
    }

    /// Whether plan point `q` lies within its footprint.
    pub(crate) fn over(&self, q: P2) -> bool {
        match self {
            Solid::Box { frame, a, c, .. } => {
                let (s, t) = ((q - frame.o).dot(frame.u), (q - frame.o).dot(frame.n));
                (a.0..=a.1).contains(&s) && (c.0..=c.1).contains(&t)
            }
            Solid::Slab { face, .. } => geom::contains(&plan(face), q),
            Solid::Prism { ring, .. } => geom::contains(ring, q),
            Solid::Mesh { tris, .. } => tris.iter().any(|[a, b, c]| geom::contains(&[P2(a[0], a[1]), P2(b[0], b[1]), P2(c[0], c[1])], q)),
        }
    }

    /// Its corners.
    pub(crate) fn corners(&self) -> Vec<P3> {
        let mut out = Vec::new();
        match self {
            Solid::Box { frame, a, c, z, .. } => {
                for (s, t, h) in [a.0, a.1].into_iter().flat_map(|s| [(s, c.0), (s, c.1)]).flat_map(|(s, t)| [(s, t, z.0), (s, t, z.1)]) {
                    let p = frame.o + frame.u * s + frame.n * t;
                    out.push([p.0, p.1, h]);
                }
            }
            Solid::Slab { face, rise, .. } => out.extend(face.iter().flat_map(|p| [*p, [p[0], p[1], p[2] + rise]])),
            Solid::Prism { ring, bottom, top, .. } => {
                out.extend(ring.iter().flat_map(|q| [[q.0, q.1, bottom.at(*q)], [q.0, q.1, top.at(*q)]]))
            }
            Solid::Mesh { tris, details, .. } => {
                out.extend(tris.iter().flatten());
                if let Some(MeshDetails::Sweep(arc)) = details.as_deref() {
                    arc.corners(&mut out);
                }
            }
        }
        out
    }

    /// The stretches of the line from `p` along unit `u` that lie over it, as distances from `p`.
    pub(crate) fn across(&self, p: P2, u: P2) -> Vec<(f64, f64)> {
        match self {
            Solid::Box { frame, a, c, .. } => {
                // Where the line lies between the box's sides, a pair of them at a time.
                let span = |axis: P2, (lo, hi): (f64, f64)| {
                    let (k0, k1) = ((p - frame.o).dot(axis), u.dot(axis));
                    if k1.abs() < 1e-12 {
                        return (lo..=hi).contains(&k0).then_some((f64::NEG_INFINITY, f64::INFINITY));
                    }
                    let (s0, s1) = ((lo - k0) / k1, (hi - k0) / k1);
                    Some((s0.min(s1), s0.max(s1)))
                };
                match (span(frame.u, *a), span(frame.n, *c)) {
                    (Some(x), Some(y)) if x.0.max(y.0) < x.1.min(y.1) => vec![(x.0.max(y.0), x.1.min(y.1))],
                    _ => Vec::new(),
                }
            }
            Solid::Slab { face, .. } => crossings(&plan(face), p, u),
            Solid::Prism { ring, .. } => crossings(ring, p, u),
            // Not as stretches of the line: one a section cuts, `cuts` slices; one it doesn't is shown beyond it.
            Solid::Mesh { .. } => Vec::new(),
        }
    }

    /// Stair `owner`'s solid `s`, of no colour: to be cut.
    pub(crate) fn of_stair(owner: Id, s: &stairs::Solid) -> Solid {
        let (color, tex, part, vis) = (SLAB, 0, s.kind.tag(), 0);
        match &s.shape {
            stairs::Shape::Prism(ring, bottom, top) => {
                Solid::Prism { owner, color, tex, ring: ring.clone(), bottom: *bottom, top: *top, curve: None, part, vis }
            }
            stairs::Shape::Mesh { tris, .. } => Solid::Mesh {
                owner,
                color,
                tex,
                tris: tris.clone(),
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                vis,
                part,
                flat_top: false,
                details: None,
            },
        }
    }

    /// The cut of a section drawing, using the circular sweep's profile where available.
    pub(crate) fn section_cuts(&self, p: P2, u: P2, len: f64) -> Vec<Vec<P2>> {
        if let Solid::Mesh { cut: true, details: Some(details), .. } = self
            && let MeshDetails::Sweep(arc) = details.as_ref()
        {
            return arc.section(p, u, len);
        }
        // One stronger materials cut has corners along its straight sides wherever a cut split a face of it.
        if let Solid::Mesh { tris, .. } = self
            && self.skin().is_some()
            && let Some(loops) = slice_loops(tris, p, u)
        {
            let loops: Vec<Vec<P2>> = loops.into_iter().map(straightened).filter(|r| r.len() >= 3).collect();
            return clipped(regions(&loops), len);
        }
        self.cuts(p, u, len)
    }

    /// The rings a section along unit `u` from `p`, `len` long, cuts it into, as (along, up) in mm: where it lies over the
    /// line, level or along a sloped face; a convex mesh that `cut` allows is cut by the plane through the line, where its
    /// edges cross it (a tube across is its ring, an ellipse if it is oblique).
    pub(crate) fn cuts(&self, p: P2, u: P2, len: f64) -> Vec<Vec<P2>> {
        // A closed mesh, cut where it is: a form that isn't convex (a frame, a chair) as it is, a hole in it a hole.
        if let Solid::Mesh { tris, cut: true, .. } = self
            && let Some(rings) = slice(tris, p, u, len)
        {
            return rings;
        }
        if let Solid::Mesh { tris, cut: true, .. } = self {
            let side = |q: P3| (P2(q[0], q[1]) - p).dot(u.perp());
            let at = |q: P3| P2((P2(q[0], q[1]) - p).dot(u), q[2]);
            let mut pts = Vec::new();
            for [a, b, c] in tris {
                for (x, y) in [(a, b), (b, c), (c, a)] {
                    let (dx, dy) = (side(*x), side(*y));
                    if dx.abs() < 1e-9 {
                        pts.push(at(*x));
                    } else if dx * dy < 0.0 {
                        pts.push(at(*x) + (at(*y) - at(*x)) * (dx / (dx - dy)));
                    }
                }
            }
            let ring = geom::clip(&geom::clip(&geom::hull(pts), |q| q.0), |q| len - q.0);
            return if ring.len() >= 3 && geom::area(&ring) > 1e-6 { vec![ring] } else { Vec::new() };
        }
        self.across(p, u)
            .into_iter()
            .filter_map(|(a, b)| {
                let (a, b) = (a.max(0.0), b.min(len));
                // Level, or along a sloped face.
                let ((a0, a1), (b0, b1)) = (self.z_at(p + u * a), self.z_at(p + u * b));
                (b - a > 1e-6).then(|| vec![P2(a, a0), P2(b, b0), P2(b, b1), P2(a, a1)])
            })
            .collect()
    }

    pub(crate) fn tris(&self, out: &mut Vec<Tri>) {
        match self {
            Solid::Box { owner, color, tex, frame, a, c, z } => frame.cuboid(out, *owner, (*color, *tex), *a, *c, *z),
            Solid::Slab { owner, color, tex, face, rise, vis } => {
                let first = out.len();
                prism(out, *owner, (*color, *tex), face, *rise);
                for tri in &mut out[first..] {
                    tri.vis = *vis;
                }
            }
            Solid::Prism { owner, color, tex, ring, bottom, top, curve, part, vis } => {
                let (owner, color, tex, part, vis) = (*owner, *color, *tex, *part, *vis);
                // Counter-clockwise, so every face is turned out: a wall's ring runs the other way round.
                let turned: Vec<P2>;
                let ring = if geom::area(ring) < 0.0 {
                    turned = ring.iter().rev().copied().collect();
                    &turned
                } else {
                    ring
                };
                let at = |q: P2, p: &Plane| [q.0, q.1, p.at(q)];
                // A piece of a stair's smooth underside (a negative radius): its underside one surface with its
                // neighbours', and the sides it shares with them (bits of the centre's x) left out.
                let (under, inside) = match curve {
                    Some((c, r)) if *r < 0.0 => (Some((owner, usize::MAX)), c.0.max(0.0) as u32),
                    _ => (None, 0),
                };
                for [a, b, c] in geom::triangulate(ring) {
                    let pt = |i: usize| ring.get(i).copied().unwrap_or_default();
                    out.push(Tri {
                        p: [at(pt(a), top), at(pt(b), top), at(pt(c), top)],
                        owner,
                        color,
                        tex,
                        curve: None,
                        face: None,
                        vis,
                        part,
                        paint: 0,
                    });
                    out.push(Tri {
                        p: [at(pt(a), bottom), at(pt(c), bottom), at(pt(b), bottom)],
                        owner,
                        color,
                        tex,
                        curve: under,
                        face: None,
                        vis,
                        part,
                        paint: 0,
                    });
                }
                let curve = curve.filter(|(_, r)| *r >= 0.0);
                for (i, (a, b)) in geom::ring_edges(ring).enumerate() {
                    if i < 32 && inside & (1 << i) != 0 {
                        continue;
                    }
                    let (a0, b0, a1, b1) = (at(a, bottom), at(b, bottom), at(a, top), at(b, top));
                    // Along a curved wall's face (not across it, where it's cut), which face.
                    let curve = curve
                        .filter(|(c, _)| (b - a).unit().cross((a - *c).unit()).abs() > 0.5)
                        .map(|(c, r)| (owner, usize::from(((a + b) * 0.5).dist(c) > r)));
                    out.push(Tri { p: [a0, b0, b1], owner, color, tex, curve, face: None, vis, part, paint: 0 });
                    out.push(Tri { p: [a0, b1, a1], owner, color, tex, curve, face: None, vis, part, paint: 0 });
                }
            }
            // Each surface, and each flat face, keyed by its first triangle's place in `out`, which no other form's shares.
            // ponytail: worked out again for each component of a family; keep it per form if many big meshes slow a scene.
            Solid::Mesh { owner, color, tex, tris, caps, round, shared, vis, part, details, flat_top, .. } => {
                // A shared round surface's key is past any triangle's place, so no other surface's is the same.
                let first = if *round && *shared { usize::MAX - *caps } else { out.len() };
                let curves = curves_of(details.as_deref());
                let (surfaces, faces) = if !curves.is_empty() {
                    (vec![None; tris.len()], vec![None; tris.len()])
                } else if *round {
                    ((0..tris.len()).map(|i| (i >= *caps).then_some(*caps)).collect(), vec![None; tris.len()])
                } else if *flat_top {
                    // Its sides and bottom by their planes, as a slab's; its top one face, so no edge runs between its facets.
                    (vec![None; tris.len()], (0..tris.len()).map(|i| (i >= *caps).then_some(*caps)).collect())
                } else {
                    facets(tris)
                };
                let paint = match details.as_deref() {
                    Some(MeshDetails::Paint(paint)) => paint.as_slice(),
                    _ => &[],
                };
                // A plant that is never outlined is one face, every solid of it, its facets lit each on its own: its face is numbered
                // from the top down, past any triangle's place.
                let soft = crate::family::visibility::softness(*vis).map(|n| u32::MAX - n);
                for (i, ((p, s), f)) in tris.iter().zip(surfaces).zip(faces).enumerate() {
                    let (color, tex, paint) = paint.get(i).copied().unwrap_or((*color, *tex, 0));
                    out.push(Tri {
                        p: *p,
                        owner: *owner,
                        color,
                        tex,
                        curve: s.map(|s| first + s).or_else(|| tagged_curve(*curves.get(i)?)).map(|k| (*owner, k)),
                        face: soft.or(f.filter(|_| !*shared).map(|f| (first + f) as u32)),
                        vis: *vis,
                        part: *part,
                        paint,
                    });
                }
            }
        }
    }
}

/// Where the upright plane through the line from `p` along unit `u` cuts closed mesh `tris`, `len` along it, as rings of
/// (along, up) in mm, each counter-clockwise: each loop the plane cuts the mesh's skin in, those inside one taken out of it
/// (a frame cut across its face is a ring round its opening). None where no loop closes, which only an open mesh
/// leaves: the caller then falls back on its hull.
pub(crate) fn slice(tris: &[[P3; 3]], p: P2, u: P2, len: f64) -> Option<Vec<Vec<P2>>> {
    Some(clipped(regions(&slice_loops(tris, p, u)?), len))
}

/// What of each of a cut's `pieces` lies from 0 to `len` along it.
fn clipped(pieces: Vec<Vec<P2>>, len: f64) -> Vec<Vec<P2>> {
    pieces
        .into_iter()
        .map(|piece| geom::clip(&geom::clip(&piece, |q| q.0), |q| len - q.0))
        .filter(|piece| piece.len() >= 3 && geom::area(piece).abs() > 1e-6)
        .collect()
}

/// `ring` without the corners it doesn't turn at, to a thousandth of a mm.
pub(crate) fn straightened(ring: Vec<P2>) -> Vec<P2> {
    const OFF: f64 = 1e-3;
    let mut out: Vec<P2> = Vec::with_capacity(ring.len());
    // Measured from the last corner kept, so a curve of many small steps keeps its shape.
    let n = ring.len();
    for (i, q) in ring.iter().enumerate() {
        let last = out.last().copied().or(ring.last().copied()).unwrap_or(*q);
        let Some(next) = ring.get((i + 1) % n.max(1)) else { continue };
        if q.dist(last) > OFF && geom::dist_to_segment(*q, last, *next) > OFF {
            out.push(*q);
        }
    }
    out
}

/// The regions a cut's `loops` ([`slice_loops`]) bound, each counter-clockwise: each loop with those just inside it taken
/// out of it, a region with a hole in pieces (a region has no holes). What the cut covers; its outline is the loops.
pub(crate) fn regions(loops: &[Vec<P2>]) -> Vec<Vec<P2>> {
    // How many loops hold each: an even count is solid, an odd one a hole in the loop just round it.
    let depth: Vec<usize> = loops
        .iter()
        .enumerate()
        .map(|(i, r)| loops.iter().enumerate().filter(|(j, o)| *j != i && geom::contains(o, r[0])).count())
        .collect();
    let mut out = Vec::new();
    for (i, outer) in loops.iter().enumerate().filter(|(i, _)| depth[*i].is_multiple_of(2)) {
        let holes = loops.iter().enumerate().filter(|(j, h)| depth[*j] == depth[i] + 1 && geom::contains(outer, h[0]));
        let pieces = holes.fold(vec![outer.clone()], |pieces, (_, h)| walls::minus(&pieces, h));
        out.extend(pieces.into_iter().filter(|piece| piece.len() >= 3 && geom::area(piece).abs() > 1e-6));
    }
    out
}

/// Where the upright plane through the line from `p` along unit `u` cuts closed mesh `tris`, as the loops the plane cuts its
/// skin in, (along, up) in mm, each counter-clockwise, an outline and its holes alike: what a cut is outlined with. [`slice`]
/// makes regions of them, a region with a hole in pieces (it has no holes), whose edges across it are no edges of the cut:
/// a ring's cut drawn from them would show the pieces' seams across it. None where no loop closes.
pub(crate) fn slice_loops(tris: &[[P3; 3]], p: P2, u: P2) -> Option<Vec<Vec<P2>>> {
    // On the plane counts as in front of it, so a corner on it doesn't leave the loop through it twice.
    let side = |q: &P3| (P2(q[0], q[1]) - p).dot(u.perp());
    let at = |q: &P3| P2((P2(q[0], q[1]) - p).dot(u), q[2]);
    // Each point a crossing makes, by its place: a mesh whose edge is split on one side and not the other (as `csg` leaves
    // them) crosses the plane at the same place on both, so places, not edges, join the pieces into loops.
    const NEAR: f64 = 1e-3;
    let cell = |q: P2| ((q.0 / NEAR).floor() as i64, (q.1 / NEAR).floor() as i64);
    let mut points: Vec<P2> = Vec::new();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut point = |q: P2| -> usize {
        let (cx, cy) = cell(q);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(&i) = grid.get(&(cx + dx, cy + dy)).and_then(|v| v.iter().find(|&&i| points[i].dist(q) < NEAR)) {
                    return i;
                }
            }
        }
        points.push(q);
        grid.entry((cx, cy)).or_default().push(points.len() - 1);
        points.len() - 1
    };
    let mut segments: Vec<(usize, usize)> = Vec::new();
    for tri in tris {
        let s = tri.map(|q| side(&q));
        let crossed: Vec<usize> = (0..3)
            .filter_map(|i| {
                let (a, b, sa, sb) = (tri[i], tri[(i + 1) % 3], s[i], s[(i + 1) % 3]);
                ((sa >= 0.0) != (sb >= 0.0)).then(|| point(at(&a) + (at(&b) - at(&a)) * (sa / (sa - sb))))
            })
            .collect();
        if let [x, y] = crossed.as_slice()
            && x != y
        {
            segments.push((*x, *y));
        }
    }
    if segments.is_empty() {
        return Some(Vec::new());
    }
    // Each loop, walked from a piece not yet taken along those not yet taken; a walk that comes to an end before it comes
    // back is a hole in the skin, and left out.
    let mut by_point: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, (a, b)) in segments.iter().enumerate() {
        by_point.entry(*a).or_default().push(k);
        by_point.entry(*b).or_default().push(k);
    }
    let mut taken = vec![false; segments.len()];
    let mut loops: Vec<Vec<P2>> = Vec::new();
    let mut open = false;
    for first in 0..segments.len() {
        if taken[first] {
            continue;
        }
        taken[first] = true;
        let (from, mut here) = segments[first];
        let mut ring = vec![points[from]];
        let closed = loop {
            if here == from {
                break true;
            }
            ring.push(points[here]);
            let Some(&k) = by_point.get(&here).and_then(|ks| ks.iter().find(|&&k| !taken[k])) else { break false };
            taken[k] = true;
            let (a, b) = segments[k];
            here = if a == here { b } else { a };
        };
        if !closed {
            open = true;
            continue;
        }
        if ring.len() >= 3 && geom::area(&ring).abs() > 1e-6 {
            loops.push(if geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring });
        }
    }
    if open && loops.is_empty() {
        return None;
    }
    Some(loops)
}

/// How far, in degrees, two triangles may turn at the edge they share and still be one surface:
/// the facets a curve is cut into turn less, a crease like a seat's rim more.
const SMOOTH: f64 = 20.0;

/// The curved surfaces and the flat faces a mesh's triangles make: those that share an edge and turn less than
/// [`SMOOTH`] degrees there are one. A surface with a bend in it is a curve, each triangle's as its first triangle's
/// index; one with none is a face, numbered the same way, so two faces in one plane that do not touch are two. None for a
/// triangle with no area, which has no plane to be one.
fn facets(tris: &[[P3; 3]]) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    /// The first triangle of `i`'s surface, as `up` links them, shortening the way as it goes.
    fn first(up: &mut [usize], mut i: usize) -> usize {
        while let Some(&p) = up.get(i)
            && p != i
        {
            let grand = up.get(p).copied().unwrap_or(p);
            if let Some(slot) = up.get_mut(i) {
                *slot = grand;
            }
            i = grand;
        }
        i
    }
    let limit = SMOOTH.to_radians().cos();
    let normals: Vec<P3> = tris.iter().map(|[a, b, c]| unit(cross(sub(*b, *a), sub(*c, *a)))).collect();
    let normal = |i: usize| normals.get(i).copied().unwrap_or_default();
    let mut up: Vec<usize> = (0..tris.len()).collect();
    // The first triangle on each side, whose corners a micron's grid names and [`welded`] joins to a twin in the cells
    // around it.
    // ponytail: a third triangle on a side meets only the first; pair them all if facet lines show.
    let mut edges: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    let mut canon: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    let mut bent = Vec::new();
    for (i, t) in tris.iter().enumerate() {
        let mut corner = |k: usize| {
            let p = t.get(k % 3).copied().unwrap_or_default();
            welded(&mut canon, p.map(|x| (x * 1e3).round() as i64), p)
        };
        let corners = [corner(0), corner(1), corner(2)];
        for k in 0..3 {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            let j = *edges.entry((a.min(b), a.max(b))).or_insert(i);
            // A triangle with no area has no normal, so it turns 90° from every other.
            let turn = dot(normal(i), normal(j));
            // One plane, whichever way round each triangle is wound, is one face; turning little the same way is one
            // surface. A fold (normals near opposite, so `turn` near -1) is neither.
            let flat = turn.abs() >= 1.0 - 1e-9;
            if j != i && a != b && (turn > limit || flat) {
                let (ri, rj) = (first(&mut up, i), first(&mut up, j));
                if let Some(slot) = up.get_mut(ri.max(rj)) {
                    *slot = ri.min(rj);
                }
                if !flat {
                    bent.push(i);
                }
            }
        }
    }
    let curved: HashSet<usize> = bent.into_iter().map(|i| first(&mut up, i)).collect();
    let mut curves = Vec::with_capacity(tris.len());
    let mut faces = Vec::with_capacity(tris.len());
    for (i, n) in normals.iter().enumerate() {
        let root = first(&mut up, i);
        let (curve, face) = if curved.contains(&root) { (Some(root), None) } else { (None, (dot(*n, *n) > 0.5).then_some(root)) };
        curves.push(curve);
        faces.push(face);
    }
    (curves, faces)
}

/// The corner a rounded `q` stands for: itself, or the first corner already met within the weld, which a cell's edge may
/// have put next door. `p` is `q` before it was rounded: a corner within a micron of another can land either side of a
/// cell's edge, and the two are one point.
fn welded(canon: &mut HashMap<[i64; 3], [i64; 3]>, q: [i64; 3], p: P3) -> [i64; 3] {
    if let Some(c) = canon.get(&q) {
        return *c;
    }
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                // Saturated: a corner of 1e300 (or an infinity) rounds to the key's end, where `+` would overflow.
                let next = [q[0].saturating_add(dx), q[1].saturating_add(dy), q[2].saturating_add(dz)];
                if let Some(&c) = canon.get(&next) {
                    // The weld, and the half micron the cell's own rounding may add.
                    let at = c.map(|v| v as f64 * 1e-3);
                    if sub(p, at).iter().all(|v| v.abs() <= 1.5e-3) {
                        canon.insert(q, c);
                        return c;
                    }
                }
            }
        }
    }
    canon.insert(q, q);
    q
}

/// The corner normals of each triangle of a curved surface, for it to shade smoothly across its
/// facets: the unit normals of that surface's triangles that meet at a corner, averaged by the angle
/// each makes there (so a quad cut into two triangles weighs the same at every corner). A crease keeps
/// its step: only a surface's own triangles are averaged. None for the rest, flat faces among them.
fn corner_normals(tris: &[Tri]) -> Vec<Option<Arc<[P3; 3]>>> {
    corner_normal_values(tris).into_iter().map(|n| n.map(Arc::new)).collect()
}

/// [`corner_normals`], as values.
fn corner_normal_values(tris: &[Tri]) -> Vec<Option<[P3; 3]>> {
    let face = |t: &Tri| unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
    // A corner of a surface, to a micron: its triangles' own corners are a file's roundings of it.
    let at = |key: (Id, usize), p: P3| (key, p.map(|x| (x * 1e3).round() as i64));
    let mut sums: HashMap<((Id, usize), [i64; 3]), P3> = HashMap::new();
    for t in tris {
        let Some(key) = t.curve else { continue };
        let n = face(t);
        if dot(n, n) > 0.5 {
            for k in 0..3 {
                let (p, q, r) = (t.p[k], t.p[(k + 1) % 3], t.p[(k + 2) % 3]);
                let angle = dot(unit(sub(q, p)), unit(sub(r, p))).clamp(-1.0, 1.0).acos();
                let sum = sums.entry(at(key, p)).or_default();
                *sum = add(*sum, mul(n, angle));
            }
        }
    }
    tris.iter()
        .map(|t| {
            let (key, n) = (t.curve?, face(t));
            // Never turned from its own face; where nothing averages, its face's.
            let corner = |p: P3| {
                let m = sums.get(&at(key, p)).map_or([0.0; 3], |s| unit(*s));
                if dot(m, n) > 0.0 { m } else { n }
            };
            (dot(n, n) > 0.5).then(|| t.p.map(corner))
        })
        .collect()
}

/// The stretches of the line from `p` along unit `u` that lie over `ring`, as distances from `p`:
/// where it crosses the ring's edges, paired off, in and out.
pub(crate) fn crossings(ring: &[P2], p: P2, u: P2) -> Vec<(f64, f64)> {
    // ponytail: a line through a corner it only touches unpairs the rest; nudge it if slabs show gaps.
    // How far to one side a corner is: on the line when that is less than arithmetic leaves, or an edge along the line would be
    // crossed or not by the last digit of a sine.
    let off = |q: P2| Some((q - p).cross(u)).filter(|d| d.abs() > ON_LINE).unwrap_or(0.0);
    let mut cross: Vec<f64> = geom::ring_edges(ring)
        .filter_map(|(a, b)| {
            let (e, den) = (b - a, u.cross(b - a));
            let (da, db) = (off(a), off(b));
            (den.abs() > 1e-12 && da != db && (0.0..1.0).contains(&(da / (da - db)))).then(|| (a - p).cross(e) / den)
        })
        .collect();
    cross.sort_by(f64::total_cmp);
    cross.as_chunks::<2>().0.iter().map(|[s0, s1]| (*s0, *s1)).collect()
}

/// What the plane up the line from `p` along unit `u`, `len` long, cuts of one element's `solids` where it runs along the face
/// two of them share, one to each side of it: a gable roof cut right on its ridge. Neither is crossed there
/// ([`Solid::cuts`] gives nothing), but the plane is inside the element: rings (along, up), over what both pieces have there.
/// A line a hair to one side crosses that piece, which `cuts` gives, so only what neither is crossed on is added. Left as it
/// is: pieces that are meshes (a roof a hosted void runs through), and two whose shared face runs out to nothing at an end.
pub(crate) fn seam_cuts(solids: &[&Solid], p: P2, u: P2, len: f64) -> Vec<Vec<P2>> {
    // The stretches of the line on an upright side of a piece, by which side of the line the piece lies.
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for s in solids {
        let ring = match s {
            Solid::Slab { face, .. } => Cow::Owned(plan(face)),
            Solid::Prism { ring, .. } => Cow::Borrowed(ring),
            Solid::Box { .. } | Solid::Mesh { .. } => continue,
        };
        let turn = geom::area(&ring).signum();
        for (a, b) in geom::ring_edges(&ring) {
            if u.cross(a - p).abs() > SEAM || u.cross(b - p).abs() > SEAM {
                continue;
            }
            let (from, to) = ((a - p).dot(u), (b - p).dot(u));
            // A counter-clockwise ring has its inside to the left of each edge.
            let side = if (to - from) * turn > 0.0 { &mut left } else { &mut right };
            side.push((*s, from.min(to).max(0.0), from.max(to).min(len)));
        }
    }
    let mut out = Vec::new();
    for (one, a0, a1) in &left {
        for (other, b0, b1) in &right {
            let both = |x: f64| {
                let ((lo, hi), (lo2, hi2)) = (one.z_at(p + u * x), other.z_at(p + u * x));
                (lo.max(lo2), hi.min(hi2))
            };
            let mut free = vec![(a0.max(*b0), a1.min(*b1))];
            for (x0, x1) in one.across(p, u).into_iter().chain(other.across(p, u)) {
                free = free.into_iter().flat_map(|(from, to)| [(from, to.min(x0)), (from.max(x1), to)]).collect();
                free.retain(|(from, to)| to - from > SEAM);
            }
            for (from, to) in free {
                let ((lo0, hi0), (lo1, hi1)) = (both(from), both(to));
                if to - from > SEAM && hi0 - lo0 > SEAM && hi1 - lo1 > SEAM {
                    out.push(vec![P2(from, lo0), P2(to, lo1), P2(to, hi1), P2(from, hi0)]);
                }
            }
        }
    }
    out
}

/// How near a line a corner lies to be on it, mm: over what turning a plan leaves, under any weave worth cutting ([`crossings`]).
const ON_LINE: f64 = 1e-6;

/// How near a line an edge lies to run along it, mm: well over what working out a ridge leaves, well under anything drawn.
const SEAM: f64 = 1e-3;

/// The slabs `face`, and what lies `rise` over it, make: less the shafts through it, each piece of
/// it on the face's plane.
#[allow(clippy::too_many_arguments)]
fn slabs(
    out: &mut Vec<Solid>,
    m: &Model,
    owner: Id,
    color: Rgb,
    face: Vec<P3>,
    rise: f64,
    tex: u32,
    omitted: Option<&BTreeSet<Id>>,
    excluded: &[crate::ids::Guid],
) {
    let (pieces, shafts) = m.less_shafts_excluding(&face, rise, omitted, excluded);
    match (shafts.is_empty(), Plane::of(&face)) {
        (false, Some(plane)) => out.extend(pieces.into_iter().map(|ring| Solid::Slab {
            owner,
            color,
            tex,
            face: ring.iter().map(|q| [q.0, q.1, plane.at(*q)]).collect(),
            rise,
            vis: 0,
        })),
        _ => out.push(Solid::Slab { owner, color, tex, face, rise, vis: 0 }),
    }
}

/// A slab's texture: its type's first layer's material's, where it has one — the material whose surface a plan draws
/// over the slab's top.
fn slab_tex(m: &Model, category: &str, type_name: &str) -> u32 {
    m.type_layers(category, type_name).first().map_or(0, |l| skin(m, &l.material)) & TEXTURE
}

/// A floor's top-surface texture belongs to its instance's effective first layer, not necessarily its shared type.
fn floor_slab_tex(m: &Model, floor: &crate::model::Floor, phase: Option<&str>) -> u32 {
    m.floor_layers_at(floor, phase).first().map_or(0, |l| skin(m, &l.material)) & TEXTURE
}

/// A ceiling's underside texture belongs to its instance's effective last layer in `phase`.
fn ceiling_slab_tex(m: &Model, ceiling: &crate::model::Ceiling, phase: Option<&str>) -> u32 {
    m.ceiling_layers_at(ceiling, phase).last().map_or(0, |l| skin(m, &l.material)) & TEXTURE
}

/// The model's solids: walls cut around their openings, door leaves and glass, floor slabs and
/// ceilings, columns, stairs' steps and roofs' slopes.
pub(crate) fn solids(m: &Model) -> Vec<Solid> {
    solids_cancellable(m, &|| false).unwrap_or_default()
}

fn solids_cancellable(m: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Solid>> {
    solids_among_cancellable(m, None, cancelled)
}

/// [`solids`] as `phased` has them, but the elements it leaves out: what tests hold a section's work to.
#[cfg(test)]
pub(crate) fn solids_phased(m: &Model, phased: &Phased) -> Vec<Solid> {
    let mut out = Vec::new();
    let (omitted, shafts) = (Some(&phased.omitted), Some(&phased.shafts));
    let _ = solids_by_batch(m, None, &|| false, (omitted, Plants::Simple, &Finer::new()), shafts, phased.phase.as_deref(), |batch| {
        out.extend(batch)
    });
    out
}

/// The solids left in a 3D view after its phase filter, with absent elements not cutting hosts.
pub(crate) fn solids_cancellable_for_view(m: &Model, view: Option<Id>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Solid>> {
    solids_cancellable_for_view_at(m, view, &Finer::new(), cancelled)
}

fn solids_cancellable_for_view_at(m: &Model, view: Option<Id>, finer: &Finer, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Solid>> {
    let own = view.or(m.default_3d()).and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
    let omitted = crate::graphics::omitted_by_phase(m, &own);
    let shafts_not_cutting = crate::graphics::shafts_not_cutting(m, &own);
    let phase = crate::graphics::phase_of(m, &own);
    let mut out = Vec::new();
    solids_by_batch(m, None, cancelled, (Some(&omitted), Plants::Simple, finer), Some(&shafts_not_cutting), phase, |batch| {
        out.extend(batch)
    })?;
    Some(out)
}

/// [`solids_cancellable`] of the elements `among` names (none: all), each made against the whole model, so each is what it
/// is in the whole scene.
pub(crate) fn solids_among_cancellable(
    m: &Model,
    among: Option<&BTreeSet<Id>>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Solid>> {
    let mut out = Vec::new();
    solids_by_batch(m, among, cancelled, (None, Plants::Simple, &Finer::new()), None, None, |batch| out.extend(batch))?;
    Some(out)
}

/// How many elements' solids [`solids_by_batch`] makes at a time: enough for every render thread, few enough that a big
/// model's solids are never all made at once.
const SOLID_BATCH: usize = 128 * 64;

/// The solids of the elements `among` names (none: every one), in the order [`solids`] makes them, handed to `put` a batch of
/// elements at a time, so what one batch takes is let go before the next is made; none when cancelled. `omitted` are left out,
/// and plants are drawn as `plants` says.
fn solids_by_batch(
    m: &Model,
    among: Option<&BTreeSet<Id>>,
    cancelled: &(dyn Fn() -> bool + Sync),
    (omitted, plants, finer): (Option<&BTreeSet<Id>>, Plants, &Finer),
    shafts_not_cutting: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
    mut put: impl FnMut(Vec<Solid>),
) -> Option<()> {
    if cancelled() {
        return None;
    }
    // What is on each host's faces is found through it: made once, not by every job.
    m.lookup();
    let elements: Vec<_> = solid_candidates(m, among).into_iter().filter(|(id, _)| !omitted.is_some_and(|ids| ids.contains(id))).collect();
    let index = walls::Index::new_omitting(m, omitted);
    if cancelled() {
        return None;
    }
    let Some(pool) = (elements.len() >= 1000).then(render_pool).flatten() else {
        put(solids_in_finer(m, &elements, Some(&index), shafts_not_cutting, phase, (plants, finer)));
        return Some(());
    };
    use rayon::prelude::*;
    for batch in elements.chunks(SOLID_BATCH) {
        // Collect indexed chunks before flattening: triangle order, depth ties and
        // picking are identical to the serial path. Each job owns its family cache.
        let parts = pool.install(|| {
            batch
                .par_chunks(128)
                .map(|chunk| (!cancelled()).then(|| solids_in_finer(m, chunk, Some(&index), shafts_not_cutting, phase, (plants, finer))))
                .collect::<Vec<_>>()
        });
        put(parts.into_iter().collect::<Option<Vec<_>>>()?.into_iter().flatten().collect());
    }
    Some(())
}

fn solid_candidates<'a>(m: &'a Model, among: Option<&BTreeSet<Id>>) -> Vec<(Id, &'a Element)> {
    match among {
        None => m.elements.iter().map(|(&id, e)| (id, e)).collect(),
        Some(ids) => ids.iter().filter_map(|&id| Some((id, m.elements.get(id)?))).collect(),
    }
}

/// What [`solids_and_extremes`] makes: the solids, each element's farthest points and its box.
pub(crate) type Made = (Vec<Solid>, Vec<(Id, Vec<P3>)>, Vec<Option<[P3; 2]>>);

/// Of `points`, those that may be the farthest any way across or up: each place in plan once, and the lowest and highest
/// (of those that aren't NaN, as `f64::min` and `f64::max` leave it out). The farthest of them any way is the farthest of
/// all, to the bit.
pub(crate) fn extremes(points: impl Iterator<Item = P3>) -> Vec<P3> {
    let mut seen = std::collections::HashSet::new();
    let (mut low, mut high): (Option<P3>, Option<P3>) = (None, None);
    let mut out = Vec::new();
    for p in points {
        if !p[2].is_nan() {
            if low.is_none_or(|l| p[2] < l[2]) {
                low = Some(p);
            }
            if high.is_none_or(|h| p[2] > h[2]) {
                high = Some(p);
            }
        }
        if seen.insert((p[0].to_bits(), p[1].to_bits())) {
            out.push(p);
        }
    }
    out.extend(low);
    out.extend(high);
    out
}

/// [`solids`] but the components', and each element's [`extremes`] (a component's from
/// [`crate::component_geometry::Components::extremes`], placed): the points that may be farthest any way. What a section's
/// frame and cut ask of the model, without the components' triangles (a section that cuts one makes its pieces then).
#[cfg(test)]
pub(crate) fn solids_and_extremes(m: &Model) -> Made {
    solids_and_extremes_cancellable(m, None, &|| false).unwrap_or_default()
}

/// [`solids_and_extremes`], as `phased` has them: of every element, those a view leaves out cutting none of the others.
pub(crate) fn solids_and_extremes_cancellable(m: &Model, phased: Option<&Phased>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Made> {
    solids_and_extremes_among(m, None, phased, cancelled, None)
}

/// The internal-coordinate boxes of the named elements' 3D geometry. Elements without geometry have no entry.
pub(crate) fn bounds_among(m: &Model, among: &BTreeSet<Id>) -> BTreeMap<Id, [P3; 2]> {
    if among.is_empty() {
        return BTreeMap::new();
    }
    let (_, placed, boxes) = solids_and_extremes_among(m, Some(among), None, &|| false, None).unwrap_or_default();
    placed
        .into_iter()
        .zip(boxes)
        .filter_map(|((id, _), bounds)| Some((id, bounds.filter(|b| b.iter().flatten().all(|v| v.is_finite()))?)))
        .collect()
}

/// Prepares a family's elevation, retaining the form identity of each opening's solids.
pub(crate) fn solids_and_extremes_capturing(m: &Model, capture: &crate::render::ElevationCapture) -> Option<Made> {
    solids_and_extremes_among(m, None, None, &|| false, Some(capture))
}

fn solids_and_extremes_among(
    m: &Model,
    among: Option<&BTreeSet<Id>>,
    phased: Option<&Phased>,
    cancelled: &(dyn Fn() -> bool + Sync),
    capture: Option<&crate::render::ElevationCapture>,
) -> Option<Made> {
    if cancelled() {
        return None;
    }
    // Without it, each element's levels and hosts are found by going through every element.
    m.lookup();
    let elements = solid_candidates(m, among);
    let index = walls::Index::new_omitting(m, phased.map(|p| &p.omitted));
    let (shafts, phase) = (phased.map(|p| &p.shafts), phased.and_then(|p| p.phase.as_deref()));
    if cancelled() {
        return None;
    }
    let part = |chunk: &[(Id, &Element)]| -> Option<Made> {
        let mut components = crate::component_geometry::Components::new(m);
        let (mut solids, mut placed) = (Vec::new(), Vec::new());
        for &(id, e) in chunk {
            if cancelled() {
                return None;
            }
            match e {
                Element::Component(c) => placed.push((id, components.extremes(c))),
                _ => {
                    let own = solids_in_capturing(m, &[(id, e)], Some(&index), &mut components, (shafts, phase, &Finer::new()), capture);
                    if !own.is_empty() {
                        placed.push((id, extremes(own.iter().flat_map(Solid::corners))));
                    }
                    solids.extend(own);
                }
            }
        }
        let boxes: Vec<Option<[P3; 2]>> = placed.iter().map(|(_, p): &(Id, Vec<P3>)| bounds(p.iter().copied())).collect();
        Some((solids, placed, boxes))
    };
    let parts = match (elements.len() >= 1000).then(render_pool).flatten() {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| elements.par_chunks(256).map(part).collect::<Vec<_>>())
        }
        None => vec![part(&elements)],
    };
    let (mut solids, mut placed, mut boxes) = (Vec::new(), Vec::new(), Vec::new());
    for part in parts {
        if cancelled() {
            return None;
        }
        let (s, p, b) = part?;
        solids.extend(s);
        placed.extend(p);
        boxes.extend(b);
    }
    Some((solids, placed, boxes))
}

/// The solids of `elements` in a view that makes `phased` of the model, each element's with its points that may be its farthest,
/// as [`solids_and_extremes_cancellable`] makes them: a component's points and no solids, another's points only where it has
/// solids. `index` is of the walls the view has.
pub(crate) fn element_solids(
    m: &Model,
    elements: &[(Id, &Element)],
    index: &walls::Index,
    phased: &Phased,
) -> HashMap<Id, (Vec<Solid>, Option<Vec<P3>>)> {
    let part = |chunk: &[(Id, &Element)]| {
        let mut components = crate::component_geometry::Components::new(m);
        let mut out = Vec::with_capacity(chunk.len());
        for &(id, e) in chunk {
            match e {
                Element::Component(c) => out.push((id, (Vec::new(), Some(components.extremes(c))))),
                _ => {
                    let own = solids_in_with(m, &[(id, e)], Some(index), &mut components, Some(&phased.shafts), phased.phase.as_deref());
                    let points = (!own.is_empty()).then(|| extremes(own.iter().flat_map(Solid::corners)));
                    out.push((id, (own, points)));
                }
            }
        }
        out
    };
    match (elements.len() >= 256).then(render_pool).flatten() {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| elements.par_chunks(32).map(part).collect::<Vec<_>>()).into_iter().flatten().collect()
        }
        None => part(elements).into_iter().collect(),
    }
}

/// As the full preparation oracle, but supported components supply conservative
/// boxes and empty point slots, marked in the list beside `placed`. Their exact
/// extrema can be resolved by the work.
pub(crate) fn solids_and_extremes_deferred(
    m: &Model,
    phased: Option<&Phased>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Made, Vec<bool>)> {
    if cancelled() {
        return None;
    }
    m.lookup();
    let elements: Vec<_> = m.elements.iter().map(|(&id, e)| (id, e)).collect();
    let index = walls::Index::new_omitting(m, phased.map(|p| &p.omitted));
    let (shafts, phase) = (phased.map(|p| &p.shafts), phased.and_then(|p| p.phase.as_deref()));
    if cancelled() {
        return None;
    }
    let plain = crate::component_geometry::plain_envelopes(
        m,
        elements.iter().filter_map(|(_, e)| match e {
            Element::Component(c) => Some(c),
            _ => None,
        }),
        cancelled,
    )?;
    let part = |chunk: &[(Id, &Element)]| -> Option<(Made, Vec<bool>)> {
        let mut components = crate::component_geometry::Components::new(m);
        let (mut solids, mut placed, mut boxes, mut deferred) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for &(id, e) in chunk {
            if cancelled() {
                return None;
            }
            if let Element::Component(c) = e {
                if let Some(envelope) = components.envelope(c, &plain) {
                    placed.push((id, Vec::new()));
                    boxes.push(Some(envelope));
                    deferred.push(true);
                } else {
                    let points = components.extremes(c);
                    boxes.push(bounds(points.iter().copied()));
                    placed.push((id, points));
                    deferred.push(false);
                }
            } else if let Some(reach) = lazy_run_box(m, id, e) {
                placed.push((id, Vec::new()));
                boxes.push(Some(reach));
                deferred.push(true);
            } else {
                let own = solids_in_with(m, &[(id, e)], Some(&index), &mut components, shafts, phase);
                if !own.is_empty() {
                    let points = extremes(own.iter().flat_map(Solid::corners));
                    boxes.push(bounds(points.iter().copied()));
                    placed.push((id, points));
                    deferred.push(false);
                }
                solids.extend(own);
            }
        }
        Some(((solids, placed, boxes), deferred))
    };
    let parts = match (elements.len() >= 1000).then(render_pool).flatten() {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| elements.par_chunks(256).map(part).collect::<Option<Vec<_>>>())?
        }
        None => vec![part(&elements)?],
    };
    let (mut solids, mut placed, mut boxes, mut deferred) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for ((s, p, b), d) in parts {
        if cancelled() {
            return None;
        }
        solids.extend(s);
        placed.extend(p);
        boxes.extend(b);
        deferred.extend(d);
    }
    Some(((solids, placed, boxes), deferred))
}

/// The box of a round run, whose tube is the most a work would hold and whose place alone says where it is: most are hidden,
/// and made only for a view that needs them. None for what isn't one, or has no finite box: made now. A steel tube (a CHS)
/// that may join runs on past its ends to the planes that cut it (`runs::joined_cap`), never farther than the widest arm
/// there is wide: its box takes the widest type of its category in plan round it.
fn lazy_run_box(m: &Model, id: Id, e: &Element) -> Option<[P3; 2]> {
    let r = e.run()?;
    // One that other elements cut is made with them.
    if m.material_priorities && weave::kind(m, id, e).is_some() {
        return None;
    }
    let g = m.run_geom(e)?;
    if !g.round {
        return None;
    }
    let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::primitive(m, id) else { return None };
    let joins = r.join && crate::runs::joinable(&g) && m.run_type(e).is_some_and(|t| t.profile.is_some());
    let past = match m.types.runs.get(e.category()) {
        Some(types) if joins => types.values().map(|t| t.width).filter(|w| w.is_finite()).fold(0.0, f64::max),
        _ => 0.0,
    };
    Some([[lo[0] - past, lo[1] - past, lo[2]], [hi[0] + past, hi[1] + past, hi[2]]])
}

/// Component `id`, `c`'s solids from `pieces`, its pieces placed: each in its material's colour, a curved one's facets one
/// surface, as a curved wall's are. A fitting is in its runs' system's colour and in their insulation, whose shells come last.
fn component_solids(
    m: &Model,
    id: Id,
    c: &crate::model::Component,
    pieces: Vec<crate::family::Piece>,
    capture: Option<(&Look, &crate::render::ElevationCapture)>,
) -> Vec<Solid> {
    let cut = m.families.get(&c.family).is_some_and(crate::family::Family::cuts_in_views);
    let [x, y, _] = m.component_placement(c).axes[0];
    let x = P2(x, y);
    let foliage = m.families.get(&c.family).and_then(|f| crate::plants::generic::foliage(f, &c.type_name));
    if let Some((look, capture)) = capture {
        capture.component(&pieces, x, look);
    }
    let system = m.elements.get(id).and_then(|e| m.system_colour(e));
    let insulation = m.fitting_insulation(c).map(|(carrier, i)| {
        let duct = if carrier == crate::routing::Carrier::Duct { crate::family::visibility::DUCT } else { 0 };
        (i.thickness, crate::family::visibility::INSULATION | duct, insulation_skin(m, &i.material))
    });
    let mut out = Vec::with_capacity(pieces.len());
    let mut shells = Vec::new();
    for piece in pieces {
        let (color, tex) = in_system(m, system, &piece.material, COMPONENT);
        let skins = component_skins(m, c, &piece, (color, tex));
        let part = component_part(foliage, &piece, 0);
        // The shell round it of the insulation of the runs it joins.
        if let Some((t, vis, (color, tex))) = insulation {
            shells.push(Solid::Mesh {
                owner: id,
                color,
                tex,
                tris: crate::routing::shape::grown(&piece.tris, t),
                caps: piece.caps,
                round: piece.round,
                shared: false,
                cut,
                vis,
                part: 0,
                flat_top: false,
                details: None,
            });
        }
        out.push(Solid::Mesh {
            owner: id,
            color,
            tex,
            tris: piece.tris,
            caps: piece.caps,
            round: piece.round,
            shared: false,
            cut,
            vis: crate::family::visibility::packed(piece.vis, x),
            part,
            flat_top: false,
            details: skins,
        });
    }
    out.extend(shells);
    out
}

/// The part a component's piece is of it, the component the `of`th of its bed's mix: its subcategory's, which a view hides
/// apart, else its canopy's where it is made of `foliage`, which a season tints.
fn component_part(foliage: Option<&str>, piece: &crate::family::Piece, of: usize) -> u8 {
    piece.sub.map_or_else(|| crate::site::season::part(foliage, &piece.material, of), crate::subcategory::tag)
}

/// The solids of an element whose preparation was deferred: a round run reads no wall, and a component no wall index.
pub(crate) fn lazy_solids(m: &Model, id: Id, e: &Element, components: &mut crate::component_geometry::Components) -> Vec<Solid> {
    solids_in_with(m, &[(id, e)], None, components, None, None)
}

/// The points that may be farthest of an element whose preparation was deferred, as preparing it would have found them.
pub(crate) fn lazy_points(m: &Model, id: Id, e: &Element, components: &mut crate::component_geometry::Components) -> Vec<P3> {
    match e {
        Element::Component(c) => components.extremes(c),
        _ => extremes(lazy_solids(m, id, e, components).iter().flat_map(Solid::corners)),
    }
}

/// Wall `id`'s solids: its prisms, round the rectangles of its doors and windows; where the family of one cuts it with voids
/// of its own ([`walls::host_voids_in`]), or a component on one of its faces does ([`Model::hosted_voids`]), each prism they
/// reach as triangles less them, a mesh a section cuts in its own shape. Should cutting fail (too many faces), every opening
/// cuts its rectangle.
/// Element `id`'s imported shape, where it is still the element it was drawn for ([`crate::imported::live`]): each part a mesh in
/// its material's colour, or `color` where it names none.
fn imported_solids(m: &Model, id: Id, color: Rgb) -> Option<Vec<Solid>> {
    let shape = crate::imported::live(m, id)?;
    Some(
        shape
            .parts
            .iter()
            .map(|p| {
                let color = m.materials.get(&p.material).map_or(color, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                Solid::Mesh {
                    owner: id,
                    color,
                    tex: 0,
                    tris: p.tris.to_vec(),
                    caps: 0,
                    round: false,
                    shared: false,
                    cut: true,
                    vis: 0,
                    part: 0,
                    flat_top: false,
                    details: None,
                }
            })
            .collect(),
    )
}

/// The colour an element's imported shape is drawn in where a part names no material: its kind's.
fn imported_color(e: &Element) -> Rgb {
    match e {
        Element::Floor(_) => SLAB,
        Element::Ceiling(_) => CEILING,
        Element::Roof(_) => ROOF,
        Element::StructuralColumn(_) => STRUCTURE,
        e if e.run().is_some() => STRUCTURE,
        _ => WALL,
    }
}

fn wall_solids(m: &Model, id: Id, index: Option<&walls::Index>, phase: Option<&str>) -> Vec<Solid> {
    let body = match wall_body(m, id, index, phase) {
        Ok(body) => body,
        Err(lofted) => return lofted,
    };
    // Its reveals last, by themselves: grooves that can't be cut are left out, and the wall keeps its openings and niches.
    let body = grooved(m, id, &body, index).unwrap_or(body);
    let mut out = framed(m, id, body, index);
    out.extend(sweep_solids(m, id, index, phase));
    out
}

/// Wall solids `body` with wall `id`'s reveals cut out of them; none where it has none that can be cut, or the cut fails.
fn grooved(m: &Model, id: Id, body: &[Solid], index: Option<&walls::Index>) -> Option<Vec<Solid>> {
    let grooves = walls::sweeps::reveals::meshes(m, id, index);
    if grooves.is_empty() {
        return None;
    }
    let straight = m.wall(id).is_some_and(|w| w.arc == 0.0);
    let cut = |grooves: &[Vec<[P3; 3]>]| cut_by_voids(m, id, WALL, body.to_vec(), grooves);
    m.derived.grooved(id, straight, body, grooves, cut).as_ref().clone()
}

/// Whether cutting wall `id`'s reveals fails, so that it is drawn without them ([`wall_solids`]).
pub(crate) fn grooves_fail(m: &Model, id: Id, index: &walls::Index) -> bool {
    !walls::sweeps::reveals::meshes(m, id, Some(index)).is_empty()
        && wall_body(m, id, Some(index), None).is_ok_and(|body| grooved(m, id, &body, Some(index)).is_none())
}

/// Wall `id`'s own solids with its openings, niches and joins cut out, before its reveals and its framing; as an error those of
/// a wall that leans, or meets one that does, whole as they are drawn.
fn wall_body(m: &Model, id: Id, index: Option<&walls::Index>, phase: Option<&str>) -> Result<Vec<Solid>, Vec<Solid>> {
    let mut voids = walls::host_voids_in_phase(m, id, index, phase);
    voids.extend(join_voids(m, id, index));
    wall_body_cut(m, id, index, &voids, phase)
}

/// The same wall pieces for drawing and measuring. Join Geometry is separate from the openings a schedule measures.
fn wall_body_cut(
    m: &Model,
    id: Id,
    index: Option<&walls::Index>,
    voids: &[Vec<[P3; 3]>],
    phase: Option<&str>,
) -> Result<Vec<Solid>, Vec<Solid>> {
    let prism = |p: walls::Prism| Solid::Prism {
        owner: id,
        color: WALL,
        tex: 0,
        ring: p.ring,
        bottom: p.bottom,
        top: p.top,
        curve: p.curve,
        part: 0,
        vis: 0,
    };
    let between = walls::between_voids(m, id, voids);
    // Lofted pieces, cut as a section cuts any mesh.
    let leaning = |voided: bool| -> Vec<Solid> {
        let pieces = if voided {
            walls::slant::pieces_apart_in_phase(m, id, index, &between, phase)
        } else {
            walls::slant::pieces_rect_in_phase(m, id, index, phase)
        };
        pieces
            .into_iter()
            .map(|tris| Solid::Mesh {
                owner: id,
                color: WALL,
                tex: 0,
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                tris,
                vis: 0,
                part: 0,
                flat_top: false,
                details: None,
            })
            .collect()
    };
    // Slanted, or joined to a slanted wall at an end: its ends move as it rises.
    if walls::slant::lofted_in_phase(m, id, index, phase) {
        let solids = leaning(true);
        let solids = if voids.is_empty() { solids } else { cut_by_voids(m, id, WALL, solids, voids).unwrap_or_else(|| leaning(false)) };
        return Err(solids.into_iter().map(|s| shared_faces(m, s)).collect());
    }
    let prisms = walls::prisms_apart_in_phase(m, id, index, &between, phase).into_iter().map(prism).collect();
    Ok(if voids.is_empty() {
        prisms
    } else {
        cut_by_voids(m, id, WALL, prisms, voids)
            .unwrap_or_else(|| walls::prisms_rect_in_phase(m, id, index, phase).into_iter().map(prism).collect())
    })
}

/// Roof `id`'s fascias and gutters ([`crate::fascia`], [`crate::gutter`]), each run a mesh of the roof's, in its material's colour (none, the roof's); a
/// section cuts them as it cuts any mesh.
fn fascia_solids(m: &Model, id: Id) -> Vec<Solid> {
    let fascias = crate::fascia::built(m, id).into_iter().map(|b| (b, crate::family::visibility::FASCIA));
    fascias
        .chain(crate::gutter::built(m, id).into_iter().map(|b| (b, crate::family::visibility::GUTTER)))
        .map(|(b, vis)| {
            let color = m.materials.get(&b.material).map_or(ROOF, |x| Rgb(x.color[0], x.color[1], x.color[2]));
            Solid::Mesh {
                owner: id,
                color,
                tex: skin(m, &b.material),
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                tris: b.tris,
                vis,
                part: 0,
                flat_top: false,
                details: None,
            }
        })
        .collect()
}

/// Downspout `id` ([`crate::downspout`]), a mesh in its type's material's colour; none where it can't be worked out.
fn downspout_solid(m: &Model, id: Id, d: &crate::downspout::Downspout) -> Option<Solid> {
    let shape = crate::downspout::shape(m, d).ok()?;
    let material = &m.types.downspout.get(&d.type_name)?.material;
    Some(Solid::Mesh {
        owner: id,
        color: m.materials.get(material).map_or(ROOF, |x| Rgb(x.color[0], x.color[1], x.color[2])),
        tex: skin(m, material),
        caps: 0,
        round: shape.round(),
        shared: false,
        cut: true,
        tris: shape.tris(),
        vis: 0,
        part: 0,
        flat_top: false,
        details: None,
    })
}

/// Truss `id`'s pieces ([`crate::truss`]), of every one of its run, a mesh for each in its section's material's colour; none where it can't be worked out.
fn truss_solids(m: &Model, id: Id, t: &crate::truss::Truss) -> Vec<Solid> {
    let (Some(ty), Some(worked)) = (m.types.truss.get(&t.type_name), crate::truss::worked(m, id)) else { return Vec::new() };
    let Ok(laid) = worked.as_ref() else { return Vec::new() };
    laid.places
        .iter()
        .flat_map(|p| crate::truss::solids(ty, &p.truss, &p.shape))
        .map(|(role, tris)| {
            let material = &ty.section(role).material;
            Solid::Mesh {
                owner: id,
                color: m.materials.get(material).map_or(STRUCTURE, |x| Rgb(x.color[0], x.color[1], x.color[2])),
                tex: skin(m, material),
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                tris,
                vis: 0,
                part: 0,
                flat_top: false,
                details: None,
            }
        })
        .collect()
}

/// Wall `id`'s sweeps ([`walls::sweeps`]), each a mesh in its material's colour (none, the wall's), with the circular
/// geometry retained for section cuts.
fn sweep_solids(m: &Model, id: Id, index: Option<&walls::Index>, phase: Option<&str>) -> Vec<Solid> {
    walls::sweeps::built_in_phase(m, id, index, phase)
        .into_iter()
        .map(|walls::sweeps::Built { tris, material, arc, .. }| {
            let color = m.materials.get(&material).map_or(WALL, |x| Rgb(x.color[0], x.color[1], x.color[2]));
            Solid::Mesh {
                owner: id,
                color,
                tex: skin(m, &material),
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                tris,
                vis: crate::family::visibility::SWEEP,
                part: 0,
                flat_top: false,
                details: arc.map(|arc| Arc::new(MeshDetails::Sweep(Box::new(arc)))),
            }
        })
        .collect()
}

/// A framed wall's solids ([`crate::framing`]): its `body` with its structure layer split off (`FRAMED`, drawn only where a
/// view hides Walls > Framing), and each member a prism in the framing's material (`MEMBER`), all the wall's, so they pick
/// it ([`crate::family::visibility::framing`]). A wall that isn't framed, or can't be, is its body.
fn framed(m: &Model, id: Id, body: Vec<Solid>, index: Option<&walls::Index>) -> Vec<Solid> {
    use crate::family::visibility::{FRAMED, MEMBER};
    let Some(w) = m.wall(id).filter(|w| m.wall_framing(w).is_some()) else { return body };
    let (Ok(Some(f)), Some((_, [lo, hi]))) =
        (crate::framing::wall_omitting(m, id, &|o| index.is_some_and(|index| index.omits(o))), crate::framing::structure(m, w))
    else {
        return body;
    };
    let axis = Axis::of(w);
    let off = |q: P2| axis.project(q).1;
    // Each piece: the side of the band under `lo`, the band, the side over `hi`.
    let sides = |ring: &[P2]| -> [(Vec<P2>, u32); 3] {
        let band = geom::clip(&geom::clip(ring, |q| off(q) - lo), |q| hi - off(q));
        [(geom::clip(ring, |q| lo - off(q)), 0), (band, FRAMED), (geom::clip(ring, |q| off(q) - hi), 0)]
    };
    let mut out = Vec::new();
    let mut meter = crate::csg::Meter::default();
    for s in body {
        match s {
            Solid::Prism { owner, color, tex, ring, bottom, top, curve, part, .. } => {
                for (ring, vis) in sides(&ring) {
                    if ring.len() >= 3 && geom::area(&ring).abs() > 1e-6 {
                        out.push(Solid::Prism { owner, color, tex, ring, bottom, top, curve, part, vis });
                    }
                }
            }
            // Cut by a family's voids: the band's part of it, as a mesh's layers are found ([`layered_with_at`]).
            Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, part, details, .. } => {
                let (lo3, hi3) = tri_box(&tris);
                let s = [lo3, hi3, [lo3[0], hi3[1], 0.0], [hi3[0], lo3[1], 0.0]].map(|p| axis.project(P2(p[0], p[1])).0);
                let (s0, s1) =
                    (s.iter().copied().fold(f64::INFINITY, f64::min) - 1.0, s.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 1.0);
                let ring = vec![axis.at(s0, lo), axis.at(s1, lo), axis.at(s1, hi), axis.at(s0, hi)];
                let mut slab = Vec::new();
                let (bottom, top) = (Plane::flat(lo3[2] - 1.0), Plane::flat(hi3[2] + 1.0));
                Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part: 0, vis: 0 }.tris(&mut slab);
                let slab: Vec<[P3; 3]> = slab.into_iter().map(|t| t.p).collect();
                let Ok((inside, outside)) = parted(&tris, curves_of(details.as_deref()), (&slab, &[]), &mut meter) else {
                    out.push(Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis: 0, part: 0, flat_top: false, details });
                    continue;
                };
                for ((tris, curves), vis) in [(outside, 0), (inside, FRAMED)] {
                    if !tris.is_empty() {
                        out.push(Solid::Mesh {
                            owner,
                            color,
                            tex,
                            tris,
                            caps: 0,
                            round: false,
                            shared,
                            cut,
                            vis,
                            part,
                            flat_top: false,
                            details: curved(curves),
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }
    let color = m.materials.get(&f.material).map_or(WALL, |x| Rgb(x.color[0], x.color[1], x.color[2]));
    let tex = skin(m, &f.material);
    // Each ply its own: a doubled stud is two, the joint between them seen.
    out.extend(f.members.iter().flat_map(crate::framing::edit::plies).map(|ply| {
        let p = f.prism(&ply);
        Solid::Prism { owner: id, color, tex, ring: p.ring, bottom: p.bottom, top: p.top, curve: None, part: 0, vis: MEMBER }
    }));
    out
}

/// A framed floor's solids ([`crate::framing::floor`]): its `body` cut at its structure layer's underside and top, that layer's
/// piece marked `FRAMED` (drawn only where a view hides Floors > Framing), and each member a prism in the framing's material
/// (`MEMBER`), all the floor's, so they pick it. A floor that isn't framed, or can't be, is its body.
fn framed_floor(m: &Model, id: Id, body: Vec<Solid>, phase: Option<&str>) -> Vec<Solid> {
    use crate::family::visibility::{FLOOR, FRAMED, MEMBER};
    let Some(Element::Floor(fl)) = m.elements.get(id) else { return body };
    let (Some((_, [lo, hi])), Ok(Some(f))) =
        (crate::framing::floor::framed_at(m, fl, phase), crate::framing::floor::floor_at(m, id, phase))
    else {
        return body;
    };
    let mut out = Vec::new();
    let mut meter = crate::csg::Meter::default();
    for s in body {
        match s {
            // Level: under the layer, the layer, over it.
            Solid::Slab { owner, color, tex, face, rise, .. } => {
                let ring: Vec<P2> = face.iter().map(|p| P2(p[0], p[1])).collect();
                let bottom = face.first().map_or(lo, |p| p[2]);
                for (z0, z1, vis) in [(bottom, lo, 0), (lo, hi, FRAMED | FLOOR), (hi, bottom + rise, 0)] {
                    if z1 - z0 > 1e-6 {
                        let (bottom, top) = (Plane::flat(z0), Plane::flat(z1));
                        out.push(Solid::Prism { owner, color, tex, ring: ring.clone(), bottom, top, curve: None, part: 0, vis });
                    }
                }
            }
            // Cut by the voids of what is on its faces: the layer's part of it, as a framed wall's is found ([`framed`]).
            Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, part, .. } => {
                let (lo3, hi3) = tri_box(&tris);
                let ring = vec![
                    P2(lo3[0] - 1.0, lo3[1] - 1.0),
                    P2(hi3[0] + 1.0, lo3[1] - 1.0),
                    P2(hi3[0] + 1.0, hi3[1] + 1.0),
                    P2(lo3[0] - 1.0, hi3[1] + 1.0),
                ];
                let mut band = Vec::new();
                Solid::Prism { owner, color, tex, ring, bottom: Plane::flat(lo), top: Plane::flat(hi), curve: None, part: 0, vis: 0 }
                    .tris(&mut band);
                let band: Vec<[P3; 3]> = band.into_iter().map(|t| t.p).collect();
                let parts = crate::csg::subtract(&tris, &band, &mut meter).and_then(|outside| {
                    let inside = if outside.is_empty() { tris.clone() } else { crate::csg::subtract(&tris, &outside, &mut meter)? };
                    Ok((inside, outside))
                });
                let Ok((inside, outside)) = parts else {
                    out.push(Solid::Mesh {
                        owner,
                        color,
                        tex,
                        tris,
                        caps,
                        round,
                        shared,
                        cut,
                        vis: 0,
                        part: 0,
                        flat_top: false,
                        details: None,
                    });
                    continue;
                };
                for (tris, vis) in [(outside, 0), (inside, FRAMED | FLOOR)] {
                    if !tris.is_empty() {
                        out.push(Solid::Mesh {
                            owner,
                            color,
                            tex,
                            tris,
                            caps: 0,
                            round: false,
                            shared,
                            cut,
                            vis,
                            part,
                            flat_top: false,
                            details: None,
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }
    let color = m.materials.get(&f.material).map_or(SLAB, |x| Rgb(x.color[0], x.color[1], x.color[2]));
    let tex = skin(m, &f.material);
    out.extend(f.members.iter().map(|member| {
        let p = f.prism(member);
        Solid::Prism { owner: id, color, tex, ring: p.ring, bottom: p.bottom, top: p.top, curve: None, part: 0, vis: MEMBER | FLOOR }
    }));
    out
}

/// A framed roof's solids ([`crate::framing::roof`]): each piece of its `body` cut at its structure layer's underside and top,
/// parallel to its slope, that layer's piece marked `FRAMED` (drawn only where a view hides Roofs > Framing), and each member a
/// prism in the framing's material (`MEMBER`), all the roof's, so they pick it. A roof that isn't framed, or can't be, is its
/// body.
fn framed_roof(m: &Model, id: Id, body: Vec<Solid>) -> Vec<Solid> {
    use crate::family::visibility::{FRAMED, MEMBER, ROOF as PIECE};
    let Some(Element::Roof(r)) = m.elements.get(id) else { return body };
    let (Some((_, [f0, f1])), Ok(Some(f))) = (crate::framing::roof::framed(m, r), crate::framing::roof::roof(m, id)) else {
        return body;
    };
    let mut out = Vec::new();
    let mut meter = crate::csg::Meter::default();
    // A piece from `under` up `rise`, plumb: under the layer, the layer, over it.
    let bands = |under: Plane, rise: f64| {
        let at = |share: f64| Plane { z: under.z + rise * share, g: under.g };
        [(at(0.0), at(f0), 0), (at(f0), at(f1), FRAMED | PIECE), (at(f1), at(1.0), 0)]
    };
    for s in body {
        match s {
            Solid::Slab { owner, color, tex, face, rise, .. } => {
                let Some(under) = Plane::of(&face) else {
                    out.push(Solid::Slab { owner, color, tex, face, rise, vis: 0 });
                    continue;
                };
                let ring: Vec<P2> = face.iter().map(|p| P2(p[0], p[1])).collect();
                for (bottom, top, vis) in bands(under, rise) {
                    if top.z - bottom.z > 1e-6 {
                        out.push(Solid::Prism { owner, color, tex, ring: ring.clone(), bottom, top, curve: None, part: 0, vis });
                    }
                }
            }
            // A mitred piece, its top not its underside's plane raised: its layers between the two, in their shares of it.
            Solid::Prism { owner, color, tex, ring, bottom: under, top: over, curve: None, part: 0, vis: 0 } => {
                let at = |share: f64| Plane { z: under.z + (over.z - under.z) * share, g: under.g + (over.g - under.g) * share };
                for (bottom, top, vis) in [(at(0.0), at(f0), 0), (at(f0), at(f1), FRAMED | PIECE), (at(f1), at(1.0), 0)] {
                    if ring.iter().any(|q| top.at(*q) - bottom.at(*q) > 1e-6) {
                        out.push(Solid::Prism { owner, color, tex, ring: ring.clone(), bottom, top, curve: None, part: 0, vis });
                    }
                }
            }
            // Cut by the voids of what is on its faces: the layer's part of it, in the slope its middle lies over, as a framed
            // floor's is found ([`framed_floor`]).
            Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, part, .. } => {
                let (lo3, hi3) = tri_box(&tris);
                let mid = P2((lo3[0] + hi3[0]) / 2.0, (lo3[1] + hi3[1]) / 2.0);
                let piece = m.roof_prisms(r).into_iter().find(|(ring, ..)| geom::contains(ring, mid));
                let Some((_, under, top)) = piece else {
                    out.push(Solid::Mesh {
                        owner,
                        color,
                        tex,
                        tris,
                        caps,
                        round,
                        shared,
                        cut,
                        vis: 0,
                        part: 0,
                        flat_top: false,
                        details: None,
                    });
                    continue;
                };
                let [_, (bottom, up, _), _] = bands(under, top.at(mid) - under.at(mid));
                let ring = vec![
                    P2(lo3[0] - 1.0, lo3[1] - 1.0),
                    P2(hi3[0] + 1.0, lo3[1] - 1.0),
                    P2(hi3[0] + 1.0, hi3[1] + 1.0),
                    P2(lo3[0] - 1.0, hi3[1] + 1.0),
                ];
                let mut band = Vec::new();
                Solid::Prism { owner, color, tex, ring, bottom, top: up, curve: None, part: 0, vis: 0 }.tris(&mut band);
                let band: Vec<[P3; 3]> = band.into_iter().map(|t| t.p).collect();
                let parts = crate::csg::subtract(&tris, &band, &mut meter).and_then(|outside| {
                    let inside = if outside.is_empty() { tris.clone() } else { crate::csg::subtract(&tris, &outside, &mut meter)? };
                    Ok((inside, outside))
                });
                let Ok((inside, outside)) = parts else {
                    out.push(Solid::Mesh {
                        owner,
                        color,
                        tex,
                        tris,
                        caps,
                        round,
                        shared,
                        cut,
                        vis: 0,
                        part: 0,
                        flat_top: false,
                        details: None,
                    });
                    continue;
                };
                for (tris, vis) in [(outside, 0), (inside, FRAMED | PIECE)] {
                    if !tris.is_empty() {
                        out.push(Solid::Mesh {
                            owner,
                            color,
                            tex,
                            tris,
                            caps: 0,
                            round: false,
                            shared,
                            cut,
                            vis,
                            part,
                            flat_top: false,
                            details: None,
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }
    let color = m.materials.get(&f.material).map_or(ROOF, |x| Rgb(x.color[0], x.color[1], x.color[2]));
    let tex = skin(m, &f.material);
    out.extend(f.members.iter().map(|member| {
        let p = f.prism(member);
        Solid::Prism { owner: id, color, tex, ring: p.ring, bottom: p.bottom, top: p.top, curve: None, part: 0, vis: MEMBER | PIECE }
    }));
    out
}

/// A lofted curved wall's piece, its triangles on the wall's faces (cones round its arc, leaning as it leans) put last and
/// `shared`, so its strips' faces are one smooth surface, shaded across and drawn with no edge between them, as an upright
/// curved wall's are, though each strip is a piece of its own. A straight wall's pieces are `shared` too, so their flat faces are
/// numbered by plane, as an upright wall's prisms are: one face along the wall, with no line where one piece meets the next
/// beside or under an opening (#794). Any other solid as it is.
fn shared_faces(m: &Model, solid: Solid) -> Solid {
    let Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, details: _, flat_top: _ } = solid else { return solid };
    let as_it_was = |tris| Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, flat_top: false, details: None };
    let Some(w) = m.wall(owner) else { return as_it_was(tris) };
    let axis = Axis::of(w);
    if axis.centre().is_none() {
        return Solid::Mesh { owner, color, tex, tris, caps, round, shared: true, cut, vis, part, flat_top: false, details: None };
    }
    let base = m.own_base(w);
    let rate = walls::lean(m, w, base + 1.0) - walls::lean(m, w, base);
    let limit = 10f64.to_radians().cos();
    let on_face = |t: &[P3; 3]| {
        let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        if dot(n, n) < 0.5 {
            return false;
        }
        let (s, _) = axis.project(P2((t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0));
        // The face there runs along the wall and up it, leaning `rate` across for each mm it rises.
        let (along, across) = (axis.tangent(s), axis.at(s, 1.0) - axis.at(s, 0.0));
        let face = unit(cross([along.0, along.1, 0.0], [across.0 * rate, across.1 * rate, 1.0]));
        dot(n, face).abs() > limit
    };
    let (faces, rest): (Vec<[P3; 3]>, Vec<[P3; 3]>) = tris.into_iter().partition(on_face);
    if faces.is_empty() {
        return as_it_was(rest);
    }
    let caps = rest.len();
    Solid::Mesh {
        owner,
        color,
        tex,
        tris: rest.into_iter().chain(faces).collect(),
        caps,
        round: true,
        shared: true,
        cut,
        vis,
        part,
        flat_top: false,
        details: None,
    }
}

/// True when the two triangle bounding boxes have a positive-volume intersection.
pub(crate) fn boxes_overlap(a: &[[P3; 3]], b: &[[P3; 3]]) -> bool {
    let ((lo, hi), (v, w)) = (tri_box(a), tri_box(b));
    (0..3).all(|i| lo[i] < w[i] && v[i] < hi[i])
}

pub(crate) fn mesh_volume(tris: &[[P3; 3]]) -> f64 {
    let base = tris.first().map_or([0.0; 3], |t| t[0]);
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|p| sub(p, base));
            dot(a, cross(b, c)) / 6.0
        })
        .sum::<f64>()
        .abs()
}

/// What wall `id` holds, mm³, whole or less what its doors, its windows and the voids that cut it take (with `openings`),
/// measured on the solid the view draws before Join Geometry: its prisms, or its lofted pieces where it leans or meets a wall
/// that does ([`walls::slant::lofted`]), less its voids ([`walls::host_voids_in`]). Should cutting fail, every opening takes its
/// rectangle, as in the view ([`wall_solids`]). Kept with the model until something it depends on changes.
pub(crate) fn wall_volume(m: &Model, id: Id, openings: bool) -> f64 {
    m.derived.wall_volume(m, id, openings, || measured_wall_volume(m, id, openings))
}

fn measured_wall_volume(m: &Model, id: Id, openings: bool) -> f64 {
    let lofted = walls::slant::lofted(m, id, None);
    let voids = if openings { walls::host_voids_in(m, id, None) } else { Vec::new() };
    let prisms = |p: Vec<walls::Prism>| p.iter().map(walls::prism_volume).sum::<f64>();
    let pieces = |p: Vec<Vec<[P3; 3]>>| p.iter().map(|t| mesh_volume(t)).sum::<f64>();
    if voids.is_empty() {
        return if lofted { pieces(walls::slant::pieces(m, id, openings, None)) } else { prisms(walls::prisms(m, id, openings)) };
    }
    volume_less(own_meshes_apart(m, id, None, &walls::between_voids(m, id, &voids)), &voids).unwrap_or_else(|| {
        if lofted {
            pieces(walls::slant::pieces_rect_in_phase(m, id, None, None))
        } else {
            prisms(walls::prisms_rect_in_phase(m, id, None, None))
        }
    })
}

/// What closed `meshes` hold less `voids`, mm³. None if cutting exceeds the face budget.
fn volume_less(meshes: Vec<Vec<[P3; 3]>>, voids: &[Vec<[P3; 3]>]) -> Option<f64> {
    let mut meter = crate::csg::Meter::default();
    let mut total = 0.0;
    for mut mesh in meshes {
        for v in voids {
            if !mesh.is_empty() && boxes_overlap(&mesh, v) {
                mesh = crate::csg::subtract(&mesh, v, &mut meter).ok()?;
            }
        }
        total += mesh_volume(&mesh);
    }
    Some(total)
}

/// The volume of what wall `id` is drawn as, mm³, its reveals cut and its sweeps left out.
#[cfg(test)]
pub(crate) fn drawn_wall_volume(m: &Model, id: Id) -> f64 {
    let own = wall_solids(m, id, None, None);
    let mesh = |s: &Solid| {
        let mut made = Vec::new();
        s.tris(&mut made);
        mesh_volume(&made.into_iter().map(|t| t.p).collect::<Vec<_>>())
    };
    own.iter().filter(|s| !matches!(s, Solid::Mesh { vis, .. } if *vis & crate::family::visibility::SWEEP != 0)).map(mesh).sum()
}

/// Whether an outward-facing, closed tool removes any material from one outward-facing product mesh.
pub(crate) fn removes_material(mesh: &[[P3; 3]], tool: &[[P3; 3]], meter: &mut crate::csg::Meter) -> bool {
    boxes_overlap(mesh, tool) && crate::csg::subtract(mesh, tool, meter).is_ok_and(|left| mesh_volume(mesh) - mesh_volume(&left) > 1e-6)
}

/// Validate the complete edit against the material left after existing cuts, with one CSG work budget.
pub(crate) fn takes_from_target(m: &Model, id: Id, voids: &[Vec<[P3; 3]>]) -> Result<bool, String> {
    let index = m.wall_index();
    let wall = m.wall(id).is_some();
    let mut existing =
        if wall { walls::host_voids_in(m, id, Some(&index)) } else { m.hosted_voids(id).into_iter().flat_map(|(_, v)| v).collect() };
    existing.extend(join_voids(m, id, Some(&index)));
    // A wall is cut a stretch at a time, as it is drawn: what a long one of many arched windows can take is what it is drawn with.
    let own = own_meshes_apart(m, id, Some(&index), &walls::between_voids(m, id, &existing));
    if wall {
        existing.extend(walls::sweeps::reveals::meshes(m, id, Some(&index)));
    }
    let mut meter = crate::csg::Meter::default();
    let mut removed = 0.0;
    for mut mesh in own {
        for v in &existing {
            if boxes_overlap(&mesh, v) {
                mesh = crate::csg::subtract(&mesh, v, &mut meter)?;
            }
        }
        let before = mesh_volume(&mesh);
        for v in voids {
            if boxes_overlap(&mesh, v) {
                mesh = crate::csg::subtract(&mesh, v, &mut meter)?;
            }
        }
        removed += (before - mesh_volume(&mesh)).max(0.0);
    }
    Ok(removed > 1000.0)
}

/// The closed meshes of a wall before subtracting openings, with the same opening and profile stations as its solid.
pub(crate) fn wall_envelope(m: &Model, id: Id, index: Option<&walls::Index>) -> Vec<Vec<[P3; 3]>> {
    if walls::slant::lofted(m, id, index) {
        return walls::slant::envelope(m, id, index);
    }
    walls::envelope_prisms(m, id, index)
        .into_iter()
        .map(|p| {
            Solid::Prism { owner: id, color: WALL, tex: 0, ring: p.ring, bottom: p.bottom, top: p.top, curve: p.curve, part: 0, vis: 0 }
                .triangles()
        })
        .collect()
}

/// The closed meshes used for cutting and joining, before other elements cut them. Use the same wall lofts
/// as the view, including the ends of upright walls that follow a slanted neighbour.
pub(crate) fn own_meshes(m: &Model, id: Id, index: Option<&walls::Index>) -> Vec<Vec<[P3; 3]>> {
    own_meshes_apart(m, id, index, &[])
}

/// [`own_meshes`], a wall's cut across at `between` too ([`walls::between_voids`]).
fn own_meshes_apart(m: &Model, id: Id, index: Option<&walls::Index>, between: &[f64]) -> Vec<Vec<[P3; 3]>> {
    if let Some(Element::Component(c)) = m.elements.get(id) {
        let place = m.component_placement(c);
        return m
            .component_family_pieces(c)
            .into_iter()
            .filter_map(|p| {
                let volume = crate::project_geometry::occupied(&p.tris)?;
                Some(
                    p.tris
                        .into_iter()
                        .map(|mut t| {
                            if volume < 0.0 {
                                t.swap(1, 2);
                            }
                            t.map(|q| place.place(q))
                        })
                        .collect(),
                )
            })
            .collect();
    }
    let valid = |v: &Vec<[P3; 3]>| !v.is_empty() && v.iter().flatten().all(|p| p.iter().all(|x| x.is_finite()));
    let solids: Vec<Solid> = match m.elements.get(id) {
        Some(Element::Wall(_)) if walls::slant::lofted_in_phase(m, id, index, None) => {
            return walls::slant::pieces_apart_in_phase(m, id, index, between, None).into_iter().filter(valid).collect();
        }
        Some(Element::Wall(_)) => walls::prisms_apart_in_phase(m, id, index, between, None)
            .into_iter()
            .map(|p| Solid::Prism {
                owner: id,
                color: WALL,
                tex: 0,
                ring: p.ring,
                bottom: p.bottom,
                top: p.top,
                curve: p.curve,
                part: 0,
                vis: 0,
            })
            .collect(),
        Some(e @ (Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_))) => slab_solids(m, id, e, None, None),
        // The ground: each of its slabs a closed prism, which cuts what lies in it (Cut Geometry with a toposolid).
        Some(Element::Toposolid(t)) => m
            .toposolid_slabs(t)
            .into_iter()
            .map(|s| Solid::Prism {
                owner: id,
                color: SLAB,
                tex: 0,
                ring: s.ring,
                bottom: s.bottom,
                top: s.top,
                curve: None,
                part: 0,
                vis: 0,
            })
            .collect(),
        _ => Vec::new(),
    };
    solids
        .iter()
        .map(|s| {
            let mut made = Vec::new();
            s.tris(&mut made);
            made.into_iter().map(|t| t.p).collect::<Vec<[P3; 3]>>()
        })
        .filter(valid)
        .collect()
}

/// What Join Geometry cuts element `id` with (T23): the own solids ([`own_meshes`]) of each element its `joined_by` names, as
/// they are before anything cuts them, so nothing recurses (and joins never go round in a loop: `join_geometry` refuses one).
pub(crate) fn join_voids(m: &Model, id: Id, index: Option<&walls::Index>) -> Vec<Vec<[P3; 3]>> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    // A curtain wall's own solid is never drawn: it neither cuts nor is cut, though its type became a curtain one after the
    // join was made (`Model::curtain_refusal`; `warnings` says so).
    if m.curtain_refusal(id).is_some() {
        return Vec::new();
    }
    e.joined_by()
        .iter()
        .filter_map(|g| m.elements.id(*g))
        .filter(|by| !index.is_some_and(|index| index.omits(*by)))
        .filter(|by| m.curtain_refusal(*by).is_none())
        .flat_map(|by| own_meshes(m, by, index))
        .collect()
}

/// How near two elements' solids must come to meet, mm: within it, two that only share a face (a floor under a wall's foot)
/// meet, as their faces do.
const TOUCH: f64 = 1.0;

/// Whether elements `a` and `b` meet, as Join Geometry asks before it joins them: one's own solids, as they are or moved
/// [`TOUCH`] along an axis, take more than 100 mm³ of the other's ([`crate::csg::subtract`]). So two that overlap meet, and
/// so do two that share a face of a square centimetre or more; two that touch along an edge or a point, or not at all, don't.
pub(crate) fn meets(m: &Model, a: Id, b: Id, index: Option<&walls::Index>) -> bool {
    let volume = |tris: &[[P3; 3]]| tris.iter().map(|[p, q, r]| dot(*p, cross(*q, *r)) / 6.0).sum::<f64>().abs();
    let (cutters, cut) = (own_meshes(m, a, index), own_meshes(m, b, index));
    let mut meter = crate::csg::Meter::default();
    let shifts = [
        [0.0, 0.0, 0.0],
        [TOUCH, 0.0, 0.0],
        [-TOUCH, 0.0, 0.0],
        [0.0, TOUCH, 0.0],
        [0.0, -TOUCH, 0.0],
        [0.0, 0.0, TOUCH],
        [0.0, 0.0, -TOUCH],
    ];
    cut.iter().any(|x| {
        let (lo, hi) = tri_box(x);
        let whole = volume(x);
        cutters.iter().any(|y| {
            let (ylo, yhi) = tri_box(y);
            if !(0..3).all(|c| ylo[c] <= hi[c] + TOUCH && lo[c] <= yhi[c] + TOUCH) {
                return false;
            }
            shifts.iter().any(|s| {
                let moved: Vec<[P3; 3]> = y.iter().map(|t| t.map(|p| [p[0] + s[0], p[1] + s[1], p[2] + s[2]])).collect();
                crate::csg::subtract(x, &moved, &mut meter).is_ok_and(|left| whole - volume(&left) > 100.0)
            })
        })
    })
}

/// Cut the solids each void reaches into meshes, keeping the others as they are. None if cutting exceeds the face budget.
/// A long edge can meet several shorter edges after a cut. Keep straight walls numbered by plane so those splits draw no lines;
/// a curved wall's strips, each cut by itself, keep which of its faces, or of a void's curved surfaces, each triangle is on.
///
/// [`crate::derived::Derived::grooved`] keeps its answers for a wall by `solids`, `voids` and whether the wall is straight: whatever
/// else it comes to read of the model goes into what that compares.
fn cut_by_voids(m: &Model, owner: Id, color: Rgb, solids: Vec<Solid>, voids: &[Vec<[P3; 3]>]) -> Option<Vec<Solid>> {
    let shared =
        m.wall(owner).is_some_and(|w| w.arc == 0.0) || solids.iter().any(|s| matches!(s, Solid::Mesh { shared: true, round: false, .. }));
    let boxes: Vec<(P3, P3)> = voids.iter().map(|v| tri_box(v)).collect();
    let of_curve = |s: &Solid| match s {
        Solid::Prism { curve, .. } => curve.is_some(),
        Solid::Mesh { details, .. } => !curves_of(details.as_deref()).is_empty(),
        _ => false,
    };
    // Each void's curved surfaces, numbered past those an earlier cut left.
    let mut last = 2;
    let bends = solids.iter().any(of_curve);
    for s in &solids {
        if let Solid::Mesh { details, .. } = s {
            last = curves_of(details.as_deref()).iter().copied().fold(last, u32::max);
        }
    }
    let marks: Vec<Vec<u32>> = voids
        .iter()
        .filter(|_| bends)
        .map(|v| {
            let first = last + 1;
            last = last.saturating_add(v.len() as u32);
            facets(v).0.into_iter().map(|k| k.map_or(0, |k| first.saturating_add(k as u32))).collect()
        })
        .collect();
    let mut meter = crate::csg::Meter::default();
    let mut out = Vec::new();
    for solid in solids {
        let mut made = Vec::new();
        solid.tris(&mut made);
        let bent = of_curve(&solid);
        let mut tags: Vec<u32> = if bent { made.iter().map(|t| curve_tag(t.curve)).collect() } else { Vec::new() };
        let mut tris: Vec<[P3; 3]> = made.into_iter().map(|t| t.p).collect();
        let (lo, hi) = tri_box(&tris);
        let reached: Vec<usize> = (0..voids.len()).filter(|&k| (0..3).all(|c| boxes[k].0[c] < hi[c] && lo[c] < boxes[k].1[c])).collect();
        if reached.is_empty() {
            out.push(solid);
            continue;
        }
        for k in reached {
            let mark = marks.get(k).filter(|_| bent).map_or(&[][..], Vec::as_slice);
            (tris, tags) = crate::csg::subtract_tagged(&tris, &tags, &voids[k], mark, &mut meter).ok()?;
        }
        let details = curved(tags);
        if !tris.is_empty() {
            out.push(Solid::Mesh {
                owner,
                color,
                tex: 0,
                caps: 0,
                round: false,
                shared: shared || details.is_some(),
                cut: true,
                tris,
                vis: 0,
                part: 0,
                flat_top: false,
                details,
            });
        }
    }
    Some(out)
}

/// A floor's, a ceiling's or a roof's solids, as its type and shape make them, before anything placed on its faces cuts it.
fn slab_solids(m: &Model, id: Id, e: &Element, omitted: Option<&BTreeSet<Id>>, phase: Option<&str>) -> Vec<Solid> {
    let mut out = Vec::new();
    match e {
        // Under a variable layer, a shaped floor's underside is level: each piece a prism from it up to its top.
        Element::Floor(f) if m.floor_under_at(f, phase).is_some() => {
            for (ring, bottom, top) in m.floor_prisms_at(f, phase) {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                for piece in m.less_shafts_excluding(&bottom.lift(&ring), rise, omitted, &f.shaft_exclusions).0 {
                    out.push(Solid::Prism {
                        owner: id,
                        color: SLAB,
                        tex: floor_slab_tex(m, f, phase),
                        ring: piece,
                        bottom,
                        top,
                        curve: None,
                        part: 0,
                        vis: 0,
                    });
                }
            }
        }
        Element::Floor(f) => {
            // Cut into regions by the rooms of this phase: a solid a region, in its own
            // top layer's texture where it has a composition of its own, and what no
            // region covers (under the walls) in the element's.
            match crate::room_outline::regions_read(m, e, id, phase).filter(|_| f.shape.is_empty() && f.slope == 0.0) {
                Some(regions) => {
                    // The element's top as every reader has it — a demolished top
                    // layer inherited past its phase has taken the top down with
                    // it — and a cell's own top that plus its rise: its structure
                    // stays put and its finish grows up, as the sill over it does.
                    let top = m.elevation(f.level) + m.floor_top_offset_at(f, phase);
                    for region in &regions {
                        let layers = crate::room_outline::region_layers(m, e, region, phase);
                        let depth: f64 = layers.iter().map(|l| l.thickness.max(0.0)).sum();
                        let cell_top = top + m.floor_region_rise(e, region, phase);
                        let tex = layers.first().map_or(0, |l| skin(m, &l.material)) & TEXTURE;
                        for piece in crate::room_outline::region_pieces(region) {
                            let face: Vec<P3> = piece.iter().map(|q| [q.0, q.1, cell_top - depth]).collect();
                            slabs(&mut out, m, id, SLAB, face, depth, tex, omitted, &f.shaft_exclusions);
                        }
                    }
                    let depth = m.floor_depth_at(f, phase);
                    for piece in crate::room_outline::remainder_pieces(&f.boundary, &f.openings, &regions) {
                        let face: Vec<P3> = piece.iter().map(|q| [q.0, q.1, top - depth]).collect();
                        slabs(&mut out, m, id, SLAB, face, depth, floor_slab_tex(m, f, phase), omitted, &f.shaft_exclusions);
                    }
                }
                None => {
                    for (face, rise) in m.floor_slabs_at(f, phase) {
                        slabs(&mut out, m, id, SLAB, face, rise, floor_slab_tex(m, f, phase), omitted, &f.shaft_exclusions);
                    }
                }
            }
        }
        // The site's ground: one mesh of its top's pieces, each a slab down to the plane under it, less the shafts through it.
        // With Smooth Shading its top shades as one smooth surface, else facet by facet; either way no edge runs between its
        // facets, its folds being its Folding Lines (`strokes_of_element`).
        Element::Toposolid(t) => {
            // Its type's layers each a mesh of its own, in its material: the finish is the top and a band round the sides,
            // and what lies under it shows on the sides below, as a floor's layers do. A type of no layers is one mesh.
            let layers = m.type_layers("toposolid", &t.type_name);
            let slabs = m.toposolid_slabs(t);
            let meshes: Vec<(Vec<crate::site::topo::Slab>, Rgb, u32)> = if layers.len() < 2 {
                vec![(slabs, SLAB, slab_tex(m, "toposolid", &t.type_name))]
            } else {
                let variable = m.toposolid_under(t).map(|(_, v)| v);
                crate::site::topo::layer_slabs(&slabs, layers, variable)
                    .into_iter()
                    .zip(layers)
                    .map(|(slabs, l)| {
                        let colour = m.materials.get(&l.material).map_or(SLAB, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                        (slabs, colour, skin(m, &l.material) & TEXTURE)
                    })
                    .collect()
            };
            for (slabs, color, tex) in meshes {
                let mut pieces = Vec::new();
                for slab in slabs {
                    let (rings, shafts) = m.less_shafts_omitting(&slab.floor(), slab.rise(), omitted);
                    if shafts.is_empty() {
                        pieces.push(slab);
                    } else {
                        pieces.extend(rings.into_iter().map(|ring| crate::site::topo::Slab { ring, ..slab.clone() }));
                    }
                }
                let (tris, caps) = crate::site::topo::ground_mesh(&pieces);
                if !tris.is_empty() {
                    out.push(Solid::Mesh {
                        owner: id,
                        color,
                        tex,
                        tris,
                        caps,
                        round: t.smooth,
                        shared: false,
                        cut: false,
                        vis: 0,
                        part: 0,
                        details: None,
                        flat_top: !t.smooth,
                    });
                }
            }
            // Its curbs: each stretch a closed solid of its own, which a section cuts.
            for stretch in &crate::site::path::stretches(m, t) {
                let tris = crate::site::path::solid(stretch);
                if tris.is_empty() {
                    continue;
                }
                let material = crate::site::path::runs(t).first().map(|r| r.curb.material.clone()).unwrap_or_default();
                out.push(Solid::Mesh {
                    owner: id,
                    color: m.materials.get(&material).map_or(CURB, |x| Rgb(x.color[0], x.color[1], x.color[2])),
                    tex: 0,
                    tris,
                    caps: 0,
                    round: false,
                    shared: false,
                    cut: true,
                    vis: 0,
                    part: 0,
                    details: None,
                    flat_top: false,
                });
            }
        }
        // A toposurface: one mesh of its triangles, with no thickness and no sides, shaded as a toposolid's top is.
        Element::Toposurface(t) => {
            let tris = t.mesh();
            if !tris.is_empty() {
                out.push(Solid::Mesh {
                    owner: id,
                    color: m.materials.get(&t.material).map_or(SLAB, |x| Rgb(x.color[0], x.color[1], x.color[2])),
                    tex: 0,
                    tris,
                    caps: 0,
                    round: t.smooth,
                    shared: false,
                    cut: false,
                    vis: 0,
                    part: 0,
                    details: None,
                    flat_top: !t.smooth,
                });
            }
        }
        // A roof soffit: its type's thickness under its top, level or along its slope.
        Element::Soffit(so) => {
            for (face, rise) in m.soffit_slabs(so) {
                slabs(&mut out, m, id, CEILING, face, rise, slab_tex(m, "soffit", &so.type_name), omitted, &[]);
            }
        }
        Element::Ceiling(c) => {
            let tex = ceiling_slab_tex(m, c, phase);
            if !c.sloped() {
                // Cut into regions by the rooms of this phase, as a floor is: a solid a
                // region, in its own bottom layer's texture.
                match crate::room_outline::regions_read(m, e, id, phase) {
                    Some(regions) => {
                        let bottom = m.elevation(c.level) + m.ceiling_bottom_offset_at(c, phase);
                        for region in &regions {
                            let layers = crate::room_outline::region_layers(m, e, region, phase);
                            let depth: f64 = layers.iter().map(|l| l.thickness.max(0.0)).sum();
                            // The cell's own underside, as a floor cell's
                            // top: the structure stays put and a lining
                            // under it drops the finished face.
                            let cell_bottom = m.elevation(c.level) + m.ceiling_region_bottom_offset_at(e, region, phase);
                            let tex = layers.last().map_or(0, |l| skin(m, &l.material)) & TEXTURE;
                            for piece in crate::room_outline::region_pieces(region) {
                                let face: Vec<P3> = piece.iter().map(|q| [q.0, q.1, cell_bottom]).collect();
                                slabs(&mut out, m, id, CEILING, face, depth, tex, omitted, &[]);
                            }
                        }
                        let depth = m.ceiling_depth_at(c, phase);
                        for piece in crate::room_outline::remainder_pieces(&c.boundary, &c.openings, &regions) {
                            let face: Vec<P3> = piece.iter().map(|q| [q.0, q.1, bottom]).collect();
                            slabs(&mut out, m, id, CEILING, face, depth, tex, omitted, &[]);
                        }
                    }
                    None => {
                        for (face, rise) in m.ceiling_slabs_at(c, phase) {
                            slabs(&mut out, m, id, CEILING, face, rise, tex, omitted, &[]);
                        }
                    }
                }
                return out;
            }
            // A sloped one's tops meet over where its undersides do, so its pieces aren't all of one plumb thickness.
            for (ring, bottom, top) in m.ceiling_prisms_at(c, phase) {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                for piece in m.less_shafts_excluding(&bottom.lift(&ring), rise, omitted, &[]).0 {
                    out.push(Solid::Prism { owner: id, color: CEILING, tex, ring: piece, bottom, top, curve: None, part: 0, vis: 0 });
                }
            }
        }
        // Under a variable layer, a shaped roof's underside is level, faces of different slopes are mitred, under the
        // roof's top where they are (`Model::roof_tops`), and a two cut Rafter Cut gives its eaves' pieces undersides of
        // their own: each piece a prism from its underside up to its top.
        Element::Roof(r) => {
            let tops = m.roof_tops(r);
            if tops.is_none() && m.roof_under(r).is_none() && r.rafter_cut.is_plumb() {
                for (face, rise) in m.roof_slabs(r) {
                    slabs(&mut out, m, id, ROOF, face, rise, slab_tex(m, "roof", &r.type_name), omitted, &[]);
                }
                return out;
            }
            for (ring, bottom, top) in m.roof_prisms_under(r, tops) {
                let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
                for piece in m.less_shafts_excluding(&bottom.lift(&ring), rise, omitted, &[]).0 {
                    out.push(Solid::Prism {
                        owner: id,
                        color: ROOF,
                        tex: slab_tex(m, "roof", &r.type_name),
                        ring: piece,
                        bottom,
                        top,
                        curve: None,
                        part: 0,
                        vis: 0,
                    });
                }
            }
        }
        _ => {}
    }
    out
}

/// Floor, ceiling or roof `id`'s solids: [`slab_solids`], less the voids of the components on its faces that reach it
/// ([`Model::hosted_voids`]); should cutting fail, uncut.
/// The solids of floor, roof or toposolid `id` that reach over the box from `lo` to `hi` in plan (a mesh's triangles
/// there only): what a railing on it stands on.
pub(crate) fn top_solids(m: &Model, id: Id, (lo, hi): (P2, P2)) -> Vec<Solid> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let pad = 10.0;
    let near = |q: &[P3]| {
        let (a, b) = q.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(a, b), p| {
            (P2(a.0.min(p[0]), a.1.min(p[1])), P2(b.0.max(p[0]), b.1.max(p[1])))
        });
        a.0 <= hi.0 + pad && b.0 >= lo.0 - pad && a.1 <= hi.1 + pad && b.1 >= lo.1 - pad
    };
    host_slab_solids(m, id, e, None, None, None)
        .into_iter()
        .filter_map(|s| match s {
            Solid::Mesh { owner, color, tex, tris, caps: _, round, shared, cut, vis, part, details: _, flat_top: _ } => {
                let tris: Vec<[P3; 3]> = tris.into_iter().filter(|t| near(t)).collect();
                (!tris.is_empty()).then_some(Solid::Mesh {
                    owner,
                    color,
                    tex,
                    tris,
                    caps: 0,
                    round,
                    shared,
                    cut,
                    vis,
                    part,
                    flat_top: false,
                    details: None,
                })
            }
            other => Some(other),
        })
        .collect()
}

fn host_slab_solids(
    m: &Model,
    id: Id,
    e: &Element,
    index: Option<&walls::Index>,
    omitted: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
) -> Vec<Solid> {
    let solids = slab_solids(m, id, e, omitted, phase);
    let mut voids: Vec<Vec<[P3; 3]>> =
        m.hosted_voids(id).into_iter().filter(|(by, _)| !index.is_some_and(|index| index.omits(*by))).flat_map(|(_, v)| v).collect();
    voids.extend(join_voids(m, id, index));
    if voids.is_empty() {
        return solids;
    }
    let color = match e {
        Element::Ceiling(_) => CEILING,
        Element::Roof(_) => ROOF,
        _ => SLAB,
    };
    cut_by_voids(m, id, color, solids.clone(), &voids).unwrap_or(solids)
}

/// The voids of what is on host `id`'s faces that reach it, as [`Model::hosted_voids`] gives them: those whose boxes reach
/// into one of its solids' before anything cuts it (a wall's prisms, a floor's, a ceiling's or a roof's slabs), so an IFC
/// opening is written for a hole there is.
pub(crate) fn reaching_voids(m: &Model, id: Id) -> Vec<(Id, Vec<Vec<[P3; 3]>>)> {
    let found = m.hosted_voids(id);
    if found.is_empty() {
        return found;
    }
    let solids = own_meshes(m, id, None);
    let explicit = m.elements.get(id).and_then(Element::void_cuts).unwrap_or_default();
    let mut meter = crate::csg::Meter::default();
    found
        .into_iter()
        .filter_map(|(c, voids)| {
            let voids: Vec<_> = voids
                .into_iter()
                .filter(|v| {
                    if explicit.contains(&m.guid(c)) {
                        solids.iter().any(|mesh| removes_material(mesh, v, &mut meter))
                    } else {
                        solids.iter().any(|mesh| boxes_overlap(mesh, v))
                    }
                })
                .collect();
            (!voids.is_empty()).then_some((c, voids))
        })
        .collect()
}

/// The rings in plan where the level plane at height `z_at(centre)` cuts each void that a component on a face of `host`
/// cuts it with: `z_at` given the middle of the void's box in plan, so a plan finds the hole just inside the face it sees.
pub(crate) fn host_holes(m: &Model, host: Id, omitted: Option<&BTreeSet<Id>>, z_at: impl Fn(P2) -> Option<f64>) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    for (by, voids) in m.hosted_voids(host) {
        if omitted.is_some_and(|ids| ids.contains(&by)) {
            continue;
        }
        for v in voids {
            let (lo, hi) = tri_box(&v);
            let Some(z) = z_at(P2((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0)) else { continue };
            if z <= lo[2] || z >= hi[2] {
                continue;
            }
            out.extend(level_slice(&v, z).into_iter().filter(|r| r.len() >= 3));
        }
    }
    out
}

/// Where the upright plane through plan point `p`, running along unit `u`, cuts closed mesh `tris`: each loop of the cut,
/// outlines and holes alike, as points (along `u` from `p`, up) in mm, counter-clockwise. None where the cut is open (the mesh
/// isn't closed there). What a reader recovers a profile from: a Revit wall sweep's solid cut square to its run.
pub fn cut_upright(tris: &[[P3; 3]], p: P2, u: P2) -> Option<Vec<Vec<P2>>> {
    let len = u.0.hypot(u.1);
    if !(len.is_finite() && len > 0.0 && p.0.is_finite() && p.1.is_finite()) {
        return None;
    }
    slice_loops(tris, p, P2(u.0 / len, u.1 / len))
}

/// Where the level plane at height `z` cuts closed mesh `tris`, as its outlines in plan: each loop, an outline and its holes
/// alike ([`slice_loops`]), what the cut is drawn with; [`level_slice`]'s regions are what it covers. Empty where the plane
/// meets none of it (between two closed parts of one form, say); none where it crosses an open skin, which leaves no closed
/// loop: a hosted plan falls back to the form's outline there.
pub(crate) fn level_outlines(tris: &[[P3; 3]], z: f64) -> Option<Vec<Vec<P2>>> {
    // Turn height into the coordinate normal to the section plane. The loop coordinates are already world XY.
    let turned: Vec<_> = tris.iter().map(|t| t.map(|p| [p[0], p[2], p[1]])).collect();
    slice_loops(&turned, P2(0.0, z), P2(1.0, 0.0))
}

/// Where the level plane at height `z` cuts closed mesh `tris`, as the regions it covers in plan ([`regions`] of its
/// [`level_outlines`]).
pub(crate) fn level_slice(tris: &[[P3; 3]], z: f64) -> Vec<Vec<P2>> {
    level_outlines(tris, z).map_or_else(Vec::new, |loops| regions(&loops))
}

/// The corners of the box round `tris`.
pub(crate) fn tri_box(tris: &[[P3; 3]]) -> (P3, P3) {
    tris.iter().flatten().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

/// How far a panel of a wall with profiled mullions is pulled back from each of its edges in the 3D view only, mm: its end
/// face lies in the plane of a mullion's stem where the profile stops it, and would show through the glass as a dotted seam.
/// The model, its schedules and IFC keep the panel's own size.
pub(crate) const GLASS_PULL: f64 = 0.1;

/// The size a curtain wall's part of `size` is drawn at in 3D: a panel beside a profiled mullion [`GLASS_PULL`] smaller along
/// and up its face.
fn shown_size(l: &crate::curtain::Layout, s: &crate::curtain::Shape, size: [f64; 3]) -> [f64; 3] {
    if s.kind != crate::curtain::PartKind::Panel || !l.shapes.iter().any(|o| o.profile.is_some()) {
        return size;
    }
    let pull = |x: f64| if x > 4.0 * GLASS_PULL { x - 2.0 * GLASS_PULL } else { x };
    [pull(size[0]), pull(size[1]), size[2]]
}

/// A curtain wall as its panels and mullions, each in its type's material.
fn curtain_solids(out: &mut Vec<Solid>, m: &Model, id: Id, w: &crate::model::Wall) {
    use crate::curtain;
    let l = curtain::layout(m, w);
    let looks: Vec<(Rgb, u32)> = l
        .shapes
        .iter()
        .map(|s| {
            let material = curtain_material(m, s);
            let color = m.materials.get(material).map_or(WALL, |x| Rgb(x.color[0], x.color[1], x.color[2]));
            let part = if s.kind == curtain::PartKind::Panel { PANEL } else { MULLION };
            (color, skin(m, material) | part)
        })
        .collect();
    // Its grid's surface: a straight upright wall's line, a curved wall's chords, a slanted wall's slope.
    let f = &l.surface;
    for piece in l.pieces() {
        let Some(p) = l.parts.get(piece.first) else { continue };
        let (Some(s), Some(&(color, tex))) = (l.shapes.get(p.shape as usize), looks.get(p.shape as usize)) else { continue };
        let [along, up, across] = piece.centre;
        let [da, dz, dc] = shown_size(&l, s, piece.size).map(|x| x / 2.0);
        let ax = f.axes(along, p.turn);
        let o3 = f.at(along, up, across);
        // A part in its own axes, `[along, across, up]` from its centre, in the model.
        let world = |c: [f64; 3]| std::array::from_fn(|k| o3[k] + ax[0][k] * c[0] + ax[1][k] * c[1] + ax[2][k] * c[2]);
        if s.is_cut() {
            let tris = s.tris().into_iter().map(|t| t.map(world)).collect();
            out.push(Solid::Mesh {
                owner: id,
                color,
                tex,
                tris,
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                vis: 0,
                part: 0,
                flat_top: false,
                details: None,
            });
            continue;
        }
        if f.leans() {
            // Tilted with its face: a box can't lean, so its twelve triangles.
            let mut made = Vec::with_capacity(12);
            Frame { o: P2(0.0, 0.0), u: P2(1.0, 0.0), n: P2(0.0, 1.0) }.cuboid(
                &mut made,
                id,
                (color, tex),
                (-da, da),
                (-dc, dc),
                (-dz, dz),
            );
            let tris = made.into_iter().map(|t| t.p.map(world)).collect();
            out.push(Solid::Mesh {
                owner: id,
                color,
                tex,
                tris,
                caps: 0,
                round: false,
                shared: false,
                cut: true,
                vis: 0,
                part: 0,
                flat_top: false,
                details: None,
            });
            continue;
        }
        // Round its own centre, which is what makes its triangles a shape placed, to the last bit: see `curtain_copies`.
        let (base, o) = (o3[2] - up, P2(o3[0], o3[1]));
        let (ux, nx) = (P2(ax[0][0], ax[0][1]), P2(ax[1][0], ax[1][1]));
        out.push(Solid::Box {
            owner: id,
            color,
            tex,
            frame: Frame { o, u: ux, n: nx },
            a: (-da, da),
            c: (-dc, dc),
            z: (base + up - dz, base + up + dz),
        });
    }
}

/// The material of a curtain wall's part of this shape; none is empty.
fn curtain_material<'a>(m: &'a Model, s: &crate::curtain::Shape) -> &'a str {
    s.material_in(m).unwrap_or("")
}

/// A curtain wall's box parts as copies of shapes shared by every wall, each with where its first triangle is among the wall's:
/// a box of one size in one material is one shape, whichever way its wall runs. A mitred bar is drawn from its own triangles.
fn curtain_copies(
    m: &Model,
    id: Id,
    w: &crate::model::Wall,
    keys: &mut HashMap<ShapeKey, usize>,
    shapes: &mut Vec<Shape>,
) -> Vec<(usize, crate::component_geometry::ComponentInstance)> {
    use crate::curtain;
    let l = curtain::layout(m, w);
    let f = &l.surface;
    let mut out = Vec::with_capacity(l.parts.len());
    let mut first = 0;
    for piece in l.pieces() {
        let Some(p) = l.parts.get(piece.first) else { continue };
        let Some(s) = l.shapes.get(p.shape as usize) else { continue };
        if s.is_cut() {
            first += s.tris().len();
            continue;
        }
        let size = shown_size(&l, s, piece.size);
        let key = ShapeKey::Part(curtain_material(m, s).to_string(), size.map(f64::to_bits));
        let shape = *keys.entry(key).or_insert_with(|| {
            let [da, dz, dc] = size.map(|x| x / 2.0);
            let mut tris = Vec::with_capacity(12);
            let local = Frame { o: P2(0.0, 0.0), u: P2(1.0, 0.0), n: P2(0.0, 1.0) };
            local.cuboid(&mut tris, id, (WALL, 0), (-da, da), (-dc, dc), (-dz, dz));
            shapes.push(tris.into_iter().map(|t| t.p).collect());
            shapes.len() - 1
        });
        let [along, up, across] = piece.centre;
        // Along its run, across its face and up it: a slanted wall's parts tilt with it.
        let copy =
            crate::component_geometry::ComponentInstance { owner: id, shape, at: f.at(along, up, across), axes: f.axes(along, p.turn) };
        if copy.solid() {
            out.push((first, copy));
        }
        first += 12;
    }
    out
}

/// Element `id`'s solids, as every view has them.
pub(crate) fn solids_of(m: &Model, id: Id) -> Vec<Solid> {
    solids_of_at(m, id, None)
}

/// The colour and the skin of element `e` in 3D: its system's colour (a run's or a fitting's, [`Model::system_colour`]), no
/// texture over it, as see-through as its material; without one, its material's, or `plain` where it has none.
fn system_skin(m: &Model, e: &Element, material: &str, plain: Rgb) -> (Rgb, u32) {
    in_system(m, m.system_colour(e), material, plain)
}

/// [`system_skin`] in the colour `system`, where there is one.
fn in_system(m: &Model, system: Option<[u8; 3]>, material: &str, plain: Rgb) -> (Rgb, u32) {
    let tex = skin(m, material);
    match system {
        Some([r, g, b]) => (Rgb(r, g, b), tex & !TEXTURE | SYSTEM),
        None => (m.materials.get(material).map_or(plain, |x| Rgb(x.color[0], x.color[1], x.color[2])), tex),
    }
}

/// How see-through the shell of a run's insulation is, percent: the run shows through it.
const INSULATION_CLEAR: u32 = 55;

/// The colour and the skin of insulation of material `name`.
fn insulation_skin(m: &Model, name: &str) -> (Rgb, u32) {
    let tex = skin(m, name);
    let clear = (tex >> 24).max(INSULATION_CLEAR) << 24;
    (m.materials.get(name).map_or(INSULATION, |x| Rgb(x.color[0], x.color[1], x.color[2])), clear | (tex & TEXTURE))
}

/// Routed run `id` (`e`, of `carrier`, its line `g`), in `paint`: its shape at Fine, its solid shape at the other levels, each
/// in its own Visibility Settings, and its insulation's shell ([`crate::routing::shape`]). Cut back to the fittings at its
/// ends (#603: a fitting fills the joint), its other ends mitred as its outline is.
fn routed_solids(
    out: &mut Vec<Solid>,
    m: &Model,
    (id, e): (Id, &Element),
    carrier: crate::routing::Carrier,
    g: &crate::runs::Geom,
    (color, tex): (Rgb, u32),
    index: Option<&walls::Index>,
) {
    use crate::routing::shape;
    use crate::runs::{Swept, clip_tube};
    let mesh = |tris: Vec<[P3; 3]>, caps: usize, round: bool, vis: u32, (color, tex): (Rgb, u32)| Solid::Mesh {
        owner: id,
        color,
        tex,
        tris,
        caps,
        round,
        shared: false,
        cut: true,
        vis,
        part: 0,
        flat_top: false,
        details: None,
    };
    let (drawn, fitted) = crate::routing::fitting::drawn(m, id, g);
    let own = (color, tex);
    let insulation = m.run_insulation(e).map(|i| {
        let duct = if carrier == crate::routing::Carrier::Duct { crate::family::visibility::DUCT } else { 0 };
        (i.thickness, crate::family::visibility::INSULATION | duct, insulation_skin(m, &i.material))
    });
    // Following the ground: along every stretch of its line, cut back to its fittings.
    if let Some(path) = crate::irrigation::follow::path(m, id, e) {
        let k = shape::bore(m, e, g.width);
        for (k, vis) in [(k, shape::fine()), (0.0, shape::solid(carrier))] {
            let (tris, caps) = shape::tube_along(&path, g.width, k);
            out.push(mesh(tris, caps, true, vis, own));
        }
        if let Some((t, vis, paint)) = insulation {
            let shell = g.width + 2.0 * t;
            let (tris, caps) = shape::tube_along(&path, shell, g.width / shell);
            out.push(mesh(tris, caps, true, vis, paint));
        }
        return;
    }
    if g.round {
        let ends = [false, true].map(|at_end| crate::runs::end_cuts(m, id, at_end, g, index).unwrap_or_default());
        let k = shape::bore(m, e, g.width);
        // An end mitred by one plane is hollow to it; one cut by more (a tee without a fitting) is drawn solid to its joint.
        let planes = [0, 1].map(|i| ends[i].first().map(|c| (c.0, c.1)));
        let (mut tris, mut caps) = if ends.iter().all(|c| c.len() <= 1) {
            shape::tube(&drawn, k, planes)
        } else {
            let (t, c) = drawn.tube();
            clip_tube(t, c, &ends.concat())
        };
        let (mut whole, mut whole_caps) = drawn.tube();
        if ends.iter().any(|c| !c.is_empty()) {
            (whole, whole_caps) = clip_tube(whole, whole_caps, &ends.concat());
        }
        // A conduit bent in the run draws its half of each bend, as short tubes' sides along the arc.
        if matches!(e, Element::Conduit(_)) {
            for b in crate::routing::carriers::bends(m, id).into_iter().flatten() {
                for w in b.half_arc(8).windows(2) {
                    let (t, c) = crate::runs::Geom { a: w[0], b: w[1], ..*g }.tube();
                    let sides: Vec<[P3; 3]> = t.into_iter().skip(c).collect();
                    tris.extend(sides.iter().copied());
                    whole.extend(sides);
                }
            }
        }
        caps = caps.min(tris.len());
        whole_caps = whole_caps.min(whole.len());
        out.push(mesh(tris, caps, true, shape::fine(), own));
        out.push(mesh(whole, whole_caps, true, shape::solid(carrier), own));
        if let Some((t, vis, paint)) = insulation {
            let shell = crate::runs::Geom { width: g.width + 2.0 * t, depth: g.width + 2.0 * t, ..drawn };
            let (tris, caps) = shape::tube(&shell, g.width / shell.width, planes);
            out.push(mesh(tris, caps, true, vis, paint));
        }
        return;
    }
    // Its sheets swept to where its outline ends: at a fitting square, at a joint without one mitred.
    let caps =
        [false, true].map(|at_end| if fitted[usize::from(at_end)] { None } else { crate::runs::joined_cap(m, id, at_end, g, index) });
    let sheets = |out: &mut Vec<Solid>, rects: &[shape::Rect], vis: u32, (color, tex): (Rgb, u32)| {
        if g.vertical() {
            out.extend(rects.iter().map(|r| mesh(shape::boxed(&drawn, r, 0.0, drawn.length()), 4, false, vis, (color, tex))));
            return;
        }
        let pieces: Vec<crate::profiles::Piece> = rects.iter().map(|(lo, hi)| crate::profiles::Piece::Rect(*lo, *hi)).collect();
        for piece in drawn.swept(&pieces, [caps[0].as_deref(), caps[1].as_deref()]) {
            out.push(match piece {
                Swept::Prism(ring, bottom, top) => Solid::Prism { owner: id, color, tex, ring, bottom, top, curve: None, part: 0, vis },
                Swept::Mesh(tris, caps) => mesh(tris, caps, false, vis, (color, tex)),
            });
        }
    };
    sheets(out, &shape::sheets(m, e, carrier, g.width, g.depth), shape::fine(), own);
    if carrier == crate::routing::Carrier::CableTray {
        let rungs = shape::ladder(m, e, &drawn);
        out.extend(rungs.iter().map(|(r, s0, s1)| mesh(shape::boxed(&drawn, r, *s0, *s1), 4, false, shape::fine(), own)));
    }
    let (_, bottom, top) = drawn.prism();
    let ring = crate::runs::outline_in(m, id, index);
    out.push(Solid::Prism { owner: id, color, tex, ring, bottom, top, curve: None, part: 0, vis: shape::solid(carrier) });
    if let Some((t, vis, paint)) = insulation {
        let (a, b) = (g.width / 2.0, g.depth / 2.0);
        let round = [
            (P2(-a - t, -b - t), P2(a + t, -b)),
            (P2(-a - t, b), P2(a + t, b + t)),
            (P2(-a - t, -b), P2(-a, b)),
            (P2(a, -b), P2(a + t, b)),
        ];
        sheets(out, &round, vis, paint);
    }
}

/// Element `id`'s solids as rings in plan, each from one height to another: auto-routing's obstacles (`routing::astar`). A
/// box, slab or prism keeps its outline; a form's triangles their box.
pub(crate) fn plan_shapes(m: &Model, id: Id, e: &Element) -> Vec<(Vec<P2>, f64, f64)> {
    let span = |ps: &[P3]| ps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
    solids_in_omitting(m, &[(id, e)], None, None, None, Plants::Simple)
        .iter()
        .filter_map(|s| {
            let corners = s.corners();
            let (lo, hi) = span(&corners);
            let ring: Vec<P2> = match s {
                Solid::Prism { ring, .. } => ring.clone(),
                Solid::Slab { face, .. } => face.iter().map(|p| P2(p[0], p[1])).collect(),
                Solid::Box { .. } => corners.iter().step_by(2).map(|p| P2(p[0], p[1])).collect::<Vec<_>>(),
                Solid::Mesh { .. } => {
                    let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                    for p in &corners {
                        a = [a[0].min(p[0]), a[1].min(p[1])];
                        b = [b[0].max(p[0]), b[1].max(p[1])];
                    }
                    vec![P2(a[0], a[1]), P2(b[0], a[1]), P2(b[0], b[1]), P2(a[0], b[1])]
                }
            };
            let ring = match s {
                // A box's four plan corners in order round it.
                Solid::Box { .. } if ring.len() == 4 => vec![ring[0], ring[1], ring[3], ring[2]],
                _ => ring,
            };
            (ring.len() >= 3 && lo.is_finite() && hi.is_finite() && ring.iter().all(|p| p.0.is_finite() && p.1.is_finite()))
                .then_some((ring, lo, hi))
        })
        .collect()
}

/// [`solids_of`] in `phase` (none: last phase).
pub(crate) fn solids_of_at(m: &Model, id: Id, phase: Option<&str>) -> Vec<Solid> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    solids_in_omitting(m, &[(id, e)], Some(&*m.wall_index()), None, phase, Plants::Simple)
}

/// The solids of `elements` as a view of `phase` has them, its plants as `plants` says, the shafts of `omitted` cutting none.
fn solids_in_omitting(
    m: &Model,
    elements: &[(Id, &Element)],
    index: Option<&walls::Index>,
    omitted: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
    plants: Plants,
) -> Vec<Solid> {
    solids_in_finer(m, elements, index, omitted, phase, (plants, &Finer::new()))
}

fn solids_in_finer(
    m: &Model,
    elements: &[(Id, &Element)],
    index: Option<&walls::Index>,
    omitted: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
    (plants, finer): (Plants, &Finer),
) -> Vec<Solid> {
    solids_in_capturing(
        m,
        elements,
        index,
        &mut crate::component_geometry::Components::with_plants(m, plants),
        (omitted, phase, finer),
        None,
    )
}

/// Whether `e` is a plant or what is planted: a component of a planting family, a planting area or a hedge.
pub(crate) fn is_plant(m: &Model, e: &Element) -> bool {
    match e {
        Element::Component(c) => m.families.get(&c.family).is_some_and(|f| f.category == crate::family::Category::Planting),
        Element::PlantingArea(_) | Element::Hedge(_) | Element::Creeper(_) => true,
        _ => false,
    }
}

/// Plant `c`, the `n`th of element `id` and the `of`th of its mix, as low-poly solids where the view draws plants so: its
/// canopy, which a season tints, and the rest of it, both of one face that is never outlined. None where it draws them
/// simple, or `c` has no such look.
fn low_poly_solids(
    m: &Model,
    components: &mut crate::component_geometry::Components,
    (id, n, of): (Id, usize, usize),
    c: &crate::model::Component,
) -> Option<[Solid; 2]> {
    if components.plants != Plants::LowPoly {
        return None;
    }
    let low = components.low_poly(c)?;
    let placed = m.component_placement(c);
    let foliage = m.families.get(&c.family).and_then(|f| crate::plants::generic::foliage(f, &c.type_name));
    // As see-through as its foliage's material is; no texture, which facets this big would show as patches.
    let clear = foliage.map_or(0, |name| skin(m, name) & !(TEXTURE | PART));
    let solid = |range: std::ops::Range<usize>, tex: u32, part: u8| {
        let colors = low.colors.get(range.clone()).unwrap_or_default();
        Solid::Mesh {
            owner: id,
            color: colors.first().copied().unwrap_or(COMPONENT),
            tex,
            tris: low.tris.get(range).unwrap_or_default().iter().map(|t| t.map(|p| placed.place(p))).collect(),
            caps: 0,
            round: false,
            shared: false,
            cut: false,
            vis: crate::family::visibility::soft(n),
            part,
            flat_top: true,
            details: Some(Arc::new(MeshDetails::Paint(colors.iter().map(|c| (*c, tex, 0)).collect()))),
        }
    };
    let canopy = foliage.map_or(0, |f| crate::site::season::part(Some(f), f, of));
    Some([solid(0..low.leaves, clear, canopy), solid(low.leaves..low.tris.len(), 0, 0)])
}

/// [`solids_in`], its families' geometry from `components`.
fn solids_in_with(
    m: &Model,
    elements: &[(Id, &Element)],
    index: Option<&walls::Index>,
    components: &mut crate::component_geometry::Components,
    omitted: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
) -> Vec<Solid> {
    solids_in_capturing(m, elements, index, components, (omitted, phase, &Finer::new()), None)
}

/// [`solids_in_with`], what a door or a window is of (its form and nested path, piece by piece) kept in `capture` beside the
/// placed mesh the scene is made of: a family's elevation picks by them.
fn solids_in_capturing(
    m: &Model,
    elements: &[(Id, &Element)],
    index: Option<&walls::Index>,
    components: &mut crate::component_geometry::Components,
    (omitted, phase, finer): (Option<&BTreeSet<Id>>, Option<&str>, &Finer),
    capture: Option<&crate::render::ElevationCapture>,
) -> Vec<Solid> {
    if !m.material_priorities {
        return unwoven(m, elements, index, components, (omitted, phase, finer), capture);
    }
    let mut out = Vec::new();
    for &(id, e) in elements {
        let own = unwoven(m, &[(id, e)], index, components, (omitted, phase, finer), capture);
        out.extend(weave::woven(m, id, e, own, (index, omitted, phase)));
    }
    out
}

/// The core of part `e` of member `id`, one that leans, bows or has an end cut its own way: a mesh for each piece of its section.
fn shaped_solids(m: &Model, id: Id, e: &Element, (color, tex): (Rgb, u32)) -> Vec<Solid> {
    let round = m.column_type(e).map(|t| t.round).or(m.run_type(e).map(|t| t.round)).unwrap_or(false);
    let curved = round || matches!(e, Element::Beam(r) if r.curve.bow.is_some());
    let mesh = |l: crate::member_axis::Loft| {
        let (tris, caps) = l.triangles();
        Solid::Mesh {
            owner: id,
            color,
            tex,
            tris,
            caps,
            round: curved,
            shared: false,
            cut: true,
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        }
    };
    m.member_solids(e).into_iter().map(mesh).collect()
}

/// A structural column's or a beam's finish layers as solids in `phase`, each band a mesh
/// carrying its layer's place among the member's ([`MeshDetails::Skin`]), so the material
/// priorities cut it by its own material while the core stands as the whole member. A layer
/// marked demolished carries the demolished mark on its own solids alone. None where the
/// member carries no finish, which is every member without a snapshot.
fn member_finish_solids(m: &Model, id: Id, e: &Element, phase: Option<&str>) -> Vec<Solid> {
    use crate::member_finish::Piece;
    let mut out = Vec::new();
    // In a subcategory of its own, which a view hides or draws its way.
    let part = crate::graphics::member_finish_key(e.category()).map_or(0, crate::subcategory::tag);
    for band in m.member_bands(id, phase) {
        let material = &band.layer.material;
        let color = m.materials.get(material).map_or(STRUCTURE, |x| Rgb(x.color[0], x.color[1], x.color[2]));
        let mut tex = skin(m, material);
        if band.layer.demolished {
            tex = (tex & !PART) | DEMOLISHED_LAYER;
        }
        // A finish new in this phase carries the mark on its own solids alone, as a
        // demolished one does, so 3D paints it with the new-work override.
        let vis = if band.status == crate::model::LayerStatus::New { crate::family::visibility::NEW_LAYER } else { 0 };
        for piece in band.pieces {
            let (tris, caps) = match piece {
                Piece::Column { ring, bottom, top } => {
                    let ring: Vec<P2> = if crate::geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring };
                    let b: Vec<P3> = ring.iter().map(|q| [q.0, q.1, bottom.at(*q)]).collect();
                    let t: Vec<P3> = ring.iter().map(|q| [q.0, q.1, top.at(*q)]).collect();
                    prism_tris(&b, &t, &ring)
                }
                Piece::Beam { line: g, section, from, to } => {
                    let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                    let way = (b - a).unit();
                    let n = way.perp();
                    let axis = unit(sub(g.b, g.a));
                    let across = [n.0, n.1, 0.0];
                    let up = cross(axis, across);
                    let slope = if g.plan_length() > crate::model::TOL { (g.b[2] - g.a[2]) / g.plan_length() } else { 0.0 };
                    let at = |s: f64, q: P2| {
                        let base = [g.a[0] + way.0 * s, g.a[1] + way.1 * s, g.a[2] + slope * s];
                        add(add(base, mul(across, q.0)), mul(up, q.1))
                    };
                    let section: Vec<P2> = if crate::geom::area(&section) < 0.0 { section.into_iter().rev().collect() } else { section };
                    let p: Vec<P3> = section.iter().map(|q| at(from, *q)).collect();
                    let q: Vec<P3> = section.iter().map(|q| at(to, *q)).collect();
                    prism_tris(&p, &q, &section)
                }
                Piece::Shaped(solid) => solid.triangles(),
            };
            if tris.is_empty() {
                continue;
            }
            out.push(Solid::Mesh {
                owner: id,
                color,
                tex,
                tris,
                caps,
                round: false,
                // Shared, as a straight wall's pieces are: its flat faces are numbered by
                // plane, so a finish face lying in a wall's or the core's plane is one
                // surface with it and no black line runs down the junction in 3D.
                shared: true,
                cut: true,
                vis,
                part,
                flat_top: false,
                details: Some(Arc::new(MeshDetails::Skin { layer: Some(band.flat), curves: Vec::new() })),
            });
        }
    }
    out
}

/// The triangles of the prism from ring `b` to ring `t`, the same points in the same order,
/// counter-clockwise round its axis: its two caps first (how many, returned with them), then
/// its sides.
fn prism_tris(b: &[P3], t: &[P3], flat: &[P2]) -> (Vec<[P3; 3]>, usize) {
    if b.len() < 3 || b.len() != t.len() || b.len() != flat.len() {
        return (Vec::new(), 0);
    }
    let mut tris = Vec::new();
    // Triangulated, not fanned: an obstacle's notch can make the ring concave.
    for [i, j, k] in crate::geom::triangulate(flat) {
        tris.push([b[i], b[k], b[j]]);
        tris.push([t[i], t[j], t[k]]);
    }
    let caps = tris.len();
    for i in 0..b.len() {
        let j = (i + 1) % b.len();
        tris.push([b[i], b[j], t[j]]);
        tris.push([b[i], t[j], t[i]]);
    }
    (tris, caps)
}

/// [`solids_in_capturing`], each element whole but for its openings and what Join Geometry says: before materials' priorities
/// cut it.
fn unwoven(
    m: &Model,
    elements: &[(Id, &Element)],
    index: Option<&walls::Index>,
    components: &mut crate::component_geometry::Components,
    (omitted, phase, finer): (Option<&BTreeSet<Id>>, Option<&str>, &Finer),
    capture: Option<&crate::render::ElevationCapture>,
) -> Vec<Solid> {
    let mut out = Vec::new();
    for &(id, e) in elements {
        // Drawn as another program drew it, while it is the element it was drawn for.
        if e.imported().is_some()
            && !matches!(e, Element::Ceiling(c) if !m.ceiling_standing_at(c, phase))
            && let Some(solids) = imported_solids(m, id, imported_color(e))
        {
            out.extend(solids);
            // A wall's sweeps and a roof's fascias are this project's own, on whatever drew the wall or the roof.
            if matches!(e, Element::Wall(_)) {
                out.extend(sweep_solids(m, id, index, phase));
            }
            if matches!(e, Element::Roof(_)) {
                out.extend(fascia_solids(m, id));
            }
            continue;
        }
        match e {
            Element::Wall(w) if crate::curtain::pattern(m, w).is_some() => curtain_solids(&mut out, m, id, w),
            Element::Wall(_) => out.extend(wall_solids(m, id, index, phase)),
            Element::Floor(_) => out.extend(framed_floor(m, id, host_slab_solids(m, id, e, index, omitted, phase), phase)),
            Element::Roof(_) => {
                out.extend(framed_roof(m, id, host_slab_solids(m, id, e, index, omitted, phase)));
                out.extend(fascia_solids(m, id));
            }
            Element::Ceiling(_) => out.extend(host_slab_solids(m, id, e, index, omitted, phase)),
            Element::Toposolid(_) | Element::Soffit(_) => out.extend(host_slab_solids(m, id, e, index, omitted, phase)),
            Element::Toposurface(_) => out.extend(slab_solids(m, id, e, omitted, phase)),
            Element::Downspout(d) => out.extend(downspout_solid(m, id, d)),
            Element::Truss(t) => out.extend(truss_solids(m, id, t)),
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => {
                if let Some(c) = m.member_family(e) {
                    out.extend(component_solids(m, id, &c, components.solids_at(&c, finer.get(&id).copied().unwrap_or_default()), None));
                    continue;
                }
                let plain = if matches!(e, Element::Column(_)) { WALL } else { STRUCTURE };
                // Each segment of a stacked one, as a column of its section is.
                for part in m.member_parts(e) {
                    let e: &Element = &part;
                    let made_of = m.column_type(e).map_or("", |t| t.material.as_str());
                    let (color, tex) =
                        (m.materials.get(made_of).map_or(plain, |x| Rgb(x.color[0], x.color[1], x.color[2])), skin(m, made_of));
                    if m.is_shaped(e) {
                        out.extend(shaped_solids(m, id, e, (color, tex)));
                        continue;
                    }
                    // Attached, its top follows what's over it, however that slopes: prisms, as a wall's.
                    let parts = walls::column_prisms(m, e);
                    if parts.is_empty() {
                        let span = m.column_span(e);
                        // A steel section's: its outline up its height, or a tube's pieces round its hole.
                        match e {
                            Element::Column(_) => out.push(slab(id, (color, tex), &m.column_outline(e), span)),
                            _ => out.extend(m.column_pieces(e).iter().map(|ring| slab(id, (color, tex), ring, span))),
                        }
                    }
                    out.extend(parts.into_iter().map(|p| Solid::Prism {
                        owner: id,
                        color,
                        tex,
                        ring: p.ring,
                        bottom: p.bottom,
                        top: p.top,
                        curve: None,
                        part: 0,
                        vis: 0,
                    }));
                }
                out.extend(member_finish_solids(m, id, e, phase));
            }
            // A rectangular run is a prism of its outline — mitred where it joins, as the plan fills it — which a
            // section cuts; a round one a tube, its ends cut by the same planes, shown beyond its line; a steel
            // section, its pieces swept along it and cut by those planes too, which a section cuts.
            crate::model::run_arm!(_) => {
                // A curb with a line of its own is one mesh along it, which a section cuts.
                if let (Some(t), Some(b)) = (m.run_type(e), crate::site::curb::Swept::of(m, e)) {
                    let (tris, caps) = b.mesh();
                    out.push(Solid::Mesh {
                        owner: id,
                        color: m.materials.get(&t.material).map_or(STRUCTURE, |x| Rgb(x.color[0], x.color[1], x.color[2])),
                        tex: skin(m, &t.material),
                        tris,
                        caps,
                        round: false,
                        shared: false,
                        cut: true,
                        vis: 0,
                        part: 0,
                        flat_top: false,
                        details: None,
                    });
                }
                if let Some(c) = m.member_family(e) {
                    out.extend(component_solids(m, id, &c, components.solids_at(&c, finer.get(&id).copied().unwrap_or_default()), None));
                    continue;
                }
                let mut routed = false;
                // Each segment of a stacked one, as a beam of its section is; only the whole's own ends join others.
                for part in m.member_parts(e) {
                    let (e, own): (&Element, _) = (&part, m.own_ends(&part));
                    let Some(r) = e.run() else { continue };
                    let meets = |at_end: &bool| own.get(usize::from(*at_end)) != Some(&false);
                    if let (Some(t), Some(g)) = (m.run_type(e), m.run_geom(e)) {
                        let g = if !crate::runs::joinable(&g) && (r.start_extension != 0.0 || r.end_extension != 0.0) {
                            g.extended(r.start_extension, r.end_extension)
                        } else {
                            g
                        };
                        let (color, tex) = system_skin(m, e, &t.material, STRUCTURE);
                        if m.is_shaped(e) {
                            out.extend(shaped_solids(m, id, e, (color, tex)));
                            continue;
                        }
                        if let Some((carrier, _)) = crate::routing::preference::routed(e) {
                            routed_solids(&mut out, m, (id, e), carrier, &g, (color, tex), index);
                            routed = true;
                            continue;
                        }
                        // A steel section's pieces end where its outline does: cut by the planes of its joints.
                        let swept = t.profile.as_ref().map_or_else(Vec::new, |p| {
                            let [start, end] = [false, true]
                                .map(|at_end| meets(&at_end).then(|| crate::runs::joined_cap(m, id, at_end, &g, index)).flatten());
                            g.swept(&p.pieces(t.width, t.depth), [start.as_deref(), end.as_deref()])
                        });
                        if !swept.is_empty() {
                            for piece in swept {
                                out.push(match piece {
                                    crate::runs::Swept::Prism(ring, bottom, top) => {
                                        Solid::Prism { owner: id, color, tex, ring, bottom, top, curve: None, part: 0, vis: 0 }
                                    }
                                    crate::runs::Swept::Mesh(tris, caps) => Solid::Mesh {
                                        owner: id,
                                        color,
                                        tex,
                                        tris,
                                        caps,
                                        round: false,
                                        shared: false,
                                        cut: true,
                                        vis: 0,
                                        part: 0,
                                        flat_top: false,
                                        details: None,
                                    },
                                });
                            }
                        } else if g.round {
                            let tube_g = if crate::runs::joinable(&g) && (r.start_extension > 0.0 || r.end_extension > 0.0) {
                                g.extended(r.start_extension.max(0.0), r.end_extension.max(0.0))
                            } else {
                                g
                            };
                            let (tris, caps) = tube_g.tube();
                            let cuts: Vec<_> = [false, true]
                                .into_iter()
                                .filter(meets)
                                .filter_map(|at_end| crate::runs::end_cuts(m, id, at_end, &g, index))
                                .flatten()
                                .collect();
                            let (tris, caps) = if cuts.is_empty() { (tris, caps) } else { crate::runs::clip_tube(tris, caps, &cuts) };
                            out.push(Solid::Mesh {
                                owner: id,
                                color,
                                tex,
                                tris,
                                caps,
                                round: true,
                                shared: false,
                                cut: true,
                                vis: 0,
                                part: 0,
                                flat_top: false,
                                details: None,
                            });
                        } else {
                            let (_, bottom, top) = g.prism();
                            let ring = crate::runs::part_outline(m, id, e, index);
                            out.push(Solid::Prism { owner: id, color, tex, ring, bottom, top, curve: None, part: 0, vis: 0 });
                        }
                    }
                }
                if routed {
                    continue;
                }
                out.extend(member_finish_solids(m, id, e, phase));
            }
            // A bar: a tube along each straight piece of its path, cut by a section as a round run is.
            // A framing system: its dashed contour in 3D, as a thin wire box round what it owns.
            Element::FramingSystem(sys) => out.extend(system_solids(m, id, sys)),
            Element::Rebar(rb) => {
                let base = m.elevation(rb.level);
                let path: Vec<P3> = rb.path.iter().map(|q| [q[0], q[1], q[2] + base]).collect();
                for (tris, caps) in crate::rebar::tubes(&path, rb.diameter) {
                    out.push(Solid::Mesh {
                        owner: id,
                        color: REBAR,
                        tex: 0,
                        tris,
                        caps,
                        round: true,
                        shared: false,
                        cut: true,
                        vis: 0,
                        part: 0,
                        flat_top: false,
                        details: None,
                    });
                }
            }
            // A framing member: its box, from the axis and its section's two directions.
            Element::FramingMember(mb) => {
                let color = m.materials.get(&mb.material).map_or(STRUCTURE, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                out.push(Solid::Mesh {
                    owner: id,
                    color,
                    tex: skin(m, &mb.material),
                    tris: box_triangles(&mb.corners()),
                    caps: 0,
                    round: false,
                    shared: false,
                    cut: true,
                    vis: 0,
                    part: 0,
                    flat_top: false,
                    details: None,
                });
            }
            // Lofted, a skin of triangles from the footprint to the top outline.
            Element::Mass(ms) if ms.lofted() => {
                let tris = crate::massing::tris(&ms.footprint(), &ms.top_ring(), m.span(ms.level, ms.base_offset, ms.top_level, ms.height));
                out.push(Solid::Mesh {
                    owner: id,
                    color: MASS,
                    tex: 0,
                    tris,
                    caps: 0,
                    round: false,
                    shared: false,
                    cut: false,
                    vis: 0,
                    part: 0,
                    flat_top: false,
                    details: None,
                });
            }
            Element::Mass(ms) => out.push(slab(id, (MASS, 0), &ms.footprint(), m.span(ms.level, ms.base_offset, ms.top_level, ms.height))),
            // What its setbacks leave to build on, up to its height limit: hidden unless a view shows it.
            Element::PropertyLine(pl) => {
                if let (regions, Some((base, top))) = crate::site::limits::volume(m, pl) {
                    out.extend(regions.into_iter().map(|r| Solid::Prism {
                        owner: id,
                        color: BUILDABLE,
                        tex: 60 << 24,
                        ring: r.outer,
                        bottom: Plane::flat(base),
                        top: Plane::flat(top),
                        curve: None,
                        part: crate::site::limits::VOLUME_PART,
                        vis: 0,
                    }));
                }
            }
            // A creeper's leaves, all one mesh: a triangle each, or the low-poly climber's leaves in its tones, as its type says. Never outlined.
            Element::Creeper(x) => {
                if components.plants == Plants::None {
                    continue;
                }
                let low = crate::site::creeper::low_poly(m, x);
                let (tris, of) = crate::site::creeper::mesh(m, id, low);
                let (tones, foliage) = crate::site::creeper::tones(m, x);
                let color = foliage.and_then(|n| m.materials.get(n)).map_or(tones[1], |x| Rgb(x.color[0], x.color[1], x.color[2]));
                let tex = foliage.map_or(0, |n| skin(m, n) & !(TEXTURE | PART));
                let paint = low.then(|| of.iter().map(|k| (tones[usize::from(*k).min(2)], tex, 0)).collect());
                out.push(Solid::Mesh {
                    owner: id,
                    color,
                    tex,
                    tris,
                    caps: 0,
                    round: false,
                    shared: false,
                    cut: false,
                    vis: crate::family::visibility::soft(0),
                    part: foliage.map_or(0, |f| crate::site::season::part(Some(f), f, 0)),
                    flat_top: true,
                    details: paint.map(|p| Arc::new(MeshDetails::Paint(p))),
                });
            }
            // A hedge's plants and a planting area's, each as the component it would be; a bed of more than a 3D view shows one by one
            // is one mass, as tall as its plants and in the first one's foliage.
            Element::PlantingArea(_) | Element::Hedge(_) => {
                if components.plants == Plants::None {
                    continue;
                }
                let Some(bed) = crate::site::planting::Bed::of(e) else { continue };
                let plants = crate::site::planting::plants(m, &bed);
                if let (true, Element::PlantingArea(a)) = (plants.len() > crate::site::planting::MAX_SHAPES, e) {
                    let first = a.mix.first().and_then(|s| Some((m.families.get(&s.family)?, s)));
                    let height = first.and_then(|(_, s)| crate::site::planting::size(m, a.level, s)).map_or(300.0, |s| s.0);
                    let foliage = first
                        .and_then(|(f, s)| f.types.get(&s.type_name)?.get(crate::plants::generic::FOLIAGE)?.as_str().map(str::to_string));
                    let color = foliage.and_then(|n| m.materials.get(&n)).map_or(COMPONENT, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                    let (lo, hi) = plants.iter().fold((f64::MAX, f64::MIN), |(lo, hi), c| (lo.min(c.offset), hi.max(c.offset)));
                    let base = m.elevation(a.level);
                    out.push(slab(id, (color, 0), &a.boundary, (base + lo.min(hi), base + hi.max(lo) + height)));
                } else {
                    for (n, (c, place)) in plants.iter().zip(bed.places.iter()).enumerate() {
                        if let Some(solids) = low_poly_solids(m, components, (id, n, place.of), c) {
                            out.extend(solids);
                            continue;
                        }
                        let x = m.component_placement(c).axes[0];
                        let foliage = m.families.get(&c.family).and_then(|f| crate::plants::generic::foliage(f, &c.type_name));
                        for piece in components.solids(c) {
                            let part = component_part(foliage, &piece, place.of);
                            let color = m.materials.get(&piece.material).map_or(COMPONENT, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                            out.push(Solid::Mesh {
                                owner: id,
                                color,
                                tex: skin(m, &piece.material),
                                tris: piece.tris,
                                caps: piece.caps,
                                round: piece.round,
                                shared: false,
                                cut: false,
                                vis: crate::family::visibility::packed(piece.vis, P2(x[0], x[1])),
                                part,
                                flat_top: false,
                                details: None,
                            });
                        }
                    }
                }
            }
            // Each form in its material's colour; a curved one's facets one surface, as a curved wall's are.
            Element::Component(c) => {
                if components.plants == Plants::None && is_plant(m, e) {
                    continue;
                }
                if let Some(solids) = low_poly_solids(m, components, (id, 0, 0), c) {
                    out.extend(solids);
                    continue;
                }
                out.extend(component_solids(m, id, c, components.solids_at(c, finer.get(&id).copied().unwrap_or_default()), None));
            }
            // Each tread a block from the floor up to it, each landing a slab up to its top; the last
            // riser of a run climbs onto a landing, or the floor above.
            // A stair of a type, built as the type says.
            // Its structure in its material, the finishes over it in theirs.
            Element::Stair(st) if m.types.stair.contains_key(&st.type_name) => {
                let t = m.types.stair.get(&st.type_name);
                let paint = |name: &str| (m.materials.get(name).map_or(SLAB, |x| Rgb(x.color[0], x.color[1], x.color[2])), skin(m, name));
                let structure = t.map_or(String::new(), |t| t.material.clone());
                let finish =
                    t.map_or(String::new(), |t| if t.cover_material.is_empty() { t.material.clone() } else { t.cover_material.clone() });
                let (mut own, mut finishes) = (Vec::new(), Vec::new());
                for solid in stairs::solids(m, st).unwrap_or_default() {
                    let finished = solid.kind == stairs::PartKind::Finishes;
                    match solid.shape {
                        stairs::Shape::Prism(ref ring, low, high) => {
                            let ring = ring.clone();
                            if finished { &mut finishes } else { &mut own }.push((solid.kind, ring, low, high));
                        }
                        // The treads and the stringer of an open side.
                        stairs::Shape::Mesh { ref tris, .. } => {
                            let (color, tex) = paint(t.map_or("", |t| solid.material(t)));
                            let tris = tris.clone();
                            out.push(Solid::Mesh {
                                owner: id,
                                color,
                                tex,
                                tris,
                                caps: 0,
                                round: false,
                                shared: false,
                                cut: true,
                                vis: 0,
                                part: solid.kind.tag(),
                                flat_top: false,
                                details: None,
                            });
                        }
                    }
                }
                for (name, solids) in [(structure, own), (finish, finishes)] {
                    let solids: Vec<(stairs::PartKind, Vec<P2>, Plane, Plane)> = solids;
                    let (color, tex) = paint(&name);
                    // A triangle under a sloping plane is a piece of a curved flight's underside: the pieces' undersides
                    // are one smooth surface, and the sides two of them share are inside the stair, left out.
                    let piece = |ring: &[P2], bottom: &Plane| ring.len() == 3 && bottom.g.length() > 1e-9;
                    let key = |a: P2, b: P2| {
                        let k = |q: P2| ((q.0 * 100.0).round() as i64, (q.1 * 100.0).round() as i64);
                        if k(a) < k(b) { (k(a), k(b)) } else { (k(b), k(a)) }
                    };
                    type Edge = ((i64, i64), (i64, i64));
                    let mut shared: HashMap<Edge, u32> = HashMap::new();
                    for (_, ring, _, _) in solids.iter().filter(|(_, r, b, _)| piece(r, b)) {
                        for (a, b) in geom::ring_edges(ring) {
                            *shared.entry(key(a, b)).or_default() += 1;
                        }
                    }
                    out.extend(solids.into_iter().map(|(kind, ring, bottom, top)| {
                        let curve = piece(&ring, &bottom).then(|| {
                            let inside = geom::ring_edges(&ring)
                                .enumerate()
                                .filter(|(_, (a, b))| shared.get(&key(*a, *b)).is_some_and(|n| *n > 1))
                                .fold(0u32, |m, (i, _)| m | (1 << i));
                            (P2(f64::from(inside), 0.0), -1.0)
                        });
                        Solid::Prism { owner: id, color, tex, ring, bottom, top, curve, part: kind.tag(), vis: 0 }
                    }));
                }
                // Its headroom, the room clear over its treads and landings: hidden unless a view shows it.
                let headroom = stairs::clearance(m, st);
                out.extend(headroom.into_iter().map(|(ring, bottom, top)| Solid::Prism {
                    owner: id,
                    color: HEADROOM,
                    tex: 60 << 24,
                    ring,
                    bottom,
                    top,
                    curve: None,
                    part: stairs::PartKind::Headroom.tag(),
                    vis: 0,
                }));
            }
            Element::Stair(st) => {
                let (base, l) = (m.stair_span(st).0 - st.extend_below, stairs::stair(m, st));
                for run in &l.runs {
                    // Each riser of this run: a storey of its own height has its own.
                    let each = if run.risers > 0 { (run.z.1 - run.z.0) / f64::from(run.risers) } else { 0.0 };
                    let frame = Frame { o: run.start, u: run.u, n: run.u.perp() };
                    for k in 1..run.risers {
                        let k = f64::from(k);
                        let (a, c) = (((k - 1.0) * run.going(), k * run.going()), (-run.width / 2.0, run.width / 2.0));
                        out.push(Solid::Box { owner: id, color: SLAB, tex: 0, frame, a, c, z: (base, run.z.0 + k * each) });
                    }
                }
                out.extend(l.pads.iter().map(|p| slab(id, (SLAB, 0), &p.ring, (base, p.z))));
            }
            // Each run solid from its level up to its slope, each landing up to its top.
            Element::Ramp(r) => {
                let base = m.elevation(r.level);
                let kind = m.types.ramp.get(&r.type_name);
                let colour = |name: &str| m.materials.get(name).map(|x| Rgb(x.color[0], x.color[1], x.color[2]));
                // A type that isn't solid: its layers from the top down under the slope, each of its material's colour.
                let bands: Vec<(f64, Rgb)> = match kind {
                    Some(t) if !t.solid && !t.layers.is_empty() => {
                        t.layers.iter().map(|l| (l.thickness, colour(&l.material).unwrap_or(SLAB))).collect()
                    }
                    Some(t) if !t.solid => vec![(t.thickness, colour(&t.material).unwrap_or(SLAB))],
                    _ => Vec::new(),
                };
                let whole =
                    kind.and_then(|t| colour(&t.material).or_else(|| t.layers.first().and_then(|l| colour(&l.material)))).unwrap_or(SLAB);
                // Its top in tiles, each flat or a plane: a landing whole, a flight a strip of quads between its sides, each
                // flat where it can be, else two triangles.
                let mut tiles: Vec<(Vec<P2>, Plane)> = Vec::new();
                for p in crate::ramps::pieces(m, r) {
                    if p.landing || (p.z.1 - p.z.0).abs() < 1e-9 {
                        tiles.push((p.ring.clone(), Plane::flat(p.z.0)));
                        continue;
                    }
                    let (zl, zr) = (p.heights(&p.left), p.heights(&p.right));
                    for k in 0..p.left.len().saturating_sub(1) {
                        let (Some(&l0), Some(&l1), Some(&r0), Some(&r1)) =
                            (p.left.get(k), p.left.get(k + 1), p.right.get(k), p.right.get(k + 1))
                        else {
                            continue;
                        };
                        let (Some(&a), Some(&b), Some(&c), Some(&d)) = (zl.get(k), zl.get(k + 1), zr.get(k), zr.get(k + 1)) else {
                            continue;
                        };
                        let quad = [(l0, a), (l1, b), (r1, d), (r0, c)];
                        let whole = plane3(quad[0], quad[1], quad[2]).filter(|pl| (pl.at(r0) - c).abs() < 0.5);
                        let parts: Vec<Vec<(P2, f64)>> = match whole {
                            Some(_) => vec![quad.to_vec()],
                            None => vec![vec![quad[0], quad[1], quad[2]], vec![quad[0], quad[2], quad[3]]],
                        };
                        for tri in parts {
                            let (Some(&q0), Some(&q1), Some(&q2)) = (tri.first(), tri.get(1), tri.get(2)) else { continue };
                            let Some(top) = plane3(q0, q1, q2) else { continue };
                            let mut ring: Vec<P2> = tri.iter().map(|q| q.0).collect();
                            ring.dedup_by(|b, a| a.dist(*b) < 1e-6);
                            if ring.len() < 3 || crate::geom::area(&ring).abs() < 1e-3 {
                                continue;
                            }
                            if crate::geom::area(&ring) < 0.0 {
                                ring.reverse();
                            }
                            tiles.push((ring, top));
                        }
                    }
                }
                for (ring, top) in tiles {
                    if bands.is_empty() {
                        out.push(Solid::Prism {
                            owner: id,
                            color: whole,
                            tex: 0,
                            ring,
                            bottom: Plane::flat(base),
                            top,
                            curve: None,
                            part: 0,
                            vis: 0,
                        });
                        continue;
                    }
                    // Each layer as thick square to the slope: deeper, measured straight down, the steeper it is.
                    let k = (1.0 + top.g.dot(top.g)).sqrt();
                    let mut down = 0.0;
                    for (t, color) in &bands {
                        let upper = Plane { z: top.z - down * k, g: top.g };
                        let lower = Plane { z: top.z - (down + t) * k, g: top.g };
                        out.push(Solid::Prism {
                            owner: id,
                            color: *color,
                            tex: 0,
                            ring: ring.clone(),
                            bottom: lower,
                            top: upper,
                            curve: None,
                            part: 0,
                            vis: 0,
                        });
                        down += t;
                    }
                }
            }
            // Each rail, post, baluster and panel in its material's colour; a round one a tube.
            Element::Railing(rl) => {
                for part in crate::railings::parts(m, rl) {
                    let color = m.materials.get(&part.material).map_or(RAIL, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                    let tex = skin(m, &part.material);
                    // Its category's tag, so a view hides and shows rails, posts, balusters and panels apart.
                    let tag = crate::graphics::railing_tag(part.at.kind);
                    out.push(match part.piece {
                        crate::railings::Piece::Prism(ring, bottom, top) => {
                            Solid::Prism { owner: id, color, tex, ring, bottom, top, curve: None, part: tag, vis: 0 }
                        }
                        // Its wires as one solid.
                        crate::railings::Piece::Mesh { wires, .. } => Solid::Mesh {
                            owner: id,
                            color,
                            tex,
                            tris: wires.iter().flat_map(|(ring, bottom, top)| crate::railings::prism_tris(ring, bottom, top)).collect(),
                            caps: 0,
                            round: false,
                            shared: false,
                            cut: true,
                            vis: 0,
                            part: tag,
                            flat_top: false,
                            details: None,
                        },
                        crate::railings::Piece::Tube(g) => {
                            let (tris, caps) = g.tube();
                            Solid::Mesh {
                                owner: id,
                                color,
                                tex,
                                tris,
                                caps,
                                round: true,
                                shared: false,
                                cut: true,
                                vis: 0,
                                part: tag,
                                flat_top: false,
                                details: None,
                            }
                        }
                        crate::railings::Piece::Upright(u) => {
                            let (tris, caps) = u.mesh();
                            Solid::Mesh {
                                flat_top: false,
                                owner: id,
                                color,
                                tex,
                                tris,
                                caps,
                                round: u.round(),
                                shared: false,
                                cut: true,
                                vis: 0,
                                part: tag,
                                details: None,
                            }
                        }
                        crate::railings::Piece::Sweep { path, profile, round, .. } => {
                            let (tris, caps) = crate::railings::sweep(&path, &profile);
                            Solid::Mesh {
                                owner: id,
                                color,
                                tex,
                                tris,
                                caps,
                                round,
                                shared: false,
                                cut: true,
                                vis: 0,
                                part: tag,
                                flat_top: false,
                                details: None,
                            }
                        }
                    });
                }
            }
            // Of a family: each form in its material's colour, cut where a section's line passes through it. Else a door's leaf or a window's glass: a 50 mm panel in the middle of the wall, square to it.
            Element::Door(o) | Element::Window(o) => {
                let pieces = m.opening_pieces_in_phase(e, phase);
                if let Some(capture) = capture {
                    capture.identify_opening(id, &pieces);
                }
                if o.family.is_some() || !pieces.is_empty() {
                    let fallback = if matches!(e, Element::Door(_)) { DOOR } else { GLASS };
                    let cut = o.family.as_ref().and_then(|f| m.families.get(f)).is_none_or(crate::family::Family::cuts_in_views);
                    let x = m.opening_frame_in_phase(o, phase).map_or(P2(1.0, 0.0), |(_, u, _)| u);
                    for piece in pieces {
                        let color = m.materials.get(&piece.material).map_or(fallback, |x| Rgb(x.color[0], x.color[1], x.color[2]));
                        let tex = skin(m, &piece.material);
                        let skins = piece_skins(m, &piece, (color, tex));
                        out.push(Solid::Mesh {
                            owner: id,
                            color,
                            tex,
                            tris: piece.tris,
                            caps: piece.caps,
                            round: piece.round,
                            shared: false,
                            cut,
                            vis: crate::family::visibility::packed(piece.vis, x),
                            part: piece.sub.map_or(0, crate::subcategory::tag),
                            flat_top: false,
                            details: skins,
                        });
                    }
                } else if let Some(w) = m.wall(o.host)
                    && let Some(h) = walls::hole_in_phase(m, w, e, o, phase)
                {
                    let color = if matches!(e, Element::Door(_)) { DOOR } else { GLASS };
                    let tex = if matches!(e, Element::Door(_)) { 0 } else { skin(m, m.language.word("Glass")) & !TEXTURE };
                    let axis = Axis::of(w);
                    let u = axis.tangent(o.offset);
                    let at =
                        m.opening_frame_in_phase(o, phase).map_or_else(|| axis.at(o.offset, walls::centre_in_phase(m, w, phase)), |f| f.0);
                    let frame = Frame { o: at, u, n: u.perp() };
                    let a = (h.s0 - o.offset, h.s1 - o.offset);
                    if o.slanted && w.slant != 0.0 {
                        // Slanted in a slanted wall, it leans with it, staying in the wall all the way up.
                        let frame = Frame { o: axis.at(o.offset, walls::centre_in_phase(m, w, phase)), ..frame };
                        let at = |x: f64, c: f64, z: f64| {
                            let q = frame.o + frame.u * x + frame.n * (c + walls::lean(m, w, z));
                            [q.0, q.1, z]
                        };
                        let ring = |z: f64| vec![at(a.0, -25.0, z), at(a.1, -25.0, z), at(a.1, 25.0, z), at(a.0, 25.0, z)];
                        let tris = walls::slant::closed(ring(h.bottom), ring(h.top));
                        out.push(Solid::Mesh {
                            owner: id,
                            color,
                            tex,
                            tris,
                            caps: 0,
                            round: false,
                            shared: false,
                            cut: true,
                            vis: 0,
                            part: 0,
                            flat_top: false,
                            details: None,
                        });
                    } else {
                        out.push(Solid::Box { owner: id, color, tex, frame, a, c: (-25.0, 25.0), z: (h.bottom, h.top) });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A slab: `face`, its copy `rise` above, and the sides between them.
fn prism(out: &mut Vec<Tri>, owner: Id, (color, tex): (Rgb, u32), face: &[P3], rise: f64) {
    // Counter-clockwise seen from above, so every face is turned out.
    let turned: Vec<P3>;
    let face = if geom::area(&plan(face)) < 0.0 {
        turned = face.iter().rev().copied().collect();
        &turned
    } else {
        face
    };
    let up = |p: P3| [p[0], p[1], p[2] + rise];
    let pt = |i: usize| face.get(i).copied().unwrap_or_default();
    for [a, b, c] in geom::triangulate(&plan(face)) {
        out.push(Tri { p: [up(pt(a)), up(pt(b)), up(pt(c))], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
        out.push(Tri { p: [pt(a), pt(c), pt(b)], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
    }
    for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
        out.push(Tri { p: [*a, *b, up(*b)], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
        out.push(Tri { p: [*a, up(*b), up(*a)], owner, color, tex, curve: None, face: None, vis: 0, part: 0, paint: 0 });
    }
}

/// Each triangle's plane, as an index the triangles lying in it (within half a millimetre) share;
/// the facets of one curved surface (a curved wall's face, a mesh's curve) share one too.
fn planes(tris: &[Tri]) -> Vec<usize> {
    let mut table = PlaneTable::default();
    tris.iter().map(|t| table.assign(t)).collect()
}

/// A map the scene's making looks up a few times a triangle: hashed in a few instructions a word, as SipHash's guard against
/// keys chosen to collide buys nothing there (a scene's keys are its own geometry's) and costs most of the lookup.
pub(crate) type QuickMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<Quick>>;

/// [`QuickMap`]'s hasher: each word mixed in by a multiply, folded.
#[derive(Clone, Copy, Default)]
pub(crate) struct Quick(u64);

impl std::hash::Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.write_u64(u64::from_le_bytes(*w));
        }
        for b in rest {
            self.write_u64(u64::from(*b));
        }
    }

    fn write_u64(&mut self, i: u64) {
        let m = u128::from(self.0 ^ i) * 0x9e37_79b9_7f4a_7c15;
        self.0 = (m as u64) ^ ((m >> 64) as u64);
    }

    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }

    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }

    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }

    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// What of a face's code parts planes: only a wall's ends, the one pair of faces that can lie in one plane (a half circle's),
/// so every other plane is numbered as before and draws no new edge.
fn ends_only(face: u8) -> u8 {
    match FACE_NAMES.get(usize::from(face)) {
        Some(&"start" | &"end") => face,
        _ => 0,
    }
}

/// A plane the table found: its normal, its distance, its number and the paint face ([`Faces`]' code) it is on.
type Found = (P3, f64, usize, u8);

/// What numbers a triangle's surface: the flat face of its element's mesh it belongs to, else the curved surface it is a
/// facet of, else its plane. Kept with a scene so the triangles an edit makes are numbered among those it keeps.
#[derive(Clone, Default)]
struct PlaneTable {
    /// Planes by their normal, in cells wider than the tolerance, and a millimetre's slab of distance: each plane's normal,
    /// distance and number.
    found: QuickMap<[i64; 4], Vec<Found>>,
    curves: QuickMap<(Id, usize), usize>,
    /// The flat faces a mesh's triangles were grouped into, by the face [`Tri::face`] names.
    faces: QuickMap<(Id, u32), usize>,
    /// The next number to give.
    next: usize,
    /// The last few triangles of a curtain wall's part or a framing member, each with its plane's number: a prism's top and
    /// bottom come in turn, so a face's next triangle is two back.
    part: Vec<([P3; 3], usize)>,
}

impl PlaneTable {
    /// A table that adds to `base` without changing it, for an edit's patch (`patch.rs`): empty of planes, faces and curves of
    /// its own, numbering on from `base`'s next, and with `base`'s last few parts' triangles.
    fn over(base: &PlaneTable) -> PlaneTable {
        PlaneTable {
            found: QuickMap::default(),
            curves: QuickMap::default(),
            faces: QuickMap::default(),
            next: base.next,
            part: base.part.clone(),
        }
    }

    /// [`assign_over_as`](Self::assign_over_as) of a triangle on no paint face.
    #[cfg(test)]
    fn assign_over(&mut self, base: &PlaneTable, t: &Tri) -> usize {
        self.assign_over_as(base, t, 0)
    }

    /// The number [`assign_as`](Self::assign_as) gives `t` on paint face `face` in a copy of `base` given, before `t`, every
    /// triangle this table (made by [`over`](Self::over) of `base`) was given: this table holds only what those triangles added
    /// to `base`.
    fn assign_over_as(&mut self, base: &PlaneTable, t: &Tri, face: u8) -> usize {
        let face = ends_only(face);
        if (t.curtain_part().is_some() && t.face.is_none()) || crate::family::visibility::framing(t.vis) == Some(true) {
            let same = self.part.iter().rev().find(|(before, _)| {
                let n = cross(sub(before[1], before[0]), sub(before[2], before[0]));
                let shared = t.p.iter().filter(|p| before.contains(p)).count() >= 2;
                let length = dot(n, n).sqrt();
                let m = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
                shared && length > 0.0 && dot(n, m) > 0.0 && t.p.iter().all(|p| (dot(n, sub(*p, before[0])) / length).abs() <= 1e-6)
            });
            let number = same.map_or_else(
                || {
                    self.next += 1;
                    self.next - 1
                },
                |(_, number)| *number,
            );
            if self.part.len() >= 4 {
                self.part.remove(0);
            }
            self.part.push((t.p, number));
            return number;
        }
        if let Some(f) = t.face {
            let key = (t.owner, f);
            if let Some(&number) = self.faces.get(&key) {
                return number;
            }
            if let Some(&number) = base.faces.get(&key) {
                return number;
            }
            self.next += 1;
            let number = self.next - 1;
            self.faces.insert(key, number);
            return number;
        }
        if let Some(c) = t.curve {
            if let Some(&number) = self.curves.get(&c) {
                return number;
            }
            if let Some(&number) = base.curves.get(&c) {
                return number;
            }
            self.next += 1;
            let number = self.next - 1;
            self.curves.insert(c, number);
            return number;
        }
        let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
        self.next += 1;
        let made = self.next - 1;
        // No area, no plane to share: its own.
        if dot(n, n) < 0.5 {
            return made;
        }
        let d = dot(n, t.p[0]);
        let (n, d) = if n.iter().find(|x| x.abs() > 1e-9).is_some_and(|x| *x < 0.0) { (mul(n, -1.0), -d) } else { (n, d) };
        let cell = n.map(|x| x * 1e4);
        let q = cell.map(|x| x.round() as i64);
        let near = |k: usize| [q[k], q[k] + if cell[k] < q[k] as f64 { -1 } else { 1 }];
        let slab = d.floor() as i64;
        for a in near(0) {
            for b in near(1) {
                for c in near(2) {
                    for s in slab - 1..=slab + 1 {
                        let key = [a, b, c, s];
                        let same = base
                            .found
                            .get(&key)
                            .and_then(|v| v.iter().find(|(m, e, _, k)| *k == face && dot(*m, n) > 1.0 - 1e-9 && (e - d).abs() < 0.5))
                            .or_else(|| {
                                self.found.get(&key).and_then(|v| {
                                    v.iter().find(|(m, e, _, k)| *k == face && dot(*m, n) > 1.0 - 1e-9 && (e - d).abs() < 0.5)
                                })
                            });
                        if let Some(&(_, _, id, _)) = same {
                            self.next -= 1;
                            return id;
                        }
                    }
                }
            }
        }
        self.found.entry([q[0], q[1], q[2], slab]).or_default().push((n, d, made, face));
        made
    }

    /// The number of `t`'s surface: a curtain wall part's own, else its face's, else its curve's, else that of a plane found before within the tolerance,
    /// else a new one.
    fn assign(&mut self, t: &Tri) -> usize {
        self.assign_as(t, 0)
    }

    /// [`assign`](Self::assign) for a triangle on paint face `face` ([`Faces`]' code): triangles in one plane on two faces
    /// (a half circle wall's two ends) are two planes, so a picture's plane says which face a pixel is on.
    fn assign_as(&mut self, t: &Tri, face: u8) -> usize {
        let face = ends_only(face);
        // A curtain wall's pieces are each their own: the joint between two in one plane shows, as a mitre from a butt. So is
        // each framing member: a king and its jack, a stud on its plate, never run together. A curtain piece cut to its own face
        // (a shaped wall's, a turned pattern's) is a mesh, whose faces are its own already. A piece's triangles come together,
        // so a triangle goes with one of the few before it if it lies on it and shares an edge: a prism's top and bottom
        // triangles come in turn, and a top's next is two back.
        if (t.curtain_part().is_some() && t.face.is_none()) || crate::family::visibility::framing(t.vis) == Some(true) {
            let same = self.part.iter().rev().find(|(before, _)| {
                let n = cross(sub(before[1], before[0]), sub(before[2], before[0]));
                let shared = t.p.iter().filter(|p| before.contains(p)).count() >= 2;
                let length = dot(n, n).sqrt();
                // Facing the same way: a thin piece's top and bottom share no edge, but its sides' ends might.
                let m = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
                shared && length > 0.0 && dot(n, m) > 0.0 && t.p.iter().all(|p| (dot(n, sub(*p, before[0])) / length).abs() <= 1e-6)
            });
            let number = same.map_or_else(
                || {
                    self.next += 1;
                    self.next - 1
                },
                |(_, number)| *number,
            );
            if self.part.len() >= 4 {
                self.part.remove(0);
            }
            self.part.push((t.p, number));
            return number;
        }
        // A mesh's own face next: two faces in one plane are two.
        if let Some(f) = t.face {
            let next = &mut self.next;
            return *self.faces.entry((t.owner, f)).or_insert_with(|| {
                *next += 1;
                *next - 1
            });
        }
        if let Some(c) = t.curve {
            let next = &mut self.next;
            return *self.curves.entry(c).or_insert_with(|| {
                *next += 1;
                *next - 1
            });
        }
        let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
        self.next += 1;
        let made = self.next - 1;
        // No area, no plane to share: its own.
        if dot(n, n) < 0.5 {
            return made;
        }
        let d = dot(n, t.p[0]);
        // A plane and its flip are one: each faces where its first ratio that isn't zero is positive.
        let (n, d) = if n.iter().find(|x| x.abs() > 1e-9).is_some_and(|x| *x < 0.0) { (mul(n, -1.0), -d) } else { (n, d) };
        // A match is looked for in the nearer neighbouring cell on each axis and the slabs either side, so the tolerance
        // holds across a cell's edge.
        let cell = n.map(|x| x * 1e4);
        let q = cell.map(|x| x.round() as i64);
        let near = |k: usize| [q[k], q[k] + if cell[k] < q[k] as f64 { -1 } else { 1 }];
        let slab = d.floor() as i64;
        for a in near(0) {
            for b in near(1) {
                for c in near(2) {
                    for s in slab - 1..=slab + 1 {
                        let same = self
                            .found
                            .get(&[a, b, c, s])
                            .and_then(|v| v.iter().find(|(m, e, _, k)| *k == face && dot(*m, n) > 1.0 - 1e-9 && (e - d).abs() < 0.5));
                        if let Some(&(_, _, id, _)) = same {
                            self.next -= 1;
                            return id;
                        }
                    }
                }
            }
        }
        self.found.entry([q[0], q[1], q[2], slab]).or_default().push((n, d, made, face));
        made
    }
}

/// Each element's curved surfaces and flat faces numbered in the order its triangles meet them, so what names one depends
/// on the element alone, never on where its triangles are in the scene: `tris` is one element's.
fn local_surfaces(tris: &mut [Tri]) {
    let mut curves: HashMap<usize, usize> = HashMap::new();
    let mut faces: HashMap<usize, usize> = HashMap::new();
    for t in tris {
        if let Some((owner, k)) = t.curve {
            let n = curves.len();
            t.curve = Some((owner, *curves.entry(k).or_insert(n)));
        }
        if let Some(k) = t.face {
            let n = faces.len();
            t.face = u32::try_from(*faces.entry(k as usize).or_insert(n)).ok();
        }
    }
}

/// What a library material gives what is made of it: in the low 24 bits the texture id, one more than where it is in the
/// library's order (0 for none), and in the high 8 how see-through it is, percent.
fn skin(m: &Model, name: &str) -> u32 {
    let Some((i, x)) = m.materials.iter().enumerate().find_map(|(i, (k, x))| (k == name).then_some((i, x))) else { return 0 };
    let texture = if x.texture.is_some() { i as u32 + 1 } else { 0 };
    (texture & TEXTURE) | u32::from(x.transparency.min(100)) << 24
}

/// A layer's skin, or its element's where the layer has none.
fn over(layer: u32, outer: u32) -> u32 {
    if layer == 0 { outer } else { layer }
}

/// The triangles of element `id` as a 3D view shades them, each with its colour.
#[cfg(test)]
pub(crate) fn coloured(m: &Model, id: Id) -> Vec<([P3; 3], Rgb)> {
    let mut tris = Vec::new();
    for solid in shaded(m).into_iter().filter(|s| s.owner() == id) {
        solid.tris(&mut tris);
    }
    tris.into_iter().map(|t| (t.p, t.color)).collect()
}

#[cfg(test)]
impl Scene {
    /// How many triangles it has, and how many of them are held once, as copies of a shape.
    pub(crate) fn sizes(&self) -> (usize, usize) {
        (self.tris.len(), self.tris.copied())
    }

    /// The corners of the triangles of element `id`.
    pub(crate) fn points_of(&self, id: Id) -> Vec<P3> {
        self.tris.iter().filter(|t| t.owner == id).flat_map(|t| t.p).collect()
    }

    /// The elements with a surface that is never outlined.
    pub(crate) fn soft_owners(&self) -> BTreeSet<Id> {
        self.tris.iter().zip(&self.planes).filter(|(_, p)| is_soft(**p as usize)).map(|(t, _)| t.owner).collect()
    }

    /// The colour each triangle of element `id` that `look` draws is shaded in.
    pub(crate) fn shaded_of(&self, id: Id, look: &Look) -> Vec<Rgb> {
        self.tris.iter().filter(|t| t.owner == id && t.seen_in(look)).map(|t| t.surface(look)).collect()
    }
}

/// The model's solids split into their material layers, used by the layer oracle tests.
#[cfg(test)]
pub(crate) fn shaded(m: &Model) -> Vec<Solid> {
    solids(m).into_iter().flat_map(|s| layered_omitting(m, s, None, None)).collect()
}

fn layered_omitting(m: &Model, s: Solid, shafts_not_cutting: Option<&BTreeSet<Id>>, phase: Option<&str>) -> Vec<Solid> {
    layered_with_omitting(m, s, shafts_not_cutting, phase).into_iter().map(|(s, _)| s).collect()
}

/// Solid `s` split into its layers, each piece with the place of its layer among its type's, none where it has no layers. A
/// wall's layer carries its function in its visibility bits ([`crate::family::visibility::with_layer`]): a view hiding Walls >
/// Finish leaves it out. A framing member is no layer's: Walls > Framing shows and hides it. In `phase` (none: last phase): a
/// floor's layers are that phase's composition's.
pub(crate) fn layered_with_at(m: &Model, s: Solid, phase: Option<&str>) -> Vec<(Solid, Option<usize>)> {
    layered_with_omitting(m, s, None, phase)
}

pub(crate) fn layered_with_omitting(
    m: &Model,
    s: Solid,
    shafts_not_cutting: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
) -> Vec<(Solid, Option<usize>)> {
    let Some(Element::Wall(w)) = m.elements.get(s.owner()) else { return layers_of_omitting(m, s, shafts_not_cutting, phase) };
    let layers = m.wall_layers_at(w, phase);
    let statuses = m.wall_layer_statuses_at(w, phase);
    let member = crate::family::visibility::framing(s.vis()) == Some(true);
    let mut out = layers_of_omitting(m, s, shafts_not_cutting, phase);
    for (solid, k) in out.iter_mut().filter(|_| !member) {
        if let (Some(l), Solid::Mesh { vis, .. } | Solid::Prism { vis, .. }) = (k.and_then(|k| layers.get(k)), solid) {
            *vis = crate::family::visibility::with_layer(*vis, l.function);
            // A layer new in this phase carries the mark on its own solids alone, as a
            // demolished one does, so 3D paints it with the new-work override.
            if k.and_then(|k| statuses.get(k)) == Some(&crate::model::LayerStatus::New) {
                *vis |= crate::family::visibility::NEW_LAYER;
            } else {
                *vis &= !crate::family::visibility::NEW_LAYER;
            }
        }
    }
    out
}

/// The build-up solid `s` stands with in `phase`: its element's, or — a floor's or a
/// ceiling's solid lying in a region with a composition of its own — that region's. A
/// wall's solid runs its whole length, so a stretch's composition does not split it here;
/// it is read in plan and in the takeoff.
fn solid_layers<'a>(m: &'a Model, s: &Solid, phase: Option<&str>) -> Cow<'a, [Layer]> {
    let Some(e) = m.elements.get(s.owner()) else { return Cow::Borrowed(&[]) };
    // The division as the boundary stands, the same reading that made
    // the solid's geometry — not the snapshot in force, whose stale
    // region over ground a wall now stands on painted the cell's
    // composition under that wall.
    if matches!(e, Element::Floor(_) | Element::Ceiling(_))
        && let Some(regions) = crate::room_outline::regions_read(m, e, s.owner(), phase)
        && regions.iter().any(|r| r.has_own())
    {
        let ring: Vec<P2> = match s {
            Solid::Slab { face, .. } => face.iter().map(|p| P2(p[0], p[1])).collect(),
            Solid::Prism { ring, .. } => ring.clone(),
            _ => Vec::new(),
        };
        if let Some(p) = crate::geom::inner_point(&crate::geom::Region { outer: ring.clone(), holes: Vec::new() })
            .or_else(|| (!ring.is_empty()).then(|| crate::geom::centroid(&ring)))
            && let Some(region) =
                regions.iter().find(|r| crate::geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| crate::geom::contains(o, p)))
            && region.has_own()
        {
            return Cow::Owned(crate::room_outline::region_layers(m, e, region, phase).into_owned());
        }
    }
    match e {
        Element::Wall(w) => m.wall_layers_at(w, phase),
        Element::Floor(f) => m.floor_layers_at(f, phase),
        Element::Roof(r) => Cow::Borrowed(m.type_layers("roof", &r.type_name)),
        Element::Ceiling(c) => m.ceiling_layers_at(c, phase),
        _ => Cow::Borrowed(&[]),
    }
}

fn layers_of_omitting(m: &Model, s: Solid, shafts_not_cutting: Option<&BTreeSet<Id>>, phase: Option<&str>) -> Vec<(Solid, Option<usize>)> {
    let mut out = layers_of_omitting_inner(m, s, shafts_not_cutting, phase);
    // A layer marked demolished in this phase carries the mark on its own solids alone,
    // so 3D paints that layer with the demolished override and the rest of the element as
    // it stands. The split above already cut it at its layers; only the marked layer's
    // pieces are tagged, at their real thickness. A floor's, a wall's and a ceiling's alike.
    for (solid, k) in &mut out {
        let layers = solid_layers(m, solid, phase);
        if k.and_then(|k| layers.get(k)).is_some_and(|l| l.demolished) {
            match solid {
                Solid::Box { tex, .. } | Solid::Slab { tex, .. } | Solid::Prism { tex, .. } | Solid::Mesh { tex, .. } => {
                    *tex = (*tex & !PART) | DEMOLISHED_LAYER;
                }
            }
        }
    }
    // A layer new in this phase carries the mark on its own solids alone, as a wall's
    // does, so 3D paints that layer with the new-work override and the rest of the
    // element as it stands. A floor's and a ceiling's alike; a wall's are tagged in
    // `layered_with_omitting`, where its function bits are set.
    // Read per solid, as the demolished mark above: a piece lying in a region
    // with a composition of its own takes that region's statuses, derived from
    // the room's phase, not the element's.
    for (solid, k) in &mut out {
        let new_statuses = match m.elements.get(solid.owner()) {
            Some(e @ (Element::Floor(_) | Element::Ceiling(_))) => {
                let ring: Vec<P2> = match &*solid {
                    Solid::Slab { face, .. } => face.iter().map(|p| P2(p[0], p[1])).collect(),
                    Solid::Prism { ring, .. } => ring.clone(),
                    _ => Vec::new(),
                };
                let regions = crate::room_outline::regions_read(m, e, solid.owner(), phase).unwrap_or_default();
                let region = crate::geom::inner_point(&crate::geom::Region { outer: ring.clone(), holes: Vec::new() })
                    .or_else(|| (!ring.is_empty()).then(|| crate::geom::centroid(&ring)))
                    .and_then(|p| {
                        regions
                            .iter()
                            .find(|r| crate::geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| crate::geom::contains(o, p)))
                    })
                    .filter(|r| r.has_own());
                match (region, e) {
                    (Some(region), _) => crate::room_outline::region_statuses(m, e, region, phase),
                    (None, Element::Floor(f)) => m.floor_layer_statuses_at(f, phase),
                    (None, Element::Ceiling(c)) => m.ceiling_layer_statuses_at(c, phase),
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        if k.and_then(|k| new_statuses.get(k)) == Some(&crate::model::LayerStatus::New) {
            match solid {
                Solid::Slab { vis, .. } | Solid::Prism { vis, .. } | Solid::Mesh { vis, .. } => {
                    *vis |= crate::family::visibility::NEW_LAYER;
                }
                Solid::Box { .. } => {}
            }
        }
    }
    out
}

/// Layers of a sloped ceiling's prism, from the top down. Layer boundaries follow the underside, while the
/// uppermost layer follows the actual top of the prism, which may be on a neighboring slope.
pub(crate) fn ceiling_layers(ring: &[P2], bottom: Plane, top: Plane, layers: &[Layer], total: f64) -> Vec<(usize, Vec<P2>, Plane, Plane)> {
    let along = bottom.g.length().hypot(1.0);
    let mut hi = bottom.z + total * along;
    let mut out = Vec::new();
    for (k, l) in layers.iter().enumerate().filter(|(_, l)| l.thickness > 1e-9) {
        let lo = hi - l.thickness * along;
        let (upper, lower) = (Plane { z: hi, g: bottom.g }, Plane { z: lo, g: bottom.g });
        hi = lo;
        let under_top = geom::clip(ring, |q| top.at(q) - lower.at(q));
        let pieces = if out.is_empty() {
            vec![(under_top, top)]
        } else {
            vec![(geom::clip(&under_top, |q| top.at(q) - upper.at(q)), upper), (geom::clip(&under_top, |q| upper.at(q) - top.at(q)), top)]
        };
        for (ring, top) in pieces.into_iter().filter(|(ring, _)| ring.len() >= 3 && geom::area(ring).abs() > 1e-6) {
            out.push((k, ring, lower, top));
        }
    }
    out
}

fn layers_of_omitting_inner(
    m: &Model,
    s: Solid,
    shafts_not_cutting: Option<&BTreeSet<Id>>,
    phase: Option<&str>,
) -> Vec<(Solid, Option<usize>)> {
    // A wall's sweep stands out from its face, in its own material: none of the wall's layers.
    if s.vis() & crate::family::visibility::SWEEP != 0 {
        return vec![(s, None)];
    }
    // One layer already: what stronger materials left of it.
    if let Some(layer) = s.skin() {
        return vec![(s, layer)];
    }
    let layers = match m.elements.get(s.owner()) {
        // A wall drawn in its imported shape is in that shape's materials already.
        Some(e) if e.imported().is_some() && crate::imported::live(m, s.owner()).is_some() => Cow::Borrowed(&[][..]),
        _ => solid_layers(m, &s, phase),
    };
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    if total <= 0.0 {
        return vec![(s, None)];
    }
    let colour = |l: &Layer, or: Rgb| m.materials.get(&l.material).map_or(or, |x| Rgb(x.color[0], x.color[1], x.color[2]));
    // A framing member is in its own material, in the structure layer it stands in.
    if crate::family::visibility::framing(s.vis()) == Some(true) {
        let layer = match m.elements.get(s.owner()) {
            Some(Element::Wall(w)) => crate::framing::structure(m, w).map(|(k, _)| k),
            Some(Element::Floor(f)) => crate::framing::floor::structure_at(m, f, phase).map(|(k, _)| k),
            Some(Element::Roof(r)) => crate::framing::roof::structure(m, r).map(|(k, _)| k),
            _ => None,
        };
        return vec![(s, layer)];
    }
    match s {
        Solid::Slab { owner, color, tex, face, rise, vis } => {
            let mut out = Vec::new();
            let mut above = 0.0;
            for (k, l) in layers.iter().enumerate() {
                let r = rise * l.thickness / total;
                if r > 1e-9 {
                    let lift = rise - above - r;
                    let face = face.iter().map(|p| [p[0], p[1], p[2] + lift]).collect();
                    let slab = Solid::Slab { owner, color: colour(l, color), tex: over(skin(m, &l.material), tex), face, rise: r, vis };
                    out.push((slab, Some(k)));
                }
                above += r;
            }
            out
        }
        // A shaped floor's or roof's over a level underside: from the top down, the layers above its variable one following
        // its top, those below it level over its underside, and the variable one between.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis } if let Some(v) = m.variable_under(owner) => {
            let depth = top.z - bottom.z;
            let b = crate::model::Variable::bounds(Some(v), &layers, depth);
            // Where layer `k` starts, from the top down: over the variable layer, under the top; under it, over the bottom.
            let at = |k: usize| {
                let from_top = b.get(k).copied().unwrap_or(depth);
                if k <= v.index { Plane { z: top.z - from_top, ..top } } else { Plane { z: bottom.z + (depth - from_top), ..bottom } }
            };
            layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.thickness > 1e-9 || l.variable)
                .map(|(k, l)| {
                    let prism = Solid::Prism {
                        owner,
                        color: colour(l, color),
                        tex: over(skin(m, &l.material), tex),
                        ring: ring.clone(),
                        bottom: at(k + 1),
                        top: at(k),
                        curve: None,
                        part,
                        vis,
                    };
                    (prism, Some(k))
                })
                .collect()
        }
        // A framed floor's piece, level, cut at its structure layer ([`framed_floor`]): each layer the part of it between the
        // heights that layer lies at.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis }
            if bottom.g == P2(0.0, 0.0)
                && top.g == P2(0.0, 0.0)
                && let Some(Element::Floor(f)) = m.elements.get(owner)
                && m.floor_framing_at(f, phase).is_some() =>
        {
            let z = crate::framing::floor::heights_at(m, f, phase);
            layers
                .iter()
                .enumerate()
                .filter_map(|(k, l)| {
                    let (lo, hi) = (z.get(k + 1)?.max(bottom.z), z.get(k)?.min(top.z));
                    (hi - lo > 1e-6).then(|| {
                        let (bottom, top) = (Plane::flat(lo), Plane::flat(hi));
                        let (color, tex) = (colour(l, color), over(skin(m, &l.material), tex));
                        (Solid::Prism { owner, color, tex, ring: ring.clone(), bottom, top, curve: None, part, vis }, Some(k))
                    })
                })
                .collect()
        }
        // A framed roof's piece, cut at its structure layer parallel to its slope ([`framed_roof`]): each layer the part of it
        // between the planes that layer lies between, found from the slab piece of the roof it lies over.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis }
            if let Some(Element::Roof(r)) = m.elements.get(owner)
                && m.roof_framing(r).is_some()
                && let Some((under, rise)) = crate::framing::roof::under_at(m, r, geom::centroid(&ring), bottom.g) =>
        {
            let c = geom::centroid(&ring);
            let (b, t) = (bottom.at(c) - under.at(c), top.at(c) - under.at(c));
            let shares = crate::framing::roof::shares(m, r);
            layers
                .iter()
                .enumerate()
                .filter_map(|(k, l)| {
                    let (lo, hi) = (b.max(rise * shares.get(k + 1)?), t.min(rise * shares.get(k)?));
                    (hi - lo > 1e-6).then(|| {
                        let (bottom, top) = (Plane { z: under.z + lo, g: under.g }, Plane { z: under.z + hi, g: under.g });
                        let (color, tex) = (colour(l, color), over(skin(m, &l.material), tex));
                        (Solid::Prism { owner, color, tex, ring: ring.clone(), bottom, top, curve: None, part, vis }, Some(k))
                    })
                })
                .collect()
        }
        // A wall's piece a door's or a window's voids cut, or a lofted wall's (slanted, or joined to a slanted one at an end):
        // each layer the part of it between two of the wall's boundaries, as a prism's are; a lofted wall's leaning with its
        // faces as it rises and run on past its ends, which move as it does ([`walls::slant::layer_slab`]). Should cutting
        // fail, the piece in one.
        Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, details, .. }
            if matches!(m.elements.get(owner), Some(Element::Wall(_))) =>
        {
            let lofted = walls::slant::lofted_in_phase(m, owner, None, phase);
            let lines = if lofted { Vec::new() } else { walls::layer_geometry_in_phase(m, owner, None, phase).lines };
            let tags = curves_of(details.as_deref());
            let bend = m.wall(owner).filter(|_| !tags.is_empty()).and_then(|w| Axis::of(w).centre());
            let (lo, hi) = tri_box(&tris);
            let mut meter = crate::csg::Meter::default();
            let mut out = Vec::new();
            for (k, l) in layers.iter().enumerate().filter(|(_, l)| l.thickness > 1e-9) {
                let (slab, marks): Tagged = if lofted {
                    let Some(slab) = walls::slant::layer_slab_in_phase(m, owner, k, [lo, hi], phase) else { continue };
                    (slab, Vec::new())
                } else {
                    let (Some(a), Some(b)) = (lines.get(k), lines.get(k + 1)) else { continue };
                    let ring: Vec<P2> = a.iter().chain(b.iter().rev()).copied().collect();
                    if ring.len() < 3 || geom::area(&ring).abs() < 1e-6 {
                        continue;
                    }
                    // On a curved wall its sides are curved too, as an uncut piece's layers' are.
                    let curve = bend.and_then(|c| Some((c, (a.first()?.dist(c) + b.first()?.dist(c)) / 2.0)));
                    let mut slab = Vec::new();
                    Solid::Prism {
                        owner,
                        color,
                        tex,
                        ring,
                        bottom: Plane::flat(lo[2] - 1.0),
                        top: Plane::flat(hi[2] + 1.0),
                        curve,
                        part: 0,
                        vis: 0,
                    }
                    .tris(&mut slab);
                    slab.into_iter().map(|t| (t.p, curve_tag(t.curve))).unzip()
                };
                let Ok(((inside, curves), _)) = parted(&tris, tags, (&slab, &marks), &mut meter) else {
                    return vec![(
                        Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, flat_top: false, details },
                        None,
                    )];
                };
                if !inside.is_empty() {
                    let (color, tex) = (colour(l, color), over(skin(m, &l.material), tex));
                    let layer = Solid::Mesh {
                        owner,
                        color,
                        tex,
                        tris: inside,
                        caps: 0,
                        round: false,
                        shared: shared && !round,
                        cut,
                        vis,
                        part,
                        flat_top: false,
                        details: curved(curves),
                    };
                    out.push((if shared && round { shared_faces(m, layer) } else { layer }, Some(k)));
                }
            }
            out
        }
        // A floor's, a ceiling's or a roof's piece the voids of what is on its faces cut: each layer the piece within that layer
        // of its uncut solids, in its material. Should cutting fail, the piece in one.
        Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, .. }
            if let Some(e @ (Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_))) = m.elements.get(owner) =>
        {
            let (lo, hi) = tri_box(&tris);
            let mut meter = crate::csg::Meter::default();
            let mut out = Vec::new();
            for (layer, place) in slab_solids(m, owner, e, shafts_not_cutting, phase)
                .into_iter()
                .flat_map(|whole| layers_of_omitting(m, whole, shafts_not_cutting, phase))
            {
                let mut made = Vec::new();
                layer.tris(&mut made);
                let Some(first) = made.first() else { continue };
                let (layer_color, layer_tex) = (first.color, first.tex);
                let slab: Vec<[P3; 3]> = made.into_iter().map(|t| t.p).collect();
                let (a, b) = tri_box(&slab);
                if !(0..3).all(|c| a[c] < hi[c] && lo[c] < b[c]) {
                    continue;
                }
                let inside = crate::csg::subtract(&tris, &slab, &mut meter).and_then(|outside| {
                    if outside.is_empty() { Ok(tris.clone()) } else { crate::csg::subtract(&tris, &outside, &mut meter) }
                });
                let Ok(inside) = inside else {
                    return vec![(
                        Solid::Mesh { owner, color, tex, tris, caps, round, shared, cut, vis, part, flat_top: false, details: None },
                        None,
                    )];
                };
                if !inside.is_empty() {
                    out.push((
                        Solid::Mesh {
                            owner,
                            color: layer_color,
                            tex: layer_tex,
                            tris: inside,
                            caps: 0,
                            round: false,
                            shared: false,
                            cut,
                            vis,
                            part,
                            flat_top: false,
                            details: None,
                        },
                        place,
                    ));
                }
            }
            out
        }
        // A roof's piece a two cut ends at an eave: each layer between the planes parallel to its slope that layer lies
        // between, as over the rest of the slope (the slab piece it is cut from), down to the piece's own underside where
        // that lies higher.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis }
            if let Some(Element::Roof(r)) = m.elements.get(owner)
                && let Some((under, rise)) = slope_under(m, r, &ring, &top) =>
        {
            let shares = crate::framing::roof::shares(m, r);
            let mut out = Vec::new();
            for (k, l) in layers.iter().enumerate().filter(|(_, l)| l.thickness > 1e-9) {
                let (Some(&t), Some(&b)) = (shares.get(k), shares.get(k + 1)) else { continue };
                for (piece, floor, hi) in roof_layer_at_eave(&ring, bottom, under, rise, t, b) {
                    let (color, tex) = (colour(l, color), over(skin(m, &l.material), tex));
                    let prism = Solid::Prism { owner, color, tex, ring: piece, bottom: floor, top: hi, curve: None, part, vis };
                    out.push((prism, Some(k)));
                }
            }
            out
        }
        // A sloped ceiling's piece: each layer along the slope of its underside, from that up; the uppermost as far as the top,
        // which over a hip, a ridge or a valley may be another slope's, and none past it.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis }
            if matches!(m.elements.get(owner), Some(Element::Ceiling(_))) =>
        {
            ceiling_layers(&ring, bottom, top, &layers, total)
                .into_iter()
                .map(|(k, ring, bottom, top)| {
                    let l = &layers[k];
                    let (color, tex) = (colour(l, color), over(skin(m, &l.material), tex));
                    (Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis }, Some(k))
                })
                .collect()
        }
        // Across the wall from its exterior face in, each layer between two of its boundaries; the
        // outermost and innermost reach whatever lies past them.
        Solid::Prism { owner, color, tex, ring, bottom, top, curve, part: tag, vis } => {
            let Some(w) = m.wall(owner) else {
                return vec![(Solid::Prism { owner, color, tex, ring, bottom, top, curve, part: tag, vis }, None)];
            };
            let (axis, b) = (Axis::of(w), walls::boundaries_at(m, w, phase));
            let off = |q: P2| axis.project(q).1;
            let n = layers.len();
            layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.thickness > 1e-9)
                .filter_map(|(k, l)| {
                    let mut part = ring.clone();
                    if let Some(hi) = b.get(k).filter(|_| k > 0) {
                        part = geom::clip(&part, |q| hi - off(q));
                    }
                    if let Some(lo) = b.get(k + 1).filter(|_| k + 1 < n) {
                        part = geom::clip(&part, |q| off(q) - lo);
                    }
                    (part.len() >= 3 && geom::area(&part).abs() > 1e-6).then(|| {
                        let prism = Solid::Prism {
                            owner,
                            color: colour(l, color),
                            tex: over(skin(m, &l.material), tex),
                            ring: part,
                            bottom,
                            top,
                            curve,
                            part: tag,
                            vis,
                        };
                        (prism, Some(k))
                    })
                })
                .collect()
        }
        other => vec![(other, None)],
    }
}

/// Clip one roof layer against the eave cut. The layer planes follow the slope until the cut reaches them.
pub(crate) fn roof_layer_at_eave(
    ring: &[P2],
    bottom: Plane,
    under: Plane,
    rise: f64,
    t: f64,
    b: f64,
) -> impl Iterator<Item = (Vec<P2>, Plane, Plane)> {
    let (hi, lo) = (Plane { z: under.z + rise * t, g: under.g }, Plane { z: under.z + rise * b, g: under.g });
    let above = geom::clip(ring, |q| hi.at(q) - bottom.at(q));
    // When the layer ends on the underside, the two half-planes coincide. Keep the piece only once.
    let cut = if lo == bottom { Vec::new() } else { geom::clip(&above, |q| bottom.at(q) - lo.at(q)) };
    [(geom::clip(&above, |q| lo.at(q) - bottom.at(q)), lo), (cut, bottom)]
        .into_iter()
        .filter(|(p, _)| p.len() >= 3 && geom::area(p).abs() > 1e-6)
        .map(move |(piece, floor)| (piece, floor, hi))
}

/// The underside of the slope a piece of roof `r` a two cut ends lies on, and the roof's plumb thickness over it: from the
/// slab piece it is cut from, the one under the same top over its middle. None for a roof with a plumb cut, whose pieces are
/// those slabs.
pub(crate) fn slope_under(m: &Model, r: &crate::model::Roof, ring: &[P2], top: &Plane) -> Option<(Plane, f64)> {
    if r.rafter_cut.is_plumb() {
        return None;
    }
    let c = geom::centroid(ring);
    m.roof_layer_prisms(r)
        .into_iter()
        .find(|(p, _, t)| (t.z - top.z).abs() < 1e-6 && (t.g - top.g).length() < 1e-9 && geom::contains(p, c))
        .map(|(_, under, t)| (under, t.at(c) - under.at(c)))
}

/// Paint laid on the faces of elements: each triangle on a painted face takes the material it's painted, its colour and its
/// texture, in place of what its type is made of.
fn painted(m: &Model, tris: &mut [Tri], faces: &[&'static str]) {
    let owners: BTreeSet<Id> = tris.iter().map(|t| t.owner).collect();
    // A component's paint, of its faces and of all of it, is its pieces' (`component_skins`).
    let paints: HashMap<Id, &serde_json::Map<String, serde_json::Value>> = owners
        .into_iter()
        .filter_map(|id| {
            Some((id, m.elements.get(id).filter(|e| !matches!(e, Element::Component(_)))?.params()?.get(paint::KEY)?.as_object()?))
        })
        .collect();
    if paints.is_empty() {
        return;
    }
    for (t, face) in tris.iter_mut().zip(faces) {
        let Some(name) = paints.get(&t.owner).and_then(|p| p.get(*face).or_else(|| p.get("all"))).and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(x) = m.materials.get(name) {
            (t.color, t.tex) = (Rgb(x.color[0], x.color[1], x.color[2]), skin(m, name) | (t.tex & PART));
        }
    }
}

/// About how much memory a triangle of the 3D view takes, all told, where it is its element's own: the scene's (its points,
/// plane, normals and face), the card's vertices and picking, and what making them holds a while. A copy of a shape takes
/// [`BYTES_PER_COPIED_TRIANGLE`]. Measured on the annotated towers of 10 and 100 storeys (1.5 and 14.5 GB at the peak, the
/// model apart) with each class's triangles as [`triangles_of`] counts them.
pub const BYTES_PER_TRIANGLE: u64 = 500;

/// About how much a triangle of a component or a run whose type has others takes: a scene holds each copy of a shape once,
/// and the card draws it from its shape.
pub const BYTES_PER_COPIED_TRIANGLE: u64 = 120;

/// About how many triangles an element of each kind makes: a component (a family's copy) 114 and a run 96 on the tower, a
/// wall 161 (a framed one its members' too), the rest a dozen.
fn triangles_of(m: &Model, e: &Element) -> u64 {
    match e {
        Element::Component(_) => 120,
        // A framed wall's members are boxes of 12 triangles each, about 30 of them on a 4 m wall with a window.
        Element::Wall(w) if m.wall_framing(w).is_some() => 160 + 30 * 12,
        Element::Wall(_) => 160,
        e if e.run().is_some() => 100,
        Element::Rebar(_) => 100,
        // About 600 bytes a leaf, its shape held once.
        Element::Creeper(x) => (x.count(m).min(crate::site::creeper::MAX_DRAWN) as u64 * 600).div_ceil(BYTES_PER_TRIANGLE),
        _ => 12,
    }
}

/// About how many bytes a 3D view of the whole of `m` takes ([`BYTES_PER_TRIANGLE`]; a component or a run whose type others
/// have too [`BYTES_PER_COPIED_TRIANGLE`], as copies of one shape are held once). A 3D view always holds every element: this
/// is what it tells the user it needs, never a reason to leave any out.
pub fn estimate(m: &Model) -> u64 {
    // What a component or a run is a copy of, as near as its element says.
    fn kind(e: &Element) -> Option<(&str, &str)> {
        match e {
            Element::Component(c) => Some((c.family.as_str(), c.type_name.as_str())),
            e => e.run().map(|r| ("", r.type_name.as_str())),
        }
    }
    let mut kinds: HashMap<(&str, &str), u32> = HashMap::new();
    for e in m.elements.values() {
        if let Some(k) = kind(e) {
            *kinds.entry(k).or_default() += 1;
        }
    }
    m.elements
        .values()
        .map(|e| {
            let copied = kind(e).and_then(|k| kinds.get(&k)).is_some_and(|n| *n > 1);
            triangles_of(m, e).saturating_mul(if copied { BYTES_PER_COPIED_TRIANGLE } else { BYTES_PER_TRIANGLE })
        })
        .fold(0u64, u64::saturating_add)
}

/// The names a triangle's face has, as paint names them; a scene holds each triangle's as its place here.
const FACE_NAMES: [&str; 13] =
    ["", "exterior", "interior", "top", "bottom", "all", "start", "end", "left", "right", "front", "back", "side"];

/// Each triangle's face, as paint names them, a byte each.
#[derive(Clone, Debug, Default, PartialEq)]
struct Faces(Vec<u8>);

impl Faces {
    /// Triangle `i`'s face, `""` where it has none.
    fn get(&self, i: usize) -> Option<&'static str> {
        self.0.get(i).map(|k| FACE_NAMES.get(usize::from(*k)).copied().unwrap_or(""))
    }

    /// Triangle `i`'s face as it is held: its place in [`FACE_NAMES`].
    fn code(&self, i: usize) -> u8 {
        self.0.get(i).copied().unwrap_or(0)
    }

    /// The faces of `range`, as they are held.
    fn codes(&self, range: std::ops::Range<usize>) -> Option<&[u8]> {
        self.0.get(range)
    }

    fn extend_codes(&mut self, codes: &[u8]) {
        self.0.extend_from_slice(codes);
    }
}

impl Extend<&'static str> for Faces {
    fn extend<I: IntoIterator<Item = &'static str>>(&mut self, names: I) {
        self.0.extend(names.into_iter().map(|f| FACE_NAMES.iter().position(|n| *n == f).and_then(|k| u8::try_from(k).ok()).unwrap_or(0)));
    }
}

impl FromIterator<&'static str> for Faces {
    fn from_iter<I: IntoIterator<Item = &'static str>>(names: I) -> Faces {
        let mut out = Faces::default();
        out.extend(names);
        out
    }
}

/// A plane's number, as a triangle holds it.
fn plane_number(k: usize) -> u32 {
    u32::try_from(k).unwrap_or(u32::MAX)
}

/// The bit of a plane's number that says its surface is soft: never outlined, but in Hidden Line and in a wireframe. A scene
/// numbers its planes far below it (`update.rs`). `gpu.wgsl`'s `SOFT_PLANE` is the same.
pub const SOFT_PLANE: u32 = 1 << 31;

/// The number triangle `t` holds of plane `k`: with [`SOFT_PLANE`] where it is a low-poly plant's.
fn plane_of(t: &Tri, k: usize) -> u32 {
    let soft = crate::family::visibility::softness(t.vis).is_some();
    plane_number(k) | if soft { SOFT_PLANE } else { 0 }
}

/// Whether plane number `k` is a soft surface's.
fn is_soft(k: usize) -> bool {
    k as u32 & SOFT_PLANE != 0
}

/// A scene being made, an element at a time ([`Scene::new_among_cancellable`]).
struct Making {
    tris: tris::Tris,
    planes: Vec<u32>,
    smooth: Vec<Option<Arc<[P3; 3]>>>,
    faces: Faces,
    shared: tris::Shared,
    placements: Vec<(usize, crate::component_geometry::ComponentInstance)>,
    spans: Vec<Span>,
    skins: Vec<Option<Sampler>>,
    table: PlaneTable,
    keys: HashMap<ShapeKey, usize>,
    shapes: Vec<Shape>,
    plants: Plants,
}

impl Making {
    /// Its lists held at their lengths, the scene made: grown an element at a time, a list keeps up to as much again spare.
    fn shrink_to_fit(&mut self) {
        self.tris.shrink_to_fit();
        self.planes.shrink_to_fit();
        self.smooth.shrink_to_fit();
        self.faces.0.shrink_to_fit();
        self.placements.shrink_to_fit();
        self.spans.shrink_to_fit();
    }

    /// An element's triangles made [`ready`], put after those put before: their textures found, their planes numbered and
    /// their corner normals shared as the whole scene's are, and each copy of a shape among them held once. What it does
    /// depends on what was put before, so elements are put one at a time, in their order.
    fn one(&mut self, m: &Model, ready: Ready, at: crate::family::Fineness) {
        let Ready { id, tris: own, faces, normals, bounds, textures, laid } = ready;
        skins_of(m, &mut self.skins, &textures);
        tris::room_for(&mut self.planes, own.len());
        tris::room_for(&mut self.smooth, own.len());
        tris::room_for(&mut self.faces.0, own.len());
        self.planes.extend(own.iter().zip(&faces).map(|(t, f)| plane_of(t, self.table.assign_as(t, *f))));
        let shared = &mut self.shared;
        self.smooth.extend(normals.into_iter().map(|n| shared.normal_values(n)));
        self.faces.extend_codes(&faces);
        let start = self.tris.len();
        let copies = m
            .elements
            .get(id)
            .map(|e| update::copies_in(m, (id, e), (self.plants, at), &own, (&mut self.keys, &mut self.shapes)))
            .unwrap_or_default();
        let len = own.len();
        self.tris.extend_from(&tris::Tris::compact(own, &copies, &self.shapes, &mut self.shared), 0..len);
        self.placements.extend(copies.into_iter().map(|(first, copy)| (start + first, copy)));
        self.spans.push(Span { id, at: start..start + len, bounds, laid });
    }
}

/// An element's triangles as far as they are its own business, made on any thread: their surfaces numbered in the element,
/// their faces named and painted, their corner normals found and the box round them.
struct Ready {
    id: Id,
    tris: Vec<Tri>,
    /// Each triangle's face, as [`Faces`] holds it.
    faces: Vec<u8>,
    normals: Vec<Option<[P3; 3]>>,
    bounds: [P3; 2],
    textures: BTreeSet<u32>,
    /// How its curved textured surfaces are laid.
    laid: Option<Arc<lay::Laid>>,
}

/// [`Ready`] of an element's triangles `own`, whose owner is `id`.
fn ready(m: &Model, rules: &HashMap<Id, Rule>, id: Id, mut own: Vec<Tri>) -> Ready {
    local_surfaces(&mut own);
    let faces: Vec<&'static str> = own.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).collect();
    painted(m, &mut own, &faces);
    let normals = corner_normal_values(&own);
    let bounds = bounds(own.iter().flat_map(|t| t.p)).unwrap_or_default();
    let textures = textures(&own);
    let laid = lay::laid(m, id, &own);
    Ready { id, tris: own, faces: Faces::from_iter(faces).0, normals, bounds, textures, laid }
}

/// The elements of `solids`, each [`ready`], in their order: one element's triangles are those of its solids that come one
/// after another, and an element whose solids come in two runs is put twice, as it always was.
fn ready_all(m: &Model, solids: Vec<Solid>, shafts_not_cutting: Option<&BTreeSet<Id>>, phase: Option<&str>) -> Vec<Ready> {
    let rules = rules_of(m, solids.iter().map(Solid::owner));
    let mut out = Vec::new();
    let mut element: Vec<Tri> = Vec::new();
    let put = |tris: Vec<Tri>, out: &mut Vec<Ready>| {
        let mut tris = tris;
        while !tris.is_empty() {
            let owner = tris.first().map_or(0, |t| t.owner);
            let n = tris.iter().take_while(|t| t.owner == owner).count();
            let rest = tris.split_off(n);
            out.push(ready(m, &rules, owner, tris));
            tris = rest;
        }
    };
    for solid in solids.into_iter().flat_map(|s| layered_omitting(m, s, shafts_not_cutting, phase)) {
        if element.first().is_some_and(|t| t.owner != solid.owner()) {
            put(std::mem::take(&mut element), &mut out);
        }
        solid.tris(&mut element);
    }
    put(element, &mut out);
    out
}

/// `solids` in runs of about `n` elements each, cut only where one element's solids end and another's begin.
fn by_elements(solids: Vec<Solid>, n: usize) -> Vec<Vec<Solid>> {
    let (mut out, mut run, mut owners) = (Vec::new(), Vec::new(), 0);
    for s in solids {
        if run.last().is_some_and(|l: &Solid| l.owner() != s.owner()) {
            owners += 1;
            if owners >= n {
                out.push(std::mem::take(&mut run));
                owners = 0;
            }
        }
        run.push(s);
    }
    if !run.is_empty() {
        out.push(run);
    }
    out
}

/// The model as triangles, each with its plane, and its corner normals where it's a curve's: what
/// every picture of it is drawn from.
pub struct Scene {
    /// Requested chord bands for the scene's components.
    finer: Finer,
    /// Full-coordinate model scenes can be refined.
    refinable: bool,
    /// The 3D view whose phase graphics shaped this scene.
    geometry_view: Option<Id>,
    /// Elements absent from that view's phase, omitted from joins and hosted openings too.
    omitted_by_phase: BTreeSet<Id>,
    /// How that view draws its plants.
    plants: Plants,
    /// Shafts that do not cut in that view: before creation, after demolition, or in another option.
    shafts_not_cutting: BTreeSet<Id>,
    tris: tris::Tris,
    planes: Vec<u32>,
    smooth: Vec<Option<Arc<[P3; 3]>>>,
    faces: Arc<Faces>,
    /// What equal copies and curves share, held once, so an edit's are shared with the rest.
    shared: tris::Shared,
    /// Each texture the scene uses, by id. A textured triangle lies across its plane as [`basis`] says, unless its element's
    /// span lays it otherwise ([`lay`]).
    skins: Vec<Option<Sampler>>,
    /// Each element's pattern frame — where its top's model pattern starts and how far it is turned, degrees
    /// counter-clockwise — so the texture a ground shows in 3D turns with the pattern a plan draws.
    frames: BTreeMap<Id, [f64; 3]>,
    /// The edges a wireframe draws, found when one is first asked for.
    edges: OnceLock<Vec<(usize, [P3; 2])>>,
    /// Its triangles in a hierarchy of boxes, in runs, made when a pick first asks ([`screen`]): what is near a pixel.
    near: OnceLock<screen::Near>,
    /// The masses, which a section's picture leaves out: it outlines where its line cuts them.
    masses: BTreeSet<Id>,
    /// The ground's elements (toposolids), which a shadow map is not fitted to (`shadow.rs`).
    grounds: BTreeSet<Id>,
    /// The shadow maps made of it, kept for every camera (`shadow.rs`).
    shadows: shadow::Kept,
    /// Each level's plane: its name, and the corners of its extent at its elevation.
    levels: Vec<(Id, String, [P3; 4])>,
    /// Each scope box's twelve edges, drawn as lines over the picture as a level's are ([`box_marks`]).
    boxes: Vec<(Id, Vec<[P3; 2]>)>,
    /// The scans point clouds place, drawn as dots over the surfaces.
    scans: Vec<Scan>,
    /// The components' model lines (FE-15), drawn over the surfaces where nothing nearer hides them.
    strokes: Vec<Stroke>,
    /// The components whose triangles are a shape of [`Scene::shapes`] placed, exactly: where in `tris` the copy starts, and
    /// how it is placed. A card draws each shape once and places it for each copy.
    placements: Vec<(usize, crate::component_geometry::ComponentInstance)>,
    /// Each component shape's triangles in its family's own axes, in the order a copy's are in `tris`.
    shapes: Vec<Shape>,
    /// What each shape is the shape of, so a copy an edit makes finds its own.
    shape_keys: HashMap<ShapeKey, usize>,
    /// Each element's run of triangles and the box round them, in the elements' order: what an edit replaces.
    spans: Vec<Span>,
    /// What numbered the planes, so an edit numbers its triangles' among them.
    table: PlaneTable,
}

/// What a traced path is drawn as: its element, and the subcategory of the part of it.
type ProjectedKey = (Id, Option<&'static str>);

/// A family's model line (FE-15) where a component places it: its component, its ends, its Visibility Settings packed with the
/// component's x axis as a form's are ([`crate::family::visibility::packed`]) and the subcategory key it is drawn in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stroke {
    pub owner: Id,
    pub ends: [P3; 2],
    pub vis: u32,
    pub sub: Option<&'static str>,
    /// The colour it is drawn in where the view gives it none: the edges', but a symbol's of its own, or a tray's system's.
    pub color: Rgb,
}

/// Whether an element of `m` may have strokes ([`strokes_of_element`]): what a scene made whole, one brought up to date and an
/// edit's patch all ask before they look at each.
pub(crate) fn has_strokes(m: &Model) -> bool {
    m.families.values().any(|f| !f.model_lines.is_empty())
        || m.elements.values().any(|e| matches!(e, Element::Toposolid(_) | Element::Toposurface(_) | Element::Shaft(_)))
        || crate::routing::shape::any_lines(m)
}

/// The shafts of `after` whose outlines an edit of `before` that made `made` again moves: every one, where a slab they may open is
/// among it, one the edit removed too.
pub(crate) fn shafts_redrawn<'a>(before: &Model, after: &Model, made: impl IntoIterator<Item = &'a Id>) -> BTreeSet<Id> {
    let slab = |id: &Id| {
        let is = |m: &Model| matches!(m.elements.get(*id), Some(Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_)));
        is(before) || is(after)
    };
    if !made.into_iter().any(slab) {
        return BTreeSet::new();
    }
    after.elements.iter().filter(|(_, e)| matches!(e, Element::Shaft(_))).map(|(id, _)| *id).collect()
}

/// Every component's model lines, every toposolid's lines and every tray's line at Coarse, in the elements' order.
pub(crate) fn strokes_of(m: &Model) -> Vec<Stroke> {
    let mut out = Vec::new();
    if !has_strokes(m) {
        return out;
    }
    for (&owner, e) in m.elements.iter() {
        strokes_of_element(m, owner, e, &mut out);
    }
    out
}

/// Of `strokes`, those of a view that draws plants as `plants` says: with none, no plant's.
pub(crate) fn strokes_drawn(m: &Model, plants: Plants, mut strokes: Vec<Stroke>) -> Vec<Stroke> {
    if plants == Plants::None {
        strokes.retain(|st| !m.elements.get(st.owner).is_some_and(|e| is_plant(m, e)));
    }
    strokes
}

/// Element `owner`'s model lines (`e`, a component, a door or a window), or a toposolid's lines, onto `out`.
pub(crate) fn strokes_of_element(m: &Model, owner: Id, e: &Element, out: &mut Vec<Stroke>) {
    let trays = crate::routing::shape::lines(m, owner, e);
    if !trays.is_empty() {
        let color = m.system_colour(e).map_or(EDGE, |[r, g, b]| Rgb(r, g, b));
        out.extend(trays.into_iter().map(|ends| Stroke { owner, ends, vis: crate::routing::shape::coarse(), sub: None, color }));
    }
    let (lines, placement) = match e {
        Element::Shaft(sh) => return shaft_strokes(m, owner, sh, out),
        Element::Toposolid(t) => return toposolid_strokes(m, owner, t, out),
        Element::Toposurface(t) => {
            // Its contour lines, a hair over it, and its triangles' edges for the views that show them.
            let kept = m.toposurface_kept(t);
            for c in kept.contours(t.interval) {
                let lift = |p: P2| [p.0, p.1, c.z + OVER_GROUND];
                out.extend(c.lines.iter().map(|(a, b)| Stroke {
                    owner,
                    ends: [lift(*a), lift(*b)],
                    vis: 0,
                    sub: Some(c.sub.surface_key()),
                    color: EDGE,
                }));
            }
            return;
        }
        Element::Component(c) => {
            let lines = m.component_model_line_parts(c);
            if lines.is_empty() {
                return;
            }
            (lines, m.component_placement(c))
        }
        Element::Door(o) | Element::Window(o) => {
            let lines = m.opening_model_line_parts(e);
            if lines.is_empty() {
                return;
            }
            let Some(placed) = m.opening_placement(o) else { return };
            (lines, placed)
        }
        _ => return,
    };
    let x = placement.axes[0];
    for (ends, vis, sub) in lines {
        out.push(Stroke { owner, ends, vis: crate::family::visibility::packed(vis, P2(x[0], x[1])), sub, color: EDGE });
    }
}

/// The outlines of the slab openings made by a shaft, on the surfaces they cut. The shaft owns these strokes so
/// its phase graphics (not the host floor's) style the boundary in 3D, including the demolition override.
fn shaft_strokes(m: &Model, owner: Id, shaft: &crate::model::Shaft, out: &mut Vec<Stroke>) {
    for element in m.elements.values() {
        match element {
            Element::Floor(f) => {
                for (ring, bottom, top) in m.floor_prisms(f) {
                    let face = bottom.lift(&ring);
                    let rise = ring.iter().map(|p| top.at(*p) - bottom.at(*p)).fold(0.0, f64::max);
                    add_shaft_ring_strokes(m, owner, shaft, out, &face, rise, &f.shaft_exclusions, |p| top.at(p));
                }
            }
            Element::Ceiling(c) => {
                for (face, rise) in m.ceiling_slabs(c) {
                    let Some(plane) = crate::walls::Plane::of(&face) else { continue };
                    add_shaft_ring_strokes(m, owner, shaft, out, &face, rise, &[], |p| plane.at(p));
                }
            }
            Element::Roof(r) => {
                for (ring, bottom, top) in m.roof_prisms(r) {
                    let face = bottom.lift(&ring);
                    let rise = ring.iter().map(|p| top.at(*p) - bottom.at(*p)).fold(0.0, f64::max);
                    add_shaft_ring_strokes(m, owner, shaft, out, &face, rise, &[], |p| top.at(p));
                }
            }
            _ => {}
        }
    }
}

/// Draw the shaft's boundary on a host slab only when that slab is actually cut by this shaft.
#[allow(clippy::too_many_arguments)]
fn add_shaft_ring_strokes(
    m: &Model,
    owner: Id,
    shaft: &crate::model::Shaft,
    out: &mut Vec<Stroke>,
    face: &[[f64; 3]],
    rise: f64,
    excluded: &[crate::ids::Guid],
    surface: impl Fn(P2) -> f64,
) {
    if !m.less_shafts_excluding(face, rise, None, excluded).1.contains(&owner) {
        return;
    }
    let mut add_ring = |points: &[P2]| {
        if points.len() < 2 {
            return;
        }
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            out.push(Stroke { owner, ends: [[a.0, a.1, surface(a)], [b.0, b.1, surface(b)]], vis: 0, sub: None, color: EDGE });
        }
    };
    add_ring(&shaft.boundary);
    for opening in &shaft.openings {
        add_ring(opening);
    }
}

/// How far a toposolid's lines stand over its top in 3D, mm: enough to be drawn in front of the surface they lie on.
const OVER_GROUND: f64 = 5.0;

/// Toposolid `t`'s lines in a 3D view, as a plan's are: its contours at their heights, in Primary or Secondary Contours, and,
/// without Smooth Shading, its Folding Lines where its top's planes meet ([`crate::site::topo::folds`]); each in its
/// subcategory, so a view shows or hides them as Visibility/Graphics says. Its contour labels are a plan's alone.
fn toposolid_strokes(m: &Model, owner: Id, t: &crate::model::Toposolid, out: &mut Vec<Stroke>) {
    let lift = |p: P2, z: f64| [p.0, p.1, z + OVER_GROUND];
    for c in crate::site::contours::shown(m, t) {
        for (a, b) in c.lines {
            out.push(Stroke { owner, ends: [lift(a, c.z), lift(b, c.z)], vis: 0, sub: Some(c.sub.key()), color: EDGE });
        }
    }
    for [a, b] in crate::site::topo::folds_shown(m, t) {
        out.push(Stroke {
            owner,
            ends: [lift(P2(a[0], a[1]), a[2]), lift(P2(b[0], b[1]), b[2])],
            vis: 0,
            sub: Some("toposolidfolding"),
            color: EDGE,
        });
    }
}

/// Keep a model line inside the section box, in front of the eye and on screen before rasterising or picking it.
fn projected_stroke(cam: &Camera, cut: Option<(P3, P3)>, section: Option<&Clip>, [a, b]: [P3; 2]) -> Option<(Px, Px)> {
    let [a, b] = cut.map_or(Some([a, b]), |bx| within(a, b, bx))?;
    let [a, b] = cam.in_front(a, b)?;
    let (a, b) = (cam.project(a), cam.project(b));
    let (a, b) = ([a.0, a.1, a.2], [b.0, b.1, b.2]);
    if !a.iter().chain(&b).all(|v| v.is_finite()) {
        return None;
    }
    let (w, h) = (f64::from(cam.width), f64::from(cam.height));
    let (lo, hi) = section.map_or(([0., 0., f64::NEG_INFINITY], [w, h, f64::INFINITY]), |c| {
        ([0.0f64.max(c.x.0), 0.0f64.max(c.y.0), c.far.map_or(f64::NEG_INFINITY, |far| c.near - far)], [w.min(c.x.1), h.min(c.y.1), c.near])
    });
    let [a, b] = within(a, b, (lo, hi))?;
    Some(((a[0], a[1], a[2]), (b[0], b[1], b[2])))
}

type Shape = Arc<[[P3; 3]]>;
type Finer = BTreeMap<Id, crate::family::Fineness>;

/// An element's triangles in a scene: where they are in its `tris`, the box round them, and how its curved textured surfaces
/// are laid ([`lay`]), none where it has none.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    id: Id,
    at: std::ops::Range<usize>,
    bounds: [P3; 2],
    laid: Option<Arc<lay::Laid>>,
}

/// What a shape of a scene is the shape of: a family's type, mirrored or not, with the values its family evaluates; or the
/// tube the round runs of a material are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ShapeKey {
    /// With the colour of its system where it is a fitting between runs of one.
    Family(crate::component_geometry::Key, Option<[u8; 3]>, crate::family::Fineness),
    /// Its material, the thousandths of its radius its bore is (0, solid) and its colour, a run's system's.
    Tube(String, u32, [u8; 3]),
    /// A curtain wall's box part: its material, and its size to the last bit.
    Part(String, [u64; 3]),
    /// A creeper's leaf: its material and the colour of it, whether it is a low-poly one, and which of its shapes.
    Leaf(String, [u8; 3], bool, usize),
}

/// Each element's run of `tris`, in their order: an element's triangles are made together.
fn spans_of(tris: impl IntoIterator<Item = Tri>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    // The span being found: its first triangle's place, owner and the box so far.
    let mut open: Option<(usize, Id, [P3; 2])> = None;
    let mut i = 0;
    for t in tris {
        match &mut open {
            Some((_, owner, b)) if *owner == t.owner => {
                for q in t.p {
                    *b = [std::array::from_fn(|k| b[0][k].min(q[k])), std::array::from_fn(|k| b[1][k].max(q[k]))];
                }
            }
            _ => {
                if let Some((at, id, bounds)) = open.take() {
                    out.push(Span { id, at: at..i, bounds, laid: None });
                }
                open = Some((i, t.owner, bounds(t.p.into_iter()).unwrap_or_default()));
            }
        }
        i += 1;
    }
    if let Some((at, id, bounds)) = open {
        out.push(Span { id, at: at..i, bounds, laid: None });
    }
    out
}

/// A triangle of the scene as a file takes it ([`Scene::facets`]).
pub(crate) struct Facet {
    pub owner: Id,
    pub corners: [P3; 3],
    /// Unit, at the corners: the curve's where the triangle is on a curved surface, else its own, turned out as its corners wind.
    /// All zero for a triangle with no area.
    pub normals: [P3; 3],
    /// As the view shades it.
    pub color: Rgb,
    /// How see-through, percent: as much as its material, or the view makes it.
    pub clearness: u8,
}

/// A scan as a point cloud places it: its points and colours (shared with the model's), and where they go.
#[derive(Clone)]
struct Scan {
    owner: Id,
    points: Arc<Vec<[f32; 3]>>,
    colours: Option<Arc<Vec<[u8; 3]>>>,
    /// Each point's intensity, 0 to 255, if its file had one.
    intensity: Option<Arc<Vec<u8>>>,
    /// Its middle in the model, and the cosine and sine of its turn.
    at: P3,
    turn: (f64, f64),
    /// The corners of the box round its points in the model, for fitting the view to it.
    corners: [P3; 8],
    /// Its intensities' ranks ([`crate::cloud::Cloud::intensity_levels`]).
    stretch: Arc<[u8; 256]>,
    /// How much of what lies behind it its own transparency lets show, percent.
    clearness: u8,
    /// How far under the model's heights its placed points are: a card's section turns the scene about a point at a height.
    sunk: f64,
}

impl Scan {
    fn place(&self, p: [f32; 3]) -> P3 {
        let (x, y, (cos, sin)) = (f64::from(p[0]), f64::from(p[1]), self.turn);
        [self.at[0] + x * cos - y * sin, self.at[1] + x * sin + y * cos, self.at[2] + f64::from(p[2])]
    }
}

impl Scan {
    /// How much of what lies behind it shows through its points, percent: its own transparency, or the view's for it, the more.
    pub(crate) fn alpha(&self, plain: bool, look: &Look) -> u8 {
        let view = if plain { 0 } else { look.transparency(self.owner) };
        self.clearness.max(view).min(100)
    }

    /// How `look` colours this scan's points, worked out once for a picture.
    fn paint<'a>(&'a self, plain: bool, look: &'a Look) -> Paint<'a> {
        let colour = if plain { crate::graphics::ScanColour::default() } else { look.scan_colour(self.owner) };
        let (foot, head) = self.corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c[2]), hi.max(c[2])));
        let low = colour.low.map_or(foot, |z| z - self.sunk);
        let high = colour.high.map_or(head, |z| z - self.sunk);
        Paint { scan: self, by: colour.by, low, high, plain, look }
    }
}

/// How a view colours one scan's points ([`crate::graphics::ScanColour`]): what it colours them by, the heights its ramp runs
/// between, and the view's own colour over them.
pub(crate) struct Paint<'a> {
    scan: &'a Scan,
    by: crate::graphics::ScanBy,
    low: f64,
    high: f64,
    plain: bool,
    look: &'a Look,
}

impl Paint<'_> {
    /// Point `i`'s colour, placed at `at`: by its height, its intensity or its own (the grey of one with none); the view's,
    /// unless it gives none.
    fn colour(&self, i: usize, at: P3) -> Rgb {
        use crate::graphics::ScanBy;
        let grey = Rgb(crate::cloud::GREY, crate::cloud::GREY, crate::cloud::GREY);
        let own = || self.scan.colours.as_ref().and_then(|c| c.get(i)).map_or(grey, |c| Rgb(c[0], c[1], c[2]));
        let base = match self.by {
            ScanBy::Elevation if self.high > self.low => crate::graphics::ramp((at[2] - self.low) / (self.high - self.low)),
            ScanBy::Elevation => crate::graphics::ramp(0.5),
            ScanBy::Intensity => self
                .scan
                .intensity
                .as_ref()
                .and_then(|l| l.get(i))
                .map_or_else(own, |&v| crate::graphics::intensity_colour(v, &self.scan.stretch)),
            ScanBy::Normal => own(),
        };
        if self.plain { base } else { self.look.surface(self.scan.owner, base) }
    }
}

/// The first pixel of the dot a point seen at `(x, y, z)` draws, [`DOT`] pixels each way from it, in a picture of `(w, h)`; none
/// where none of it is in the picture.
fn dot_at((x, y, z): (f64, f64, f64), (w, h): (usize, usize)) -> Option<(i64, i64)> {
    let half = DOT as f64 / 2.0;
    let (x0, y0) = ((x - half).round(), (y - half).round());
    (x0 > -(DOT as f64) && y0 > -(DOT as f64) && x0 < w as f64 && y0 < h as f64 && z.is_finite()).then_some((x0 as i64, y0 as i64))
}

/// Whether all that changed from `before` to `after` is the section box of the default 3D view: then its scene and its mesh are
/// as they were, a box being asked of them when they are drawn and picked.
pub fn differs_only_in_section_box(before: &Model, after: &Model) -> bool {
    let crate::ids::Changed::Ids(changed) = after.changed_since(before) else { return false };
    let views = [before.default_3d(), after.default_3d()];
    changed.iter().all(|id| views.contains(&Some(*id)))
        && plants_in(before, None) == plants_in(after, None)
        && Look::of_3d(before).with_section_box(None) == Look::of_3d(after).with_section_box(None)
}

/// Whether the 3D view draws `after` from the scene and the mesh it made of `before`: what changed is only what neither reads
/// (3D views and the dimensions in them: a camera view's eye and target written back as the hand lets it be, a camera view
/// made, a 3D dimension placed), and the default 3D view looks as it did but for its section box, which a picture asks of
/// them as it is drawn.
pub fn scene_kept(before: &Model, after: &Model) -> bool {
    scene_kept_in(before, after, None)
}

/// [`scene_kept`] for the 3D view `view` (a camera view, or the default one when none): what changed is only what neither its
/// scene nor its mesh reads, and that view looks as it did but for its section box.
pub fn scene_kept_in(before: &Model, after: &Model, view: Option<Id>) -> bool {
    let crate::ids::Changed::Ids(changed) = after.changed_since(before) else { return false };
    let unseen = |m: &Model, id: Id| m.elements.get(id).is_none_or(|e| matches!(e, Element::View3D(_) | Element::Dimension3D(_)));
    changed.iter().all(|id| unseen(before, *id) && unseen(after, *id))
        && plants_in(before, view) == plants_in(after, view)
        && Look::of_3d_view(before, view).with_section_box(None) == Look::of_3d_view(after, view).with_section_box(None)
}

/// How 3D view `view` (the default one when none) draws its plants.
fn plants_in(m: &Model, view: Option<Id>) -> Plants {
    view.or(m.default_3d()).and_then(|id| crate::graphics::graphics_of(m, id)).map(|g| g.plants).unwrap_or_default()
}

/// A point's nearness as a number whose order is the nearness's, the nearest the least.
fn near_key(z: f32) -> u32 {
    let b = z.to_bits();
    let ordered = if b >> 31 == 1 { !b } else { b | 0x8000_0000 };
    !ordered
}

/// The nearness a [`near_key`] was made of.
fn from_near_key(k: u32) -> f32 {
    let ordered = !k;
    f32::from_bits(if ordered >> 31 == 1 { ordered & 0x7FFF_FFFF } else { !ordered })
}

/// What [`raster_points`] kept at a pixel: the point's nearness, colour and scan's slot; none where no point was.
fn unkey(key: u64) -> Option<(f32, Rgb, usize)> {
    (key != u64::MAX).then(|| {
        let c = (key >> 8) as u32;
        (from_near_key((key >> 32) as u32), Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8), (key & 0xFF) as usize)
    })
}

/// The points of `scans` (each with its slot among the scene's scans and its step) a picture of `(w, h)` from `cam` keeps, as
/// one number at each pixel: the nearest point's nearness, colour and slot ([`unkey`]), drawn side by side on the render pool
/// with an atomic least. Scans past the 256th slot are drawn by the last one's. A cancelled picture's is left as it got.
fn raster_points(
    scans: &[(usize, &Scan, usize)],
    (cam, clip, cut): (&Camera, Option<&Clip>, Option<&Boxed>),
    (w, h): (usize, usize),
    (plain, look): (bool, &Look),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<u64> {
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    const CHUNK: usize = 1 << 15;
    let pixels: Vec<AtomicU64> = (0..w * h).map(|_| AtomicU64::new(u64::MAX)).collect();
    let k = cam.projector();
    let jobs: Vec<(usize, &Scan, usize, usize)> = scans
        .iter()
        .flat_map(|&(n, scan, step)| (0..scan.points.len()).step_by(CHUNK * step.max(1)).map(move |from| (n, scan, step.max(1), from)))
        .collect();
    let draw = |&(n, scan, step, from): &(usize, &Scan, usize, usize)| {
        if cancelled() {
            return;
        }
        let paint = scan.paint(plain, look);
        let slot = n.min(255) as u64;
        for i in (from..(from + CHUNK * step).min(scan.points.len())).step_by(step) {
            let Some(p) = scan.points.get(i) else { break };
            let at = scan.place(*p);
            if cut.is_some_and(|b| !b.holds(at)) {
                continue;
            }
            let (x, y, z) = k.at(at);
            if clip.is_some_and(|c| z > c.near || c.far.is_some_and(|f| z < c.near - f) || x < c.x.0 || x > c.x.1 || y < c.y.0 || y > c.y.1)
            {
                continue;
            }
            let Some((x0, y0)) = dot_at((x, y, z), (w, h)) else { continue };
            let Rgb(r, g, b) = paint.colour(i, at);
            let key = u64::from(near_key(z as f32)) << 32 | u64::from(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)) << 8 | slot;
            for py in y0.max(0)..(y0 + DOT as i64).min(h as i64) {
                for px in x0.max(0)..(x0 + DOT as i64).min(w as i64) {
                    if let Some(cell) = pixels.get(py as usize * w + px as usize) {
                        cell.fetch_min(key, Ordering::Relaxed);
                    }
                }
            }
        }
    };
    match (w * h >= POOL_PIXELS).then(render_pool).flatten() {
        Some(pool) => pool.install(|| jobs.par_iter().for_each(draw)),
        None => jobs.iter().for_each(draw),
    }
    pixels.into_iter().map(AtomicU64::into_inner).collect()
}

/// How much eye-dome lighting darkens: Potree's 300 at a strength of 1.
const DOME: f64 = 300.0;

/// How lit each pixel of a picture whose depths are `depth` is by eye-dome lighting, 0 to 1: of its four neighbours two pixels
/// off, how far (in the log of the distance from the eye) it lies behind those nearer, averaged, and shaded by `exp(-DOME x)`.
/// A depth is nearness as a picture keeps it: `d² / a - d` in perspective, with the eye `eye` from the target, else mm toward
/// the camera, where the distance is taken from an eye `span` mm before the nearest thing in the picture (ten widths of the
/// view, so a surface's slope across it isn't a step). A pixel with nothing at it, or whose neighbours all lie behind it, is
/// lit whole.
pub fn eye_dome(depth: &[f32], (w, h): (usize, usize), eye: Option<f64>, span: f64) -> Vec<f32> {
    let near = depth.iter().copied().filter(|z| z.is_finite()).fold(f32::NEG_INFINITY, f32::max);
    // The distance from the eye, mm, which the log is taken of.
    let far = |z: f32| -> Option<f64> {
        if !z.is_finite() {
            return None;
        }
        let z = f64::from(z);
        let a = match eye {
            Some(e) if z + e > 0.0 => e * e / (z + e),
            Some(_) => return None,
            None => f64::from(near) - z + span.max(1.0),
        };
        (a > 0.0).then(|| a.ln())
    };
    let logs: Vec<Option<f64>> = depth.iter().map(|&z| far(z)).collect();
    let mut out = vec![1.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let k = y * w + x;
            let Some(Some(me)) = logs.get(k) else { continue };
            let (mut sum, mut n) = (0.0, 0);
            for (dx, dy) in [(2_i64, 0_i64), (-2, 0), (0, 2), (0, -2)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                n += 1;
                if let Some(Some(them)) = logs.get(ny as usize * w + nx as usize) {
                    sum += (me - them).max(0.0);
                }
            }
            if n > 0 {
                out[k] = (-(sum / f64::from(n)) * DOME).exp() as f32;
            }
        }
    }
    out
}

/// The most points a picture draws, as Revit's density does: past it, every so many of each scan's.
pub const DRAWN: usize = 2_000_000;

/// How wide a point is drawn, px.
pub(crate) const DOT: usize = 2;

/// Which of `total` points a picture draws: every one of so many.
pub(crate) fn every(total: usize) -> usize {
    total.div_ceil(DRAWN).max(1)
}

/// Where a wall's top, bottom and ends are: none for a curtain wall or one drawn in its imported shape; its base and top
/// bounds; or, with an edited profile, the profile's lowest and highest edge at each point along it above `base`.
enum WallCaps {
    None,
    Bounds(Box<(walls::Bound, walls::Bound)>),
    Profile { wall: Box<crate::model::Wall>, base: f64 },
}

/// How an element's triangles name their faces.
enum Rule {
    /// A wall's: its exterior is to the left of its start to its end; its caps where [`WallCaps`] says.
    Wall(Axis, WallCaps),
    /// A standard column's: its top and bottom where its base and top bounds are, its sides by which way they face, `right`
    /// along its angle.
    Column { right: P2, round: bool, ends: Box<(walls::Bound, walls::Bound)> },
    /// A floor's, a roof's or a ceiling's: facing up, however steep (the foot of a dome is its top too), or down.
    Slab,
    /// Any other: all of it is one face.
    Whole,
}

impl Rule {
    /// The face a triangle is on, or none where it's on no face that can be painted.
    fn face(&self, p: &[P3; 3]) -> &'static str {
        let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        match self {
            Rule::Wall(axis, caps) => {
                let c = P2((p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0);
                let s = axis.project(c).0;
                let u = axis.tangent(s);
                // Only outer caps, never the sill, head or jambs of an opening. A top or bottom is found by its height, so one
                // under a steep roof is one too.
                let z = (p[0][2] + p[1][2] + p[2][2]) / 3.0;
                let (bottom, top) = match caps {
                    WallCaps::None => (None, None),
                    WallCaps::Bounds(b) => (Some(b.0.at(c)), Some(b.1.at(c))),
                    WallCaps::Profile { wall, base } => {
                        let h = crate::walls::profile::heights_at(wall, s);
                        (h.first().map(|x| base + x.0), h.last().map(|x| base + x.1))
                    }
                };
                const EPS: f64 = 0.01; // mm
                if n[2] > 1e-3 && top.is_some_and(|t| (z - t).abs() < EPS) {
                    return "top";
                }
                if n[2] < -1e-3 && bottom.is_some_and(|b| (z - b).abs() < EPS) {
                    return "bottom";
                }
                if let Some(side) = crate::hosting::wall_side(n, u.perp()) {
                    return side.name();
                }
                if matches!(caps, WallCaps::None) {
                    return "";
                }
                let along = n[0] * u.0 + n[1] * u.1;
                match () {
                    _ if along < -0.5 && s < EPS => "start",
                    _ if along > 0.5 && axis.length() - s < EPS => "end",
                    _ => "",
                }
            }
            Rule::Column { right, round, ends } => {
                let c = P2((p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0);
                let z = (p[0][2] + p[1][2] + p[2][2]) / 3.0;
                // Its top and bottom by their height, so one following a steep roof is still its top.
                if n[2] > 1e-3 && (z - ends.1.at(c)).abs() < 0.01 {
                    return "top";
                }
                if n[2] < -1e-3 && (z - ends.0.at(c)).abs() < 0.01 {
                    return "bottom";
                }
                if let Some(cap) = crate::hosting::slab_side(n) {
                    return cap.name();
                }
                if *round {
                    return "side";
                }
                let x = n[0] * right.0 + n[1] * right.1;
                let y = n[1] * right.0 - n[0] * right.1;
                if x.abs() > y.abs() {
                    if x > 0.0 { "right" } else { "left" }
                } else if y > 0.0 {
                    "back"
                } else {
                    "front"
                }
            }
            Rule::Slab if n[2] > 0.01 => "top",
            Rule::Slab => crate::hosting::slab_side(n).map_or("", |f| f.name()),
            Rule::Whole => "all",
        }
    }
}

/// The normal's height over a face that a paving's pattern is projected in plan over: more up than this, the pattern
/// lies in plan and runs over the whole graded surface, cut only where the ground folds steeply under it.
const PAVED: f64 = 0.5;

/// Each element's pattern frame: where its top's model pattern starts in plan, and how far it is turned, degrees
/// counter-clockwise — the frame `fill_pattern` draws it in, so a ground's texture turns with it.
fn pattern_frames(m: &Model) -> BTreeMap<Id, [f64; 3]> {
    m.elements.iter().filter_map(|(id, e)| Some((*id, pattern_frame(m, e)?))).collect()
}

/// Element `e`'s, as [`pattern_frames`] has it: none where nobody could lay its pattern, or a ceiling's nobody did.
fn pattern_frame(m: &Model, e: &Element) -> Option<[f64; 3]> {
    let (at, angle) = match e {
        Element::Floor(f) => (f.pattern_origin, f.pattern_angle),
        Element::Toposolid(t) => (t.pattern_origin, t.pattern_angle),
        Element::Ceiling(c) if c.pattern_origin.is_some() || c.pattern_angle != 0.0 => {
            (crate::fills::lock::ceiling_start(m, c), c.pattern_angle)
        }
        _ => return None,
    };
    Some([at.0, at.1, angle])
}

/// Two unit vectors across a triangle's plane, the way a texture's across and up lie on it, and the triangle's normal. A
/// ground's face (`frame`: a floor's or a toposolid's pattern turn, degrees) that lies flat, or gently enough, takes the
/// plan's own: east and north, so one paving runs unbroken across a fold, as the pattern a plan draws does. Any other
/// face, a wall's, a roof's at any pitch, or a ground's past [`PAVED`], has across level (to the right of someone looking
/// at it) and up going up it, so a hip roof's courses run along each face's own eave.
fn basis(t: &Tri, frame: Option<f64>) -> [P3; 3] {
    basis_of(unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]))), frame)
}

/// [`basis`] of a face whose unit normal is `n`.
fn basis_of(n: P3, frame: Option<f64>) -> [P3; 3] {
    if let Some(turn) = frame.filter(|_| n[2] > PAVED) {
        // The plan's axes, turned by the element's pattern angle: degrees counter-clockwise, as `fill_pattern` draws it.
        let (s, c) = turn.to_radians().sin_cos();
        return [[c, s, 0.0], [-s, c, 0.0], n];
    }
    let level = cross([0.0, 0.0, 1.0], n);
    let across = if dot(level, level) < 1e-4 { [1.0, 0.0, 0.0] } else { unit(level) };
    [across, unit(cross(n, across)), n]
}

/// Whether `p` is inside `look`'s section box, or there is none.
fn kept(look: &Look, p: P3) -> bool {
    look.section_box().is_none_or(|(lo, hi)| (0..3).all(|k| p[k] >= lo[k] - TOL && p[k] <= hi[k] + TOL))
}

/// A face of the model under a pixel ([`Scene::face_at`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub at: P3,
    pub normal: P3,
    pub owner: Id,
    pub tris: Vec<[P3; 3]>,
}

/// Where a level's name goes in a 3D view: a vertical plane, unseen, past the right end of its
/// plane's far edges and in line with the one that ends there, lettered with the name. It is where an
/// elevation marker (an annotation family, later) will stand.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelHead {
    pub level: Id,
    pub name: String,
    /// Along its foot, then up its far side: on the level's elevation, and its lettering's height above.
    pub corners: [P3; 4],
}

/// How tall a level's name is lettered in 3D, in head units ([`head_unit`]); and the room round it.
const HEAD_TEXT: f32 = 11.0;
const HEAD_PAD: f32 = 3.0;

/// How many of the largest level plane's diagonal a level's lettering is tall in 3D: about its height on a plan's paper
/// when the view is fitted over the model, and at least [`LEAST_HEAD`] mm.
const HEAD_OF_DIAGONAL: f64 = 100.0;
const LEAST_HEAD: f64 = 100.0;

/// The model millimetres of one head unit, the same for every level of a scene, whatever the camera: a 3D view's level head
/// is a size in the model, as its plane is, and grows and shrinks with it as the view zooms (only a plan's is a size on
/// paper). `levels` are all of the scene's, before a section box cuts them, so cutting doesn't shrink the lettering.
pub(crate) fn head_unit(levels: &[(Id, String, [P3; 4])]) -> f64 {
    let diagonal = levels
        .iter()
        .flat_map(|(.., c)| [sub(c[2], c[0]), sub(c[3], c[1])].map(|d| dot(d, d).sqrt()))
        .filter(|d| d.is_finite())
        .fold(0.0, f64::max);
    (diagonal / HEAD_OF_DIAGONAL).max(LEAST_HEAD) / f64::from(HEAD_TEXT)
}

/// How far past its plane's corners any of `shown`'s heads may reach, whichever way the camera looks: its length along the
/// edge and its height. `levels` are all of the scene's, which give the head unit ([`head_unit`]).
pub(crate) fn head_reach(levels: &[(Id, String, [P3; 4])], shown: &[(Id, String, [P3; 4])]) -> f64 {
    let px = head_unit(levels);
    let tall = f64::from(HEAD_TEXT + 2.0 * HEAD_PAD);
    let along = shown.iter().map(|(_, name, _)| f64::from(crate::font::width(name, HEAD_TEXT) + 4.0 * HEAD_PAD)).fold(0.0, f64::max);
    if shown.is_empty() { 0.0 } else { along.hypot(tall) * px }
}

/// The rows of pixels a job of the software picture draws.
const RASTER_ROWS: usize = 32;

/// A triangle as the software picture projects it.
struct Projected {
    id: u32,
    p: [(f64, f64, f64); 3],
    area: f64,
    x: (usize, usize),
    y: (usize, usize),
    corners: Option<[f64; 3]>,
}

impl Scene {
    /// The box round every triangle of the scene: what the 3D view draws its work plane over, without making the model's solids
    /// again ([`Model::model_box`]). None for a scene of nothing.
    pub fn bounds(&self) -> Option<(P3, P3)> {
        let mut spans = self.spans.iter().map(|s| s.bounds);
        let first = spans.next()?;
        Some(spans.fold((first[0], first[1]), |(lo, hi), [a, b]| {
            (std::array::from_fn(|i| lo[i].min(a[i])), std::array::from_fn(|i| hi[i].max(b[i])))
        }))
    }

    /// The elements the scene draws, each once: what a 3D view may offer as a candidate.
    pub fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.spans.iter().map(|s| s.id)
    }

    /// The box each of `ids` takes in the scene, round its triangles: what moves in the Move tool's 3D preview, another person's
    /// selection outlined in a Co-Work session's 3D view. An element the scene doesn't draw has none. Read from each element's
    /// span, which holds that box: the preview asks on every frame, and a tower's scene has millions of triangles to walk.
    pub fn boxes(&self, ids: &HashSet<Id>) -> BTreeMap<Id, (P3, P3)> {
        ids.iter()
            .filter_map(|id| {
                let span = self.spans.get(self.spans.binary_search_by_key(id, |s| s.id).ok()?)?;
                (!span.at.is_empty()).then_some((*id, (span.bounds[0], span.bounds[1])))
            })
            .collect()
    }

    pub fn new(m: &Model) -> Scene {
        Self::new_for_view(m, m.default_3d())
    }

    /// How its plants are drawn.
    pub fn plants(&self) -> Plants {
        self.plants
    }

    /// Build geometry using the phase graphics of `view`.
    pub fn new_for_view(m: &Model, view: Option<Id>) -> Scene {
        Self::new_for_view_cancellable(m, view, &|| false).unwrap_or_else(|| Scene {
            geometry_view: view.or(m.default_3d()),
            omitted_by_phase: BTreeSet::new(),
            plants: Plants::Simple,
            shafts_not_cutting: BTreeSet::new(),
            tris: Vec::new().into(),
            planes: Vec::new(),
            smooth: Vec::new(),
            faces: Arc::default(),
            shared: tris::Shared::default(),
            skins: Vec::new(),
            frames: BTreeMap::new(),
            masses: BTreeSet::new(),
            grounds: BTreeSet::new(),
            shadows: shadow::Kept::default(),
            levels: Vec::new(),
            boxes: Vec::new(),
            scans: Vec::new(),
            strokes: Vec::new(),
            edges: OnceLock::new(),
            near: OnceLock::new(),
            placements: Vec::new(),
            shapes: Vec::new(),
            shape_keys: HashMap::new(),
            finer: Finer::new(),
            refinable: false,
            spans: Vec::new(),
            table: PlaneTable::default(),
        })
    }

    /// Build a view snapshot, releasing superseded work between its expensive stages.
    pub fn new_cancellable(m: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        Self::new_for_view_cancellable(m, m.default_3d(), cancelled)
    }

    /// [`Scene::new_for_view`], stopping when `cancelled` says to stop.
    pub fn new_for_view_cancellable(m: &Model, view: Option<Id>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        Self::new_for_view_at(m, view, Finer::new(), cancelled)
    }

    fn new_for_view_at(m: &Model, view: Option<Id>, finer: Finer, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        let view = view.or(m.default_3d());
        let own = view.and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
        let omitted = crate::graphics::omitted_by_phase(m, &own);
        Self::new_among_on(m, None, cancelled, view, (Some(&omitted), own.plants, finer), render_pool())
    }

    /// The scene a section's or an elevation's whole picture is of: [`Scene::new`]'s, its plants simple whatever the default 3D
    /// view draws, as a section draws them.
    pub(crate) fn of_sections(m: &Model) -> Scene {
        Self::with_plants(m, Plants::Simple)
    }

    /// [`Scene::new`]'s scene, its plants drawn as `plants` says.
    pub(crate) fn with_plants(m: &Model, plants: Plants) -> Scene {
        let own = m.default_3d().and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
        let omitted = crate::graphics::omitted_by_phase(m, &own);
        Self::new_among_on(m, None, &|| false, m.default_3d(), (Some(&omitted), plants, Finer::new()), render_pool())
            .unwrap_or_else(|| Self::bare(Vec::new()))
    }

    /// The scene of the elements `among` names (none: every one), each as the whole scene has it: what a 3D view of a model too
    /// big for the memory there is holds ([`stream`]).
    pub fn new_among_cancellable(m: &Model, among: Option<&BTreeSet<Id>>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        let view = m.default_3d();
        let own = view.and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
        let omitted = crate::graphics::omitted_by_phase(m, &own);
        Self::new_among_on(m, among, cancelled, view, (Some(&omitted), own.plants, Finer::new()), render_pool())
    }

    /// [`Scene::new_among_cancellable`], each batch's triangles made on `pool`'s threads, or on this one: the same scene, to
    /// the bit, either way.
    fn new_among_on(
        m: &Model,
        among: Option<&BTreeSet<Id>>,
        cancelled: &(dyn Fn() -> bool + Sync),
        geometry_view: Option<Id>,
        (omitted, plants, mut finer): (Option<&BTreeSet<Id>>, Plants, Finer),
        pool: Option<&rayon::ThreadPool>,
    ) -> Option<Scene> {
        if cancelled() {
            return None;
        }
        let mut made = Making {
            tris: tris::Tris::default(),
            planes: Vec::new(),
            smooth: Vec::new(),
            faces: Faces::default(),
            shared: tris::Shared::default(),
            placements: Vec::new(),
            spans: Vec::new(),
            skins: vec![None; m.materials.len() + 1],
            table: PlaneTable::default(),
            keys: HashMap::new(),
            shapes: Vec::new(),
            plants,
        };
        // A batch at a time, its elements' triangles made, their faces named and painted, on every core; then put in their
        // order on this one, their planes numbered and each copy of a shape among them held once. The whole scene's triangles,
        // and its solids, are never all made at once.
        // The last element of a batch waits for the next, which may go on with it; and a batch's elements are put while the next
        // batch's are made ready.
        let mut carried: Vec<Solid> = Vec::new();
        let mut waiting: Vec<Vec<Ready>> = Vec::new();
        let own = geometry_view.and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
        let shafts_not_cutting = crate::graphics::shafts_not_cutting(m, &own);
        let phase = crate::graphics::phase_of(m, &own);
        let make = |solids: Vec<Solid>| -> Vec<Vec<Ready>> {
            let runs = by_elements(solids, 128);
            match pool {
                Some(pool) if runs.len() > 1 => {
                    use rayon::prelude::*;
                    pool.install(|| runs.into_par_iter().map(|run| ready_all(m, run, Some(&shafts_not_cutting), phase)).collect())
                }
                _ => runs.into_iter().map(|run| ready_all(m, run, Some(&shafts_not_cutting), phase)).collect(),
            }
        };
        let put = |made: &mut Making, ready: Vec<Vec<Ready>>| {
            for r in ready.into_iter().flatten() {
                let at = finer.get(&r.id).copied().unwrap_or_default();
                made.one(m, r, at);
            }
        };
        solids_by_batch(m, among, cancelled, (omitted, plants, &finer), Some(&shafts_not_cutting), phase, |batch| {
            let mut solids = std::mem::take(&mut carried);
            solids.extend(batch);
            let last = solids.last().map(Solid::owner);
            let cut = solids.iter().rposition(|s| Some(s.owner()) != last).map_or(0, |k| k + 1);
            carried = solids.split_off(cut);
            if cancelled() {
                return;
            }
            let before = std::mem::take(&mut waiting);
            waiting = match pool {
                Some(pool) => pool.install(|| rayon::join(|| put(&mut made, before), || make(solids)).1),
                None => {
                    put(&mut made, before);
                    make(solids)
                }
            };
        })?;
        if cancelled() {
            return None;
        }
        put(&mut made, waiting);
        put(&mut made, make(carried));
        made.shrink_to_fit();
        if cancelled() {
            return None;
        }
        let (masses, levels, scans) = whole_model(m, &made.spans);
        finer.retain(|id, _| made.spans.binary_search_by_key(id, |s| s.id).is_ok());
        Some(Scene {
            finer,
            refinable: among.is_none(),
            geometry_view,
            omitted_by_phase: omitted.cloned().unwrap_or_default(),
            plants,
            shafts_not_cutting,
            tris: made.tris,
            planes: made.planes,
            smooth: made.smooth,
            faces: Arc::new(made.faces),
            shared: made.shared,
            skins: made.skins,
            frames: pattern_frames(m),
            masses,
            grounds: grounds_of(m),
            shadows: shadow::Kept::default(),
            levels,
            boxes: scope_boxes(m),
            scans,
            strokes: strokes_drawn(m, plants, strokes_of(m)),
            edges: OnceLock::new(),
            near: OnceLock::new(),
            placements: made.placements,
            shapes: made.shapes,
            shape_keys: made.keys,
            spans: made.spans,
            table: made.table,
        })
    }

    /// The scene a section's or an elevation's picture through `cam` and `clip`, at 1 : `scale`, is drawn from, of what `look` shows: only
    /// what can show in it, each element whole. Its picture is hidden line, so the scene holds the triangles, their faces and
    /// their planes, not the textures and smooth normals a shaded view needs. What it leaves out:
    /// - what lies outside the picture, before the line (cut away) or past the far clip;
    /// - what lies strictly behind what hides it: walls, floors, roofs, ceilings, doors, windows and columns are drawn into
    ///   a depth buffer first (as the picture draws them, clipped as it is), kept as tiles of their farthest depth, and an
    ///   element whose box is nearer than none of the tiles it covers can win no pixel of the picture.
    ///
    /// Every pixel of its picture is what the whole scene's is: what is left out was behind, and the rest are drawn in the
    /// order they are in the whole scene.
    #[cfg(test)]
    pub(crate) fn section(m: &Model, work: Work<'_>, view: SectionView<'_>, look: (&Look, f64)) -> Scene {
        Self::section_capturing(m, work, view, look, None)
    }

    /// The section's scene, optionally retaining each family's form and nested instance geometry for picking.
    pub(crate) fn section_capturing(
        m: &Model,
        work: Work<'_>,
        view: SectionView<'_>,
        look: (&Look, f64),
        capture: Option<&crate::render::ElevationCapture>,
    ) -> Scene {
        Self::section_cancellable(m, work, view, look, &|| false, capture).unwrap_or_else(|| Self::bare(Vec::new()))
    }

    /// The scene a trace is made of ([`Scene::trace_cut`]): a section's, the sides of each stock round column one surface, which
    /// the pictures' planes are left as they are for.
    pub(crate) fn traced_section(m: &Model, work: Work<'_>, view: SectionView<'_>, (look, scale): (&Look, f64)) -> Scene {
        Self::section_tris(m, work, view, (look, true), None, &|| false, None)
            .and_then(|tris| Self::section_of(m, tris, &|| false))
            .map_or_else(|| Self::bare(Vec::new()), |scene| scene.with_symbols(m, (view.0, view.1), look, scale))
    }

    pub(crate) fn section_cancellable(
        m: &Model,
        work: Work<'_>,
        view: SectionView<'_>,
        (look, scale): (&Look, f64),
        cancelled: &(dyn Fn() -> bool + Sync),
        capture: Option<&crate::render::ElevationCapture>,
    ) -> Option<Scene> {
        let tris = Self::section_tris(m, work, view, (look, false), None, cancelled, capture)?;
        Some(Self::section_of(m, tris, cancelled)?.with_symbols(m, (view.0, view.1), look, scale))
    }

    /// The scene of a section or an elevation, seen through `cam` and `clip`, with the symbols families draw on the upright
    /// planes it looks at (`family/elevation.rs`): lines as their model lines are, each in front of its own element's solids so
    /// they never hide it, and hidden by whatever else stands nearer. The dashes of its line style are as long as on a sheet at
    /// `scale`, 1 : it. A 3D view's scene has none.
    pub(crate) fn with_symbols(mut self, m: &Model, (cam, clip): (&Camera, &Clip), look: &Look, scale: f64) -> Scene {
        use crate::family::elevation;
        let drawing: std::collections::HashSet<&str> =
            m.families.iter().filter(|(_, f)| f.draws_in_elevation()).map(|(name, _)| name.as_str()).collect();
        if drawing.is_empty() {
            return self;
        }
        let back = cam.axes().0;
        type Styled = ([u8; 3], Option<Vec<f64>>);
        // Each line style's colour, and its pattern's on and off lengths in model mm: none where too small to see, or solid.
        let px = scale * cam.scale;
        let styled = |name: &str| {
            let style = m.line_styles.get(name)?;
            let dash = style.pattern.as_ref().and_then(|n| m.line_patterns.get(n)).and_then(|p| p.dash(px as f32));
            Some((style.color, dash.map(|d| d.iter().map(|l| f64::from(*l) / cam.scale).collect::<Vec<f64>>())))
        };
        let mut styles: HashMap<Arc<str>, Option<Styled>> = HashMap::new();
        for (&owner, e) in m.elements.iter() {
            let family = match e {
                Element::Component(c) => Some(&c.family),
                Element::Door(o) | Element::Window(o) => o.family.as_ref(),
                _ => None,
            };
            if !family.is_some_and(|f| drawing.contains(f.as_str())) {
                continue;
            }
            let axis = match e {
                Element::Component(c) if look.shows(owner) => m.component_placement(c).axes[0],
                Element::Door(o) | Element::Window(o) if look.shows(owner) => match m.opening_placement(o) {
                    Some(placed) => placed.axes[0],
                    None => continue,
                },
                _ => continue,
            };
            let mut dashes = elevation::Dashes::default();
            for (line, by) in m.facing_lines(e, back) {
                let depth = |p: P3| cam.project(p).2;
                let style = line.style.as_ref().and_then(|n| styles.entry(Arc::clone(n)).or_insert_with(|| styled(n)).as_ref());
                let vis = crate::family::visibility::packed(Some(line.visibility), P2(axis[0], axis[1]));
                let color = line.color.or(style.map(|s| s.0)).map_or(EDGE, |[r, g, b]| Rgb(r, g, b));
                for run in dashes.along(line.ends, back, style.and_then(|s| s.1.as_deref())) {
                    let by = run.map(|s| by[0] + (by[1] - by[0]) * s);
                    let ends = elevation::part(line.ends, run);
                    if let Some(ends) = elevation::clipped_toward(ends, (back, by), depth, (clip.near, clip.far)) {
                        self.strokes.push(Stroke { owner, ends, vis, sub: line.subcategory, color });
                    }
                }
            }
        }
        self
    }

    /// The triangles of [`Scene::section`]'s scene, in the order of their elements; with `again`, made from those of the scene
    /// of the same picture before an edit and where on the screen the edit is (each box of what it made again, before and
    /// after; [`SectionAgain`]): what may show there made again, and every other element's triangles kept. What showed
    /// nowhere there shows as it did, and the rest, whatever it is, is drawn into the depths as the whole scene draws it: each
    /// pixel is the whole scene's.
    pub(crate) fn section_tris(
        m: &Model,
        (solids, ranges, placed, boxes): Work<'_>,
        (cam, clip, fine): SectionView<'_>,
        (look, round_sides): (&Look, bool),
        again: Option<SectionAgain<'_>>,
        cancelled: &(dyn Fn() -> bool + Sync),
        capture: Option<&crate::render::ElevationCapture>,
    ) -> Option<Vec<Tri>> {
        if cancelled() {
            return None;
        }
        // An element's box, round the points that may be its farthest, and where its solids are; a component's are made only
        // if it shows. None for what the look doesn't show, or a mass.
        let boxed = |id: Id, b: &Option<[P3; 2]>| -> Option<Boxed3> {
            let e = m.elements.get(id);
            (look.shows(id) && !matches!(e, Some(Element::Mass(_)))).then(|| {
                let at = match e {
                    Some(Element::Component(_)) => 0..0,
                    _ => ranges.get(&id).cloned().unwrap_or(0..0),
                };
                (id, section_component_bounds(m, id, *b, fine), at)
            })
        };
        let own = |id: Id, at: &std::ops::Range<usize>| solids.painted(at.clone()).filter(move |s| s.owner() == id && s.seen_in(look));
        let (w, h) = (cam.width.clamp(1, MAX_SIDE) as usize, cam.height.clamp(1, MAX_SIDE) as usize);
        let project = cam.projector();
        let make = |(id, _, at): &Boxed3, components: &mut crate::component_geometry::Components, tris: &mut Vec<Tri>| {
            let from = tris.len();
            section_object_capturing(m, *id, at.clone(), solids, (look, capture), components, tris);
            // A trace has a round column's sides as one surface, so it is outlined and not lined between its chords.
            if round_sides && round_column(m, *id) {
                for t in tris.iter_mut().skip(from) {
                    let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
                    if n[2].abs() < 0.5 {
                        (t.curve, t.face) = (Some((*id, 0)), None);
                    }
                }
            }
        };
        if let Some(again) = again {
            // Only those that may lie where the edit is on the screen.
            let near: Vec<Boxed3> = again
                .candidates
                .iter()
                .filter_map(|id| {
                    let at = placed.binary_search_by_key(id, |(id, _)| *id).ok()?;
                    boxed(*id, boxes.get(at)?)
                })
                .collect();
            let screens: Vec<Option<[f64; 6]>> = near.iter().map(|(_, b, _)| b.as_ref().and_then(|b| Tiles::screen(&project, b))).collect();
            return again.tris((m, fine), (&near, &screens), (w, h), (clip, &project), &make, cancelled);
        }
        // Each element's box, and where its solids are.
        let listed: Vec<_> = placed.iter().zip(boxes).collect();
        let boxes: Vec<Boxed3> = in_order(&listed, |((id, _), b)| boxed(*id, b)).into_iter().flatten().collect();
        // The occluders drawn, as the picture draws them.
        let hides = |id: Id| {
            matches!(
                m.elements.get(id),
                Some(
                    Element::Wall(_)
                        | Element::Floor(_)
                        | Element::Roof(_)
                        | Element::Ceiling(_)
                        | Element::Door(_)
                        | Element::Window(_)
                        | Element::Column(_)
                        | Element::StructuralColumn(_)
                )
            )
        };
        // Each box on the screen, once.
        let screens: Vec<Option<[f64; 6]>> = in_order(&boxes, |(_, b, _)| b.as_ref().and_then(|b| Tiles::screen(&project, b)));
        // The occluders nearest first, drawn in batches each twice the last; before each, those already behind what is
        // drawn are left out: behind part of the depths, they are behind all of them, and the nearest at every pixel is
        // what it would be with them.
        let mut tiles = Tiles::of(vec![f32::NEG_INFINITY; w * h], w, h);
        let nearest = |i: &usize| screens.get(*i).copied().flatten().map_or(f64::INFINITY, |s| s[5]);
        let mut pending: Vec<usize> =
            in_order(&boxes, |(id, ..)| hides(*id)).into_iter().enumerate().filter_map(|(i, hiding)| hiding.then_some(i)).collect();
        pending.sort_by(|a, b| nearest(b).total_cmp(&nearest(a)).then(a.cmp(b)));
        let (mut batch, mut hit, mut lit) = (256, vec![u32::MAX; w * h], vec![0.0; w * h]);
        while !pending.is_empty() {
            if cancelled() {
                return None;
            }
            let rest = pending.split_off(batch.min(pending.len()));
            let groups: Vec<&[usize]> = pending.chunks(TRIS_AT_ONCE).collect();
            let made = in_order(&groups, |group| {
                let mut tris = Vec::new();
                for &i in *group {
                    if cancelled() {
                        return None;
                    }
                    let Some((id, _, at)) = boxes.get(i) else { continue };
                    if tiles.may_show_on(clip, screens.get(i).and_then(Option::as_ref)) {
                        for solid in own(*id, at).flat_map(|s| layered_omitting(m, s, Some(look.shafts_not_cutting()), look.phase())) {
                            solid.tris(&mut tris);
                        }
                    }
                }
                Some(tris)
            });
            let mut occluders = Vec::with_capacity(made.iter().flatten().map(Vec::len).sum());
            for tris in made {
                occluders.extend(tris?);
            }
            Scene::bare(occluders).raster_cancellable(
                (cam, Some(clip), None),
                (w, h),
                // Only what the section draws can hide another element. A framed wall's solid layer, for
                // example, must leave the bays open when the view shows the studs.
                |t| t.seen_in(look),
                None,
                &|_| None,
                (&mut tiles.depth, &mut hit, &mut lit),
                cancelled,
            );
            tiles.refresh();
            pending = rest.into_iter().filter(|i| tiles.may_show_on(clip, screens.get(*i).and_then(Option::as_ref))).collect();
            batch *= 2;
        }
        // What can show, in the order of the elements.
        let screened: Vec<_> = boxes.iter().zip(&screens).collect();
        let kept: Vec<&Boxed3> =
            in_order(&screened, |(b, s)| tiles.may_show_on(clip, s.as_ref()).then_some(*b)).into_iter().flatten().collect();
        let groups: Vec<&[&Boxed3]> = kept.chunks(TRIS_AT_ONCE).collect();
        let made = in_order(&groups, |group| {
            let mut components = crate::component_geometry::Components::for_section(m, fine);
            let mut tris = Vec::new();
            for b in group.iter().copied() {
                if cancelled() {
                    return None;
                }
                make(b, &mut components, &mut tris);
            }
            Some(tris)
        });
        let mut tris = Vec::with_capacity(made.iter().flatten().map(Vec::len).sum());
        for part in made {
            tris.extend(part?);
        }
        Some(tris)
    }

    #[cfg(test)]
    pub(crate) fn section_whole(m: &Model, (solids, ranges, placed, _): Work<'_>, view: SectionView<'_>, look: &Look) -> Scene {
        let mut components = crate::component_geometry::Components::for_section(m, view.2);
        let mut tris = Vec::new();
        for (id, _) in placed {
            if look.shows(*id) && !matches!(m.elements.get(*id), Some(Element::Mass(_))) {
                section_object(m, *id, ranges.get(id).cloned().unwrap_or(0..0), solids, look, &mut components, &mut tris);
            }
        }
        Self::section_of(m, tris, &|| false).unwrap_or_else(|| Self::bare(Vec::new()))
    }

    /// A section's scene of `tris` ([`Scene::section_tris`]): their faces and planes.
    pub(crate) fn section_of(m: &Model, tris: Vec<Tri>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        if cancelled() {
            return None;
        }
        let rules: HashMap<Id, Rule> = rules_of(m, tris.iter().map(|t| t.owner));
        let faces: Faces = in_order(&tris, |t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).into_iter().collect();
        if cancelled() {
            return None;
        }
        let mut table = PlaneTable::default();
        let planes = tris.iter().zip(&faces.0).map(|(t, f)| plane_of(t, table.assign_as(t, *f))).collect();
        if cancelled() {
            return None;
        }
        Some(Scene {
            planes,
            faces: Arc::new(faces),
            // Hidden line: no textures, so no frames for them.
            scans: scans_of(m),
            strokes: strokes_of(m),
            ..Scene::bare(tris)
        })
    }

    /// Its triangles, as a list.
    pub(crate) fn into_tris(self) -> Vec<Tri> {
        self.tris.into_list()
    }

    /// Its triangles, as a list, the scene kept.
    #[cfg(test)]
    pub(crate) fn tris_list(&self) -> Vec<Tri> {
        self.tris.clone().into_list()
    }

    /// The scene turned `degrees` counter-clockwise about the vertical through `about`, and moved so `about` is at the origin:
    /// what a card draws a section or an elevation from, looking along an axis of the model, so the section's clip is a box
    /// ([`card_view`]). Each triangle keeps its plane's number, worked out before it was turned, so a turn's rounding never parts
    /// a face in two and draws an edge across it; copies are left as triangles of their own.
    pub(crate) fn turned(mut self, about: P3, degrees: f64) -> Scene {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let spin = move |v: P3| [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos, v[2]];
        let turn = move |p: P3| spin(sub(p, about));
        let tris: Vec<Tri> = std::mem::take(&mut self.tris)
            .into_list()
            .into_iter()
            .map(|mut t| {
                t.p = t.p.map(turn);
                t
            })
            .collect();
        self.tris = tris.into();
        for n in self.smooth.iter_mut().flatten() {
            *n = Arc::new(n.map(spin));
        }
        for scan in &mut self.scans {
            scan.at = turn(scan.at);
            let (c, s) = scan.turn;
            scan.turn = (c * cos - s * sin, s * cos + c * sin);
            scan.corners = scan.corners.map(turn);
            scan.sunk += about[2];
        }
        for (_, _, corners) in &mut self.levels {
            *corners = corners.map(turn);
        }
        for st in &mut self.strokes {
            st.ends = st.ends.map(turn);
        }
        self.placements.clear();
        self.shapes.clear();
        self.shape_keys.clear();
        self.finer.clear();
        self.refinable = false;
        self.spans.clear();
        self.edges = OnceLock::new();
        self.near = OnceLock::new();
        self
    }

    /// A scene of `tris` alone: no planes, faces, textures, smooth normals, levels or scans.
    fn bare(tris: Vec<Tri>) -> Scene {
        Scene {
            geometry_view: None,
            omitted_by_phase: BTreeSet::new(),
            plants: Plants::Simple,
            shafts_not_cutting: BTreeSet::new(),
            tris: tris.into(),
            planes: Vec::new(),
            smooth: Vec::new(),
            faces: Arc::default(),
            shared: tris::Shared::default(),
            skins: Vec::new(),
            frames: BTreeMap::new(),
            masses: BTreeSet::new(),
            grounds: BTreeSet::new(),
            shadows: shadow::Kept::default(),
            levels: Vec::new(),
            boxes: Vec::new(),
            scans: Vec::new(),
            strokes: Vec::new(),
            edges: OnceLock::new(),
            near: OnceLock::new(),
            placements: Vec::new(),
            shapes: Vec::new(),
            shape_keys: HashMap::new(),
            finer: Finer::new(),
            refinable: false,
            spans: Vec::new(),
            table: PlaneTable::default(),
        }
    }
}

/// The samplers of the textures among `tris` that `skins` hasn't yet.
fn skins_for(m: &Model, skins: &mut [Option<Sampler>], tris: &[Tri]) {
    skins_of(m, skins, &textures(tris));
}

/// The textures `tris` use, by id.
fn textures(tris: &[Tri]) -> BTreeSet<u32> {
    tris.iter().map(Tri::texture).filter(|t| *t > 0).collect()
}

/// The samplers of the textures `used` that `skins` hasn't yet.
fn skins_of(m: &Model, skins: &mut [Option<Sampler>], used: &BTreeSet<u32>) {
    for &id in used {
        let found = m.materials.values().nth(id as usize - 1);
        if let (Some(x), Some(slot @ None)) = (found, skins.get_mut(id as usize)) {
            *slot = x.texture.as_ref().and_then(|t| Sampler::new(t, x.color, &m.images));
        }
    }
}

/// The ground's elements: the toposolids and toposurfaces.
pub(crate) fn grounds_of(m: &Model) -> BTreeSet<Id> {
    m.elements.iter().filter(|(_, e)| matches!(e, Element::Toposolid(_) | Element::Toposurface(_))).map(|(id, _)| *id).collect()
}

/// What a scene takes of the whole model, not of each element's triangles: the masses, each level's plane, and the scans. A
/// level with no extent of its own spans the model's ([`Model::model_extent`]), found from the boxes round each element's
/// triangles, `spans`, which hold the corners of its solids.
#[allow(clippy::type_complexity)]
fn whole_model(m: &Model, spans: &[Span]) -> (BTreeSet<Id>, Vec<(Id, String, [P3; 4])>, Vec<Scan>) {
    let masses = m.elements.iter().filter(|(_, e)| matches!(e, Element::Mass(_))).map(|(id, _)| *id).collect();
    let default = std::cell::OnceCell::new();
    // What may be built on a property is no building: it stretches no level.
    let built = |s: &&Span| !matches!(m.elements.get(s.id), Some(Element::PropertyLine(_)));
    let extent = || {
        m.model_extent_of(spans.iter().filter(built).flat_map(|s| [P2(s.bounds[0][0], s.bounds[0][1]), P2(s.bounds[1][0], s.bounds[1][1])]))
    };
    let levels = m
        .levels()
        .into_iter()
        .map(|(id, l)| {
            let [lo, hi] = l.extent.unwrap_or_else(|| *default.get_or_init(extent));
            let z = l.elevation;
            (id, l.name.clone(), [[lo.0, lo.1, z], [hi.0, lo.1, z], [hi.0, hi.1, z], [lo.0, hi.1, z]])
        })
        .collect();
    (masses, levels, scans_of(m))
}

/// Each of `m`'s scope boxes and its twelve edges, which a 3D view draws as lines, never as a solid.
pub(crate) fn scope_boxes(m: &Model) -> Vec<(Id, Vec<[P3; 2]>)> {
    m.rare(crate::scope_box::CATEGORY)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::ScopeBox(b)) => Some((id, b.edges())),
            _ => None,
        })
        .collect()
}

/// The scope box of `m` whose edge pixel `at` of the picture through `cam` is within `reach` pixels of, of those `look` shows,
/// cut by its section box, and how near the camera that point of the edge is (nearness as [`Camera::project`] gives it).
/// An edge is a line a pixel wide and dashed, too fine to click on its pixels, so a click near it picks it, whole, as Revit's
/// does; the nearest edge wins. Whether something in front hides it there is the caller's to weigh, against the surface the
/// picture shows at `at`.
pub fn box_at(m: &Model, cam: &Camera, look: &Look, at: (f64, f64), reach: f64) -> Option<(Id, f64)> {
    if look.style() == VisualStyle::Wireframe {
        return None;
    }
    let cut = look.section_box();
    let at = P2(at.0, at.1);
    let mut best: Option<(f64, Id, f64)> = None;
    for (id, edges) in scope_boxes(m) {
        if !look.shows(id) || crate::link::is_linked(id) {
            continue;
        }
        for [a, b] in edges {
            let Some([a, b]) = cut.map_or(Some([a, b]), |bx| within(a, b, bx)) else { continue };
            let Some([a, b]) = cam.in_front(a, b) else { continue };
            let (pa, pb) = (cam.project(a), cam.project(b));
            let (p, q) = (P2(pa.0, pa.1), P2(pb.0, pb.1));
            if !(p.0.is_finite() && p.1.is_finite() && q.0.is_finite() && q.1.is_finite()) {
                continue;
            }
            let d = geom::dist_to_segment(at, p, q);
            let long = (q - p).dot(q - p);
            let t = if long > 1e-12 { ((at - p).dot(q - p) / long).clamp(0.0, 1.0) } else { 0.0 };
            if d <= reach && best.is_none_or(|(e, ..)| d < e) {
                best = Some((d, id, pa.2 + (pb.2 - pa.2) * t));
            }
        }
    }
    best.map(|(_, id, z)| (id, z))
}

/// The colour a scope box's edges have in a 3D view, as a plan's: Visibility/Graphics' colour over it.
const SCOPE_BOX: Rgb = Rgb(112, 80, 160);

/// How a 3D view draws a scope box's edges: its colour, how many pixels wide (1 or 2), and its dash, pixels on and off
/// (empty: solid).
#[derive(Clone, Debug, PartialEq)]
pub struct BoxStyle {
    pub color: Rgb,
    pub wide: u8,
    pub dash: Vec<f64>,
}

/// Scope box `id`'s style in a view of `look`: dash-dot and fine, as a plan draws it, unless the view's Visibility/Graphics
/// gives its projection lines a colour, a weight or a pattern (the Scope Boxes category's, or the box's own).
pub(crate) fn box_style(look: &Look, id: Id) -> BoxStyle {
    let (weight, dash) = look.projection_line(id);
    let dash = match dash {
        Some(crate::graphics::Dash::Solid) => Vec::new(),
        Some(crate::graphics::Dash::Dashed) => vec![8.0, 4.0],
        Some(crate::graphics::Dash::Dotted) => vec![2.0, 4.0],
        None => vec![12.0, 3.0, 2.0, 3.0],
    };
    BoxStyle { color: look.edge(id, SCOPE_BOX), wide: if weight.is_some_and(|p| p.0 >= 4) { 2 } else { 1 }, dash }
}

/// The marks of each of `boxes` that `style` gives a style: its edges, dashed on screen as the style says, as much of each as
/// is in front of the eye and, with a section box `cut`, inside it. A box has no head: a mark's head is its first corner.
pub(crate) fn box_marks(
    boxes: &[(Id, Vec<[P3; 2]>)],
    cam: &Camera,
    cut: Option<(P3, P3)>,
    style: &dyn Fn(Id) -> Option<BoxStyle>,
) -> Vec<LevelMarks> {
    // Past this many dashes along an edge (one seen from very near), it is drawn whole.
    const MOST: f64 = 2000.0;
    let mut marks = Vec::new();
    for (id, edges) in boxes {
        let Some(s) = style(*id) else { continue };
        let mut lines = Vec::new();
        for [a, b] in edges {
            let Some([a, b]) = cut.map_or(Some([*a, *b]), |bx| within(*a, *b, bx)) else { continue };
            let Some([a, b]) = cam.in_front(a, b) else { continue };
            let (pa, pb) = (cam.project(a), cam.project(b));
            let long = (pb.0 - pa.0).hypot(pb.1 - pa.1);
            let period: f64 = s.dash.iter().sum();
            if s.dash.len() < 2 || !long.is_finite() || period <= 0.0 || long / period > MOST {
                lines.push(([a, b], s.wide));
                continue;
            }
            let at = |t: f64| add(a, mul(sub(b, a), (t / long).clamp(0.0, 1.0)));
            let (mut t, mut k) = (0.0, 0);
            while t < long {
                let step = s.dash[k % s.dash.len()];
                if k % 2 == 0 {
                    lines.push(([at(t), at(t + step)], s.wide));
                }
                t += step;
                k += 1;
            }
        }
        let first = edges.first().map_or([0.0; 3], |[a, _]| *a);
        marks.push(LevelMarks { id: *id, color: s.color, lines, head: [first; 4] });
    }
    marks
}

/// How many elements a thread makes the triangles of at a time.
const TRIS_AT_ONCE: usize = 256;

/// `f` of each item, in their order, on the render threads when there are enough to pay for it: the same list either way.
fn in_order<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    match (items.len() >= 1000).then(render_pool).flatten() {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| items.par_iter().map(&f).collect())
        }
        None => items.iter().map(f).collect(),
    }
}

/// What a section's scene is made of, as `render::SectionWork` holds it: the model's solids but the components', where each
/// element's are among them, and each element's farthest points ([`extremes`]).
pub(crate) type Work<'a> = (&'a PreparedSolids, &'a HashMap<Id, std::ops::Range<usize>>, &'a [(Id, Vec<P3>)], &'a [Option<[P3; 2]>]);

pub(crate) type SectionView<'a> = (&'a Camera, &'a Clip, Option<crate::component_geometry::SectionFine>);

/// Expand a component's section culling box by the possible reach of finer chords.
pub(crate) fn section_component_bounds(
    m: &Model,
    id: Id,
    bounds: Option<[P3; 2]>,
    fine: Option<crate::component_geometry::SectionFine>,
) -> Option<[P3; 2]> {
    match (fine, m.elements.get(id)) {
        // A cut may consume the default mesh's extrema or the entire mesh.
        (Some(_), Some(Element::Component(c))) if !c.void_cuts.is_empty() => None,
        (Some(_), Some(Element::Component(_))) => bounds.map(crate::family::fineness::finer_reach),
        _ => bounds,
    }
}

/// An element, the box round it (none where it isn't known) and where its solids are in the list (a component's are made
/// only when it shows).
type Boxed3 = (Id, Option<[P3; 2]>, std::ops::Range<usize>);

/// How [`Scene::section_tris`] makes an element's triangles.
type MakeTris<'a> = dyn Fn(&Boxed3, &mut crate::component_geometry::Components, &mut Vec<Tri>) + Sync + 'a;

/// What a section's picture before an edit was made of, and where the edit is: what [`Scene::section_tris`] makes the same
/// picture's scene from after it.
pub(crate) struct SectionAgain<'a> {
    /// The triangles of its scene, in the order of their elements.
    pub(crate) old: Vec<Tri>,
    /// The boxes of what the edit made again, before and after.
    pub(crate) regions: &'a [[P3; 2]],
    /// What the edit made again.
    pub(crate) made: &'a BTreeSet<Id>,
    /// Every element that may show where on the screen the edit is, and maybe more (what the edit made again among them).
    pub(crate) candidates: &'a BTreeSet<Id>,
}

impl SectionAgain<'_> {
    /// The scene's triangles: of each element that may show where on the screen the edit is (of `boxes`, its candidates), as
    /// the scene makes them; of every other, what the scene before held of it.
    fn tris(
        self,
        (m, fine): (&Model, Option<crate::component_geometry::SectionFine>),
        (boxes, screens): (&[Boxed3], &[Option<[f64; 6]>]),
        (w, h): (usize, usize),
        (clip, project): (&Clip, &Projector),
        make: &MakeTris<'_>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Vec<Tri>> {
        // Where on the screen the edit is: where it can't be told, everywhere.
        let everywhere = [f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY];
        let rects: Vec<[f64; 6]> = self.regions.iter().map(|r| Tiles::screen(project, r).unwrap_or(everywhere)).collect();
        let meets = |s: &[f64; 6], r: &[f64; 6]| s[0] <= r[1] + 1.0 && r[0] - 1.0 <= s[1] && s[2] <= r[3] + 1.0 && r[2] - 1.0 <= s[3];
        // Nothing drawn yet: where the picture, its crop, the line and the far clip let it show.
        let open = Tiles::of(vec![f32::NEG_INFINITY; w * h], w, h);
        let listed: Vec<(&Boxed3, &Option<[f64; 6]>)> = boxes.iter().zip(screens).collect();
        let fresh: Vec<bool> = in_order(&listed, |((id, ..), s)| {
            let there = self.made.contains(id) || s.as_ref().is_none_or(|s| rects.iter().any(|r| meets(s, r)));
            there && open.may_show_on(clip, s.as_ref())
        });
        if cancelled() {
            return None;
        }
        let made: Vec<&Boxed3> = boxes.iter().zip(&fresh).filter(|(_, f)| **f).map(|(b, _)| b).collect();
        let groups: Vec<&[&Boxed3]> = made.chunks(TRIS_AT_ONCE).collect();
        let made = in_order(&groups, |group| {
            let mut components = crate::component_geometry::Components::for_section(m, fine);
            let mut each = Vec::with_capacity(group.len());
            for b in group.iter().copied() {
                if cancelled() {
                    return None;
                }
                let mut tris = Vec::new();
                make(b, &mut components, &mut tris);
                each.push(tris);
            }
            Some(each)
        });
        let made = made.into_iter().collect::<Option<Vec<Vec<Vec<Tri>>>>>()?.into_iter().flatten();
        let ids: Vec<Id> = boxes.iter().zip(&fresh).filter(|(_, f)| **f).map(|((id, ..), _)| *id).collect();
        // What is left out of the triangles before: what the edit made again, and what is made again here; in order.
        let mut gone: Vec<Id> = self.made.iter().chain(&ids).copied().collect();
        gone.sort_unstable();
        let mut fresh = ids.into_iter().zip(made).peekable();
        let mut gone = gone.into_iter().peekable();
        let mut out = Vec::with_capacity(self.old.len());
        for t in self.old {
            // What is made again before it, in the order of the elements.
            while let Some((_, tris)) = fresh.next_if(|(id, _)| *id <= t.owner) {
                out.extend(tris);
            }
            while gone.next_if(|g| *g < t.owner).is_some() {}
            if gone.peek() != Some(&t.owner) {
                out.push(t);
            }
        }
        out.extend(fresh.flat_map(|(_, tris)| tris));
        (!cancelled()).then_some(out)
    }
}

/// One owner's triangles for a section, including components and runs resolved on demand.
fn section_object(
    m: &Model,
    id: Id,
    at: std::ops::Range<usize>,
    solids: &PreparedSolids,
    look: &Look,
    components: &mut crate::component_geometry::Components,
    tris: &mut Vec<Tri>,
) {
    section_object_capturing(m, id, at, solids, (look, None), components, tris);
}

/// Whether element `id` is a column round by its type, not by a profile of its own.
fn round_column(m: &Model, id: Id) -> bool {
    m.elements.get(id).is_some_and(|e| {
        matches!(e, Element::Column(_) | Element::StructuralColumn(_))
            && m.column_type(e).is_some_and(|t| t.round && t.profile.is_none() && t.segments.is_empty() && t.family.is_none())
    })
}

fn section_object_capturing(
    m: &Model,
    id: Id,
    at: std::ops::Range<usize>,
    solids: &PreparedSolids,
    (look, capture): (&Look, Option<&crate::render::ElevationCapture>),
    components: &mut crate::component_geometry::Components,
    tris: &mut Vec<Tri>,
) {
    let made: Vec<Solid> = match m.elements.get(id) {
        Some(Element::Component(c)) => component_solids(m, id, c, components.solids(c), capture.map(|capture| (look, capture))),
        Some(e) if at.is_empty() && e.run().is_some() => lazy_solids(m, id, e, components),
        other => {
            if let (Some(capture), Some(Element::Door(_) | Element::Window(_))) = (capture, other) {
                capture.opening(id, solids.in_range(at.clone()), look);
            }
            solids.painted(at).filter(|s| s.owner() == id && s.seen_in(look)).collect()
        }
    };
    for solid in made.into_iter().flat_map(|s| layered_omitting(m, s, Some(look.shafts_not_cutting()), look.phase())) {
        solid.tris(tris);
    }
}

/// The box round `points`, lowest corner and highest; none for no points.
pub(crate) fn bounds(points: impl Iterator<Item = P3>) -> Option<[P3; 2]> {
    points.fold(None, |b, p| {
        Some(match b {
            None => [p, p],
            Some([lo, hi]) => [std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))],
        })
    })
}

/// A picture's depth buffer as tiles of [`Tiles::SIDE`] px, each keeping its farthest depth: what an element must be nearer
/// than somewhere to show.
struct Tiles {
    far: Vec<f32>,
    depth: Vec<f32>,
    across: usize,
    w: usize,
    h: usize,
}

impl Tiles {
    const SIDE: usize = 8;
    /// The most pixels an element is tested over one by one.
    const PIXELS: usize = 1024;

    fn of(depth: Vec<f32>, w: usize, h: usize) -> Tiles {
        let across = w.div_ceil(Self::SIDE);
        let mut far = vec![f32::INFINITY; across * h.div_ceil(Self::SIDE)];
        for (k, d) in depth.iter().enumerate() {
            let t = (k / w) / Self::SIDE * across + (k % w) / Self::SIDE;
            if let Some(f) = far.get_mut(t) {
                *f = f.min(*d);
            }
        }
        Tiles { far, depth, across, w, h }
    }

    /// Box `b` through `project`: across, down and toward the camera, each lowest and highest; none where a corner isn't
    /// of finite numbers.
    fn screen(project: &Projector, b: &[P3; 2]) -> Option<[f64; 6]> {
        let corners = (0..8).map(|k| [b[k & 1][0], b[(k >> 1) & 1][1], b[(k >> 2) & 1][2]]).map(|p| project.at(p));
        let mut s = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
        for (x, y, z) in corners {
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                return None;
            }
            s = [s[0].min(x), s[1].max(x), s[2].min(y), s[3].max(y), s[4].min(z), s[5].max(z)];
        }
        Some(s)
    }

    /// The farthest depth of each tile again, after more was drawn into the depths.
    fn refresh(&mut self) {
        self.far.iter_mut().for_each(|f| *f = f32::INFINITY);
        for (k, d) in self.depth.iter().enumerate() {
            let t = (k / self.w) / Self::SIDE * self.across + (k % self.w) / Self::SIDE;
            if let Some(f) = self.far.get_mut(t) {
                *f = f.min(*d);
            }
        }
    }

    /// Whether what lies in a box, `s` on the screen ([`Tiles::screen`]; none, and it may), may win a pixel of a picture
    /// through `clip`: it lies in the picture, past the line and before the far clip, and somewhere nearer than the
    /// farthest depth of a tile it covers. Depths are toward the camera, a pixel kept where a surface is nearer than what it
    /// has; a margin covers the rounding of a triangle's depth from its corners' and of the depths kept as `f32`.
    fn may_show_on(&self, clip: &Clip, s: Option<&[f64; 6]>) -> bool {
        let Some(&[x0, x1, y0, y1, z0, z1]) = s else { return true };
        let slack = |z: f64| 1e-3 + 1e-6 * z.abs();
        // Outside the picture, or its crop; cut away before the line; past the far clip.
        let (w, h) = (self.w as f64, self.h as f64);
        if x1 < -1.0
            || y1 < -1.0
            || x0 > w + 1.0
            || y0 > h + 1.0
            || x1 < clip.x.0 - 1.0
            || x0 > clip.x.1 + 1.0
            || y1 < clip.y.0 - 1.0
            || y0 > clip.y.1 + 1.0
        {
            return false;
        }
        if z0 > clip.near + slack(z0) || clip.far.is_some_and(|f| z1 < clip.near - f - slack(z1)) {
            return false;
        }
        // The pixels whose middles it may cover (a pixel is drawn where its middle is in a triangle, to a hair): none, and it shows
        // nowhere.
        let first = |v: f64| (v - 0.5 - 1e-3).ceil().max(0.0);
        let last = |v: f64, n: usize| (v - 0.5 + 1e-3).floor().min(n as f64 - 1.0);
        let (px0, px1, py0, py1) = (first(x0), last(x1, self.w), first(y0), last(y1, self.h));
        if px0 > px1 || py0 > py1 {
            return false;
        }
        let (px0, px1, py0, py1) = (px0 as usize, px1 as usize, py0 as usize, py1 as usize);
        let nearer = |f: f32| z1 + slack(z1) >= f64::from(f);
        // By tile first: nearer than none of its tiles' farthest depths, it is behind everywhere.
        let (tx0, tx1, ty0, ty1) = (px0 / Self::SIDE, px1 / Self::SIDE, py0 / Self::SIDE, py1 / Self::SIDE);
        if !(ty0..=ty1).any(|ty| (tx0..=tx1).any(|tx| self.far.get(ty * self.across + tx).is_none_or(|f| nearer(*f)))) {
            return false;
        }
        // Small, then pixel by pixel: a tile it touches may hold what it is behind and, beside it, what it isn't.
        if (px1 - px0 + 1) * (py1 - py0 + 1) > Self::PIXELS {
            return true;
        }
        (py0..=py1).any(|y| (px0..=px1).any(|x| self.depth.get(y * self.w + x).is_none_or(|d| nearer(*d))))
    }
}

/// Each paintable element's rule for naming the faces of its triangles, of `owners`.
fn rules_of(m: &Model, owners: impl Iterator<Item = Id>) -> HashMap<Id, Rule> {
    let mut rules = HashMap::new();
    for id in owners {
        if rules.contains_key(&id) {
            continue;
        }
        let rule = match m.elements.get(id) {
            Some(Element::Wall(w)) => {
                // Curtain panels and mullions share repeated shapes: their caps are not wall ends. An imported shape's are its own.
                let caps = if crate::curtain::pattern(m, w).is_some() || crate::imported::live(m, id).is_some() {
                    WallCaps::None
                } else if !w.profile.is_empty() {
                    WallCaps::Profile { wall: Box::new(w.clone()), base: m.own_base(w) }
                } else {
                    WallCaps::Bounds(Box::new(walls::bounds(m, w)))
                };
                Some(Rule::Wall(Axis::of(w), caps))
            }
            Some(e @ (Element::Column(c) | Element::StructuralColumn(c))) => Some(match m.column_type(e) {
                Some(t) if t.profile.is_none() && t.segments.is_empty() && t.family.is_none() => {
                    Rule::Column { right: crate::model::heading(c.angle), round: t.round, ends: Box::new(walls::column_bounds(m, c)) }
                }
                _ => Rule::Whole,
            }),
            Some(e) if matches!(e.category(), "floor" | "hardscape" | "roof" | "ceiling") => Some(Rule::Slab),
            Some(e) if paint::faces(e.category()).contains(&"all") => Some(Rule::Whole),
            _ => None,
        };
        if let Some(r) = rule {
            rules.insert(id, r);
        }
    }
    rules
}

/// The scans the model's point clouds place.
fn scans_of(m: &Model) -> Vec<Scan> {
    m.rare("pointcloud")
        .iter()
        .filter_map(|id| {
            let Some(Element::PointCloud(pc)) = m.elements.get(*id).filter(|e| matches!(e, Element::PointCloud(pc) if pc.visible)) else {
                return None;
            };
            let cloud = m.clouds.get(&pc.cloud)?;
            let (points, colours, intensity) = (cloud.shared_points(), cloud.shared_colours(), cloud.shared_intensity());
            let (lo, hi) = m.cloud_box(*id)?;
            let corners = std::array::from_fn(|k| std::array::from_fn(|axis| if k >> axis & 1 == 0 { lo[axis] } else { hi[axis] }));
            let (sin, cos) = pc.angle.to_radians().sin_cos();
            let at = [pc.at.0, pc.at.1, m.elevation(pc.level) + pc.offset];
            Some(Scan {
                owner: *id,
                points,
                colours,
                intensity,
                at,
                turn: (cos, sin),
                corners,
                stretch: cloud.intensity_levels(),
                clearness: pc.transparency.min(100),
                sunk: 0.0,
            })
        })
        .collect()
}

/// The points of the model's indexed scans that a picture reads below the top the project holds ([`scan_detail`]).
#[derive(Default)]
pub struct Detail {
    scans: Vec<Scan>,
    /// The nodes it would draw that weren't read: a picture made from what's cached.
    pub missing: usize,
}

impl Detail {
    /// How many points it holds.
    pub fn points(&self) -> usize {
        self.scans.iter().map(|s| s.points.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.scans.is_empty()
    }

    /// Its points as `mesh`'s dots, of the elements the mesh draws, coloured as `look` colours them.
    pub fn dots(&self, mesh: &gpu::Mesh, look: &Look) -> Vec<gpu::Dot> {
        let plain = look.is_plain();
        let mut out = Vec::with_capacity(self.points());
        for scan in &self.scans {
            let Some(owner) = mesh.owners.iter().position(|o| o.id == scan.owner) else { continue };
            let paint = scan.paint(plain, look);
            for (i, p) in scan.points.iter().enumerate() {
                let at = scan.place(*p);
                let Rgb(r, g, b) = paint.colour(i, at);
                out.push(gpu::Dot { at, color: u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16, owner: owner as u32 + 1 });
            }
        }
        out
    }
}

/// The scans with an index open, and the nodes picked of them: which scan (by its place there) and which node.
type Chosen = (Vec<(Scan, Arc<crate::cloud::lod::Indexed>)>, Vec<(usize, usize)>);

/// The points of the model's indexed scans `cam` sees below the top the project holds, as `look` shows them: of each scan, the
/// nodes of its index whose points are more than [`crate::cloud::lod::SPREAD`] px apart in the picture's parent, ranked across
/// every scan by how big they are on the screen, no more than `most` points among them all. With `load`, a node not yet read is read; without, it's counted `missing`.
fn chosen(m: &Model, cam: &Camera, look: &Look, most: usize) -> Chosen {
    let plain = look.is_plain();
    let scans: Vec<(Scan, Arc<crate::cloud::lod::Indexed>, &crate::model::PointCloud)> = scans_of(m)
        .into_iter()
        .filter(|s| plain || look.shows(s.owner))
        .filter_map(|s| {
            let Some(Element::PointCloud(pc)) = m.elements.get(s.owner) else { return None };
            let ix = m.clouds.get(&pc.cloud)?.indexed()?.clone();
            Some((s, ix, pc))
        })
        .collect();
    if scans.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let k = cam.projector();
    let (w, h) = (f64::from(cam.width), f64::from(cam.height));
    let section = if plain { None } else { look.section_box() };
    // What each scan's node shows on the screen: none where the picture or the section box doesn't, else how many pixels a
    // millimetre takes at its nearest.
    let seens: Vec<Box<crate::cloud::lod::Seen<'_>>> = scans
        .iter()
        .map(|(_, _, pc)| {
            let place = m.cloud_place(pc);
            Box::new(move |lo: [f64; 3], hi: [f64; 3]| -> Option<f64> {
                let corners: [P3; 8] =
                    std::array::from_fn(|c| place(std::array::from_fn(|a| (if c >> a & 1 == 0 { lo[a] } else { hi[a] }) as f32)));
                if let Some((blo, bhi)) = section {
                    let (clo, chi) = corners.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, h), p| {
                        (std::array::from_fn(|a| l[a].min(p[a])), std::array::from_fn(|a| h[a].max(p[a])))
                    });
                    if (0..3).any(|a| chi[a] < blo[a] || clo[a] > bhi[a]) {
                        return None;
                    }
                }
                let nearest = corners.iter().map(|p| k.ahead(*p)).fold(f64::INFINITY, f64::min);
                let ahead = corners.iter().map(|p| k.ahead(*p)).fold(f64::NEG_INFINITY, f64::max);
                if ahead <= NEAR {
                    return None;
                }
                if nearest > NEAR {
                    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                    for p in &corners {
                        let (x, y, _) = k.at(*p);
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                    if x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
                        return None;
                    }
                }
                Some(k.px_per_mm(nearest.max(NEAR)))
            }) as Box<crate::cloud::lod::Seen<'_>>
        })
        .collect();
    // One budget for them all, the nodes taken by how big they are on the screen whichever scan they're of.
    let asked: Vec<(&crate::cloud::lod::Indexed, &crate::cloud::lod::Seen<'_>)> =
        scans.iter().zip(&seens).map(|((_, ix, _), seen)| (ix.as_ref(), seen.as_ref())).collect();
    let picked = crate::cloud::lod::select(&asked, most);
    drop(asked);
    drop(seens);
    (scans.into_iter().map(|(s, ix, _)| (s, ix)).collect(), picked)
}

pub fn scan_detail(m: &Model, cam: &Camera, look: &Look, most: usize, load: bool) -> Detail {
    let (scans, picked) = chosen(m, cam, look, most);
    let mut out = Detail::default();
    for (k, i) in picked {
        let Some((scan, ix)) = scans.get(k) else { continue };
        match if load { ix.fetch(i) } else { ix.cached(i) } {
            Some(p) => out.scans.push(Scan {
                points: Arc::clone(&p.points),
                colours: p.colours.clone(),
                intensity: p.intensity.clone(),
                ..scan.clone()
            }),
            None if !ix.settled(i) => out.missing += 1,
            None => {}
        }
    }
    out
}

/// A node of a scan's index a 3D picture wants ([`scan_wanted`]): the point cloud it's of, its index and its number there.
#[derive(Clone)]
pub struct Want {
    pub owner: Id,
    pub index: Arc<crate::cloud::lod::Indexed>,
    pub node: usize,
    scan: Scan,
}

impl Want {
    /// Which node it is, of all the indexes open: what a cache of them keys it by.
    pub fn key(&self) -> (u64, usize) {
        (self.index.uid(), self.node)
    }
}

/// The nodes of the model's indexed scans a picture from `cam` wants, most needed first, ranked across every scan as
/// [`scan_detail`] ranks them, no more than `most` points: what a view streams, reading what it hasn't on threads of its own and
/// drawing what it has. Nothing is read here.
pub fn scan_wanted(m: &Model, cam: &Camera, look: &Look, most: usize) -> Vec<Want> {
    let (scans, picked) = chosen(m, cam, look, most);
    picked
        .into_iter()
        .filter_map(|(k, node)| {
            let (scan, ix) = scans.get(k)?;
            Some(Want { owner: scan.owner, index: Arc::clone(ix), node, scan: scan.clone() })
        })
        .collect()
}

/// A node's points as a card draws them ([`node_dots`]): each a place within the node's box in the model, quantized to 16 bits
/// along each axis from `min` by `step` (mm, from the mesh's origin), and its colour as the view gives it. Six words of 16 bits a
/// point and a colour of 32: `words` holds `x | y << 16`, `z`, `colour` for each.
pub struct NodeDots {
    pub owner: Id,
    pub min: [f32; 3],
    pub step: [f32; 3],
    pub words: Vec<u32>,
    pub count: u32,
}

/// Node `want`'s points `points`, placed as its scan is and coloured as `look` colours them, for a card whose mesh is about
/// `origin`.
pub fn node_dots(look: &Look, origin: P3, want: &Want, points: &crate::cloud::lod::Points) -> NodeDots {
    let scan = Scan {
        points: Arc::clone(&points.points),
        colours: points.colours.clone(),
        intensity: points.intensity.clone(),
        ..want.scan.clone()
    };
    let paint = scan.paint(look.is_plain(), look);
    let placed: Vec<P3> = scan.points.iter().map(|p| scan.place(*p)).collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &placed {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let step: [f64; 3] = std::array::from_fn(|a| ((hi[a] - lo[a]) / 65535.0).max(1e-6));
    let mut words = Vec::with_capacity(placed.len() * 3);
    for (i, p) in placed.iter().enumerate() {
        let q: [u32; 3] = std::array::from_fn(|a| ((p[a] - lo[a]) / step[a]).round().clamp(0.0, 65535.0) as u32);
        let Rgb(r, g, b) = paint.colour(i, *p);
        words.extend([q[0] | q[1] << 16, q[2], u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16]);
    }
    NodeDots {
        owner: want.owner,
        min: std::array::from_fn(|a| (lo[a] - origin[a]) as f32),
        step: step.map(|v| v as f32),
        count: placed.len() as u32,
        words,
    }
}

impl Scene {
    /// How many triangles `look` shows: the number [`facets`](Self::facets) yields.
    pub(crate) fn shown(&self, look: &Look) -> usize {
        let plain = look.is_plain();
        self.tris.iter().filter(|t| (plain || t.seen_in(look)) && look.forms_show(t.vis, false)).count()
    }

    /// The triangles `look` shows, in the scene's order and as a picture shades them, for a file to hold: what the card's mesh
    /// is made of, less the textures and the edges.
    pub(crate) fn facets<'a>(&'a self, look: &'a Look) -> impl Iterator<Item = Facet> + 'a {
        let plain = look.is_plain();
        self.tris.iter().enumerate().filter(move |(_, t)| (plain || t.seen_in(look)) && look.forms_show(t.vis, false)).map(move |(i, t)| {
            let face = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
            let curve = self.smooth.get(i).and_then(Option::as_deref);
            // A curve's corners shade across their facets; one that comes out to nothing takes the triangle's own.
            let normals = std::array::from_fn(|k| {
                let n = curve.map_or(face, |n| unit(n[k]));
                if dot(n, n) > 0.5 { n } else { face }
            });
            Facet { owner: t.owner, corners: t.p, normals, color: t.surface(look), clearness: t.alpha(look).min(100) }
        })
    }

    /// A view of the whole model from `azimuth` and `elevation` (degrees), fitted into the picture.
    pub fn fit(&self, azimuth: f64, elevation: f64, width: u32, height: u32) -> Camera {
        self.fit_in(azimuth, elevation, width, height, &Look::default())
    }

    /// A view of what `look` shows of the model, fitted into the picture: built geometry and its levels,
    /// with scans included only when no built geometry is shown.
    pub fn fit_in(&self, azimuth: f64, elevation: f64, width: u32, height: u32, look: &Look) -> Camera {
        let cam = Camera { azimuth, elevation, scale: 1.0, target: [0.0; 3], width, height, lens: None, oblique: None };
        self.fit_from(cam, look)
    }

    /// What `look` shows of the model from the 3D view's usual side, filling a small square picture: no margin for a view's
    /// marks, and as near as a small thing needs.
    pub(crate) fn fill(&self, side: u32, look: &Look) -> Camera {
        let cam = Camera {
            azimuth: AZIMUTH,
            elevation: ELEVATION,
            scale: 1.0,
            target: [0.0; 3],
            width: side,
            height: side,
            lens: None,
            oblique: None,
        };
        let Some((target, w, h)) = extent(&cam, &self.fitting_points(look)) else { return cam };
        Camera { target, scale: (0.88 * f64::from(side) / w.max(h).max(1.0)).clamp(1e-6, 50.0), ..cam }
    }

    fn fitting_points(&self, look: &Look) -> Vec<P3> {
        let cut = look.section_box();
        let mut pts = Vec::new();
        let clipped_polygon = |mut poly: Vec<P3>, out: &mut Vec<P3>| {
            if let Some((lo, hi)) = cut {
                for axis in 0..3 {
                    clip_polygon(&mut poly, axis, lo[axis], true);
                    clip_polygon(&mut poly, axis, hi[axis], false);
                }
            }
            out.extend(poly.into_iter().filter(|p| p.iter().all(|v| v.is_finite())));
        };
        for t in self.tris.iter().filter(|t| t.seen_in(look)) {
            clipped_triangle(&t.p, cut, &mut |p| pts.push(p));
        }
        for (id, _, corners) in self.levels.iter().filter(|(id, ..)| look.shows(*id)) {
            let _ = id;
            clipped_polygon(corners.to_vec(), &mut pts);
        }
        let built = self.tris.iter().any(|t| look.shows(t.owner));
        if !built {
            for s in self.scans.iter().filter(|s| look.shows(s.owner)) {
                if let Some((lo, hi)) = cut {
                    for p in s.corners {
                        if (0..3).all(|i| p[i] >= lo[i] && p[i] <= hi[i]) {
                            pts.push(p);
                        }
                    }
                } else {
                    pts.extend(s.corners);
                }
            }
        }
        for s in self
            .strokes
            .iter()
            .filter(|s| look.shows(s.owner) && look.forms_show(s.vis, false) && look.line_edge(s.owner, s.sub, EDGE).is_some())
        {
            if let Some((lo, hi)) = cut {
                if let Some([a, b]) = within(s.ends[0], s.ends[1], (lo, hi)) {
                    pts.extend([a, b]);
                }
            } else {
                pts.extend(s.ends);
            }
        }
        pts
    }

    /// Fit what `look` shows into `cam`'s picture keeping its target and view direction: a parallel camera's stored target
    /// stays the centre of the picture while its scale takes in all the visible clipped geometry, [`MARGIN`] clear.
    pub fn fit_from_target(&self, cam: Camera, look: &Look) -> Camera {
        self.fit_from_target_with_points(cam, look, &[])
    }

    /// Keep the camera target while taking in the supplied annotation extents as well.
    pub fn fit_from_target_with_points(&self, cam: Camera, look: &Look, points: &[P3]) -> Camera {
        if cam.lens.is_some() {
            return self.fit_from_with_points(cam, look, points);
        }
        let (width, height) = (cam.width, cam.height);
        let (back, right, up) = cam.axes();
        let _ = back;
        let (mut max_x, mut max_y, mut any) = (0.0f64, 0.0f64, false);
        for p in self.fitting_points(look).into_iter().chain(points.iter().copied()) {
            let d = sub(p, cam.target);
            max_x = max_x.max(dot(d, right).abs());
            max_y = max_y.max(dot(d, up).abs());
            any = true;
        }
        let half = |px: u32| (f64::from(px) / 2.0 - MARGIN).max(1.0);
        let scale = if any && max_x > 1e-9 && max_y > 1e-9 {
            (half(width) / max_x).min(half(height) / max_y).clamp(1e-6, 50.0)
        } else {
            half(width).min(half(height)) / 10_000.0
        };
        Camera { scale, ..cam }
    }

    /// What `look` shows of the model, fitted into `cam`'s picture from where it looks and through its lens: in perspective,
    /// with the eye as far back as lets all of it in.
    pub fn fit_from(&self, cam: Camera, look: &Look) -> Camera {
        self.fit_from_with_points(cam, look, &[])
    }

    /// Fit the scene and the supplied annotation extents into the camera.
    pub fn fit_from_with_points(&self, cam: Camera, look: &Look, points: &[P3]) -> Camera {
        let oblique = cam.oblique.filter(|_| cam.lens.is_none());
        let fitted = self.fit_parallel(Camera { lens: None, oblique, ..cam }, look, points);
        let Some(lens) = cam.lens else { return fitted };
        let cam = Camera { lens: Some(lens), oblique: None, ..fitted };
        let Some(f) = cam.focal() else { return cam };
        // All of it within a ball round the target, and the ball within the narrower side of the picture.
        let reach = self
            .fitting_points(look)
            .into_iter()
            .chain(points.iter().copied())
            .map(|p| dot(sub(p, cam.target), sub(p, cam.target)).sqrt())
            .fold(0.0, f64::max);
        let half = (f64::from(cam.width.min(cam.height)) / 2.0 - MARGIN).max(1.0);
        let d = reach.max(1000.0) / (half / f).atan().sin().max(1e-9);
        Camera { scale: (f / d).clamp(1e-6, 50.0), ..cam }
    }

    fn fit_parallel(&self, cam: Camera, look: &Look, points: &[P3]) -> Camera {
        let (width, height) = (cam.width, cam.height);
        let mut cam = Camera { elevation: cam.elevation.clamp(-STEEPEST, STEEPEST), scale: 1.0, target: [0.0; 3], ..cam };
        let room = |px: u32| (f64::from(px) - 2.0 * MARGIN).max(1.0);
        let mut pts = self.fitting_points(look);
        pts.extend_from_slice(points);
        let Some((target, w, h)) = extent(&cam, &pts) else {
            cam.scale = room(width).min(room(height)) / 10_000.0;
            return cam;
        };
        cam.target = target;
        cam.scale = (room(width) / w.max(1000.0)).min(room(height) / h.max(1000.0)).clamp(1e-6, 50.0);
        // The levels' names take room at the scale that gives: fitted again with their heads.
        let heads: Vec<P3> = self.level_heads(&cam).into_iter().filter(|h| look.shows(h.level)).flat_map(|h| h.corners).collect();
        if !heads.is_empty() {
            pts.extend(heads);
            if let Some((target, w, h)) = extent(&cam, &pts) {
                cam.target = target;
                cam.scale = (room(width) / w.max(1000.0)).min(room(height) / h.max(1000.0)).clamp(1e-6, 50.0);
            }
        }
        cam
    }

    /// The box round what the scene holds of the elements `ids`, low corner and high; none when it holds nothing of them.
    pub fn extent_of(&self, ids: &[Id]) -> Option<(P3, P3)> {
        ids.iter().filter_map(|id| self.span(*id)).map(|s| s.bounds).fold(None, |b, [lo, hi]| match b {
            None => Some((lo, hi)),
            Some((a, c)) => Some((std::array::from_fn(|i| a[i].min(lo[i])), std::array::from_fn(|i| c[i].max(hi[i])))),
        })
    }

    /// What an orbit turns about while the elements `ids` are selected: the middle of their box, so what is selected stays
    /// where it is in the picture. None when the scene holds nothing of them, or when that middle isn't in the picture `cam`
    /// makes (off to a side, or behind the eye): turning about a point out of sight would swing the view away from what the
    /// hand is on, so the orbit then keeps to the point under the pointer.
    pub fn orbit_pivot(&self, cam: &Camera, ids: &[Id]) -> Option<P3> {
        let (lo, hi) = self.extent_of(ids)?;
        let middle: P3 = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
        let (x, y, near) = cam.project(middle);
        let seen = x.is_finite()
            && y.is_finite()
            && near.is_finite()
            && (0.0..=f64::from(cam.width)).contains(&x)
            && (0.0..=f64::from(cam.height)).contains(&y);
        seen.then_some(middle)
    }

    /// Each level's head as `cam` sees it: see [`LevelHead`].
    /// The elements a selection box between pixels `a` and `b` of the picture through `cam` picks, of those `look` shows: from
    /// the left (`crossing` false) those wholly inside it, from the right those it touches too. As Revit's, it goes by where
    /// the model is, not what's in front: what lies behind something else is boxed as well.
    pub fn in_box(&self, cam: &Camera, a: (f64, f64), b: (f64, f64), crossing: bool, look: &Look) -> Vec<Id> {
        self.boxed(cam, (a, b), crossing, look, self.spans.len() >= 4096)
    }

    /// [`in_box`](Self::in_box) between pixels `a` and `b`, on the render pool with `pooled`.
    fn boxed(&self, cam: &Camera, (a, b): ((f64, f64), (f64, f64)), crossing: bool, look: &Look, pooled: bool) -> Vec<Id> {
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        let inside = |q: P2| q.0 >= lo.0 && q.0 <= hi.0 && q.1 >= lo.1 && q.1 <= hi.1;
        let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
        // Whether triangle `t`, on screen, overlaps the box: a corner of either in the other, or an edge of each across.
        let touches = |t: &[P2; 3]| {
            t.iter().any(|q| inside(*q))
                || corners.iter().any(|c| geom::contains(t, *c))
                || geom::ring_edges(t).any(|(p, q)| {
                    geom::ring_edges(&corners).any(|(c, d)| {
                        geom::line_intersection(p, q, c, d).is_some_and(|x| {
                            let on = |a: P2, b: P2| geom::dist_to_segment(x, a, b) <= 1e-9 * a.dist(b).max(1.0);
                            on(p, q) && on(c, d)
                        })
                    })
                })
        };
        use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
        let project = cam.projector();
        let made;
        let spans = if self.spans.is_empty() {
            made = spans_of(self.tris.iter());
            &made
        } else {
            &self.spans
        };
        // An element whose box lies clear of the selection box is out of it, and one whose box lies inside it is in: only the
        // triangles of those on its edge are looked at, as a preview asks this each time the pointer moves. Of each: whether all of
        // it is inside, and whether any of it is.
        let taken = |span: &Span| -> Option<(Id, (bool, bool))> {
            if crate::link::is_linked(span.id) {
                return None;
            }
            let mut tris = span.at.clone().filter_map(|i| self.tris.get(i)).filter(|t| t.seen_in(look));
            if let Some([x0, x1, y0, y1, ..]) = Tiles::screen(&project, &span.bounds) {
                // Past the rounding of a corner's pixel from the box's.
                let past = 1e-3;
                if x1 < lo.0 - past || x0 > hi.0 + past || y1 < lo.1 - past || y0 > hi.1 + past {
                    // Another run of the same element may lie in the box: a window doesn't hold it for that.
                    return tris.next().map(|_| (span.id, (false, false)));
                }
                if x0 > lo.0 + past && x1 < hi.0 - past && y0 > lo.1 + past && y1 < hi.1 - past {
                    return tris.next().map(|_| (span.id, (true, true)));
                }
            }
            let mut e: Option<(bool, bool)> = None;
            for t in tris {
                let on = t.p.map(|p| {
                    let (x, y, _) = project.at(p);
                    P2(x, y)
                });
                if on.iter().any(|q| !(q.0.is_finite() && q.1.is_finite())) {
                    continue;
                }
                let any = if crossing { touches(&on) } else { on.iter().any(|q| inside(*q)) };
                let (all, some) = e.unwrap_or((true, false));
                let now = (all && on.iter().all(|q| inside(*q)), some || any);
                e = Some(now);
                // Decided: a crossing by one triangle it touches, a window by one it doesn't hold.
                if if crossing { now.1 } else { !now.0 } {
                    break;
                }
            }
            e.map(|e| (span.id, e))
        };
        let runs: Vec<(Id, (bool, bool))> = match pooled.then(render_pool).flatten() {
            Some(pool) => pool.install(|| spans.par_iter().filter_map(taken).collect()),
            None => spans.iter().filter_map(taken).collect(),
        };
        // An element whose triangles come in more than one run is what its runs are together.
        let mut seen: BTreeMap<Id, (bool, bool)> = BTreeMap::new();
        let mut add = |id: Id, (all, any): (bool, bool)| {
            let e = seen.entry(id).or_insert((true, false));
            *e = (e.0 && all, e.1 || any);
        };
        for (id, run) in runs {
            add(id, run);
        }
        // The lines drawn over the surfaces: a component's model lines, a ground's contours. What draws nothing else is boxed by
        // them, and what has surfaces too, by both.
        let mut lines: BTreeMap<Id, (bool, bool)> = BTreeMap::new();
        let cut = look.section_box();
        for st in &self.strokes {
            if crate::link::is_linked(st.owner)
                || !(look.shows(st.owner) && look.forms_show(st.vis, false))
                || look.line_edge(st.owner, st.sub, EDGE).is_none()
            {
                continue;
            }
            // As the pictures draw it (`wire_line`): what the section box cuts away, or lies behind the eye, is not there.
            let kept = cut.map_or(Some(st.ends), |bx| within(st.ends[0], st.ends[1], bx));
            let Some(ends) = kept.and_then(|[a, b]| project.line_in_front(a, b)) else { continue };
            let [p, q] = ends.map(|p| {
                let (x, y, _) = project.at(p);
                P2(x, y)
            });
            if !(p.is_finite() && q.is_finite()) {
                continue;
            }
            let e = lines.entry(st.owner).or_insert((true, false));
            *e = (e.0 && inside(p) && inside(q), e.1 || inside(p) || inside(q) || (crossing && touches(&[p, q, q])));
        }
        for (id, line) in lines {
            add(id, line);
        }
        // The levels, which are lines and a head over the picture rather than surfaces: by what of them is drawn, as Revit
        // boxes them, the far edges of each plane and its head.
        let shown = |id: Id| look.shows(id).then_some((Rgb(0, 0, 0), false));
        for marks in level_marks(&self.levels, cam, head_unit(&self.levels), &shown) {
            let head = marks.head.iter().copied();
            let ends = marks.lines.iter().filter(|(_, w)| *w == 2).flat_map(|([a, b], _)| [*a, *b]);
            let on: Vec<P2> = head
                .chain(ends)
                .map(|p| {
                    let (x, y, _) = cam.project(p);
                    P2(x, y)
                })
                .collect();
            if on.is_empty() || on.iter().any(|q| !(q.0.is_finite() && q.1.is_finite())) {
                continue;
            }
            let all = on.iter().all(|q| inside(*q));
            let any = on.iter().any(|q| inside(*q)) || (crossing && on.chunks(2).any(|s| s.len() == 2 && touches(&[s[0], s[1], s[1]])));
            seen.insert(marks.id, (all, any));
        }
        seen.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(id, _)| id).collect()
    }

    /// The triangle of what `look` shows nearest the camera at pixel `at`, and how near (as `project` says): none where
    /// nothing is, or only what the section box cuts away.
    fn hit(&self, cam: &Camera, at: (f64, f64), look: &Look) -> Option<(f64, usize)> {
        match self.hit_near(cam, at, look) {
            Some(hit) => hit,
            None => self.hit_among(cam, at, look, 0..self.tris.len()),
        }
    }

    /// [`hit`](Self::hit) among every triangle: the twin tests hold the hierarchy's to.
    #[cfg(test)]
    fn hit_every(&self, cam: &Camera, at: (f64, f64), look: &Look) -> Option<(f64, usize)> {
        self.hit_among(cam, at, look, 0..self.tris.len())
    }

    /// Owners intersected by the ray, nearest first and each listed once. Use the same
    /// surface test as a click, including view visibility and section box clipping.
    pub fn owners_at(&self, cam: &Camera, at: (f64, f64), look: &Look) -> Vec<Id> {
        let projection = cam.projector();
        let mut hits = Vec::new();
        self.for_each_triangle_near(&projection, at, |i| {
            if let Some(depth) = self.covers((cam, &projection), at, look, i) {
                hits.push((depth, i));
            }
        });
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut seen = HashSet::new();
        hits.into_iter().filter_map(|(_, i)| self.tris.get(i).map(|t| t.owner)).filter(|owner| seen.insert(*owner)).collect()
    }

    /// The nearest triangle at pixel `at` of `among`, in order, that `look` shows.
    fn hit_among(&self, cam: &Camera, at: (f64, f64), look: &Look, among: impl Iterator<Item = usize>) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        let k = cam.projector();
        for i in among {
            if let Some(z) = self.covers((cam, &k), at, look, i)
                && best.is_none_or(|(d, _)| z > d)
            {
                best = Some((z, i));
            }
        }
        best
    }

    /// How near the camera triangle `i` is at pixel `at`, where it covers it and `look` shows it there (none else): the test
    /// a pick makes of each triangle.
    fn covers(&self, (cam, k): (&Camera, &Projector), at: (f64, f64), look: &Look, i: usize) -> Option<f64> {
        self.depth_at(cam, &self.projected(k, look, i)?, at, look)
    }

    /// Triangle `i`'s corners as `k` projects them, where `look` shows it and it is no linked model's.
    fn projected(&self, k: &Projector, look: &Look, i: usize) -> Option<[(f64, f64, f64); 3]> {
        let t = self.tris.get(i).filter(|t| t.seen_in(look) && !crate::link::is_linked(t.owner))?;
        Some(t.p.map(|p| k.at(p)))
    }

    /// How near the camera the triangle whose corners project to `q` is at pixel `at`, where it covers it and `look` keeps
    /// what is there.
    fn depth_at(&self, cam: &Camera, q: &[(f64, f64, f64); 3], at: (f64, f64), look: &Look) -> Option<f64> {
        geom::depth_at(*q, at).filter(|z| kept(look, cam.at_depth(at, *z)))
    }

    /// The face of the model at pixel `at` through `cam`, of what `look` shows: where on it, which way it faces (toward the
    /// camera), whose it is, and its triangles: the element's triangles in that face, which two faces in one plane are two
    /// of. As a work plane is set on a surface.
    pub fn face_at(&self, cam: &Camera, at: (f64, f64), look: &Look) -> Option<Face> {
        let (z, i) = self.hit(cam, at, look)?;
        let t = self.tris.get(i)?;
        let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
        let (back, ..) = cam.axes();
        let normal = if dot(n, back) < 0.0 { mul(n, -1.0) } else { n };
        let plane = self.planes.get(i).copied();
        let tris = self.tris.iter().zip(&self.planes).filter(|(o, k)| o.owner == t.owner && Some(**k) == plane).map(|(o, _)| o.p).collect();
        Some(Face { at: cam.at_depth(at, z), normal, owner: t.owner, tris })
    }

    /// The corner of what `look` shows nearest pixel `at`, within `reach` pixels, that the camera sees (nothing nearer hides
    /// it): what a picked point snaps to, as a dimension's ends snap to corners in plan. A corner of a triangle in front at a
    /// pixel near it ([`seen_near`](Self::seen_near)), so what is behind the face in front is never weighed.
    pub fn corner_near(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &Look) -> Option<P3> {
        let seen = self.seen_near(cam, at, reach, look, false);
        self.corner_among(cam, at, reach, look, seen.into_iter(), false)
    }

    /// [`corner_near`](Self::corner_near) among every triangle: the twin tests hold the hierarchy's to.
    #[cfg(test)]
    fn corner_near_every(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &Look) -> Option<P3> {
        let seen = self.seen_near(cam, at, reach, look, true);
        self.corner_among(cam, at, reach, look, seen.into_iter(), true)
    }

    /// [`corner_near`](Self::corner_near) among the corners of `among`, in order; `every`, seen through every triangle.
    fn corner_among(
        &self,
        cam: &Camera,
        at: (f64, f64),
        reach: f64,
        look: &Look,
        among: impl Iterator<Item = usize>,
        every: bool,
    ) -> Option<P3> {
        let k = cam.projector();
        let mut near: Vec<(f64, P3)> = among
            .filter_map(|i| self.tris.get(i))
            .filter(|t| t.seen_in(look) && !crate::link::is_linked(t.owner))
            .flat_map(|t| t.p)
            .filter_map(|p| {
                let (x, y, _) = k.at(p);
                let d = ((x - at.0).powi(2) + (y - at.1).powi(2)).sqrt();
                (d <= reach).then_some((d, p))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.dedup_by(|a, b| sub(a.1, b.1).iter().all(|v| v.abs() < TOL));
        // Seen where what's in front at its pixel is it, or no nearer than it: to a millimetre, and a little more for
        // the pixel's slant across a face seen edge on.
        near.into_iter().take(16).map(|(_, p)| p).find(|p| {
            let (x, y, z) = k.at(*p);
            kept(look, *p) && self.unhidden((cam, &k), (x, y), look, z + 1.0 + 2.0 / cam.scale.max(1e-9), every)
        })
    }

    /// Whether nothing `look` shows at pixel `at` is nearer the camera than `limit`: what sees a corner or an edge's point.
    /// `every`, looked for among every triangle.
    fn unhidden(&self, (cam, k): (&Camera, &Projector), at: (f64, f64), look: &Look, limit: f64, every: bool) -> bool {
        if !every && let Some(hidden) = self.hidden_near((cam, k), at, look, limit) {
            return !hidden;
        }
        let hit = if every { self.hit_among(cam, at, look, 0..self.tris.len()) } else { self.hit(cam, at, look) };
        hit.is_none_or(|(d, _)| d <= limit)
    }

    /// The edge of what `look` shows that passes nearest pixel `at`, within `reach` pixels, where the camera sees it: its
    /// ends, and its point nearest the pixel. What a dimension in a 3D view picks to measure square to.
    /// A side of a triangle in front at a pixel near it, as for [`corner_near`](Self::corner_near).
    pub fn edge_near(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &Look) -> Option<([P3; 2], P3)> {
        let seen = self.seen_near(cam, at, reach, look, false);
        self.edge_among(cam, at, reach, look, &self.edges_seen(cam, at, reach, &seen, false), false)
    }

    /// [`edge_near`](Self::edge_near) among every edge: the twin tests hold the hierarchy's to.
    #[cfg(test)]
    fn edge_near_every(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &Look) -> Option<([P3; 2], P3)> {
        let seen = self.seen_near(cam, at, reach, look, true);
        self.edge_among(cam, at, reach, look, &self.edges_seen(cam, at, reach, &seen, true), true)
    }

    /// [`edge_near`](Self::edge_near) among the edges `among`, in order; `every`, seen through every triangle.
    fn edge_among(
        &self,
        cam: &Camera,
        at: (f64, f64),
        reach: f64,
        look: &Look,
        edges: &[(usize, [P3; 2])],
        every: bool,
    ) -> Option<([P3; 2], P3)> {
        self.edges_among(cam, at, reach, look, edges, every).next().map(|(_, e, p)| (e, p))
    }

    /// The edges of `among` within `reach` pixels of pixel `at` that the camera sees, nearest the pixel first: each with the
    /// triangle it is a side of, its ends, and its point nearest the pixel. What [`edge_near`](Self::edge_near) takes the first
    /// of; `every`, seen through every triangle.
    fn edges_among<'a>(
        &'a self,
        cam: &'a Camera,
        at: (f64, f64),
        reach: f64,
        look: &'a Look,
        edges: &[(usize, [P3; 2])],
        every: bool,
    ) -> impl Iterator<Item = (usize, [P3; 2], P3)> + use<'a> {
        let k = cam.projector();
        let mut near: Vec<(f64, usize, [P3; 2], P3)> = edges
            .iter()
            .filter(|(i, _)| self.tris.get(*i).is_some_and(|t| t.seen_in(look) && !crate::link::is_linked(t.owner)))
            .filter_map(|&(i, [a, b])| {
                let [a, b] = k.line_in_front(a, b)?;
                let ((ax, ay, _), (bx, by, _)) = (k.at(a), k.at(b));
                let (dx, dy) = (bx - ax, by - ay);
                let l = dx * dx + dy * dy;
                let t = if l > 0.0 { (((at.0 - ax) * dx + (at.1 - ay) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
                let d = (ax + dx * t - at.0).hypot(ay + dy * t - at.1);
                (d.is_finite() && d <= reach).then(|| (d, i, [a, b], add(a, mul(sub(b, a), t))))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Seen where its point is: nothing nearer the camera there, as a corner is seen.
        near.into_iter().take(16).map(|(_, i, e, p)| (i, e, p)).filter(move |(_, _, p)| {
            let (x, y, z) = k.at(*p);
            kept(look, *p) && self.unhidden((cam, &k), (x, y), look, z + 1.0 + 2.0 / cam.scale.max(1e-9), every)
        })
    }

    pub fn level_heads(&self, cam: &Camera) -> Vec<LevelHead> {
        heads(&self.levels, cam, head_unit(&self.levels))
    }

    /// The picture `cam` takes. Elements in `tints` show halfway to their tint, and their edges in it.
    pub fn render(&self, cam: &Camera, tints: &[(Id, Rgb)]) -> Image {
        self.render_in(cam, tints, &Look::default())
    }

    /// The picture `cam` takes of what `look` shows, in the colours it gives.
    pub fn render_in(&self, cam: &Camera, tints: &[(Id, Rgb)], look: &Look) -> Image {
        self.picture(cam, None, tints, look)
    }

    /// The picture `cam` takes of what `look` shows, at `scale` of the view's pixels. A [`PictureScale::Half`] picture is
    /// stretched over the view: its own pixels are half the view's on each axis, while its view coordinates stay the view's.
    pub fn render_in_scaled(&self, cam: &Camera, tints: &[(Id, Rgb)], look: &Look, scale: PictureScale) -> Image {
        self.picture_cancellable_scaled(cam, None, tints, look, scale, &|| false)
    }

    /// [`Scene::render_in_scaled`], with the points `detail` read of the scans' indexes drawn as theirs.
    pub fn render_detailed_scaled(&self, cam: &Camera, tints: &[(Id, Rgb)], look: &Look, detail: &Detail, scale: PictureScale) -> Image {
        let mut image = self.render_detailed(&scale.camera(cam), tints, look, detail);
        (image.view_width, image.view_height) = (cam.width.max(1), cam.height.max(1));
        image
    }

    /// What the scene holds and nothing else, no level drawn, filling a picture of `width` by `height` px seen from
    /// `azimuth` and `elevation`: a family's preview.
    pub(crate) fn alone(mut self, azimuth: f64, elevation: f64, width: u32, height: u32) -> Image {
        self.levels.clear();
        let look = Look::default();
        // Fitted at a size its margin is a small part of, then brought to the picture's.
        const K: u32 = 8;
        let cam = self.fit_in(azimuth, elevation, width * K, height * K, &look);
        // Fitted again about its middle: a view of a model takes in a metre at the least, and a clock is less.
        let cam = self.fit_from_target(cam, &look);
        let cam = Camera { scale: cam.scale / f64::from(K), width, height, ..cam };
        self.render_in(&cam, &[], &look)
    }

    /// A section's or an elevation's picture: what `clip` keeps, in hidden line (faces the paper's
    /// colour, edges dark), for the cut to be drawn over.
    pub fn cut(&self, cam: &Camera, clip: &Clip, tints: &[(Id, Rgb)]) -> Image {
        self.cut_in(cam, clip, tints, &Look::default())
    }

    /// The lines the elements draw over their solids ([`Stroke`]) taken out, for [`Scene::stroke_runs`] to draw as lines.
    pub(crate) fn take_strokes(&mut self) -> Vec<Stroke> {
        std::mem::take(&mut self.strokes)
    }

    /// Trace the surfaces that show in `window` (columns from and to, rows from and to) of this cut's picture `image`, made
    /// without strokes, and leave only paper and the scans' points in its background. The pixels say which edges show, and the
    /// surfaces themselves where they lie (`projected_lines.rs`): each path's points, in the window's pixels.
    pub(crate) fn trace_cut(
        &self,
        (cam, clip): (&Camera, &Clip),
        image: &mut Image,
        [x0, x1, y0, y1]: [u32; 4],
    ) -> Result<Vec<projected_lines::Line<Option<ProjectedKey>>>, TraceError> {
        use projected_edges::Sample;
        let first_scan = self.tris.len();
        let scan = |t: u32| t != u32::MAX && t as usize >= first_scan;
        let (x1, y1) = (x1.min(image.width), y1.min(image.height));
        let (wide, across) = (x1.saturating_sub(x0), image.width as usize);
        let at = |k: usize| (k / (wide.max(1) as usize) + y0 as usize) * across + k % (wide.max(1) as usize) + x0 as usize;
        let paths = projected_edges::trace(
            (wide, y1.saturating_sub(y0)),
            |k| {
                let k = at(k);
                match image.hit.get(k).copied().unwrap_or(u32::MAX) {
                    u32::MAX => Sample::Empty,
                    t if scan(t) => Sample::Scan,
                    triangle => match (self.planes.get(triangle as usize), image.depth.get(k)) {
                        (Some(plane), Some(depth)) => Sample::Surface { plane: *plane, triangle, depth: f64::from(*depth) },
                        _ => Sample::Empty,
                    },
                }
            },
            |t| self.tris.get(t as usize).map(|t| t.projected_key()),
        )?;
        for (pixel, &hit) in image.rgba.as_chunks_mut::<4>().0.iter_mut().zip(image.hit.iter()) {
            if !scan(hit) {
                pixel.copy_from_slice(&[PAPER.0, PAPER.1, PAPER.2, 255]);
            }
        }
        Ok(projected_lines::placed(self, (cam, projected_lines::Ends::Clip(clip)), (x0, y0), paths, 1.0))
    }

    /// The stretches of `stroke` that show in a cut's picture `image` through `cam` and `clip`, in its pixels: what the picture
    /// draws of it as pixels ([`Scene::picture_with`]).
    pub(crate) fn stroke_runs(stroke: &Stroke, (cam, clip): (&Camera, &Clip), look: &Look, image: &Image) -> Vec<[(f32, f32); 2]> {
        if !(look.shows(stroke.owner) && look.forms_show(stroke.vis, false)) {
            return Vec::new();
        }
        projected_stroke(cam, None, Some(clip), stroke.ends).map_or_else(Vec::new, |ends| Scene::runs(ends, cam, image))
    }

    /// The stretches of the line from `a` to `b` (each a pixel and its nearness) that nothing in `image`, taken through `cam`,
    /// hides, in its pixels.
    fn runs((a, b): (Px, Px), cam: &Camera, image: &Image) -> Vec<[(f32, f32); 2]> {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil();
        if !steps.is_finite() || steps > 4.0 * f64::from(MAX_SIDE) {
            return Vec::new();
        }
        let steps = steps.max(1.0) as u32;
        let along = |i: u32| {
            let t = f64::from(i) / f64::from(steps);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
        };
        let (w, h) = (f64::from(image.width), f64::from(image.height));
        let shows = |i: u32| {
            let (x, y, z) = along(i);
            // A point on the picture's far edge is its last pixel's.
            let (px, py) = (x.floor().min(w - 1.0), y.floor().min(h - 1.0));
            px >= 0.0
                && py >= 0.0
                && image.depth.get(py as usize * image.width as usize + px as usize).is_some_and(|d| f64::from(*d) <= z + cam.slack(1.5, z))
        };
        let point = |i: u32| {
            let (x, y, _) = along(i);
            (x as f32, y as f32)
        };
        let (mut runs, mut from) = (Vec::new(), None);
        for i in 0..=steps {
            match (shows(i), from) {
                (true, None) => from = Some(i),
                (false, Some(f)) => {
                    // One pixel alone is where it grazes what hides it.
                    if i > f + 1 {
                        runs.push([point(f), point(i - 1)]);
                    }
                    from = None;
                }
                _ => {}
            }
        }
        if let Some(f) = from.filter(|f| *f < steps) {
            runs.push([point(f), point(steps)]);
        }
        runs
    }

    /// A section's or an elevation's picture of what `look` shows.
    pub fn cut_in(&self, cam: &Camera, clip: &Clip, tints: &[(Id, Rgb)], look: &Look) -> Image {
        self.picture(cam, Some(clip), tints, look)
    }

    /// [`Scene::cut_in`], with the points `detail` read of the scans' indexes drawn as theirs.
    pub fn cut_detailed(&self, cam: &Camera, clip: &Clip, tints: &[(Id, Rgb)], look: &Look, detail: &Detail) -> Image {
        self.picture_with(cam, Some(clip), tints, look, &|| false, &detail.scans)
    }

    /// [`Scene::cut_detailed`], stopping with an empty picture once `cancelled`.
    pub(crate) fn cut_detailed_cancellable(
        &self,
        (cam, clip): (&Camera, &Clip),
        tints: &[(Id, Rgb)],
        look: &Look,
        cancelled: &(dyn Fn() -> bool + Sync),
        detail: &Detail,
    ) -> Image {
        self.picture_with(cam, Some(clip), tints, look, cancelled, &detail.scans)
    }

    /// The triangles `keep` takes, drawn into `into`'s depths and hits: the nearest at each pixel of a
    /// `size` picture through `cam`; with `front`, only where they are nearer than its depths. Where
    /// `lights` says how lit a triangle's corners are (a curve's), its pixels take the blend of the three.
    fn raster(
        &self,
        (cam, clip, cut): (&Camera, Option<&Clip>, Option<&Boxed>),
        (w, h): (usize, usize),
        keep: impl Fn(&Tri) -> bool,
        front: Option<&[f32]>,
        lights: &dyn Fn(usize) -> Option<[f64; 3]>,
        (depth, hit, lit): (&mut [f32], &mut [u32], &mut [f32]),
    ) {
        self.raster_cancellable((cam, clip, cut), (w, h), keep, front, lights, (depth, hit, lit), &|| false);
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_cancellable(
        &self,
        (cam, clip, cut): (&Camera, Option<&Clip>, Option<&Boxed>),
        (w, h): (usize, usize),
        keep: impl Fn(&Tri) -> bool,
        front: Option<&[f32]>,
        lights: &dyn Fn(usize) -> Option<[f64; 3]>,
        (depth, hit, lit): (&mut [f32], &mut [u32], &mut [f32]),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) {
        // Project once, then bin in stable triangle order. Each job owns disjoint rows:
        // no locks, atomic depth writes, duplicate framebuffers, or depth-tie races.
        const ROWS: usize = RASTER_ROWS;
        let project = cam.projector();
        // A batch of triangles at a time, in their order, so what is projected is never all a big scene's: a pixel keeps the
        // first of those as near, and the batches come in order, so the picture is the one a single batch makes.
        const BATCH: usize = 1 << 20;
        let mut tris: Vec<Projected> = Vec::new();
        let mut bins: Vec<Vec<usize>> = vec![Vec::new(); h.div_ceil(ROWS)];
        let mut all = self.tris.iter().enumerate();
        let mut more = true;
        while more {
            tris.clear();
            bins.iter_mut().for_each(Vec::clear);
            more = false;
            for (i, t) in all.by_ref() {
                if i % 256 == 0 && cancelled() {
                    return;
                }
                if !keep(&t) || cut.is_some_and(|k| k.misses(&t)) {
                    continue;
                }
                // In perspective, what is in front of the eye: a triangle, or the one or two its near part makes.
                let (parts, count) = project.in_front(&t.p);
                let lit = lights(i);
                for part in parts.iter().take(count) {
                    let [a, b, c] = weighed(&t.p, part).map(|p| project.at(p));
                    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
                    if area.is_nan() || area.abs() <= 1e-12 {
                        continue;
                    }
                    let (x0, x1) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
                    let (y0, y1) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
                    if !(x1 >= 0.0 && x0 < w as f64 && y1 >= 0.0 && y0 < h as f64) {
                        continue;
                    }
                    let x = (x0.max(0.0) as usize, x1.min(w as f64 - 1.0) as usize);
                    let y = (y0.max(0.0) as usize, y1.min(h as f64 - 1.0) as usize);
                    let corners = lit.map(|l| part.map(|w| w[0] * l[0] + w[1] * l[1] + w[2] * l[2]));
                    let n = tris.len();
                    tris.push(Projected { id: i as u32, p: [a, b, c], area, x, y, corners });
                    for bin in bins.iter_mut().take(y.1 / ROWS + 1).skip(y.0 / ROWS) {
                        bin.push(n);
                    }
                }
                if tris.len() >= BATCH {
                    more = true;
                    break;
                }
            }
            if cancelled() {
                return;
            }
            self.raster_batch(&tris, &bins, (clip, cut), (w, h), front, (&mut *depth, &mut *hit, &mut *lit), cancelled);
        }
    }

    /// The triangles of a batch [`Scene::raster_cancellable`] projected and binned, drawn into the picture.
    #[allow(clippy::too_many_arguments)]
    fn raster_batch(
        &self,
        tris: &[Projected],
        bins: &[Vec<usize>],
        (clip, cut): (Option<&Clip>, Option<&Boxed>),
        (w, h): (usize, usize),
        front: Option<&[f32]>,
        (depth, hit, lit): (&mut [f32], &mut [u32], &mut [f32]),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) {
        const ROWS: usize = RASTER_ROWS;
        let stripe = |band: usize, (depth, hit, lit): (&mut [f32], &mut [u32], &mut [f32])| {
            let first = band * ROWS;
            let end = (first + ROWS).min(h);
            for &i in &bins[band] {
                if cancelled() {
                    return;
                }
                let t = &tris[i];
                let [a, b, c] = t.p;
                for py in t.y.0.max(first)..=t.y.1.min(end - 1) {
                    for px in t.x.0..=t.x.1 {
                        let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
                        let wa = ((b.0 - x) * (c.1 - y) - (b.1 - y) * (c.0 - x)) / t.area;
                        let wb = ((c.0 - x) * (a.1 - y) - (c.1 - y) * (a.0 - x)) / t.area;
                        let wc = 1.0 - wa - wb;
                        if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 {
                            continue;
                        }
                        let z = wa * a.2 + wb * b.2 + wc * c.2;
                        if clip.is_some_and(|k| {
                            z > k.near || k.far.is_some_and(|f| z < k.near - f) || x < k.x.0 || x > k.x.1 || y < k.y.0 || y > k.y.1
                        }) || cut.is_some_and(|k| !k.keeps(x, y, z))
                        {
                            continue;
                        }
                        let z = z as f32;
                        let global = py * w + px;
                        if front.is_some_and(|f| f.get(global).is_some_and(|d| z <= *d)) {
                            continue;
                        }
                        let k = (py - first) * w + px;
                        if let (Some(d), Some(s)) = (depth.get_mut(k), hit.get_mut(k))
                            && z > *d
                        {
                            (*d, *s) = (z, t.id);
                            if let (Some([ka, kb, kc]), Some(slot)) = (t.corners, lit.get_mut(k)) {
                                *slot = (wa * ka + wb * kb + wc * kc) as f32;
                            }
                        }
                    }
                }
            }
        };
        // A persistent bounded pool; keep CPU capacity for input, autosave and the OS.
        // If threads cannot be created (including restricted targets), render sequentially.
        let pool = (w * h >= POOL_PIXELS && tris.len() >= 32 && h > ROWS).then(render_pool).flatten();
        let size = w * ROWS;
        if let Some(pool) = pool {
            use rayon::prelude::*;
            pool.install(|| {
                depth
                    .par_chunks_mut(size)
                    .zip(hit.par_chunks_mut(size))
                    .zip(lit.par_chunks_mut(size))
                    .enumerate()
                    .for_each(|(i, ((d, h), l))| stripe(i, (d, h, l)))
            });
        } else {
            for (i, ((d, h), l)) in depth.chunks_mut(size).zip(hit.chunks_mut(size)).zip(lit.chunks_mut(size)).enumerate() {
                stripe(i, (d, h, l));
            }
        }
    }

    #[cfg(test)]
    fn raster_reference(
        &self,
        (cam, clip, cut): (&Camera, Option<&Clip>, Option<&Boxed>),
        (w, h): (usize, usize),
        keep: impl Fn(&Tri) -> bool,
        front: Option<&[f32]>,
        lights: &dyn Fn(usize) -> Option<[f64; 3]>,
        (depth, hit, lit): (&mut [f32], &mut [u32], &mut [f32]),
    ) {
        for (i, t) in self.tris.iter().enumerate() {
            if !keep(&t) || cut.is_some_and(|k| k.misses(&t)) {
                continue;
            }
            let [a, b, c] = t.p.map(|p| cam.project(p));
            let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            // Edge-on (or not a number): nothing to fill.
            if area.is_nan() || area.abs() <= 1e-12 {
                continue;
            }
            let (x0, x1) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
            let (y0, y1) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
            if !(x1 >= 0.0 && x0 < w as f64 && y1 >= 0.0 && y0 < h as f64) {
                continue;
            }
            let corners = lights(i);
            for py in y0.max(0.0) as usize..=y1.min(h as f64 - 1.0) as usize {
                for px in x0.max(0.0) as usize..=x1.min(w as f64 - 1.0) as usize {
                    let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
                    // Barycentric weights; a hair's tolerance so neighbours leave no gap between them.
                    let wa = ((b.0 - x) * (c.1 - y) - (b.1 - y) * (c.0 - x)) / area;
                    let wb = ((c.0 - x) * (a.1 - y) - (c.1 - y) * (a.0 - x)) / area;
                    let wc = 1.0 - wa - wb;
                    if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 {
                        continue;
                    }
                    let z = wa * a.2 + wb * b.2 + wc * c.2;
                    if clip.is_some_and(|k| {
                        z > k.near || k.far.is_some_and(|f| z < k.near - f) || x < k.x.0 || x > k.x.1 || y < k.y.0 || y > k.y.1
                    }) || cut.is_some_and(|k| !k.keeps(x, y, z))
                    {
                        continue;
                    }
                    let z = z as f32;
                    let k = py * w + px;
                    if front.is_some_and(|f| f.get(k).is_some_and(|d| z <= *d)) {
                        continue;
                    }
                    if let (Some(d), Some(s)) = (depth.get_mut(k), hit.get_mut(k))
                        && z > *d
                    {
                        (*d, *s) = (z, i as u32);
                        if let (Some([ka, kb, kc]), Some(slot)) = (corners, lit.get_mut(k)) {
                            *slot = (wa * ka + wb * kb + wc * kc) as f32;
                        }
                    }
                }
            }
        }
    }

    /// The edges of the model's surfaces: where two meet at an angle (not one face, nor one curve, nor one plane) and where one
    /// ends, each as the triangle it is an edge of and its ends, in the order of their triangles.
    fn edges(&self) -> &[(usize, [P3; 2])] {
        self.edges_cancellable(&|| false).unwrap_or_default()
    }

    /// [`edges`](Self::edges), abandoned for a superseded view: none then, and nothing kept, so the next to ask finds them.
    pub(crate) fn edges_cancellable(&self, cancelled: &dyn Fn() -> bool) -> Option<&[(usize, [P3; 2])]> {
        if let Some(edges) = self.edges.get() {
            return Some(edges);
        }
        if cancelled() {
            return None;
        }
        // Each triangle's sides by their corners to a micron, as `facets` names them, sorted: a side's triangles lie together, in
        // the triangles' order. A list and not a map, which on a large model is most of a wireframe's wait and many times the room.
        let corner = |t: &Tri, k: usize| t.p.get(k % 3).copied().unwrap_or_default();
        let q = |p: P3| p.map(|x| (x * 1e3).round() as i64);
        let mut sides: Vec<([i64; 3], [i64; 3], usize)> = Vec::with_capacity(self.tris.len().saturating_mul(3));
        for (i, t) in self.tris.iter().enumerate() {
            if i % 8192 == 0 && cancelled() {
                return None;
            }
            for k in 0..3 {
                let (qa, qb) = (q(corner(&t, k)), q(corner(&t, k + 1)));
                if qa != qb {
                    sides.push((qa.min(qb), qa.max(qb), i * 3 + k));
                }
            }
        }
        if cancelled() {
            return None;
        }
        let pool = (sides.len() >= 1 << 16).then(render_pool).flatten();
        match pool {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| sides.par_sort_unstable());
            }
            None => sides.sort_unstable(),
        }
        if cancelled() {
            return None;
        }
        let plane = |side: usize| self.planes.get(side / 3).copied();
        let mut edges: Vec<(usize, [P3; 2])> = sides
            .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
            .filter(|on| !matches!(on, [x, y] if plane(x.2) == plane(y.2) && !plane(x.2).is_some_and(|k| is_soft(k as usize))))
            .filter_map(|on| {
                let (i, k) = (on.first()?.2 / 3, on.first()?.2 % 3);
                let t = self.tris.get(i)?;
                Some((i, [corner(&t, k), corner(&t, k + 1)]))
            })
            .collect();
        drop(sides);
        if cancelled() {
            return None;
        }
        let order =
            |x: &(usize, [P3; 2]), y: &(usize, [P3; 2])| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
        match pool {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| edges.par_sort_by(order));
            }
            None => edges.sort_by(order),
        }
        Some(self.edges.get_or_init(|| edges))
    }

    /// The picture `cam` takes in wireframe: paper, and every edge of what `look` shows, in the colour it gives them (a
    /// tinted element's in its tint, over the rest). A pixel within two of a line picks the element the line is of.
    fn wireframe(&self, cam: &Camera, tints: &[(Id, Rgb)], look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Image {
        let (w, h) = (cam.width.clamp(1, MAX_SIDE) as usize, cam.height.clamp(1, MAX_SIDE) as usize);
        let tints: BTreeMap<Id, Rgb> = tints.iter().copied().collect();
        // Each line as it is drawn, in the order the edges come: its element, its colour and its ends in the picture.
        let mut strokes: Vec<(u32, Rgb, P2, P2)> = Vec::new();
        for tinted in [false, true] {
            for (n, &(i, [a, b])) in self.edges().iter().enumerate() {
                if n % 4096 == 0 && cancelled() {
                    return Image::empty();
                }
                let Some(t) = self.tris.get(i).filter(|t| t.seen_in(look) && tints.contains_key(&t.owner) == tinted) else {
                    continue;
                };
                let color = tints.get(&t.owner).copied().unwrap_or_else(|| t.edge(look, true));
                if let Some((p, q)) = wire_line(cam, look.section_box(), [a, b], (w, h)) {
                    strokes.push((i as u32, color, p, q));
                }
            }
        }
        let mut rgba = vec![255u8; w * h * 4];
        let mut hit = vec![u32::MAX; w * h];
        // Each band draws every line in order and keeps only its own rows: no two bands share a pixel, and the order within a
        // band is the serial one.
        const ROWS: usize = 32;
        let band = |first: usize, rgba: &mut [u8], hit: &mut [u32]| {
            let end = (first + ROWS).min(h);
            for &(i, Rgb(r, g, bl), p, q) in &strokes {
                for (x, y) in wire_pixels(p, q) {
                    for (dx, dy) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))) {
                        let (px, py) = (x + dx, y + dy);
                        if (0..w as i64).contains(&px) && py >= first as i64 && py < end as i64 {
                            let at = (py as usize - first) * w + px as usize;
                            if let Some(slot) = hit.get_mut(at) {
                                *slot = i;
                            }
                            if (dx, dy) == (0, 0)
                                && let Some(px) = rgba.get_mut(4 * at..4 * at + 3)
                            {
                                px.copy_from_slice(&[r, g, bl]);
                            }
                        }
                    }
                }
            }
        };
        let size = w * ROWS;
        if let Some(pool) = (w * h >= POOL_PIXELS && !strokes.is_empty() && h > ROWS).then(render_pool).flatten() {
            use rayon::prelude::*;
            pool.install(|| {
                rgba.par_chunks_mut(4 * size).zip(hit.par_chunks_mut(size)).enumerate().for_each(|(i, (r, h))| {
                    if !cancelled() {
                        band(i * ROWS, r, h);
                    }
                })
            });
        } else {
            for (i, (r, h)) in rgba.chunks_mut(4 * size).zip(hit.chunks_mut(size)).enumerate() {
                band(i * ROWS, r, h);
            }
        }
        if cancelled() {
            return Image::empty();
        }
        // The components' model lines (FE-15) as the edges are, each picking its component within two pixels, after the
        // edges (the selected last), as the card's mesh picks them (`Mesh::pick_wire`).
        let mut owners: Vec<Id> = self.tris.iter().map(|t| t.owner).collect();
        for tinted in [false, true] {
            for st in self.strokes.iter().filter(|st| tints.contains_key(&st.owner) == tinted) {
                if !(look.shows(st.owner) && look.forms_show(st.vis, false)) {
                    continue;
                }
                let Some(base) = look.line_edge(st.owner, st.sub, st.color) else { continue };
                let Rgb(r, g, bl) = tints.get(&st.owner).copied().unwrap_or(base);
                let Some((p, q)) = wire_line(cam, look.section_box(), st.ends, (w, h)) else { continue };
                let slot = owners.len() as u32;
                owners.push(st.owner);
                for (x, y) in wire_pixels(p, q) {
                    for (dx, dy) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))) {
                        let (px, py) = (x + dx, y + dy);
                        if (0..w as i64).contains(&px) && (0..h as i64).contains(&py) {
                            let at = py as usize * w + px as usize;
                            if let Some(t) = hit.get_mut(at) {
                                *t = slot;
                            }
                            if (dx, dy) == (0, 0)
                                && let Some(px) = rgba.get_mut(4 * at..4 * at + 3)
                            {
                                px.copy_from_slice(&[r, g, bl]);
                            }
                        }
                    }
                }
            }
        }
        Image {
            width: w as u32,
            height: h as u32,
            view_width: w as u32,
            view_height: h as u32,
            rgba,
            hit: Arc::new(hit),
            depth: Arc::new(Vec::new()),
            owners: Arc::new(owners),
            faces: Arc::clone(&self.faces),
            section_paint: None,
            surfaces: None,
            cast: None,
        }
    }

    /// The points of the scans `keep` takes that `clip` keeps, drawn into `depth` and `hit` as dots [`DOT`] wide where they are
    /// nearer than what is there, no more than [`DRAWN`] of them (and all of `more`, what was read of their indexes); each
    /// pixel's colour, which is none where no scan is kept.
    fn dots(
        &self,
        (cam, clip, cut): (&Camera, Option<&Clip>, Option<&Boxed>),
        (w, h): (usize, usize),
        keep: impl Fn(&Scan) -> bool,
        (plain, look, more): (bool, &Look, &[Scan]),
        (depth, hit): (&mut [f32], &mut [u32]),
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Rgb> {
        let kept: Vec<(usize, &Scan)> = self.scans.iter().enumerate().filter(|(_, s)| keep(s)).collect();
        if kept.is_empty() {
            return Vec::new();
        }
        let mut dots = vec![PAPER; w * h];
        let step = every(kept.iter().map(|(_, s)| s.points.len()).sum());
        // The points read of the scans' indexes, each as its scan's: all of them, the selection having kept them few enough.
        let more = more.iter().filter_map(|m| kept.iter().find(|(_, s)| s.owner == m.owner).map(|(n, _)| (*n, m, 1)));
        let all: Vec<(usize, &Scan, usize)> = kept.iter().map(|(n, s)| (*n, *s, step)).chain(more).collect();
        // Every point at once, side by side, as a compute shader draws them (Schütz, Kerbl and Wimmer, 2022): each writes
        // its nearness, its colour and its scan's slot into one 64-bit number at each pixel of its dot, and the least number
        // (the nearest point; between two as near, the same one every time) stays. Then the points nearer than the surfaces.
        let nearest = raster_points(&all, (cam, clip, cut), (w, h), (plain, look), cancelled);
        for (k, key) in nearest.into_iter().enumerate() {
            let Some((z, colour, n)) = unkey(key) else { continue };
            if let (Some(d), Some(s), Some(c)) = (depth.get_mut(k), hit.get_mut(k), dots.get_mut(k))
                && z > *d
            {
                (*d, *s, *c) = (z, (self.tris.len() + n) as u32, colour);
            }
        }
        dots
    }

    fn picture(&self, cam: &Camera, clip: Option<&Clip>, tints: &[(Id, Rgb)], look: &Look) -> Image {
        self.picture_cancellable(cam, clip, tints, look, &|| false)
    }

    /// [`picture_cancellable`](Self::picture_cancellable) at `scale` of the view's pixels: a [`PictureScale::Half`] picture
    /// keeps the view's logical size in [`Image::view_width`] and [`Image::view_height`], so picking in view pixels maps to
    /// its own.
    pub(crate) fn picture_cancellable_scaled(
        &self,
        cam: &Camera,
        clip: Option<&Clip>,
        tints: &[(Id, Rgb)],
        look: &Look,
        scale: PictureScale,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Image {
        let (view_width, view_height) = (cam.width.max(1), cam.height.max(1));
        let scaled = scale.camera(cam);
        let mut image = self.picture_cancellable(&scaled, clip, tints, look, cancelled);
        if cancelled() {
            return Image::empty();
        }
        image.view_width = view_width;
        image.view_height = view_height;
        image
    }

    pub(crate) fn picture_cancellable(
        &self,
        cam: &Camera,
        clip: Option<&Clip>,
        tints: &[(Id, Rgb)],
        look: &Look,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Image {
        self.picture_with(cam, clip, tints, look, cancelled, &[])
    }

    /// The picture `cam` takes of what `look` shows, with the points `detail` read of the scans' indexes
    /// ([`scan_detail`]) drawn as theirs.
    pub fn render_detailed(&self, cam: &Camera, tints: &[(Id, Rgb)], look: &Look, detail: &Detail) -> Image {
        self.render_detailed_cancellable(cam, tints, look, detail, &|| false)
    }

    /// [`Scene::render_detailed`] for a worker that can abandon a picture when the view changes.
    pub fn render_detailed_cancellable(
        &self,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        look: &Look,
        detail: &Detail,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Image {
        self.picture_with(cam, None, tints, look, cancelled, &detail.scans)
    }

    fn picture_with(
        &self,
        cam: &Camera,
        clip: Option<&Clip>,
        tints: &[(Id, Rgb)],
        look: &Look,
        cancelled: &(dyn Fn() -> bool + Sync),
        more: &[Scan],
    ) -> Image {
        self.picture_lined((cam, clip), tints, look, cancelled, more, true)
    }

    /// [`Scene::picture_with`]; without its lines (`lined` false: the edges, the components' own, the levels and the scope
    /// boxes), what it leaves for [`view_lines`] to draw them over.
    fn picture_lined(
        &self,
        (cam, clip): (&Camera, Option<&Clip>),
        tints: &[(Id, Rgb)],
        look: &Look,
        cancelled: &(dyn Fn() -> bool + Sync),
        more: &[Scan],
        lined: bool,
    ) -> Image {
        if cancelled() {
            return Image::empty();
        }
        // A section's picture is hidden line, whatever the view says.
        let style = if clip.is_some() { VisualStyle::HiddenLine } else { look.style() };
        if style == VisualStyle::Wireframe {
            return self.wireframe(cam, tints, look, cancelled);
        }
        let flat = style != VisualStyle::Shaded;
        let plain = look.is_plain();
        let (w, h) = (cam.width.clamp(1, MAX_SIDE) as usize, cam.height.clamp(1, MAX_SIDE) as usize);
        let (back, ..) = cam.axes();
        // The side of a face the camera sees: in perspective, the side the eye is on.
        let eye = cam.eye();
        let toward = |p: P3| eye.map_or(back, |e| sub(e, p));
        // Lit from over the viewer's left shoulder, a face turned away from the light keeping 62%, unless the 3D view's light
        // is another (`light.rs`); a section's picture keeps to the viewer's.
        let shade = light::Shade::new(if clip.is_some() { light::Lit::Viewer } else { look.lit() }, cam);
        let lit = |n: P3| shade.of(n);
        let paint = |color: Rgb, k: f64| {
            let c = |v: u8| (f64::from(v) * k).round() as u8;
            Rgb(c(color.0), c(color.1), c(color.2))
        };
        // The colour a surface is shaded in: the view's, unless it gives none.
        let colour = |t: &Tri| if plain { t.color } else { t.surface(look) };
        // A curve's corners are lit by their own normals, and its pixels take the blend of the three;
        // the faces of a section are paper.
        let smooth: &[Option<Arc<[P3; 3]>>] = if flat { &[] } else { &self.smooth };
        // How lit each corner of a curve is: its normals turned to the viewer as its face is.
        let corner_light = |i: usize| {
            let (t, n) = (self.tris.get(i)?, smooth.get(i)?.as_deref()?);
            let face = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
            Some(n.map(|n| lit(if dot(face, toward(t.p[0])) < 0.0 { mul(n, -1.0) } else { n })))
        };
        // What the view sees through is drawn over what lies behind it, after the opaque surfaces: the
        // nearest of them at each pixel, where nothing opaque is nearer. (Not in a section's hidden line.)
        let see_through = |t: &Tri| !flat && t.alpha(look) > 0;
        let shown =
            |t: &Tri| ((plain || t.seen_in(look)) && look.forms_show(t.vis, false)) && !(clip.is_some() && self.masses.contains(&t.owner));
        let mut depth = vec![f32::NEG_INFINITY; w * h];
        let mut hit = vec![u32::MAX; w * h];
        let mut curve_lit = vec![0.0; w * h];
        let opaque = |t: &Tri| shown(t) && !see_through(t);
        // A 3D view's section box keeps what lies inside it; a section has its own clip.
        let cut = look.section_box().filter(|_| clip.is_none()).map(|b| Boxed::new(cam, b));
        let cut = cut.as_ref();
        self.raster_cancellable((cam, clip, cut), (w, h), opaque, None, &corner_light, (&mut depth, &mut hit, &mut curve_lit), cancelled);
        if cancelled() {
            return Image::empty();
        }
        // The view's edges, silhouettes and ambient shadows, from the opaque surfaces' depths before a scan's dots are in them;
        // a section's picture draws as ever. Hidden Line draws its edges whatever the view says.
        let display = if clip.is_some() { DisplayOptions::default() } else { look.display() };
        let shadows = display.ambient_shadows.then(|| ambient(&depth, (w, h), cam, cancelled));
        let width = if lined { display.silhouette.min(MAX_SILHOUETTE) } else { 0 };
        let silhouettes = |depth: &[f32], hit: &[u32]| {
            let plane = |k: usize| hit.get(k).and_then(|t| self.planes.get(*t as usize)).map(|p| *p as usize);
            let lined = |k: usize, n: usize| flat || line_between((k, n), (w, h), depth, &plane, cam);
            outlines(depth, &plane, &lined, (w, h), cam, width, cancelled)
        };
        let outlined = (width > 0).then(|| silhouettes(&depth, &hit));
        if cancelled() {
            return Image::empty();
        }
        let edges = lined && (display.edges || flat);
        // The scans' points, each a dot in its colour where nothing opaque is nearer; in a section's picture, those between its
        // line and its far clip. A pixel a point shows holds its scan's slot, after the triangles', and the point's colour.
        let first = self.tris.len();
        // A scan the view sees through is drawn as a surface seen through is, after the rest (not in a section's hidden line).
        let veiled = |s: &Scan| !flat && s.alpha(plain, look) > 0;
        let scan_shown = |s: &Scan| plain || look.shows(s.owner);
        let opaque_scans = |s: &Scan| scan_shown(s) && !veiled(s);
        let mut dots = self.dots((cam, clip, cut), (w, h), opaque_scans, (plain, look, more), (&mut depth, &mut hit), cancelled);
        if cancelled() {
            return Image::empty();
        }
        // Eye-dome lighting: each point darkened by how far it lies behind its neighbours on the screen.
        if display.eye_dome && !dots.is_empty() {
            let dome = eye_dome(&depth, (w, h), cam.eye_distance(), 10.0 * w as f64 / cam.scale.max(1e-9));
            for (k, c) in dots.iter_mut().enumerate() {
                if hit.get(k).is_some_and(|&t| t as usize >= first && t != u32::MAX)
                    && let Some(&l) = dome.get(k)
                {
                    *c = Rgb((f32::from(c.0) * l) as u8, (f32::from(c.1) * l) as u8, (f32::from(c.2) * l) as u8);
                }
            }
        }
        // Only a picture with something in it to see through needs the second pass, and its buffers.
        let through_surfaces = self.tris.par_any_unplaced(|t| shown(&t) && see_through(&t));
        let through_scans = self.scans.iter().any(|s| scan_shown(s) && veiled(s));
        let through_any = through_surfaces || through_scans;
        let (mut seen, mut seen_lit, mut near) = (Vec::new(), Vec::new(), Vec::new());
        if through_any {
            near = vec![f32::NEG_INFINITY; w * h];
            (seen, seen_lit) = (vec![u32::MAX; w * h], vec![0.0; w * h]);
        }
        if through_surfaces {
            let clear = |t: &Tri| shown(t) && see_through(t);
            self.raster((cam, clip, cut), (w, h), clear, Some(&depth), &corner_light, (&mut near, &mut seen, &mut seen_lit));
        }
        let clear_outline = (through_surfaces && width > 0).then(|| silhouettes(&near, &seen));
        if cancelled() {
            return Image::empty();
        }
        // The points of the scans seen through, where nearer than what is opaque and than the surface seen through there: the
        // nearest of those holds the pixel, its scan's slot in `seen` and its colour in `veil`.
        let mut veil = Vec::new();
        if through_scans {
            let mut z: Vec<f32> = depth.iter().zip(&near).map(|(a, b)| a.max(*b)).collect();
            let mut slot = vec![u32::MAX; w * h];
            let veils = |s: &Scan| scan_shown(s) && veiled(s);
            veil = self.dots((cam, clip, cut), (w, h), veils, (plain, look, more), (&mut z, &mut slot), cancelled);
            for (k, s) in slot.iter().enumerate() {
                if *s != u32::MAX
                    && let (Some(seen), Some(near), Some(z)) = (seen.get_mut(k), near.get_mut(k), z.get(k))
                {
                    (*seen, *near) = (*s, *z);
                }
            }
        }
        // How lit a triangle is, as its face turns to the light; and its flat colour, which a section's is the paper's: worked out
        // for the pixels that show it, not for every triangle of a big scene.
        let lit_of = |t: &Tri| {
            let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
            let l = lit(if dot(n, toward(t.p[0])) < 0.0 { mul(n, -1.0) } else { n });
            (l, if flat { PAPER } else { paint(colour(t), l) })
        };
        // A textured triangle's colour at pixel `k`, where its surface lies `z` toward the camera: the texture at that point of
        // its plane, for a pixel's width of it. None for any other, or where the view colours it its own way, or in a section.
        let texturing = !flat && self.skins.iter().any(Option::is_some);
        let foot = 1.0 / cam.scale;
        let laying = texturing && self.spans.iter().any(|s| s.laid.is_some());
        let textured = |t: usize, k: usize, z: f32| -> Option<Rgb> {
            if !texturing {
                return None;
            }
            let tri = self.tris.get(t)?;
            let sampler = self.skins.get(tri.texture() as usize)?.as_ref()?;
            if !plain && colour(&tri) != tri.color {
                return None;
            }
            let (x, y) = ((k % w) as f64 + 0.5, (k / w) as f64 + 0.5);
            let at = cam.point_at((x, y), f64::from(z));
            // A curved surface's picture is rolled round the whole of it.
            if let Some(lay) = laying.then(|| self.lay_of(t)).flatten() {
                let (u, v) = lay.at(at);
                return Some(sampler.at(u, v, foot / lay.scale()));
            }
            let frame = self.frames.get(&tri.owner).copied();
            let [ox, oy] = frame.map_or([0.0, 0.0], |[x, y, _]| [x, y]);
            let [across, up, n] = basis(&tri, frame.map(|[_, _, turn]| turn));
            // A ground's pattern starts where a plan's does; a wall's or a roof's is anchored to the world.
            let p = if frame.is_some() && n[2] > PAVED { [at[0] - ox, at[1] - oy, at[2]] } else { at };
            Some(sampler.at(dot(p, across), dot(p, up), foot))
        };
        // What triangle `t` shows at pixel `k`, whose surface is `depths` there: a curve's, the blend of its corners' lighting; a
        // flat face's, its own shade; a texture's colour lit as the face is.
        let shaded = |t: usize, k: usize, curve: &[f32], depths: &[f32]| {
            let tri = self.tris.get(t)?;
            let corners = curve.get(k).filter(|_| smooth.get(t).is_some_and(Option::is_some));
            let skin = textured(t, k, depths.get(k).copied().unwrap_or_default());
            Some(match (skin, corners) {
                (Some(c), Some(l)) => paint(c, f64::from(*l)),
                (Some(c), None) => paint(c, lit_of(&tri).0),
                (None, Some(l)) => paint(colour(&tri), f64::from(*l)),
                (None, None) => lit_of(&tri).1,
            })
        };
        let tints: BTreeMap<Id, Rgb> = tints.iter().copied().collect();
        let tri = |k: usize| hit.get(k).map(|&t| t as usize).filter(|t| *t < self.tris.len());
        let through = |k: usize| seen.get(k).map(|&t| t as usize).filter(|t| *t < self.tris.len());
        // Cast shadows: the scene's depths as the view's light sees them, which the scene keeps for every camera
        // (`shadow.rs`). None from the viewer's light, nor in a section's picture.
        let cast = match (display.cast_shadows, look.lit()) {
            (true, light::Lit::From(toward)) => self.shadow_map(look, toward, cancelled),
            _ => None,
        };
        if cancelled() {
            return Image::empty();
        }
        // What a cast shadow leaves of the colour at pixel `k`, which shows triangle `t`: 1 in the open. The point is where the
        // pixel's ray meets the triangle's plane, worked out in `f64`: the picture's depth is too coarse far off. Shaded, a
        // face in shadow shows what one edge on to the light does; Hidden Line, one tone for a face in shadow and a face
        // turned from the light.
        let cast_at = |t: usize, k: usize| -> f64 {
            let (Some(map), Some(tri), Some(z)) = (cast.as_deref(), self.tris.get(t), depth.get(k)) else { return 1.0 };
            let n = unit(cross(sub(tri.p[1], tri.p[0]), sub(tri.p[2], tri.p[0])));
            let p = shadow::on_plane(cam, ((k % w) as f64 + 0.5, (k / w) as f64 + 0.5), *z, tri.p[0], n);
            map.leaves(&shade, flat, p, if dot(n, toward(p)) < 0.0 { mul(n, -1.0) } else { n })
        };
        let plane = |k: usize| tri(k).and_then(|t| self.planes.get(t)).map(|p| *p as usize);
        // The scan a point at pixel `k` is of, and its colour.
        let dot = |k: usize| {
            let scan = self.scans.get((*hit.get(k)? as usize).checked_sub(first)?)?;
            Some((scan.owner, *dots.get(k)?))
        };
        // The point of a scan seen through at pixel `k`: its colour, its scan, and how much of what is behind it shows.
        let veiled_at = |k: usize| {
            let scan = self.scans.get((*seen.get(k)? as usize).checked_sub(first)?)?;
            Some((*veil.get(k)?, scan.owner, scan.alpha(plain, look)))
        };
        // The nearest translucent surface has its own edges and silhouettes. A stroke reaches outside the
        // surface too: borrow its ink and opacity from a visible neighbour, never its hit for picking.
        let clear_ink = |k: usize| {
            let point = |k: usize| seen.get(k).is_some_and(|&t| t != u32::MAX && t as usize >= first);
            if !through_surfaces || point(k) {
                return None;
            }
            let plane = |k: usize| through(k).and_then(|t| self.planes.get(t)).map(|p| *p as usize);
            let lined = |k, n| line_between((k, n), (w, h), &near, &plane, cam);
            let outline = clear_outline.as_ref().is_some_and(|o| o.get(k) == Some(&true));
            if !(outline || edges && edge_at(k, (w, h), &plane, &point, &lined)) {
                return None;
            }
            if let Some(t) = through(k) {
                return Some(t);
            }
            // The same neighbours as edge_at, or the square used by outlines. Do not paint over
            // anything opaque in front of the stroke.
            let sample = |n| through(n).filter(|_| near[n] > depth[k] && !plane(n).is_some_and(is_soft));
            let (x, y) = (k % w, k / w);
            if width == 0 {
                let right = (x + 1 < w).then_some(k + 1);
                return right.and_then(sample).or_else(|| sample(k + w));
            }
            let (a, b) = (width as usize / 2, width.div_ceil(2) as usize);
            (y.saturating_sub(a)..=(y + b).min(h - 1))
                .find_map(|row| (x.saturating_sub(a)..=(x + b).min(w - 1)).find_map(|col| sample(row * w + col)))
        };
        let pixel = |k: usize, tints: &BTreeMap<Id, Rgb>| {
            // A surface's edge is where it meets another surface or nothing; a point is not one.
            let outline = outlined.as_ref().is_some_and(|o| o.get(k) == Some(&true));
            // Nor is a low-poly plant's, but in Hidden Line.
            let lined = |k: usize, n: usize| flat || line_between((k, n), (w, h), &depth, &plane, cam);
            let edge = dot(k).is_none() && (outline || (edges && edge_at(k, (w, h), &plane, &|n| dot(n).is_some(), &lined)));
            let owner_at = |k: usize| tri(k).and_then(|t| self.tris.get(t)).map(|t| t.owner);
            let tint = owner_at(k).and_then(|o| tints.get(&o));
            // An edge is drawn in the colour the view gives the edges of what it bounds.
            let edge_of =
                || [k, k + 1, k + w].into_iter().find_map(|k| tri(k).and_then(|t| self.tris.get(t))).map_or(EDGE, |t| t.edge(look, flat));
            let c = match (edge, dot(k), tri(k).and_then(|t| shaded(t, k, &curve_lit, &depth))) {
                (_, Some((owner, c)), _) => tints.get(&owner).map_or(c, |t| mix(c, *t)),
                (true, ..) => tint.copied().unwrap_or_else(edge_of),
                (false, _, Some(s)) => {
                    let s = shadows.as_ref().and_then(|v| v.get(k)).map_or(s, |l| paint(s, f64::from(*l)));
                    let s = match (cast.is_some(), tri(k)) {
                        (true, Some(t)) => paint(s, cast_at(t, k)),
                        _ => s,
                    };
                    tint.map_or(s, |c| mix(s, *c))
                }
                (false, _, None) => PAPER,
            };
            // Over it, the nearest surface seen through, as much of it as the view lets show (and a
            // tinted one always a little, or selecting it would show nothing).
            let ink = clear_ink(k);
            let c = match ink
                .or_else(|| through(k))
                .and_then(|t| {
                    let tri = self.tris.get(t)?;
                    let paint = if ink.is_some() { tri.edge(look, false) } else { shaded(t, k, &seen_lit, &near)? };
                    Some((paint, tri.owner, tri.alpha(look)))
                })
                .or_else(|| veiled_at(k))
            {
                Some((s, owner, alpha)) => {
                    let tint = tints.get(&owner);
                    let weight = 1.0 - f64::from(alpha) / 100.0;
                    let s = tint.map_or(s, |c| if ink.is_some() { *c } else { mix(s, *c) });
                    blend(c, s, if tint.is_some() { weight.max(0.35) } else { weight })
                }
                None => c,
            };
            [c.0, c.1, c.2, 255]
        };
        let mut rgba = vec![0; w * h * 4];
        let fill = |offset: usize, bytes: &mut [u8]| {
            if cancelled() {
                return;
            }
            for (i, out) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                out.copy_from_slice(&pixel(offset + i, &tints));
            }
        };
        if let Some(pool) = (w * h >= POOL_PIXELS).then(render_pool).flatten() {
            use rayon::prelude::*;
            const PIXELS: usize = 8192;
            pool.install(|| rgba.par_chunks_mut(4 * PIXELS).enumerate().for_each(|(i, out)| fill(i * PIXELS, out)));
        } else {
            fill(0, &mut rgba);
        }

        // Sections are opaque hidden-line pictures, including glass. Retain only their
        // untinted paint and edge mask; picking already retains ownership. No scene is held.
        let section_paint = clip.map(|_| {
            let base = if tints.is_empty() {
                rgba.clone()
            } else {
                let empty = BTreeMap::new();
                per_pixel((w, h), [0u8; 4], &|k| pixel(k, &empty), cancelled).into_iter().flatten().collect()
            };
            let edges = per_pixel(
                (w, h),
                false,
                &|k| dot(k).is_none() && edge_at(k, (w, h), &plane, &|n| dot(n).is_some(), &|_, _| true),
                cancelled,
            );
            SectionPaint { base, edges }
        });
        if cancelled() {
            return Image::empty();
        }

        // What a pixel shows, for picking: a surface seen through is the one in front.
        if through_any {
            hit = hit.iter().zip(&seen).map(|(h, s)| if *s == u32::MAX { *h } else { *s }).collect();
        }
        let mut owners: Vec<Id> = self.tris.par_map_unplaced(|_, t| t.owner);
        owners.extend(self.scans.iter().map(|s| s.owner));
        // Over it, the components' model lines (FE-15) where nothing nearer hides them: those their Visibility Settings show in
        // a view that looks this way, kept to a section's clip or a 3D view's section box, each picking its component and in
        // the selection's colour while it is selected (a section's kept paint too, so that a hover repaints them so).
        let mut section_paint = section_paint;
        for st in self.strokes.iter().filter(|_| lined) {
            if !((plain || look.shows(st.owner)) && look.forms_show(st.vis, false)) {
                continue;
            }
            let Some(base) = look.line_edge(st.owner, st.sub, st.color) else { continue };
            let Some((a, b)) = projected_stroke(cam, cut.map(|c| (c.lo, c.hi)), clip, st.ends) else { continue };
            let color = tints.get(&st.owner).copied().unwrap_or(base);
            let slot = owners.len() as u32;
            owners.push(st.owner);
            let paint = |k: usize| {
                let (x, y) = ((k % w) as f64 + 0.5, (k / w) as f64 + 0.5);
                if clip.is_some_and(|c| x < c.x.0 || x > c.x.1 || y < c.y.0 || y > c.y.1) {
                    return;
                }
                if let (Some(px), Some(t)) = (rgba.get_mut(4 * k..4 * k + 3), hit.get_mut(k)) {
                    px.copy_from_slice(&[color.0, color.1, color.2]);
                    *t = slot;
                }
                if let Some(p) = section_paint.as_mut() {
                    if let Some(px) = p.base.get_mut(4 * k..4 * k + 3) {
                        px.copy_from_slice(&[base.0, base.1, base.2]);
                    }
                    if let Some(e) = p.edges.get_mut(k) {
                        *e = true;
                    }
                }
            };
            outline((a, b), (w, h), 1, &|z| cam.slack(1.5, z), &depth, paint);
        }
        // Over it, each level's plane outlined where nothing nearer hides it (not in a section's picture,
        // which draws its own), picked as the level.
        // Unselected, the two edges nearer the camera are left out, as in Revit; selected, all four.
        // Its head goes past the far edges' right end: its name lettered, all of it picking the level.
        if lined && clip.is_none() {
            // The level's lines and the fill of its head, in the order they are drawn: a band applies them all, and keeps its
            // own rows, so the picture is the serial one.
            enum Action {
                Line { a: (f64, f64, f64), b: (f64, f64, f64), wide: u8, slot: u32, color: Rgb },
                Ring { ring: Vec<P2>, slot: u32, z: f64, slack: f64, x: (usize, usize), y: (usize, usize) },
            }
            let color = |id: Id| (plain || look.shows(id)).then(|| tints.get(&id).map_or((look.edge(id, DATUM), false), |c| (*c, true)));
            // A section box leaves out a level whose plane is above or below it, and cuts the rest to its sides.
            let levels = cut.map_or_else(|| self.levels.clone(), |k| levels_in(&self.levels, (k.lo, k.hi)));
            let mut actions: Vec<Action> = Vec::new();
            // The scope boxes' edges after them, as lines alone, picked as their box.
            let styled = |id: Id| {
                (plain || look.shows(id)).then(|| {
                    let s = box_style(look, id);
                    BoxStyle { color: tints.get(&id).copied().unwrap_or(s.color), ..s }
                })
            };
            let boxes = box_marks(&self.boxes, cam, cut.map(|k| (k.lo, k.hi)), &styled);
            for marks in level_marks(&levels, cam, head_unit(&self.levels), &color).into_iter().chain(boxes) {
                let (c, slot) = (marks.color, owners.len() as u32);
                owners.push(marks.id);
                for ([a, b], wide) in &marks.lines {
                    actions.push(Action::Line { a: cam.project(*a), b: cam.project(*b), wide: *wide, slot, color: c });
                }
                // The rest of the head picks the level too, unpainted: where all of it is in front of the eye.
                let ring: Vec<P2> = marks.head.iter().map(|p| cam.project(*p)).map(|(x, y, _)| P2(x, y)).collect();
                if !ring.iter().all(|q| q.0.is_finite() && q.1.is_finite()) {
                    continue;
                }
                let z = marks.head.iter().map(|p| cam.project(*p).2).sum::<f64>() / 4.0;
                let slack = cam.slack(1.5, z);
                let (lo, hi) = ring.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
                    (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
                });
                let x0 = lo.0.max(0.0).floor() as usize;
                let x1 = hi.0.min(w as f64 - 1.0).max(0.0) as usize;
                let y0 = lo.1.max(0.0).floor() as usize;
                let y1 = hi.1.min(h as f64 - 1.0).max(0.0) as usize;
                actions.push(Action::Ring {
                    ring,
                    slot,
                    z,
                    slack,
                    x: (x0, x1.min(x0.saturating_add(4 * MAX_SIDE as usize))),
                    y: (y0, y1.min(y0.saturating_add(4 * MAX_SIDE as usize))),
                });
            }
            const ROWS: usize = 32;
            let band = |first: usize, rgba: &mut [u8], hit: &mut [u32]| {
                let end = (first + ROWS).min(h);
                for action in &actions {
                    match action {
                        Action::Line { a, b, wide, slot, color } => {
                            let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil();
                            if !steps.is_finite() || steps > 4.0 * MAX_SIDE as f64 {
                                continue;
                            }
                            let steps = steps.max(1.0) as usize;
                            for i in 0..=steps {
                                let t = i as f64 / steps as f64;
                                let (x, y, z) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
                                let offsets: &[(f64, f64)] =
                                    if *wide > 1 { &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] } else { &[(0.5, 0.5)] };
                                for &(dx, dy) in offsets {
                                    let (px, py) = ((x - 0.5 + dx).floor(), (y - 0.5 + dy).floor());
                                    if px < 0.0 || py < first as f64 || py >= end as f64 || px >= w as f64 {
                                        continue;
                                    }
                                    let k = (py as usize - first) * w + px as usize;
                                    if depth.get(py as usize * w + px as usize).is_some_and(|d| f64::from(*d) <= z + cam.slack(1.5, z)) {
                                        rgba[4 * k..4 * k + 3].copy_from_slice(&[color.0, color.1, color.2]);
                                        hit[k] = *slot;
                                    }
                                }
                            }
                        }
                        Action::Ring { ring, slot, z, slack, x, y } => {
                            for py in y.0.max(first)..=y.1.min(end - 1) {
                                for px in x.0..=x.1 {
                                    let k = py * w + px;
                                    if geom::contains(ring, P2(px as f64 + 0.5, py as f64 + 0.5))
                                        && depth.get(k).is_some_and(|d| f64::from(*d) <= z + slack)
                                    {
                                        hit[k - first * w] = *slot;
                                    }
                                }
                            }
                        }
                    }
                }
            };
            let size = w * ROWS;
            if let Some(pool) = (w * h >= POOL_PIXELS && !actions.is_empty() && h > ROWS).then(render_pool).flatten() {
                use rayon::prelude::*;
                pool.install(|| {
                    rgba.par_chunks_mut(4 * size).zip(hit.par_chunks_mut(size)).enumerate().for_each(|(i, (r, h))| {
                        if !cancelled() {
                            band(i * ROWS, r, h);
                        }
                    })
                });
            } else {
                for (i, (r, h)) in rgba.chunks_mut(4 * size).zip(hit.chunks_mut(size)).enumerate() {
                    band(i * ROWS, r, h);
                }
            }
        }
        if cancelled() {
            return Image::empty();
        }
        Image {
            width: w as u32,
            height: h as u32,
            view_width: w as u32,
            view_height: h as u32,
            rgba,
            hit: Arc::new(hit),
            depth: Arc::new(depth),
            owners: Arc::new(owners),
            faces: Arc::clone(&self.faces),
            section_paint: section_paint.map(Arc::new),
            surfaces: None,
            cast: cast.clone(),
        }
    }
}

/// Each of `levels`' heads as `cam` sees it: see [`LevelHead`].
fn heads(levels: &[(Id, String, [P3; 4])], cam: &Camera, px: f64) -> Vec<LevelHead> {
    levels
        .iter()
        .map(|(id, name, c)| {
            let near = nearest(cam, c);
            let (far, sides) = (c[(near + 2) % 4], [c[(near + 1) % 4], c[(near + 3) % 4]]);
            // The far edges' outer ends: the one further right.
            let end = if cam.project(sides[0]).0 >= cam.project(sides[1]).0 { sides[0] } else { sides[1] };
            let d = unit(sub(end, far));
            let (w, h) = (f64::from(crate::font::width(name, HEAD_TEXT) + 2.0 * HEAD_PAD) * px, f64::from(HEAD_TEXT + 2.0 * HEAD_PAD) * px);
            let foot = add(end, mul(d, 2.0 * f64::from(HEAD_PAD) * px));
            let up = [0.0, 0.0, h];
            let corners = [foot, add(foot, mul(d, w)), add(add(foot, mul(d, w)), up), add(foot, up)];
            LevelHead { level: *id, name: name.clone(), corners }
        })
        .collect()
}

/// What a 3D picture draws over the surfaces for one level: its plane's edges and its head's lettering, as segments in `color`
/// and how many pixels wide (1 or 2), and its head's corners, all of which picks the level.
pub struct LevelMarks {
    pub id: Id,
    pub color: Rgb,
    pub lines: Vec<([P3; 2], u8)>,
    pub head: [P3; 4],
}

/// The marks of each of `levels` that `color` gives a colour (and whether it is selected: all four edges, not the far two).
/// Unselected, the two edges nearer the camera are left out, as in Revit. The head goes past the far edges' right end:
/// its name lettered, `px` model millimetres to a head unit ([`head_unit`]).
fn level_marks(levels: &[(Id, String, [P3; 4])], cam: &Camera, px: f64, color: &dyn Fn(Id) -> Option<(Rgb, bool)>) -> Vec<LevelMarks> {
    let mut marks = Vec::new();
    for ((id, _, corners), head) in levels.iter().zip(heads(levels, cam, px)) {
        let Some((color, selected)) = color(*id) else { continue };
        let near = nearest(cam, corners);
        let mut lines = Vec::new();
        for (i, (a, b)) in corners.iter().zip(corners.iter().cycle().skip(1)).enumerate() {
            if (selected || (i != near && (i + 1) % 4 != near))
                && let Some(seen) = cam.in_front(*a, *b)
            {
                lines.push((seen, 2));
            }
        }
        let [foot, along, ..] = head.corners;
        let d = unit(sub(along, foot));
        let height = f64::from(HEAD_TEXT + 2.0 * HEAD_PAD);
        let to3 = |(x, y): (f32, f32)| add(add(foot, mul(d, f64::from(x) * px)), [0.0, 0.0, (height - f64::from(y)) * px]);
        for stroke in crate::font::strokes(&head.name, HEAD_PAD, HEAD_PAD + HEAD_TEXT, HEAD_TEXT) {
            for seg in stroke.windows(2) {
                if let [a, b] = seg
                    && let Some(seen) = cam.in_front(to3(*a), to3(*b))
                {
                    lines.push((seen, 1));
                }
            }
        }
        marks.push(LevelMarks { id: *id, color, lines, head: head.corners });
    }
    marks
}

/// Which of a level plane's `corners` is nearest the camera: the two edges from it are its near ones.
fn nearest(cam: &Camera, corners: &[P3; 4]) -> usize {
    (0..4).max_by(|a, b| cam.project(corners[*a]).2.total_cmp(&cam.project(corners[*b]).2)).unwrap_or(0)
}

/// The pixels of a `w` x `h` picture a line from `a` to `b` (each a pixel and its nearness)
/// covers, `wide` (1 or 2) px wide, where nothing in `depth` lies more than `slack` gives (for its nearness) nearer: each to `paint`.
fn outline((a, b): (Px, Px), size: (usize, usize), wide: u8, slack: &dyn Fn(f64) -> f64, depth: &[f32], mut paint: impl FnMut(usize)) {
    outline_samples(a, b, size, wide, |k, z| {
        if depth.get(k).is_some_and(|d| f64::from(*d) <= z + slack(z)) {
            paint(k);
        }
    });
}

type Px = (f64, f64, f64);

fn outline_samples(a: Px, b: Px, (w, h): (usize, usize), wide: u8, mut sample: impl FnMut(usize, f64)) {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil();
    if !steps.is_finite() || steps > 4.0 * MAX_SIDE as f64 {
        return;
    }
    let steps = steps.max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let (x, y, z) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        let offsets: &[(f64, f64)] = if wide > 1 { &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] } else { &[(0.5, 0.5)] };
        for &(dx, dy) in offsets {
            let (px, py) = ((x - 0.5 + dx).floor(), (y - 0.5 + dy).floor());
            if px < 0.0 || py < 0.0 || px >= w as f64 || py >= h as f64 {
                continue;
            }
            sample(py as usize * w + px as usize, z);
        }
    }
}

/// What a section's or an elevation's picture keeps: what lies beyond its plane, depths (toward
/// the camera) below `near`, and no more than `far` past it; between pixel columns `x.0` and `x.1`,
/// and rows `y.0` and `y.1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub near: f64,
    pub far: Option<f64>,
    pub x: (f64, f64),
    pub y: (f64, f64),
}

/// How a card draws a section's or an elevation's picture, taken through `cam` (which looks level) and cut by `clip`: the camera
/// that sees its scene turned by [`Scene::turned`] (`pivot` to the origin, `-cam.azimuth` degrees) the same, looking along
/// the model's x axis, and `clip` as a box in the turned model, which a card cuts each pixel to as it cuts a section box. The
/// box keeps what the clip keeps: depth along the view between the line and the far clip, and the crop's columns and rows at
/// the scale of the view.
pub fn card_view(cam: &Camera, clip: &Clip, pivot: P3) -> (Camera, (P3, P3)) {
    // Past this a box is as good as none, and stays a number a card's floats hold.
    const ALL: f64 = 1e12;
    // The target turned as the scene is, about `pivot`, by the camera's azimuth back.
    let (sin, cos) = (-cam.azimuth).to_radians().sin_cos();
    let d = sub(cam.target, pivot);
    let t = [d[0] * cos - d[1] * sin, d[0] * sin + d[1] * cos, d[2]];
    let turned = Camera { azimuth: 0.0, target: t, ..*cam };
    let k = 1.0 / cam.scale.max(1e-12);
    let (w, h) = (f64::from(cam.width) / 2.0, f64::from(cam.height) / 2.0);
    let bound = |v: f64| v.clamp(-ALL, ALL);
    // Looking along x from +x: back is +x, right +y, up +z; each from the target.
    let depth = (bound(t[0] + clip.far.map_or(f64::NEG_INFINITY, |f| clip.near - f)), bound(t[0] + clip.near));
    let across = (bound(t[1] + (clip.x.0 - w) * k), bound(t[1] + (clip.x.1 - w) * k));
    let high = (bound(t[2] + (h - clip.y.1) * k), bound(t[2] + (h - clip.y.0) * k));
    (turned, ([depth.0, across.0, high.0], [depth.1, across.1, high.1]))
}

/// The axes of an oblique projection: (back toward the viewer, screen right, screen up), non-orthonormal for oblique kinds.
/// `angle` is the receding depth axis's angle from horizontal (Cavalier) or the plan's rotation (Military), degrees;
/// `scale` is the depth (Cavalier) or height (Military) scale, 1 for true length.
fn oblique_axes(oblique: ObliqueView) -> (P3, P3, P3) {
    let (sin, cos) = oblique.angle.to_radians().sin_cos();
    let scale = oblique.scale;
    match oblique.kind {
        // Front x-z true size, depth +y at `angle` from horizontal with length `scale`.
        Oblique::Cavalier => ([0.0, -1.0, 0.0], [1.0, scale * cos, 0.0], [0.0, scale * sin, 1.0]),
        // Plan x-y true size rotated by `angle`, height z vertical with length `scale`; back is toward the viewer above.
        Oblique::Military => ([0.0, 0.0, 1.0], [cos, sin, 0.0], [sin, -cos, scale]),
    }
}

/// The dual basis of axes `(back, right, up)`, as the columns of the inverse of the matrix whose rows are right, up and back:
/// for a point d from the target, `d = x*i_right + y*i_up + z*i_back`, where `x=dot(d,right)`, `y=dot(d,up)` and
/// `z=dot(d,back)`. For orthonormal axes these are the axes themselves; for oblique views they let unprojection and boxes
/// recover the model point exactly.
pub(crate) fn dual_axes(back: P3, right: P3, up: P3) -> (P3, P3, P3) {
    let det = dot(right, cross(up, back));
    if !det.is_finite() || det.abs() < 1e-12 {
        return (right, up, back);
    }
    (mul(cross(up, back), 1.0 / det), mul(cross(back, right), 1.0 / det), mul(cross(right, up), 1.0 / det))
}

/// A 3D view's section box as `cam` sees it: what of a pixel's depth, or of the model, it keeps. In a parallel view, the
/// model point a pixel shows at a depth is the same sum for every pixel; in perspective, that sum gives the point on the plane
/// through the target, and the point is along the line from the eye through it.
pub(crate) struct Boxed {
    lo: P3,
    hi: P3,
    /// The model point at pixel (0, 0) at depth 0, and how far it moves for a pixel across, a pixel down and a mm nearer.
    o: P3,
    dx: P3,
    dy: P3,
    dz: P3,
    /// In perspective, the eye and how far it is from the target.
    eye: Option<(P3, f64)>,
}

impl Boxed {
    fn new(cam: &Camera, (lo, hi): (P3, P3)) -> Boxed {
        let (back, right, up) = cam.axes();
        let (i_right, i_up, i_back) = dual_axes(back, right, up);
        let k = 1.0 / cam.scale.max(1e-12);
        let (w, h) = (f64::from(cam.width) / 2.0, f64::from(cam.height) / 2.0);
        let o = add(cam.target, add(mul(i_up, h * k), mul(i_right, -w * k)));
        Boxed { lo, hi, o, dx: mul(i_right, k), dy: mul(i_up, -k), dz: i_back, eye: cam.eye().zip(cam.eye_distance()) }
    }

    /// Whether model point `p` lies in the box.
    fn holds(&self, p: P3) -> bool {
        (0..3).all(|i| p[i] >= self.lo[i] && p[i] <= self.hi[i])
    }

    /// Whether what pixel `(x, y)` shows at depth `z` lies in the box.
    fn keeps(&self, x: f64, y: f64, z: f64) -> bool {
        match self.eye {
            None => self.holds(std::array::from_fn(|i| self.o[i] + self.dx[i] * x + self.dy[i] * y + self.dz[i] * z)),
            Some((eye, d)) => {
                let k = d / (z + d);
                self.holds(std::array::from_fn(|i| eye[i] + (self.o[i] + self.dx[i] * x + self.dy[i] * y - eye[i]) * k))
            }
        }
    }

    /// Whether triangle `t` lies wholly outside one of the box's planes, so none of it is kept.
    fn misses(&self, t: &Tri) -> bool {
        self.misses_corners(&t.p)
    }

    /// Whether the triangle with these corners lies wholly outside one of the box's planes.
    fn misses_corners(&self, corners: &[P3; 3]) -> bool {
        (0..3).any(|i| corners.iter().all(|p| p[i] < self.lo[i]) || corners.iter().all(|p| p[i] > self.hi[i]))
    }
}

/// What a section box from `lo` to `hi` keeps of `levels`: those whose plane lies within its height, cut to its sides.
fn levels_in(levels: &[(Id, String, [P3; 4])], (lo, hi): (P3, P3)) -> Vec<(Id, String, [P3; 4])> {
    levels
        .iter()
        .filter(|(.., c)| (lo[2]..=hi[2]).contains(&c[0][2]))
        .map(|(id, name, c)| (*id, name.clone(), c.map(|p| [p[0].clamp(lo[0], hi[0]), p[1].clamp(lo[1], hi[1]), p[2]])))
        .collect()
}

/// The middle of each face of section box `(lo, hi)`, where its grips are: west, east, south, north, bottom and top.
pub fn box_grips((lo, hi): (P3, P3)) -> [P3; 6] {
    let mid: P3 = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
    std::array::from_fn(|k| {
        let mut p = mid;
        p[k / 2] = if k.is_multiple_of(2) { lo[k / 2] } else { hi[k / 2] };
        p
    })
}

/// The twelve edges of section box `(lo, hi)`.
pub fn box_edges((lo, hi): (P3, P3)) -> Vec<[P3; 2]> {
    let corner = |n: usize| -> P3 { std::array::from_fn(|i| if n >> i & 1 == 0 { lo[i] } else { hi[i] }) };
    (0..8).flat_map(|n| (0..3).filter(move |i| n >> i & 1 == 0).map(move |i| [corner(n), corner(n | 1 << i)])).collect()
}

/// Section box `b` with face `k` (as [`box_grips`] orders them) moved `by` mm along its axis, to 10 mm, stopping
/// [`MIN_SECTION_BOX`](crate::model::MIN_SECTION_BOX) short of the face across from it.
pub fn move_box_face((mut lo, mut hi): (P3, P3), k: usize, by: f64) -> (P3, P3) {
    let (i, gap) = (k / 2 % 3, crate::model::MIN_SECTION_BOX);
    let round = |v: f64| (v / 10.0).round() * 10.0;
    if by.is_finite() {
        if k.is_multiple_of(2) {
            lo[i] = round(lo[i] + by).min(hi[i] - gap);
        } else {
            hi[i] = round(hi[i] + by).max(lo[i] + gap);
        }
    }
    (lo, hi)
}

/// What a wireframe draws of the edge from `a` to `b` in a picture of `(w, h)` pixels: its ends in the picture, what lies
/// outside the section box, behind the eye and off the picture cut away.
fn wire_line(cam: &Camera, section_box: Option<(P3, P3)>, [a, b]: [P3; 2], (w, h): (usize, usize)) -> Option<(P2, P2)> {
    let [a, b] = section_box.map_or(Some([a, b]), |bx| within(a, b, bx))?;
    let [a, b] = cam.in_front(a, b)?;
    let (pa, pb) = (cam.project(a), cam.project(b));
    if ![pa.0, pa.1, pb.0, pb.1].iter().all(|x| x.is_finite()) {
        return None;
    }
    clip(P2(pa.0, pa.1), P2(pb.0, pb.1), P2(0.0, 0.0), P2(w as f64, h as f64))
}

/// The pixels a wireframe's line from `p` to `q` steps through, a step no longer than a pixel. The card's `fs_wire` takes the
/// same steps.
fn wire_pixels(p: P2, q: P2) -> impl Iterator<Item = (i64, i64)> {
    let steps = (p.dist(q).ceil() as usize).max(1);
    (0..=steps).map(move |k| {
        let t = k as f64 / steps as f64;
        ((p.0 + (q.0 - p.0) * t).floor() as i64, (p.1 + (q.1 - p.1) * t).floor() as i64)
    })
}

/// What of the line from `a` to `b` lies within the box from `lo` to `hi`, if any (Liang and Barsky's clipping).
fn within(a: P3, b: P3, (lo, hi): (P3, P3)) -> Option<[P3; 2]> {
    let d = sub(b, a);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..3 {
        for (p, q) in [(-d[i], a[i] - lo[i]), (d[i], hi[i] - a[i])] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
    }
    (t0 <= t1).then(|| [add(a, mul(d, t0)), add(a, mul(d, t1))])
}

/// Where `pts` lie as `cam` looks at them: the point in their middle, and how far they spread
/// across the picture and up it, mm.
fn extent(cam: &Camera, pts: &[P3]) -> Option<(P3, f64, f64)> {
    extent_of(cam, || pts.iter().copied())
}

/// [`extent`] of the points `pts` gives, each time it is asked the same, so a big scene's are never all held at once.
fn extent_of<I: Iterator<Item = P3>>(cam: &Camera, pts: impl Fn() -> I) -> Option<(P3, f64, f64)> {
    let mut all = pts();
    let first = all.next()?;
    let (lo, hi) = std::iter::once(first).chain(all).fold((first, first), |(lo, hi), p| {
        ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
    });
    let middle = mul(add(lo, hi), 0.5);
    let (back, right, up) = cam.axes();
    let (i_right, i_up, _) = dual_axes(back, right, up);
    let (mut x, mut y) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for p in pts() {
        let d = sub(p, middle);
        let (px, py) = (dot(d, right), dot(d, up));
        (x, y) = ((x.0.min(px), x.1.max(px)), (y.0.min(py), y.1.max(py)));
    }
    Some((add(middle, add(mul(i_right, (x.0 + x.1) / 2.0), mul(i_up, (y.0 + y.1) / 2.0))), x.1 - x.0, y.1 - y.0))
}

/// Clip directional polygon `points` to one side of the plane `axis = bound`.
fn clip_polygon(points: &mut Vec<P3>, axis: usize, bound: f64, keep_greater: bool) {
    if points.is_empty() {
        return;
    }
    let inside = |p: P3| if keep_greater { p[axis] >= bound } else { p[axis] <= bound };
    let mut out = Vec::with_capacity(points.len() + 1);
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        let (ai, bi) = (inside(a), inside(b));
        if ai {
            out.push(a);
        }
        if ai != bi {
            let (da, db) = (a[axis] - bound, b[axis] - bound);
            let t = da / (da - db);
            if t.is_finite() {
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
            }
        }
    }
    *points = out;
}

/// Emit the vertices of triangle `tri` clipped to `cut` (or all three corners without a section box).
fn clipped_triangle(tri: &[P3; 3], cut: Option<(P3, P3)>, emit: &mut impl FnMut(P3)) {
    let Some((lo, hi)) = cut else {
        for p in tri.iter().copied() {
            if p.iter().all(|v| v.is_finite()) {
                emit(p);
            }
        }
        return;
    };
    let mut poly = tri.to_vec();
    for axis in 0..3 {
        clip_polygon(&mut poly, axis, lo[axis], true);
        clip_polygon(&mut poly, axis, hi[axis], false);
        if poly.is_empty() {
            return;
        }
    }
    for p in poly {
        if p.iter().all(|v| v.is_finite()) {
            emit(p);
        }
    }
}

/// Every vertex of the model's solids that `look` shows, clipped to its section box.
fn each_visible_point(m: &Model, look: &Look, mut emit: impl FnMut(P3)) {
    let cut = look.section_box();
    for solid in solids(m).iter().filter(|s| look.shows(s.owner())) {
        let mut tris = Vec::new();
        solid.tris(&mut tris);
        for tri in &tris {
            clipped_triangle(&tri.p, cut, &mut emit);
        }
    }
}

/// Bounds of what `look` shows of the model, clipped to its section box (and scope box/crop, which `Look` carries), in model
/// mm: the least and greatest corners of the visible clipped geometry. None where `look` shows nothing.
pub fn visible_extent(m: &Model, _cam: &Camera, look: &Look) -> Option<(P3, P3)> {
    let mut bounds: Option<(P3, P3)> = None;
    each_visible_point(m, look, |p| {
        bounds = Some(match bounds {
            None => (p, p),
            Some((lo, hi)) => (std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))),
        });
    });
    bounds
}

/// The visible clipped model points, or all of the model's solid corners when `look` shows nothing (fallback so a viewport
/// never collapses to nothing when everything is hidden or the box is empty).
fn framing_points(m: &Model, look: &Look) -> Vec<P3> {
    let mut pts = Vec::new();
    each_visible_point(m, look, |p| pts.push(p));
    if pts.is_empty() {
        pts = solids(m).iter().flat_map(Solid::corners).collect();
    }
    pts
}

/// Fit `cam` over the visible clipped model at its `scale` and `room` px clear, centring on the visible geometry. With
/// nothing visible anywhere (an empty model), the picture is just `room` around the origin.
fn frame_camera(m: &Model, mut cam: Camera, scale: f64, room: f64, look: &Look, extra: &[P3]) -> Camera {
    let mut pts = framing_points(m, look);
    pts.extend_from_slice(extra);
    if let Some((target, w, h)) = extent(&cam, &pts) {
        let side = |d: f64| (d * scale + 2.0 * room).ceil().clamp(1.0, f64::from(MAX_SIDE)) as u32;
        (cam.target, cam.width, cam.height) = (target, side(w), side(h));
    } else {
        let side = (2.0 * room).ceil().clamp(1.0, f64::from(MAX_SIDE)) as u32;
        (cam.target, cam.width, cam.height) = ([0.0; 3], side, side);
    }
    cam
}

/// The whole model from `azimuth` and `elevation` at `scale` px per mm: the picture as large as
/// that makes it (up to [`MAX_SIDE`] a side), `room` px clear around it. A 3D view on a sheet.
pub fn camera(m: &Model, azimuth: f64, elevation: f64, scale: f64, room: f64) -> Camera {
    camera_in(m, azimuth, elevation, scale, room, &Look::default())
}

/// [`camera`] for what `look` shows of the model, clipped to its section box.
pub fn camera_in(m: &Model, azimuth: f64, elevation: f64, scale: f64, room: f64, look: &Look) -> Camera {
    let cam = Camera {
        azimuth,
        elevation: elevation.clamp(-STEEPEST, STEEPEST),
        scale,
        target: [0.0; 3],
        width: 1,
        height: 1,
        lens: None,
        oblique: None,
    };
    frame_camera(m, cam, scale, room, look, &[])
}

/// The camera view `v` is drawn through, as large as [`camera_in`] fits it at `scale` and `room` px clear: from the view's
/// own eye and target through its lens when it has a camera (Revit's Camera tool), from its oblique preset, or fitted over
/// the model as the default 3D view is. A camera view on a sheet keeps the picture the fit gives, so it fills its frame the
/// same way; a parallel view is centred on its visible clipped content so its viewport follows a section box.
pub fn camera_of(m: &Model, v: &crate::model::View3D, scale: f64, room: f64, look: &Look) -> Camera {
    camera_with_points(m, v, scale, room, look, &[])
}

pub(crate) fn camera_with_points(m: &Model, v: &crate::model::View3D, scale: f64, room: f64, look: &Look, extra: &[P3]) -> Camera {
    let cam = v.active_camera();
    if v.lens().is_none() && (v.oblique.is_some() || cam.is_some() || v.parallel_frame.is_some()) {
        let base = if v.oblique.is_some() {
            Camera {
                azimuth: v.azimuth,
                elevation: v.elevation.clamp(-STEEPEST, STEEPEST),
                scale,
                target: [0.0; 3],
                width: 1,
                height: 1,
                lens: None,
                oblique: ObliqueView::from_view(v),
            }
        } else if let Some(cam) = cam {
            Camera::parallel_at(cam.eye, cam.target, scale, 1, 1)
        } else {
            let frame = v.parallel_frame.unwrap_or(crate::model::ParallelFrame { target: [0.0; 3], height: 1.0 });
            Camera {
                azimuth: v.azimuth,
                elevation: v.elevation.clamp(-STEEPEST, STEEPEST),
                scale,
                target: frame.target,
                width: 1,
                height: 1,
                lens: None,
                oblique: None,
            }
        };
        return frame_camera(m, base, scale, room, look, extra);
    }
    let base = Camera {
        azimuth: v.azimuth,
        elevation: v.elevation.clamp(-STEEPEST, STEEPEST),
        scale,
        target: [0.0; 3],
        width: 1,
        height: 1,
        lens: None,
        oblique: None,
    };
    let extra = if v.lens().is_some() { &[] } else { extra };
    let fitted = frame_camera(m, base, scale, room, look, extra);
    if v.lens().is_some() { placed_camera(v, fitted.width, fitted.height).unwrap_or(fitted) } else { fitted }
}

/// A stored perspective camera or parallel framing at the requested viewport dimensions. A parallel camera with no
/// `parallel_frame` has no stored zoom: its scale is 1 here, for the caller to fit to its visible content. A camera kept
/// through an oblique or axonometric projection is not framing the view then and gives none.
pub fn placed_camera(v: &crate::model::View3D, width: u32, height: u32) -> Option<Camera> {
    match (v.active_camera(), v.lens(), v.parallel_frame) {
        (Some(cam), Some(lens), _) => Some(Camera::at(cam.eye, cam.target, lens, width, height)),
        (Some(cam), None, frame) => {
            let mut cam = Camera::parallel_at(cam.eye, cam.target, 1.0, width, height);
            cam.oblique = ObliqueView::from_view(v);
            if let Some(frame) = frame {
                cam.scale = f64::from(height.max(1)) / frame.height.max(1e-12);
            }
            Some(cam)
        }
        (_, None, Some(frame)) => Some(Camera {
            azimuth: v.azimuth,
            elevation: v.elevation,
            scale: f64::from(height.max(1)) / frame.height.max(1e-12),
            target: frame.target,
            width,
            height,
            lens: None,
            oblique: ObliqueView::from_view(v),
        }),
        _ => None,
    }
}

/// Each element's top over plan point `p`: the highest top of its solids standing over it.
pub(crate) fn tops_at(m: &Model, p: P2) -> BTreeMap<Id, f64> {
    let mut tops = BTreeMap::new();
    for s in solids(m).iter().filter(|s| s.over(p)) {
        let z = s.z_at(p).1;
        let top = tops.entry(s.owner()).or_insert(z);
        *top = f64::max(*top, z);
    }
    tops
}

/// Each pixel's value from `at`, over all `w * h` of them: on the render pool for a big picture.
fn per_pixel<T: Copy + Send + Sync>(
    (w, h): (usize, usize),
    empty: T,
    at: &(dyn Fn(usize) -> T + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<T> {
    let mut out = vec![empty; w * h];
    let fill = |offset: usize, out: &mut [T]| {
        if cancelled() {
            return;
        }
        out.iter_mut().enumerate().for_each(|(i, o)| *o = at(offset + i));
    };
    if let Some(pool) = (w * h >= POOL_PIXELS).then(render_pool).flatten() {
        use rayon::prelude::*;
        const PIXELS: usize = 8192;
        pool.install(|| out.par_chunks_mut(PIXELS).enumerate().for_each(|(i, o)| fill(i * PIXELS, o)));
    } else {
        fill(0, &mut out);
    }
    out
}

/// How lit each pixel of a picture is under ambient shadows (1 for not at all), from its `depth`: nearness as `cam` projects
/// it, nothing negative infinity. A pixel the surfaces round it rise toward the eye from, on both sides, is in a corner, and as
/// dark as they rise, in pixels' worth of depth a pixel across. Over a plane the depth runs straight, so the pixels across from
/// each other are as near on average as the one between them: a flat face takes no shadow, nor does an edge that stands out.
fn ambient(depth: &[f32], (w, h): (usize, usize), cam: &Camera, cancelled: &(dyn Fn() -> bool + Sync)) -> Vec<f32> {
    let at = |x: i64, y: i64| -> Option<f64> {
        let inside = x >= 0 && y >= 0 && x < w as i64 && y < h as i64;
        inside.then(|| depth.get(y as usize * w + x as usize)).flatten().map(|d| f64::from(*d)).filter(|d| d.is_finite())
    };
    per_pixel(
        (w, h),
        1.0,
        &|k| {
            let (x, y) = ((k % w) as i64, (k / w) as i64);
            let Some(z) = at(x, y) else { return 1.0 };
            let px = cam.slack(1.0, z);
            let (mut sum, mut n) = (0.0, 0.0);
            for (dx, dy) in AMBIENT.map(|(dx, dy)| (i64::from(dx), i64::from(dy))) {
                let (Some(a), Some(b)) = (at(x + dx, y + dy), at(x - dx, y - dy)) else { continue };
                let unit = px * ((dx * dx + dy * dy) as f64).sqrt();
                if !unit.is_finite() || unit <= 0.0 || (a - z).abs() > AMBIENT_REACH * unit || (b - z).abs() > AMBIENT_REACH * unit {
                    continue;
                }
                sum += ((a + b) / 2.0 - z) / unit;
                n += 1.0;
            }
            if n == 0.0 { 1.0 } else { (1.0 - AMBIENT_DARK * (sum / n).clamp(0.0, 1.0)) as f32 }
        },
        cancelled,
    )
}

/// Where a picture draws a silhouette `width` px wide, from its `depth` (as [`ambient`] reads it) and the `plane` each pixel
/// shows: wherever two neighbouring pixels are one on a surface and one on nothing, or on two surfaces [`OUTLINE_GAP`] pixels'
/// worth apart in depth, each pixel whose square `width + 1` across (from `width / 2` before it) holds both is outlined. So a
/// straight outline is `width` px wide, about the line between what stands in front and what is behind.
fn outlines(
    depth: &[f32],
    plane: &(dyn Fn(usize) -> Option<usize> + Sync),
    lined: &(dyn Fn(usize, usize) -> bool + Sync),
    (w, h): (usize, usize),
    cam: &Camera,
    width: u32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<bool> {
    let near = |k: usize| depth.get(k).copied().filter(|d| d.is_finite());
    let gap = |k: usize, n: usize| match (near(k), near(n)) {
        (Some(a), Some(b)) => plane(k) != plane(n) && f64::from((a - b).abs()) > cam.slack(OUTLINE_GAP, f64::from(a.max(b))),
        (a, b) => a.is_some() != b.is_some(),
    };
    let gap = |k: usize, n: usize| gap(k, n) && lined(k, n);
    let across: Vec<bool> = per_pixel((w, h), false, &|k| k % w + 1 < w && gap(k, k + 1), cancelled);
    let down: Vec<bool> = per_pixel((w, h), false, &|k| k / w + 1 < h && gap(k, k + w), cancelled);
    // Whether `mask` holds anywhere `lo..=hi` from each pixel, along a row or down a column.
    let spread = |mask: &[bool], (lo, hi): (i64, i64), along: bool| -> Vec<bool> {
        per_pixel(
            (w, h),
            false,
            &|k| {
                let (x, y) = ((k % w) as i64, (k / w) as i64);
                (lo..=hi).any(|d| {
                    let (qx, qy) = if along { (x + d, y) } else { (x, y + d) };
                    qx >= 0 && qy >= 0 && qx < w as i64 && qy < h as i64 && mask.get(qy as usize * w + qx as usize) == Some(&true)
                })
            },
            cancelled,
        )
    };
    let (a, b) = (i64::from(width / 2), i64::from(width - width / 2));
    let across = spread(&spread(&across, (-a, b - 1), true), (-a, b), false);
    let down = spread(&spread(&down, (-a, b), true), (-a, b - 1), false);
    per_pixel((w, h), false, &|k| across[k] || down[k], cancelled)
}

/// Whether two neighbouring pixels of a `w` by `h` picture on different planes may have a line between them: always but where one
/// is on a soft surface ([`SOFT_PLANE`]), a low-poly plant. A plant has no line of its own, against another, the sky or what is
/// behind it; what stands in front of one keeps its line, told by lying nearer than the plant by [`OUTLINE_GAP`] pixels' worth
/// and twice as much again as it slopes a pixel, so the ground a trunk stands in, near it in depth, draws none round its foot.
/// `gpu.wgsl`'s `line_between` is the same rule.
fn line_between(
    (k, n): (usize, usize),
    (w, h): (usize, usize),
    depth: &[f32],
    plane: &dyn Fn(usize) -> Option<usize>,
    cam: &Camera,
) -> bool {
    let (a, b) = (plane(k), plane(n));
    let (hard, soft) = match (a.is_some_and(is_soft), b.is_some_and(is_soft)) {
        (false, false) => return true,
        (true, true) => return false,
        (true, false) => (n, k),
        (false, true) => (k, n),
    };
    let at = |k: usize| depth.get(k).copied().filter(|d| d.is_finite()).map(f64::from);
    let (Some(front), Some(back)) = (at(hard), at(soft)) else { return false };
    // The pixel past the hard one, away from the soft one: how its surface slopes there.
    let past = (2 * hard).checked_sub(soft).filter(|p| *p < w * h && (p / w == hard / w || p % w == hard % w));
    let slope = past.filter(|p| plane(*p) == plane(hard)).and_then(at).map_or(0.0, |d| (d - front).abs());
    front - back > cam.slack(OUTLINE_GAP, front) + 2.0 * slope
}

/// Whether pixel `k` of a `w` by `h` picture is on an edge, as each pixel's `plane` (none: nothing there) and whether a scan's
/// point is drawn there (`dot`, never an edge's neighbour) say: where its plane changes to the pixel's right or below it. And a
/// surface two pixels across between others (a face seen nearly edge on, a door leaf's top under its head) is edge throughout:
/// otherwise its own colour shows between its two lines a pixel here and there, as a broken line. Two neighbours `lined` says have
/// no line between them have none ([`line_between`]). `gpu.wgsl`'s `edge_at` is the same rule.
fn edge_at(
    k: usize,
    (w, h): (usize, usize),
    plane: &dyn Fn(usize) -> Option<usize>,
    dot: &dyn Fn(usize) -> bool,
    lined: &dyn Fn(usize, usize) -> bool,
) -> bool {
    let (px, py) = (k % w, k / w);
    let here = plane(k);
    // Pixel `n` against its neighbour `by`, which is on this plane.
    let differs = |n: usize, by: usize| !dot(n) && plane(n) != here && lined(by, n);
    if (px + 1 < w && differs(k + 1, k)) || (py + 1 < h && differs(k + w, k)) {
        return true;
    }
    let same = |n: usize| !dot(n) && plane(n) == here;
    here.is_some()
        && ((px >= 1 && px + 2 < w && differs(k - 1, k) && same(k + 1) && differs(k + 2, k + 1))
            || (py >= 1 && py + 2 < h && differs(k - w, k) && same(k + w) && differs(k + 2 * w, k + w)))
}

/// `a`, and `b` over it: `b` as much as `weight` (0 to 1) says.
fn blend(a: Rgb, b: Rgb, weight: f64) -> Rgb {
    let m = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * weight.clamp(0.0, 1.0)).round() as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Halfway from `a` to `b`.
fn mix(a: Rgb, b: Rgb) -> Rgb {
    let m = |x: u8, y: u8| ((u16::from(x) + u16::from(y)) / 2) as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// The width of the film a lens's focal length is given for, mm: a 35 mm camera's, whose frame is 36 mm across.
pub const FILM: f64 = 36.0;
/// The lens a 3D view is first seen through in perspective, mm.
pub const LENS: f64 = 35.0;
/// The shortest and longest lenses a perspective view takes, mm.
pub const MIN_LENS: f64 = 10.0;
pub const MAX_LENS: f64 = 600.0;
/// How far in front of the eye a perspective picture begins, mm: what is nearer is cut away, on the processor and the card.
pub const NEAR: f64 = 10.0;

/// An oblique parallel projection a camera draws through: its kind and the editable angle and scale, kept in the camera
/// because the axes and the dual basis depend on them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObliqueView {
    pub kind: Oblique,
    /// Degrees from horizontal: the receding depth axis (Cavalier) or the plan's rotation (Military).
    pub angle: f64,
    /// Depth (Cavalier) or height (Military) scale; 1 is true length.
    pub scale: f64,
}

impl ObliqueView {
    /// A kind with the view's saved angle/scale, defaulting to 45° and 1 where unset.
    pub fn new(kind: Oblique, angle: Option<f64>, scale: Option<f64>) -> ObliqueView {
        ObliqueView {
            kind,
            angle: angle.filter(|a| a.is_finite()).unwrap_or(OBLIQUE_ANGLE),
            scale: scale.filter(|s| s.is_finite()).unwrap_or(OBLIQUE_SCALE),
        }
    }

    /// The oblique projection of 3D view `v`, if it has one.
    pub fn from_view(v: &crate::model::View3D) -> Option<ObliqueView> {
        v.oblique.map(|kind| ObliqueView::new(kind, v.oblique_angle, v.oblique_scale))
    }
}

/// Where the 3D view looks from, and how much of the model its picture holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Degrees counter-clockwise from east, around the model, of where it looks from.
    pub azimuth: f64,
    /// Degrees above the horizon it looks down from, within ±89.
    pub elevation: f64,
    /// Pixels per mm: at the target, in perspective.
    pub scale: f64,
    /// The model point in the middle of the picture.
    pub target: P3,
    pub width: u32,
    pub height: u32,
    /// In perspective, the focal length of the lens it looks through: mm on a 35 mm camera, whose film ([`FILM`]) is the
    /// picture's width. None for a parallel (axonometric) view. The eye stands back from the target as far as makes `scale`
    /// true there, so orbiting turns it about the target, panning carries both, and zooming walks it in.
    pub lens: Option<f64>,
    /// The oblique parallel projection it uses; None for an ordinary orthographic or perspective view. Oblique axes apply
    /// only while `lens` is none (perspective takes priority, like a stored oblique on a perspective view).
    pub oblique: Option<ObliqueView>,
}

/// A camera's projection, its axes worked out once for the many points of a picture.
#[derive(Clone, Copy)]
pub(crate) struct Projector {
    back: P3,
    right: P3,
    up: P3,
    target: P3,
    middle: (f64, f64),
    scale: f64,
    /// In perspective: the focal length in px, and how far the eye is from the target, mm.
    eye: Option<(f64, f64)>,
}

impl Projector {
    /// The pixel `p` shows at, and how near the camera it is (larger is nearer): mm toward the camera from the target in a
    /// parallel view; in perspective, `d² / a - d` for a point `a` in front of an eye `d` from the target, which is as near as
    /// that is at the target and, as `1 / a` is, runs straight across the picture of a plane. Behind the eye, not a number.
    fn at(&self, p: P3) -> (f64, f64, f64) {
        let d = sub(p, self.target);
        let (x, y, z) = (dot(d, self.right), dot(d, self.up), dot(d, self.back));
        match self.eye {
            None => (self.middle.0 + x * self.scale, self.middle.1 - y * self.scale, z),
            Some((f, e)) => {
                let ahead = e - z;
                if ahead.is_nan() || ahead <= 0.0 {
                    return (f64::NAN, f64::NAN, f64::NEG_INFINITY);
                }
                (self.middle.0 + x * f / ahead, self.middle.1 - y * f / ahead, e * e / ahead - e)
            }
        }
    }

    /// [`Camera::in_front`], through this projector.
    fn line_in_front(&self, a: P3, b: P3) -> Option<[P3; 2]> {
        let (da, db) = (self.ahead(a) - NEAR, self.ahead(b) - NEAR);
        match (da >= 0.0, db >= 0.0) {
            (true, true) => Some([a, b]),
            (false, false) => None,
            _ => {
                let cut = add(a, mul(sub(b, a), da / (da - db)));
                Some(if da >= 0.0 { [a, cut] } else { [cut, b] })
            }
        }
    }

    /// How far in front of the eye `p` is, mm; infinitely, in a parallel view.
    fn ahead(&self, p: P3) -> f64 {
        self.eye.map_or(f64::INFINITY, |(_, e)| e - dot(sub(p, self.target), self.back))
    }

    /// How many pixels a millimetre takes across the picture `ahead` mm in front of the eye: the same everywhere in a parallel
    /// view.
    fn px_per_mm(&self, ahead: f64) -> f64 {
        match self.eye {
            None => self.scale,
            Some((f, _)) => f / ahead,
        }
    }

    /// The parts of triangle `p` at least [`NEAR`] in front of the eye, each as the weights of its corners on `p`'s: the
    /// triangle itself where it all is, none where none of it is.
    fn in_front(&self, p: &[P3; 3]) -> ([[P3; 3]; 2], usize) {
        const ONE: [P3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let ahead = p.map(|q| self.ahead(q) - NEAR);
        if ahead.iter().all(|a| *a >= 0.0) {
            return ([ONE, ONE], 1);
        }
        // Sutherland and Hodgman's clipping, to one plane: three corners in, four at most out.
        let mut ring: [P3; 4] = [[0.0; 3]; 4];
        let mut n = 0;
        for k in 0..3 {
            let (j, a, b) = ((k + 1) % 3, ahead[k], ahead[(k + 1) % 3]);
            if a >= 0.0 {
                ring[n.min(3)] = ONE[k];
                n += 1;
            }
            if (a >= 0.0) != (b >= 0.0) && (a - b).abs() > 0.0 {
                let t = a / (a - b);
                ring[n.min(3)] = std::array::from_fn(|i| ONE[k][i] * (1.0 - t) + ONE[j][i] * t);
                n += 1;
            }
        }
        match n {
            3 => ([[ring[0], ring[1], ring[2]], ONE], 1),
            4 => ([[ring[0], ring[1], ring[2]], [ring[0], ring[2], ring[3]]], 2),
            _ => ([ONE, ONE], 0),
        }
    }
}

/// The points weights `w` give on triangle `p`'s corners.
pub(crate) fn weighed(p: &[P3; 3], w: &[P3; 3]) -> [P3; 3] {
    w.map(|w| std::array::from_fn(|i| w[0] * p[0][i] + w[1] * p[1][i] + w[2] * p[2][i]))
}

impl Camera {
    /// Toward the camera, and the picture's right and up, in the model. Oblique kinds give their non-orthonormal axes;
    /// in perspective the oblique flag is ignored.
    pub fn axes(&self) -> (P3, P3, P3) {
        if self.lens.is_none()
            && let Some(oblique) = self.oblique
        {
            return oblique_axes(oblique);
        }
        let (a, e) = (self.azimuth.to_radians(), self.elevation.clamp(-STEEPEST, STEEPEST).to_radians());
        let back = [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()];
        let right = [-a.sin(), a.cos(), 0.0];
        (back, right, cross(back, right))
    }

    pub(crate) fn projector(&self) -> Projector {
        let (back, right, up) = self.axes();
        let eye = self.focal().zip(self.eye_distance());
        let middle = (f64::from(self.width) / 2.0, f64::from(self.height) / 2.0);
        Projector { back, right, up, target: self.target, middle, scale: self.scale, eye }
    }

    /// In perspective, the lens's focal length in px.
    fn focal(&self) -> Option<f64> {
        let lens = self.lens.filter(|l| l.is_finite() && *l > 0.0)?;
        Some(f64::from(self.width.max(1)) * lens / FILM)
    }

    /// In perspective, how far the eye is from the target, mm.
    pub fn eye_distance(&self) -> Option<f64> {
        Some(self.focal()? / self.scale.max(1e-12))
    }

    /// In perspective, where the eye is.
    pub fn eye(&self) -> Option<P3> {
        let (back, ..) = self.axes();
        Some(add(self.target, mul(back, self.eye_distance()?)))
    }

    /// In perspective, how high the eye is, mm.
    pub fn eye_elevation(&self) -> Option<f64> {
        Some(self.eye()?[2])
    }

    /// The eye raised or lowered to height `z` (in perspective; a parallel view is as it was), looking at the same target from
    /// as far across the plan: it looks down, or up, the more for it.
    pub fn with_eye_elevation(self, z: f64) -> Camera {
        let (Some(eye), Some(f)) = (self.eye(), self.focal()) else { return self };
        if !z.is_finite() {
            return self;
        }
        let across = (eye[0] - self.target[0]).hypot(eye[1] - self.target[1]).max(1e-6);
        let elevation = (z - self.target[2]).atan2(across).to_degrees().clamp(-89.0, 89.0);
        let d = across / elevation.to_radians().cos();
        Camera { elevation, scale: (f / d).clamp(1e-6, 50.0), ..self }
    }

    /// The picture made `width` by `height` px, through `lens` (none for a parallel view). In perspective the eye stays where
    /// it stood, so a wider picture or a longer lens takes in less round the target; a parallel view keeps its scale, and
    /// one turned to perspective keeps it at the target.
    pub fn sized(self, width: u32, height: u32, lens: Option<f64>) -> Camera {
        let next = Camera { width, height, lens, ..self };
        match (self.eye_distance(), next.focal()) {
            (Some(d), Some(f)) => Camera { scale: (f / d).clamp(1e-6, 50.0), ..next },
            _ => next,
        }
    }

    /// The camera that stands at `eye`, looking at `target`, through `lens`, into a picture `width` by `height` px: the
    /// exact view of [`ViewCamera`](crate::model::ViewCamera) (its eye and target), so `eye()` is `eye` and `target` is
    /// `target` — the render path for a camera view. Its azimuth and elevation are the direction from the eye to the
    /// target, as [`axes`](Self::axes) reads them.
    pub fn at(eye: P3, target: P3, lens: f64, width: u32, height: u32) -> Camera {
        let lens = lens.clamp(MIN_LENS, MAX_LENS);
        let back = sub(eye, target);
        let d = dot(back, back).sqrt().max(1e-9);
        let back = mul(back, 1.0 / d);
        // The angle of `back`, as axes() rebuilds it: up within ±89°, short of straight up or down, where the azimuth the
        // picture turns by would be lost; and round from east.
        let elevation = back[2].clamp(-1.0, 1.0).asin().to_degrees().clamp(-89.0, 89.0);
        let azimuth = back[1].atan2(back[0]).to_degrees();
        let f = f64::from(width.max(1)) * lens / FILM;
        let scale = (f / d).clamp(1e-6, 50.0);
        Camera { azimuth, elevation, scale, target, width, height, lens: Some(lens), oblique: None }
    }

    /// Parallel camera from `eye` toward `target`: same direction as [`Camera::at`], no lens, explicit scale and size.
    pub fn parallel_at(eye: P3, target: P3, scale: f64, width: u32, height: u32) -> Camera {
        let mut back = sub(eye, target);
        let d = dot(back, back).sqrt().max(1e-9);
        back = mul(back, 1.0 / d);
        let elevation = back[2].clamp(-1.0, 1.0).asin().to_degrees().clamp(-89.0, 89.0);
        let azimuth = back[1].atan2(back[0]).to_degrees();
        Camera { azimuth, elevation, scale, target, width, height, lens: None, oblique: None }
    }

    /// The pixel `p` shows at, and how near the camera it is (larger is nearer): mm toward the camera from the target in a
    /// parallel view, and as near as that at the target in perspective (where it is `d² / a - d` for a point `a` in front of
    /// an eye `d` from the target, which runs straight across the picture of a plane). Behind the eye, not a number.
    pub fn project(&self, p: P3) -> (f64, f64, f64) {
        self.projector().at(p)
    }

    /// [`project`](Self::project) for many points in a row: what is the same for all of them worked out once.
    pub fn projected(&self) -> impl Fn(P3) -> (f64, f64, f64) + use<> {
        let to = self.projector();
        move |p| to.at(p)
    }

    /// The model point that pixel `(x, y)` shows at nearness `z`, as [`project`](Self::project) gives it.
    pub fn point_at(&self, (x, y): (f64, f64), z: f64) -> P3 {
        let (back, right, up) = self.axes();
        let (i_right, i_up, i_back) = dual_axes(back, right, up);
        let (sx, sy) =
            ((x - f64::from(self.width) / 2.0) / self.scale.max(1e-12), (f64::from(self.height) / 2.0 - y) / self.scale.max(1e-12));
        match (self.eye(), self.eye_distance()) {
            (Some(eye), Some(d)) => {
                let p = add(self.target, add(mul(i_right, sx), mul(i_up, sy)));
                add(eye, mul(sub(p, eye), d / (z + d)))
            }
            _ => add(self.target, add(add(mul(i_right, sx), mul(i_up, sy)), mul(i_back, z))),
        }
    }

    /// The line of sight through pixel `at`, as two points on it: the first in front of everything (in perspective, the eye), the
    /// second further from the camera. What lies behind the target is on it as what lies before it is.
    pub fn sight(&self, at: (f64, f64)) -> [P3; 2] {
        /// In a parallel view, how far before the target it starts, mm: 10 km.
        const BEFORE: f64 = 1e7;
        let on = self.point_at(at, 0.0);
        [self.eye().unwrap_or_else(|| self.point_at(at, BEFORE)), on]
    }

    /// Toward the camera from `p`: from anywhere the same way in a parallel view, toward the eye in perspective.
    pub fn toward(&self, p: P3) -> P3 {
        match self.eye() {
            Some(eye) => sub(eye, p),
            None => self.axes().0,
        }
    }

    /// What of the line from `a` to `b` is at least [`NEAR`] in front of the eye: all of it in a parallel view.
    pub fn in_front(&self, a: P3, b: P3) -> Option<[P3; 2]> {
        self.projector().line_in_front(a, b)
    }

    /// How much nearer, in nearness as [`project`](Self::project) gives it, a surface may be than a line at nearness `z` and
    /// leave it showing: `px` pixels' worth, which in perspective is less the further off it is.
    pub fn slack(&self, px: f64, z: f64) -> f64 {
        let base = px / self.scale.max(1e-9);
        match self.eye_distance() {
            Some(d) => base * (1.0 + z / d).max(0.0),
            None => base,
        }
    }

    /// The point at pixel `(x, y)` on the horizontal plane at height `z`; none where the view is
    /// level with it, or in perspective where the plane is behind the eye there.
    pub fn on_plane(&self, at: (f64, f64), z: f64) -> Option<P3> {
        let (_, _, i_back) = self.ray_axes();
        let p = self.unproject(at);
        let (from, along) = match self.eye() {
            Some(eye) => (eye, unit(sub(p, eye))),
            None => (p, i_back),
        };
        let t = (z - from[2]) / along[2];
        (along[2].abs() > 1e-9 && t.is_finite() && (self.lens.is_none() || t > 0.0)).then(|| add(from, mul(along, t)))
    }

    /// The point at pixel `(x, y)` on `plane`, level or sloped; none where the view runs along it, or in perspective where it
    /// is behind the eye there.
    pub fn on_slope(&self, at: (f64, f64), plane: Plane) -> Option<P3> {
        let (_, _, i_back) = self.ray_axes();
        let p = self.unproject(at);
        let (from, along) = match self.eye() {
            Some(eye) => (eye, unit(sub(p, eye))),
            None => (p, i_back),
        };
        // Along the ray, the height left over the plane falls by `rate` a mm.
        let rate = along[2] - plane.g.0 * along[0] - plane.g.1 * along[1];
        let t = (plane.at(P2(from[0], from[1])) - from[2]) / rate;
        (rate.abs() > 1e-9 && t.is_finite() && (self.lens.is_none() || t > 0.0)).then(|| add(from, mul(along, t)))
    }

    /// The model point at pixel `at`, `z` toward the camera from the plane through the target (as `project` says it).
    pub fn at_depth(&self, at: (f64, f64), z: f64) -> P3 {
        let (_, _, i_back) = self.ray_axes();
        add(self.unproject(at), mul(i_back, z))
    }

    /// The point at pixel `(x, y)` on the plane through `origin` square to `normal`; none where the view is edge-on to it, or
    /// in perspective where the plane is behind the eye there.
    pub fn on(&self, at: (f64, f64), origin: P3, normal: P3) -> Option<P3> {
        let (_, _, i_back) = self.ray_axes();
        let p = self.unproject(at);
        let (from, along) = match self.eye() {
            Some(eye) => (eye, unit(sub(p, eye))),
            None => (p, i_back),
        };
        let facing = dot(along, normal);
        let t = dot(sub(origin, from), normal) / facing;
        (facing.abs() > 1e-9 && t.is_finite() && (self.lens.is_none() || t > 0.0)).then(|| add(from, mul(along, t)))
    }

    /// The model point at pixel `(x, y)` on the plane through the target, square to the view.
    pub fn unproject(&self, (x, y): (f64, f64)) -> P3 {
        let (i_right, i_up, _) = self.ray_axes();
        let (sx, sy) =
            ((x - f64::from(self.width) / 2.0) / self.scale.max(1e-12), (f64::from(self.height) / 2.0 - y) / self.scale.max(1e-12));
        add(self.target, add(mul(i_right, sx), mul(i_up, sy)))
    }

    /// The dual axes `(i_right, i_up, i_back)` of this camera, whose ray along `i_back` is constant in screen space.
    fn ray_axes(&self) -> (P3, P3, P3) {
        let (back, right, up) = self.axes();
        dual_axes(back, right, up)
    }

    /// Turned `around` degrees about the target and raised `up` degrees. The azimuth stays within
    /// (-180, 180].
    pub fn orbit(self, around: f64, up: f64) -> Camera {
        let a = (self.azimuth + around).rem_euclid(360.0);
        Camera {
            azimuth: if a > 180.0 { a - 360.0 } else { a },
            elevation: (self.elevation + up).clamp(-STEEPEST, STEEPEST),
            oblique: None,
            ..self
        }
    }

    /// Moved so the model point under pixel `from` comes under pixel `to`: in perspective, the point on the plane through
    /// the target.
    pub fn pan(self, from: (f64, f64), to: (f64, f64)) -> Camera {
        Camera { target: add(self.target, sub(self.unproject(from), self.unproject(to))), ..self }
    }

    /// Zoomed by `factor` about pixel `at`, which keeps its model point (in perspective, on the plane through the target,
    /// which the eye walks toward).
    pub fn zoom(self, factor: f64, at: (f64, f64)) -> Camera {
        let p = self.unproject(at);
        let zoomed = Camera { scale: (self.scale * factor).clamp(1e-6, 50.0), ..self };
        zoomed.pan(zoomed.project_xy(p), at)
    }

    /// Turned as [`orbit`](Self::orbit) turns it, but about `pivot` rather than the target: the whole camera turns round
    /// `pivot` as its axes turn, so `pivot` stays on the pixel it showed at, in perspective too.
    /// With no rotation, keep an in-range camera unchanged. Reprojecting the target each frame would introduce
    /// rounding drift in idle fly mode and when an orbit drag stops moving.
    pub fn orbit_about(self, around: f64, up: f64, pivot: P3) -> Camera {
        let in_range = self.azimuth > -180.0 && self.azimuth <= 180.0 && self.elevation.abs() <= STEEPEST;
        if around == 0.0 && up == 0.0 && in_range {
            return self;
        }
        let turned = self.orbit(around, up);
        if self.oblique.is_some() {
            return turned;
        }
        let ((b0, r0, u0), (b1, r1, u1)) = (self.axes(), turned.axes());
        let v = sub(self.target, pivot);
        let target = add(pivot, add(add(mul(b1, dot(v, b0)), mul(r1, dot(v, r0))), mul(u1, dot(v, u0))));
        if target.iter().all(|x| x.is_finite()) { Camera { target, ..turned } } else { turned }
    }

    /// Zoomed by `factor` toward `pivot`, which stays on the pixel it showed at: everything closes in on it, the target and
    /// (in perspective) the eye, as [`zoom`](Self::zoom) closes in on the point on the plane through the target.
    pub fn zoom_about(self, factor: f64, pivot: P3) -> Camera {
        let scale = (self.scale * factor).clamp(1e-6, 50.0);
        let k = scale / self.scale;
        let target = add(pivot, mul(sub(self.target, pivot), 1.0 / k));
        if k.is_finite() && k > 0.0 && target.iter().all(|x| x.is_finite()) { Camera { scale, target, ..self } } else { self }
    }

    /// Flown, as the 3D view's fly mode moves it: turned `around` degrees and up `up` degrees about the eye (the target about
    /// the target in a parallel view), as [`orbit`](Self::orbit) turns its axes, so the eye stands still and looks elsewhere;
    /// then carried `step` mm: forward where it now looks, to the picture's right, and straight up. The eye and the target go
    /// together, so it sees as far as before.
    pub fn flown(self, step: P3, around: f64, up: f64) -> Camera {
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (around, up) = (finite(around), finite(up));
        let turned = self.orbit_about(around, up, self.eye().unwrap_or(self.target));
        let (back, right, _) = turned.axes();
        let [ahead, aside, rise] = step.map(finite);
        let moved = add(add(mul(back, -ahead), mul(right, aside)), [0.0, 0.0, rise]);
        let target = add(turned.target, moved);
        if target.iter().all(|x| x.is_finite() && x.abs() < 1e12) { Camera { target, ..turned } } else { turned }
    }

    /// How far, mm, a drag on the picture from pixel `from` to pixel `to` moves model point `at` along the model's axis `axis`
    /// (0 for x, 1 for y, 2 for z): the drag's part along that axis as the picture shows it there. None where the axis points
    /// at the camera.
    pub fn along(&self, axis: usize, at: P3, from: (f64, f64), to: (f64, f64)) -> Option<f64> {
        let unit: P3 = std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        // In perspective, a mm along the axis shows shorter the further off it is: the point on the axis through `at` nearest
        // the line from the eye through each pixel, so what is dragged stays under the pointer.
        if let Some(eye) = self.eye() {
            let on_axis = |q: (f64, f64)| {
                let ray = sub(self.unproject(q), eye);
                let (b, c, w) = (dot(unit, ray), dot(ray, ray), sub(at, eye));
                let square = c - b * b;
                (axis < 3 && square > 1e-9 * c).then(|| (b * dot(ray, w) - c * dot(unit, w)) / square)
            };
            return Some(on_axis(to)? - on_axis(from)?).filter(|d| d.is_finite());
        }
        let (o, e) = (self.project_xy(at), self.project_xy(add(at, unit)));
        let (dx, dy) = (e.0 - o.0, e.1 - o.1);
        let shown = dx * dx + dy * dy;
        // Less than a twentieth of a pixel for 100 m: square to the picture.
        (axis < 3 && shown > (0.05 / 1e5f64).powi(2)).then_some(((to.0 - from.0) * dx + (to.1 - from.1) * dy) / shown)
    }

    fn project_xy(&self, p: P3) -> (f64, f64) {
        let (x, y, _) = self.project(p);
        (x, y)
    }
}

/// `cam` with its eye in the middle of `m`'s plan, 1.6 m up, a metre from its target and looking level through a 20 mm lens:
/// for tests of what a camera inside a building sees.
#[doc(hidden)]
pub fn inside(m: &Model, cam: Camera) -> Camera {
    let (lo, hi) = m.model_box().unwrap_or(([0.0; 3], [0.0; 3]));
    let cam = Camera { elevation: 0.0, lens: Some(20.0), oblique: None, ..cam };
    let (back, ..) = cam.axes();
    let middle = [(lo[0] + hi[0]) / 2.0 - back[0] * 1000.0, (lo[1] + hi[1]) / 2.0 - back[1] * 1000.0, 1600.0];
    let f = cam.focal().unwrap_or(1.0);
    Camera { target: middle, scale: f / 1000.0, ..cam }
}

/// A rectangle of a plane drawn into a 3D picture as a work plane is shown, and its patch (`Image::draw_marks`, and the card's
/// `fs_marks`): from `lo` to `hi` along its `axes` (across it and up it, unit and square to each other) from `origin`,
/// filled with `fill`, grid lines `step` apart through `origin` (none for 0) in `grid`, and its outline `edge_width` pixels
/// wide inside it in `edge`. Each colour is premultiplied red, green, blue and alpha, laid over what is there. It is depth
/// tested as a surface is: hidden where an opaque surface stands nearer the camera, by more than half a pixel's worth (so
/// a face it lies on, a level's floor top, doesn't hide it), and seen through its fill elsewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneMark {
    pub origin: P3,
    pub axes: (P3, P3),
    pub lo: (f64, f64),
    pub hi: (f64, f64),
    pub step: f64,
    pub fill: [u8; 4],
    pub grid: [u8; 4],
    pub edge: [u8; 4],
    pub edge_width: f64,
}

/// How much nearer than a mark, in pixels' worth of depth, a surface must be to hide it: the card's `MARK_SLACK`.
pub const MARK_SLACK: f64 = 0.5;

/// `c` laid over `under`, both premultiplied and 0 to 255, unclamped: the card blends a pixel's marks so, then lays them over
/// the picture once.
fn laid(c: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let keep = 1.0 - c[3] / 255.0;
    std::array::from_fn(|i| c[i] + under[i] * keep)
}

/// Mark `m` laid over what `acc` holds of the marks before it at each pixel (`width` by `height`), hidden where `depth`
/// (nearness, as [`Camera::project`] gives it; none for a picture with no surfaces) says an opaque surface is nearer.
fn paint_mark(acc: &mut [[f32; 4]], depth: &[f32], (w, h): (usize, usize), cam: &Camera, m: &PlaneMark) {
    let (across, up) = m.axes;
    let normal = unit(cross(across, up));
    if acc.len() < w * h {
        return;
    }
    // Where each pixel's ray meets the plane, in its axes, and how near the camera that is.
    let at: Vec<Option<(f64, f64, f64)>> = (0..w * h)
        .map(|k| {
            let p = cam.on(((k % w) as f64 + 0.5, (k / w) as f64 + 0.5), m.origin, normal)?;
            let d = sub(p, m.origin);
            Some((dot(d, across), dot(d, up), cam.project(p).2))
        })
        .collect();
    let float = |c: [u8; 4]| c.map(f32::from);
    let near = |v: f64, mark: f64, reach: f64| (v - mark).abs() <= reach;
    let (lo, hi) = (m.lo, m.hi);
    for k in 0..w * h {
        let Some((u, v, z)) = at[k] else { continue };
        if u < lo.0 || u > hi.0 || v < lo.1 || v > hi.1 {
            continue;
        }
        if depth.get(k).is_some_and(|s| s.is_finite() && f64::from(*s) > z + cam.slack(MARK_SLACK, z)) {
            continue;
        }
        // How far the plane runs across a pixel here: half that either side of a line is that line's pixel.
        let next = |j: usize| at.get(j).copied().flatten();
        let (mut fu, mut fv) = (0.0f64, 0.0f64);
        for (ok, j) in [(k % w + 1 < w, k + 1), (k / w + 1 < h, k + w)] {
            if let Some((u2, v2, _)) = next(j).filter(|_| ok) {
                (fu, fv) = (fu.max((u2 - u).abs()), fv.max((v2 - v).abs()));
            }
        }
        let r = fu.max(fv) / 2.0;
        let e = 2.0 * r * m.edge_width;
        let mut c = float(m.fill);
        if near(u, lo.0, e) || near(u, hi.0, e) || near(v, lo.1, e) || near(v, hi.1, e) {
            c = laid(float(m.edge), c);
        } else if m.step > 0.0 && (near(u, (u / m.step).round() * m.step, r) || near(v, (v / m.step).round() * m.step, r)) {
            c = laid(float(m.grid), c);
        }
        acc[k] = laid(c, acc[k]);
    }
}

/// Each element's face on each of its planes (numbered one more, as a card's ids give them), as the processor names the face of
/// each triangle: what [`Image::from_card`] reads a pixel's face from, made once for a scene.
///
/// With it, the faces that show a surface pattern.
pub struct CardFaces(HashMap<(Id, u32), &'static str>, PlaneSurfaces);

impl CardFaces {
    pub(crate) fn of(scene: &Scene, surfaces: PlaneSurfaces) -> CardFaces {
        let mut face_of: HashMap<(Id, u32), &'static str> = HashMap::new();
        for (i, t) in scene.tris.iter().enumerate() {
            if let Some(plane) = scene.planes.get(i) {
                face_of.entry((t.owner, plane.saturating_add(1))).or_insert_with(|| scene.faces.get(i).unwrap_or(""));
            }
        }
        CardFaces(face_of, surfaces)
    }
}

/// A picture of the 3D view: its pixels, and which element each one shows.
#[derive(Clone)]
pub struct Image {
    /// The picture's own pixels, which a half picture makes half the view's.
    pub width: u32,
    pub height: u32,
    /// The view's logical size in pixels, which picking and points use: the same as `width` and `height` unless the picture
    /// was made at a scale (a half picture while the camera moves).
    pub view_width: u32,
    pub view_height: u32,
    /// Row by row: red, green, blue and alpha.
    pub rgba: Vec<u8>,
    /// Each pixel's triangle (`u32::MAX` for none), how near the camera the opaque surface there is (none in a wireframe),
    /// and each triangle's element.
    hit: Arc<Vec<u32>>,
    depth: Arc<Vec<f32>>,
    owners: Arc<Vec<Id>>,
    faces: Arc<Faces>,
    section_paint: Option<Arc<SectionPaint>>,
    /// The faces of a section's that show a surface pattern, for the drawing over it.
    surfaces: Option<Arc<Surfaces>>,
    /// The shadow map its shadows were cast by, which a section box's caps laid over it take theirs from (`caps.rs`).
    cast: Option<Arc<shadow::ShadowMap>>,
}

struct SectionPaint {
    base: Vec<u8>,
    edges: Vec<bool>,
}

impl Image {
    fn empty() -> Self {
        Self {
            width: 1,
            height: 1,
            view_width: 1,
            view_height: 1,
            rgba: vec![255; 4],
            hit: Arc::new(vec![u32::MAX]),
            depth: Arc::new(Vec::new()),
            owners: Arc::new(Vec::new()),
            faces: Arc::default(),
            section_paint: None,
            surfaces: None,
            cast: None,
        }
    }

    /// Paper with nothing on it, which parts of a picture too big to draw at once are [`put`](Self::put) on. It has no depth,
    /// so no [`point`](Self::point), as a wireframe has none.
    pub(crate) fn blank(width: u32, height: u32) -> Self {
        let n = width as usize * height as usize;
        Self {
            width,
            height,
            view_width: width,
            view_height: height,
            rgba: vec![255; 4 * n],
            hit: Arc::new(vec![u32::MAX; n]),
            ..Self::empty()
        }
    }

    /// The `size` pixels of `part` from `from` laid at `at`, with the elements and faces they show.
    pub(crate) fn put(&mut self, part: &Image, from: (u32, u32), at: (u32, u32), size: (u32, u32)) {
        let base = u32::try_from(self.owners.len()).unwrap_or(u32::MAX);
        Arc::make_mut(&mut self.owners).extend_from_slice(&part.owners);
        let faces = Arc::make_mut(&mut self.faces);
        faces.0.resize(base as usize, 0);
        faces.extend_codes(&part.faces.0);
        let hit = Arc::make_mut(&mut self.hit);
        let cols = size.0.min(part.width.saturating_sub(from.0)).min(self.width.saturating_sub(at.0)) as usize;
        let rows = size.1.min(part.height.saturating_sub(from.1)).min(self.height.saturating_sub(at.1));
        for row in 0..rows {
            let a = (from.1 + row) as usize * part.width as usize + from.0 as usize;
            let b = (at.1 + row) as usize * self.width as usize + at.0 as usize;
            if let (Some(to), Some(px)) = (self.rgba.get_mut(4 * b..4 * (b + cols)), part.rgba.get(4 * a..4 * (a + cols))) {
                to.copy_from_slice(px);
            }
            if let (Some(to), Some(seen)) = (hit.get_mut(b..b + cols), part.hit.get(a..a + cols)) {
                for (to, t) in to.iter_mut().zip(seen) {
                    *to = if *t == u32::MAX { *t } else { t.saturating_add(base) };
                }
            }
        }
        // The patterned faces it shows, one that goes on from another part held once, so its pattern is drawn once.
        if let Some(shown) = &part.surfaces {
            let mut all = self.surfaces.take().map_or_else(Surfaces::default, |s| {
                Arc::try_unwrap(s).unwrap_or_else(|s| Surfaces { list: s.list.clone(), of: s.of.clone() })
            });
            let places: Vec<u32> = (shown.list.iter())
                .map(|f| {
                    let same = |g: &PatternedFace| g.owner == f.owner && g.material == f.material && g.tris == f.tris;
                    let at = all.list.iter().position(same).unwrap_or_else(|| {
                        all.list.push(f.clone());
                        all.list.len() - 1
                    });
                    u32::try_from(at).unwrap_or(u32::MAX)
                })
                .collect();
            all.of.extend(shown.of.iter().filter_map(|(t, at)| Some((t.checked_add(base)?, *places.get(*at as usize)?))));
            self.surfaces = Some(Arc::new(all));
        }
    }

    pub(crate) fn section_edges(&self) -> Option<&[bool]> {
        self.section_paint.as_ref().map(|paint| paint.edges.as_slice())
    }

    pub(crate) fn set_section_edges(&mut self, edges: Vec<bool>) {
        self.section_paint = Some(Arc::new(SectionPaint { base: self.rgba.clone(), edges }));
    }

    /// A section's or an elevation's picture as a card drew it from `mesh` of `scene` ([`crate::render::SectionCard`]): its
    /// pixels `rgba`, `width` by `height`, and at each pixel the plane and the element the card's ids give (each one more than
    /// its number in the scene's planes and the mesh's owners; 0 for none). It picks, selects, tints and is covered as the
    /// processor's picture is: each pixel's element and the face of it there, by its plane, and its ink as the edges a tint
    /// takes whole. It has no depths.
    pub fn from_card(width: u32, height: u32, rgba: Vec<u8>, ids: &[[u32; 2]], mesh: &gpu::Mesh, faces: &CardFaces) -> Image {
        let n = (width as usize).saturating_mul(height as usize);
        let (face_of, faces_shown) = (&faces.0, &faces.1);
        let mut of: HashMap<u32, u32> = HashMap::new();
        // One slot for each element and plane a pixel shows, which the picture's `hit` points at.
        let mut slots: HashMap<[u32; 2], u32> = HashMap::new();
        let (mut owners, mut faces): (Vec<Id>, Vec<&'static str>) = (Vec::new(), Vec::new());
        let mut hit = vec![u32::MAX; n];
        for (k, [plane, owner]) in ids.iter().take(n).enumerate() {
            let Some(id) = owner.checked_sub(1).and_then(|o| mesh.owners.get(o as usize)).map(|o| o.id) else { continue };
            let slot = *slots.entry([*plane, *owner]).or_insert_with(|| {
                owners.push(id);
                faces.push(face_of.get(&(id, *plane)).copied().unwrap_or(""));
                let slot = u32::try_from(owners.len() - 1).unwrap_or(u32::MAX);
                if let Some(at) = plane.checked_sub(1).and_then(|p| faces_shown.1.get(&(id, p))) {
                    of.insert(slot, *at);
                }
                slot
            });
            if let Some(h) = hit.get_mut(k) {
                *h = slot;
            }
        }
        let mut rgba = rgba;
        rgba.resize(n * 4, 255);
        // A hidden-line picture's ink is its edges.
        let edges = rgba.as_chunks::<4>().0.iter().map(|px| Rgb(px[0], px[1], px[2]) != crate::render::PAPER).collect();
        Image {
            width,
            height,
            section_paint: Some(Arc::new(SectionPaint { base: rgba.clone(), edges })),
            surfaces: (!of.is_empty()).then(|| Arc::new(Surfaces { list: faces_shown.0.clone(), of })),
            rgba,
            hit: Arc::new(hit),
            depth: Arc::new(Vec::new()),
            owners: Arc::new(owners),
            faces: Arc::new(faces.into_iter().collect()),
            view_width: width,
            view_height: height,
            cast: None,
        }
    }

    /// Whether the picture is the view's own size, not a scaled stand-in while the camera moves.
    pub fn is_full(&self) -> bool {
        self.width == self.view_width && self.height == self.view_height
    }

    /// Repaint a section's hover/selection without rebuilding geometry or visibility.
    /// Returns false for other images, whose shaded transparency needs a different compositor.
    /// Picking, face information and coverage remain those of the original image.
    pub fn retint_section(&mut self, tints: &[(Id, Rgb)]) -> bool {
        let Some(paint) = &self.section_paint else { return false };
        self.rgba.clone_from(&paint.base);
        let tints: BTreeMap<Id, Rgb> = tints.iter().copied().collect();
        for (k, px) in self.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let tint = self.hit.get(k).and_then(|t| self.owners.get(*t as usize)).and_then(|o| tints.get(o));
            if let Some(tint) = tint {
                let c = if paint.edges.get(k).copied().unwrap_or(false) { *tint } else { mix(Rgb(px[0], px[1], px[2]), *tint) };
                px[..3].copy_from_slice(&[c.0, c.1, c.2]);
            }
        }
        true
    }

    /// Whether pixel `i` (row by row) shows nothing: no surface there, nothing seen through, no line or point drawn over the
    /// paper. Where a background shows.
    pub fn empty_at(&self, i: usize) -> bool {
        self.hit.get(i).is_none_or(|t| *t == u32::MAX) && self.rgba.get(i * 4..i * 4 + 3) == Some(&[PAPER.0, PAPER.1, PAPER.2][..])
    }

    /// Clears the paper round the model, so what is painted under the picture shows there.
    pub fn clear_paper(&mut self) {
        for i in 0..self.rgba.len() / 4 {
            if self.empty_at(i)
                && let Some(px) = self.rgba.get_mut(i * 4..i * 4 + 4)
            {
                px.fill(0);
            }
        }
    }

    /// The picture's pixel at view point `(x, y)`: the view's coordinates, which a scaled picture maps to its own.
    fn index(&self, x: f64, y: f64) -> Option<usize> {
        let (vw, vh) = (f64::from(self.view_width.max(1)), f64::from(self.view_height.max(1)));
        if !(x >= 0.0 && y >= 0.0 && x < vw && y < vh) {
            return None;
        }
        let px = (x * f64::from(self.width) / vw) as usize;
        let py = (y * f64::from(self.height) / vh) as usize;
        (px < self.width as usize && py < self.height as usize).then(|| py * self.width as usize + px)
    }

    /// The view point at the middle of the picture's pixel `k`.
    fn view_at(&self, k: usize) -> (f64, f64) {
        let w = self.width.max(1) as usize;
        (
            ((k % w) as f64 + 0.5) * f64::from(self.view_width) / f64::from(self.width.max(1)),
            ((k / w) as f64 + 0.5) * f64::from(self.view_height) / f64::from(self.height.max(1)),
        )
    }

    /// The project's own elements that it shows somewhere.
    pub(crate) fn elements_shown(&self) -> BTreeSet<Id> {
        let mut seen = vec![false; self.owners.len()];
        for &t in self.hit.iter() {
            if let Some(s) = seen.get_mut(t as usize) {
                *s = true;
            }
        }
        self.owners.iter().zip(seen).filter(|(id, s)| *s && !crate::link::is_linked(**id)).map(|(id, _)| *id).collect()
    }

    /// Each triangle it shows somewhere, once, in order.
    pub(crate) fn triangles_shown(&self) -> BTreeSet<u32> {
        let (mut out, mut last) = (BTreeSet::new(), u32::MAX);
        for &t in self.hit.iter() {
            if t != last && t != u32::MAX {
                out.insert(t);
            }
            last = t;
        }
        out
    }

    pub(crate) fn set_surfaces(&mut self, surfaces: Surfaces) {
        self.surfaces = Some(Arc::new(surfaces));
    }

    /// The patterned faces it shows; none where it shows none.
    pub(crate) fn surfaces(&self) -> Option<&Arc<Surfaces>> {
        self.surfaces.as_ref()
    }

    /// Which patterned face shows at `(x, y)`, from 0 to 1 across and down the picture.
    pub(crate) fn surface_at(&self, x: f64, y: f64) -> Option<u32> {
        self.surfaces.as_ref()?.of.get(&self.hit_at(x, y)?).copied()
    }

    /// Which element shows at `(x, y)`, from 0 to 1 across and down the picture.
    pub(crate) fn element_at(&self, x: f64, y: f64) -> Option<Id> {
        self.owners.get(self.hit_at(x, y)? as usize).copied()
    }

    fn hit_at(&self, x: f64, y: f64) -> Option<u32> {
        let at = |v: f64, n: u32| ((v * f64::from(n)).max(0.0) as usize).min((n as usize).saturating_sub(1));
        self.hit.get(at(y, self.height) * self.width as usize + at(x, self.width)).copied()
    }

    /// Whether it is `other` to the pixel: its colours, and what each pixel picks, its face, and whether it's covered.
    #[cfg(test)]
    pub(crate) fn same_as(&self, other: &Image) -> Result<(), String> {
        if (self.width, self.height) != (other.width, other.height) {
            return Err(format!("{}x{} against {}x{}", self.width, self.height, other.width, other.height));
        }
        for y in 0..self.height {
            for x in 0..self.width {
                let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let k = 4 * (y as usize * self.width as usize + x as usize);
                let (a, b) = (self.rgba.get(k..k + 4), other.rgba.get(k..k + 4));
                let mine = (a, self.pick(fx, fy), self.face(fx, fy), self.covered(fx, fy));
                let theirs = (b, other.pick(fx, fy), other.face(fx, fy), other.covered(fx, fy));
                if mine != theirs {
                    return Err(format!("pixel ({x}, {y}): {mine:?} against {theirs:?}"));
                }
            }
        }
        Ok(())
    }

    /// A plane drawn into the picture taken through `cam`, as a work plane is shown: the patch of it from `lo` to `hi` (along
    /// `across` and `up` from `origin`, unit and square to each other) tinted, with grid lines `step` apart through `origin`
    /// and its outline, a pixel wide wherever it is seen. Each colour is premultiplied red, green, blue and alpha, laid over
    /// what is there. Only where no opaque surface stands nearer the camera than the plane: a form in front of it hides it,
    /// one behind it is seen through its tint ([`PlaneMark`]).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_plane(
        &mut self,
        cam: &Camera,
        origin: P3,
        axes: (P3, P3),
        (lo, hi): ((f64, f64), (f64, f64)),
        step: f64,
        fill: [u8; 4],
        grid: [u8; 4],
        edge: [u8; 4],
    ) {
        self.draw_marks(cam, &[PlaneMark { origin, axes, lo, hi, step, fill, grid, edge, edge_width: 1.0 }]);
    }

    /// `marks` drawn into the picture taken through `cam`, one over another, each where no opaque surface stands nearer.
    pub fn draw_marks(&mut self, cam: &Camera, marks: &[PlaneMark]) {
        let mut rgba = std::mem::take(&mut self.rgba);
        self.mark(&mut rgba, cam, marks);
        self.rgba = rgba;
    }

    /// `marks` drawn over `rgba` (red, green, blue and alpha, as big as this picture: this picture's pixels as they are
    /// shown), as [`draw_marks`](Self::draw_marks) draws them into it, hidden where this picture's opaque surfaces are nearer.
    pub fn mark(&self, rgba: &mut [u8], cam: &Camera, marks: &[PlaneMark]) {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut acc = vec![[0.0f32; 4]; w * h];
        for m in marks {
            paint_mark(&mut acc, &self.depth, (w, h), cam, m);
        }
        // All of a pixel's marks laid over it at once, as the card blends them.
        for (px, c) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(&acc).filter(|(_, c)| c[3] > 0.0 || c[..3].iter().any(|v| *v > 0.0)) {
            let under = [f32::from(px[0]), f32::from(px[1]), f32::from(px[2]), 255.0];
            let out = laid(*c, under);
            for i in 0..3 {
                px[i] = out[i].round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// The line from `a` to `b` drawn into the picture taken through `cam`, `width` pixels wide in `color` (premultiplied red,
    /// green, blue and alpha, laid over what is there), where no opaque surface stands nearer than it by more than
    /// [`MARK_SLACK`] pixels' worth: a line a form stands in front of is hidden there, as a mark is.
    pub fn draw_line(&mut self, cam: &Camera, [a, b]: [P3; 2], width: f64, color: [u8; 4]) {
        let (w, h) = (self.width as usize, self.height as usize);
        let Some([a, b]) = cam.in_front(a, b) else { return };
        let (pa, pb) = (cam.project(a), cam.project(b));
        if ![pa.0, pa.1, pb.0, pb.1].iter().all(|v| v.is_finite()) {
            return;
        }
        // A step at most half a pixel along it on screen, each step's point found along the line in the model.
        let long = ((pb.0 - pa.0).hypot(pb.1 - pa.1) * 2.0).ceil().min(1e5) as usize + 1;
        let reach = (width / 2.0).max(0.5);
        let mut done = vec![false; w * h];
        for i in 0..=long {
            let t = i as f64 / long as f64;
            let (x, y, z) = cam.project(add(a, mul(sub(b, a), t)));
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                continue;
            }
            let (x0, x1) = ((x - reach).floor().max(0.0) as usize, ((x + reach).ceil().max(0.0) as usize).min(w));
            let (y0, y1) = ((y - reach).floor().max(0.0) as usize, ((y + reach).ceil().max(0.0) as usize).min(h));
            for py in y0..y1 {
                for px in x0..x1 {
                    let k = py * w + px;
                    let (cx, cy) = (px as f64 + 0.5, py as f64 + 0.5);
                    if done[k] || (cx - x).abs() > reach || (cy - y).abs() > reach {
                        continue;
                    }
                    if self.depth.get(k).is_some_and(|s| s.is_finite() && f64::from(*s) > z + cam.slack(MARK_SLACK, z)) {
                        continue;
                    }
                    done[k] = true;
                    let keep = 1.0 - f32::from(color[3]) / 255.0;
                    for (v, c) in self.rgba[4 * k..4 * k + 3].iter_mut().zip(color) {
                        *v = (f32::from(c) + f32::from(*v) * keep).round().min(255.0) as u8;
                    }
                }
            }
        }
    }

    /// Whether a pixel is covered by model geometry, including linked elements and meshes
    /// without named faces. Canvas backgrounds may show through only where this is false.
    pub fn covered(&self, x: f64, y: f64) -> bool {
        self.index(x, y).and_then(|i| self.hit.get(i)).is_some_and(|t| *t != u32::MAX)
    }

    /// The point of the model's surface the pixel at `(x, y)` shows, through `cam`, the camera it was taken through: the
    /// nearest opaque surface there. None where nothing is, and in a wireframe, which has no surfaces.
    pub fn point(&self, cam: &Camera, x: f64, y: f64) -> Option<P3> {
        let k = self.index(x, y)?;
        let z = *self.depth.get(k)?;
        (z.is_finite()).then(|| cam.at_depth(self.view_at(k), f64::from(z)))
    }

    /// Its pixels' triangles and their owners, shared with what picks in the view it was drawn for.
    pub(crate) fn shared_hits(&self) -> (Arc<Vec<u32>>, Arc<Vec<Id>>) {
        (Arc::clone(&self.hit), Arc::clone(&self.owners))
    }

    /// The element the pixel at `(x, y)` shows.
    pub fn pick(&self, x: f64, y: f64) -> Option<Id> {
        let t = *self.hit.get(self.index(x, y)?)?;
        self.owners.get(t as usize).copied().filter(|id| !crate::link::is_linked(*id))
    }

    /// [`pick`](Self::pick), and where the pixel shows nothing, a section's line or edge drawn within `reach` view pixels of
    /// it, the nearest: as a plan picks a line near the pointer, so what a section's picture alone draws thin is picked without
    /// hitting its pixel. Over a surface, the surface is picked: the picture keeps no lines in front of it to weigh. An outline's
    /// top and left are inked on the empty pixels beside it ([`edge_at`]): such a pixel is the element's to its right or below.
    pub fn pick_within(&self, x: f64, y: f64, reach: f64) -> Option<Id> {
        let k = self.index(x, y)?;
        if self.hit.get(k).is_some_and(|t| *t != u32::MAX) {
            return self.pick(x, y);
        }
        let paint = self.section_paint.as_ref()?;
        let (sx, sy) =
            (f64::from(self.width) / f64::from(self.view_width.max(1)), f64::from(self.height) / f64::from(self.view_height.max(1)));
        let (side_x, side_y) = ((reach * sx).clamp(0.0, 64.0).ceil() as i64, (reach * sy).clamp(0.0, 64.0).ceil() as i64);
        let (cx, cy) = ((x * sx).floor() as i64, (y * sy).floor() as i64);
        let w = self.width.max(1) as usize;
        let shown = |k: usize| self.hit.get(k).and_then(|t| self.owners.get(*t as usize));
        let inks = |k: usize| shown(k).or_else(|| shown(k + 1).filter(|_| !(k + 1).is_multiple_of(w))).or_else(|| shown(k + w));
        let mut best: Option<(f64, Id)> = None;
        for py in (cy - side_y).max(0)..=(cy + side_y).min(i64::from(self.height) - 1) {
            for px in (cx - side_x).max(0)..=(cx + side_x).min(i64::from(self.width) - 1) {
                let k = py as usize * w + px as usize;
                let (vx, vy) = self.view_at(k);
                let off = (vx - x).hypot(vy - y);
                if paint.edges.get(k).copied().unwrap_or(false)
                    && off <= reach
                    && let Some(&id) = inks(k).filter(|id| !crate::link::is_linked(**id))
                    && best.is_none_or(|(d, _)| off < d)
                {
                    best = Some((off, id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// The paint face visible at this pixel, or none where there is no paintable surface.
    pub fn face(&self, x: f64, y: f64) -> Option<&'static str> {
        let t = *self.hit.get(self.index(x, y)?)?;
        self.faces.get(t as usize).filter(|f| !f.is_empty())
    }

    /// What of the picture `ids` show, for a preview that moves them (Move and Copy in a section): a mark for each of the
    /// picture's pixels, row by row: 0 where none of them shows, 2 on their outline (a pixel of theirs beside one that isn't,
    /// or at the picture's edge), 1 inside it. None when the picture shows none of them.
    pub fn silhouette(&self, ids: &[Id]) -> Option<Vec<u8>> {
        if ids.is_empty() {
            return None;
        }
        let ids: std::collections::HashSet<Id> = ids.iter().copied().collect();
        // Which triangles are theirs, asked once each rather than once a pixel.
        let theirs: Vec<bool> = self.owners.iter().map(|o| ids.contains(o) && !crate::link::is_linked(*o)).collect();
        let (w, h) = (self.width as usize, self.height as usize);
        let marked: Vec<bool> =
            (0..w * h).map(|k| self.hit.get(k).and_then(|t| theirs.get(*t as usize)).copied().unwrap_or(false)).collect();
        if !marked.contains(&true) {
            return None;
        }
        let at = |x: usize, y: usize| marked.get(y * w + x).copied().unwrap_or(false);
        Some(
            (0..w * h)
                .map(|k| {
                    let (x, y) = (k % w, k / w);
                    if !at(x, y) {
                        return 0;
                    }
                    let inside = x > 0 && x + 1 < w && y > 0 && y + 1 < h;
                    if inside && at(x - 1, y) && at(x + 1, y) && at(x, y - 1) && at(x, y + 1) { 1 } else { 2 }
                })
                .collect(),
        )
    }

    /// The elements the picture shows in the box from pixel `a` to `b`: those it shows only
    /// inside it, or with `crossing`, any of.
    pub fn in_box(&self, a: (f64, f64), b: (f64, f64), crossing: bool) -> Vec<Id> {
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        // Each element: whether all of it is inside, and whether any of it is.
        let mut seen: BTreeMap<Id, (bool, bool)> = BTreeMap::new();
        for (k, t) in self.hit.iter().enumerate() {
            let Some(&id) = self.owners.get(*t as usize).filter(|id| !crate::link::is_linked(**id)) else { continue };
            let (x, y) = self.view_at(k);
            let inside = (lo.0..=hi.0).contains(&x) && (lo.1..=hi.1).contains(&y);
            let e = seen.entry(id).or_insert((true, false));
            *e = (e.0 && inside, e.1 || inside);
        }
        seen.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(id, _)| id).collect()
    }

    /// Every element the picture shows.
    pub fn shows(&self) -> BTreeSet<Id> {
        self.hit.iter().filter_map(|t| self.owners.get(*t as usize).copied()).filter(|id| !crate::link::is_linked(*id)).collect()
    }

    /// The bounds of the pixels showing each requested element, in view pixels with the origin at top left.
    /// The upper bound is exclusive, so a single visible pixel still has an area.
    pub fn visible_bounds(&self, ids: &HashSet<Id>) -> BTreeMap<Id, (P2, P2)> {
        if ids.is_empty() || self.width == 0 || self.height == 0 {
            return BTreeMap::new();
        }
        let included: HashMap<Id, u32> = ids.iter().enumerate().map(|(i, &id)| (id, i as u32)).collect();
        let slots: Vec<u32> = self.owners.iter().map(|id| included.get(id).copied().unwrap_or(u32::MAX)).collect();
        let mut bounds = vec![[u32::MAX, u32::MAX, 0, 0]; included.len()];
        let w = self.width as usize;
        for (y, row) in self.hit.chunks(w).enumerate() {
            for (x, &hit) in row.iter().enumerate() {
                if let Some([left, top, right, bottom]) = slots.get(hit as usize).and_then(|&slot| bounds.get_mut(slot as usize)) {
                    let (x, y) = (x as u32, y as u32);
                    (*left, *top, *right, *bottom) = ((*left).min(x), (*top).min(y), (*right).max(x + 1), y + 1);
                }
            }
        }
        let (sx, sy) = (f64::from(self.view_width) / f64::from(self.width), f64::from(self.view_height) / f64::from(self.height));
        included
            .into_iter()
            .filter_map(|(id, slot)| {
                let [left, top, right, bottom] = bounds[slot as usize];
                (left < right)
                    .then_some((id, (P2(f64::from(left) * sx, f64::from(top) * sy), P2(f64::from(right) * sx, f64::from(bottom) * sy))))
            })
            .collect()
    }

    /// The colour of the pixel at `(x, y)`; the paper's, off the picture.
    pub fn color(&self, x: f64, y: f64) -> Rgb {
        match self.index(x, y).and_then(|k| self.rgba.get(4 * k..4 * k + 3)) {
            Some([r, g, b]) => Rgb(*r, *g, *b),
            _ => PAPER,
        }
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        let size = tiny_skia::IntSize::from_wh(self.width, self.height).ok_or("the picture's size is out of range")?;
        let pm = tiny_skia::Pixmap::from_vec(self.rgba.clone(), size).ok_or("the picture's size is out of range")?;
        pm.encode_png().map_err(|e| e.to_string())
    }
}

/// A shaped floor's handles in the 3D view: its points and corners, in plan and in the model; and its edges, as plan pairs.
pub type ShapeHandles = (Vec<(P2, P3)>, Vec<(P2, P2)>);

/// A floor's shape as the 3D view edits it: each of its shape's points and its outline's and openings' corners, in plan and
/// where its top is there; and the edges between them (split lines, the outline's and the openings'), as pairs of those.
pub fn shape_handles(m: &Model, f: &crate::model::Floor) -> ShapeHandles {
    let top = m.shape_tops(f);
    let rings = || std::iter::once(&f.boundary).chain(&f.openings);
    // No two points of a shape are within a millimetre of each other: only a corner may stand where one does.
    let mut by_x: Vec<P2> = f.shape.points.iter().map(|p| p.at).collect();
    by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut handles: Vec<(P2, P3)> = f.shape.points.iter().map(|p| (p.at, [p.at.0, p.at.1, top(p.at)])).collect();
    let mut corners: Vec<P2> = Vec::new();
    for &q in rings().flatten() {
        let from = by_x.partition_point(|p| p.0 < q.0 - crate::model::TOL);
        let taken = by_x.iter().skip(from).take_while(|p| p.0 <= q.0 + crate::model::TOL).chain(&corners);
        if !taken.into_iter().any(|h| h.dist(q) <= crate::model::TOL) {
            corners.push(q);
        }
    }
    handles.extend(corners.into_iter().map(|q| (q, [q.0, q.1, top(q)])));
    let edges = f.shape.lines.iter().map(|l| (l.a, l.b)).chain(rings().flat_map(|r| geom::ring_edges(r))).collect();
    (handles, edges)
}

/// Where a shape snap lands in plan, the edge it's on (in plan, or in the model) to light up, and which it was.
pub type PlanSnap = (P2, Option<(P2, P2)>, ShapeSnap);
pub type ModelSnap = (P2, Option<[P3; 2]>, ShapeSnap);

/// What a shape snap found, by priority: a point or corner, an edge's middle, or the nearest point along an edge. (Its
/// edges meet only at its points, being one triangulation's, so an intersection is always an endpoint.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeSnap {
    Endpoint,
    Midpoint,
    Nearest,
}

/// Where Add Point or Add Split Line snaps near plan point `q` on floor `f`'s top in a plan, within `reach` mm: the nearest
/// point or corner; else the middle of an edge (its outline's, an opening's, a split line, or a crease between its planes);
/// else the nearest point on the nearest edge; with the edge to light up, and which it was. None away from them all.
pub fn shape_snap_plan(m: &Model, f: &crate::model::Floor, q: P2, reach: f64) -> Option<PlanSnap> {
    let (handles, mut edges) = shape_handles(m, f);
    if let Some((c, _)) = handles.iter().map(|(c, _)| (*c, c.dist(q))).filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1)) {
        return Some((c, None, ShapeSnap::Endpoint));
    }
    edges.extend(m.shape_creases(f).into_iter().map(|[a, b]| (P2(a[0], a[1]), P2(b[0], b[1]))));
    let mid = |(a, b): (P2, P2)| (a + b) * 0.5;
    if let Some(&e) = edges.iter().filter(|e| mid(**e).dist(q) <= reach).min_by(|x, y| mid(**x).dist(q).total_cmp(&mid(**y).dist(q))) {
        return Some((mid(e), Some(e), ShapeSnap::Midpoint));
    }
    let (a, b) = edges
        .into_iter()
        .map(|(a, b)| (a, b, geom::dist_to_segment(q, a, b)))
        .filter(|(.., d)| *d <= reach)
        .min_by(|x, y| x.2.total_cmp(&y.2))
        .map(|(a, b, _)| (a, b))?;
    let t = geom::param_on_segment(q, a, b).clamp(0.0, 1.0);
    Some((a + (b - a) * t, Some((a, b)), ShapeSnap::Nearest))
}

/// Where Add Point or Add Split Line snaps near pixel `at` on floor `f`'s top in the 3D view through `cam`, within `reach`
/// pixels, as in a plan (`shape_snap_plan`): the nearest point or corner; else an edge's middle; else the point under the
/// cursor on the nearest edge; with that edge in the model to light up, and which it was. None away from them all.
pub fn shape_snap_3d(m: &Model, f: &crate::model::Floor, cam: &Camera, at: (f64, f64), reach: f64) -> Option<ModelSnap> {
    let (handles, edges) = shape_handles(m, f);
    let q = P2(at.0, at.1);
    let shown = |p: P3| {
        let (x, y, z) = cam.project(p);
        (x.is_finite() && y.is_finite() && z.is_finite()).then_some(P2(x, y))
    };
    let corner =
        handles.iter().filter_map(|(c, p)| Some((*c, shown(*p)?.dist(q)))).filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((c, _)) = corner {
        return Some((c, None, ShapeSnap::Endpoint));
    }
    // The edges in the model: the creases between its planes (its outline's and openings' edges among them), and its split
    // lines, where its top is.
    let height = |p: P2| m.floor_top(f).at(p) + m.shape_height(f, p);
    let lift = |p: P2| [p.0, p.1, height(p)];
    let mut lines: Vec<[P3; 2]> = m.shape_creases(f);
    lines.extend(edges.iter().map(|&(a, b)| [lift(a), lift(b)]));
    let lerp = |[a, b]: [P3; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    let mid_off = |e: [P3; 2]| shown(lerp(e, 0.5)).map_or(f64::INFINITY, |s| s.dist(q));
    if let Some(&e) = lines.iter().filter(|e| mid_off(**e) <= reach).min_by(|x, y| mid_off(**x).total_cmp(&mid_off(**y))) {
        let p = lerp(e, 0.5);
        return Some((P2(p[0], p[1]), Some(e), ShapeSnap::Midpoint));
    }
    let off = |e: [P3; 2], t: f64| shown(lerp(e, t)).map_or(f64::INFINITY, |s| s.dist(q));
    // Along an edge, how far its picture lies from the cursor falls then rises, even in perspective: narrowed down to it.
    let nearest = |e: [P3; 2]| {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..60 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if off(e, a) < off(e, b) { hi = b } else { lo = a }
        }
        let t = (lo + hi) / 2.0;
        (t, off(e, t))
    };
    let (e, t, _) = lines
        .into_iter()
        .map(|e| {
            let (t, d) = nearest(e);
            (e, t, d)
        })
        .filter(|(.., d)| *d <= reach)
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    let p = lerp(e, t);
    Some((P2(p[0], p[1]), Some(e), ShapeSnap::Nearest))
}

/// Where pixel `at` meets floor `f`'s top in the 3D view through `cam`, in plan: on the nearest of its planes there.
pub fn on_floor_top(m: &Model, f: &crate::model::Floor, cam: &Camera, at: (f64, f64)) -> Option<P2> {
    let mut best: Option<(f64, P2)> = None;
    for (ring, plane) in m.floor_faces(f) {
        let Some(p) = cam.on_slope(at, plane) else { continue };
        let q = P2(p[0], p[1]);
        let inside = geom::contains(&ring, q) || geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= crate::model::TOL);
        let near = cam.project(p).2;
        if inside && near.is_finite() && best.is_none_or(|(n, _)| near > n) {
            best = Some((near, q));
        }
    }
    best.map(|(_, q)| q)
}

/// An edge of a shape, by its two ends: in plan, and in the model where its top is.
pub type ShapeEdge = ((P2, P2), [P3; 2]);

/// What Modify Sub Elements can pick of a shaped top: worked out once for a state of the model and asked at every move of
/// the cursor, so a survey of thousands of points lights what is under it at once.
#[derive(Clone, Debug, Default)]
pub struct ShapePicks {
    /// Its points and the corners of its outline and openings, in plan and in the model.
    pub handles: Vec<(P2, P3)>,
    /// Its split lines, and the edges of its outline and openings.
    pub edges: Vec<ShapeEdge>,
    /// Its folding lines (`Model::shape_folds`).
    pub folds: Vec<ShapeEdge>,
}

impl ShapePicks {
    pub fn of(m: &Model, f: &crate::model::Floor) -> ShapePicks {
        let (handles, edges) = shape_handles(m, f);
        // West to east: an edge's end is among the few handles beside it.
        let mut by_x = handles.clone();
        by_x.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
        let lift = |q: P2| {
            let from = by_x.partition_point(|(p, _)| p.0 < q.0 - crate::model::TOL);
            let beside = by_x.iter().skip(from).take_while(|(p, _)| p.0 <= q.0 + crate::model::TOL);
            beside.into_iter().find(|(p, _)| p.dist(q) <= crate::model::TOL).map(|(_, at)| *at)
        };
        let edges = edges.into_iter().filter_map(|(a, b)| Some(((a, b), [lift(a)?, lift(b)?]))).collect();
        let folds = m.shape_fold_creases(f).into_iter().map(|[a, b]| ((P2(a[0], a[1]), P2(b[0], b[1])), [a, b])).collect();
        ShapePicks { handles, edges, folds }
    }

    /// What a click at plan point `q` picks in a plan, within `reach` mm: the nearest point or corner; else both ends of the
    /// nearest edge, its folding lines among them; else nothing.
    pub fn in_plan(&self, q: P2, reach: f64) -> Vec<P2> {
        self.nearest(reach, |p, _| Some(p.dist(q)), |(a, b), _| Some(geom::dist_to_segment(q, a, b)))
    }

    /// What a click at pixel `at` picks in the 3D view through `cam`, as [`in_plan`](Self::in_plan) does in a plan, within
    /// `reach` pixels.
    pub fn in_3d(&self, cam: &Camera, at: (f64, f64), reach: f64) -> Vec<P2> {
        let q = P2(at.0, at.1);
        let shown = |p: P3| {
            let (x, y, z) = cam.project(p);
            (x.is_finite() && y.is_finite() && z.is_finite()).then_some(P2(x, y))
        };
        self.nearest(reach, |_, p| Some(shown(p)?.dist(q)), |_, [a, b]| Some(geom::dist_to_segment(q, shown(a)?, shown(b)?)))
    }

    fn nearest(&self, reach: f64, to_point: impl Fn(P2, P3) -> Option<f64>, to_edge: impl Fn((P2, P2), [P3; 2]) -> Option<f64>) -> Vec<P2> {
        let near = self.handles.iter().filter_map(|&(q, p)| Some((q, to_point(q, p)?))).filter(|(_, d)| *d <= reach);
        if let Some((q, _)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return vec![q];
        }
        let edges = self.edges.iter().chain(&self.folds);
        let near = edges.filter_map(|&(e, at)| Some((e, to_edge(e, at)?))).filter(|(_, d)| *d <= reach);
        near.min_by(|x, y| x.1.total_cmp(&y.1)).map_or_else(Vec::new, |((a, b), _)| vec![a, b])
    }
}

/// What of floor `f`'s shape a click at plan point `q` picks in a plan, within `reach` mm ([`ShapePicks::in_plan`]): for one
/// asked alone.
pub fn shape_pick_plan(m: &Model, f: &crate::model::Floor, q: P2, reach: f64) -> Vec<P2> {
    ShapePicks::of(m, f).in_plan(q, reach)
}

/// What of floor `f`'s shape a click at pixel `at` picks in the 3D view through `cam`, within `reach` pixels
/// ([`ShapePicks::in_3d`]): for one asked alone.
pub fn shape_pick_3d(m: &Model, f: &crate::model::Floor, cam: &Camera, at: (f64, f64), reach: f64) -> Vec<P2> {
    ShapePicks::of(m, f).in_3d(cam, at, reach)
}

/// A surface the line of sight through a pixel meets: the element it is of, the point it meets it at, and the surface's unit
/// normal, turned toward the camera. What the 3D view orbits about and zooms toward, and what its tools draw on (`workplane`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub id: Id,
    pub at: P3,
    pub normal: P3,
}

/// Where the line of sight through pixel `at` meets the plane of triangle `p`, element `id`'s: in perspective, in front of the eye.
pub(crate) fn surface_of(cam: &Camera, at: (f64, f64), id: Id, p: &[P3; 3]) -> Option<Surface> {
    let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
    let on = cam.unproject(at);
    let eye = cam.eye();
    let (from, along) = match eye {
        Some(eye) => (eye, unit(sub(on, eye))),
        None => (on, mul(cam.axes().0, -1.0)),
    };
    let facing = dot(along, n);
    let t = dot(sub(p[0], from), n) / facing;
    let normal = if facing > 0.0 { mul(n, -1.0) } else { n };
    (facing.abs() > 1e-9 && t.is_finite() && (eye.is_none() || t > 0.0)).then(|| Surface { id, at: add(from, mul(along, t)), normal })
}

/// Where the line of sight through pixel `at` meets level `id`'s plane, of `levels` (each a level, its name and its plane's corners).
pub(crate) fn on_level(levels: &[(Id, String, [P3; 4])], cam: &Camera, at: (f64, f64), id: Id) -> Option<Surface> {
    let (.., c) = levels.iter().find(|(l, ..)| *l == id)?;
    surface_of(cam, at, id, &[c[0], c[1], c[2]])
}

impl Scene {
    /// The surface pixel `at` of `image`, a picture of this scene through `cam`, shows: a triangle's, or a level's plane where it
    /// shows the level's mark, or the face a line on it lies on; none where it shows nothing, or a scan's point.
    pub fn surface_in(&self, image: &Image, cam: &Camera, at: (f64, f64)) -> Option<Surface> {
        let t = *image.hit.get(image.index(at.0, at.1)?)? as usize;
        match self.tris.get(t) {
            Some(tri) => surface_of(cam, at, tri.owner, &tri.p),
            None => {
                let owner = *image.owners.get(t)?;
                // A line lying on a face (a toposolid's contour): the face of the same element under it.
                on_level(&self.levels, cam, at, owner).or_else(|| {
                    let (_, i) = self.hit(cam, at, &Look::default())?;
                    let tri = self.tris.get(i).filter(|t| t.owner == owner)?;
                    surface_of(cam, at, owner, &tri.p)
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 3D view's elements box `a` to `b` takes, going through every triangle and line: what [`Scene::in_box`] must find.
    fn boxed_by_every_triangle(s: &Scene, cam: &Camera, a: P2, b: P2, crossing: bool, look: &Look) -> BTreeSet<Id> {
        let boxed = crate::geom::SelectBox { crossing, ..crate::geom::SelectBox::dragged(a, b) };
        let mut found: BTreeMap<Id, (bool, bool)> = BTreeMap::new();
        for t in s.tris.iter().filter(|t| t.seen_in(look)) {
            let on = t.p.map(|p| {
                let (x, y, _) = cam.project(p);
                P2(x, y)
            });
            if on.iter().all(|q| q.is_finite()) {
                let e = found.entry(t.owner).or_insert((true, false));
                *e = (e.0 && on.iter().all(|q| boxed.holds(*q)), e.1 || boxed.touches(&on));
            }
        }
        for st in s.strokes.iter().filter(|st| look.shows(st.owner) && look.forms_show(st.vis, false)) {
            if look.line_edge(st.owner, st.sub, EDGE).is_none() {
                continue;
            }
            let kept = look.section_box().map_or(Some(st.ends), |bx| within(st.ends[0], st.ends[1], bx));
            let Some(ends) = kept.and_then(|[a, b]| cam.in_front(a, b)) else { continue };
            let [p, q] = ends.map(|p| {
                let (x, y, _) = cam.project(p);
                P2(x, y)
            });
            let e = found.entry(st.owner).or_insert((true, false));
            *e = (e.0 && boxed.holds(p) && boxed.holds(q), e.1 || boxed.meets(p, q));
        }
        found.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(id, _)| id).collect()
    }

    #[test]
    fn a_box_in_3d_takes_by_each_elements_box_what_going_through_every_triangle_takes() {
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        // A component drawn as a line alone, through the house and past it.
        let line = serde_json::json!({"start": [-3000, 0, 500], "end": [9000, 0, 4000],
            "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}});
        s.execute("family", &serde_json::json!({"name": "L", "category": "generic", "types": {"A": {}}, "model_lines": [line]})).unwrap();
        s.execute("component", &serde_json::json!({"family": "L", "at": [1000, 2000]})).unwrap();
        let mut tried = (0, 0);
        for hidden in [false, true] {
            if hidden {
                s.script(r#"graphics {"view": "{3D}", "hide": ["door"]}"#).unwrap();
                s.execute("section_box", &serde_json::json!({"view": "{3D}", "min": [0, 0, 0], "max": [6000, 5000, 2500]})).unwrap();
            }
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            assert!(!scene.spans.is_empty() && !scene.strokes.is_empty());
            for (azimuth, elevation, lens) in [(-45.0, 35.0, None), (20.0, 5.0, None), (0.0, 90.0, None), (-60.0, 25.0, Some(24.0))] {
                let cam = scene.fit(azimuth, elevation, 800, 600).sized(800, 600, lens);
                for k in 0..40 {
                    let at = |n: u32| f64::from((k * 7919 + n * 104_729) % 1000) / 1000.0;
                    let (a, b) = (P2(at(1) * 800.0, at(2) * 600.0), P2(at(3) * 800.0, at(4) * 600.0));
                    for crossing in [false, true] {
                        let found: BTreeSet<Id> = scene.boxed(&cam, ((a.0, a.1), (b.0, b.1)), crossing, &look, false).into_iter().collect();
                        let pooled: BTreeSet<Id> = scene.boxed(&cam, ((a.0, a.1), (b.0, b.1)), crossing, &look, true).into_iter().collect();
                        assert_eq!(found, pooled, "on the pool");
                        // The levels are boxed by their lines, apart from the triangles.
                        let found: BTreeSet<Id> = found.into_iter().filter(|id| s.model.level(*id).is_none()).collect();
                        let every = boxed_by_every_triangle(&scene, &cam, a, b, crossing, &look);
                        assert_eq!(found, every, "hidden {hidden}, {azimuth}/{elevation}/{lens:?}, box {k}, crossing {crossing}");
                        tried = (tried.0 + usize::from(!every.is_empty()), tried.1 + usize::from(crossing && every.len() > 1));
                    }
                }
            }
        }
        assert!(tried.0 > 100 && tried.1 > 50, "{tried:?}");
    }

    #[test]
    fn a_box_in_3d_takes_an_element_in_two_runs_of_triangles_by_both() {
        let tri = |owner: Id, x: f64| Tri { p: [[x, 0.0, 0.0], [x + 100.0, 0.0, 0.0], [x, 0.0, 100.0]], owner, ..Tri::default() };
        // One element either side of another.
        let scene = Scene::bare(vec![tri(1, 0.0), tri(2, 1000.0), tri(1, 2000.0)]);
        assert!(scene.spans.is_empty());
        let (look, cam) = (Look::default(), scene.fit(-90.0, 0.0, 800, 600));
        let takes = |x: [f64; 2], crossing| {
            let ((a, _, _), (b, _, _)) = (cam.project([x[0], 0.0, 0.0]), cam.project([x[1], 0.0, 0.0]));
            scene.in_box(&cam, (a, 0.0), (b, 600.0), crossing, &look)
        };
        assert_eq!(takes([-50.0, 150.0], true), [1], "a crossing touches its first run");
        assert_eq!(takes([1950.0, 2150.0], true), [1], "or its last");
        assert!(takes([-50.0, 150.0], false).is_empty() && takes([1950.0, 2150.0], false).is_empty(), "a window holds one run only");
        assert_eq!(takes([-50.0, 2150.0], false), [1, 2], "or both");
    }

    /// A triangle's painted material lies in what was its padding, so a scene of millions takes no more.
    #[test]
    fn a_triangle_is_no_bigger_for_its_paint() {
        assert_eq!(std::mem::size_of::<Tri>(), 128);
    }

    #[test]
    fn a_framing_members_top_and_bottom_are_one_face_each_and_two_members_never_share_one() {
        use crate::family::visibility::MEMBER;
        // A plate 2 m long and a stud standing on it: their triangles as a scene numbers their faces.
        let member = |ring: Vec<P2>, z0: f64, z1: f64| Solid::Prism {
            owner: 100002,
            color: Rgb(0, 0, 0),
            tex: 0,
            ring,
            bottom: Plane::flat(z0),
            top: Plane::flat(z1),
            curve: None,
            part: 0,
            vis: MEMBER,
        };
        let plate = member(vec![P2(0.0, 0.0), P2(2000.0, 0.0), P2(2000.0, 89.0), P2(0.0, 89.0)], 0.0, 38.0);
        let stud = member(vec![P2(0.0, 0.0), P2(38.0, 0.0), P2(38.0, 89.0), P2(0.0, 89.0)], 38.0, 2400.0);
        let mut tris = Vec::new();
        plate.tris(&mut tris);
        let n = tris.len();
        stud.tris(&mut tris);
        let planes = planes(&tris);
        let face = |range: std::ops::Range<usize>, z: f64| -> BTreeSet<usize> {
            range.filter(|i| tris[*i].p.iter().all(|p| (p[2] - z).abs() < 1e-9)).map(|i| planes[i]).collect()
        };
        assert_eq!(face(0..n, 38.0).len(), 1, "the plate's top is one face, no diagonal across it");
        assert_eq!(face(0..n, 0.0).len(), 1, "and its bottom");
        assert!(face(0..n, 38.0).is_disjoint(&face(n..tris.len(), 38.0)), "the stud's foot is no part of the plate's top");
    }

    #[test]
    fn a_grounds_texture_lies_in_plan_so_one_paving_runs_over_its_folds() {
        let tri = |p: [P3; 3]| Tri { p, owner: 100000, color: Rgb(0, 0, 0), tex: 0, curve: None, face: None, vis: 0, part: 0, paint: 0 };
        let flat = tri([[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 1000.0, 0.0]]);
        // 30° up: still a ground, so the same plan's axes, and one paving over both.
        let graded = tri([[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 1000.0, 577.0]]);
        assert_eq!(basis(&flat, Some(0.0))[..2], basis(&graded, Some(0.0))[..2], "a graded ground takes the plan's axes");
        // A wall's face keeps its own: across level in it, up it.
        let wall = tri([[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 0.0, 1000.0]]);
        assert_ne!(basis(&flat, Some(0.0))[..2], basis(&wall, Some(0.0))[..2], "a wall's courses run level along it");
        // Turned by the element's pattern angle, degrees counter-clockwise, as `fill_pattern` draws it: the across axis
        // goes from east to north-east at 45°, and a wall is untouched by it.
        let [across, up, _] = basis(&flat, Some(45.0));
        assert!(across[0] > 0.70 && across[1] > 0.70 && across[2] == 0.0, "{across:?}");
        assert!(up[0] < -0.70 && up[1] > 0.70, "{up:?}");
        assert_eq!(basis(&wall, Some(45.0)), basis(&wall, Some(0.0)), "a wall's texture is the world's, not the pattern's");
    }

    #[test]
    fn a_roofs_courses_run_along_each_faces_eave_on_every_side_of_a_hip() {
        let tri = |p: [P3; 3]| Tri { p, owner: 100000, color: Rgb(0, 0, 0), tex: 0, curve: None, face: None, vis: 0, part: 0, paint: 0 };
        // An 8/12 hip's front face (eave along x) and its east face (eave along y): no ground, so no pattern frame.
        let front = tri([[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [500.0, 500.0, 333.3]]);
        let east = tri([[1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0], [500.0, 500.0, 333.3]]);
        let [a, _, _] = basis(&front, None);
        assert!(a[0].abs() > 0.99, "the front face's courses run along x: {a:?}");
        let [a, up, _] = basis(&east, None);
        assert!(a[1].abs() > 0.99 && a[2].abs() < 1e-9, "the east face's courses run along its eave, y: {a:?}");
        assert!(up[2] > 0.5, "and up goes up the slope: {up:?}");
        // The same slope on a ground keeps the plan's axes, so one paving runs over its folds.
        assert_eq!(basis(&east, Some(0.0))[..2], basis(&front, Some(0.0))[..2]);
    }

    #[test]
    fn a_shaped_grounds_top_faces_up_and_its_pattern_frame_reaches_the_triangles() {
        use crate::engine::Session;
        let mut s = Session::new();
        s.execute("fill_pattern", &serde_json::json!({"name": "Pavers", "target": "model", "lines": [{"angle": 0, "spacing": 1000}]}))
            .unwrap();
        s.execute(
            "material",
            &serde_json::json!({"name": "Pavers", "surface": "Pavers", "texture": {"kind": "tile", "size": [1000, 1000]}}),
        )
        .unwrap();
        s.execute(
            "type",
            &serde_json::json!({"category": "toposolid", "name": "Paved", "layers": [{"function": "finish", "material": "Pavers", "thickness": 300}]}),
        )
        .unwrap();
        let t = s
            .execute(
                "toposolid",
                &serde_json::json!({"type": "Paved", "boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "points": [[5000, 4000, 2000]]}),
            )
            .unwrap()["id"]
            .as_u64()
            .unwrap_or_default();
        s.execute("modify", &serde_json::json!({"id": t, "pattern_angle": 30, "pattern_origin": [1000, 500]})).unwrap();
        // Its pattern frame reaches the scene, keyed by the element id its triangles carry.
        let scene = Scene::new(&s.model);
        assert_eq!(scene.frames.get(&t), Some(&[1000.0, 500.0, 30.0]));
        assert!(scene.tris.iter().any(|tri| tri.owner == t), "its triangles are its own");
        // Every top triangle faces up and every bottom one down, whatever way round its ring came: `ground_mesh` turns it out.
        // A flipped top would take a per-face frame and break the paving where the ground folds.
        let (mut up, mut down) = (0, 0);
        for solid in shaded(&s.model).into_iter().filter(|x| matches!(x, Solid::Mesh { owner, .. } if *owner == t)) {
            for [a, b, c] in solid.triangles() {
                let n = unit(cross(sub(b, a), sub(c, a)));
                if n[2] > PAVED {
                    up += 1;
                } else if n[2] < -PAVED {
                    down += 1;
                }
            }
        }
        assert!(up > 0, "its top faces up");
        assert_eq!(up, down, "as many triangles facing up as down");
    }

    #[test]
    fn a_sections_scene_holds_what_can_show_and_its_picture_is_the_whole_scenes() {
        use crate::sample::tower::{Drawings, Plate, drawn};
        let m = drawn(Plate::SMALL, 3, Drawings { annotation: false, sheets: true }).unwrap();
        let whole = Scene::new(&m);
        let (solids, placed, boxes) = solids_and_extremes(&m);
        let solids = PreparedSolids::Owned(solids);
        let mut ranges: HashMap<Id, std::ops::Range<usize>> = HashMap::new();
        for (i, s) in solids.iter().enumerate() {
            ranges.entry(s.owner()).and_modify(|r| r.end = i + 1).or_insert(i..i + 1);
        }
        for name in ["North Elevation", "South Elevation", "East Elevation", "West Elevation", "Section A"] {
            let id = m
                .elements
                .iter()
                .find_map(|(id, e)| matches!(e, Element::Section(v) | Element::Elevation(v) if v.name == name).then_some(*id))
                .unwrap();
            let view = crate::render::section_fit(&m, id, 900, 600);
            let (cam, clip) = crate::render::section_camera(&m, id, view).unwrap();
            let look = Look::of(&m, id);
            let lean = Scene::section(&m, (&solids, &ranges, &placed, &boxes), (&cam, &clip, None), (&look, 100.0));
            lean.cut_in(&cam, &clip, &[], &look).same_as(&whole.cut_in(&cam, &clip, &[], &look)).unwrap();
            // The furniture behind the facade, and the rooms' services, are left out.
            assert!(lean.tris.len() * 4 < whole.tris.len(), "{name}: {} of {} triangles", lean.tris.len(), whole.tris.len());
        }
    }

    #[test]
    fn a_flown_camera_turns_about_its_eye_and_moves_where_it_looks() {
        let near = |a: P3, b: P3| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        let cam = Camera::at([0.0, -10_000.0, 1_600.0], [0.0, 0.0, 1_600.0], 35.0, 800, 600);
        let eye = cam.eye().unwrap();
        // Turned: the eye stays where it stands, and it looks to its right (east, from looking north).
        let turned = cam.flown([0.0; 3], -90.0, 0.0);
        assert!(near(turned.eye().unwrap(), eye), "{:?} moved from {eye:?}", turned.eye());
        let looks = sub(turned.target, eye);
        assert!(looks[0] > 9_000.0 && looks[1].abs() < 1e-6, "looks along {looks:?}");
        // Looking up: the target rises above the eye.
        assert!(cam.flown([0.0; 3], 0.0, -20.0).target[2] > 1_600.0 + 1_000.0);
        // Forward 1 m, right 0.5 m and up 0.2 m: the eye and the target go together.
        let moved = cam.flown([1_000.0, 500.0, 200.0], 0.0, 0.0);
        assert!(near(moved.eye().unwrap(), [500.0, -9_000.0, 1_800.0]), "{:?}", moved.eye());
        assert!(near(moved.target, [500.0, 1_000.0, 1_800.0]), "{:?}", moved.target);
        assert!((moved.eye_distance().unwrap() - cam.eye_distance().unwrap()).abs() < 1e-6);
        // What isn't a number moves nothing.
        assert_eq!(cam.flown([f64::NAN, f64::INFINITY, 0.0], f64::NAN, 0.0), cam);
    }

    /// Repeating an idle frame must preserve the camera exactly, including with a pivot off the target.
    #[test]
    fn a_camera_turned_by_nothing_stands_exactly_where_it_stood() {
        let oblique = Camera::at([-7_313.37, 5_123.91, 4_211.7], [1_234.567, -876.54, 1_003.3], 35.0, 1_280, 720);
        let behind = Camera { azimuth: -134.123_456_7, ..oblique };
        let parallel = Camera { lens: None, ..behind };
        for cam in [oblique, behind, parallel] {
            let (mut flown, mut orbited) = (cam, cam);
            for _ in 0..100 {
                // Fly mode with nothing held: the mouse's turn is -0.
                flown = flown.flown([0.0; 3], -0.0, 0.0);
                // About a point off the target, as the hand orbits about what it grabbed.
                orbited = orbited.orbit_about(0.0, 0.0, [300.0, 200.0, 0.0]);
            }
            assert_eq!(flown, cam, "flown by nothing");
            assert_eq!(orbited, cam, "orbited by nothing");
        }
        // Angles out of the ordinary range are still brought into it, as `orbit` brings them.
        let wide = Camera { azimuth: 270.0, elevation: 91.0, ..oblique };
        let still = wide.orbit_about(0.0, 0.0, oblique.target);
        assert_eq!((still.azimuth, still.elevation, still.target), (-90.0, STEEPEST, oblique.target));
    }

    #[test]
    fn background_coverage_includes_geometry_without_a_named_face() {
        let image = Image {
            width: 2,
            height: 1,
            view_width: 2,
            view_height: 1,
            rgba: vec![255; 8],
            hit: Arc::new(vec![0, u32::MAX]),
            depth: Arc::new(vec![1.0, f32::INFINITY]),
            owners: Arc::new(vec![Id::MAX]),
            faces: Arc::new([""].into_iter().collect()),
            section_paint: None,
            surfaces: None,
            cast: None,
        };
        assert!(image.covered(0.0, 0.0));
        assert_eq!(image.face(0.0, 0.0), None);
        assert_eq!(image.pick(0.0, 0.0), None, "linked geometry is covered even though it cannot be picked");
        assert!(!image.covered(1.0, 0.0));
        assert!(!image.covered(-1.0, 0.0));
        assert!(!image.covered(2.0, 0.0));
    }

    #[test]
    fn a_picture_draws_every_point_up_to_its_budget_and_an_even_share_past_it() {
        assert_eq!((every(0), every(1), every(DRAWN)), (1, 1, 1));
        assert_eq!((every(DRAWN + 1), every(2 * DRAWN), every(5 * DRAWN - 1)), (2, 2, 5));
        assert!((1..=6).all(|k| (k * DRAWN + 7).div_ceil(every(k * DRAWN + 7)) <= DRAWN));
    }

    #[test]
    fn parallel_geometry_keeps_exact_triangle_order_and_ownership() {
        let m = crate::sample::highrise(3).unwrap();
        assert!(m.elements.len() >= 1000);
        let elements: Vec<_> = m.elements.iter().map(|(&id, e)| (id, e)).collect();
        let triangles = |solids: Vec<Solid>| {
            let mut tris = Vec::new();
            for solid in solids {
                solid.tris(&mut tris);
            }
            tris
        };
        assert_eq!(triangles(solids(&m)), triangles(solids_in_omitting(&m, &elements, None, None, None, Plants::Simple)));
    }

    #[test]
    fn visible_bounds_union_an_owners_pixels_and_omit_hidden_owners() {
        let image = Image {
            view_width: 8,
            view_height: 6,
            hit: Arc::new(vec![u32::MAX, 0, u32::MAX, u32::MAX, 1, 0, u32::MAX, 2, u32::MAX, u32::MAX, 3, 0]),
            owners: Arc::new(vec![7, 11, 11, 20, 33]),
            ..Image::blank(4, 3)
        };
        assert_eq!(
            image.visible_bounds(&HashSet::from([11, 20, 33])),
            BTreeMap::from([(11, (P2(0.0, 2.0), P2(8.0, 4.0))), (20, (P2(4.0, 4.0), P2(6.0, 6.0)))])
        );
    }

    #[test]
    fn tiled_raster_matches_serial_depth_picking_and_lighting_exactly() {
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        let scene = Scene::new(&s.model);
        for (w, h) in [(1, 1), (513, 257), (800, 600)] {
            let cam = scene.fit(AZIMUTH, ELEVATION, w as u32, h as u32);
            let clip = Clip { near: 0.0, far: Some(5000.0), x: (10.0, w as f64 - 10.0), y: (10.0, h as f64 - 10.0) };
            for clipping in [None, Some(&clip)] {
                for transparent in [false, true] {
                    let front = vec![-1000.0; w * h];
                    let front = transparent.then_some(front.as_slice());
                    let buffers = || (vec![f32::NEG_INFINITY; w * h], vec![u32::MAX; w * h], vec![0.0; w * h]);
                    let (mut d, mut hit, mut l) = buffers();
                    let (mut rd, mut rh, mut rl) = buffers();
                    let keep = |t: &Tri| !t.owner.is_multiple_of(3);
                    let light = |i| Some([0.65 + (i % 7) as f64 * 0.01, 0.75, 0.95]);
                    scene.raster_reference((&cam, clipping, None), (w, h), keep, front, &light, (&mut rd, &mut rh, &mut rl));
                    scene.raster((&cam, clipping, None), (w, h), keep, front, &light, (&mut d, &mut hit, &mut l));
                    assert_eq!(d, rd, "depth {w}x{h}");
                    assert_eq!(hit, rh, "picking {w}x{h}");
                    assert_eq!(l, rl, "lighting {w}x{h}");
                }
            }
        }
    }

    #[test]
    fn a_scaled_picture_keeps_the_view_and_a_half_one_picks_in_view_pixels() {
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let look = Look::default();
        let full = scene.render_in(&cam, &[], &look);
        let same = scene.render_in_scaled(&cam, &[], &look, PictureScale::Full);
        same.same_as(&full).unwrap();
        let half = scene.render_in_scaled(&cam, &[], &look, PictureScale::Half);
        assert_eq!((half.width, half.height), (200, 150));
        assert_eq!((half.view_width, half.view_height), (400, 300), "the view's own size");
        assert!(!half.is_full());
        // The same view pixel finds the same element, though it maps to a pixel of the half picture.
        let at = (200.5, 150.5);
        assert_eq!(full.pick(at.0, at.1), half.pick(at.0, at.1));
        assert_eq!(full.covered(at.0, at.1), half.covered(at.0, at.1));
    }

    #[test]
    fn a_picture_on_every_core_is_the_picture_of_one_core() {
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 700, 500);
        let look = Look::default();
        SERIAL_RENDERING.with(|serial| serial.set(true));
        let serial = scene.render_in(&cam, &[], &look);
        SERIAL_RENDERING.with(|serial| serial.set(false));
        let parallel = scene.render_in(&cam, &[], &look);
        assert_eq!(serial.rgba, parallel.rgba);
        assert_eq!(serial.hit, parallel.hit);
        assert_eq!(serial.depth, parallel.depth);
        assert_eq!(serial.owners, parallel.owners);
        assert_eq!(serial.faces, parallel.faces);
    }

    #[test]
    fn a_cancelled_picture_is_empty_not_half_drawn() {
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 300, 200);
        let empty = scene.picture_cancellable(&cam, None, &[], &Look::default(), &|| true);
        assert_eq!((empty.width, empty.height), (1, 1));
        let half = scene.picture_cancellable_scaled(&cam, None, &[], &Look::default(), PictureScale::Half, &|| true);
        assert_eq!((half.width, half.height), (1, 1));
    }

    #[test]
    fn coplanar_triangles_share_a_plane_and_degenerate_ones_each_their_own() {
        let tri = |p: [P3; 3]| Tri { p, owner: 1, color: EDGE, tex: 0, curve: None, face: None, vis: 0, part: 0, paint: 0 };
        // A face's triangles a micron off its plane, as a file rounds them, are one plane;
        // triangles with no area are each their own, and many of them stay quick.
        let mut tris: Vec<Tri> = (0..200)
            .map(|k| {
                let (x, e) = (f64::from(k) * 100.0, f64::from(k % 7) * 1e-4);
                tri([[x, 0.0, 1000.0 + e], [x + 100.0, 0.0, 1000.0], [x, 100.0, 1000.0 - e]])
            })
            .collect();
        tris.extend((0..20_000).map(|k| tri([[f64::from(k), 0.0, 0.0]; 3])));
        let started = std::time::Instant::now();
        let ids = planes(&tris);
        assert!(started.elapsed().as_secs_f64() < 10.0, "{:?}: a hang, not a slow machine", started.elapsed());
        assert!(ids.iter().take(200).all(|id| *id == ids[0]), "one plane");
        let degenerate: std::collections::BTreeSet<usize> = ids.iter().skip(200).copied().collect();
        assert_eq!(degenerate.len(), 20_000);
    }

    #[test]
    fn a_member_finish_face_in_a_walls_plane_shares_it_and_draws_no_junction_line() {
        // Fabio's CasaV2 in the main, 30/12/2026: black lines down the junctions of
        // clad columns and beams, which walls do not draw. A finish face lying in a
        // wall's plane is one surface with it: one plane number, so the edge rule
        // draws nothing where they meet, while a face turned from it keeps its own.
        let mut s = crate::engine::Session::new();
        let run = |s: &mut crate::engine::Session, name: &str, p: serde_json::Value| s.execute(name, &p).unwrap();
        let col =
            run(&mut s, "structural_column", serde_json::json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        // The column's back finish stands at y = 170; the wall's near face is there too.
        run(
            &mut s,
            "member_composition",
            serde_json::json!({"id": col, "phase": "Existing", "side": "back",
                "layers": [{"function": "finish", "material": "Brick", "thickness": 20}]}),
        );
        let wall =
            run(&mut s, "wall", serde_json::json!({"points": [[-2000, 270], [2000, 270]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let in_plane: Vec<(Id, u32)> = scene
            .tris
            .iter()
            .zip(&scene.planes)
            .filter(|(t, _)| t.p.iter().all(|p| (p[1] - 170.0).abs() < 1e-6))
            .map(|(t, plane)| (t.owner, *plane))
            .collect();
        assert!(in_plane.iter().any(|(owner, _)| *owner == col), "the finish face stands in the plane: {in_plane:?}");
        assert!(in_plane.iter().any(|(owner, _)| *owner == wall), "the wall face stands in the plane: {in_plane:?}");
        let planes: std::collections::BTreeSet<u32> = in_plane.iter().map(|(_, plane)| *plane).collect();
        assert_eq!(planes.len(), 1, "one plane, no junction line: {in_plane:?}");
    }

    /// A cylinder of `n` sides standing on the origin, turned out: its `n` top triangles, its `n`
    /// bottom ones, then its `2n` sides. The last corner of a ring is a hair off the first, as a
    /// file's rounding leaves it. Four sides make a box.
    fn cylinder(n: usize, r: f64, h: f64) -> Vec<[P3; 3]> {
        let ring = |z: f64, k: usize| {
            let (s, c) = (k as f64 * std::f64::consts::TAU / n as f64).sin_cos();
            [r * c, r * s, z]
        };
        let (mut top, mut bottom, mut sides) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..n {
            let (a, b, c, d) = (ring(0.0, k), ring(0.0, k + 1), ring(h, k), ring(h, k + 1));
            top.push([[0.0, 0.0, h], c, d]);
            bottom.push([[0.0, 0.0, 0.0], b, a]);
            sides.extend([[a, b, d], [a, d, c]]);
        }
        [top, bottom, sides].concat()
    }

    #[test]
    fn a_meshs_facets_that_turn_little_read_as_one_surface_and_its_creases_keep_their_edges() {
        let mesh = |owner, tris: Vec<[P3; 3]>| Solid::Mesh {
            owner,
            color: EDGE,
            tex: 0,
            caps: tris.len(),
            round: false,
            shared: false,
            cut: false,
            tris,
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        };
        // Each cylinder's planes: its sides one surface where they turn 20° or less at their edges,
        // else a plane to each side; and a plane to each cap, however many triangles make it.
        for (n, planes_of) in [(4, 6), (8, 10), (16, 18), (20, 3), (24, 3), (64, 3)] {
            let mut out = Vec::new();
            mesh(1, cylinder(n, 200.0, 450.0)).tris(&mut out);
            let ids = planes(&out);
            let (top, bottom, sides) = (&ids[..n], &ids[n..2 * n], &ids[2 * n..]);
            assert!(top.iter().all(|id| *id == top[0]) && bottom.iter().all(|id| *id == bottom[0]), "{n} sides: a cap is one plane");
            assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), planes_of, "{n} sides: {ids:?}");
            assert!(top[0] != bottom[0] && !sides.contains(&top[0]) && !sides.contains(&bottom[0]), "{n} sides: the caps keep their edges");
        }
        // Two forms of one element, one on the other, each its own surface where their facets touch.
        let n = 24;
        let mut out = Vec::new();
        for _ in 0..2 {
            mesh(1, cylinder(n, 200.0, 450.0)).tris(&mut out);
        }
        let ids = planes(&out);
        assert_ne!(ids[2 * n], ids[6 * n], "{ids:?}");
        // A mesh as big as a file may bring stays quick.
        let started = std::time::Instant::now();
        let mut out = Vec::new();
        mesh(1, cylinder(25_000, 200.0, 450.0)).tris(&mut out);
        let (ids, normals) = (planes(&out), corner_normals(&out));
        assert!(started.elapsed().as_secs_f64() < 10.0, "{:?}: a hang, not a slow machine", started.elapsed());
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), 3);
        assert_eq!(normals.iter().flatten().count(), 50_000, "its sides, and not its caps");
        // Corners that aren't numbers, and triangles with no area, join nothing, and don't crash it.
        let odd = [[[f64::NAN; 3]; 3], [[f64::INFINITY; 3]; 3], [[1e300, 0.0, 0.0], [-1e300, 1e300, 0.0], [0.0; 3]], [[0.0; 3]; 3]];
        let (curves, faces) = facets(&odd);
        assert!(curves.iter().all(Option::is_none));
        assert_eq!(faces, vec![None; 4]);
    }

    #[test]
    fn a_face_cut_into_triangles_is_one_face_and_a_square_beside_it_its_own() {
        // Two halves of one square, and a second square only in the same plane, five metres off.
        let a = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0]];
        let b = [[0.0, 0.0, 0.0], [1000.0, 1000.0, 0.0], [0.0, 1000.0, 0.0]];
        let c = [[5000.0, 0.0, 0.0], [6000.0, 0.0, 0.0], [6000.0, 1000.0, 0.0]];
        let d = [[5000.0, 0.0, 0.0], [6000.0, 1000.0, 0.0], [5000.0, 1000.0, 0.0]];
        let (curves, faces) = facets(&[a, b, c, d]);
        assert!(curves.iter().all(Option::is_none), "no bend, no curved surface");
        assert_eq!(faces[0], faces[1], "the halves of one square are one face");
        assert_eq!(faces[2], faces[3]);
        assert_ne!(faces[0], faces[2], "a square beside it is a face of its own, though one plane: {faces:?}");
    }

    #[test]
    fn a_faces_triangles_stay_one_face_however_they_are_wound_or_rounded() {
        // The two halves of one square: wound the same way, and one of them wound the other way.
        let up = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0]];
        let over = [[0.0, 0.0, 0.0], [1000.0, 1000.0, 0.0], [0.0, 1000.0, 0.0]];
        let flipped = [[0.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [1000.0, 1000.0, 0.0]];
        for half in [over, flipped] {
            let (curves, faces) = facets(&[up, half]);
            assert!(curves.iter().all(Option::is_none), "no bend, no curved surface");
            assert_eq!(faces[0], faces[1], "{half:?} is the square's other half, not a face of its own");
        }
        // A corner a cell's edge falls between, within the weld: one face.
        let a = [[0.0005, 0.0005, 0.0], [1000.0005, 0.0005, 0.0], [1000.0005, 1000.0005, 0.0]];
        let b = [[0.0004, 0.0004, 0.0], [1000.0004, 0.0004, 0.0], [500.0, 1000.0004, 0.0]];
        let (_, faces) = facets(&[a, b]);
        assert_eq!(faces[0], faces[1], "within a micron the corner is one: {faces:?}");
        // Five times the weld apart: two faces, as the wire pass draws the crack too.
        let c = [[0.005, 0.005, 0.0], [1000.005, 0.005, 0.0], [1000.005, 1000.005, 0.0]];
        let d = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [500.0, 1000.0, 0.0]];
        let (_, faces) = facets(&[c, d]);
        assert_ne!(faces[0], faces[1], "a crack wider than the weld is two faces: {faces:?}");
    }

    use crate::engine::Session;

    /// The 8 x 6 m box of 200 mm walls on Level 1 (walls 3 south, 4 east, 5 north, 6 west), a door
    /// (7) in the south wall, a window (8) in the east one, and a floor (9).
    fn house() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [2000, 0]}
               window {"at": [8000, 3000]}
               floor {}"#,
        )
        .unwrap();
        s
    }

    fn view(s: &Session) -> (Camera, Image) {
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let img = scene.render(&cam, &[]);
        (cam, img)
    }

    fn at(cam: &Camera, p: P3) -> (f64, f64) {
        let (x, y, _) = cam.project(p);
        (x, y)
    }

    #[test]
    fn each_pixel_shows_the_nearest_surface_and_the_element_it_belongs_to() {
        let s = house();
        let (cam, img) = view(&s);
        let pick = |p: P3| {
            let (x, y) = at(&cam, p);
            img.pick(x, y)
        };
        assert_eq!(pick([5000.0, -100.0, 1500.0]), Some(100002), "the south wall's outer face");
        assert_eq!(pick([2000.0, -25.0, 1000.0]), Some(100006), "the door, seen through its opening");
        assert_eq!(pick([8025.0, 3000.0, 1650.0]), Some(100007), "the window's glass");
        assert_eq!(pick([2000.0, 4500.0, 0.0]), Some(100008), "the floor, seen over the walls");
        assert_eq!(pick([4000.0, 1000.0, 0.0]), Some(100002), "the floor behind the south wall: the wall hides it");
        assert_eq!(img.pick(1.0, 1.0), None, "the background");
    }

    #[test]
    fn a_silhouette_is_the_pixels_its_elements_show_and_their_outline() {
        let s = house();
        let (_, img) = view(&s);
        assert_eq!(img.silhouette(&[]), None, "nothing chosen, nothing to draw");
        assert_eq!(img.silhouette(&[999_999]), None, "an element the picture doesn't show");
        let south = 100002;
        let marks = img.silhouette(&[south]).unwrap_or_default();
        assert_eq!(marks.len(), (img.width * img.height) as usize, "a mark for each pixel");
        let w = img.width as usize;
        let at = |k: usize| ((k % w) as f64 + 0.5, (k / w) as f64 + 0.5);
        for (k, mark) in marks.iter().enumerate() {
            let (x, y) = at(k);
            assert_eq!(*mark != 0, img.pick(x, y) == Some(south), "pixel {k}: marked where the south wall shows, and only there");
        }
        // The outline: a pixel of the wall beside one that isn't, and only there.
        let theirs = |k: Option<usize>| k.is_some_and(|k| marks.get(k).is_some_and(|m| *m != 0));
        for (k, mark) in marks.iter().enumerate().filter(|(_, m)| **m != 0) {
            let (x, y) = (k % w, k / w);
            let around = [
                x.checked_sub(1).map(|x| y * w + x),
                (x + 1 < w).then(|| y * w + x + 1),
                y.checked_sub(1).map(|y| y * w + x),
                (y + 1 < img.height as usize).then(|| (y + 1) * w + x),
            ];
            let edge = around.iter().any(|n| !theirs(*n));
            assert_eq!(*mark, if edge { 2 } else { 1 }, "pixel {k}");
        }
        let inside = marks.iter().filter(|m| **m == 1).count();
        let edge = marks.iter().filter(|m| **m == 2).count();
        assert!(inside > 0 && edge > 0, "{inside} inside, {edge} on its outline");
        // Two elements: both their pixels.
        let both = img.silhouette(&[south, 100006]).unwrap_or_default();
        assert!(both.iter().filter(|m| **m != 0).count() > inside + edge, "the door's pixels too");
    }

    #[test]
    fn a_straight_slanted_walls_faces_are_one_plane_each_round_its_openings() {
        // Lofted in pieces up its jambs, under and over each opening: each face is still one plane, which the 3D view draws no
        // edge across, as an upright wall's (#794: lines ran from the openings' corners down to its foot and up to its top).
        for script in [
            r#"wall {"points": [[0, 0], [6000, 0]], "height": 3000, "slant": 10}
               window {"wall": 100002, "offset": 3000}"#,
            r#"wall {"points": [[0, 0], [6000, 0]], "height": 3000, "slant": -20}
               window {"wall": 100002, "offset": 1500}
               door {"wall": 100002, "offset": 4500}"#,
        ] {
            let mut s = Session::new();
            s.script(script).unwrap();
            let scene = Scene::new(&s.model);
            // The wall's triangles on each side it shows (its exterior, its interior and its top), by the plane the scene
            // numbers them in.
            let mut planes: [BTreeSet<u32>; 3] = Default::default();
            let mut counts = [0; 3];
            for (t, plane) in scene.tris.iter().zip(&scene.planes) {
                if t.owner != 100002 {
                    continue;
                }
                let n = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
                // Its top, not an opening's sill.
                let side = if n[2] > 0.9 && t.p.iter().all(|p| (p[2] - 3000.0).abs() < 1e-6) {
                    2
                } else if n[1].abs() > 0.9 {
                    usize::from(n[1] > 0.0)
                } else {
                    continue;
                };
                counts[side] += 1;
                planes[side].insert(*plane);
            }
            for (side, name) in ["exterior", "interior", "top"].iter().enumerate() {
                assert!(counts[side] >= 4, "{} {name} triangles in {script}", counts[side]);
                assert_eq!(planes[side].len(), 1, "one {name} face, not one per piece: {:?} in {script}", planes[side]);
            }
        }
    }

    #[test]
    fn faces_shade_evenly_and_edges_mark_where_they_meet() {
        let s = house();
        let (cam, img) = view(&s);
        let color = |p: P3| {
            let (x, y) = at(&cam, p);
            img.color(x, y)
        };
        // Along the south wall's face past the door: one shade, no seams from the triangles under it.
        let row: Vec<Rgb> = (0..20).map(|i| color([3000.0 + 140.0 * f64::from(i), -100.0, 1800.0])).collect();
        assert!(row.iter().all(|c| *c == row[0]) && row[0] != EDGE, "{row:?}");
        // Over the corner where the south and east walls overlap, their tops make one face: zoomed in
        // on it, across it, away from its outer edges.
        let close = cam.zoom(4.0, at(&cam, [8000.0, 0.0, 3000.0]));
        let img4 = Scene::new(&s.model).render(&close, &[]);
        let top: Vec<Rgb> = (0..9)
            .map(|i| {
                let (x, y) = at(&close, [7860.0 + 20.0 * f64::from(i), 40.0, 3000.0]);
                img4.color(x, y)
            })
            .collect();
        assert!(top.iter().all(|c| *c == top[0]) && top[0] != EDGE, "{top:?}");
        // Where the south wall's top meets its face, an edge.
        let (x, y) = at(&cam, [5000.0, -100.0, 3000.0]);
        let near: Vec<Rgb> = [-1.0, 0.0, 1.0].iter().flat_map(|dx| [-1.0, 0.0, 1.0].map(|dy| img.color(x + dx, y + dy))).collect();
        assert!(near.contains(&EDGE), "{near:?}");
    }

    /// A session whose one component is a post: a mesh form, a cylinder of 24 sides, 400 mm across and a metre tall.
    fn post() -> Session {
        let mut s = Session::new();
        let post = serde_json::json!({"name": "Post", "types": {"A": {}}, "forms": [{"mesh": cylinder(24, 200.0, 1000.0)}]});
        s.execute("family", &post).unwrap();
        s.execute("component", &serde_json::json!({"family": "Post", "at": [0, 0]})).unwrap();
        s
    }

    /// A session whose one component is a form of two 1 m squares in the same plane, five metres apart.
    fn pair() -> Session {
        let square = |x: f64| {
            let (a, b, c, d) = ([x, 0.0, 0.0], [x + 1000.0, 0.0, 0.0], [x + 1000.0, 1000.0, 0.0], [x, 1000.0, 0.0]);
            vec![[a, b, c], [a, c, d]]
        };
        let mut s = Session::new();
        let mesh = [square(0.0), square(5000.0)].concat();
        let pair = serde_json::json!({"name": "Pair", "types": {"A": {}}, "forms": [{"mesh": mesh}]});
        s.execute("family", &pair).unwrap();
        s.execute("component", &serde_json::json!({"family": "Pair", "at": [0, 0]})).unwrap();
        s
    }

    #[test]
    fn two_coplanar_faces_of_one_mesh_are_picked_apart_and_a_curves_side_stays_whole() {
        let s = pair();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        let cam = Camera {
            azimuth: -60.0,
            elevation: 30.0,
            scale: 0.1,
            target: [3000.0, 500.0, 0.0],
            width: 800,
            height: 600,
            lens: None,
            oblique: None,
        };
        let left = scene.face_at(&cam, at(&cam, [500.0, 500.0, 0.0]), &look).expect("the left square");
        let right = scene.face_at(&cam, at(&cam, [5500.0, 500.0, 0.0]), &look).expect("the right square");
        assert_eq!(left.tris.len(), 2, "only the square clicked: {left:?}");
        assert_eq!(right.tris.len(), 2, "only the square clicked: {right:?}");
        assert!(left.tris.iter().flatten().all(|p| p[0] < 2000.0), "{left:?}");
        assert!(right.tris.iter().flatten().all(|p| p[0] > 3000.0), "{right:?}");
        // A post's side is still one surface across its 24 facets, and its cap one face.
        let s = post();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        let cam = Camera {
            azimuth: AZIMUTH,
            elevation: ELEVATION,
            scale: 0.1,
            target: [0.0, 0.0, 500.0],
            width: 800,
            height: 600,
            lens: None,
            oblique: None,
        };
        let side = scene.face_at(&cam, at(&cam, [200.0, 0.0, 500.0]), &look).expect("the side");
        assert_eq!(side.tris.len(), 48, "its 24 facets, each cut in two: {side:?}");
        let cap = scene.face_at(&cam, at(&cam, [0.0, 0.0, 1000.0]), &look).expect("the top");
        assert_eq!(cap.tris.len(), 24, "one face, however many triangles: {cap:?}");
    }

    /// The most any channel moves between neighbours along `colors`.
    fn step(colors: &[Rgb]) -> u8 {
        colors.windows(2).map(|w| w[0].0.abs_diff(w[1].0).max(w[0].1.abs_diff(w[1].1)).max(w[0].2.abs_diff(w[1].2))).max().unwrap_or(0)
    }

    #[test]
    fn a_curves_corners_take_the_normals_of_the_surface_they_are_on() {
        let n = 24;
        let mut out = Vec::new();
        Solid::Mesh {
            owner: 1,
            color: EDGE,
            tex: 0,
            caps: 0,
            round: false,
            shared: false,
            cut: false,
            tris: cylinder(n, 200.0, 450.0),
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        }
        .tris(&mut out);
        let normals = corner_normals(&out);
        // Its caps are flat faces: none. Each corner of its sides points straight out from the axis, the top
        // ones as the bottom ones (two triangles meet at some corners, one at others).
        assert!(normals[..2 * n].iter().all(Option::is_none));
        for (t, ns) in out[2 * n..].iter().zip(&normals[2 * n..]) {
            for (p, v) in t.p.iter().zip(ns.as_deref().unwrap()) {
                assert!(dot(*v, unit([p[0], p[1], 0.0])) > 1.0 - 1e-9, "{p:?} {v:?}");
            }
        }
        // A cone on it, a surface of its own: the ring they share keeps a step, the sides' corners
        // level and the cone's tilted up, its apex straight up.
        let ring = |k: usize| {
            let (s, c) = (k as f64 * std::f64::consts::TAU / n as f64).sin_cos();
            [200.0 * c, 200.0 * s, 450.0]
        };
        let mut roofed = cylinder(n, 200.0, 450.0);
        roofed.extend((0..n).map(|k| [ring(k), ring(k + 1), [0.0, 0.0, 850.0]]));
        let mut out = Vec::new();
        Solid::Mesh {
            owner: 1,
            color: EDGE,
            tex: 0,
            caps: 0,
            round: false,
            shared: false,
            cut: false,
            tris: roofed,
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        }
        .tris(&mut out);
        let normals = corner_normals(&out);
        let normal = |i: usize| normals[i].as_deref().unwrap();
        assert!((2 * n..4 * n).all(|i| normal(i).iter().all(|v| v[2].abs() < 1e-9)));
        assert!((4 * n..5 * n).all(|i| normal(i)[0][2] > 0.4 && normal(i)[1][2] > 0.4 && normal(i)[2][2] > 1.0 - 1e-9));
        // Triangles with corners that aren't numbers, or no area, have none, and don't crash it.
        let odd = |p: [P3; 3]| Tri { p, owner: 1, color: EDGE, tex: 0, curve: Some((1, 0)), face: None, vis: 0, part: 0, paint: 0 };
        let odd = [
            odd([[f64::NAN; 3]; 3]),
            odd([[f64::INFINITY; 3]; 3]),
            odd([[0.0; 3]; 3]),
            odd([[1e300, 0.0, 0.0], [-1e300, 1e300, 0.0], [0.0; 3]]),
        ];
        assert!(corner_normals(&odd).iter().all(Option::is_none));
    }

    #[test]
    fn a_curve_shades_smoothly_across_its_facets_and_a_flat_face_in_one_shade() {
        let s = post();
        let mut scene = Scene::new(&s.model);
        // Its shading, not the levels' planes.
        scene.levels.clear();
        let cam = scene.fit(AZIMUTH, ELEVATION, 800, 600);
        let img = scene.render(&cam, &[]);
        // Across its side, edge to edge: no step between neighbours bigger than a level, though it does change.
        let (x, y) = at(&cam, [0.0, 0.0, 500.0]);
        let reach = (190.0 * cam.scale) as i32;
        let across: Vec<Rgb> = (-reach..=reach).map(|dx| img.color(x.floor() + f64::from(dx) + 0.5, y)).collect();
        let (first, last) = (across[0], across[across.len() - 1]);
        assert!(step(&across) <= 1 && step(&[first, last]) > 15, "{} px, a step of {}, {first:?} to {last:?}", across.len(), step(&across));
        // Across its top, one shade.
        let (x, y) = at(&cam, [0.0, 0.0, 1000.0]);
        let top: Vec<Rgb> = (-40..=40).map(|dx| img.color(x.floor() + f64::from(dx) + 0.5, y)).collect();
        assert!(top.iter().all(|c| *c == top[0]), "{top:?}");
    }

    #[test]
    fn a_curve_shades_as_its_own_facets_would_to_within_their_turn_whichever_side_is_seen() {
        // An open tube: the far wall of it is seen from inside, its normals turned away.
        let mut s = Session::new();
        let tube = serde_json::json!({"name": "Tube", "types": {"A": {}}, "forms": [{"mesh": cylinder(24, 200.0, 1000.0)[48..]}]});
        s.execute("family", &tube).unwrap();
        s.execute("component", &serde_json::json!({"family": "Tube", "at": [0, 0]})).unwrap();
        let (smooth, mut flat) = (Scene::new(&s.model), Scene::new(&s.model));
        flat.smooth.clear();
        let cam = smooth.fit(AZIMUTH, ELEVATION, 800, 600);
        let (a, b) = (smooth.render(&cam, &[]), flat.render(&cam, &[]));
        let apart: Vec<u8> = a.rgba.iter().zip(&b.rgba).map(|(x, y)| x.abs_diff(*y)).collect();
        assert!(apart.iter().max().is_some_and(|d| (1..=6).contains(d)), "{:?}", apart.iter().max());
    }

    #[test]
    fn a_curved_wall_shades_smoothly_along_its_face() {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[0, 0], [4000, 0]], "arc": 180}"#).unwrap();
        let mut scene = Scene::new(&s.model);
        scene.levels.clear();
        let cam = scene.fit(AZIMUTH, ELEVATION, 800, 600);
        let img = scene.render(&cam, &[]);
        // Along its face at mid-height, between its ends: the row's pixels that show the wall.
        let (_, y) = at(&cam, [2000.0, -2000.0, 1500.0]);
        let shown: Vec<i32> = (0..800).filter(|px| img.pick(f64::from(*px) + 0.5, y.floor() + 0.5).is_some()).collect();
        let (lo, hi) = (shown.iter().min().unwrap() + 6, shown.iter().max().unwrap() - 6);
        let along: Vec<Rgb> = (lo..=hi).map(|px| img.color(f64::from(px) + 0.5, y.floor() + 0.5)).collect();
        let (first, last) = (along[0], along[along.len() - 1]);
        assert!(
            along.len() > 200 && step(&along) <= 1 && step(&[first, last]) > 8,
            "{} px, a step of {}, {first:?} to {last:?}",
            along.len(),
            step(&along)
        );
    }

    /// A half-circle wall of the type named, plain or layered, and its id.
    fn curved_wall_of(type_name: &str) -> (Session, Id) {
        let mut s = Session::new();
        s.script(&format!(
            r#"type {{"category": "wall", "name": "Plain", "thickness": 200}}
               type {{"category": "wall", "name": "Layered", "layers": [{{"function": "finish", "material": "Brick", "thickness": 100}}, {{"function": "structure", "material": "Concrete block", "thickness": 100}}]}}
               wall {{"points": [[0, 0], [4000, 0]], "arc": 180, "type": "{type_name}"}}"#
        ))
        .unwrap();
        let id = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
        (s, id)
    }

    #[test]
    fn a_groove_leaves_a_curved_wall_one_smooth_face_with_no_line_at_its_strips() {
        // The greatest step in shade from one pixel to the next along its face, over the groove.
        let shade = |s: &Session| {
            let mut scene = Scene::new(&s.model);
            scene.levels.clear();
            let cam = scene.fit(AZIMUTH, ELEVATION, 800, 600);
            let img = scene.render(&cam, &[]);
            let (_, y) = at(&cam, [2000.0, -2000.0, 1800.0]);
            let shown: Vec<i32> = (0..800).filter(|px| img.pick(f64::from(*px) + 0.5, y.floor() + 0.5).is_some()).collect();
            let (lo, hi) = (shown.iter().min().unwrap() + 6, shown.iter().max().unwrap() - 6);
            let along: Vec<Rgb> = (lo..=hi).map(|px| img.color(f64::from(px) + 0.5, y.floor() + 0.5)).collect();
            assert!(along.len() > 200 && !along.contains(&EDGE), "{} px", along.len());
            step(&along)
        };
        for type_name in ["Plain", "Layered"] {
            let (mut s, id) = curved_wall_of(type_name);
            let numbers = |s: &Session| Scene::new(&s.model).planes.iter().copied().collect::<HashSet<_>>().len();
            let (whole, before) = (numbers(&s), shade(&s));
            for face in ["exterior", "interior"] {
                s.execute("wall_reveal", &serde_json::json!({"walls": [id], "height": 1000, "face": face})).unwrap();
            }
            // Each groove adds its bottom, its top and its back, and a layered wall those of each layer it reaches.
            let (cut, after) = (numbers(&s), shade(&s));
            assert!(cut > whole && cut <= whole + 12, "{type_name}: {whole} surfaces, {cut} once cut");
            // A layer's texture steps by itself; the cut adds next to nothing.
            assert!(after <= before + 3, "{type_name}: a step of {before}, {after} once cut");
        }
    }

    #[test]
    fn a_groove_as_deep_as_a_layer_takes_the_whole_of_it_out_of_a_curved_wall() {
        for arc in [180, 100, -60] {
            let mut s = Session::new();
            s.script(&format!(
                r#"type {{"category": "wall", "name": "Layered", "layers": [{{"function": "finish", "material": "Brick", "thickness": 100}}, {{"function": "structure", "material": "Concrete block", "thickness": 100}}]}}
                   family {{"name": "Deep", "category": "profile", "types": {{"One": {{}}}}, "profile": [{{"start": [0, 0], "end": [100, 0]}}, {{"start": [100, 0], "end": [100, 100]}}, {{"start": [100, 100], "end": [0, 100]}}, {{"start": [0, 100], "end": [0, 0]}}]}}
                   wall {{"points": [[0, 0], [4000, 0]], "arc": {arc}, "type": "Layered"}}"#
            ))
            .unwrap();
            let id = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
            // The family's one type needs no naming.
            s.execute("wall_reveal", &serde_json::json!({"walls": [id], "height": 1000, "profile": "Deep"})).unwrap();
            let brick = s.model.materials.get("Brick").map(|x| Rgb(x.color[0], x.color[1], x.color[2])).unwrap();
            let scene = Scene::new(&s.model);
            // Of the brick's triangles, how much lies between the groove's bottom and its top.
            let left: f64 = scene
                .tris
                .iter()
                .filter(|t| t.owner == id && t.color == brick)
                .filter(|t| {
                    t.p.iter().all(|p| p[2] > 999.0 && p[2] < 1101.0)
                        && t.p.iter().any(|p| p[2] > 1010.0 && p[2] < 1090.0 || (t.p[0][2] - p[2]).abs() > 50.0)
                })
                .map(|t| {
                    let n = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
                    dot(n, n).sqrt() / 2.0
                })
                .sum();
            assert!(left < 1.0, "arc {arc}: {left} mm² of brick at the groove's back");
        }
    }

    #[test]
    fn an_imported_curve_shows_no_facet_lines_and_keeps_the_edge_of_its_rim() {
        let s = post();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 800, 600);
        let img = scene.render(&cam, &[]);
        // Across its side at mid-height, every pixel from one edge of it to the other.
        let (x, y) = at(&cam, [0.0, 0.0, 500.0]);
        let reach = (190.0 * cam.scale) as i32;
        let across: Vec<Rgb> = (-reach..=reach).map(|dx| img.color(x.floor() + f64::from(dx) + 0.5, y)).collect();
        assert!(!across.contains(&EDGE), "{across:?}");
        // Where its top meets its side, nearest the camera, an edge.
        let (x, y) = at(&cam, [141.0, -141.0, 1000.0]);
        let rim: Vec<Rgb> = (-3..=3).map(|dy| img.color(x, y + f64::from(dy))).collect();
        assert!(rim.contains(&EDGE), "{rim:?}");
    }

    #[test]
    fn a_family_door_and_window_show_their_forms_in_the_wall_and_mirror_with_their_flips() {
        let mut s = house();
        s.script(
            r#"delete {"ids": [100006, 100007]}
               door {"at": [2000, 0], "family": "Single Door", "type": "800 x 2100"}
               window {"at": [8000, 3000], "family": "Fixed Window", "type": "600 x 900"}"#,
        )
        .unwrap();
        // The door and the window are 10 and 11 now (9 is the floor).
        let (door, window) = (100009, 100010);
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 1600, 1200);
        let pick_at = |cam: &Camera, img: &Image, p: P3| {
            let (x, y) = at(cam, p);
            img.pick(x, y)
        };
        let near = |p: P3| {
            let close = cam.zoom(6.0, at(&cam, p));
            let img = scene.render(&close, &[]);
            pick_at(&close, &img, p)
        };
        // Seen through the opening: the leaf's face (40 thick, in the middle of the wall), a jamb of the frame, a handle.
        assert_eq!(near([2000.0, -20.0, 1000.0]), Some(door), "the leaf");
        assert_eq!(near([1625.0, -100.0, 1000.0]), Some(door), "the jamb");
        assert_eq!(near([2250.0, -75.0, 1015.0]), Some(door), "the handle, 55 proud of the leaf");
        // The window's glass is 6 thick, in the middle of its wall, and not what a classic window's 50 mm panel is.
        assert_eq!(near([8003.0, 3000.0, 1550.0]), Some(window), "the glass");
        assert_eq!(near([5000.0, -100.0, 1500.0]), Some(100002), "the wall beside them");
        // Its hinge side's jamb is still there, on the other jamb's side, once flipped.
        run_flip(&mut s);
        let scene = Scene::new(&s.model);
        let close = cam.zoom(6.0, at(&cam, [2000.0, -20.0, 1000.0]));
        let img = scene.render(&close, &[]);
        // The handle moved to the other side of the leaf: where it was is only the leaf's face now.
        assert_eq!(pick_at(&close, &img, [1750.0, -75.0, 1015.0]), Some(door), "the handle on the other side");
    }

    fn run_flip(s: &mut Session) {
        s.execute("modify", &serde_json::json!({"id": 100009, "flip_hand": true})).unwrap();
    }

    /// The house with its walls of two layers: brick on the left of each, and a block to its right.
    fn brick_house() -> Session {
        let mut s = house();
        s.script(
            r#"type {"category": "wall", "name": "Brick wall", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete block", "thickness": 100}]}
               modify {"ids": [100002, 100003, 100004, 100005], "type": "Brick wall"}"#,
        )
        .unwrap();
        s
    }

    #[test]
    fn a_glass_layer_lets_what_is_behind_a_wall_show_through_in_a_plain_view() {
        let build = |layer: &str, columns: bool| {
            let mut s = Session::new();
            s.script(&format!(
                r#"type {{"category": "wall", "name": "Curtain", "layers": [{{"function": "structure", "material": "{layer}", "thickness": 100}}]}}
                   wall {{"points": [[0,0],[8000,0]], "type": "Curtain"}}"#
            ))
            .unwrap();
            if columns {
                s.script("column {\"at\": [3500, -900]}\ncolumn {\"at\": [3500, 900]}").unwrap();
            }
            s
        };
        let (glass, plain_wall) = (build("Glass", true), build("Concrete block", true));
        // One camera for all four, so the pictures line up.
        let cam = Scene::new(&glass.model).fit(AZIMUTH, ELEVATION, 400, 300);
        let render = |s: &Session| {
            let img = Scene::new(&s.model).render(&cam, &[]);
            let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id);
            (img, wall)
        };
        let (g, gw) = render(&glass);
        let (o, ow) = render(&plain_wall);
        let (g0, _) = render(&build("Glass", false));
        let (o0, _) = render(&build("Concrete block", false));
        let covered =
            |img: &Image, wall| (0..400 * 300).filter(|i| img.pick((i % 400) as f64, (i / 400) as f64) == wall).collect::<Vec<_>>();
        let differs =
            |a: &Image, b: &Image, px: &[usize]| px.iter().filter(|i| a.rgba[**i * 4..**i * 4 + 3] != b.rgba[**i * 4..**i * 4 + 3]).count();
        let (gc, oc) = (covered(&g, gw), covered(&o, ow));
        assert!(gc.len() > 300 && oc.len() > 300);
        assert!(differs(&g, &g0, &gc) > 50, "a column behind the glass shows through it");
        let (seen, not) = (differs(&g, &g0, &gc), differs(&o, &o0, &oc));
        assert!(not * 10 < seen, "and not through an opaque wall: {not} against {seen} pixels");
    }

    /// A height in the middle of a brick course (each 75 mm), up a wall.
    const COURSE: f64 = 1537.5;

    /// The view of `s` from the default angle, a picture 1600 by 1200 centred on `target`, `scale` px to the mm.
    fn closeup(s: &Session, target: P3, scale: f64) -> (Scene, Camera) {
        let scene = Scene::new(&s.model);
        let cam = Camera { target, scale, ..scene.fit(AZIMUTH, ELEVATION, 1600, 1200) };
        (scene, cam)
    }

    /// The colours along the north wall's face toward the house (its brick), from `x0` to `x1` mm at 1537.5 up (the middle of a course: 1500 is
    /// a joint), seen close up.
    fn along_the_brick(s: &Session, x0: f64, x1: f64, n: i32) -> Vec<Rgb> {
        let (scene, close) = closeup(s, [4000.0, 5900.0, COURSE], 0.8);
        let img = scene.render(&close, &[]);
        (0..n)
            .map(|i| {
                let (x, y) = at(&close, [x0 + (x1 - x0) * f64::from(i) / f64::from(n - 1), 5900.0, COURSE]);
                img.color(x, y)
            })
            .collect()
    }

    #[test]
    fn a_textured_material_varies_over_its_faces_at_its_real_size_and_none_is_one_shade() {
        let mut s = brick_house();
        let row = along_the_brick(&s, 3200.0, 4800.0, 120);
        let distinct: BTreeSet<(u8, u8, u8)> = row.iter().map(|c| (c.0, c.1, c.2)).collect();
        assert!(distinct.len() > 8, "bricks and joints: {} colours", distinct.len());
        assert!(row.iter().all(|c| c.0 > c.2), "brick red and the mortar's cream, never blue: {:?}", &row[..4]);
        // Its tile is 900 mm across: what's at one point is at the next, a tile along, within a level or two.
        let (a, b) = (along_the_brick(&s, 3300.0, 3300.0 + 1e-9, 2), along_the_brick(&s, 4200.0, 4200.0 + 1e-9, 2));
        let near = |p: Rgb, q: Rgb| p.0.abs_diff(q.0) <= 4 && p.1.abs_diff(q.1) <= 4 && p.2.abs_diff(q.2) <= 4;
        assert!(near(a[0], b[0]), "{:?} {:?}", a[0], b[0]);
        // A size of half that, and the pattern repeats twice as often: now a half tile along is the same.
        s.execute("material", &serde_json::json!({"name": "Brick", "texture": {"size": [450, 300]}})).unwrap();
        let (c, d) = (along_the_brick(&s, 3300.0, 3300.0 + 1e-9, 2), along_the_brick(&s, 3750.0, 3750.0 + 1e-9, 2));
        assert!(near(c[0], d[0]), "{:?} {:?}", c[0], d[0]);
        // Without its texture, one shade along the whole face, as before.
        s.execute("material", &serde_json::json!({"name": "Brick", "texture": null})).unwrap();
        let plain = along_the_brick(&s, 3200.0, 4800.0, 120);
        assert!(plain.iter().all(|c| *c == plain[0]), "{:?}", &plain[..4]);
        // The same wall in a section is paper and line, as it was: a texture is for the shaded view.
        s.execute("material", &serde_json::json!({"name": "Brick", "texture": {"kind": "brick"}})).unwrap();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let clip = Clip { near: f64::MAX, far: None, x: (0.0, 400.0), y: (0.0, 300.0) };
        let cut = scene.cut(&cam, &clip, &[]);
        assert!(cut.rgba.as_chunks::<4>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]), "grey, never a colour");
    }

    /// A PNG file whose left half is red and whose right half is blue, in the scratch folder.
    fn halves(name: &str) -> String {
        let (w, h) = (64u32, 8u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|k| if k % w < w / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let png = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap().encode_png().unwrap();
        let path = std::env::temp_dir().join(format!("bimcraft-{name}-{}.png", std::process::id()));
        std::fs::write(&path, png).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_picture_made_a_texture_lies_on_the_floor_as_laid_and_paint_gives_a_face_its_own_material() {
        let mut s = house();
        let path = halves("floor");
        // A floor of a material textured with the picture: a tile of 1000 by 1000 mm, red where x is under 500 from a metre's mark.
        s.script(&format!(
            r##"material {{"name": "Stripes", "color": "#808080", "texture": {{"kind": "image", "path": {path:?}, "size": [1000, 1000]}}}}
               type {{"category": "floor", "name": "Striped", "layers": [{{"material": "Stripes", "thickness": 200}}]}}
               delete {{"ids": [100008]}}
               floor {{"type": "Striped"}}"##
        ))
        .unwrap();
        // Seen from over the house's south-east, a floor point is hidden by the south wall unless it's over 3.7 m north of it, and by
        // the east wall unless it's over 3.7 m west of it: these, 4500 north and 1250 to 3750 east, aren't.
        let (scene, close) = closeup(&s, [2500.0, 4500.0, 0.0], 0.4);
        let img = scene.render(&close, &[]);
        let at_floor = |x: f64| {
            let (px, py) = at(&close, [x, 4500.0, 0.0]);
            img.color(px, py)
        };
        let (red, blue) = (|c: Rgb| i32::from(c.0) - i32::from(c.2), |c: Rgb| i32::from(c.2) - i32::from(c.0));
        for x in [1250.0, 2250.0, 3250.0] {
            let c = at_floor(x);
            assert!(red(c) > 80, "{x}: red, {c:?}");
        }
        for x in [1750.0, 2750.0, 3750.0] {
            let c = at_floor(x);
            assert!(blue(c) > 80, "{x}: blue, {c:?}");
        }
        // Moved by 500 mm, the halves swap; the picture itself is the project's, once.
        s.execute("material", &serde_json::json!({"name": "Stripes", "texture": {"offset": [500, 0]}})).unwrap();
        let (scene, close) = closeup(&s, [2500.0, 4500.0, 0.0], 0.4);
        let img = scene.render(&close, &[]);
        let (px, py) = at(&close, [3250.0, 4500.0, 0.0]);
        let c = img.color(px, py);
        assert!(blue(c) > 80, "blue now: {c:?}");
        assert_eq!(s.model.images.len(), Session::new().model.images.len() + 1);
        std::fs::remove_file(path).unwrap();
        // Paint: the face of a wall toward the house (the exterior of these walls, drawn the way round they are) in a material
        // of its own; the face away from it, the other.
        let mut s = brick_house();
        s.execute("paint", &serde_json::json!({"ids": [100004], "face": "exterior", "material": "Timber"})).unwrap();
        let (scene, close) = closeup(&s, [4000.0, 5900.0, COURSE], 0.8);
        let img = scene.render(&close, &[]);
        let (x, y) = at(&close, [4000.0, 5900.0, COURSE]);
        assert_eq!((img.pick(x, y), img.face(x, y)), (Some(100004), Some("exterior")));
        let row: Vec<Rgb> = (0..60).map(|i| img.color(at(&close, [3200.0 + 25.0 * f64::from(i), 5900.0, COURSE]).0, y)).collect();
        // Timber's tan, in boards (a gap between two, a joint along one, darker): where brick was red.
        let tan = row.iter().filter(|c| i32::from(c.0) - i32::from(c.2) > 30 && u32::from(c.1) * 100 > u32::from(c.0) * 70).count();
        assert!(tan >= 50 && row.iter().all(|c| c.0 >= c.2), "{tan} of 60 tan: {:?}", &row[..3]);
        // The outer face of the south wall is on its interior (a wall's exterior is to the left of its start to its end), and the
        // floor and the sky have faces of their own or none.
        let far = scene.fit(AZIMUTH, ELEVATION, 1600, 1200);
        let seen = scene.render(&far, &[]);
        let (fx, fy) = at(&far, [4000.0, -100.0, 1500.0]);
        assert_eq!((seen.pick(fx, fy), seen.face(fx, fy)), (Some(100002), Some("interior")));
        assert_eq!(seen.face(1.0, 1.0), None, "the sky");
        let top = at(&far, [4000.0, 4500.0, 0.0]);
        assert_eq!((seen.pick(top.0, top.1), seen.face(top.0, top.1)), (Some(100008), Some("top")), "the floor's");
    }

    #[test]
    fn paint_comes_off_follows_mirror_and_flip_and_names_profiled_and_half_circle_caps() {
        use serde_json::json;
        let mut s = Session::new();
        let id = |v: serde_json::Value| v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap();
        let paint = |s: &Session, id: u64| crate::element_json(&s.model, id)["params"]["Paint"].clone();
        // One face of a column painted as a whole loses its paint; the rest keep it.
        let col = id(s.execute("column", &json!({"at": [0, 3000]})).unwrap());
        s.execute("paint", &json!({"id": col, "material": "Brick"})).unwrap();
        s.execute("paint", &json!({"id": col, "face": "left", "material": null})).unwrap();
        assert_eq!(paint(&s, col), json!({"top": "Brick", "bottom": "Brick", "right": "Brick", "front": "Brick", "back": "Brick"}));
        // Mirrored, its front's paint is on the image of its front, now its back.
        s.execute("paint", &json!({"id": col, "face": "front", "material": "Timber"})).unwrap();
        s.execute("mirror", &json!({"ids": [col], "axis": [[0, 0], [1000, 0]]})).unwrap();
        assert_eq!((paint(&s, col)["back"].clone(), paint(&s, col)["front"].clone()), (json!("Timber"), json!("Brick")));
        // Paint on a face its type no longer has still comes off.
        let round = id(s.execute("column", &json!({"at": [3000, 3000]})).unwrap());
        s.execute("paint", &json!({"id": round, "face": "left", "material": "Timber"})).unwrap();
        s.execute("modify", &json!({"id": round, "type": "Round 300"})).unwrap();
        assert!(s.execute("paint", &json!({"id": round, "face": "left", "material": "Brick"})).is_err());
        s.execute("paint", &json!({"id": round, "face": "left", "material": null})).unwrap();
        assert!(paint(&s, round).is_null());
        // A wall's end caps keep their paint through a flip and a mirror.
        let w = id(s.execute("wall", &json!({"points": [[0, -5000], [4000, -5000]]})).unwrap());
        s.execute("paint", &json!({"id": w, "face": "start", "material": "Timber"})).unwrap();
        s.execute("flip", &json!({"ids": [w]})).unwrap();
        assert_eq!(paint(&s, w), json!({"end": "Timber"}));
        s.execute("mirror", &json!({"ids": [w], "axis": [[5000, 0], [5000, 1000]]})).unwrap();
        assert_eq!(paint(&s, w), json!({"start": "Timber"}));
        // A gable's sloped top is its top; a half circle's two ends are two planes, so a picture's plane tells them apart.
        let gable = id(s.execute("wall", &json!({"points": [[0, 10000], [6000, 10000]]})).unwrap());
        s.execute("modify", &json!({"id": gable, "profile": [[[0, 0], [6000, 0], [6000, 3000], [3000, 5000], [0, 3000]]]})).unwrap();
        let arc = id(s.execute("wall", &json!({"points": [[0, 20000], [4000, 20000]], "arc": 180})).unwrap());
        let scene = Scene::new(&s.model);
        let of = |owner: u64, face: &str| {
            scene
                .tris
                .iter()
                .enumerate()
                .filter(|(i, t)| t.owner == owner && scene.faces.get(*i) == Some(face))
                .map(|(i, t)| (t, scene.planes[i]))
                .collect::<Vec<_>>()
        };
        let sloped = of(gable, "top");
        assert!(sloped.iter().any(|(t, _)| t.p.iter().any(|p| p[2] > scene_base(&s, gable) + 3500.0)), "the gable's peak is its top");
        assert!(!of(gable, "bottom").is_empty() && !of(gable, "start").is_empty() && !of(gable, "end").is_empty());
        let (start, end) = (of(arc, "start"), of(arc, "end"));
        assert!(!start.is_empty() && !end.is_empty());
        assert!(start.iter().all(|(_, a)| end.iter().all(|(_, b)| a != b)), "the half circle's ends share no plane");
    }

    fn scene_base(s: &Session, id: u64) -> f64 {
        s.model.wall(id).map_or(0.0, |w| s.model.own_base(w))
    }

    #[test]
    fn paint_covers_the_steep_foot_of_a_dome() {
        use serde_json::json;
        let mut s = Session::new();
        let mass =
            s.execute("mass", &json!({"boundary": [[0, 0], [6000, 0], [6000, 6000], [0, 6000]], "height": 6000})).unwrap()["id"].clone();
        let made = s.execute("building_shell", &json!({"ids": [mass], "shape": "dome", "height": 3000})).unwrap();
        let roof = made["shells"][0]["roof"].as_u64().unwrap();
        s.execute("paint", &json!({"id": roof, "face": "top", "material": "Brick"})).unwrap();
        let brick = s.model.materials["Brick"].color;
        let scene = Scene::new(&s.model);
        let mut slopes = 0;
        for (i, t) in scene.tris.iter().enumerate().filter(|(_, t)| t.owner == roof) {
            if unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])))[2] > 0.05 {
                assert_eq!((scene.faces.get(i).unwrap_or(""), [t.color.0, t.color.1, t.color.2]), ("top", brick));
                slopes += 1;
            }
        }
        assert!(slopes >= 24, "{slopes}");
    }

    #[test]
    fn paint_wall_caps_and_column_faces_independently() {
        use serde_json::json;
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
        s.execute("window", &json!({"at": [2000,0]})).unwrap();
        s.execute("column", &json!({"at": [0,3000], "angle": 90})).unwrap();
        s.execute("column", &json!({"at": [3000,3000], "type": "Round 300"})).unwrap();
        s.execute("wall", &json!({"points": [[6000,0],[10000,0]], "arc": 90})).unwrap();
        let scene = Scene::new(&s.model);
        let faces = |id| {
            scene.tris.iter().enumerate().filter(|(_, t)| t.owner == id).map(|(i, _)| scene.faces.get(i).unwrap()).collect::<BTreeSet<_>>()
        };
        assert_eq!(faces(100002), BTreeSet::from(["", "exterior", "interior", "top", "bottom", "start", "end"]));
        assert_eq!(faces(100004), BTreeSet::from(["top", "bottom", "left", "right", "front", "back"]));
        assert_eq!(faces(100005), BTreeSet::from(["top", "bottom", "side"]));
        // The arc is built from strips. Only the two outer ends can take end paint.
        let axis = Axis::of(s.model.wall(100006).unwrap());
        for (i, t) in scene.tris.iter().enumerate().filter(|(_, t)| t.owner == 100006) {
            let at = |s: f64| t.p.iter().all(|p| (axis.project(P2(p[0], p[1])).0 - s).abs() < 0.01);
            assert_eq!(scene.faces.get(i) == Some("start"), at(0.0));
            assert_eq!(scene.faces.get(i) == Some("end"), at(axis.length()));
        }
        let mut arc = faces(100006);
        arc.remove("");
        assert_eq!(arc, BTreeSet::from(["exterior", "interior", "top", "bottom", "start", "end"]));
        assert!(s.execute("paint", &json!({"id":100005,"face":"left","material":"Brick"})).is_err());
        s.execute("paint", &json!({"id":100004,"face":"all","material":"Brick"})).unwrap();
        for (id, face) in [(100002, "start"), (100002, "top"), (100005, "side"), (100004, "right")] {
            s.execute("paint", &json!({"id":id,"face":face,"material":"Timber"})).unwrap();
        }
        let saved = s.model.to_json().unwrap();
        s.execute("paint", &json!({"id":100004,"face":"right","material":null})).unwrap();
        let removed = Scene::new(&s.model);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(crate::element_json(&s.model, 100004)["params"]["Paint"]["right"], "Timber");
        s.execute("redo", &json!({})).unwrap();
        assert!(crate::element_json(&s.model, 100004)["params"]["Paint"]["right"].is_null());
        let reopened = Model::read(&saved).unwrap().0;
        let after = Scene::new(&reopened);
        let color = |name: &str| {
            let [r, g, b] = reopened.materials[name].color;
            Rgb(r, g, b)
        };
        for (i, t) in after.tris.iter().enumerate() {
            let face = after.faces.get(i).unwrap();
            if t.owner == 100004 {
                // Local right points along world +Y after a quarter turn.
                let right = t.p.iter().all(|p| p[1] > 3000.01);
                assert_eq!(face == "right", right);
                assert_eq!(t.color, color(if right { "Timber" } else { "Brick" }));
                assert_eq!(removed.tris.get(i).unwrap().color, color("Brick"));
            } else if matches!((t.owner, face), (100002, "start" | "top") | (100005, "side")) {
                assert_eq!(t.color, color("Timber"));
            } else {
                assert_eq!(t.color, scene.tris.get(i).unwrap().color);
            }
        }
    }

    #[test]
    fn paint_changes_only_the_face_it_names() {
        let mut s = brick_house();
        let before = Scene::new(&s.model);
        s.execute("paint", &serde_json::json!({"ids": [100004], "face": "exterior", "material": "Timber"})).unwrap();
        let after = Scene::new(&s.model);
        let timber = s.model.materials["Timber"].color;
        assert_eq!(before.tris.len(), after.tris.len());
        let (mut painted, mut kept) = (0, 0);
        for (i, (a, b)) in before.tris.iter().zip(after.tris.iter()).enumerate() {
            if a.owner == 100004 && after.faces.get(i) == Some("exterior") {
                assert_eq!(b.color, Rgb(timber[0], timber[1], timber[2]), "triangle {i}");
                painted += 1;
            } else {
                assert_eq!(
                    (a.color, a.tex),
                    (b.color, b.tex),
                    "triangle {i}: the {:?} face of {} keeps what it was",
                    after.faces.get(i).unwrap_or(""),
                    a.owner
                );
                kept += usize::from(a.owner == 100004);
            }
        }
        assert!(painted > 0 && kept > 0, "{painted} painted, {kept} left of the wall's others");
    }

    #[test]
    fn a_texture_on_a_wall_runs_across_to_the_right_of_someone_looking_at_its_face_from_outside() {
        let mut s = house();
        let path = halves("wall");
        // Red where x is under 500 from a metre's mark, laid on the south wall's outer face: its face looks south, so across is east.
        s.script(&format!(
            r##"material {{"name": "Stripes", "color": "#808080", "texture": {{"kind": "image", "path": {path:?}, "size": [1000, 1000]}}}}
               paint {{"ids": [100002], "face": "interior", "material": "Stripes"}}"##
        ))
        .unwrap();
        let scene = Scene::new(&s.model);
        let far = scene.fit(AZIMUTH, ELEVATION, 1600, 1200);
        let img = scene.render(&far, &[]);
        let colour = |x: f64| {
            let (px, py) = at(&far, [x, -100.0, 1500.0]);
            let c = img.color(px, py);
            i32::from(c.0) - i32::from(c.2)
        };
        for x in [4250.0, 5250.0, 6250.0] {
            assert!(colour(x) > 80, "{x}: red");
        }
        for x in [4750.0, 5750.0, 6750.0] {
            assert!(colour(x) < -80, "{x}: blue");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_hip_roofs_texture_runs_along_the_eave_of_its_end_faces_too() {
        let mut s = house();
        let path = halves("hip");
        // An 8/12 hip over the house, made of a material whose picture is red where across is under 500 from a metre's mark.
        s.script(&format!(
            r##"material {{"name": "Stripes", "color": "#808080", "texture": {{"kind": "image", "path": {path:?}, "size": [1000, 1000]}}}}
               type {{"category": "roof", "name": "Striped", "layers": [{{"material": "Stripes", "thickness": 50}}]}}
               roof {{"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 33.69, "overhang": 0, "type": "Striped"}}"##
        ))
        .unwrap();
        let (id, roof) =
            s.model.elements.iter().find_map(|(id, e)| if let Element::Roof(r) = e { Some((*id, r.clone())) } else { None }).unwrap();
        let eave = s.model.roof_eave_height(&roof);
        let scene = Scene::new(&s.model);
        let far = scene.fit(AZIMUTH, ELEVATION, 1600, 1200);
        let img = scene.render(&far, &[]);
        // A point on the roof's top, `d` in from the eave at x 8000 (the east face) or y 0 (the south face): the top lies a
        // layer over the eave, so it is lifted that much and a little.
        let red = |p: P3| {
            let (px, py) = at(&far, p);
            let c = img.color(px, py);
            assert_eq!(img.pick(px, py), Some(id), "the roof at {p:?}");
            i32::from(c.0) - i32::from(c.2)
        };
        let up = |d: f64| eave + d * 8.0 / 12.0 + 60.0;
        // The east face: courses along its eave, which runs north, so the picture's halves change going along it...
        for y in [2250.0, 3250.0] {
            assert!(red([7250.0, y, up(750.0)]) > 40, "east face, y {y}: red");
        }
        for y in [2750.0, 3750.0] {
            assert!(red([7250.0, y, up(750.0)]) < -40, "east face, y {y}: blue, as courses run along its eave, not up it");
        }
        // ... and not going up it.
        for d in [500.0, 1250.0] {
            assert!(red([8000.0 - d, 2250.0, up(d)]) > 40, "east face, {d} up: red");
        }
        // The south face, as before: along its eave, east.
        for x in [3250.0, 4250.0] {
            assert!(red([x, 750.0, up(750.0)]) > 40, "south face, x {x}: red");
        }
        for x in [3750.0, 4750.0] {
            assert!(red([x, 750.0, up(750.0)]) < -40, "south face, x {x}: blue");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn tinted_elements_show_in_their_tint() {
        let s = house();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let (x, y) = at(&cam, [5000.0, -100.0, 1500.0]);
        let plain = scene.render(&cam, &[]).color(x, y);
        let tinted = scene.render(&cam, &[(100002, Rgb(37, 99, 235))]).color(x, y);
        assert!(plain.2 <= plain.0 && tinted.2 > tinted.0 + 40, "{plain:?} {tinted:?}");
    }

    #[test]
    fn the_camera_fits_the_model_and_orbits_pans_and_zooms() {
        let s = house();
        let cam = Scene::new(&s.model).fit(AZIMUTH, ELEVATION, 400, 300);
        for (x, y) in [(0.0, 0.0), (8000.0, 0.0), (8000.0, 6000.0), (0.0, 6000.0)] {
            for z in [0.0, 3000.0] {
                let (px, py) = at(&cam, [x, y, z]);
                assert!((0.0..400.0).contains(&px) && (0.0..300.0).contains(&py), "[{x}, {y}, {z}] at {px}, {py}");
            }
        }
        // Orbiting turns about the target, which stays in the middle of the image.
        let turned = cam.orbit(90.0, 100.0);
        assert_eq!((turned.azimuth, turned.elevation), (45.0, 90.0), "straight down, and no further");
        // Straight down, a wall's top shows over its foot: none of its sides shows (#858).
        for (x, y) in [(0.0, 0.0), (8000.0, 6000.0)] {
            let ((x0, y0), (x1, y1)) = (at(&turned, [x, y, 0.0]), at(&turned, [x, y, 3000.0]));
            assert!((x0 - x1).abs() < 1e-6 && (y0 - y1).abs() < 1e-6, "[{x}, {y}]: {x0}, {y0} below {x1}, {y1}");
        }
        let under = cam.orbit(0.0, -200.0);
        assert_eq!(under.elevation, -90.0, "straight up");
        let ((x0, y0), (x1, y1)) = (at(&under, [0.0, 0.0, 0.0]), at(&under, [0.0, 0.0, 3000.0]));
        assert!((x0 - x1).abs() < 1e-6 && (y0 - y1).abs() < 1e-6, "{x0}, {y0} above {x1}, {y1}");
        let (x, y) = at(&turned, turned.target);
        assert!((x - 200.0).abs() < 1e-9 && (y - 150.0).abs() < 1e-9);
        // A pan carries the point under one pixel to another; a zoom keeps the point under the cursor.
        let p = cam.unproject((100.0, 80.0));
        let (x, y) = at(&cam.pan((100.0, 80.0), (150.0, 120.0)), p);
        assert!((x - 150.0).abs() < 1e-6 && (y - 120.0).abs() < 1e-6);
        let zoomed = cam.zoom(2.0, (100.0, 80.0));
        let (x, y) = at(&zoomed, p);
        assert!((x - 100.0).abs() < 1e-6 && (y - 80.0).abs() < 1e-6 && zoomed.scale == cam.scale * 2.0);
    }

    #[test]
    fn a_perspective_camera_sees_the_nearer_of_two_like_things_larger_and_orbits_pans_and_zooms_as_ever() {
        let s = house();
        let scene = Scene::new(&s.model);
        let flat = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let cam = scene.fit_from(Camera { lens: Some(LENS), ..flat }, &Look::default());
        // All the house is in the picture, and the eye stands back from the target as far as the lens and scale say.
        for (x, y) in [(0.0, 0.0), (8000.0, 0.0), (8000.0, 6000.0), (0.0, 6000.0)] {
            for z in [0.0, 3000.0] {
                let (px, py) = at(&cam, [x, y, z]);
                assert!((0.0..400.0).contains(&px) && (0.0..300.0).contains(&py), "[{x}, {y}, {z}] at {px}, {py}");
            }
        }
        let d = cam.eye_distance().unwrap();
        assert!((d - 400.0 * LENS / FILM / cam.scale).abs() < 1e-6);
        assert_eq!(flat.eye_distance(), None, "a parallel view has no eye");
        // The south-east corner is nearer the eye than the north-west one: its 3 m of height is longer in the picture.
        let tall = |x: f64, y: f64| at(&cam, [x, y, 0.0]).1 - at(&cam, [x, y, 3000.0]).1;
        assert!(tall(8000.0, 0.0) > tall(0.0, 6000.0) * 1.1, "{} {}", tall(8000.0, 0.0), tall(0.0, 6000.0));
        let even = |x: f64, y: f64| at(&flat, [x, y, 0.0]).1 - at(&flat, [x, y, 3000.0]).1;
        assert!((even(8000.0, 0.0) - even(0.0, 6000.0)).abs() < 1e-9, "parallel, they are as long");
        // Nearer is larger in depth, and a pixel's depth gives back the point it shows.
        let (near, far) = (cam.project([8000.0, 0.0, 0.0]), cam.project([0.0, 6000.0, 0.0]));
        assert!(near.2 > far.2);
        let back = cam.point_at((near.0, near.1), near.2);
        assert!(dist(back, [8000.0, 0.0, 0.0]) < 1e-6, "{back:?}");
        // Behind the eye, nothing.
        let behind = add(cam.eye().unwrap(), mul(sub(cam.eye().unwrap(), cam.target), 0.5));
        assert!(cam.project(behind).0.is_nan());
        // Orbit, pan and zoom as a parallel view does: the target in the middle, the point under the cursor kept.
        let turned = cam.orbit(90.0, 10.0);
        let (x, y) = at(&turned, turned.target);
        assert!((x - 200.0).abs() < 1e-9 && (y - 150.0).abs() < 1e-9);
        assert!((turned.eye_distance().unwrap() - d).abs() < 1e-9, "orbiting keeps the eye as far off");
        let p = cam.unproject((100.0, 80.0));
        let (x, y) = at(&cam.pan((100.0, 80.0), (150.0, 120.0)), p);
        assert!((x - 150.0).abs() < 1e-6 && (y - 120.0).abs() < 1e-6);
        let zoomed = cam.zoom(2.0, (100.0, 80.0));
        let (x, y) = at(&zoomed, p);
        assert!((x - 100.0).abs() < 1e-6 && (y - 80.0).abs() < 1e-6);
        assert!((zoomed.eye_distance().unwrap() - d / 2.0).abs() < 1e-6, "zooming in walks the eye in");
        // A wider picture or a longer lens leaves the eye where it stood.
        for next in [cam.sized(800, 300, Some(LENS)), cam.sized(400, 300, Some(85.0))] {
            assert!(dist(next.eye().unwrap(), cam.eye().unwrap()) < 1e-6);
        }
        assert_eq!(cam.sized(400, 300, None).eye(), None, "back to parallel");
        assert_eq!(flat.sized(400, 300, Some(LENS)).scale, flat.scale, "into perspective, the target keeps its scale");
        // The eye raised to 1.6 m: the target stays, and the eye is that high, as far across the plan from it.
        let low = cam.with_eye_elevation(1600.0);
        let eye = low.eye().unwrap();
        assert!((eye[2] - 1600.0).abs() < 1e-6 && dist(low.target, cam.target) < 1e-9, "{eye:?}");
        let across = |c: &Camera| (c.eye().unwrap()[0] - c.target[0]).hypot(c.eye().unwrap()[1] - c.target[1]);
        assert!((across(&low) - across(&cam)).abs() < 1e-6);
        assert_eq!(low.eye_elevation(), Some(eye[2]));
        // A drag from a point's picture to another's moves it along an axis by as far as they are apart, however foreshortened.
        let (a, b) = ([8000.0, 0.0, 3000.0], [8000.0, 0.0, 500.0]);
        let moved = cam.along(2, a, at(&cam, a), at(&cam, b)).unwrap();
        assert!((moved + 2500.0).abs() < 1e-6, "{moved}");
        let moved = cam.along(1, a, at(&cam, a), at(&cam, [8000.0, 4000.0, 3000.0])).unwrap();
        assert!((moved - 4000.0).abs() < 1e-6, "{moved}");
    }

    #[test]
    fn a_3d_view_is_turned_to_perspective_through_a_lens_and_back_and_renders_so() {
        use serde_json::json;
        let mut s = house();
        let lens = |s: &Session| match s.model.default_3d().and_then(|v| s.model.elements.get(v)) {
            Some(Element::View3D(v)) => v.perspective.filter(|p| p.on).map(|p| p.lens),
            _ => None,
        };
        assert_eq!(lens(&s), None, "parallel to begin with");
        let r = s.execute("perspective", &json!({})).unwrap();
        assert_eq!((r["on"].as_bool(), r["lens"].as_f64()), (Some(true), Some(LENS)));
        assert_eq!(lens(&s), Some(LENS));
        s.execute("perspective", &json!({"lens": 50})).unwrap();
        assert_eq!(lens(&s), Some(50.0));
        // A lens no camera has, or a view that isn't 3D, is refused and changes nothing.
        for bad in [json!({"lens": 2}), json!({"lens": 5000}), json!({"lens": "long"}), json!({"on": "yes"}), json!({"view": "Level 1"})] {
            assert!(s.execute("perspective", &bad).is_err(), "{bad}");
        }
        assert_eq!(lens(&s), Some(50.0));
        // The 3D view renders as its camera sees it, and from as high as the eye is put.
        let png = |r: &serde_json::Value| r["pngBase64"].as_str().map(str::len);
        let seen = s.execute("render", &json!({"view": "{3D}", "width": 200, "height": 150})).unwrap();
        assert_eq!(seen["lens"].as_f64(), Some(50.0));
        let low = s.execute("render", &json!({"view": "{3D}", "width": 200, "height": 150, "eye_elevation": 1600})).unwrap();
        assert!((low["eye_elevation"].as_f64().unwrap() - 1600.0).abs() < 1e-6);
        assert_ne!(png(&seen), png(&low));
        // Turned off, it keeps its lens for when it's turned on again.
        let r = s.execute("perspective", &json!({"on": false})).unwrap();
        assert_eq!((r["on"].as_bool(), r["lens"].as_f64()), (Some(false), Some(50.0)));
        assert_eq!(lens(&s), None);
        let flat = s.execute("render", &json!({"view": "{3D}", "width": 200, "height": 150})).unwrap();
        assert!(flat["lens"].is_null() && flat["eye_elevation"].is_null());
        assert!(s.execute("render", &json!({"view": "{3D}", "eye_elevation": 1600})).is_err(), "a parallel view has no eye");
        s.execute("perspective", &json!({"on": true})).unwrap();
        assert_eq!(lens(&s), Some(50.0));
        // It is the view's, and saved with it.
        let reopened = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
        assert!(
            matches!(reopened.default_3d().and_then(|v| reopened.elements.get(v)), Some(Element::View3D(v)) if v.perspective.is_some())
        );
    }

    fn dist(a: P3, b: P3) -> f64 {
        dot(sub(a, b), sub(a, b)).sqrt()
    }

    /// The `camera` command: it creates a named perspective 3D view from an eye and a target, changes an
    /// existing one, and reads a camera back, as MCP and the desktop use it.
    #[test]
    fn a_camera_command_makes_and_reads_a_camera_view_from_an_eye_and_a_target() {
        use serde_json::json;
        let mut s = house();
        // The camera and the lit lens of the view named `name`, if it is a 3D view with one.
        let camera = |s: &Session, name: &str| -> Option<(crate::model::ViewCamera, Option<f64>)> {
            s.model.elements.iter().find_map(|(_, e)| match e {
                Element::View3D(v) if v.name == name => Some((v.camera?, v.perspective.filter(|p| p.on).map(|p| p.lens))),
                _ => None,
            })
        };
        // Creation: a new view stands where the eye looks at the target, in perspective, named by number.
        let eye = [-5000.0, -4000.0, 1600.0];
        let target = [4000.0, 3000.0, 1200.0];
        let r = s.execute("camera", &json!({"eye": eye, "target": target})).unwrap();
        let id = r["id"].as_u64().unwrap();
        assert_eq!(r["name"].as_str(), Some("Camera 1"));
        assert_eq!((r["eye"].clone(), r["target"].clone()), (json!(eye), json!(target)));
        assert_eq!((r["lens"].as_f64(), r["perspective"].as_bool()), (Some(LENS), Some(true)));
        assert_eq!(camera(&s, "Camera 1").map(|(_, l)| l), Some(Some(LENS)));
        assert!(matches!(s.model.elements.get(id), Some(Element::View3D(v)) if v.name == "Camera 1"));
        // A second camera is named after the first's.
        let r2 = s.execute("camera", &json!({"eye": [0.0, -8000.0, 1700.0], "target": [4000.0, 3000.0, 1000.0], "lens": 24})).unwrap();
        assert_eq!(r2["name"].as_str(), Some("Camera 2"));
        assert_eq!(r2["lens"].as_f64(), Some(24.0));
        // Changing a view's camera keeps its id and its number.
        let moved = s.execute("camera", &json!({"view": "Camera 1", "eye": [-6000.0, -5000.0, 2000.0], "target": target})).unwrap();
        assert_eq!(moved["view"].as_u64(), Some(id));
        assert_eq!(camera(&s, "Camera 1").map(|(c, _)| c.eye), Some([-6000.0, -5000.0, 2000.0]));
        // Its lens (its angle of view) changes on the same view, keeping its id and its points.
        let relensed =
            s.execute("camera", &json!({"view": "Camera 1", "eye": [-6000.0, -5000.0, 2000.0], "target": target, "lens": 50})).unwrap();
        assert_eq!((relensed["view"].as_u64(), relensed["lens"].as_f64()), (Some(id), Some(50.0)));
        assert_eq!(camera(&s, "Camera 1").map(|(c, l)| (c.eye, l)), Some(([-6000.0, -5000.0, 2000.0], Some(50.0))));
        // Reading the default `{3D}` before it was ever made: no camera, not in perspective, and reading made nothing.
        let before = s.execute("camera", &json!({"view": "{3D}"})).unwrap();
        assert_eq!(
            (before["eye"].clone(), before["target"].clone(), before["perspective"].clone()),
            (json!(null), json!(null), json!(false))
        );
        assert!(s.model.default_3d().is_none(), "reading made nothing");
        // A lens alone on a view with no camera yet has no points to keep: refused, and it makes nothing.
        assert!(s.execute("camera", &json!({"view": "{3D}", "lens": 50})).is_err());
        assert!(s.model.default_3d().is_none(), "a refused change made nothing");
        // The default 3D view can be given a camera too, by name.
        s.execute("camera", &json!({"view": "{3D}", "eye": [0.0, -12000.0, 9000.0], "target": [4000.0, 3000.0, 1500.0]})).unwrap();
        assert!(matches!(s.model.default_3d().and_then(|v| s.model.elements.get(v)), Some(Element::View3D(v)) if v.camera.is_some()));
        // Reading: the camera comes back with its lens; a view without one says so.
        let read = s.execute("camera", &json!({"view": "Camera 1"})).unwrap();
        assert_eq!((read["eye"].clone(), read["target"].clone()), (json!([-6000.0, -5000.0, 2000.0]), json!(target)));
        assert_eq!((read["lens"].as_f64(), read["perspective"].as_bool()), (Some(50.0), Some(true)));
        // A lens alone is a change, not a read: it keeps the eye and the target.
        let relensed_only = s.execute("camera", &json!({"view": "Camera 1", "lens": 80})).unwrap();
        assert_eq!(
            (relensed_only["eye"].clone(), relensed_only["target"].clone(), relensed_only["lens"].as_f64()),
            (json!([-6000.0, -5000.0, 2000.0]), json!(target), Some(80.0))
        );
        // A point alone moves just that point; the other stays where the camera had it.
        let eyed_only = s.execute("camera", &json!({"view": "Camera 1", "eye": [-7000.0, -4000.0, 2100.0]})).unwrap();
        assert_eq!(eyed_only["target"], json!(target));
        assert_eq!(camera(&s, "Camera 1").map(|(c, l)| (c.eye, l)), Some(([-7000.0, -4000.0, 2100.0], Some(80.0))));
        // Changed camera, still read back.
        let plain = s.execute("camera", &json!({"view": "Camera 2"})).unwrap();
        assert_eq!(plain["eye"], json!([0.0, -8000.0, 1700.0]));
        // The built camera's eye and target are the ones given (the render path uses them).
        let built = Camera::at(eye, target, LENS, 400, 300);
        assert!((built.eye().unwrap()[0] - eye[0]).abs() < 1e-6 && dist(built.eye().unwrap(), eye) < 1e-6, "{:?}", built.eye());
        assert_eq!(built.target, target);
        assert_eq!(built.lens, Some(LENS));
        // It is saved with the project and read back.
        let reopened = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
        let again = reopened.elements.iter().find(|(_, e)| matches!(e, Element::View3D(v) if v.name == "Camera 1"));
        assert!(again.is_some_and(|(_, e)| matches!(e, Element::View3D(v) if v.camera.is_some())), "the camera is saved");
    }

    /// What the `camera` command refuses: an eye at the target, bad coordinates, a lens no camera has, a view that
    /// isn't 3D, and a missing eye or target when one is asked for.
    #[test]
    fn the_camera_command_refuses_what_no_camera_would_be() {
        use serde_json::json;
        let mut s = house();
        let eye = [0.0, -8000.0, 1600.0];
        let target = [4000.0, 3000.0, 1200.0];
        for bad in [
            json!({"eye": eye, "target": eye}),
            json!({"eye": eye}),
            json!({"target": target}),
            json!({"eye": [f64::MAX, 0.0, 0.0], "target": target}),
            json!({"eye": "far", "target": target}),
            json!({"eye": [0.0, -8000.0], "target": target}),
            json!({"eye": eye, "target": target, "lens": 2}),
            json!({"eye": eye, "target": target, "lens": 5000}),
            json!({"view": "Level 1", "eye": eye, "target": target}),
            json!({"view": "nowhere", "eye": eye, "target": target}),
        ] {
            assert!(s.execute("camera", &bad).is_err(), "{bad}");
        }
        // A changed view stays as it was after a refused change.
        s.execute("camera", &json!({"eye": eye, "target": target})).unwrap();
        s.execute("camera", &json!({"view": "Camera 1", "eye": [1000.0, -9000.0, 1700.0], "target": target})).unwrap();
        assert!(s.execute("camera", &json!({"view": "Camera 1", "eye": eye, "target": eye})).is_err());
        assert!(
            matches!(
                s.model.elements.iter().find(|(_, e)| matches!(e, Element::View3D(v) if v.name == "Camera 1")),
                Some((_, Element::View3D(v))) if v.camera == Some(crate::model::ViewCamera { eye: [1000.0, -9000.0, 1700.0], target })
            ),
            "the refused change left the camera alone"
        );
    }

    /// A camera view renders from its own eye through its lens, and its picture differs from the default's.
    #[test]
    fn a_camera_view_renders_from_where_its_camera_stands() {
        use serde_json::json;
        let mut s = house();
        s.execute("camera", &json!({"eye": [-5000.0, -4000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let png = |r: &serde_json::Value| r["pngBase64"].as_str().map(str::len);
        let named = s.execute("render", &json!({"view": "Camera 1", "width": 300, "height": 200})).unwrap();
        assert_eq!(named["kind"].as_str(), Some("3D view"));
        assert_eq!(named["eye"], json!([-5000.0, -4000.0, 1600.0]));
        assert_eq!(named["lens"].as_f64(), Some(LENS));
        assert!(png(&named).is_some());
        // The default 3D view, fitted over the model, looks different.
        let flat = s.execute("render", &json!({"view": "{3D}", "width": 300, "height": 200})).unwrap();
        assert_ne!(png(&named), png(&flat));
        // Rendering the camera again is stable.
        let again = s.execute("render", &json!({"view": "Camera 1", "width": 300, "height": 200})).unwrap();
        assert_eq!(png(&named), png(&again));
        // A camera view renders through its lens, and asks for a usable picture.
        assert!(s.execute("render", &json!({"view": "Camera 1", "width": 5})).is_ok());
    }

    /// A camera stands on its level's plan: its mark is drawn there and picks as the view; another level's plan doesn't show it.
    #[test]
    fn a_camera_shows_on_its_levels_plan_and_a_pick_there_finds_it() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [12000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let d = crate::render::plan(&s.model, 100000, 900, 700);
        assert!(d.owners.iter().flatten().any(|o| *o == id), "its mark is on Level 1's plan");
        assert_eq!(d.pick(d.view.px(P2(12000.0, 3000.0)), 8.0), Some(id), "a pick at its eye finds the view");
        // Level 2's plan doesn't show it: the camera stands on Level 1.
        let up = crate::render::plan(&s.model, 100001, 900, 700);
        assert!(!up.owners.iter().flatten().any(|o| *o == id), "not on another level's plan");
        // Raised through Level 2's mark, it stands on Level 2's plan at once: the level follows the eye.
        s.execute("camera", &json!({"view": "Camera 1", "eye": [12000.0, 3000.0, 4000.0]})).unwrap();
        assert!(!crate::render::plan(&s.model, 100000, 900, 700).owners.iter().flatten().any(|o| *o == id), "gone from Level 1");
        assert!(
            crate::render::plan(&s.model, 100001, 900, 700).owners.iter().flatten().any(|o| *o == id),
            "its mark follows its eye to Level 2"
        );
    }

    /// Moving or mirroring a camera's mark on the plan takes the camera as a whole (each point keeping its height); a view
    /// with no camera of its own still has no place in plan.
    #[test]
    fn a_camera_view_moves_on_the_plan_as_a_whole() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [1500.0, -2200.0, 1600.0], "target": [5000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let cam = |s: &Session| match s.model.elements.get(id) {
            Some(Element::View3D(v)) => v.camera,
            _ => None,
        };
        // Dragged east and north: both points go, each keeping its height.
        s.execute("move", &json!({"ids": [id], "by": [2000.0, 500.0]})).unwrap();
        assert_eq!(
            cam(&s),
            Some(crate::model::ViewCamera { eye: [3500.0, -1700.0, 1600.0], target: [7000.0, 3500.0, 1200.0] }),
            "the mark drags the camera with it"
        );
        assert_eq!(s.model.check(), Ok(()));
        // Mirrored over the east-west line: it looks back the other way, still at its heights.
        s.execute("mirror", &json!({"ids": [id], "axis": [[0.0, 0.0], [1000.0, 0.0]]})).unwrap();
        assert_eq!(
            cam(&s),
            Some(crate::model::ViewCamera { eye: [3500.0, 1700.0, 1600.0], target: [7000.0, -3500.0, 1200.0] }),
            "a mirror image flips it in plan, keeping its heights"
        );
        // The default `{3D}`, with no camera of its own, still has nothing to move.
        s.execute("perspective", &json!({})).unwrap();
        let flat = s.model.default_3d().unwrap_or_default();
        let e = s.execute("move", &json!({"ids": [flat], "by": [100.0, 0.0]})).unwrap_err();
        assert!(e.contains("has no place in plan"), "{e}");
    }

    /// `move` with `end: eye` changes only the eye in plan, keeping its height and the target byte for byte.
    #[test]
    fn move_end_eye_moves_only_the_eye_in_plan_and_keeps_its_height_and_target() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [-1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let target = json!([4000.0, 3000.0, 1200.0]);
        let moved = s.execute("move", &json!({"ids": [id], "by": [1500.0, -500.0], "end": "eye"})).unwrap();
        assert_eq!(moved, json!({"moved": [id], "end": "eye"}));
        let Some(Element::View3D(v)) = s.model.elements.get(id) else { panic!("the camera view is there") };
        assert_eq!(v.camera.unwrap().eye, [500.0, 2500.0, 1600.0]);
        assert_eq!(v.camera.unwrap().target, [4000.0, 3000.0, 1200.0]);
        assert_eq!(serde_json::to_value(v.camera.unwrap().target).unwrap(), target);
    }

    /// `move` with `end: target` changes only the target in plan, keeping the eye.
    #[test]
    fn move_end_target_moves_only_the_target_and_keeps_the_eye() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [-1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let moved = s.execute("move", &json!({"ids": [id], "by": [0.0, 1500.0], "end": "target"})).unwrap();
        assert_eq!(moved, json!({"moved": [id], "end": "target"}));
        let Some(Element::View3D(v)) = s.model.elements.get(id) else { panic!("the camera view is there") };
        assert_eq!(v.camera.unwrap().eye, [-1000.0, 3000.0, 1600.0]);
        assert_eq!(v.camera.unwrap().target, [4000.0, 4500.0, 1200.0]);
    }

    /// Moving a camera's eye or target keeps every other field of the view: perspective, lens, parallel frame, oblique,
    /// axonometric, graphics, section box, display, work plane, background, scope box and name.
    #[test]
    fn move_end_camera_preserves_projection_and_other_view_fields() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [-1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0], "lens": 50.0})).unwrap();
        let id = r["id"].as_u64().unwrap();
        s.execute("axonometric", &json!({"view": id, "kind": "military", "angle": 30.0, "scale": 0.7})).unwrap();
        let before = match s.model.elements.get(id) {
            Some(Element::View3D(v)) => v.clone(),
            _ => panic!("the camera view is there"),
        };
        assert_eq!(before.perspective, Some(crate::model::Perspective { lens: 50.0, on: false }));
        assert!(before.oblique.is_some() && before.oblique_angle == Some(30.0) && before.oblique_scale == Some(0.7));
        s.execute("move", &json!({"ids": [id], "by": [500.0, -250.0], "end": "eye"})).unwrap();
        let after = match s.model.elements.get(id) {
            Some(Element::View3D(v)) => v.clone(),
            _ => panic!("the camera view is there"),
        };
        let expected = crate::model::View3D {
            camera: Some(crate::model::ViewCamera { eye: [-500.0, 2750.0, 1600.0], target: [4000.0, 3000.0, 1200.0] }),
            ..before.clone()
        };
        assert_eq!(after, expected, "only the eye's x and y changed");
        s.execute("move", &json!({"ids": [id], "by": [100.0, 200.0], "end": "target"})).unwrap();
        let after = match s.model.elements.get(id) {
            Some(Element::View3D(v)) => v.clone(),
            _ => panic!("the camera view is there"),
        };
        let expected = crate::model::View3D {
            camera: Some(crate::model::ViewCamera { eye: [-500.0, 2750.0, 1600.0], target: [4100.0, 3200.0, 1200.0] }),
            ..before
        };
        assert_eq!(after, expected, "only the target's x and y changed");
    }

    /// `move` with `end` refuses several ids, a non-camera, a view without a camera, a dz and an unknown end, changing
    /// neither the model, the history nor dirty.
    #[test]
    fn move_end_for_a_camera_refuses_bad_requests() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [-1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        s.execute("perspective", &json!({})).unwrap();
        let flat = s.model.default_3d().unwrap_or_default();
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        let (model, steps, dirty) = (s.model.clone(), s.history().len(), s.dirty());
        for params in [
            json!({"ids": [id, wall], "by": [10.0, 0.0], "end": "eye"}),
            json!({"ids": [wall], "by": [10.0, 0.0], "end": "eye"}),
            json!({"ids": [flat], "by": [10.0, 0.0], "end": "target"}),
            json!({"ids": [id], "by": [10.0, 20.0, 30.0], "end": "eye"}),
            json!({"ids": [id], "by": [10.0, 0.0], "end": "middle"}),
        ] {
            let e = s.execute("move", &params).unwrap_err();
            assert!(e.starts_with("move: "), "{params}: {e}");
            assert_eq!(s.model, model, "{params}: the model is untouched");
            assert_eq!(s.history().len(), steps, "{params}: no history step");
            assert_eq!(s.dirty(), dirty, "{params}: dirty is untouched");
        }
        let e = s.execute("move", &json!({"ids": [flat], "by": [10.0, 0.0], "end": "eye"})).unwrap_err();
        assert!(e.starts_with("move: ") && e.contains("has no camera to move"), "{e}");
    }

    /// Moving an eye or target onto the other point in 3D is refused by the model check and rolled back.
    #[test]
    fn move_end_that_puts_the_eye_on_the_target_is_refused_by_check() {
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [0.0, 0.0, 1200.0], "target": [4000.0, 0.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let before = s.model.clone();
        let steps = s.history().len();
        let e = s.execute("move", &json!({"ids": [id], "by": [4000.0, 0.0], "end": "eye"})).unwrap_err();
        assert!(e.contains("eye is on its target"), "{e}");
        assert_eq!(s.model, before, "the move rolled back");
        assert_eq!(s.history().len(), steps, "no history step");
    }

    /// `camera_part_at` finds the eye, target and line with node priority, nearest node, target tie-break, no line past
    /// the ends, only grips for a zero-length line, and deterministic choice between cameras; `camera_at` is unchanged.
    #[test]
    fn camera_part_at_finds_eye_target_and_line_with_priority() {
        use crate::geom::P2;
        use crate::render::{CAMERA_LINE_REACH, CAMERA_NODE_REACH, CameraPart, View, camera_at, camera_part_at};
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let v = View { scale: 0.1, cx: 0.0, cy: 0.0, width: 1000, height: 1000, angle: 0.0 };
        let eye = v.px(P2(1000.0, 3000.0));
        let target = v.px(P2(4000.0, 3000.0));
        assert_eq!((eye, target), ((600.0, 200.0), (900.0, 200.0)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), Some((id, CameraPart::Eye)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, target), Some((id, CameraPart::Target)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, (750.0, 200.0)), Some((id, CameraPart::Line)));
        // A node's own reach wins over the line beneath it.
        assert_eq!(camera_part_at(&s.model, 100000, &v, (605.0, 200.0)), Some((id, CameraPart::Eye)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, (895.0, 200.0)), Some((id, CameraPart::Target)));
        // Past the end of the segment, the line does not reach.
        assert_eq!(camera_part_at(&s.model, 100000, &v, (910.0, 200.0)), None);
        // A short line: the nearest node wins; a tie goes to the target.
        let short = s.execute("camera", &json!({"eye": [1000.0, 1000.0, 1600.0], "target": [1150.0, 1000.0, 1200.0]})).unwrap();
        let short_id = short["id"].as_u64().unwrap();
        let a = v.px(P2(1000.0, 1000.0));
        let b = v.px(P2(1150.0, 1000.0));
        assert_eq!(camera_part_at(&s.model, 100000, &v, (a.0 + 2.0, a.1)), Some((short_id, CameraPart::Eye)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, ((a.0 + b.0) / 2.0, a.1)), Some((short_id, CameraPart::Target)));
        // A zero-length line has only grips, with the target on top.
        let down = s.execute("camera", &json!({"eye": [2000.0, 2000.0, 1600.0], "target": [2000.0, 2000.0, 1200.0]})).unwrap();
        let down_id = down["id"].as_u64().unwrap();
        let same = v.px(P2(2000.0, 2000.0));
        assert_eq!(camera_part_at(&s.model, 100000, &v, same), Some((down_id, CameraPart::Target)));
        assert_eq!(camera_part_at(&s.model, 100000, &v, (same.0 + 10.0, same.1)), None);
        // NaN and a zero scale find no zone.
        assert_eq!(camera_part_at(&s.model, 100000, &v, (f32::NAN, 200.0)), None);
        let zero = View { scale: 0.0, ..v };
        assert_eq!(camera_part_at(&s.model, 100000, &zero, eye), None);
        // Two cameras on the same point: the lower id wins.
        let first = s.execute("camera", &json!({"eye": [6000.0, 6000.0, 1600.0], "target": [6500.0, 6000.0, 1200.0]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let second = s.execute("camera", &json!({"eye": [6000.0, 6000.0, 1600.0], "target": [6500.0, 6000.0, 1200.0]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let at = v.px(P2(6000.0, 6000.0));
        assert_eq!(camera_part_at(&s.model, 100000, &v, at), Some((first.min(second), CameraPart::Eye)));
        // `camera_at` still finds the eye by the mark and does not move to the target or line.
        let body = (eye.0 - 10.0, eye.1);
        assert_eq!(camera_at(&s.model, 100000, &v, body), Some((id, P2(1000.0, 3000.0))));
        let _ = (CAMERA_NODE_REACH, CAMERA_LINE_REACH);
    }

    /// Hidden cameras and cameras on another level are left out of `camera_part_at`, while `camera_at` still finds the
    /// visible mark's eye.
    #[test]
    fn camera_part_at_skips_hidden_and_other_level_cameras() {
        use crate::geom::P2;
        use crate::render::{CameraPart, View, camera_at, camera_part_at};
        use serde_json::json;
        let mut s = house();
        let r = s.execute("camera", &json!({"eye": [1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]})).unwrap();
        let id = r["id"].as_u64().unwrap();
        let v = View { scale: 0.1, cx: 0.0, cy: 0.0, width: 1000, height: 1000, angle: 0.0 };
        let eye = v.px(P2(1000.0, 3000.0));
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), Some((id, CameraPart::Eye)));
        assert_eq!(camera_at(&s.model, 100000, &v, (eye.0 - 10.0, eye.1)), Some((id, P2(1000.0, 3000.0))));
        // Raised to Level 2: gone from Level 1's plan.
        s.execute("camera", &json!({"view": id, "eye": [1000.0, 3000.0, 4000.0]})).unwrap();
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), None);
        s.execute("graphics", &json!({"view": 100000, "hide": ["cameras"]})).unwrap();
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), None);
        // Back on Level 1, hidden by category: still out of the drag zones.
        s.execute("camera", &json!({"view": id, "eye": [1000.0, 3000.0, 1600.0]})).unwrap();
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), None);
        s.execute("graphics", &json!({"view": 100000, "show": ["cameras"]})).unwrap();
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), Some((id, CameraPart::Eye)));
        s.execute("graphics", &json!({"view": 100000, "hide_elements": [id]})).unwrap();
        assert_eq!(camera_part_at(&s.model, 100000, &v, eye), None);
    }

    #[test]
    fn a_perspective_picture_shows_and_picks_what_it_sees_and_cuts_away_what_is_behind_the_eye() {
        let s = house();
        let scene = Scene::new(&s.model);
        let cam = scene.fit_from(Camera { lens: Some(LENS), ..scene.fit(AZIMUTH, ELEVATION, 400, 300) }, &Look::default());
        let img = scene.render(&cam, &[]);
        // The wall along the south, at its middle, picks as a wall.
        let (x, y) = at(&cam, [4000.0, 0.0, 1500.0]);
        let wall = img.pick(x, y).and_then(|id| s.model.elements.get(id)).map(|e| e.category());
        assert_eq!(wall, Some("wall"));
        // The eye inside the house, at a person's height: the walls all round fill the picture, and the ones behind it
        // and those it stands across are drawn as far as they are in front of it.
        let inside = Camera { target: [4000.0, 3000.0, 1600.0], elevation: 0.0, scale: 400.0 * 20.0 / FILM / 1000.0, ..cam };
        assert!(inside.eye().is_some_and(|e| (0.0..8000.0).contains(&e[0]) && (0.0..6000.0).contains(&e[1])));
        let img = scene.render(&inside, &[]);
        let shown = (0..300).flat_map(|y| (0..400).map(move |x| (x, y))).filter(|&(x, y)| img.pick(f64::from(x), f64::from(y)).is_some());
        assert!(shown.count() > 400 * 300 / 2, "the walls are round the eye");
        // The floor runs on under the eye and behind it: what is in front of it is drawn at the picture's foot.
        let foot = img.pick(200.5, 299.5).and_then(|id| s.model.elements.get(id)).map(|e| e.category());
        assert_eq!(foot, Some("floor"));
    }

    #[test]
    fn the_picture_saves_as_png() {
        let s = house();
        let (_, img) = view(&s);
        let pm = tiny_skia::Pixmap::decode_png(&img.png().unwrap()).unwrap();
        assert_eq!((pm.width(), pm.height()), (400, 300));
    }

    /// The house drawn in `style`, from the default view, through the default 3D view's look.
    fn styled(s: &mut Session, style: &str) -> (Camera, Image) {
        s.execute("visual_style", &serde_json::json!({"style": style})).unwrap();
        let scene = Scene::new(&s.model);
        let cam = scene.fit(AZIMUTH, ELEVATION, 400, 300);
        let img = scene.render_in(&cam, &[], &Look::of_3d(&s.model));
        (cam, img)
    }

    /// The pixels of `img` that are lines or shading: not paper.
    fn inked(img: &Image) -> usize {
        img.rgba.chunks(4).filter(|c| c[..3] != [255, 255, 255]).count()
    }

    /// Whether a line passes within a pixel of `p`.
    fn near_a_line(cam: &Camera, img: &Image, p: P3) -> bool {
        let (x, y) = at(cam, p);
        (-1..=1).any(|dy| (-1..=1).any(|dx| img.color(x + f64::from(dx), y + f64::from(dy)) != PAPER))
    }

    /// The edges by the whole computation: a map from each side to the triangles on it.
    fn edges_by_a_map(scene: &Scene) -> Vec<(usize, [P3; 2])> {
        let corner = |t: &Tri, k: usize| t.p[k % 3];
        let q = |p: P3| p.map(|x| (x * 1e3).round() as i64);
        type Corner = [i64; 3];
        let mut on: HashMap<(Corner, Corner), Vec<(usize, usize)>> = HashMap::new();
        for (i, t) in scene.tris.iter().enumerate() {
            for k in 0..3 {
                let (qa, qb) = (q(corner(&t, k)), q(corner(&t, k + 1)));
                if qa != qb {
                    on.entry((qa.min(qb), qa.max(qb))).or_default().push((i, k));
                }
            }
        }
        let plane = |i: usize| scene.planes.get(i).copied();
        let mut edges: Vec<(usize, [P3; 2])> = on
            .into_values()
            .filter(|on| !matches!(on.as_slice(), [(x, _), (y, _)] if plane(*x) == plane(*y)))
            .map(|on| {
                (
                    on[0].0,
                    [
                        corner(&scene.tris.get(on[0].0).unwrap_or_default(), on[0].1),
                        corner(&scene.tris.get(on[0].0).unwrap_or_default(), on[0].1 + 1),
                    ],
                )
            })
            .collect();
        edges.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap()));
        edges
    }

    #[test]
    fn a_turned_curtain_patterns_parts_show_no_edge_across_their_faces() {
        let mut s = Session::new();
        let curtain = serde_json::json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "angle": 30});
        s.execute("type", &serde_json::json!({"category": "wall", "name": "CW", "curtain": curtain})).unwrap();
        let made = s.execute("wall", &serde_json::json!({"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000})).unwrap();
        let id = made["ids"][0].as_u64().unwrap();
        let l = crate::curtain::layout(&s.model, s.model.wall(id).unwrap());
        // Each piece's edges: round its front, round its back, and along its sides, one for each corner of its face.
        let most: usize = l
            .parts
            .iter()
            .filter_map(|p| l.shapes[p.shape as usize].face.as_ref())
            .map(|f| 3 * geom::corners(&f.iter().map(|c| P2(c[0], c[1])).collect::<Vec<_>>()).len())
            .sum();
        assert!(most > 0);
        let scene = Scene::new(&s.model);
        let edges = scene.edges().iter().filter(|(i, _)| scene.tris.get(*i).is_some_and(|t| t.owner == id)).count();
        assert!(edges <= most, "{edges} edges, where its pieces have {most}: a face's triangles show");
    }

    #[test]
    fn the_edges_found_are_those_of_a_map_from_each_side_to_its_triangles() {
        let mut highrise = Session::new();
        highrise.execute("highrise", &serde_json::json!({})).unwrap();
        for (name, s) in [("house", house()), ("highrise", highrise)] {
            let scene = Scene::new(&s.model);
            let by_map = edges_by_a_map(&scene);
            assert!(by_map.len() > 100, "{name}: {} edges", by_map.len());
            assert_eq!(scene.edges(), by_map.as_slice(), "{name}");
        }
    }

    #[test]
    fn edges_asked_for_a_view_already_gone_are_not_kept_and_the_next_to_ask_finds_them() {
        let scene = Scene::new(&house().model);
        assert!(scene.edges_cancellable(&|| true).is_none());
        // Cancelled only after the sides are gathered: still nothing kept.
        let asked = std::cell::Cell::new(0);
        let later = || {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        assert!(scene.edges_cancellable(&later).is_none());
        assert_eq!(scene.edges_cancellable(&|| false).unwrap(), edges_by_a_map(&scene).as_slice());
    }

    #[test]
    fn hidden_line_draws_faces_as_paper_with_their_edges_and_wireframe_every_edge_through_them() {
        let mut s = house();
        let (cam, shaded) = view(&s);
        let south = at(&cam, [5000.0, -100.0, 1500.0]);
        assert_ne!(shaded.color(south.0, south.1), PAPER, "shaded: a lit face");
        // Hidden line: paper faces, and their edges dark, as a section's picture has them.
        let (_, hidden) = styled(&mut s, "hidden_line");
        assert_eq!(hidden.color(south.0, south.1), PAPER);
        assert!(inked(&hidden) > 300 && inked(&hidden) < inked(&shaded) / 4, "{} of {}", inked(&hidden), inked(&shaded));
        let (x, y) = at(&cam, [5000.0, -100.0, 3000.0]);
        assert_ne!(hidden.color(x, y), PAPER, "the south wall's top edge");
        // The outer corner of the north west walls stands at the back, behind the walls: wireframe draws it through them.
        let hidden_edge = [-100.0, 6100.0, 1500.0];
        let (_, wire) = styled(&mut s, "wireframe");
        assert!(near_a_line(&cam, &wire, hidden_edge), "wireframe shows every edge");
        let through = wire.rgba.chunks(4).zip(hidden.rgba.chunks(4)).filter(|(w, h)| w[..3] != [255; 3] && h[..3] == [255; 3]).count();
        assert!(through > 50, "lines hidden line keeps hidden: {through}");
        // Faces stay paper; picking an edge finds its wall, a face nothing.
        assert_eq!(wire.color(south.0, south.1), PAPER);
        assert!(inked(&wire) > 300 && inked(&wire) < inked(&hidden) * 2, "{}", inked(&wire));
        assert_eq!(wire.pick(south.0, south.1), None, "a face isn't there to pick");
        assert_eq!(wire.pick(x, y), Some(100002), "the top edge of the south wall");
        // Back to shaded, the picture is as it was.
        let (_, again) = styled(&mut s, "shaded");
        assert_eq!(again.rgba, shaded.rgba);
    }

    #[test]
    fn wireframe_keeps_what_the_view_hides_hidden_and_takes_a_tint_and_an_edge_colour() {
        let mut s = house();
        let (cam, all) = styled(&mut s, "wireframe");
        s.script(r#"graphics {"view": "{3D}", "hide": ["door"]}"#).unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        let plain = scene.render_in(&cam, &[], &look);
        assert!(inked(&plain) < inked(&all), "the door's edges are gone: {} of {}", inked(&plain), inked(&all));
        let tinted = scene.render_in(&cam, &[(100002, Rgb(255, 0, 0))], &look);
        let (x, y) = at(&cam, [5000.0, -100.0, 3000.0]);
        assert_eq!(tinted.color(x, y), Rgb(255, 0, 0), "a selected wall's edges in the selection's colour");
        let colours = plain.rgba.chunks(4).filter(|c| c[..3] != [255, 255, 255]).map(|c| (c[0], c[1], c[2])).collect::<BTreeSet<_>>();
        assert_eq!(colours, BTreeSet::from([(EDGE.0, EDGE.1, EDGE.2)]), "lines in the edge colour, nothing else");
    }

    #[test]
    fn a_section_cuts_a_tube_in_its_ring_an_oblique_one_in_an_ellipse_and_leaves_other_meshes_whole() {
        use crate::runs::Geom;
        // A pipe 200 across along east at 500 up, from x = 0 to 4000, and a section 2000 along it, level and then at 45°.
        let g = Geom { a: [0.0, 0.0, 500.0], b: [4000.0, 0.0, 500.0], width: 200.0, depth: 200.0, round: true, bent: None };
        let (tris, caps) = g.tube();
        let tube = |cut| Solid::Mesh {
            owner: 1,
            color: EDGE,
            tex: 0,
            tris: tris.clone(),
            caps,
            round: true,
            shared: false,
            cut,
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        };
        let extent = |rings: &[Vec<P2>]| {
            let pts: Vec<P2> = rings.iter().flatten().copied().collect();
            let (lo, hi) = pts.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
                (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
            });
            (hi.0 - lo.0, hi.1 - lo.1, lo.0, lo.1)
        };
        let square = tube(true).cuts(P2(2000.0, -1000.0), P2(0.0, 1.0), 2000.0);
        assert_eq!(square.len(), 1);
        let (w, h, x0, z0) = extent(&square);
        assert!(
            (w - 200.0).abs() < 1e-6 && (h - 200.0).abs() < 1e-6 && (x0 - 900.0).abs() < 1e-6 && (z0 - 400.0).abs() < 1e-6,
            "{w} {h} {x0} {z0}"
        );
        // A regular 24-gon in a circle of radius 100: its area, and counter-clockwise.
        let area = 12.0 * 100.0 * 100.0 * (std::f64::consts::TAU / 24.0).sin();
        assert!((geom::area(&square[0]) - area).abs() < 1e-6 * area, "{}", geom::area(&square[0]));
        // Slanting, its ring is longer along the line by 1 / sin 45°, as high as before.
        let slanted = tube(true).cuts(P2(1000.0, -1000.0), P2(1.0, 1.0).unit(), 3000.0);
        let (w, h, ..) = extent(&slanted);
        assert!((w - 200.0 * 2f64.sqrt()).abs() < 1e-6 && (h - 200.0).abs() < 1e-6, "{w} {h}");
        // Past the section's end it is clipped; clear of the pipe, or not allowed to be cut, it leaves nothing.
        let (w, ..) = extent(&tube(true).cuts(P2(2000.0, -1000.0), P2(0.0, 1.0), 1050.0));
        assert!((w - 150.0).abs() < 1e-6, "{w}");
        // A line that starts inside the pipe cuts what is past its start only.
        let (w, _, x0, _) = extent(&tube(true).cuts(P2(2000.0, -50.0), P2(0.0, 1.0), 2000.0));
        assert!((w - 150.0).abs() < 1e-6 && x0.abs() < 1e-6, "{w} {x0}");
        assert!(tube(true).cuts(P2(2000.0, -1000.0), P2(0.0, 1.0), 500.0).is_empty());
        assert!(tube(true).cuts(P2(5000.0, -1000.0), P2(0.0, 1.0), 2000.0).is_empty());
        assert!(tube(false).cuts(P2(2000.0, -1000.0), P2(0.0, 1.0), 2000.0).is_empty());
        // A plane that lies in a face of a convex mesh (vertices exactly in it, no edge crossing it) gives that face.
        let corner = |x: f64, y: f64, z: f64| [x, y, z];
        let (a, b, c, d) = (corner(0.0, -100.0, 0.0), corner(200.0, -100.0, 0.0), corner(200.0, 100.0, 0.0), corner(0.0, 100.0, 0.0));
        let (e, f, g, h) =
            (corner(0.0, -100.0, 200.0), corner(200.0, -100.0, 200.0), corner(200.0, 100.0, 200.0), corner(0.0, 100.0, 200.0));
        let tris = vec![
            [a, c, b],
            [a, d, c],
            [e, f, g],
            [e, g, h],
            [a, b, f],
            [a, f, e],
            [b, c, g],
            [b, g, f],
            [c, d, h],
            [c, h, g],
            [d, a, e],
            [d, e, h],
        ];
        let cube = Solid::Mesh {
            owner: 1,
            color: EDGE,
            tex: 0,
            tris,
            caps: 0,
            round: false,
            shared: false,
            cut: true,
            vis: 0,
            part: 0,
            flat_top: false,
            details: None,
        };
        let (w, h, ..) = extent(&cube.cuts(P2(0.0, 100.0), P2(1.0, 0.0), 1000.0));
        assert!((w - 200.0).abs() < 1e-6 && (h - 200.0).abs() < 1e-6, "{w} {h}");
        // A section along the pipe cuts it lengthwise: a strip as long as the pipe is and as high as it is round.
        let along = tube(true).cuts(P2(0.0, 0.0), P2(1.0, 0.0), 4000.0);
        let (w, h, ..) = extent(&along);
        assert!((w - 4000.0).abs() < 1e-6 && (h - 200.0).abs() < 1e-6, "{w} {h}");
    }

    #[test]
    fn a_lofted_mass_is_a_closed_skin_of_triangles_turned_out_that_encloses_its_exact_volume() {
        use serde_json::json;
        let mut s = crate::engine::Session::new();
        s.execute("level", &json!({"elevation": 6000, "name": "Level 3"})).unwrap();
        let (base, crown) =
            (json!([[0, 0], [10000, 0], [10000, 6000], [0, 6000]]), json!([[2000, 2000], [8000, 2000], [8000, 4000], [2000, 4000]]));
        let r = s.execute("mass", &json!({"boundary": base, "height": 6000, "top": crown})).unwrap();
        let id = r["id"].as_u64().unwrap_or_default();
        let mut tris = Vec::new();
        let solids = solids(&s.model);
        assert!(solids.iter().filter(|x| x.owner() == id).all(|x| matches!(x, Solid::Mesh { .. })));
        solids.iter().filter(|x| x.owner() == id).for_each(|x| x.tris(&mut tris));
        // Turned out, the sum of the tetrahedra to the origin is the volume: 6 m x (60 + 4 x 32 + 12) / 6 m².
        let volume: f64 = tris.iter().map(|t| dot(t.p[0], cross(t.p[1], t.p[2])) / 6.0).sum();
        assert!((volume - 200e9).abs() < 1.0, "{volume}");
        // Closed: each edge is walked once one way and once the other.
        let key = |p: P3| p.map(|x| (x * 1e3).round() as i64);
        let mut walked: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
        for t in &tris {
            for k in 0..3 {
                *walked.entry((key(t.p[k]), key(t.p[(k + 1) % 3]))).or_default() += 1;
            }
        }
        assert!(walked.iter().all(|((a, b), n)| *n == 1 && walked.get(&(*b, *a)) == Some(&1)), "an open or doubled edge");
        // Over its middle it stands 6 m; over a corner of its footprint, past the top outline, it is lower.
        assert_eq!(tops_at(&s.model, P2(5000.0, 3000.0)).get(&id), Some(&6000.0));
        let corner = tops_at(&s.model, P2(500.0, 500.0)).get(&id).copied().unwrap_or(f64::MAX);
        assert!(corner > 0.0 && corner < 6000.0, "{corner}");
        // A flat-sided loft is twelve triangles: two to each of four sides, and two to each cap.
        assert_eq!(tris.len(), 12);
    }

    #[test]
    fn a_twisted_loft_is_cut_into_strips_that_keep_its_volume_within_two_percent() {
        use serde_json::json;
        let mut s = crate::engine::Session::new();
        // 4 x 4 m at the base, turned 45° over 3 m: the exact volume is 3 m x (16 + 4 x 13.657 + 16) / 6 = 43.31 m³.
        let top = json!([[2000.0, -828.427], [4828.427, 2000.0], [2000.0, 4828.427], [-828.427, 2000.0]]);
        let r = s.execute("mass", &json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "height": 3000, "top": top})).unwrap();
        let id = r["id"].as_u64().unwrap_or_default();
        let mut tris = Vec::new();
        solids(&s.model).iter().filter(|x| x.owner() == id).for_each(|x| x.tris(&mut tris));
        let volume: f64 = tris.iter().map(|t| dot(t.p[0], cross(t.p[1], t.p[2])) / 6.0).sum();
        let exact = r["volume_m3"].as_f64().unwrap_or_default() * 1e9;
        assert!((exact - 43.31e9).abs() < 0.01e9, "{exact}");
        assert!(volume < exact && volume > exact * 0.98, "{volume} of {exact}");
        assert!(tris.len() > 12 * 4, "its sides are strips: {}", tris.len());
    }

    /// The house's default 3D view with its Graphic Display Options set to `options`, 800 x 600, and its levels hidden so
    /// their lines draw over nothing; in perspective with `lens`.
    fn displayed(s: &mut Session, options: serde_json::Value, lens: Option<f64>) -> (Camera, Image) {
        s.execute("graphic_display_options", &options).unwrap();
        s.execute("graphics", &serde_json::json!({"view": "{3D}", "hide": ["levels"]})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 800, 600, &look);
        let cam = if lens.is_some() { scene.fit_from(Camera { lens, ..cam }, &look) } else { cam };
        (cam, scene.render_in(&cam, &[], &look))
    }

    /// How many of `img`'s pixels are drawn in the edge colour.
    fn edged(img: &Image) -> usize {
        img.rgba.chunks(4).filter(|c| c[..3] == [EDGE.0, EDGE.1, EDGE.2]).count()
    }

    #[test]
    fn ambient_shadows_darken_where_the_floor_meets_a_wall_and_leave_flat_faces_and_outer_edges_as_they_were() {
        for lens in [None, Some(LENS)] {
            let mut s = house();
            let (cam, plain) = displayed(&mut s, serde_json::json!({}), lens);
            let (_, shadowed) = displayed(&mut s, serde_json::json!({"ambient_shadows": true}), lens);
            let colour = |img: &Image, p: P3| {
                let (x, y) = at(&cam, p);
                img.color(x, y)
            };
            let darker = |p: P3| {
                let (a, b) = (colour(&plain, p), colour(&shadowed, p));
                [(a.0, b.0), (a.1, b.1), (a.2, b.2)].iter().map(|(a, b)| i32::from(*a) - i32::from(*b)).min().unwrap_or(0)
            };
            // Inside, the floor along the foot of the north wall (5) and the wall over it (seen over the south one), a few
            // pixels off the edge where they meet: in the corner they make.
            for (p, owner) in [([3000.0, 5840.0, 0.0], 100008), ([3000.0, 5900.0, 60.0], 100004)] {
                let (x, y) = at(&cam, p);
                assert_eq!(plain.pick(x, y), Some(owner), "{p:?}, {lens:?}");
                assert!(darker(p) >= 12, "{p:?}, {lens:?}: {}", darker(p));
            }
            // The middle of the floor, the south wall's outer face, and that face just under its top edge, which stands out.
            for p in [[2000.0, 4000.0, 0.0], [5000.0, -100.0, 1500.0], [5000.0, -100.0, 2950.0]] {
                assert_eq!(colour(&plain, p), colour(&shadowed, p), "{p:?}, {lens:?}");
            }
            // Turned off again, the picture is as it was.
            let (_, again) = displayed(&mut s, serde_json::json!({"ambient_shadows": false}), lens);
            assert_eq!(again.rgba, plain.rgba);
        }
    }

    #[test]
    fn edges_turned_off_leave_out_only_the_lines_and_a_silhouette_outlines_what_stands_against_what_is_behind_as_wide_as_set() {
        let mut s = house();
        let (cam, plain) = displayed(&mut s, serde_json::json!({}), None);
        assert!(edged(&plain) > 500, "{}", edged(&plain));
        let (_, bare) = displayed(&mut s, serde_json::json!({"edges": false}), None);
        assert_eq!(edged(&bare), 0, "no edges");
        // What changed was an edge, or one seen through the window's glass (100007), which is blended over it.
        let w = plain.width as usize;
        let changed: Vec<usize> =
            (0..plain.hit.len()).filter(|k| plain.rgba.get(4 * k..4 * k + 3) != bare.rgba.get(4 * k..4 * k + 3)).collect();
        let at_k = |k: usize| ((k % w) as f64, (k / w) as f64);
        let other: Vec<(Rgb, Option<Id>)> = changed
            .iter()
            .map(|&k| (plain.color(at_k(k).0, at_k(k).1), plain.pick(at_k(k).0, at_k(k).1)))
            .filter(|(c, id)| *c != EDGE && *id != Some(100007))
            .collect();
        assert!(
            changed.len() > 500 && other.is_empty(),
            "{} changed, of them not edges: {:?}",
            changed.len(),
            &other[..other.len().min(8)]
        );
        // Hidden Line draws its edges whatever the view says.
        s.execute("visual_style", &serde_json::json!({"style": "hidden_line"})).unwrap();
        let (_, hidden) = displayed(&mut s, serde_json::json!({}), None);
        assert!(edged(&hidden) > 500);
        s.execute("visual_style", &serde_json::json!({"style": "shaded"})).unwrap();
        // The south west corner, the house's left end, stands against nothing: across it, as many outline pixels as the width.
        let (x, y) = at(&cam, [-100.0, -100.0, 1500.0]);
        let across = |img: &Image| (-12..=12).filter(|dx| img.color(x + f64::from(*dx), y) == EDGE).count();
        let mut counts = Vec::new();
        for width in [1, 3, 6] {
            let (_, outlined) = displayed(&mut s, serde_json::json!({"silhouette": width}), None);
            assert_eq!(across(&outlined), width as usize, "{width} px");
            counts.push(edged(&outlined));
        }
        assert!(counts[0] > 300 && counts[1] > 2 * counts[0] && counts[2] > counts[1] + counts[0], "{counts:?}");
        // The south wall's face is no outline: the faces of one thing meet with no gap between them.
        let (fx, fy) = at(&cam, [5000.0, -100.0, 1500.0]);
        let (_, outlined) = displayed(&mut s, serde_json::json!({"silhouette": 6}), None);
        assert_ne!(outlined.color(fx, fy), EDGE);
        // The edges back on, and the silhouette drawn over them.
        let (_, both) = displayed(&mut s, serde_json::json!({"edges": true}), None);
        assert!(edged(&both) > edged(&outlined), "{} {}", edged(&both), edged(&outlined));
    }

    #[test]
    fn graphic_display_options_are_set_read_kept_in_the_file_undone_and_refused_when_wrong() {
        use serde_json::json;
        let mut s = house();
        let none = json!({"view": null, "edges": true, "silhouette": 0, "ambient_shadows": false, "eye_dome": true});
        assert_eq!(s.execute("graphic_display_options", &json!({})).unwrap(), none);
        assert!(s.model.default_3d().is_none(), "reading makes no view");
        let r = s.execute("graphic_display_options", &json!({"silhouette": 3, "ambient_shadows": true})).unwrap();
        let v = s.model.default_3d().unwrap();
        assert_eq!(r, json!({"view": v, "edges": true, "silhouette": 3, "ambient_shadows": true, "eye_dome": true}));
        // What is left out stays; by GD, as Revit's shortcut, and by the view's name.
        let r = s.execute("GD", &json!({"view": "{3D}", "edges": false})).unwrap();
        assert_eq!(r, json!({"view": v, "edges": false, "silhouette": 3, "ambient_shadows": true, "eye_dome": true}));
        let shown = Look::of_3d(&s.model).display();
        assert_eq!(shown, DisplayOptions { edges: false, silhouette: 3, ambient_shadows: true, eye_dome: true, ..Default::default() });
        // Kept in the file, and read back.
        let (m, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(Look::of_3d(&m).display(), shown);
        // Refused: what no outline is, what isn't on or off, a view that isn't 3D. Nothing changes.
        for p in [
            json!({"silhouette": 11}),
            json!({"silhouette": -1}),
            json!({"silhouette": 2.5}),
            json!({"silhouette": "wide"}),
            json!({"silhouette": 1e300}),
            json!({"edges": "no"}),
            json!({"ambient_shadows": 1}),
            json!({"view": "Level 1", "edges": true}),
        ] {
            assert!(s.execute("graphic_display_options", &p).is_err(), "{p}");
            assert_eq!(Look::of_3d(&s.model).display(), shown, "{p}");
        }
        // A file that says a wider one is refused as the model's check says.
        let mut file: serde_json::Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        let text = file.to_string().replace("\"silhouette\":3", "\"silhouette\":40");
        assert_ne!(text, file.to_string());
        file = serde_json::from_str(&text).unwrap();
        let (wide, _) = Model::read(&file.to_string()).unwrap();
        assert!(wide.check().unwrap_err().contains("silhouette 40 px wide"));
        // Undone, a step at a time.
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(
            Look::of_3d(&s.model).display(),
            DisplayOptions { edges: true, silhouette: 3, ambient_shadows: true, eye_dome: true, ..Default::default() }
        );
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(Look::of_3d(&s.model).display(), DisplayOptions::default());
    }

    /// A scene's triangles made on many threads are, to the bit, those one thread makes: the same triangles in the same order,
    /// planes numbered alike, the same faces, normals (shared alike), textures, copies and spans.
    #[test]
    fn a_scene_made_on_many_threads_is_the_one_made_on_one() {
        let mut tower = Session::new();
        tower.execute("tower", &serde_json::json!({"storeys": 2, "plate": "small"})).unwrap();
        // Walls of layers, painted, curved and of curtains: more than a thread's run of elements.
        let mut painted = brick_house();
        for i in 0..150 {
            let (x, y) = (f64::from(i % 15) * 3000.0, 10_000.0 + f64::from(i / 15) * 3000.0);
            let made = match i % 5 {
                0 => painted.execute("wall", &serde_json::json!({"points": [[x, y], [x + 2000.0, y + 1000.0]], "arc": 60})),
                1 => {
                    painted.execute("wall", &serde_json::json!({"points": [[x, y], [x + 2500.0, y]], "type": crate::curtain::CURTAIN_WALL}))
                }
                _ => painted.execute("wall", &serde_json::json!({"points": [[x, y], [x, y + 2500.0]], "type": "Brick wall"})),
            };
            let id = made.unwrap()["ids"][0].as_u64().unwrap();
            painted.execute("paint", &serde_json::json!({"ids": [id], "face": "exterior", "material": "Timber"})).unwrap();
        }
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        for (what, s) in [("tower", &tower), ("painted", &painted)] {
            let one =
                Scene::new_among_on(&s.model, None, &|| false, s.model.default_3d(), (None, Plants::Simple, Finer::new()), None).unwrap();
            let many =
                Scene::new_among_on(&s.model, None, &|| false, s.model.default_3d(), (None, Plants::Simple, Finer::new()), Some(&pool))
                    .unwrap();
            assert!(one.tris.len() > 1000, "{what}: {} triangles", one.tris.len());
            assert!(one.tris == many.tris, "{what}: triangles");
            assert_eq!(one.planes, many.planes, "{what}: planes");
            assert!(one.faces == many.faces, "{what}: faces");
            assert!(one.smooth == many.smooth, "{what}: smooth normals");
            let shared = |x: &Scene| x.smooth.iter().flatten().map(|n| Arc::as_ptr(n) as usize).collect::<BTreeSet<_>>().len();
            assert_eq!(shared(&one), shared(&many), "{what}: normals held once");
            assert_eq!(one.spans, many.spans, "{what}: spans");
            assert_eq!(one.placements, many.placements, "{what}: copies");
            assert_eq!(one.shapes, many.shapes, "{what}: shapes");
            assert_eq!(one.shape_keys, many.shape_keys, "{what}: what each shape is");
            let skins = |x: &Scene| x.skins.iter().map(Option::is_some).collect::<Vec<_>>();
            assert_eq!(skins(&one), skins(&many), "{what}: textures");
            assert_eq!(one.table.next, many.table.next, "{what}: planes numbered");
            assert!(
                Scene::new_among_on(&s.model, None, &|| true, s.model.default_3d(), (None, Plants::Simple, Finer::new()), Some(&pool))
                    .is_none(),
                "{what}: abandoned"
            );
        }
    }
}

mod projected_edges;
mod projected_lines;
pub(crate) mod view_lines;
pub(crate) use projected_edges::TraceError;

#[cfg(test)]
mod buildable_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_may_be_built_is_a_see_through_volume_only_where_a_view_shows_it() {
        let mut s = crate::engine::Session::new();
        s.execute("wall", &json!({"points": [[4000, 6000], [9000, 6000]]})).unwrap();
        let bare = Scene::new(&s.model).fit_in(30.0, 30.0, 400, 300, &Look::of_3d(&s.model));
        let plot = json!({"points": [[0, 0], [20000, 0], [20000, 30000], [0, 30000]], "setbacks": {"side": 3000}, "max_height": 9000});
        let id = s.execute("property_line", &plot).unwrap()["id"].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        assert_eq!(scene.fit_in(30.0, 30.0, 400, 300, &look), bare, "hidden, it moves no camera");
        let picture = |s: &crate::engine::Session| {
            let look = Look::of_3d(&s.model);
            let scene = Scene::new(&s.model);
            scene.render_in(&scene.fit_in(30.0, 30.0, 400, 300, &look), &[], &look).shows()
        };
        assert!(!picture(&s).contains(&id));
        s.execute("graphics", &json!({"view": "{3D}", "buildable": true})).unwrap();
        assert!(picture(&s).contains(&id));
        let own: Vec<Tri> = scene.tris_list().into_iter().filter(|t| t.owner == id).collect();
        let top = own.iter().flat_map(|t| t.p).fold(f64::MIN, |z, p| z.max(p[2]));
        assert!(own.len() >= 12 && top == 9000.0 && own.iter().all(|t| t.part == crate::site::limits::VOLUME_PART));
        // No height limit, no volume.
        s.execute("modify", &json!({"id": id, "max_height": null})).unwrap();
        assert!(!picture(&s).contains(&id));
    }
}
