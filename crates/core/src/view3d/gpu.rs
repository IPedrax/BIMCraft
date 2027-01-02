//! What a graphics card needs to draw the 3D view, and what picking needs when there is no picture to read: the scene's triangles
//! as vertices relative to the middle of what is drawn (millimetres far from the origin would overflow f32's resolution, so the
//! shader never sees them), and a bounding volume hierarchy to pick through. No graphics API is in here, so the core stays free
//! of one; the desktop's `gpu.rs` draws it. What a machine can't hold is refused with a reason, and
//! the CPU picture is drawn instead. A section box is not built in: the mesh holds all it would hold without one, and a card cuts
//! each pixel to the box, so moving a face builds nothing. Surfaces seen through come after the opaque ones (from [`Mesh::clear_from`]), as the
//! processor draws them in a pass of their own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use super::{
    BoxStyle, Boxed, Camera, Caps, DATUM, EDGE, LevelMarks, NEAR, P3, Scene, Surface, add, box_marks, box_style, cross, dot, level_marks,
    levels_in, mul, on_level, sub, surface_of, unit, weighed,
};
use crate::component_geometry::ComponentInstance;
use crate::geom::{self, P2};
use crate::graphics::{Look, VisualStyle};
use crate::model::Id;
use crate::render::Rgb;

mod patch;
#[cfg(test)]
mod patch_tests;
pub use patch::Patched;

/// One vertex: 52 bytes of 32-bit words here, 44 on the card, which takes the normals as 16-bit fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// From [`Mesh::origin`], in mm.
    pub position: [f32; 3],
    /// Unit, the curve's where the surface is one, else the face's.
    pub normal: [f32; 3],
    /// Unit, the triangle's own, turned out as its corners wind: a texture lies across it.
    pub face: [f32; 3],
    /// The colour the view shades it in: red, green and blue in the low three bytes.
    pub color: u32,
    /// One more than the place of its element in [`Mesh::owners`].
    pub owner: u32,
    /// One more than its plane's number: where it changes between pixels, an edge is drawn.
    pub plane: u32,
    /// Its texture's place in [`Mesh::skins`], or 0 for none; with [`LAID`], the place in [`Mesh::lays`] of how it is laid.
    pub tex: u32,
}

/// Set in a vertex's texture ([`Vertex::tex`]) where its surface is curved: the rest is its place in [`Mesh::lays`].
pub const LAID: u32 = 1 << 30;

/// How a picture is rolled round a curved surface, as a card reads it ([`super::lay::Lay`]): the texture's place in
/// [`Mesh::skins`], what it is rolled round (0 a plane, 1 a cylinder or a cone, 2 a sphere), where it is measured from (from
/// [`Mesh::origin`]; of a shape placed many times, in the shape's axes), its axes, its radius and how much longer its slope is
/// than its axis, and what then turns and moves the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay {
    pub skin: u32,
    pub roll: u32,
    pub origin: [f32; 3],
    pub axes: [[f32; 3]; 3],
    pub radius: f32,
    pub along: f32,
    pub turn: [[f32; 2]; 2],
    pub shift: [f32; 2],
    /// How many times as big as the material makes it, which says how fine a level of it a pixel looks up in.
    pub scale: f32,
}

impl Lay {
    /// `lay` of a picture in `skin`, from `origin`.
    fn of(lay: &super::lay::Lay, skin: u32, origin: P3) -> Lay {
        use super::lay::Roll;
        let f = |v: P3| v.map(|x| x as f32);
        // Measured from nearby, so that a card's f32 holds where a point of it is: moved along the axes the picture runs
        // straight along, and the picture moved back by as much.
        let off = sub(origin, lay.origin);
        let [x, y, z] = lay.axes.map(|a| dot(off, a));
        let ([a, b], from) = match lay.roll {
            Roll::Plane => ([x, y], add(lay.origin, add(mul(lay.axes[0], x), mul(lay.axes[1], y)))),
            Roll::Round { along, .. } => ([0.0, z * along], add(lay.origin, mul(lay.axes[2], z))),
            Roll::Sphere { .. } => ([0.0; 2], lay.origin),
        };
        let shift: [f64; 2] = std::array::from_fn(|i| lay.shift[i] + a * lay.turn[i][0] + b * lay.turn[i][1]);
        let (roll, radius, along) = match lay.roll {
            Roll::Plane => (0, 0.0, 1.0),
            Roll::Round { radius, along } => (1, radius, along),
            Roll::Sphere { radius } => (2, radius, 1.0),
        };
        Lay {
            skin,
            roll,
            origin: f(sub(from, origin)),
            axes: lay.axes.map(f),
            radius: radius as f32,
            along: along as f32,
            turn: lay.turn.map(|r| r.map(|v| v as f32)),
            shift: shift.map(|v| v as f32),
            scale: lay.scale() as f32,
        }
    }

    /// As a card's buffer holds it: six vectors of four, its numbers all floats (a texture's place is under 2^22, which one holds
    /// exactly; a whole number's own bits would be a float so small that a card may take it for 0).
    pub fn words(&self) -> [u32; 24] {
        let [x, y, z] = self.axes;
        let ([a, b], [c, d]) = (self.turn[0], self.turn[1]);
        let o = self.origin;
        let f = f32::to_bits;
        [
            [f(o[0]), f(o[1]), f(o[2]), f(self.roll as f32)],
            [f(x[0]), f(x[1]), f(x[2]), f(self.radius)],
            [f(y[0]), f(y[1]), f(y[2]), f(self.along)],
            [f(z[0]), f(z[1]), f(z[2]), f(self.skin as f32)],
            [f(a), f(b), f(c), f(d)],
            [f(self.shift[0]), f(self.shift[1]), f(self.scale), 0],
        ]
        .as_flattened()
        .try_into()
        .unwrap_or([0; 24])
    }
}

/// A texture as a card looks it up (see [`texture::Sampler::at`](crate::texture::Sampler::at)): the tile's size, turn as
/// `(sin, cos)` and offset, where each level of its mip chain starts in [`Mesh::texels`], and its width and height.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    pub size: [f32; 2],
    pub turn: [f32; 2],
    pub offset: [f32; 2],
    pub levels: Vec<(u32, u32, u32)>,
    /// Millimetres a pixel of the finest level covers.
    texel: f64,
}

/// What a pick finds: the element, and which of its faces (as paint names them; empty where it is on none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: Id,
    pub face: &'static str,
}

/// How the card draws a view through a camera: the picture's axes (unit, in the model), where the target is from
/// [`Mesh::origin`], pixels a mm, and how far from the target the picture reaches in depth, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub back: [f32; 3],
    pub target: [f32; 3],
    pub scale: f32,
    pub depth: f32,
    /// In perspective: the lens's focal length in px, how far the eye is from the target, mm, and the card's depth (larger
    /// nearer, 1 at [`NEAR`] in front of the eye and 0 as far past the target as the mesh reaches) as `a + b / ahead` for a
    /// point `ahead` mm in front of the eye.
    pub perspective: Option<Perspective>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perspective {
    pub focal: f32,
    pub eye: f32,
    pub a: f32,
    pub b: f32,
}

struct Tri {
    p: [P3; 3],
    /// Its element.
    id: Id,
    /// Its place in the scene: of triangles as near, the first there is what a pick finds.
    key: u32,
    /// Its face, by its place in the scene's face names.
    face: u8,
    /// Seen through: the nearest of these in front of what is opaque is what a pixel shows.
    clear: bool,
}

impl Tri {
    fn hit(&self) -> Hit {
        Hit { id: self.id, face: super::FACE_NAMES.get(usize::from(self.face)).copied().unwrap_or("") }
    }
}

/// A copy of one of [`Mesh::shapes`], as the card places it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Where its shape's origin is, from [`Mesh::origin`], mm.
    pub at: [f32; 3],
    /// Where its shape's x, y and z axes go, each square to the others: turned, and for a run's tube stretched. A normal
    /// goes along each by its share over the axis's length squared, which keeps it square to a stretched surface.
    pub axes: [[f32; 3]; 3],
    /// One more than the place of its element in [`Mesh::owners`]; and of its element as the part seen through (with how
    /// see-through), 0 where none is.
    pub owner: u32,
    pub clear_owner: u32,
    /// Where its first triangle's plane number is in [`Mesh::instance_planes`].
    pub planes: u32,
}

/// A shape the card holds once: its vertices in [`Mesh::shape_vertices`] (in its family's axes, each vertex's owner and plane
/// 0, as each copy has its own), those that are opaque first and from `clear_from` those seen through, and its copies in
/// [`Mesh::instances`].
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub vertices: std::ops::Range<usize>,
    pub clear_from: usize,
    pub instances: std::ops::Range<usize>,
}

/// A run of [`Mesh::vertices`] (whole triangles), in the order the card draws them, and a box round it, from [`Mesh::origin`],
/// mm. A view leaves out a run that lies wholly outside it, which can't reach a pixel, and draws the rest in the same order, so
/// the picture stays the same to the pixel. Copies are left out each on its own ([`Mesh::visible`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub range: std::ops::Range<usize>,
    pub lo: P3,
    pub hi: P3,
}

/// What of a mesh a view can see: runs of [`Mesh::vertices`] and of [`Mesh::instances`], in order, each apart from the next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visible {
    pub vertices: Vec<std::ops::Range<usize>>,
    pub instances: Vec<std::ops::Range<usize>>,
}

/// What a frame draws while the view moves, when all it sees is more than it has time for: the nearest of it, and a box for each
/// group or copy left over, drawn from [`Mesh::cube`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nearest {
    pub seen: Visible,
    pub stand_ins: Vec<Instance>,
}

/// The colour a box standing in for what isn't drawn yet is drawn in.
const STAND_IN: u32 = 200 | 200 << 8 | 200 << 16;

/// At most this many triangles to a group, and at most this part of the mesh's width across.
const GROUP_TRIANGLES: usize = 1024;
const GROUP_WIDE: f64 = 1.0 / 16.0;
/// What a view draws of the triangles drawn of their own is one run across a gap of at most this many left out: what is
/// between draws nothing in view, and fewer draws cost less than it does.
const GAP_TRIANGLES: usize = 2048;

/// Cells across the mesh's box, along each axis, that a view judges first: one wholly in view or wholly out settles all in it.
const CELLS: f64 = 12.0;

/// What lies in one cell of the mesh's box: a sphere round all of it, and the groups and copies whose middles are in it.
#[derive(Default)]
struct Cell {
    middle: P3,
    reach: f64,
    groups: Vec<u32>,
    copies: Vec<u32>,
}

/// A cube from 0 to 1 on each axis, as twelve triangles, two to a face.
fn cube() -> Vec<[P3; 3]> {
    let mut tris = Vec::with_capacity(12);
    for axis in 0..3 {
        for side in [0.0, 1.0] {
            let corner = |a: f64, b: f64| {
                let mut p = [0.0; 3];
                p[axis] = side;
                p[(axis + 1) % 3] = a;
                p[(axis + 2) % 3] = b;
                p
            };
            let (p, q, r, t) = (corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0));
            // Each face turned outward, so its normal points away from the middle.
            if side > 0.5 {
                tris.extend([[p, q, r], [p, r, t]]);
            } else {
                tris.extend([[p, r, q], [p, t, r]]);
            }
        }
    }
    tris
}

/// The middle of a box and how far its corners are from it.
fn sphere((lo, hi): (P3, P3)) -> (P3, f64) {
    let half = mul(sub(hi, lo), 0.5);
    (add(lo, half), dot(half, half).sqrt())
}

/// The groups and copies (spheres from the origin) by the cell of the mesh's box (`radius` round the origin) their middles
/// are in, each cell with a sphere round all it holds.
fn cells(groups: &[(P3, f64)], copies: &[(P3, f64)], radius: f64) -> Vec<Cell> {
    let side = (2.0 * radius / CELLS).max(1.0);
    let key = |p: P3| p.map(|v| ((v + radius) / side).floor().clamp(0.0, CELLS) as i64);
    // Each cell's box so far, its groups and its copies.
    type Bin = (Option<(P3, P3)>, Vec<u32>, Vec<u32>);
    let mut by: BTreeMap<[i64; 3], Bin> = BTreeMap::new();
    let mut add_to = |(middle, reach): (P3, f64), k: u32, copy: bool| {
        let cell = by.entry(key(middle)).or_default();
        let (lo, hi) = (middle.map(|v| v - reach), middle.map(|v| v + reach));
        cell.0 =
            Some(cell.0.map_or((lo, hi), |(l, h)| (std::array::from_fn(|i| l[i].min(lo[i])), std::array::from_fn(|i| h[i].max(hi[i])))));
        if copy { cell.2.push(k) } else { cell.1.push(k) }
    };
    groups.iter().enumerate().for_each(|(k, s)| add_to(*s, k as u32, false));
    copies.iter().enumerate().for_each(|(k, s)| add_to(*s, k as u32, true));
    by.into_values()
        .filter_map(|(b, groups, copies)| {
            let (middle, reach) = sphere(b?);
            Some(Cell { middle, reach, groups, copies })
        })
        .collect()
}

/// Runs of triangles in order, each with its box: a run ends where `starts` says a new one starts, and when it holds `most` or
/// would grow wider than `wide` across any axis.
fn grouped(boxes: impl Iterator<Item = (P3, P3)>, starts: impl Fn(usize) -> bool, most: usize, wide: f64) -> Vec<Group> {
    let size = 3;
    let mut groups: Vec<Group> = Vec::new();
    for (k, (lo, hi)) in boxes.enumerate() {
        let item = k * size..(k + 1) * size;
        if let Some(g) = groups.last_mut().filter(|_| !starts(k)) {
            let (l, h): (P3, P3) = (std::array::from_fn(|i| g.lo[i].min(lo[i])), std::array::from_fn(|i| g.hi[i].max(hi[i])));
            if g.range.len() < most * size && (0..3).all(|i| h[i] - l[i] <= wide) {
                *g = Group { range: g.range.start..item.end, lo: l, hi: h };
                continue;
            }
        }
        groups.push(Group { range: item, lo, hi });
    }
    groups
}

/// A copy, as a pick places it: the triangles it finds are those the scene holds, to the last bit.
struct Copy {
    place: ComponentInstance,
    /// Its shape's place in [`Mesh::shapes`], and its first triangle's in the scene.
    shape: usize,
    key: usize,
}

/// A shape, as a pick reads it: its triangles in its family's axes, the face each is on, and a hierarchy over them.
struct Local {
    tris: Vec<[P3; 3]>,
    faces: Vec<&'static str>,
    /// Each triangle's place among a copy's in the scene, and whether it is seen through.
    keys: Vec<usize>,
    clear: Vec<bool>,
    bvh: OnceLock<Bvh>,
}

impl Local {
    fn boxes(&self) -> Vec<(P3, P3)> {
        self.tris.iter().map(|t| bounds(t.iter()).unwrap_or_default()).collect()
    }

    fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| Bvh::over(&self.boxes(), &|| false).unwrap_or_else(Bvh::empty))
    }
}

/// What every copy of a shape must share to be drawn from one: each triangle's colour, texture and face, and its corners'
/// normals where it is curved, in the shape's axes.
struct Template {
    /// How see-through each is: those seen through all alike.
    alpha: Vec<u8>,
    color: Vec<u32>,
    tex: Vec<u32>,
    face: Vec<&'static str>,
    smooth: Vec<Option<[P3; 3]>>,
    /// Which of [`lays`](Self::lays) each is laid by, and those, in the shape's axes: both empty where nothing is.
    laid: Vec<Option<usize>>,
    lays: Vec<super::lay::Lay>,
}

/// An edge a wireframe draws: its ends in the model, the element it is of (numbered as a vertex's owner is), and the face it
/// picks, as the triangle it is an edge of has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub ends: [P3; 2],
    pub owner: u32,
    face: &'static str,
}

/// A scan's point a card draws: where it is in the model, its colour as a vertex packs one, and its element, numbered as a
/// vertex's owner is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub at: P3,
    pub color: u32,
    pub owner: u32,
}

/// An element a vertex belongs to: the colour its edges are drawn in, and how see-through the view makes it, percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owner {
    pub id: Id,
    pub edge: Rgb,
    pub transparency: u8,
    /// The element's pattern frame as the card takes it: where its surface pattern starts (x, y) and its turn's sine and
    /// cosine, so a ground's top is textured on the plan's axes, as the processor draws it ([`crate::view3d::basis`]).
    /// All zero for anything else (a roof, a wall): its texture runs along its own face.
    pub frame: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Node {
    pub(super) lo: P3,
    pub(super) hi: P3,
    /// A leaf's triangles, by place in `order`; or the two nodes it splits into.
    first: usize,
    count: usize,
    children: Option<[usize; 2]>,
}

/// How near a pixel's surface is, as the CPU keeps it (an f32), and the triangle it is.
/// The nearest of what a pixel shows: how near, what it is, and its triangle as placed (none for a scan's point).
type Found = Option<(f32, Hit, Option<[P3; 3]>)>;
/// What the search for [`Found`] holds while it runs: with its place in the scene, so the first of as near ones wins.
type Candidate = Option<(f32, usize, Hit, Option<[P3; 3]>)>;

pub(super) struct Bvh {
    nodes: Vec<Node>,
    order: Vec<usize>,
}

/// The cap triangles the card draws, indexed on the cap worker for picking.
pub struct CapPicker {
    caps: Arc<Caps>,
    bvh: Bvh,
}

impl CapPicker {
    /// Index `caps` for ray queries, unless their worker was superseded.
    pub fn new(caps: Arc<Caps>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        let boxes: Vec<_> = caps.tris.iter().map(|t| super::bounds(t.p.into_iter()).map(|[lo, hi]| (lo, hi)).unwrap_or_default()).collect();
        Some(Self { caps, bvh: Bvh::over(&boxes, cancelled)? })
    }

    /// The same triangles and patterns used by the renderer.
    pub fn caps(&self) -> &Arc<Caps> {
        &self.caps
    }

    fn nearest(&self, cam: &Camera, at: (f64, f64)) -> Found {
        let project = cam.projector();
        let misses = |b| outside(&project, b, at, 1e-6);
        let mut best: Option<(f32, usize)> = None;
        self.bvh.walk(&|n| (n.lo, n.hi), &misses, &mut |i| {
            let Some(t) = self.caps.tris.get(i) else { return };
            let (parts, count) = project.in_front(&t.p);
            for part in &parts[..count] {
                if let Some(z) = geom::depth_at(weighed(&t.p, part).map(|p| project.at(p)), at) {
                    let z = z as f32;
                    if best.is_none_or(|(d, j)| z > d || z == d && i < j) {
                        best = Some((z, i));
                    }
                }
            }
        });
        let (z, i) = best?;
        let t = self.caps.tris.get(i)?;
        Some((z, Hit { id: t.owner, face: "" }, Some(t.p)))
    }
}

/// A view's shaded surfaces as a card draws them, with the elements' edge colours, the levels it marks and what picks.
pub struct Mesh {
    /// The middle of what is drawn, in the model, mm.
    pub origin: P3,
    /// From [`origin`](Self::origin) to the furthest of it, mm.
    pub radius: f64,
    /// The opaque surfaces' vertices, then from [`clear_from`](Self::clear_from) on those seen through: all but the copies of
    /// [`shapes`](Self::shapes).
    pub vertices: Vec<Vertex>,
    pub clear_from: usize,
    /// The components drawn as one shape placed many times, each opaque: the shapes, their vertices, their copies, and each
    /// copy's triangles' plane numbers (one more than the plane's, as a vertex holds it), which the scene numbers across the
    /// whole model, so the edges between copies, and between a copy and what it touches, are where they are without them.
    pub shapes: Vec<Shape>,
    pub shape_vertices: Vec<Vertex>,
    pub instances: Vec<Instance>,
    pub instance_planes: Vec<u32>,
    copies: Vec<Copy>,
    locals: Vec<Local>,
    /// Each element a vertex belongs to.
    pub owners: Vec<Owner>,
    /// What the owners' numbers of its vertices start past: 0, but for a patch's mesh ([`Mesh::patch`]), whose owners are
    /// numbered on from those of the mesh it is drawn over, so the card draws both with one list of owners.
    pub owners_from: u32,
    /// The textures, by the number a vertex holds (the first, 0, is none), and their pixels: each a word of red, green and blue.
    pub skins: Vec<Skin>,
    pub texels: Vec<u32>,
    /// How the curved textured surfaces are laid: sent once with the mesh, whatever the camera does.
    pub lays: Vec<Lay>,
    /// The view's edges, silhouettes and ambient shadows, which the card draws as the processor does.
    pub display: super::DisplayOptions,
    /// Where the view's light comes from, worked out: the card shades with it as the processor does.
    pub light: super::light::Lit,
    /// The triangles drawn of their own, in runs a view can leave out.
    pub groups: Vec<Group>,
    /// Each group's and each copy's middle, from the origin, and how far from it it reaches (a copy's shape as the card places
    /// it), and the cells they lie in.
    /// A cube from 0 to 1 on each axis, in [`shape_vertices`](Self::shape_vertices), opaque, and where its planes are in
    /// [`instance_planes`](Self::instance_planes): what a box standing in for a group or a copy is placed from.
    pub cube: std::ops::Range<usize>,
    pub cube_planes: u32,
    /// The same of a box standing in for a low-poly plant, which is never outlined ([`super::SOFT_PLANE`]).
    pub soft_cube_planes: u32,
    /// Each shape's box, in its axes.
    shape_boxes: Vec<(P3, P3)>,
    group_spheres: Vec<(P3, f64)>,
    copy_spheres: Vec<(P3, f64)>,
    cells: Vec<Cell>,
    /// The section box the view is cut to, least corner and greatest, in the model: what picks, the marks and a card's pixels keep.
    pub section_box: Option<(P3, P3)>,
    /// Hidden line or wireframe: a card paints every surface paper, and only its edges show.
    pub lines: bool,
    /// Wireframe: no surfaces and no level's marks, only [`wires`](Self::wires) on the paper.
    pub wireframe: bool,
    /// The points of the scans the view shows, as many as a picture draws, after the opaque surfaces, in the processor's order.
    pub dots: Vec<Dot>,
    /// Where in [`dots`](Self::dots) those of the scans the view sees through begin, which are drawn with the surfaces seen through.
    pub clear_dots_from: usize,
    /// The owners of the scans seen through: their points, and the nodes of their indexes, are drawn with the surfaces seen through.
    pub clear_owners: Vec<u32>,
    dot_bvh: OnceLock<Bvh>,
    /// The edges a wireframe draws, in the order the processor draws them, which a later one is over an earlier by.
    pub wires: Vec<Wire>,
    levels: Vec<(Id, String, [P3; 4])>,
    /// The model millimetres of a level head's unit, from all the scene's levels as the processor's picture takes it.
    head_unit: f64,
    level_colors: BTreeMap<Id, Rgb>,
    /// The components' model lines (FE-15) the view shows, each with its component and its colour: drawn over the surfaces as
    /// the marks' lines are.
    strokes: Vec<(Id, [P3; 2], Rgb)>,
    /// The scope boxes the view shows, and how it draws each's edges.
    boxes: Vec<(Id, Vec<[P3; 2]>)>,
    box_styles: BTreeMap<Id, BoxStyle>,
    tris: Vec<Tri>,
    bvh: OnceLock<Bvh>,
}

/// Of a run of a scene's elements: the triangles the view shows, how see-through each of the run's triangles is, and the box round
/// those shown.
type Shown = (Vec<u32>, Vec<u8>, Option<(P3, P3)>);

fn bounds<'a>(points: impl Iterator<Item = &'a P3>) -> Option<(P3, P3)> {
    points.fold(None, |b, p| {
        let (lo, hi) = b.unwrap_or((*p, *p));
        Some((std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))))
    })
}

impl Mesh {
    /// These owners need the ownership recorded by the processor's line passes.
    pub fn bounds_need_image(&self, ids: &std::collections::HashSet<Id>) -> bool {
        self.wireframe
            || self.levels.iter().any(|(id, ..)| ids.contains(id))
            || self.boxes.iter().any(|(id, _)| ids.contains(id))
            || self.strokes.iter().any(|(id, ..)| ids.contains(id))
    }

    /// The mesh of what `look` shows of `scene`, or what a card can't draw of it as the CPU picture does.
    pub fn new(scene: &Scene, look: &Look) -> Result<Mesh, String> {
        Self::new_cancellable(scene, look, &|| false).and_then(|mesh| mesh.ok_or_else(|| "mesh build was cancelled".into()))
    }

    /// The same mesh with no shapes: every copy's triangles its own, as they were before the card placed copies. What the
    /// placed copies are held to.
    pub fn flat(scene: &Scene, look: &Look) -> Result<Mesh, String> {
        Self::build(scene, look, &|| false, false).and_then(|mesh| mesh.ok_or_else(|| "mesh build was cancelled".into()))
    }

    /// The same mesh, abandoning a superseded view between batches of triangles.
    pub fn new_cancellable(scene: &Scene, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Option<Mesh>, String> {
        Self::build(scene, look, cancelled, true)
    }

    /// How many triangles it draws, each copy's counted.
    pub fn triangles(&self) -> usize {
        self.vertices.len() / 3 + self.shapes.iter().map(|s| s.vertices.len() / 3 * s.instances.len()).sum::<usize>()
    }

    fn build(scene: &Scene, look: &Look, cancelled: &(dyn Fn() -> bool + Sync), instancing: bool) -> Result<Option<Mesh>, String> {
        // A big scene's triangles are gone through on the render threads, a run at a time, each run's result put in its place,
        // so what comes out is what one thread makes.
        let pool = (scene.tris.len() >= 65_536).then(super::render_pool).flatten();
        Self::build_on(scene, look, cancelled, instancing, pool)
    }

    /// [`Mesh::build`] on `pool`'s threads, or on this one.
    fn build_on(
        scene: &Scene,
        look: &Look,
        cancelled: &(dyn Fn() -> bool + Sync),
        instancing: bool,
        pool: Option<&rayon::ThreadPool>,
    ) -> Result<Option<Mesh>, String> {
        if cancelled() {
            return Ok(None);
        }
        let wireframe = look.style() == VisualStyle::Wireframe;
        // Only the shapes the surfaces are drawn from are of use.
        let instancing = instancing && !wireframe;
        // Paper faces with their edges: nothing lit, textured or seen through, as a section's picture.
        let lines = look.style() != VisualStyle::Shaded;
        let plain = look.is_plain();
        // A wireframe draws a scan's points no more than the processor's does.
        let scans: Vec<&super::Scan> = scene.scans.iter().filter(|s| !wireframe && (plain || look.shows(s.owner))).collect();
        // What the view shows, an element's run of triangles at a time.
        // By place in the scene, four bytes each: a big scene's triangles are many.
        let mut shown: Vec<u32> = Vec::new();
        let mut reach: Option<(P3, P3)> = None;
        // How see-through each triangle shown is (`Tri::alpha`), the view asked once an element.
        let mut alphas = vec![0u8; scene.tris.len()];
        let found;
        let spans = if scene.spans.is_empty() {
            found = super::spans_of(scene.tris.iter());
            &found
        } else {
            &scene.spans
        };
        let widen = |reach: Option<(P3, P3)>, (lo, hi): (P3, P3)| {
            Some(match reach {
                None => (lo, hi),
                Some((a, b)) => (std::array::from_fn(|k| a[k].min(lo[k])), std::array::from_fn(|k| b[k].max(hi[k]))),
            })
        };
        // Of a run of elements, those of their triangles the view shows, how see-through each of their triangles is (from the
        // first one's on), and the box round those shown; none when cancelled.
        let of_spans = |run: &[super::Span]| -> Option<Shown> {
            if cancelled() {
                return None;
            }
            let from = run.first().map_or(0, |s| s.at.start);
            let mut out = (Vec::new(), vec![0u8; run.last().map_or(0, |s| s.at.end).saturating_sub(from)], None);
            for span in run {
                if plain || look.shows(span.id) {
                    // A part the view hides (a stair's headroom unless it shows it, a curtain wall's panels or mullions) is left
                    // out of its element's run.
                    let tris = scene.tris.get(span.at.clone()).unwrap_or_default();
                    let part_shown = |t: &super::Tri| if plain { look.forms_show(t.vis, false) } else { t.seen_in(look) };
                    out.0.extend(span.at.clone().zip(tris.iter()).filter(|(_, t)| part_shown(t)).map(|(i, _)| super::plane_number(i)));
                    let at = span.at.start.saturating_sub(from)..span.at.end.saturating_sub(from);
                    for (a, t) in out.1.get_mut(at).unwrap_or_default().iter_mut().zip(tris.iter()) {
                        // As the processor shades it, a demolished floor layer's own
                        // transparency included: only that layer is seen through.
                        *a = if lines { 0 } else { t.alpha(look) };
                    }
                    let [lo, hi] = span.bounds;
                    out.2 = widen(out.2, (lo, hi));
                }
            }
            Some(out)
        };
        let runs: Vec<Option<Shown>> = match pool {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                spans.par_chunks(1024).map(of_spans).collect()
            }),
            None => spans.chunks(1024).map(of_spans).collect(),
        };
        for (run, made) in spans.chunks(1024).zip(runs) {
            let Some((own, clearness, box_)) = made else { return Ok(None) };
            shown.extend(own);
            let from = run.first().map_or(0, |s| s.at.start);
            if let Some(slot) = alphas.get_mut(from..from + clearness.len()) {
                slot.copy_from_slice(&clearness);
            }
            if let Some(b) = box_ {
                reach = widen(reach, b);
            }
        }
        // A wireframe's box comes from the elements as any view's, and it draws none of their surfaces.
        if wireframe {
            shown.clear();
        }
        // What the view sees through is drawn after what it doesn't, each in the order the processor draws it.
        let clear = |i: usize| alphas.get(i).is_some_and(|a| *a > 0);
        // The opaque kept where they are, the see-through put after them: no second list of every one.
        let seen_through: Vec<u32> = shown.iter().copied().filter(|&i| clear(i as usize)).collect();
        shown.retain(|&i| !clear(i as usize));
        shown.extend(seen_through);
        let shown = shown;
        // A texture is looked up as the CPU does unless the view colours its surface another way.
        let colour = |t: &super::Tri| {
            if lines {
                crate::render::PAPER
            } else if plain {
                t.color
            } else {
                t.surface(look)
            }
        };
        let textured =
            |t: &super::Tri| !lines && scene.skins.get(t.texture() as usize).is_some_and(Option::is_some) && colour(t) == t.color;
        let packed = |t: &super::Tri| {
            let Rgb(r, g, b) = colour(t);
            u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
        };
        let tex_of = |t: &super::Tri| if textured(t) { t.texture() } else { 0 };
        // The copies drawn from their shape: shown, opaque, and in every triangle coloured, textured, faced and curved as the
        // first such copy of the shape is.
        let mut templates: Vec<Option<Template>> = (0..scene.shapes.len()).map(|_| None).collect();
        let mut taken = vec![false; if instancing && !scene.placements.is_empty() { scene.tris.len() } else { 0 }];
        let alpha_at = |i: usize| alphas.get(i).copied().unwrap_or(0).min(100);
        let face_at = |i: usize| scene.faces.get(i).unwrap_or("");
        let smooth_at = |i: usize| scene.smooth.get(i).and_then(Option::as_deref).map(|c| c.map(unit));
        // The curved textured surfaces are told how they are laid; in lines nothing is textured.
        let laying = !lines && scene.spans.iter().any(|s| s.laid.is_some());
        // Of the copy of `len` triangles from `first`, what lays it and where it starts among its element's.
        let laid_of = |first: usize| if laying { scene.laid_at(first) } else { None };
        let place_of = |c: &ComponentInstance| super::lay::Place::of(c.at, c.axes);
        // The copies that may be drawn from their shape, in the scene's order, and whether each is its shape's first, which
        // the others are held to.
        let mut candidates: Vec<(usize, ComponentInstance, bool)> = Vec::new();
        // Whether a copy may be drawn from its shape at all: shown, and see-through one way.
        let may = |&(first, place): &(usize, ComponentInstance)| {
            let Some(local) = scene.shapes.get(place.shape) else { return false };
            if first + local.len() > scene.tris.len() {
                return false;
            }
            if !(plain || (look.shows(place.owner) && scene.tris.get(first).is_none_or(|t| t.seen_in(look)))) {
                return false;
            }
            // One owner for what is seen through of a copy, so one way see-through.
            let mut clear_alphas = (first..first + local.len()).map(alpha_at).filter(|a| *a > 0);
            // A stretched copy's picture isn't its shape's stretched: it is laid on its own triangles.
            if place_of(&place).is_none() && laid_of(first).is_some_and(|(l, k)| (k..k + local.len()).any(|k| l.index(k).is_some())) {
                return false;
            }
            // One with a face told how to lie is drawn of its own triangles: led by it, a shape would have no other copy.
            if laid_of(first).is_some_and(|(l, _)| l.told) {
                return false;
            }
            !clear_alphas.next().is_some_and(|a| clear_alphas.any(|b| b != a))
        };
        let placements: &[(usize, ComponentInstance)] = if instancing { &scene.placements } else { &[] };
        let mays: Vec<bool> = match pool {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                placements.par_iter().map(may).collect()
            }),
            None => placements.iter().map(may).collect(),
        };
        if cancelled() {
            return Ok(None);
        }
        for (&(first, place), may) in placements.iter().zip(mays) {
            if !may {
                continue;
            }
            let Some(local) = scene.shapes.get(place.shape) else { continue };
            let leads = match templates.get_mut(place.shape) {
                Some(slot @ None) => {
                    let Some(tris) = scene.tris.get(first..first + local.len()) else { continue };
                    let (laid, lays) = match (laid_of(first), place_of(&place)) {
                        (Some((l, k)), Some(p)) => {
                            ((k..k + tris.len()).map(|k| l.index(k)).collect(), l.lays.iter().map(|lay| lay.local(&p)).collect())
                        }
                        _ => (Vec::new(), Vec::new()),
                    };
                    *slot = Some(Template {
                        laid,
                        lays,
                        alpha: (first..first + tris.len()).map(alpha_at).collect(),
                        color: tris.iter().map(packed).collect(),
                        tex: tris.iter().map(tex_of).collect(),
                        face: (first..first + tris.len()).map(face_at).collect(),
                        smooth: (first..first + tris.len()).map(|i| smooth_at(i).map(|c| c.map(|n| place.local_normal(n)))).collect(),
                    });
                    true
                }
                Some(Some(_)) => false,
                None => continue,
            };
            candidates.push((first, place, leads));
        }
        // Each other copy against its shape's first: the same in every triangle's colour, texture, face, see-through and curve.
        let fits = |&(first, place, leads): &(usize, ComponentInstance, bool)| {
            leads
                || templates.get(place.shape).and_then(Option::as_ref).is_some_and(|template| {
                    let len = template.alpha.len();
                    // Laid as the shape's first copy is, each in its own axes.
                    let as_laid = match (laid_of(first), place_of(&place)) {
                        (Some((l, at)), Some(p)) => {
                            template.laid.len() == len
                                && template.laid.iter().enumerate().all(|(k, n)| *n == l.index(at + k))
                                && template.lays.len() == l.lays.len()
                                && template.lays.iter().zip(&l.lays).all(|(a, b)| a.near(&b.local(&p)))
                        }
                        _ => template.lays.is_empty(),
                    };
                    if !as_laid {
                        return false;
                    }
                    let rest = |k: usize| {
                        let near = |a: P3, b: P3| (0..3).all(|i| (a[i] - b[i]).abs() <= 1e-6);
                        let curved = match (template.smooth.get(k).copied().flatten(), smooth_at(first + k)) {
                            (None, None) => true,
                            (Some(own), Some(seen)) => (0..3).all(|c| near(place.normal(own[c]), seen[c])),
                            _ => false,
                        };
                        template.alpha.get(k) == Some(&alpha_at(first + k)) && template.face.get(k) == Some(&face_at(first + k)) && curved
                    };
                    let same = |k: usize, t: &super::Tri| {
                        template.color.get(k) == Some(&packed(t)) && template.tex.get(k) == Some(&tex_of(t)) && rest(k)
                    };
                    // A copy held once is told by what its triangles are, never placing their points, which aren't asked.
                    if let Some(mut tris) = scene.tris.unplaced(first, len) {
                        return tris.by_ref().enumerate().all(|(k, t)| same(k, &t));
                    }
                    scene.tris.get(first..first + len).is_some_and(|tris| tris.iter().enumerate().all(|(k, t)| same(k, t)))
                })
        };
        let fitting: Vec<bool> = match (candidates.len() >= 1000).then(super::render_pool).flatten() {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| candidates.par_iter().map(fits).collect())
            }
            None => candidates.iter().map(fits).collect(),
        };
        if cancelled() {
            return Ok(None);
        }
        let mut chosen: Vec<(usize, ComponentInstance)> = Vec::new();
        for (&(first, place, _), fit) in candidates.iter().zip(fitting) {
            let len = scene.shapes.get(place.shape).map_or(0, |shape| shape.len());
            if fit {
                taken.get_mut(first..first + len).into_iter().flatten().for_each(|t| *t = true);
                chosen.push((first, place));
            }
        }
        let is_taken = |i: usize| taken.get(i).copied().unwrap_or(false);
        let clear_from = shown.iter().filter(|&&i| !clear(i as usize) && !is_taken(i as usize)).count() * 3;
        let drawn = shown.iter().filter(|&&i| !is_taken(i as usize)).count();
        let levels: Vec<_> = scene.levels.iter().filter(|(id, ..)| !wireframe && (plain || look.shows(*id))).cloned().collect();
        // The model lines those Visibility Settings show in a 3D view, in their colours.
        let strokes: Vec<(Id, [P3; 2], Rgb)> = scene
            .strokes
            .iter()
            .filter(|st| (plain || look.shows(st.owner)) && look.forms_show(st.vis, false))
            .filter_map(|st| Some((st.owner, st.ends, look.line_edge(st.owner, st.sub, st.color)?)))
            .collect();
        let boxes: Vec<_> = scene.boxes.iter().filter(|(id, _)| !wireframe && (plain || look.shows(*id))).cloned().collect();
        // The box round what is shown (the box round its elements' boxes), the levels and the model lines.
        let corners = levels.iter().flat_map(|(.., c)| c.iter());
        let reached = reach.iter().flat_map(|(lo, hi)| [lo, hi]);
        let scanned = scans.iter().flat_map(|s| s.corners.iter());
        let stroked = strokes.iter().flat_map(|(_, e, _)| e.iter());
        let (lo, hi) = bounds(reached.chain(corners).chain(scanned).chain(stroked)).unwrap_or(([0.0; 3], [0.0; 3]));
        let origin = mul(add(lo, hi), 0.5);
        // A level's head stands past its plane's corner, a size in the model: the box reaches as far as any can.
        let radius = dot(sub(hi, lo), sub(hi, lo)).sqrt() * 0.5 + super::head_reach(&scene.levels, &levels);
        let mut mesh = Mesh {
            origin,
            radius,
            vertices: Vec::new(),
            clear_from,
            shapes: Vec::new(),
            shape_vertices: Vec::new(),
            instances: Vec::new(),
            instance_planes: Vec::new(),
            copies: Vec::new(),
            locals: Vec::new(),
            owners: Vec::new(),
            owners_from: 0,
            skins: vec![Skin::default(); scene.skins.len()],
            texels: Vec::new(),
            lays: Vec::new(),
            display: look.display(),
            light: look.lit(),
            groups: Vec::new(),
            cube: 0..0,
            cube_planes: 0,
            soft_cube_planes: 0,
            shape_boxes: Vec::new(),
            group_spheres: Vec::new(),
            copy_spheres: Vec::new(),
            cells: Vec::new(),
            section_box: look.section_box(),
            lines,
            wireframe,
            wires: Vec::new(),
            dots: Vec::new(),
            clear_dots_from: 0,
            clear_owners: Vec::new(),
            dot_bvh: OnceLock::new(),
            level_colors: levels.iter().map(|(id, ..)| (*id, look.edge(*id, DATUM))).collect(),
            head_unit: super::head_unit(&scene.levels),
            levels,
            strokes,
            box_styles: boxes.iter().map(|(id, _)| (*id, box_style(look, *id))).collect(),
            boxes,
            tris: Vec::new(),
            bvh: OnceLock::new(),
        };
        // However many there are: a model too big for this machine's memory is said, not an abort.
        let room = |_| "more than this machine's memory holds".to_string();
        let mut vertices: Vec<[Vertex; 3]> = Vec::new();
        vertices.try_reserve_exact(drawn).map_err(room)?;
        mesh.tris.try_reserve_exact(drawn).map_err(room)?;
        // An element's parts may have edges of their own colours (a curtain wall's): one owner for each.
        type OwnerKey = (Id, u8, (u8, u8, u8));
        let mut owners: BTreeMap<OwnerKey, u32> = BTreeMap::new();
        // The last asked: the triangles of an element come together.
        let mut last: Option<(OwnerKey, u32)> = None;
        let frames = &scene.frames;
        let mut owner_of = |mesh: &mut Mesh, id: Id, alpha: u8, edge: Rgb| {
            let key = (id, alpha, (edge.0, edge.1, edge.2));
            if let Some((was, n)) = last
                && was == key
            {
                return n;
            }
            let n = *owners.entry(key).or_insert_with(|| {
                // No ground (no pattern frame): a zero turn, which the shader reads as "its own face's axes".
                let frame = frames.get(&id).map_or([0.0; 4], |&[ox, oy, turn]| {
                    let (sin, cos) = turn.to_radians().sin_cos();
                    [ox as f32, oy as f32, sin as f32, cos as f32]
                });
                mesh.owners.push(Owner { id, edge, transparency: alpha, frame });
                mesh.owners.len() as u32
            });
            last = Some((key, n));
            n
        };
        // Each triangle's owner, as `owner_of` is asked: what it is asked is worked out on the render threads.
        let edge_of = |&i: &u32| scene.tris.get(i as usize).map(|t| (t.owner, alpha_at(i as usize), t.edge(look, lines || wireframe)));
        // The owners numbered in the order they are met, a copy's among them; and what is drawn of its own, with its owner.
        let mut own: Vec<(u32, u32)> = Vec::new();
        own.try_reserve_exact(drawn).map_err(room)?;
        // A run at a time, so what is asked of a big scene's triangles is never held for all of them at once.
        for run in shown.chunks(1 << 20) {
            let asked: Vec<Option<(Id, u8, Rgb)>> = match pool {
                Some(pool) => pool.install(|| {
                    use rayon::prelude::*;
                    run.par_iter().map(edge_of).collect()
                }),
                None => run.iter().map(edge_of).collect(),
            };
            if cancelled() {
                return Ok(None);
            }
            for (&i, ask) in run.iter().zip(asked) {
                let Some((id, alpha, edge)) = ask else { continue };
                let owner = owner_of(&mut mesh, id, alpha, edge);
                if !is_taken(i as usize) {
                    own.push((i, owner));
                }
            }
        }
        // Each curved textured surface's lay, by its texture, numbered as its triangles are met: only of elements that have one.
        let mut numbered: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (n, span) in scene.spans.iter().enumerate().filter(|_| laying) {
            let Some(laid) = span.laid.as_deref().filter(|_| plain || look.shows(span.id)) else { continue };
            let mut seen: BTreeMap<(usize, u32), u32> = BTreeMap::new();
            let of = |(k, t): (usize, &super::Tri)| {
                let (Some(lay), tex @ 1..) = (laid.index(k).filter(|_| !is_taken(span.at.start + k)), tex_of(t)) else { return 0 };
                *seen.entry((lay, tex)).or_insert_with(|| {
                    mesh.lays.extend(laid.lays.get(lay).map(|l| Lay::of(l, tex, origin)));
                    LAID | (mesh.lays.len() as u32).saturating_sub(1)
                })
            };
            numbered.insert(n, scene.tris.get(span.at.clone()).unwrap_or_default().iter().enumerate().map(of).collect());
        }
        let laid_tex = |i: usize, t: &super::Tri| {
            // Asked of the elements that have a lay, whose spans are few.
            if numbered.is_empty() || t.texture() == 0 {
                return None;
            }
            let n = scene.spans.partition_point(|s| s.at.end <= i);
            let k = i.checked_sub(scene.spans.get(n)?.at.start)?;
            numbered.get(&n)?.get(k).copied().filter(|tex| *tex != 0)
        };
        let vertices_of = |&(i, owner): &(u32, u32)| {
            let i = i as usize;
            let t = &scene.tris.get(i).unwrap_or_default();
            let color = packed(t);
            let face = unit(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
            let smooth = scene.smooth.get(i).and_then(Option::as_deref);
            let plane = scene.planes.get(i).map_or(super::plane_number(i), |p| *p).saturating_add(1);
            let tex = laid_tex(i, t).unwrap_or_else(|| tex_of(t));
            std::array::from_fn(|k| {
                let normal = smooth.map_or(face, |n| unit(n[k])).map(|v| v as f32);
                let position = sub(t.p[k], origin).map(|v| v as f32);
                Vertex { position, normal, face: face.map(|v| v as f32), color, owner, plane, tex }
            })
        };
        let pick_of = |&(i, _): &(u32, u32)| {
            let i = i as usize;
            let t = &scene.tris.get(i).unwrap_or_default();
            let face = scene.faces.code(i);
            Tri { p: t.p, id: t.owner, key: super::plane_number(i), face, clear: clear(i) }
        };
        match pool {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                vertices.par_extend(own.par_iter().map(vertices_of));
                mesh.tris.par_extend(own.par_iter().map(pick_of));
            }),
            None => {
                vertices.extend(own.iter().map(vertices_of));
                mesh.tris.extend(own.iter().map(pick_of));
            }
        }
        drop(own);
        mesh.vertices = vertices.into_flattened();
        if cancelled() {
            return Ok(None);
        }
        // Each shape once, in its family's axes, and its copies, in the order of the scene.
        let too_many = || "more copies' triangles than the card counts".to_string();
        let mut by_shape: Vec<Vec<&(usize, ComponentInstance)>> = vec![Vec::new(); templates.len()];
        for copy in &chosen {
            if let Some(copies) = by_shape.get_mut(copy.1.shape) {
                copies.push(copy);
            }
        }
        for (shape, (template, copies)) in templates.into_iter().zip(by_shape).enumerate() {
            if cancelled() {
                return Ok(None);
            }
            let (Some(template), Some(local)) = (template, scene.shapes.get(shape)) else { continue };
            if copies.is_empty() {
                continue;
            }
            let start = mesh.shape_vertices.len();
            // What is opaque, then what is seen through, each in the scene's order.
            let seen_through = |k: &usize| template.alpha.get(*k).is_some_and(|a| *a > 0);
            let order: Vec<usize> = (0..local.len()).filter(|k| !seen_through(k)).chain((0..local.len()).filter(seen_through)).collect();
            let clear_alpha = template.alpha.iter().copied().find(|a| *a > 0);
            let mut clear_from = None;
            let mut lays: BTreeMap<(usize, u32), u32> = BTreeMap::new();
            for &k in &order {
                let Some(t) = local.get(k) else { continue };
                if seen_through(&k) && clear_from.is_none() {
                    clear_from = Some(mesh.shape_vertices.len());
                }
                let face = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                let smooth = template.smooth.get(k).copied().flatten();
                let mut tex = template.tex.get(k).copied().unwrap_or(0);
                // In the shape's own axes, as its corners are.
                if let Some(n) = template.laid.get(k).copied().flatten().filter(|_| tex != 0)
                    && let Some(lay) = template.lays.get(n)
                {
                    tex = *lays.entry((n, tex)).or_insert_with(|| {
                        mesh.lays.push(Lay::of(lay, tex, [0.0; 3]));
                        LAID | (mesh.lays.len() as u32 - 1)
                    });
                }
                for (c, p) in t.iter().enumerate() {
                    let normal = smooth.map_or(face, |n| n[c]).map(|v| v as f32);
                    mesh.shape_vertices.push(Vertex {
                        position: p.map(|v| v as f32),
                        normal,
                        face: face.map(|v| v as f32),
                        color: template.color.get(k).copied().unwrap_or(0),
                        owner: 0,
                        plane: 0,
                        tex,
                    });
                }
            }
            let index = mesh.shapes.len();
            let first_instance = mesh.instances.len();
            for &&(first, place) in &copies {
                let edge = scene.tris.get(first).map_or(EDGE, |t| t.edge(look, lines || wireframe));
                let owner = owner_of(&mut mesh, place.owner, 0, edge);
                let clear_owner = clear_alpha.map_or(0, |a| owner_of(&mut mesh, place.owner, a, edge));
                let planes = u32::try_from(mesh.instance_planes.len()).map_err(|_| too_many())?;
                mesh.instance_planes.try_reserve(local.len()).map_err(room)?;
                for i in order.iter().map(|k| first + k) {
                    mesh.instance_planes.push(scene.planes.get(i).map_or(super::plane_number(i), |p| *p).saturating_add(1));
                }
                let at = sub(place.at, origin).map(|v| v as f32);
                let axes = place.axes.map(|v| v.map(|x| x as f32));
                mesh.instances.push(Instance { at, axes, owner, clear_owner, planes });
                mesh.copies.push(Copy { place, shape: index, key: first });
            }
            let end = mesh.shape_vertices.len();
            mesh.shapes.push(Shape {
                vertices: start..end,
                clear_from: clear_from.unwrap_or(end),
                instances: first_instance..mesh.instances.len(),
            });
            mesh.locals.push(Local {
                tris: order.iter().filter_map(|k| local.get(*k).copied()).collect(),
                faces: order.iter().map(|k| template.face.get(*k).copied().unwrap_or("")).collect(),
                clear: order.iter().map(seen_through).collect(),
                keys: order,
                bvh: OnceLock::new(),
            });
        }
        if wireframe {
            let Some(edges) = scene.edges_cancellable(cancelled) else { return Ok(None) };
            mesh.wires.try_reserve_exact(edges.len()).map_err(room)?;
            for (k, &(i, ends)) in edges.iter().enumerate() {
                if k % 8192 == 0 && cancelled() {
                    return Ok(None);
                }
                let Some(t) = scene.tris.get(i).filter(|t| t.seen_in(look) && look.forms_show(t.vis, false)) else { continue };
                let owner = owner_of(&mut mesh, t.owner, 0, t.edge(look, lines || wireframe));
                mesh.wires.push(Wire { ends, owner, face: face_at(i) });
            }
        }
        // The points, every so many as the processor's picture takes them.
        let step = super::every(scans.iter().map(|s| s.points.len()).sum());
        mesh.dots.try_reserve_exact(scans.iter().map(|s| s.points.len().div_ceil(step)).sum()).map_err(room)?;
        // Those seen through after the rest (not in hidden line, where nothing is), their owners saying how much.
        let alpha_of = |s: &super::Scan| if lines { 0 } else { s.alpha(plain, look) };
        let ordered: Vec<&super::Scan> =
            scans.iter().filter(|s| alpha_of(s) == 0).chain(scans.iter().filter(|s| alpha_of(s) > 0)).copied().collect();
        let mut clear_dots_from = None;
        for scan in ordered {
            if cancelled() {
                return Ok(None);
            }
            let alpha = alpha_of(scan);
            if alpha > 0 && clear_dots_from.is_none() {
                clear_dots_from = Some(mesh.dots.len());
            }
            let owner = owner_of(&mut mesh, scan.owner, alpha, look.edge(scan.owner, EDGE));
            if alpha > 0 && !mesh.clear_owners.contains(&owner) {
                mesh.clear_owners.push(owner);
            }
            let paint = scan.paint(plain, look);
            for (i, p) in scan.points.iter().enumerate().step_by(step) {
                if i % 8192 == 0 && cancelled() {
                    return Ok(None);
                }
                let at = scan.place(*p);
                let Rgb(r, g, b) = paint.colour(i, at);
                let color = u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16;
                mesh.dots.push(Dot { at, color, owner });
            }
        }
        mesh.clear_dots_from = clear_dots_from.unwrap_or(mesh.dots.len());
        // The cube a box standing in is placed from, its faces' planes numbered past the scene's.
        let start = mesh.shape_vertices.len();
        let base = u32::try_from(scene.tris.len().max(scene.table.next)).map_err(|_| too_many())?.saturating_add(1);
        mesh.cube_planes = u32::try_from(mesh.instance_planes.len()).map_err(|_| too_many())?;
        for (k, t) in cube().iter().enumerate() {
            let face = unit(cross(sub(t[1], t[0]), sub(t[2], t[0]))).map(|v| v as f32);
            for p in t {
                let position = p.map(|v| v as f32);
                mesh.shape_vertices.push(Vertex { position, normal: face, face, color: STAND_IN, owner: 0, plane: 0, tex: 0 });
            }
            mesh.instance_planes.push(base.saturating_add(k as u32 / 2));
        }
        mesh.soft_cube_planes = u32::try_from(mesh.instance_planes.len()).map_err(|_| too_many())?;
        mesh.instance_planes.extend([base | super::SOFT_PLANE; 12]);
        mesh.cube = start..mesh.shape_vertices.len();
        // The textures used, in order.
        let mark = |mut used: Vec<bool>, v: &Vertex| {
            if let Some(u) = used.get_mut(v.tex as usize) {
                *u = true;
            }
            used
        };
        let either = |a: Vec<bool>, b: Vec<bool>| a.iter().zip(&b).map(|(x, y)| *x || *y).collect::<Vec<bool>>();
        let none = || vec![false; scene.skins.len()];
        let used: Vec<bool> = match pool {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                mesh.vertices.par_iter().chain(mesh.shape_vertices.par_iter()).fold(none, mark).reduce(none, either)
            }),
            None => mesh.vertices.iter().chain(&mesh.shape_vertices).fold(none(), mark),
        };
        let used = mesh.lays.iter().map(|l| l.skin as usize).fold(used, |mut used, skin| {
            used.get_mut(skin).into_iter().for_each(|u| *u = true);
            used
        });
        let used = used.iter().enumerate().filter(|(t, u)| **u && *t > 0).map(|(t, _)| t as u32);
        for id in used {
            if cancelled() {
                return Ok(None);
            }
            let Some(Some(sampler)) = scene.skins.get(id as usize) else { continue };
            let plan = sampler.plan();
            let mut levels = Vec::new();
            for (w, h, rgb) in &plan.levels {
                levels.push((mesh.texels.len() as u32, *w as u32, *h as u32));
                mesh.texels.extend(
                    rgb.as_chunks::<3>().0.iter().map(|p| u32::from(p[0]) | u32::from(p[1]) << 8 | u32::from(p[2]) << 16 | 0xff << 24),
                );
            }
            let f = |v: f64| v as f32;
            mesh.skins[id as usize] = Skin {
                size: plan.size.map(f),
                turn: [f(plan.turn.0), f(plan.turn.1)],
                offset: plan.offset.map(f),
                levels,
                texel: plan.texel,
            };
        }
        if cancelled() {
            return Ok(None);
        }
        let f = |p: [f32; 3]| p.map(f64::from);
        let wide = radius * 2.0 * GROUP_WIDE;
        let triangle = |t: &[Vertex]| {
            let corners: [P3; 3] = std::array::from_fn(|k| t.get(k).map_or([0.0; 3], |v| f(v.position)));
            bounds(corners.iter().take(t.len())).unwrap_or_default()
        };
        let triangles: Vec<(P3, P3)> = match pool {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                mesh.vertices.par_chunks(3).map(triangle).collect()
            }),
            None => mesh.vertices.chunks(3).map(triangle).collect(),
        };
        mesh.groups = grouped(triangles.into_iter(), |k| k * 3 == mesh.clear_from, GROUP_TRIANGLES, wide);
        if cancelled() {
            return Ok(None);
        }
        // A copy's reach: its shape's box as the card places it.
        let local: Vec<(P3, P3)> = mesh
            .shapes
            .iter()
            .map(|sh| {
                bounds(
                    mesh.shape_vertices
                        .get(sh.vertices.clone())
                        .unwrap_or_default()
                        .iter()
                        .map(|v| f(v.position))
                        .collect::<Vec<_>>()
                        .iter(),
                )
                .unwrap_or_default()
            })
            .collect();
        mesh.shape_boxes.clone_from(&local);
        let shape_of: Vec<usize> = mesh.shapes.iter().enumerate().flat_map(|(n, sh)| std::iter::repeat_n(n, sh.instances.len())).collect();
        mesh.copy_spheres = mesh
            .instances
            .iter()
            .zip(&shape_of)
            .map(|(c, &n)| {
                let (middle, half) =
                    local.get(n).map_or(([0.0; 3], [0.0; 3]), |(lo, hi)| (mul(add(*lo, *hi), 0.5), mul(sub(*hi, *lo), 0.5)));
                let axes = c.axes.map(f);
                let at: P3 = std::array::from_fn(|i| f64::from(c.at[i]) + (0..3).map(|a| middle[a] * axes[a][i]).sum::<f64>());
                let reach: P3 = std::array::from_fn(|i| (0..3).map(|a| half[a] * axes[a][i].abs()).sum::<f64>());
                (at, dot(reach, reach).sqrt())
            })
            .collect();
        mesh.group_spheres = mesh.groups.iter().map(|g| sphere((g.lo, g.hi))).collect();
        mesh.cells = cells(&mesh.group_spheres, &mesh.copy_spheres, radius);
        if cancelled() { Ok(None) } else { Ok(Some(mesh)) }
    }

    /// Each skin as a card reads it for pictures of `cam`: its size, turn and offset, then (as words) where in
    /// [`texels`](Self::texels) the level a pixel looks up in starts, its width and its height, and how many of the finest level's
    /// pixels a pixel covers (a float). Before those, where the finest level starts and its width and height in a half each: from
    /// these a picture drawn bigger or smaller than it is ([`Lay::scale`]) finds a level of its own.
    pub fn lookups(&self, cam: &Camera) -> Vec<[u32; 12]> {
        let foot = 1.0 / cam.scale.max(1e-9);
        self.skins
            .iter()
            .map(|s| {
                let level = crate::texture::level_for(s.texel, foot, s.levels.len());
                let (start, w, h) = s.levels.get(level).copied().unwrap_or_default();
                let f = |v: f32| v.to_bits();
                let (finest, fw, fh) = s.levels.first().copied().unwrap_or_default();
                let sides = fw.min(0xffff) | fh.min(0xffff) << 16;
                let covers = f((foot / s.texel.max(1e-12)) as f32);
                [f(s.size[0]), f(s.size[1]), f(s.turn[0]), f(s.turn[1]), f(s.offset[0]), f(s.offset[1]), finest, sides, start, w, h, covers]
            })
            .collect()
    }

    /// How a card draws the mesh through `cam`.
    pub fn view(&self, cam: &Camera) -> View {
        let (back, right, up) = cam.axes();
        let target = sub(cam.target, self.origin);
        let f = |v: P3| v.map(|x| x as f32);
        let depth = self.radius + dot(target, target).sqrt() + 1.0;
        let perspective = cam.focal().zip(cam.eye_distance()).map(|(focal, eye)| {
            let far = (eye + depth).max(2.0 * NEAR);
            let b = NEAR * far / (far - NEAR);
            Perspective { focal: focal as f32, eye: eye as f32, a: (-NEAR / (far - NEAR)) as f32, b: b as f32 }
        });
        View { right: f(right), up: f(up), back: f(back), target: f(target), scale: cam.scale as f32, depth: depth as f32, perspective }
    }

    /// What a card draws of the mesh through `cam`: every group and copy but those wholly past one side of what the picture
    /// reaches, which leave no pixel, each tested as a sphere round it, padded for the card's f32 arithmetic.
    pub fn visible(&self, cam: &Camera) -> Visible {
        self.visible_cut(cam, self.section_box)
    }

    /// [`visible`](Self::visible), cut to section box `cut` (a box being dragged, or the mesh's own): what lies wholly past one
    /// of its sides leaves no pixel either.
    pub fn visible_cut(&self, cam: &Camera, cut: Option<(P3, P3)>) -> Visible {
        // Oblique axes are not orthonormal, so the screen-side half-spaces below don't hold; draw all groups and let the
        // shader project and cut them as the processor does.
        if cam.lens.is_none() && cam.oblique.is_some() {
            return Visible {
                vertices: (!self.vertices.is_empty()).then_some(0..self.vertices.len()).into_iter().collect(),
                instances: (!self.instances.is_empty()).then_some(0..self.instances.len()).into_iter().collect(),
            };
        }
        let view = self.view(cam);
        let f = |v: [f32; 3]| v.map(f64::from);
        let (right, up, back, target) = (f(view.right), f(view.up), f(view.back), f(view.target));
        let across = view.perspective.map_or(f64::from(view.scale), |p| f64::from(p.focal));
        let (sx, sy) = (2.0 * across / f64::from(cam.width.max(1)), 2.0 * across / f64::from(cam.height.max(1)));
        let pad = 1e-4 * (self.radius + dot(target, target).sqrt()) + 1.0;
        // Each side of the clip volume as a plane: a point `d` from the aim is past it where d·n > k.
        let (r, u) = (mul(right, sx), mul(up, sy));
        let planes: Vec<(P3, f64)> = match view.perspective {
            // Across, past the eye's sight: x > w, with w how far ahead of the eye; in depth, nearer than the near plane
            // (a·ahead + b > ahead) or beyond the far one (a·ahead + b < 0).
            Some(lens) => {
                let (eye, a, b) = (f64::from(lens.eye), f64::from(lens.a), f64::from(lens.b));
                let mut planes =
                    vec![(add(r, back), eye), (add(mul(r, -1.0), back), eye), (add(u, back), eye), (add(mul(u, -1.0), back), eye)];
                planes.push((back, eye - b / (1.0 - a)));
                if a < 0.0 {
                    planes.push((mul(back, -1.0), -b / a - eye));
                }
                planes
            }
            None => {
                let depth = f64::from(view.depth);
                vec![(r, 1.0), (mul(r, -1.0), 1.0), (u, 1.0), (mul(u, -1.0), 1.0), (back, depth), (mul(back, -1.0), depth)]
            }
        };
        let mut planes = planes;
        if let Some((lo, hi)) = cut {
            for i in 0..3 {
                let axis: P3 = std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 });
                let at = self.origin[i] + target[i];
                planes.push((axis, hi[i] - at));
                planes.push((mul(axis, -1.0), at - lo[i]));
            }
        }
        let planes: Vec<(P3, f64, f64)> = planes.into_iter().map(|(n, k)| (n, k, dot(n, n).sqrt())).collect();
        // Out, in, or neither: past one side, or within every side.
        let judge = |(middle, reach): (P3, f64)| {
            let d = sub(middle, target);
            let mut within = true;
            for (n, k, len) in &planes {
                let (along, room) = (dot(d, *n) - k, (reach + pad) * len);
                if along > room + 1e-6 * (along.abs() + k.abs()) {
                    return Some(false);
                }
                within &= along < -room;
            }
            within.then_some(true)
        };
        // All of it within every side: all of it is drawn, as an orbit round the whole model draws it, without looking further.
        if judge(([0.0; 3], self.radius)) == Some(true) {
            return Visible {
                vertices: (!self.vertices.is_empty()).then_some(0..self.vertices.len()).into_iter().collect(),
                instances: (!self.instances.is_empty()).then_some(0..self.instances.len()).into_iter().collect(),
            };
        }
        let (mut own, mut copies) = (vec![false; self.groups.len()], vec![false; self.instances.len()]);
        for cell in &self.cells {
            match judge((cell.middle, cell.reach)) {
                Some(false) => {}
                Some(true) => {
                    cell.groups.iter().for_each(|&g| own.get_mut(g as usize).into_iter().for_each(|s| *s = true));
                    cell.copies.iter().for_each(|&c| copies.get_mut(c as usize).into_iter().for_each(|s| *s = true));
                }
                None => {
                    for (list, spheres, seen) in
                        [(&cell.groups, &self.group_spheres, &mut own), (&cell.copies, &self.copy_spheres, &mut copies)]
                    {
                        for &k in list {
                            if let (Some(s), Some(flag)) = (spheres.get(k as usize), seen.get_mut(k as usize)) {
                                *flag = judge(*s) != Some(false);
                            }
                        }
                    }
                }
            }
        }
        let mut vertices: Vec<std::ops::Range<usize>> = Vec::new();
        for g in self.groups.iter().zip(&own).filter(|(_, seen)| **seen).map(|(g, _)| g) {
            match vertices.last_mut() {
                Some(prev) if g.range.start <= prev.end + GAP_TRIANGLES * 3 => prev.end = g.range.end,
                _ => vertices.push(g.range.clone()),
            }
        }
        let mut instances: Vec<std::ops::Range<usize>> = Vec::new();
        for (k, _) in copies.iter().enumerate().filter(|(_, seen)| **seen) {
            match instances.last_mut() {
                Some(prev) if prev.end == k => prev.end = k + 1,
                _ => instances.push(k..k + 1),
            }
        }
        Visible { vertices, instances }
    }

    /// How many triangles a card draws for `seen`, each copy's counted.
    pub fn cost(&self, seen: &Visible) -> usize {
        let own: usize = seen.vertices.iter().map(|r| r.len() / 3).sum();
        let copies: usize = self
            .shapes
            .iter()
            .map(|sh| {
                let n: usize =
                    seen.instances.iter().map(|r| r.start.max(sh.instances.start)..r.end.min(sh.instances.end)).map(|r| r.len()).sum();
                n * (sh.vertices.len() / 3)
            })
            .sum();
        own + copies
    }

    /// How far ahead of the camera the nearest of a sphere (from the origin) is: from the eye in perspective, else from the
    /// front of what the view reaches.
    fn nearness(&self, cam: &Camera, (middle, reach): (P3, f64)) -> f64 {
        let view = self.view(cam);
        let (back, target) = (view.back.map(f64::from), view.target.map(f64::from));
        let from = view.perspective.map_or(f64::from(view.depth), |p| f64::from(p.eye));
        from - dot(sub(middle, target), back) - reach
    }

    /// What a frame draws of `seen` in `budget` triangles: all of it if it fits; else the nearest groups and copies, in their
    /// order, up to the first that doesn't fit, and a box for each of the rest (its groups', in order, then its copies').
    pub fn nearest_first(&self, cam: &Camera, seen: &Visible, budget: usize) -> Nearest {
        self.nearest_first_held(cam, seen, budget, &|_| true)
    }

    /// [`nearest_first`](Self::nearest_first) where a card holds only the groups `held` says, by their vertices: the others stand
    /// in however near they are.
    pub fn nearest_first_held(
        &self,
        cam: &Camera,
        seen: &Visible,
        budget: usize,
        held: &dyn Fn(&std::ops::Range<usize>) -> bool,
    ) -> Nearest {
        let within = |runs: &[std::ops::Range<usize>], k: usize| {
            let at = runs.partition_point(|r| r.end <= k);
            runs.get(at).is_some_and(|r| r.contains(&k))
        };
        let all_held = self.groups.iter().filter(|g| within(&seen.vertices, g.range.start)).all(|g| held(&g.range));
        if all_held && self.cost(seen) <= budget {
            return Nearest { seen: seen.clone(), stand_ins: Vec::new() };
        }
        let shape_of = |k: usize| self.shapes.iter().position(|sh| sh.instances.contains(&k));
        // Each group and copy seen: how near, which, and its triangles.
        let mut items: Vec<(f64, bool, usize, usize)> = Vec::new();
        for (k, g) in self.groups.iter().enumerate().filter(|(_, g)| within(&seen.vertices, g.range.start) && held(&g.range)) {
            let sphere = self.group_spheres.get(k).copied().unwrap_or_default();
            items.push((self.nearness(cam, sphere), false, k, g.range.len() / 3));
        }
        for r in &seen.instances {
            for k in r.clone() {
                let tris = shape_of(k).and_then(|n| self.shapes.get(n)).map_or(0, |sh| sh.vertices.len() / 3);
                let sphere = self.copy_spheres.get(k).copied().unwrap_or_default();
                items.push((self.nearness(cam, sphere), true, k, tris));
            }
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut own, mut copies) = (vec![false; self.groups.len()], vec![false; self.instances.len()]);
        let mut spent = 0usize;
        for &(_, copy, k, tris) in &items {
            if spent + tris > budget {
                break;
            }
            spent += tris;
            if let Some(flag) = if copy { copies.get_mut(k) } else { own.get_mut(k) } {
                *flag = true;
            }
        }
        let runs = |flags: &[bool], range: &dyn Fn(usize) -> std::ops::Range<usize>| {
            let mut out: Vec<std::ops::Range<usize>> = Vec::new();
            for (k, _) in flags.iter().enumerate().filter(|(_, f)| **f) {
                let r = range(k);
                match out.last_mut() {
                    Some(prev) if prev.end == r.start => prev.end = r.end,
                    _ => out.push(r),
                }
            }
            out
        };
        let vertices = runs(&own, &|k| self.groups.get(k).map_or(0..0, |g| g.range.clone()));
        let instances = runs(&copies, &|k| k..k + 1);
        // A box for each group and copy seen but not drawn: placed from the cube, at least a mm on each side.
        let boxed = |lo: P3, hi: P3, at: P3, axes: [P3; 3], owner: u32, plane: Option<u32>| {
            let soft = plane.is_some_and(|p| super::is_soft(p as usize));
            let size: P3 = std::array::from_fn(|a| (hi[a] - lo[a]).max(1.0 / dot(axes[a], axes[a]).sqrt().max(1e-9)));
            let corner: P3 = std::array::from_fn(|i| at[i] + (0..3).map(|a| lo[a] * axes[a][i]).sum::<f64>());
            Instance {
                at: corner.map(|v| v as f32),
                axes: std::array::from_fn(|a| mul(axes[a], size[a]).map(|v| v as f32)),
                owner,
                clear_owner: 0,
                planes: if soft { self.soft_cube_planes } else { self.cube_planes },
            }
        };
        let mut stand_ins = Vec::new();
        for (g, _) in self.groups.iter().zip(&own).filter(|(g, drawn)| within(&seen.vertices, g.range.start) && !**drawn) {
            let first = self.vertices.get(g.range.start);
            let owner = first.map_or(0, |v| v.owner);
            stand_ins.push(boxed(g.lo, g.hi, [0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], owner, first.map(|v| v.plane)));
        }
        for r in &seen.instances {
            for k in r.clone().filter(|k| !copies.get(*k).copied().unwrap_or(false)) {
                let (Some(c), Some((lo, hi))) = (self.instances.get(k), shape_of(k).and_then(|n| self.shape_boxes.get(n))) else {
                    continue;
                };
                let plane = self.instance_planes.get(c.planes as usize).copied();
                stand_ins.push(boxed(*lo, *hi, c.at.map(f64::from), c.axes.map(|a| a.map(f64::from)), c.owner, plane));
            }
        }
        Nearest { seen: Visible { vertices, instances }, stand_ins }
    }

    /// The vertices of the nearest group of `seen` that `held` says a card doesn't hold, the next to bring in.
    pub fn nearest_not_held(
        &self,
        cam: &Camera,
        seen: &Visible,
        held: &dyn Fn(&std::ops::Range<usize>) -> bool,
    ) -> Option<std::ops::Range<usize>> {
        let in_view = |k: usize| {
            let at = seen.vertices.partition_point(|r| r.end <= k);
            seen.vertices.get(at).is_some_and(|r| r.contains(&k))
        };
        self.groups
            .iter()
            .zip(&self.group_spheres)
            .filter(|(g, _)| in_view(g.range.start) && !held(&g.range))
            .min_by(|(_, a), (_, b)| self.nearness(cam, **a).total_cmp(&self.nearness(cam, **b)))
            .map(|(g, _)| g.range.clone())
    }

    /// The marks drawn over the surfaces: each shown level's plane and head, `tints` colouring (and showing all four edges of)
    /// those selected.
    pub fn marks(&self, cam: &Camera, tints: &[(Id, Rgb)]) -> Vec<LevelMarks> {
        self.marks_cut(cam, tints, self.section_box)
    }

    /// The components' model lines (FE-15) the view shows, cut to section box `cut` as the processor's picture cuts them: each
    /// line's ends and colour, `tints`' for those selected.
    pub fn strokes_cut(&self, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>) -> Vec<([P3; 2], Rgb)> {
        self.strokes_of(&self.strokes, tints, cut)
    }

    /// [`strokes_cut`](Self::strokes_cut) of model lines `strokes`, this mesh's or a patch's over it.
    fn strokes_of<'s>(
        &self,
        strokes: impl IntoIterator<Item = &'s (Id, [P3; 2], Rgb)>,
        tints: &[(Id, Rgb)],
        cut: Option<(P3, P3)>,
    ) -> Vec<([P3; 2], Rgb)> {
        let mut strokes: Vec<_> = strokes
            .into_iter()
            .filter_map(|(id, [a, b], c)| {
                let ends = cut.map_or(Some([*a, *b]), |bx| super::within(*a, *b, bx))?;
                let tint = tints.iter().find(|(t, _)| t == id);
                Some((tint.is_some(), (ends, tint.map_or(*c, |(_, t)| *t))))
            })
            .collect();
        if self.wireframe && !tints.is_empty() {
            strokes.sort_by_key(|(selected, _)| *selected);
        }
        strokes.into_iter().map(|(_, line)| line).collect()
    }

    /// [`marks`](Self::marks), cut to section box `cut`, as the processor's picture cuts them.
    pub fn marks_cut(&self, cam: &Camera, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>) -> Vec<LevelMarks> {
        let color = |id: Id| {
            let own = tints.iter().find(|(t, _)| *t == id).map(|(_, c)| *c);
            own.map(|c| (c, true)).or_else(|| Some((*self.level_colors.get(&id)?, false)))
        };
        let mut marks = match cut {
            Some(b) => level_marks(&levels_in(&self.levels, b), cam, self.head_unit, &color),
            None => level_marks(&self.levels, cam, self.head_unit, &color),
        };
        let styled = |id: Id| {
            let s = self.box_styles.get(&id)?.clone();
            Some(BoxStyle { color: tints.iter().find(|(t, _)| *t == id).map_or(s.color, |(_, c)| *c), ..s })
        };
        marks.extend(box_marks(&self.boxes, cam, cut, &styled));
        marks
    }

    /// What the hierarchy is over: each triangle drawn of its own, then each copy, as boxes.
    fn boxes(&self) -> Vec<(P3, P3)> {
        let shapes: Vec<(P3, P3)> = self.locals.iter().map(|l| bounds(l.tris.iter().flatten()).unwrap_or_default()).collect();
        let copy = |c: &Copy| {
            let local = shapes.get(c.shape).copied().unwrap_or_default();
            let [lo, hi] = c.place.bounds([local.0, local.1]);
            (lo, hi)
        };
        let wire = |w: &Wire| bounds(w.ends.iter()).unwrap_or_default();
        let own = |t: &Tri| bounds(t.p.iter()).unwrap_or_default();
        match (self.tris.len() >= Bvh::APART).then(super::render_pool).flatten() {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                let mut out = Vec::with_capacity(self.tris.len() + self.copies.len() + self.wires.len());
                out.par_extend(self.tris.par_iter().map(own));
                out.par_extend(self.copies.par_iter().map(copy));
                out.par_extend(self.wires.par_iter().map(wire));
                out
            }),
            None => self.tris.iter().map(own).chain(self.copies.iter().map(copy)).chain(self.wires.iter().map(wire)).collect(),
        }
    }

    fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| Bvh::over(&self.boxes(), &|| false).unwrap_or_else(Bvh::empty))
    }

    fn dot_boxes(&self) -> Vec<(P3, P3)> {
        self.dots.iter().map(|d| (d.at, d.at)).collect()
    }

    fn dot_bvh(&self) -> &Bvh {
        self.dot_bvh.get_or_init(|| Bvh::over(&self.dot_boxes(), &|| false).unwrap_or_else(Bvh::empty))
    }

    /// Build the picking hierarchy while the mesh is still on a view worker.
    pub fn prepare_picking(&self) {
        self.bvh();
        self.dot_bvh();
    }

    /// Build the hierarchy while a worker owns this mesh, abandoning a superseded snapshot.
    pub fn prepare_picking_cancellable(&self, cancelled: &(dyn Fn() -> bool + Sync)) -> bool {
        if self.bvh.get().is_some() {
            return true;
        }
        if cancelled() {
            return false;
        }
        let local = |local: &Local| {
            if local.bvh.get().is_none() {
                let Some(bvh) = Bvh::over(&local.boxes(), cancelled) else { return false };
                let _ = local.bvh.set(bvh);
            }
            true
        };
        let locals = match (self.locals.len() >= 64).then(super::render_pool).flatten() {
            Some(pool) => pool.install(|| {
                use rayon::prelude::*;
                self.locals.par_iter().all(local)
            }),
            None => self.locals.iter().all(local),
        };
        if !locals {
            return false;
        }
        let Some(bvh) = Bvh::over(&self.boxes(), cancelled) else { return false };
        let Some(dots) = Bvh::over(&self.dot_boxes(), cancelled) else { return false };
        if cancelled() {
            return false;
        }
        let _ = self.bvh.set(bvh);
        let _ = self.dot_bvh.set(dots);
        true
    }

    /// What the picture shows at pixel `(x, y)`: the nearest surface there (the first drawn where two are as near), and over it
    /// a level's mark where nothing nearer hides it, as the CPU picture's picks do.
    pub fn pick(&self, cam: &Camera, tints: &[(Id, Rgb)], x: f64, y: f64) -> Option<Hit> {
        self.pick_cut(cam, tints, self.section_box, x, y)
    }

    /// [`pick`](Self::pick) through section box `cut`, whichever box the mesh was made under.
    pub fn pick_cut(&self, cam: &Camera, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>, x: f64, y: f64) -> Option<Hit> {
        self.pick_capped(cam, tints, cut, None, (x, y))
    }

    /// What the picture shows through `cut`, including the caps actually drawn with it.
    pub fn pick_capped(
        &self,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        cut: Option<(P3, P3)>,
        caps: Option<&CapPicker>,
        at: (f64, f64),
    ) -> Option<Hit> {
        self.seen(cam, tints, cut, caps, at).map(|(hit, _)| hit).filter(|h| !crate::link::is_linked(h.id))
    }

    /// The surface the line of sight through pixel `(x, y)` meets where the picture shows it, as
    /// [`Scene::surface_in`](super::Scene::surface_in) finds it in the processor's picture: a triangle's, or a level's plane where
    /// what [`pick`](Self::pick) finds is the level's mark.
    pub fn surface(&self, cam: &Camera, tints: &[(Id, Rgb)], x: f64, y: f64) -> Option<Surface> {
        self.surface_cut(cam, tints, self.section_box, x, y)
    }

    /// [`surface`](Self::surface) through section box `cut`, whichever box the mesh was made under.
    pub fn surface_cut(&self, cam: &Camera, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>, x: f64, y: f64) -> Option<Surface> {
        self.surface_capped(cam, tints, cut, None, (x, y))
    }

    /// The picked surface of the picture, including its displayed caps.
    pub fn surface_capped(
        &self,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        cut: Option<(P3, P3)>,
        caps: Option<&CapPicker>,
        at: (f64, f64),
    ) -> Option<Surface> {
        match self.seen(cam, tints, cut, caps, at)? {
            (hit, Some(p)) => surface_of(cam, at, hit.id, &p),
            (hit, None) => on_level(&self.levels, cam, at, hit.id),
        }
    }

    /// What the picture through section box `cut` shows at pixel `(x, y)`, linked or not, and the triangle it is as the picture
    /// places it (none for a level's mark, a scan's point or a wireframe's line).
    fn seen(
        &self,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        cut: Option<(P3, P3)>,
        caps: Option<&CapPicker>,
        (x, y): (f64, f64),
    ) -> Option<(Hit, Option<[P3; 3]>)> {
        let (w, h) = (f64::from(cam.width), f64::from(cam.height));
        if !(x >= 0.0 && y >= 0.0 && x < w && y < h) {
            return None;
        }
        if self.wireframe {
            return self.pick_wire(cam, tints, cut, (x.floor() as i64, y.floor() as i64)).map(|hit| (hit, None));
        }
        let centre = (x.floor() + 0.5, y.floor() + 0.5);
        let found = self.nearest(cam, cut, centre);
        self.seen_found(cam, tints, cut, caps, centre, found, &self.strokes)
    }

    /// What the picture shows at the centre of a pixel from the opaque and see-through candidates found for it, adding the
    /// caps drawn there, model lines `strokes` (this mesh's, or a patch's over it) and the levels' marks over them.
    #[allow(clippy::too_many_arguments)]
    fn seen_found<'s>(
        &self,
        cam: &Camera,
        tints: &[(Id, Rgb)],
        cut: Option<(P3, P3)>,
        caps: Option<&CapPicker>,
        centre: (f64, f64),
        (mut opaque, clear): (Found, Found),
        strokes: impl IntoIterator<Item = &'s (Id, [P3; 2], Rgb)>,
    ) -> Option<(Hit, Option<[P3; 3]>)> {
        // The card draws caps after its opaque surfaces against the same depth buffer.
        if let Some(cap) = caps.filter(|_| cut.is_some()).and_then(|caps| caps.nearest(cam, centre))
            && opaque.is_none_or(|(depth, ..)| cap.0 > depth)
        {
            opaque = Some(cap);
        }
        // A level's mark is hidden by what is opaque only, as the processor's are.
        let behind = opaque.map_or(f64::NEG_INFINITY, |(z, ..)| f64::from(z));
        // A surface seen through shows where it is nearer than anything opaque.
        let seen = clear.filter(|(z, ..)| opaque.is_none_or(|(d, ..)| *z > d)).or(opaque);
        let mut hit = seen.map(|(_, hit, tri)| (hit, tri));
        // A model line (FE-15) is hidden by what is opaque only, and drawn before the marks, as the processor's are.
        for (id, ends, _) in strokes {
            let Some(line) = super::projected_stroke(cam, cut, None, *ends) else { continue };
            let on_line = covers(line, 1, centre);
            if on_line.is_some_and(|z| behind <= z + cam.slack(1.5, z)) {
                hit = Some((Hit { id: *id, face: "" }, None));
            }
        }
        for marks in self.marks_cut(cam, tints, cut) {
            let at = P2(centre.0, centre.1);
            let on_line = marks.lines.iter().find_map(|([a, b], wide)| covers((cam.project(*a), cam.project(*b)), *wide, centre));
            let head: Vec<_> = marks.head.iter().map(|p| cam.project(*p)).collect();
            let ring: Vec<P2> = head.iter().map(|(x, y, _)| P2(*x, *y)).collect();
            let whole = ring.iter().all(|q| q.0.is_finite() && q.1.is_finite());
            let on_head = (whole && geom::contains(&ring, at)).then(|| head.iter().map(|p| p.2).sum::<f64>() / 4.0);
            if on_line.or(on_head).is_some_and(|z| behind <= z + cam.slack(1.5, z)) {
                hit = Some((Hit { id: marks.id, face: "" }, None));
            }
        }
        hit
    }

    /// The line a wireframe's pixel `at` picks: of those drawn within two pixels of it, the last drawn, what is tinted being
    /// drawn after the rest, as the processor's picture finds it.
    fn pick_wire(&self, cam: &Camera, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>, at: (i64, i64)) -> Option<Hit> {
        let size = (cam.width.clamp(1, super::MAX_SIDE) as usize, cam.height.clamp(1, super::MAX_SIDE) as usize);
        let centre = (at.0 as f64 + 0.5, at.1 as f64 + 0.5);
        let project = cam.projector();
        // Two pixels and the one a line's point is floored in.
        let misses = |b: (P3, P3)| outside(&project, b, centre, 3.0);
        let owner = |w: &Wire| self.owners.get(w.owner.checked_sub(1)? as usize);
        let tinted = |id: Id| tints.iter().any(|(t, _)| *t == id);
        // A model line (FE-15) is drawn after every edge, the selected last, and picks within two pixels as an edge does: the
        // last drawn of those that reach the pixel is what it picks.
        let reaches = |ends: [P3; 2]| {
            super::wire_line(cam, cut, ends, size)
                .is_some_and(|(p, q)| super::wire_pixels(p, q).any(|(px, py)| (px - at.0).abs() <= 2 && (py - at.1).abs() <= 2))
        };
        for selected in [true, false] {
            if let Some((id, ..)) = self.strokes.iter().rev().filter(|(id, ..)| tinted(*id) == selected).find(|(_, e, _)| reaches(*e)) {
                return Some(Hit { id: *id, face: "" });
            }
        }
        let mut best: Option<(bool, usize)> = None;
        self.bvh().walk(&|n| (n.lo, n.hi), &misses, &mut |i| {
            let Some(wire) = self.wires.get(i) else { return };
            let key = (owner(wire).is_some_and(|o| tinted(o.id)), i);
            if best.is_some_and(|b| b >= key) {
                return;
            }
            let Some((p, q)) = super::wire_line(cam, cut, wire.ends, size) else { return };
            if super::wire_pixels(p, q).any(|(px, py)| (px - at.0).abs() <= 2 && (py - at.1).abs() <= 2) {
                best = Some(key);
            }
        });
        let wire = self.wires.get(best?.1)?;
        Some(Hit { id: owner(wire)?.id, face: wire.face })
    }

    /// The point of the model's surface the picture through `cam` shows at pixel `(x, y)`: the nearest surface there, seen
    /// through as `pick` sees it. None where there's nothing, and in a wireframe, which has no surfaces.
    pub fn point(&self, cam: &Camera, x: f64, y: f64) -> Option<P3> {
        let (w, h) = (f64::from(cam.width), f64::from(cam.height));
        if self.wireframe || !(x >= 0.0 && y >= 0.0 && x < w && y < h) {
            return None;
        }
        let centre = (x.floor() + 0.5, y.floor() + 0.5);
        let (opaque, clear) = self.nearest(cam, self.section_box, centre);
        let seen = clear.filter(|(z, ..)| opaque.is_none_or(|(d, ..)| *z > d)).or(opaque);
        seen.map(|(z, ..)| cam.at_depth(centre, f64::from(z)))
    }

    /// The nearest opaque triangle covering the centre of a pixel, and the nearest seen through, as the CPU's rasterizer finds
    /// them: how near, as an f32 as it keeps it, what it is and its triangle as placed (none for a scan's point). The first of
    /// triangles as near, in the scene, wins.
    fn nearest(&self, cam: &Camera, cut: Option<(P3, P3)>, at: (f64, f64)) -> (Found, Found) {
        self.nearest_except(cam, cut, at, &BTreeSet::new())
    }

    /// [`nearest`](Self::nearest), skipping the triangles, copies and dots of the elements in `except`.
    fn nearest_except(&self, cam: &Camera, cut: Option<(P3, P3)>, (x, y): (f64, f64), except: &BTreeSet<Id>) -> (Found, Found) {
        let bvh = self.bvh();
        // Opaque, then seen through.
        let mut found: [Candidate; 2] = [None, None];
        let project = cam.projector();
        // What the section box keeps, asked as the processor's picture asks it.
        let cut = cut.map(|b| Boxed::new(cam, b));
        let misses = |b: (P3, P3)| outside(&project, b, (x, y), 1e-6);
        let mut test = |p: &[P3; 3], clear: bool, key: usize, hit: Hit| {
            if cut.as_ref().is_some_and(|k| k.misses_corners(p)) {
                return;
            }
            // In front of the eye, as the processor cuts it.
            let (parts, count) = project.in_front(p);
            for part in parts.iter().take(count) {
                let Some(z) = geom::depth_at(weighed(p, part).map(|q| project.at(q)), (x, y)) else { continue };
                if cut.as_ref().is_some_and(|k| !k.keeps(x, y, z)) {
                    continue;
                }
                let z = z as f32;
                let found = &mut found[usize::from(clear)];
                if found.is_none_or(|(d, j, ..)| z > d || z == d && key < j) {
                    *found = Some((z, key, hit, Some(*p)));
                }
            }
        };
        let own = self.tris.len();
        bvh.walk(&|n| (n.lo, n.hi), &misses, &mut |i| {
            if let Some(t) = self.tris.get(i) {
                if !except.contains(&t.id) {
                    test(&t.p, t.clear, t.key as usize, t.hit());
                }
            } else if let Some(copy) = i.checked_sub(own).and_then(|k| self.copies.get(k))
                && !except.contains(&copy.place.owner)
                && let Some(local) = self.locals.get(copy.shape)
            {
                // Its shape's hierarchy, each box placed as the copy is.
                let placed = |n: &Node| {
                    let [lo, hi] = copy.place.bounds([n.lo, n.hi]);
                    (lo, hi)
                };
                local.bvh().walk(&placed, &misses, &mut |k| {
                    if let Some(t) = local.tris.get(k) {
                        let hit = Hit { id: copy.place.owner, face: local.faces.get(k).copied().unwrap_or("") };
                        let (clear, key) = (local.clear.get(k).copied().unwrap_or(false), local.keys.get(k).copied().unwrap_or(k));
                        test(&t.map(|q| copy.place.place(q)), clear, copy.key + key, hit);
                    }
                });
            }
        });
        // The points, drawn after the opaque surfaces and hiding as they do: where one is nearer than all of them, the first of
        // those as near. A dot reaches a pixel and a half from its point.
        let size = (cam.width.clamp(1, super::MAX_SIDE) as usize, cam.height.clamp(1, super::MAX_SIDE) as usize);
        let pixel = (x.floor() as i64, y.floor() as i64);
        // Opaque, then seen through.
        let mut points: [Option<(f32, usize)>; 2] = [None, None];
        let near_dot = |b: (P3, P3)| outside(&project, b, (x, y), 2.0);
        self.dot_bvh().walk(&|n| (n.lo, n.hi), &near_dot, &mut |i| {
            let Some(dot) = self.dots.get(i).filter(|d| cut.as_ref().is_none_or(|k| k.holds(d.at))) else { return };
            if let Some(owner) = dot.owner.checked_sub(1).and_then(|k| self.owners.get(k as usize))
                && except.contains(&owner.id)
            {
                return;
            }
            let seen = project.at(dot.at);
            let Some((x0, y0)) = super::dot_at(seen, size) else { return };
            let wide = super::DOT as i64;
            if (x0..x0 + wide).contains(&pixel.0) && (y0..y0 + wide).contains(&pixel.1) {
                let z = seen.2 as f32;
                let point = &mut points[usize::from(i >= self.clear_dots_from)];
                if point.is_none_or(|(d, j)| z > d || z == d && i < j) {
                    *point = Some((z, i));
                }
            }
        });
        for (k, point) in points.into_iter().enumerate() {
            if let Some((z, i)) = point.filter(|(z, _)| found[k].is_none_or(|(d, ..)| *z > d))
                && let Some(id) = self.dots.get(i).and_then(|d| self.owners.get(d.owner.checked_sub(1)? as usize))
            {
                found[k] = Some((z, usize::MAX, Hit { id: id.id, face: "" }, None));
            }
        }
        let hit = |f: Option<(f32, usize, Hit, Option<[P3; 3]>)>| f.map(|(z, _, hit, tri)| (z, hit, tri));
        (hit(found[0]), hit(found[1]))
    }
}

/// Whether the pixel at `(x, y)` is further than `margin` outside a box's picture, which is inside the rectangle its corners
/// make where all of it is in front of the eye.
pub(super) fn outside(project: &super::Projector, (lo, hi): (P3, P3), (x, y): (f64, f64), margin: f64) -> bool {
    let corners = (0..8).map(|k| [0, 1, 2].map(|a| if k >> a & 1 == 0 { lo[a] } else { hi[a] }));
    if !corners.clone().all(|p| project.ahead(p) >= NEAR) {
        return false;
    }
    let (lo, hi) = corners.map(|p| project.at(p)).fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), (cx, cy, _)| {
        (P2(lo.0.min(cx), lo.1.min(cy)), P2(hi.0.max(cx), hi.1.max(cy)))
    });
    x < lo.0 - margin || x > hi.0 + margin || y < lo.1 - margin || y > hi.1 + margin
}

/// How near the camera a line from `a` to `b` (each a pixel and its nearness) is where it covers the pixel whose centre is
/// `(x, y)`, drawn `wide` pixels wide as the picture's `outline` does: a sample of it, one to the pixel along its longer side,
/// stamps the pixels within `wide / 2` of it, so the pixel is covered where a sample lies within that of its centre.
fn covers((a, b): ((f64, f64, f64), (f64, f64, f64)), wide: u8, (x, y): (f64, f64)) -> Option<f64> {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil();
    if !steps.is_finite() || steps > 4.0 * f64::from(super::MAX_SIDE) {
        return None;
    }
    let steps = steps.max(1.0);
    let half = f64::from(wide) / 2.0;
    // The samples whose longer-side coordinate is within `half` of the centre's.
    let (along, at, step) =
        if (b.0 - a.0).abs() >= (b.1 - a.1).abs() { (a.0, x, (b.0 - a.0) / steps) } else { (a.1, y, (b.1 - a.1) / steps) };
    let (first, last) = if step.abs() < 1e-12 {
        (0.0, steps)
    } else {
        let (i, j) = ((at - half - along) / step, (at + half - along) / step);
        (i.min(j).floor().max(0.0), i.max(j).ceil().min(steps))
    };
    (first as u64..=last as u64).find_map(|i| {
        let t = i as f64 / steps;
        let (sx, sy, sz) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        let inside = |s: f64, c: f64| s >= c - half && s < c + half;
        (inside(sx, x) && inside(sy, y)).then_some(sz)
    })
}

impl Bvh {
    pub(super) fn empty() -> Bvh {
        Bvh { nodes: Vec::new(), order: Vec::new() }
    }

    /// The hierarchy over `boxes`; none when `cancelled`. Made on the render threads where it is big, node for node the one
    /// made on one thread: each node's place is known from how many it holds ([`Bvh::nodes_for`]), so the two halves of a node
    /// are made apart, each into its own places.
    pub(super) fn over(boxes: &[(P3, P3)], cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Bvh> {
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let empty = Node { lo: [0.0; 3], hi: [0.0; 3], first: 0, count: 0, children: None };
        let mut nodes: Vec<Node> = (0..if boxes.is_empty() { 0 } else { Self::nodes_for(boxes.len()) }).map(|_| empty.clone()).collect();
        if !boxes.is_empty() {
            let pool = (boxes.len() >= Self::APART).then(super::render_pool).flatten();
            let made = match pool {
                Some(pool) => pool.install(|| Self::build(boxes, &mut nodes, &mut order, 0, 0, true, cancelled)),
                None => Self::build(boxes, &mut nodes, &mut order, 0, 0, false, cancelled),
            };
            made?;
        }
        Some(Bvh { nodes, order })
    }

    /// The fewest items whose node's two halves are made on two threads.
    const APART: usize = 16_384;

    /// How many nodes a node over `count` items has, itself and all under it.
    fn nodes_for(count: usize) -> usize {
        Self::nodes_for_two(count).0
    }

    /// [`Bvh::nodes_for`] `n` items and `n + 1`, from those for half as many: a step for each halving.
    fn nodes_for_two(n: usize) -> (usize, usize) {
        if n < 8 {
            return (1, 1);
        }
        if n == 8 {
            // Nine split into four and five.
            return (1, 3);
        }
        let (a, b) = Self::nodes_for_two(n / 2);
        if n.is_multiple_of(2) { (1 + 2 * a, 1 + a + b) } else { (1 + a + b, 1 + 2 * b) }
    }

    /// The node over `order` (which starts at `first` of the whole order), split in two at the middle of its longest side
    /// while it holds more than 8, into `nodes` (which starts at node `at`): it first, then its first half's nodes, then its
    /// second's.
    fn build(
        boxes: &[(P3, P3)],
        nodes: &mut [Node],
        order: &mut [usize],
        first: usize,
        at: usize,
        apart: bool,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<()> {
        if cancelled() {
            return None;
        }
        let count = order.len();
        let corners = order.iter().filter_map(|&i| boxes.get(i)).flat_map(|(lo, hi)| [lo, hi]);
        let (lo, hi) = bounds(corners).unwrap_or(([0.0; 3], [0.0; 3]));
        let (node, below) = nodes.split_first_mut()?;
        *node = Node { lo, hi, first, count, children: None };
        if count > 8 {
            let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap_or(0);
            let centre = |i: usize| boxes.get(i).map_or(0.0, |(lo, hi)| lo[axis] + hi[axis]);
            order.select_nth_unstable_by(count / 2, |&a, &b| centre(a).total_cmp(&centre(b)).then(a.cmp(&b)));
            let half = count / 2;
            let left = Self::nodes_for(half);
            node.children = Some([at + 1, at + 1 + left]);
            let (low, high) = order.split_at_mut(half);
            let (low_nodes, high_nodes) = below.split_at_mut(left);
            let low_half = |n: &mut [Node], o: &mut [usize]| Self::build(boxes, n, o, first, at + 1, apart, cancelled);
            let high_half = |n: &mut [Node], o: &mut [usize]| Self::build(boxes, n, o, first + half, at + 1 + left, apart, cancelled);
            if apart && count >= Self::APART {
                let (a, b) = rayon::join(|| low_half(low_nodes, low), || high_half(high_nodes, high));
                a?;
                b?;
            } else {
                low_half(low_nodes, low)?;
                high_half(high_nodes, high)?;
            }
        }
        Some(())
    }

    /// Each item in a leaf whose box, as `bounds` gives it, the pixel isn't outside of (`misses`).
    /// The items in leaves `reach` says a line of sight reaches, nearest first: `reach` gives how near a box may come (none where
    /// the line misses it), and `leaf` takes an item and gives how near the nearest found yet is, or none to stop. A box no
    /// nearer than that is left, so a line of sight through a big model meets only what is in front.
    pub(super) fn walk_nearest(
        &self,
        bounds: &dyn Fn(&Node) -> (P3, P3),
        reach: &dyn Fn((P3, P3)) -> Option<f64>,
        leaf: &mut dyn FnMut(usize) -> Option<f64>,
    ) {
        struct Near(f64, usize);
        impl PartialEq for Near {
            fn eq(&self, other: &Self) -> bool {
                self.cmp(other) == std::cmp::Ordering::Equal
            }
        }
        impl Eq for Near {}
        impl PartialOrd for Near {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for Near {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.0.total_cmp(&other.0).then(other.1.cmp(&self.1))
            }
        }
        let mut best = f64::NEG_INFINITY;
        let mut queue = std::collections::BinaryHeap::new();
        if let Some(z) = self.nodes.first().and_then(|n| reach(bounds(n))) {
            queue.push(Near(z, 0));
        }
        // A little slack, as a triangle's nearness at a pixel is weighed from its corners'.
        let beaten = |z: f64, best: f64| z < best - 1e-9 * (1.0 + best.abs());
        while let Some(Near(z, n)) = queue.pop() {
            if beaten(z, best) {
                break;
            }
            let Some(node) = self.nodes.get(n) else { continue };
            if let Some(children) = node.children {
                for c in children {
                    if let Some(z) = self.nodes.get(c).and_then(|n| reach(bounds(n))).filter(|z| !beaten(*z, best)) {
                        queue.push(Near(z, c));
                    }
                }
                continue;
            }
            for &i in self.order.get(node.first..node.first + node.count).unwrap_or_default() {
                let Some(z) = leaf(i) else { return };
                best = best.max(z);
            }
        }
    }

    pub(super) fn walk(&self, bounds: &dyn Fn(&Node) -> (P3, P3), misses: &dyn Fn((P3, P3)) -> bool, leaf: &mut dyn FnMut(usize)) {
        let mut stack = if self.nodes.is_empty() { Vec::new() } else { vec![0usize] };
        while let Some(n) = stack.pop() {
            let Some(node) = self.nodes.get(n) else { continue };
            if misses(bounds(node)) {
                continue;
            }
            if let Some(children) = node.children {
                stack.extend(children);
                continue;
            }
            for &i in self.order.get(node.first..node.first + node.count).unwrap_or_default() {
                leaf(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::view3d::{AZIMUTH, ELEVATION};
    use serde_json::json;

    fn sample() -> Session {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        s
    }

    /// That `a` and `b` are the same mesh, to the bit: what the card draws, what picks and what stands in.
    fn same_mesh(a: &Mesh, b: &Mesh, what: &str) {
        assert_eq!((a.origin, a.radius, a.clear_from), (b.origin, b.radius, b.clear_from), "{what}: origin, radius, clear_from");
        assert!(a.vertices == b.vertices, "{what}: vertices");
        assert!(a.shape_vertices == b.shape_vertices, "{what}: shape vertices");
        assert!(a.shapes == b.shapes && a.instances == b.instances, "{what}: shapes and copies");
        assert!(a.instance_planes == b.instance_planes, "{what}: copies' planes");
        assert!(a.owners == b.owners, "{what}: owners");
        assert!(a.skins == b.skins && a.texels == b.texels, "{what}: textures");
        assert!(a.groups == b.groups && a.cube == b.cube && a.cube_planes == b.cube_planes, "{what}: groups");
        assert!(a.dots == b.dots && a.wires == b.wires, "{what}: dots and wires");
        assert!(a.group_spheres == b.group_spheres && a.copy_spheres == b.copy_spheres, "{what}: spheres");
        let picks = |m: &Mesh| m.tris.iter().map(|t| (t.p, t.hit(), t.clear, t.key)).collect::<Vec<_>>();
        assert!(picks(a) == picks(b), "{what}: what picks");
        let copies = |m: &Mesh| m.copies.iter().map(|c| (c.place.owner, c.place.at, c.shape, c.key)).collect::<Vec<_>>();
        assert!(copies(a) == copies(b), "{what}: copies picked");
        let locals =
            |m: &Mesh| m.locals.iter().map(|l| (l.tris.clone(), l.faces.clone(), l.keys.clone(), l.clear.clone())).collect::<Vec<_>>();
        assert!(locals(a) == locals(b), "{what}: shapes picked");
    }

    /// The mesh made on the render threads is the one made on one, in every style and through a view that hides and paints.
    #[test]
    fn a_mesh_made_on_many_threads_is_the_one_made_on_one() {
        let mut s = Session::new();
        s.execute("tower", &json!({"storeys": 2, "plate": "small"})).unwrap();
        let scene = Scene::new(&s.model);
        assert!(scene.tris.len() >= 65_536, "big enough for the threads: {}", scene.tris.len());
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let steps = [
            ("shaded", json!({})),
            ("walls see-through", json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})),
            ("doors hidden", json!({"view": "{3D}", "hide": ["doors"]})),
            ("hidden line", json!({"style": "hidden_line"})),
            ("wireframe", json!({"style": "wireframe"})),
        ];
        for (what, p) in steps {
            match what {
                "shaded" => {}
                "hidden line" | "wireframe" => {
                    s.execute("visual_style", &p).unwrap();
                }
                _ => {
                    s.execute("graphics", &p).unwrap();
                }
            }
            let look = Look::of_3d(&s.model);
            let one = Mesh::build_on(&scene, &look, &|| false, true, None).unwrap().unwrap();
            let many = Mesh::build_on(&scene, &look, &|| false, true, Some(&pool)).unwrap().unwrap();
            same_mesh(&one, &many, what);
            assert!(Mesh::build_on(&scene, &look, &|| true, true, Some(&pool)).unwrap().is_none(), "{what}: abandoned");
        }
    }

    #[test]
    fn a_hierarchy_made_on_many_threads_is_node_for_node_the_one_made_on_one() {
        fn direct(n: usize) -> usize {
            if n > 8 { 1 + direct(n / 2) + direct(n - n / 2) } else { 1 }
        }
        for n in (0..2000).chain([16_383, 16_384, 16_385, 100_001]) {
            assert_eq!(Bvh::nodes_for(n), direct(n), "{n} items");
        }
        // Boxes in a jumble, many alike so ties are broken by place.
        let boxes: Vec<(P3, P3)> = (0..70_001u64)
            .map(|i| {
                let h = i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
                let p = [(h % 997) as f64, (h / 997 % 89) as f64, (i % 7) as f64];
                (p, p.map(|v| v + (h % 5) as f64))
            })
            .collect();
        let one = {
            let mut order: Vec<usize> = (0..boxes.len()).collect();
            let empty = Node { lo: [0.0; 3], hi: [0.0; 3], first: 0, count: 0, children: None };
            let mut nodes = vec![empty; Bvh::nodes_for(boxes.len())];
            Bvh::build(&boxes, &mut nodes, &mut order, 0, 0, false, &|| false).unwrap();
            Bvh { nodes, order }
        };
        let many = Bvh::over(&boxes, &|| false).unwrap();
        assert!(one.nodes == many.nodes && one.order == many.order, "the same hierarchy");
        assert!(Bvh::over(&boxes, &|| true).is_none(), "abandoned");
    }

    #[test]
    fn mesh_picking_uses_the_caps_in_the_drawn_snapshot_at_their_depth() {
        let mut s = Session::new();
        for (name, profile, cut) in [
            ("Enclosing prism", json!([[-500, -500], [500, -500], [500, 500], [-500, 500]]), true),
            ("Inner prism", json!([[150, 0], [350, 0], [350, 50], [150, 50]]), false),
        ] {
            s.execute(
                "family",
                &json!({"name":name,"types":{"A":{}},"options":{"cut_in_views":cut},"forms":[{"profile":profile,"to":1000}]}),
            )
            .unwrap();
        }
        let mut place = |family| s.execute("component", &json!({"family":family,"type":"A","at":[0,0]})).unwrap()["id"].as_u64().unwrap();
        let enclosing = place("Enclosing prism");
        let inner = place("Inner prism");
        let cut = Some(([-400., -300., 100.], [400., 300., 900.]));
        let look = Look::of_3d(&s.model).with_section_box(cut);
        let mesh = Mesh::new(&Scene::new(&s.model), &look).unwrap();
        let mut cam = Camera::at([0., -3000., 500.], [0., 0., 500.], 50., 400, 300);
        cam.lens = None;
        cam.scale = 0.3;
        let owner = |x: f64, caps: Option<&CapPicker>| {
            let (u, v, _) = cam.project([x, 0., 500.]);
            mesh.pick_capped(&cam, &[], cut, caps, (u, v)).map(|hit| hit.id)
        };
        assert_eq!(owner(0., None), None, "the uncapped mesh has no retained surface there");
        let caps = crate::view3d::CapSource::new(&s.model).caps_in(&s.model, None, &look);
        for (cap_y, covering) in [(300., inner), (-300., enclosing)] {
            let mut face = caps.clone();
            face.tris.retain(|t| t.p.iter().all(|p| (p[1] - cap_y).abs() < 1e-6));
            let pick = CapPicker::new(Arc::new(face), &|| false).unwrap();
            assert_eq!(owner(0., Some(&pick)), Some(enclosing));
            assert_eq!(owner(250., Some(&pick)), Some(covering), "the nearer of the cap and mesh is picked");
            let (u, v, _) = cam.project([0., 0., 500.]);
            let surface = mesh.surface_capped(&cam, &[], cut, Some(&pick), (u, v)).unwrap();
            assert!((surface.at[1] - cap_y).abs() < 1e-6, "the cap lies on the drawn box face");
        }
    }

    #[test]
    fn cancelled_mesh_and_picking_builds_publish_nothing_and_can_retry() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let calls = std::sync::atomic::AtomicI32::new(0);
        let cancel = || calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 > 2;
        assert!(Mesh::new_cancellable(&scene, &look, &cancel).unwrap().is_none());
        let mesh = Mesh::new(&scene, &look).unwrap();
        calls.store(0, std::sync::atomic::Ordering::Relaxed);
        assert!(!mesh.prepare_picking_cancellable(&cancel));
        assert!(mesh.bvh.get().is_none());
        assert!(mesh.prepare_picking_cancellable(&|| false));
        assert!(mesh.bvh.get().is_some());
    }

    /// Whether picking `s`'s 3D view through its mesh finds what the processor's picture shows, at every third pixel.
    fn picks_as_the_picture(s: &Session) {
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        picks_through(s, scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look));
    }

    /// Whether picking `s`'s 3D view through its mesh, seen through `cam`, finds what the processor's picture shows.
    fn picks_through(s: &Session, cam: Camera) {
        picks_tinted(s, cam, &[(s.model.levels().first().unwrap().0, Rgb(0, 120, 215))]);
    }

    /// [`picks_through`] with `tints`.
    fn picks_tinted(s: &Session, cam: Camera, tints: &[(Id, Rgb)]) {
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let image = scene.render_in(&cam, tints, &look);
        let (mut agree, mut total) = (0, 0);
        for y in (0..480).step_by(3) {
            for x in (0..640).step_by(3) {
                let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let cpu = image.pick(x, y).map(|id| Hit { id, face: image.face(x, y).unwrap_or("") });
                total += 1;
                // Where a level's mark is picked, the CPU has no face either.
                agree += usize::from(mesh.pick(&cam, tints, x, y) == cpu);
            }
        }
        assert_eq!(agree, total, "only {agree} of {total} pixels pick what the picture shows");
    }

    #[test]
    fn picking_the_mesh_finds_what_the_cpu_picture_shows() {
        picks_as_the_picture(&sample());
    }

    #[test]
    fn picking_the_mesh_in_perspective_finds_what_the_cpu_picture_shows_from_afar_and_from_within() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look);
        picks_through(&s, cam);
        // The eye inside the house, 1.6 m up, through a wide lens: what is behind it is cut away alike.
        picks_through(&s, crate::view3d::inside(&s.model, cam));
    }

    #[test]
    fn the_surface_under_a_pixel_is_the_same_through_the_mesh_as_the_picture_and_an_orbit_or_a_zoom_about_it_keeps_it_there() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let near = |a: P3, b: P3, d: f64| (0..3).all(|i| (a[i] - b[i]).abs() <= d);
        for cam in [flat, scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look)] {
            let image = scene.render_in(&cam, &[], &look);
            let (mut found, mut levels) = (0, 0);
            for y in (0..480).step_by(5) {
                for x in (0..640).step_by(5) {
                    let at = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    match (scene.surface_in(&image, &cam, at), mesh.surface(&cam, &[], at.0, at.1)) {
                        (Some(a), Some(b)) => {
                            assert_eq!(a.id, b.id, "at {at:?}");
                            assert!(near(a.at, b.at, 1e-3) && near(a.normal, b.normal, 1e-9), "{a:?} {b:?}");
                            found += 1;
                            levels += usize::from(s.model.level(a.id).is_some());
                            // The point is on the line of sight through the pixel, and its normal faces the camera.
                            let shown = |c: Camera| {
                                let (px, py, _) = c.project(a.at);
                                (px - at.0).abs() < 1e-6 && (py - at.1).abs() < 1e-6
                            };
                            assert!(shown(cam) && dot(a.normal, cam.toward(a.at)) > 0.0, "{a:?} at {at:?}");
                            assert!(shown(cam.orbit_about(30.0, -10.0, a.at)), "orbited about it, it stays at {at:?}");
                            assert!(shown(cam.zoom_about(1.7, a.at)) && shown(cam.zoom_about(0.4, a.at)), "zoomed toward it");
                        }
                        (None, None) => {}
                        other => panic!("at {at:?} the picture and the mesh differ: {other:?}"),
                    }
                }
            }
            assert!(found > 500 && levels > 0, "{found} surfaces, {levels} on a level's plane");
        }
    }

    #[test]
    fn a_stair_s_headroom_is_on_the_card_only_where_the_view_shows_it() {
        let mut s = Session::new();
        s.execute("stair", &json!({"start": [0, 0], "angle": 0, "width": 1000, "type": "Monolithic 150mm"})).unwrap();
        let count = |s: &Session| Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap().triangles();
        let hidden = count(&s);
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"stairheadroom": {"shown": true}}})).unwrap();
        assert!(count(&s) > hidden, "shown, its blocks are drawn too");
    }

    #[test]
    fn picking_through_what_the_view_sees_through_finds_what_the_cpu_picture_shows() {
        let mut s = sample();
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
        let mesh = Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap();
        assert!(mesh.clear_from > 0 && mesh.clear_from < mesh.vertices.len(), "opaque first, then the walls");
        let wall = mesh.owners.iter().find(|o| s.model.elements.get(o.id).is_some_and(|e| e.category() == "wall")).unwrap();
        assert_eq!(wall.transparency, 50);
        picks_as_the_picture(&s);
        // Everything seen through: nothing opaque to stand in front of.
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"floors": {"transparency": 80}, "roofs": {"transparency": 30}}}))
            .unwrap();
        picks_as_the_picture(&s);
    }

    /// Each copy of each shape, placed, against the flat mesh's own triangles of that element: the same count, owner, plane,
    /// colour and texture, the corners within a hundredth of a millimetre and the normals within a 16-bit fraction.
    fn copies_hold_the_flat_triangles(mesh: &Mesh, flat: &Mesh) {
        assert_eq!(mesh.triangles(), flat.triangles());
        assert_eq!(mesh.owners, flat.owners, "the owners numbered alike");
        assert!(flat.shapes.is_empty() && flat.instances.is_empty());
        for shape in &mesh.shapes {
            let local = &mesh.shape_vertices[shape.vertices.clone()];
            for inst in &mesh.instances[shape.instances.clone()] {
                // The flat mesh's opaque ones first, then those seen through: the shape's order.
                let own: Vec<&Vertex> = flat.vertices.iter().filter(|v| v.owner == inst.owner).collect();
                let clear = flat.vertices.iter().filter(|v| inst.clear_owner != 0 && v.owner == inst.clear_owner);
                let own: Vec<&Vertex> = own.into_iter().chain(clear).collect();
                assert_eq!(own.len(), local.len());
                let [a, b, c] = inst.axes;
                let turn = |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| v[0] * a[i] + v[1] * b[i] + v[2] * c[i]) };
                let w = |v: [f32; 3]| 1.0 / (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
                let normal = |n: [f32; 3]| {
                    let v = turn([n[0] * w(a), n[1] * w(b), n[2] * w(c)]);
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    v.map(|x| x / l)
                };
                for (k, (l, f)) in local.iter().zip(own).enumerate() {
                    let p = turn(l.position);
                    let plane = mesh.instance_planes[inst.planes as usize + k / 3];
                    assert!((0..3).all(|i| (p[i] + inst.at[i] - f.position[i]).abs() < 0.01), "{k}: {p:?} {:?}", f.position);
                    assert!(
                        (0..3).all(|i| (normal(l.normal)[i] - f.normal[i]).abs() < 1e-4 && (normal(l.face)[i] - f.face[i]).abs() < 1e-4)
                    );
                    assert_eq!((l.color, l.tex, plane), (f.color, f.tex, f.plane));
                }
            }
        }
    }

    #[test]
    fn the_sample_s_chairs_are_one_shape_placed_again_and_again() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        assert!(mesh.shapes.iter().any(|sh| sh.instances.len() >= 4), "{:?}", mesh.shapes);
        let components = s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Component(_))).count();
        assert_eq!(mesh.instances.len(), components, "every component a copy");
        assert!(mesh.vertices.len() < flat.vertices.len());
        copies_hold_the_flat_triangles(&mesh, &flat);
    }

    /// The sample with three lamps: a frame, and a lens seen through.
    fn with_lamps() -> Session {
        let mut s = sample();
        s.execute("material", &json!({"name": "Lens", "color": [250, 250, 230], "transparency": 60})).unwrap();
        s.execute(
            "family",
            &json!({"name": "Lamp", "types": {"A": {}}, "forms": [
                {"profile": [[0,0],[600,0],[600,600],[0,600]], "from": 2400, "to": 2500, "material": "Concrete"},
                {"profile": [[50,50],[550,50],[550,550],[50,550]], "from": 2300, "to": 2400, "material": "Lens"}]}),
        )
        .unwrap();
        for (x, angle) in [(2000, 0), (5000, 30), (8000, 90)] {
            s.execute("component", &json!({"family": "Lamp", "at": [x, 3000], "angle": angle})).unwrap();
        }
        s
    }

    #[test]
    fn a_copy_seen_through_in_part_is_a_copy_with_two_owners() {
        let s = with_lamps();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let lamps: Vec<&Instance> = mesh.instances.iter().filter(|i| i.clear_owner != 0).collect();
        assert_eq!(lamps.len(), 3);
        let shape = mesh.shapes.iter().find(|sh| sh.instances.len() == 3 && sh.clear_from < sh.vertices.end).unwrap();
        assert!(shape.clear_from > shape.vertices.start, "the frame first, then the lens");
        assert!(lamps.iter().all(|l| mesh.owners[l.clear_owner as usize - 1].transparency == 60));
        copies_hold_the_flat_triangles(&mesh, &flat);
        picks_as_the_picture(&s);
    }

    #[test]
    fn a_painted_or_hidden_copy_is_drawn_of_its_own() {
        let mut s = sample();
        let chairs: Vec<Id> = s
            .model
            .elements
            .iter()
            .filter(|(_, e)| matches!(e, crate::model::Element::Component(c) if c.family == "Chair"))
            .map(|(id, _)| *id)
            .collect();
        s.execute("material", &json!({"name": "Test paint", "color": [90, 120, 150]})).unwrap();
        s.execute("paint", &json!({"id": chairs[1], "face": "all", "material": "Test paint"})).unwrap();
        s.execute("graphics", &json!({"view": "{3D}", "elements": {chairs[2].to_string(): {"transparency": 40}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let copy_of = |id: Id| mesh.instances.iter().any(|i| mesh.owners[i.owner as usize - 1].id == id);
        assert!(copy_of(chairs[0]) && !copy_of(chairs[1]), "the painted chair is its own");
        assert!(!copy_of(chairs[2]), "and the one seen through, which its shape isn't");
        copies_hold_the_flat_triangles(&mesh, &flat);
        picks_as_the_picture(&s);
    }

    /// The sample with round runs of two materials: level, sloped, upright and at an angle in plan.
    pub(crate) fn with_runs() -> Session {
        let mut s = sample();
        for (command, points, offset, end) in [
            ("pipe", [[1000, 1000], [7000, 1000]], 2600, 2600),
            ("pipe", [[1000, 2000], [6000, 5000]], 2700, 2200),
            ("pipe", [[3000, 3000], [3000, 3000]], 0, 2800),
            ("conduit", [[1000, 4000], [8000, 4000]], 2900, 2900),
            ("conduit", [[2000, 6000], [2000, 1000]], 2800, 2500),
        ] {
            s.execute(command, &json!({"points": points, "offset": offset, "end_offset": end})).unwrap();
        }
        s
    }

    #[test]
    fn round_runs_are_one_tube_placed_stretched_and_turned() {
        let mut s = with_runs();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let copy_of = |id: Id| mesh.instances.iter().any(|i| mesh.owners[i.owner as usize - 1].id == id);
        let runs: Vec<Id> =
            s.model.elements.iter().filter(|(_, e)| matches!(e.category(), "pipe" | "conduit")).map(|(id, _)| *id).collect();
        assert_eq!(runs.len(), 5);
        assert!(runs.iter().all(|id| copy_of(*id)), "every round run a copy");
        let tube = 3 * 4 * crate::runs::SIDES;
        // The view is at Fine: one hollow tube for the three pipes, and one for the two conduits, of another system and wall.
        let of_runs = |n: usize| mesh.shapes.iter().filter(|sh| sh.vertices.len() == n).map(|sh| sh.instances.len()).collect::<Vec<_>>();
        let mut hollow = of_runs(2 * tube);
        hollow.sort_unstable();
        assert_eq!((hollow, of_runs(tube)), (vec![2, 3], vec![]), "{:?}", mesh.shapes);
        // At Medium they are solid: one tube each.
        s.execute("detail", &json!({"view": "{3D}", "detail": "medium"})).unwrap();
        let medium = Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap();
        let mut solid: Vec<usize> = medium.shapes.iter().filter(|sh| sh.vertices.len() == tube).map(|sh| sh.instances.len()).collect();
        solid.sort_unstable();
        assert_eq!(solid, [2, 3], "{:?}", medium.shapes);
        assert!(medium.shapes.iter().all(|sh| sh.vertices.len() != 2 * tube), "no hollow one: {:?}", medium.shapes);
        copies_hold_the_flat_triangles(&mesh, &flat);
        picks_as_the_picture(&s);
    }

    /// The sample with two curtain walls of one pattern, one square to the axes and one at an angle.
    pub(crate) fn with_curtain_walls() -> Session {
        let mut s = sample();
        let curtain = json!({"columns": {"segments": [1500]}, "rows": {"segments": [1000]}});
        s.execute("type", &json!({"category": "wall", "name": "Facade", "curtain": curtain})).unwrap();
        s.execute("wall", &json!({"points": [[0, -9000], [15000, -9000]], "type": "Facade"})).unwrap();
        s.execute("wall", &json!({"points": [[0, -12000], [12000, -21000]], "type": "Facade"})).unwrap();
        s
    }

    #[test]
    fn a_curtain_wall_s_like_parts_are_shapes_placed_again_and_again() {
        let s = with_curtain_walls();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let walls: Vec<(Id, usize)> = s
            .model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                crate::model::Element::Wall(w) if crate::curtain::pattern(&s.model, w).is_some() => {
                    Some((*id, crate::curtain::layout(&s.model, w).pieces().len()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(walls.len(), 2);
        for (id, parts) in &walls {
            assert!(*parts > 50, "{parts} pieces");
            let copies = mesh.instances.iter().filter(|i| mesh.owners[i.owner as usize - 1].id == *id).count();
            assert_eq!(copies, *parts, "every piece of wall {id} a copy");
        }
        // The two walls' whole panels and mullions are one set of shapes, whichever way each wall runs.
        let parts: usize = walls.iter().map(|(_, n)| n).sum();
        let shapes: usize = mesh.shapes.iter().filter(|sh| sh.instances.len() > 1).map(|sh| sh.instances.len()).sum();
        assert!(shapes >= parts, "{shapes} copies of {parts} parts in shapes shared");
        assert!(mesh.shapes.len() < parts / 4, "{} shapes for {parts} parts", mesh.shapes.len());
        assert_eq!(mesh.triangles(), flat.triangles());
        assert_eq!(mesh.owners, flat.owners, "the owners numbered alike");
        assert!(mesh.vertices.len() < flat.vertices.len());
        picks_as_the_picture(&s);
    }

    #[test]
    fn a_curtain_wall_s_mitred_bars_are_its_own_triangles_and_the_rest_copies() {
        let mut s = sample();
        let edge = json!({"type": "50 x 150", "join": "mitre"});
        let curtain = json!({
            "columns": {"segments": [1500]},
            "rows": {"segments": [1000]},
            "borders": {"left": edge, "right": edge, "bottom": edge, "top": edge},
        });
        s.execute("type", &json!({"category": "wall", "name": "Mitred", "curtain": curtain})).unwrap();
        s.execute("wall", &json!({"points": [[0, -9000], [15000, -9000]], "type": "Mitred"})).unwrap();
        let (id, w) = s
            .model
            .elements
            .iter()
            .find_map(|(id, e)| match e {
                crate::model::Element::Wall(w) if crate::curtain::pattern(&s.model, w).is_some() => Some((*id, w)),
                _ => None,
            })
            .unwrap();
        let l = crate::curtain::layout(&s.model, w);
        let mitred = l.parts.iter().filter(|p| l.shapes[p.shape as usize].face.is_some()).count();
        assert!(mitred > 0, "the wall's corners are mitred");
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let copies = mesh.instances.iter().filter(|i| mesh.owners[i.owner as usize - 1].id == id).count();
        assert_eq!(copies, l.pieces().len() - mitred);
        assert_eq!(mesh.triangles(), flat.triangles());
        picks_as_the_picture(&s);
    }

    #[test]
    fn a_big_curtain_wall_holds_its_shapes_once_on_the_card() {
        let mut s = Session::new();
        let curtain = json!({"columns": {"segments": [1500]}, "rows": {"segments": [1000]}});
        s.execute("type", &json!({"category": "wall", "name": "Facade", "curtain": curtain})).unwrap();
        s.execute("wall", &json!({"points": [[0, 0], [100000, 0]], "height": 100000, "type": "Facade"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        println!(
            "{} triangles: flat {} vertices, shared {} + {} of shapes, {} copies of {} shapes",
            mesh.triangles(),
            flat.vertices.len(),
            mesh.vertices.len(),
            mesh.shape_vertices.len(),
            mesh.instances.len(),
            mesh.shapes.len(),
        );
        assert_eq!(mesh.triangles(), flat.triangles());
        assert!((mesh.vertices.len() + mesh.shape_vertices.len()) * 100 < flat.vertices.len());
    }

    #[test]
    fn a_curtain_wall_s_glass_is_seen_through_as_a_copy() {
        let mut s = with_curtain_walls();
        s.execute("material", &json!({"name": "Clear", "color": [180, 220, 240], "transparency": 70})).unwrap();
        s.execute("type", &json!({"category": "curtainpanel", "name": "Glazed", "material": "Clear"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        let glass: Vec<&Instance> = mesh.instances.iter().filter(|i| i.clear_owner != 0).collect();
        assert!(glass.len() > 50, "{} panels seen through", glass.len());
        assert!(glass.iter().all(|g| mesh.owners[g.clear_owner as usize - 1].transparency == 70));
        assert_eq!(mesh.triangles(), flat.triangles());
        picks_as_the_picture(&s);
    }

    /// How many of the project's curtain panels and mullions there are.
    fn curtain_counts(s: &Session) -> (usize, usize) {
        let mut counts = (0, 0);
        for w in s.model.elements.values().filter_map(|e| if let crate::model::Element::Wall(w) = e { Some(w) } else { None }) {
            if crate::curtain::pattern(&s.model, w).is_some() {
                let l = crate::curtain::layout(&s.model, w);
                for piece in l.pieces() {
                    match l.shapes[l.parts[piece.first].shape as usize].kind {
                        crate::curtain::PartKind::Panel => counts.0 += 1,
                        crate::curtain::PartKind::Mullion => counts.1 += 1,
                    }
                }
            }
        }
        counts
    }

    #[test]
    fn a_view_hides_a_curtain_wall_s_panels_and_mullions_apart() {
        let mut s = with_curtain_walls();
        let (panels, mullions) = curtain_counts(&s);
        assert!(panels > 50 && mullions > 50);
        let drawn = |s: &Session| {
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
            assert_eq!(mesh.triangles(), flat.triangles());
            assert_eq!(mesh.triangles(), scene.shown(&look));
            picks_as_the_picture(s);
            mesh.triangles()
        };
        let hide = |s: &mut Session, panels: bool, mullions: bool| {
            let categories = json!({"curtainpanel": {"hidden": panels}, "mullion": {"hidden": mullions}});
            s.execute("graphics", &json!({"view": "{3D}", "categories": categories})).unwrap();
        };
        let all = drawn(&s);
        hide(&mut s, false, true);
        assert_eq!(drawn(&s), all - mullions * 12, "the mullions gone");
        hide(&mut s, true, false);
        assert_eq!(drawn(&s), all - panels * 12, "the panels gone");
        hide(&mut s, true, true);
        assert_eq!(drawn(&s), all - (panels + mullions) * 12, "both");
        // Under Walls: hiding them hides the parts, whatever the parts' rows say.
        hide(&mut s, false, false);
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"wall": {"hidden": true}}})).unwrap();
        let plain = drawn(&s);
        assert!(plain < all - (panels + mullions) * 12, "{plain} of {all}");
    }

    #[test]
    fn a_view_paints_a_curtain_wall_s_mullions_apart_from_its_panels_on_the_card_and_in_a_file() {
        let mut s = with_curtain_walls();
        let (panels, mullions) = curtain_counts(&s);
        let red = json!({"projection": {"fill": [200, 0, 0], "color": [0, 0, 200]}});
        let categories = json!({"mullion": red, "curtainpanel": {"transparency": 90}});
        s.execute("graphics", &json!({"view": "{3D}", "categories": categories})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let facets: Vec<_> = scene.facets(&look).collect();
        assert_eq!(facets.iter().filter(|f| f.color == Rgb(200, 0, 0)).count(), mullions * 12);
        assert!(facets.iter().filter(|f| f.clearness == 90).count() >= panels * 12);
        let (mesh, flat) = (Mesh::new(&scene, &look).unwrap(), Mesh::flat(&scene, &look).unwrap());
        assert_eq!(mesh.triangles(), flat.triangles());
        // A copy all seen through also holds an owner for what is opaque of it, of which it has none.
        assert!(flat.owners.iter().all(|o| mesh.owners.contains(o)), "every owner there");
        assert!(mesh.owners.iter().any(|o| o.edge == Rgb(0, 0, 200)), "the mullions' edges in their own colour");
        assert!(mesh.instances.iter().filter(|i| i.clear_owner != 0).count() >= panels, "the panels seen through, still copies");
        assert!(mesh.instances.len() >= panels + mullions, "painting them apart leaves them shapes");
        picks_as_the_picture(&s);
    }

    #[test]
    fn each_part_of_a_curtain_wall_has_its_own_faces_so_the_joints_show() {
        // No mullions: the panels stand edge to edge in one plane.
        let mut s = Session::new();
        let curtain = json!({"columns": {"segments": [1500]}, "rows": {"segments": [3000]}, "mullion": null});
        s.execute("type", &json!({"category": "wall", "name": "Bare", "curtain": curtain})).unwrap();
        s.execute("wall", &json!({"points": [[0, 0], [6000, 0]], "height": 3000, "type": "Bare"})).unwrap();
        let scene = Scene::new(&s.model);
        assert_eq!(scene.tris.len(), 4 * 12, "four panels");
        // In each box each face's two triangles are one plane, and no two boxes share one.
        for (k, a) in scene.planes.chunks(12).enumerate() {
            for pair in a.chunks(2) {
                assert_eq!(pair[0], pair[1], "a face's two triangles");
            }
            for b in scene.planes.chunks(12).skip(k + 1) {
                assert!(a.iter().all(|p| !b.contains(p)), "{a:?} {b:?}");
            }
        }
        // So a mitre and a butt of one material look different from the front.
        let front = |join: &str| {
            let mut s = Session::new();
            let edge = json!({"type": "50 x 150", "join": join});
            let curtain = json!({
                "columns": {"segments": [1500]},
                "rows": {"segments": [1000]},
                "borders": {"left": edge, "right": edge, "bottom": edge, "top": edge},
            });
            s.execute("type", &json!({"category": "wall", "name": "Edged", "curtain": curtain})).unwrap();
            s.execute("wall", &json!({"points": [[0, 0], [3000, 0]], "height": 2000, "type": "Edged"})).unwrap();
            let scene = Scene::new(&s.model);
            let cam = scene.fit_in(-90.0, 0.0, 800, 600, &Look::default());
            scene.render_in(&cam, &[], &Look::of_3d(&s.model)).rgba
        };
        assert_ne!(front("mitre"), front("butt"));
    }

    /// Where a card puts `d` (from the mesh's origin) in clip space, in f64: as `to_clip` in the shader.
    fn clip_of(mesh: &Mesh, cam: &Camera, d: P3) -> [f64; 4] {
        let view = mesh.view(cam);
        let f = |v: [f32; 3]| v.map(f64::from);
        let d = sub(d, f(view.target));
        let (x, y, z) = (dot(d, f(view.right)), dot(d, f(view.up)), dot(d, f(view.back)));
        let across = view.perspective.map_or(f64::from(view.scale), |p| f64::from(p.focal));
        let (sx, sy) = (2.0 * across / f64::from(cam.width), 2.0 * across / f64::from(cam.height));
        match view.perspective {
            Some(p) => {
                let ahead = f64::from(p.eye) - z;
                [x * sx, y * sy, f64::from(p.a) * ahead + f64::from(p.b), ahead]
            }
            None => [x * sx, y * sy, 0.5 + z * 0.5 / f64::from(view.depth), 1.0],
        }
    }

    /// Whether every one of `points` lies past the same side of the clip volume, so none of what they bound reaches a pixel.
    fn all_outside(clips: &[[f64; 4]]) -> bool {
        let sides: [fn(&[f64; 4]) -> bool; 6] =
            [|c| c[0] > c[3], |c| c[0] < -c[3], |c| c[1] > c[3], |c| c[1] < -c[3], |c| c[2] < 0.0, |c| c[2] > c[3]];
        sides.iter().any(|side| clips.iter().all(side))
    }

    #[test]
    fn groups_hold_what_is_drawn_in_order_and_a_view_leaves_out_only_what_it_cannot_see() {
        let s = with_runs();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let within = |g: &Group, p: P3| (0..3).all(|i| g.lo[i] - 1e-6 <= p[i] && p[i] <= g.hi[i] + 1e-6);
        // The triangles drawn of their own: whole triangles, in the order drawn, never across where those seen through start.
        let mut at = 0;
        for g in &mesh.groups {
            assert_eq!(g.range.start, at);
            assert!(g.range.end > at && g.range.len() % 3 == 0, "{:?}", g.range);
            assert!(!(g.range.start < mesh.clear_from && mesh.clear_from < g.range.end), "{:?} across {}", g.range, mesh.clear_from);
            assert!(mesh.vertices[g.range.clone()].iter().all(|v| within(g, v.position.map(f64::from))));
            at = g.range.end;
        }
        assert_eq!(at, mesh.vertices.len());
        assert!(mesh.groups.len() > 1, "{} groups", mesh.groups.len());
        // What a view leaves out lies wholly past one side of what it sees; seen whole, nothing is left out.
        let fitted = scene.fit_in(AZIMUTH, ELEVATION, 800, 600, &look);
        let near = Camera { scale: fitted.scale * 8.0, target: add(fitted.target, [-3000.0, -2000.0, 0.0]), ..fitted };
        let inside = crate::view3d::inside(&s.model, Camera { lens: Some(35.0), ..fitted });
        let expanded = |ranges: &[std::ops::Range<usize>]| ranges.iter().flat_map(Clone::clone).collect::<std::collections::BTreeSet<_>>();
        for (name, cam) in
            [("fitted", fitted), ("near", near), ("inside", inside), ("fitted in perspective", Camera { lens: Some(35.0), ..fitted })]
        {
            let seen = mesh.visible(&cam);
            let (own, copies) = (expanded(&seen.vertices), expanded(&seen.instances));
            for w in seen.vertices.windows(2).chain(seen.instances.windows(2)) {
                assert!(w[0].end < w[1].start, "{name}: {w:?} in order and apart");
            }
            for t in mesh.vertices.chunks(3).enumerate().filter(|(k, _)| !own.contains(&(k * 3))) {
                let clips: Vec<_> = t.1.iter().map(|v| clip_of(&mesh, &cam, v.position.map(f64::from))).collect();
                assert!(all_outside(&clips), "{name}: triangle {} left out but seen: {clips:?}", t.0);
                assert!((0..3).all(|c| !own.contains(&(t.0 * 3 + c))), "{name}: a triangle split");
            }
            for (k, c) in mesh.instances.iter().enumerate().filter(|(k, _)| !copies.contains(k)) {
                let shape = mesh.shapes.iter().find(|sh| sh.instances.contains(&k)).unwrap();
                let clips: Vec<_> = mesh.shape_vertices[shape.vertices.clone()]
                    .iter()
                    .map(|v| {
                        let p: P3 = std::array::from_fn(|i| {
                            f64::from(c.at[i]) + (0..3).map(|a| f64::from(v.position[a]) * f64::from(c.axes[a][i])).sum::<f64>()
                        });
                        clip_of(&mesh, &cam, p)
                    })
                    .collect();
                assert!(all_outside(&clips), "{name}: copy {k} left out but seen");
            }
            let left_out = mesh.vertices.len() - own.len() + mesh.instances.len() - copies.len();
            match name {
                "fitted" | "fitted in perspective" => assert_eq!(left_out, 0, "{name}: all of it is in view"),
                _ => assert!(left_out > 0, "{name}: something is out of view"),
            }
        }
    }

    #[test]
    fn nearest_first_draws_the_nearest_within_a_budget_and_a_box_for_each_of_the_rest() {
        let s = with_runs();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let fitted = scene.fit_in(AZIMUTH, ELEVATION, 800, 600, &look);
        let expanded = |ranges: &[std::ops::Range<usize>]| ranges.iter().flat_map(Clone::clone).collect::<std::collections::BTreeSet<_>>();
        let tris_of = |k: usize| mesh.shapes.iter().find(|sh| sh.instances.contains(&k)).map_or(0, |sh| sh.vertices.len() / 3);
        // The cube a box is drawn from: twelve triangles, opaque, with planes of its own.
        assert_eq!(mesh.cube.len(), 36);
        for cam in [fitted, Camera { lens: Some(35.0), ..fitted }] {
            let seen = mesh.visible(&cam);
            let all = mesh.cost(&seen);
            assert_eq!(
                all,
                seen.vertices.iter().map(|r| r.len() / 3).sum::<usize>()
                    + seen.instances.iter().flat_map(Clone::clone).map(tris_of).sum::<usize>()
            );
            // Within the budget, all of it as it is.
            let whole = mesh.nearest_first(&cam, &seen, all);
            assert_eq!((whole.seen.clone(), whole.stand_ins.len()), (seen.clone(), 0));
            // Past it, the nearest within it and a box for each group or copy left over, nearer ones never boxed before farther ones drawn.
            let near = mesh.nearest_first(&cam, &seen, all / 3);
            assert!(mesh.cost(&near.seen) <= all / 3 && mesh.cost(&near.seen) > 0, "{} of {all}", mesh.cost(&near.seen));
            let (drawn_own, drawn_copies) = (expanded(&near.seen.vertices), expanded(&near.seen.instances));
            let (seen_own, seen_copies) = (expanded(&seen.vertices), expanded(&seen.instances));
            assert!(drawn_own.is_subset(&seen_own) && drawn_copies.is_subset(&seen_copies));
            let left_groups: Vec<&Group> =
                mesh.groups.iter().filter(|g| seen_own.contains(&g.range.start) && !drawn_own.contains(&g.range.start)).collect();
            let left_copies: Vec<usize> = seen_copies.difference(&drawn_copies).copied().collect();
            assert_eq!(near.stand_ins.len(), left_groups.len() + left_copies.len());
            let far = |k: usize, copy: bool| mesh.nearness(&cam, if copy { mesh.copy_spheres[k] } else { mesh.group_spheres[k] });
            let group_of = |start: usize| mesh.groups.iter().position(|g| g.range.start == start).unwrap();
            let drawn_far = drawn_own.iter().filter(|v| mesh.groups.iter().any(|g| g.range.start == **v)).map(|v| far(group_of(*v), false));
            let drawn_far = drawn_far.chain(drawn_copies.iter().map(|k| far(*k, true))).fold(f64::MIN, f64::max);
            let boxed_near = left_groups.iter().map(|g| far(group_of(g.range.start), false));
            let boxed_near = boxed_near.chain(left_copies.iter().map(|k| far(*k, true))).fold(f64::MAX, f64::min);
            assert!(drawn_far <= boxed_near, "drawn as far as {drawn_far}, boxed from {boxed_near}");
            assert!(!near.stand_ins.is_empty());
            let placed = |c: &Instance, p: [f32; 3]| -> P3 {
                std::array::from_fn(|i| f64::from(c.at[i]) + (0..3).map(|a| f64::from(p[a]) * f64::from(c.axes[a][i])).sum::<f64>())
            };
            let inside = |b: &Instance, p: P3| {
                // The box's own coordinates of `p`: within 0 to 1 along each of its axes.
                let d = sub(p, b.at.map(f64::from));
                (0..3).all(|a| {
                    let axis = b.axes[a].map(f64::from);
                    let t = dot(d, axis) / dot(axis, axis);
                    (-1e-3..=1.0 + 1e-3).contains(&t)
                })
            };
            for (b, g) in near.stand_ins.iter().zip(&left_groups) {
                assert_eq!(b.planes, mesh.cube_planes);
                assert!(mesh.vertices[g.range.clone()].iter().all(|v| inside(b, v.position.map(f64::from))), "a group outside its box");
            }
            for (b, &k) in near.stand_ins[left_groups.len()..].iter().zip(&left_copies) {
                let (c, shape) = (&mesh.instances[k], mesh.shapes.iter().find(|sh| sh.instances.contains(&k)).unwrap());
                assert_eq!(b.owner, c.owner);
                assert!(
                    mesh.shape_vertices[shape.vertices.clone()].iter().all(|v| inside(b, placed(c, v.position))),
                    "copy {k} outside its box"
                );
            }
        }
    }

    /// The sample house with a section box through it: from its least corner to `(x, y, z)` of the way across what it holds.
    fn cut_through(s: &mut Session, [x, y, z]: [f64; 3]) -> (P3, P3) {
        s.execute("section_box", &json!({"on": true})).unwrap();
        let (lo, hi) = Look::of_3d(&s.model).section_box().unwrap();
        let to = [lo[0] + (hi[0] - lo[0]) * x, lo[1] + (hi[1] - lo[1]) * y, lo[2] + (hi[2] - lo[2]) * z];
        s.execute("section_box", &json!({"min": lo, "max": to})).unwrap();
        Look::of_3d(&s.model).section_box().unwrap()
    }

    #[test]
    fn picking_the_mesh_through_a_section_box_finds_what_the_cpu_picture_shows() {
        let mut s = sample();
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        picks_through(&s, flat);
        let cam = scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look);
        picks_through(&s, cam);
        picks_through(&s, crate::view3d::inside(&s.model, cam));
    }

    #[test]
    fn a_section_box_leaves_out_of_a_frame_only_what_lies_wholly_outside_it() {
        let mut s = sample();
        let whole = {
            let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
            let mesh = Mesh::new(&scene, &look).unwrap();
            mesh.cost(&mesh.visible(&scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look)))
        };
        let (lo, hi) = cut_through(&mut s, [0.3, 0.3, 0.3]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let seen = mesh.visible(&scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look));
        assert!(mesh.cost(&seen) < whole, "{} triangles drawn, of {whole}", mesh.cost(&seen));
        // Any triangle with a corner in the box is drawn.
        for (n, t) in mesh.vertices.as_chunks::<3>().0.iter().enumerate() {
            let inside = t.iter().any(|v| (0..3).all(|i| (lo[i]..=hi[i]).contains(&(f64::from(v.position[i]) + mesh.origin[i]))));
            assert!(!inside || seen.vertices.iter().any(|r| r.contains(&(n * 3))), "triangle {n} is in the box and left out");
        }
    }

    #[test]
    fn a_mesh_picks_through_any_box_it_is_asked_as_a_mesh_made_for_that_box_does() {
        let mut s = sample();
        let (whole, whole_look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let kept = Mesh::new(&whole, &whole_look).unwrap();
        let cam = whole.fit_in(AZIMUTH, ELEVATION, 640, 480, &whole_look);
        let cut = cut_through(&mut s, [0.6, 0.7, 0.45]);
        let own = Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap();
        let mut differ_from_uncut = 0;
        for y in (0..480).step_by(4) {
            for x in (0..640).step_by(4) {
                let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let asked = kept.pick_cut(&cam, &[], Some(cut), x, y);
                assert_eq!(asked, own.pick(&cam, &[], x, y), "at {x}, {y}");
                differ_from_uncut += usize::from(asked != kept.pick(&cam, &[], x, y));
            }
        }
        assert!(differ_from_uncut > 100, "the box changes what is picked: {differ_from_uncut}");
    }

    #[test]
    fn a_section_box_leaves_out_a_level_past_it_and_a_box_being_dragged_asks_of_the_same_mesh() {
        let mut s = sample();
        let (lo, hi) = cut_through(&mut s, [0.6, 0.7, 0.45]);
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let within = |(lo, hi): (P3, P3)| -> Vec<Id> {
            scene.levels.iter().filter(|(.., c)| (lo[2]..=hi[2]).contains(&c[0][2])).map(|(id, ..)| *id).collect()
        };
        let ids = |marks: Vec<LevelMarks>| marks.iter().map(|m| m.id).collect::<Vec<Id>>();
        let kept = ids(mesh.marks(&cam, &[]));
        assert!(!kept.is_empty() && kept.len() < scene.levels.len(), "{} of {} levels", kept.len(), scene.levels.len());
        assert_eq!(kept, within((lo, hi)));
        let off = (
            lo,
            [
                hi[0],
                hi[1],
                kept.iter().filter_map(|k| scene.levels.iter().find(|(id, ..)| id == k)).map(|(.., c)| c[0][2]).fold(f64::MAX, f64::min)
                    - 1.0,
            ],
        );
        assert!(ids(mesh.marks_cut(&cam, &[], Some(off))).len() < kept.len(), "a box dragged below a level leaves it out");
    }

    #[test]
    fn picking_the_mesh_in_hidden_line_finds_what_the_cpu_picture_shows_glass_and_all() {
        let mut s = sample();
        s.execute("visual_style", &json!({"style": "hidden_line"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        picks_through(&s, flat);
        picks_through(&s, scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look));
        // A section's hidden line is opaque, glass too: nothing is drawn seen through.
        let mesh = Mesh::new(&scene, &look).unwrap();
        assert!(mesh.lines);
        assert_eq!(mesh.clear_from, mesh.vertices.len());
        assert!(mesh.owners.iter().all(|o| o.transparency == 0));
        assert!(mesh.shapes.iter().all(|s| s.clear_from == s.vertices.end));
        assert!(mesh.vertices.iter().all(|v| v.tex == 0), "no texture on a paper face");
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        picks_through(&s, flat);
    }

    #[test]
    fn picking_the_mesh_in_wireframe_finds_what_the_cpu_picture_shows_within_two_pixels_of_a_line() {
        let mut s = sample();
        s.execute("visual_style", &json!({"style": "wireframe"})).unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look);
        picks_tinted(&s, flat, &[]);
        // What is tinted is drawn over the rest, so it is what a pixel near both picks.
        picks_tinted(&s, flat, &[(wall, Rgb(255, 160, 0))]);
        picks_tinted(&s, cam, &[]);
        picks_tinted(&s, crate::view3d::inside(&s.model, cam), &[]);
        // Nothing but lines is on the card, and no level's mark.
        let mesh = Mesh::new(&scene, &look).unwrap();
        assert!(mesh.wireframe && mesh.lines);
        assert!(mesh.triangles() == 0 && !mesh.wires.is_empty());
        assert!(mesh.marks(&flat, &[]).is_empty());
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        picks_tinted(&s, flat, &[]);
        // What the view hides has no lines to pick.
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"walls": {"hidden": true}}})).unwrap();
        picks_tinted(&s, flat, &[]);
    }

    /// A scan of a red face 4 m across standing in the sample house, as a surveyor's points come in: `test` names its file.
    fn scanned(s: &mut Session, test: &str) -> Id {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{test}.xyz"));
        let text: String = (0..=200)
            .flat_map(|i| (0..=150).map(move |k| format!("{} 0 {} 220 30 30\n", f64::from(i) * 0.02, f64::from(k) * 0.02)))
            .collect();
        std::fs::write(&path, text).unwrap();
        let out = s.execute("point_cloud", &json!({"path": path, "at": [4000, 3000]})).unwrap();
        s.model.elements.iter().rev().find(|(_, e)| e.category() == "pointcloud").map(|(id, _)| *id).unwrap_or_else(|| panic!("{out}"))
    }

    #[test]
    fn picking_the_mesh_with_a_scan_finds_what_the_cpu_picture_shows() {
        let mut s = sample();
        let scan = scanned(&mut s, "picking");
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let flat = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let cam = scene.fit_from(Camera { lens: Some(crate::view3d::LENS), ..flat }, &look);
        picks_through(&s, flat);
        picks_tinted(&s, flat, &[(scan, Rgb(0, 120, 215))]);
        picks_through(&s, cam);
        picks_through(&s, crate::view3d::inside(&s.model, cam));
        // The points are on the card, and the box round the view holds them.
        let mesh = Mesh::new(&scene, &look).unwrap();
        assert_eq!(mesh.dots.len(), 201 * 151);
        let (lo, hi) = scene.scans[0].corners.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), p| {
            (std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i])))
        });
        let far = (0..3).map(|i| (lo[i] - mesh.origin[i]).abs().max((hi[i] - mesh.origin[i]).abs())).fold(0.0, f64::max);
        assert!(far <= mesh.radius + 1.0, "{far} from the middle, of {}", mesh.radius);
        // Hidden line: paper faces, the points in their colours.
        s.execute("visual_style", &json!({"style": "hidden_line"})).unwrap();
        picks_through(&s, flat);
        s.execute("visual_style", &json!({"style": "shaded"})).unwrap();
        // Seen through, in front of the points and behind them.
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
        picks_through(&s, flat);
        // Cut to a box, a point being kept or not whole.
        cut_through(&mut s, [0.6, 0.7, 0.45]);
        picks_through(&s, flat);
    }

    #[test]
    fn the_mesh_reaches_each_level_s_head_from_every_side_so_a_card_s_depth_holds_it() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        s.execute("level", &json!({"elevation": 3000, "name": "A level with a long name to letter"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        for azimuth in (0..8).map(|k| f64::from(k) * 45.0 + 10.0) {
            let cam = scene.fit(azimuth, crate::view3d::ELEVATION, 800, 600);
            for head in scene.level_heads(&cam) {
                for p in head.corners {
                    let off = sub(p, mesh.origin);
                    assert!(dot(off, off).sqrt() <= mesh.radius + 1.0, "{off:?} from the middle, of {}", mesh.radius);
                }
            }
        }
    }

    #[test]
    fn the_mesh_reaches_a_scan_far_past_the_model_so_a_card_s_depth_holds_it() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("far.xyz");
        // Far above: a level's plane reaches a scan across, not up.
        std::fs::write(&path, "0 0 300\n1 0 300\n0 1 300\n0 0 301\n").unwrap();
        s.execute("point_cloud", &json!({"path": path, "origin": "file"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        assert_eq!(mesh.dots.len(), 4);
        for d in &mesh.dots {
            let off = sub(d.at, mesh.origin);
            assert!(dot(off, off).sqrt() <= mesh.radius + 1.0, "{off:?} from the middle, of {}", mesh.radius);
        }
    }

    #[test]
    fn a_scan_alone_picks_its_points_and_what_the_view_hides_has_none() {
        let mut s = Session::new();
        let scan = scanned(&mut s, "alone");
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        picks_tinted(&s, cam, &[]);
        let mesh = Mesh::new(&scene, &look).unwrap();
        let image = scene.render_in(&cam, &[], &look);
        let on = (0..480)
            .flat_map(|y| (0..640).map(move |x| (f64::from(x) + 0.5, f64::from(y) + 0.5)))
            .find(|&(x, y)| image.pick(x, y) == Some(scan))
            .unwrap();
        assert_eq!(mesh.pick(&cam, &[], on.0, on.1).map(|h| h.id), Some(scan));
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"pointcloud": {"hidden": true}}})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        assert!(Mesh::new(&scene, &look).unwrap().dots.is_empty());
    }

    #[test]
    fn a_wireframe_abandoned_while_its_edges_are_found_makes_no_mesh() {
        let mut s = sample();
        s.execute("visual_style", &json!({"style": "wireframe"})).unwrap();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let asked = std::sync::atomic::AtomicI32::new(0);
        let later = || asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 > 1;
        assert!(Mesh::new_cancellable(&scene, &look, &later).unwrap().is_none());
        // What was abandoned isn't kept as the answer.
        assert!(!Mesh::new(&scene, &look).unwrap().wires.is_empty());
    }

    #[test]
    fn what_a_card_does_not_hold_stands_in_however_near_it_is() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        let cam = scene.fit_in(AZIMUTH, ELEVATION, 640, 480, &look);
        let seen = mesh.visible(&cam);
        let all = mesh.cost(&seen);
        assert!(mesh.groups.len() >= 2, "{} groups", mesh.groups.len());
        // The first group alone is held: with room for everything, it is all that is drawn of the triangles of their own.
        let first = mesh.groups[0].range.clone();
        let held = |r: &std::ops::Range<usize>| r.start >= first.start && r.end <= first.end;
        let near = mesh.nearest_first_held(&cam, &seen, all, &held);
        let drawn: usize = near.seen.vertices.iter().map(|r| r.len()).sum();
        assert_eq!(drawn, first.len());
        let own_left = mesh.groups.len() - 1;
        assert!(near.stand_ins.len() >= own_left, "{} boxes", near.stand_ins.len());
        // With all held it is as ever.
        let every = mesh.nearest_first_held(&cam, &seen, all, &|_| true);
        assert_eq!(every.seen, seen);
        assert!(every.stand_ins.is_empty());
    }

    #[test]
    fn a_mesh_holds_a_tower_however_many_triangles_it_has() {
        let m = crate::sample::tower::drawn(crate::sample::tower::Plate::REFERENCE, 2, crate::sample::tower::Drawings::default()).unwrap();
        let scene = Scene::new(&m);
        let mesh = Mesh::new(&scene, &Look::of_3d(&m)).unwrap();
        assert!(mesh.triangles() > 1_600_000, "{} triangles, more than it was once given", mesh.triangles());
    }

    #[test]
    fn a_mesh_draws_every_style_and_what_is_seen_through() {
        let mut s = sample();
        for style in ["wireframe", "hidden_line", "shaded"] {
            s.execute("visual_style", &json!({"style": style})).unwrap();
            assert!(Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).is_ok(), "{style}");
        }
        s.execute("graphics", &json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
        assert!(Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).is_ok(), "the card draws what is seen through");
    }

    #[test]
    fn vertices_are_near_the_origin_whatever_the_model_is_far_from_it() {
        let s = sample();
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        let mesh = Mesh::new(&scene, &look).unwrap();
        assert_eq!(mesh.vertices.len() % 3, 0);
        let reach = mesh.radius as f32 * 1.001 + 1.0;
        assert!(mesh.vertices.iter().all(|v| v.position.iter().all(|c| c.abs() <= reach)));
        assert!(mesh.vertices.iter().all(|v| v.owner >= 1 && v.owner as usize <= mesh.owners.len() && v.plane >= 1));
        // Only the glass of the windows is seen through, and it is drawn last.
        let clear: Vec<_> = mesh.owners.iter().filter(|o| o.transparency > 0).collect();
        assert!(!clear.is_empty() && clear.iter().all(|o| s.model.elements.get(o.id).is_some_and(|e| e.category() == "window")));
        assert!(mesh.clear_from < mesh.vertices.len());
    }

    #[test]
    fn a_glass_layer_is_an_owner_of_its_own_with_the_materials_transparency() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "wall", "name": "Curtain", "layers": [{"material": "Glass", "thickness": 50}, {"material": "Concrete block", "thickness": 100}]}
               wall {"points": [[0,0],[8000,0]], "type": "Curtain"}"#,
        )
        .unwrap();
        let mesh = Mesh::new(&Scene::new(&s.model), &Look::of_3d(&s.model)).unwrap();
        let mut alphas: Vec<u8> = mesh.owners.iter().map(|o| o.transparency).collect();
        alphas.sort_unstable();
        assert_eq!(alphas, vec![0, crate::model::GLASS_TRANSPARENCY], "one wall, drawn in two parts");
        assert!(mesh.clear_from > 0 && mesh.clear_from < mesh.vertices.len(), "the opaque layer first, then the glass");
    }
}
