//! The ViewCube, as a little house: Revit's ViewCube, but shaped as a house with a gable roof, so the way a model faces reads
//! at a glance. Its front is the gable with the door (the model's south, -y, Revit's Front), its right side the wall with
//! the window (east, +x), its top the roof. It turns with the camera and works as the ViewCube does:
//!
//! - **Zones.** Each side is three by three, as a face of the cube: its middle looks from that side, a strip along its rim
//!   from the edge between it and its neighbour, a square in its corner from the corner between three. The roof is the top,
//!   the floor the bottom, the gables and the walls the four sides; a gable over its eaves is the top edge over it. The zone under the
//!   pointer is lit on every side that shows it, an edge's on both its sides and a corner's on three, and a click turns the
//!   camera there, gliding, then fits the model in the view.
//! - **Names.** While the pointer is over the house, each side seen shows its name (FRONT, RIGHT, TOP…), lettered in the
//!   side's own plane, so it turns and leans with it.
//! - **Drag.** A drag on the house orbits the camera round the model's middle, as the hand does in the view.
//! - **Home.** The house over its corner is Home, Revit's default 3D view.
//! - **Menu.** Its right-click menu, as the ViewCube's: Go Home, Zoom to Fit, Perspective or Parallel, Orient to View (the
//!   project's plans, ceiling plans, elevations, sections and 3D views, by the core's `orient`; a family's own views), and
//!   House Colors, where the user colours its roof, walls, door and window (Settings keeps them).
//!
//! It needs only a camera and the view's rect, so the project's 3D view and the family's both show it, and it picks from
//! the camera alone, the same on the processor and on the card. Its few faces are drawn back to front on the painter.

use std::sync::LazyLock;

use bimcraft_core::model::Id;
use bimcraft_core::orient::Kind;
use bimcraft_core::view3d::{Camera, P3};
use bimcraft_i18n::msg;
use egui::epaint::{Mesh, Vertex};
use egui::{Color32, CursorIcon, Painter, Pos2, Rect, Sense, Stroke, TextureId, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::lang::t;
use crate::orbit::Orbit;
use crate::style::canvas_pal;

/// The side of the house's square, in points, and how far it stands clear of what is right of it.
pub(crate) const SIZE: f32 = 90.0;
const GAP: f32 = 8.0;
/// How far a side's edge and corner zones reach in from its rim, as a part of half its width (the ViewCube's).
const BAND: f64 = 0.3;
/// The lettering of the sides' names, in points when the side faces the eye.
const LABEL: f32 = 9.5;
/// How long a click's turn glides, as a part of a second.
pub(crate) const GLIDE: f64 = 0.3;

/// A zone of the house, by the direction it looks at the model from: -1, 0 or 1 along x, y and z. A side has one of them
/// set, an edge two (those of the two sides it joins), a corner three.
pub(crate) type Zone = [i8; 3];

/// The sides, as the ViewCube's faces: the direction each looks from (its outward normal), its name, and the camera's
/// azimuth and elevation that look at the model from that side.
pub(crate) const SIDES: [(Zone, &str, f64, f64); 6] = [
    ([0, 0, 1], msg!("TOP"), -90., 89.),
    ([0, 0, -1], msg!("BOTTOM"), -90., -89.),
    ([0, -1, 0], msg!("FRONT"), -90., 0.),
    ([0, 1, 0], msg!("BACK"), 90., 0.),
    ([1, 0, 0], msg!("RIGHT"), 0., 0.),
    ([-1, 0, 0], msg!("LEFT"), 180., 0.),
];

/// The camera's azimuth and elevation that look at the model from `zone`: a side's as [`SIDES`] has them (the top's and the
/// bottom's a degree short of straight down and up, facing north), an edge's and a corner's from between their sides (45° up
/// over an edge of the top, 35.26° over a corner).
pub(crate) fn look(zone: Zone) -> (f64, f64) {
    if let Some((.., az, el)) = SIDES.iter().find(|(n, ..)| *n == zone) {
        return (*az, *el);
    }
    let d = zone.map(f64::from);
    let flat = d[0].hypot(d[1]);
    (if flat > 0.0 { d[1].atan2(d[0]).to_degrees() } else { -90.0 }, d[2].atan2(flat).to_degrees())
}

/// The side the camera looks straight at, as a click on it left it (the top's and the bottom's from any azimuth): its name
/// stays lettered on it while the camera stays, pointer or not, as the ViewCube's does.
fn facing(cam: &Camera) -> Option<Zone> {
    let turn = |a: f64| (a + 540.0).rem_euclid(360.0) - 180.0;
    SIDES
        .iter()
        .find(|(_, _, az, el)| (cam.elevation - el).abs() < 1e-6 && (el.abs() > 45.0 || turn(cam.azimuth - az).abs() < 1e-6))
        .map(|s| s.0)
}

/// The colours the user gave the house (House Colors), kept in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    pub roof: [u8; 3],
    pub walls: [u8; 3],
    pub door: [u8; 3],
    pub window: [u8; 3],
}

impl Default for Colours {
    fn default() -> Self {
        Colours { roof: [96, 98, 104], walls: [238, 233, 222], door: [168, 112, 62], window: [150, 196, 226] }
    }
}

impl Colours {
    pub(crate) fn to_json(self) -> Value {
        json!({"roof": self.roof, "walls": self.walls, "door": self.door, "window": self.window})
    }

    /// What [`to_json`](Self::to_json) wrote, over `base`: a colour missing or not three bytes keeps `base`'s.
    pub(crate) fn from_json(v: &Value, base: Colours) -> Colours {
        let get = |key: &str, or: [u8; 3]| serde_json::from_value::<[u8; 3]>(v[key].clone()).unwrap_or(or);
        Colours {
            roof: get("roof", base.roof),
            walls: get("walls", base.walls),
            door: get("door", base.door),
            window: get("window", base.window),
        }
    }
}

/// What the house drew a side in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paint {
    Roof,
    /// The roof's edges: its fascias and verges, lighter, as flashing is.
    RoofEdge,
    /// Its underside, under the eaves.
    Soffit,
    Wall,
    Floor,
    Door,
    DoorFrame,
    WindowFrame,
    Glass,
}

/// A side of the house's solid, for its zones: the direction it looks from and the box its zones are measured across (a
/// side's middle is the middle of that box, along its two other axes).
#[derive(Clone, Copy, Debug)]
struct Frame {
    normal: Zone,
    lo: P3,
    hi: P3,
}

impl Frame {
    /// The axis it looks along.
    fn axis(&self) -> usize {
        self.normal.iter().position(|v| *v != 0).unwrap_or(2)
    }

    /// The zone of point `q` on it: its own direction, and along its two other axes the band `q` is in.
    fn zone(&self, q: P3) -> Zone {
        let mut zone = self.normal;
        for k in (0..3).filter(|k| *k != self.axis()) {
            let t = self.across(k, q[k]);
            zone[k] = if t > 1.0 - BAND {
                1
            } else if t < BAND - 1.0 {
                -1
            } else {
                0
            };
        }
        zone
    }

    /// Where `v` lies across the box along axis `k`, from -1 to 1.
    fn across(&self, k: usize, v: f64) -> f64 {
        let span = self.hi[k] - self.lo[k];
        if span.abs() < 1e-12 { 0.0 } else { 2.0 * (v - self.lo[k]) / span - 1.0 }
    }

    /// The coordinate along axis `k` that is `t` across the box.
    fn at(&self, k: usize, t: f64) -> f64 {
        self.lo[k] + (t + 1.0) / 2.0 * (self.hi[k] - self.lo[k])
    }
}

/// A flat face of the house: its corners in turn, its outward normal, what it is painted, its side, and the face it lies on
/// when it is a door or a window on a wall (drawn just after it, never sorted apart from it).
#[derive(Clone, Debug)]
struct Face {
    pts: Vec<P3>,
    normal: P3,
    paint: Paint,
    frame: usize,
    on: Option<usize>,
}

/// The house in its own units: half its width 0.42 (x), half its depth 0.5 (y), its walls from -0.5 to 0.1, its ridge
/// 0.43, and its roof 0.045 thick, over its eaves by 0.09 and its gables by 0.07.
struct House {
    frames: Vec<Frame>,
    faces: Vec<Face>,
    /// The farthest any corner stands from the middle.
    radius: f64,
    /// Where each side's name is lettered: its middle, the way along it that reads right and the way that reads up.
    labels: Vec<(usize, P3, P3, P3)>,
    /// The roof's top along its ridge, and how far out its eaves reach.
    ridge: f64,
    eave: f64,
    pitch_drop: f64,
}

const W: f64 = 0.42;
const D: f64 = 0.5;
const Z0: f64 = -0.5;
const ZE: f64 = 0.1;
const ZR: f64 = 0.43;
const THICK: f64 = 0.045;
const OVER_EAVE: f64 = 0.09;
const OVER_GABLE: f64 = 0.07;
/// The door's head, which the window's is level with.
const DOOR_TOP: f64 = Z0 + 0.479;
/// The window's sill.
const SILL: f64 = Z0 + 0.13;

/// The sides' frames, by index.
const FRONT: usize = 0;
const BACK: usize = 1;
const RIGHT: usize = 2;
const LEFT: usize = 3;
const TOP: usize = 4;
const BOTTOM: usize = 5;

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: P3, k: f64) -> P3 {
    a.map(|v| v * k)
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { scale(a, 1.0 / l) } else { a }
}

impl House {
    fn new() -> House {
        let frames = vec![
            // A gable's side is its wall's, up to the eaves: the gable over it is the top edge, as the roof's strip over it is.
            Frame { normal: [0, -1, 0], lo: [-W, -D, Z0], hi: [W, -D, ZE] },
            Frame { normal: [0, 1, 0], lo: [-W, D, Z0], hi: [W, D, ZE] },
            Frame { normal: [1, 0, 0], lo: [W, -D, Z0], hi: [W, D, ZE] },
            Frame { normal: [-1, 0, 0], lo: [-W, -D, Z0], hi: [-W, D, ZE] },
            // The roof's, across all of it, eaves and verges too.
            Frame { normal: [0, 0, 1], lo: [-W - OVER_EAVE, -D - OVER_GABLE, ZR], hi: [W + OVER_EAVE, D + OVER_GABLE, ZR] },
            Frame { normal: [0, 0, -1], lo: [-W, -D, Z0], hi: [W, D, Z0] },
        ];
        let mut faces = Vec::new();
        let mut face = |pts: Vec<P3>, normal: P3, paint: Paint, frame: usize, on: Option<usize>| {
            faces.push(Face { pts, normal, paint, frame, on });
            faces.len() - 1
        };
        // The floor, the gables and the long walls.
        face(vec![[-W, -D, Z0], [-W, D, Z0], [W, D, Z0], [W, -D, Z0]], [0., 0., -1.], Paint::Floor, BOTTOM, None);
        let front = face(vec![[-W, -D, Z0], [W, -D, Z0], [W, -D, ZE], [0., -D, ZR], [-W, -D, ZE]], [0., -1., 0.], Paint::Wall, FRONT, None);
        face(vec![[W, D, Z0], [-W, D, Z0], [-W, D, ZE], [0., D, ZR], [W, D, ZE]], [0., 1., 0.], Paint::Wall, BACK, None);
        let right = face(vec![[W, -D, Z0], [W, D, Z0], [W, D, ZE], [W, -D, ZE]], [1., 0., 0.], Paint::Wall, RIGHT, None);
        face(vec![[-W, D, Z0], [-W, -D, Z0], [-W, -D, ZE], [-W, D, ZE]], [-1., 0., 0.], Paint::Wall, LEFT, None);
        // The door, in the gable's middle: its frame, and its leaf in it.
        let rect_y = |x0: f64, x1: f64, z0: f64, z1: f64| vec![[x0, -D, z0], [x1, -D, z0], [x1, -D, z1], [x0, -D, z1]];
        face(rect_y(-0.139, 0.139, Z0, DOOR_TOP), [0., -1., 0.], Paint::DoorFrame, FRONT, Some(front));
        face(rect_y(-0.101, 0.101, Z0, DOOR_TOP - 0.032), [0., -1., 0.], Paint::Door, FRONT, Some(front));
        // The window, in the right wall's middle, its head level with the door's: its frame, and two panes of glass with a
        // mullion between.
        let rect_x = |y0: f64, y1: f64, z0: f64, z1: f64| vec![[W, y0, z0], [W, y1, z0], [W, y1, z1], [W, y0, z1]];
        let (wz0, wz1) = (SILL, DOOR_TOP);
        face(rect_x(-0.22, 0.22, wz0, wz1), [1., 0., 0.], Paint::WindowFrame, RIGHT, Some(right));
        face(rect_x(-0.19, -0.01, wz0 + 0.03, wz1 - 0.03), [1., 0., 0.], Paint::Glass, RIGHT, Some(right));
        face(rect_x(0.01, 0.19, wz0 + 0.03, wz1 - 0.03), [1., 0., 0.], Paint::Glass, RIGHT, Some(right));
        // The roof: each slope its top, its underside, its fascia along the eave and its verges over the gables.
        let rise = ZR - ZE;
        let len = W.hypot(rise);
        let down = [W / len, -rise / len];
        let up = [rise / len, W / len];
        let eave_under = [W + down[0] * OVER_EAVE, ZE + down[1] * OVER_EAVE];
        let eave_top = [eave_under[0] + up[0] * THICK, eave_under[1] + up[1] * THICK];
        let ridge_top = ZR + THICK * len / W;
        let y = D + OVER_GABLE;
        for s in [1.0, -1.0] {
            let p = |x: f64, y: f64, z: f64| [s * x, y, z];
            let n = |x: f64, y: f64, z: f64| [s * x, y, z];
            face(
                vec![p(0., -y, ridge_top), p(eave_top[0], -y, eave_top[1]), p(eave_top[0], y, eave_top[1]), p(0., y, ridge_top)],
                n(up[0], 0., up[1]),
                Paint::Roof,
                TOP,
                None,
            );
            face(
                vec![p(0., y, ZR), p(eave_under[0], y, eave_under[1]), p(eave_under[0], -y, eave_under[1]), p(0., -y, ZR)],
                n(-up[0], 0., -up[1]),
                Paint::Soffit,
                TOP,
                None,
            );
            face(
                vec![
                    p(eave_under[0], -y, eave_under[1]),
                    p(eave_under[0], y, eave_under[1]),
                    p(eave_top[0], y, eave_top[1]),
                    p(eave_top[0], -y, eave_top[1]),
                ],
                n(down[0], 0., down[1]),
                Paint::RoofEdge,
                TOP,
                None,
            );
            for (end, ny) in [(-y, -1.0), (y, 1.0)] {
                let pts =
                    vec![p(0., end, ZR), p(eave_under[0], end, eave_under[1]), p(eave_top[0], end, eave_top[1]), p(0., end, ridge_top)];
                face(pts, [0., ny, 0.], Paint::RoofEdge, TOP, None);
            }
        }
        let radius = faces.iter().flat_map(|f| f.pts.iter()).map(|p| dot(*p, *p).sqrt()).fold(0.0, f64::max);
        // Across the middle of the wall, clear of the eaves from above.
        let mid = (Z0 + ZE) / 2.0 + 0.03;
        let labels = vec![
            (FRONT, [0., -D, mid], [1., 0., 0.], [0., 0., 1.]),
            (BACK, [0., D, mid], [-1., 0., 0.], [0., 0., 1.]),
            // The long walls' a little lower: their eaves hide more of them from above.
            (RIGHT, [W, 0., mid - 0.06], [0., 1., 0.], [0., 0., 1.]),
            (LEFT, [-W, 0., mid - 0.06], [0., -1., 0.], [0., 0., 1.]),
            (TOP, [0., 0., ridge_top], [1., 0., 0.], [0., 1., 0.]),
            (BOTTOM, [0., 0., Z0], [1., 0., 0.], [0., -1., 0.]),
        ];
        House { frames, faces, radius, labels, ridge: ridge_top, eave: eave_top[0], pitch_drop: (ridge_top - eave_top[1]) / eave_top[0] }
    }

    /// The roof's top at `x` across it: the ridge's height, falling to the eaves.
    fn roof_at(&self, x: f64) -> f64 {
        self.ridge - x.abs().min(self.eave) * self.pitch_drop
    }
}

static HOUSE: LazyLock<House> = LazyLock::new(House::new);

/// The camera's axes, the house's middle on screen and its points a unit.
#[derive(Clone, Copy)]
struct Seen {
    back: P3,
    right: P3,
    up: P3,
    centre: Pos2,
    scale: f64,
}

impl Seen {
    fn new(cam: &Camera, rect: Rect) -> Seen {
        // The house is an orthonormal ViewCube. An oblique view's projection axes are not orthonormal (back isn't square
        // to the screen), so its house turns by the view's ordinary azimuth/elevation instead: otherwise only faces whose
        // normal happens to follow the oblique back vector (just the roof in Military) would face the eye.
        let plain = Camera { oblique: None, ..*cam };
        let (back, right, up) = plain.axes();
        let right = unit(right);
        let up = unit(up);
        // Its farthest corner never shows at its full distance from the middle, so the house fills a little more.
        let scale = f64::from(rect.width().min(rect.height()) / 2.0 - 2.0) / (0.92 * HOUSE.radius).max(1e-6);
        Seen { back, right, up, centre: rect.center(), scale }
    }

    fn at(&self, p: P3) -> Pos2 {
        self.centre + vec2((dot(p, self.right) * self.scale) as f32, (-dot(p, self.up) * self.scale) as f32)
    }

    /// Whether a face whose outward normal is `n` faces the eye.
    fn faces(&self, n: P3) -> bool {
        dot(n, self.back) > 0.02
    }
}

/// The faces seen, back to front, each with what lies on it straight after it: indices into the house's faces.
///
/// Not by depth alone, which fails as the house turns (a long wall's middle is nearer the eye than the eave over it, and
/// showed through the roof), but by how the house is made: its body (the floor, the walls and the gables) is convex, and so is
/// each slab of its roof, so the faces of one that face the eye never overlap. The roof's undersides go first (the body hides
/// them where they stand over it) and the fascia of the eave on the far side (which shows from below, behind the body), then
/// the body, then the rest of the roof (its tops, eaves and verges, which stand outside the body), the slab farther from the
/// eye first.
fn order(seen: &Seen) -> Vec<usize> {
    let house = &*HOUSE;
    let centroid = |f: &Face| scale(f.pts.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / f.pts.len().max(1) as f64);
    let key = |f: &Face| {
        let c = centroid(f);
        let side = c[0].signum() * seen.back[0];
        let (layer, slab) = match f.paint {
            Paint::Soffit => (0, 0.0),
            // An eave's fascia faces down: seen from below on the far side, the body stands in front of it.
            Paint::RoofEdge if f.normal[2] < 0.0 && side < 0.0 => (0, 0.0),
            Paint::Roof | Paint::RoofEdge => (2, side),
            _ => (1, 0.0),
        };
        (layer, slab, dot(c, seen.back))
    };
    let mut hosts: Vec<((i32, f64, f64), usize)> =
        house.faces.iter().enumerate().filter(|(_, f)| f.on.is_none() && seen.faces(f.normal)).map(|(i, f)| (key(f), i)).collect();
    hosts.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)).then(a.0.2.total_cmp(&b.0.2)));
    let mut out = Vec::new();
    for (_, i) in hosts {
        out.push(i);
        out.extend(house.faces.iter().enumerate().filter(|(_, f)| f.on == Some(i)).map(|(j, _)| j));
    }
    out
}

/// Whether `at` lies in the convex outline `pts`.
fn inside(pts: &[Pos2], at: Pos2) -> bool {
    let mut sign = 0.0f32;
    for (k, a) in pts.iter().enumerate() {
        let b = pts[(k + 1) % pts.len()];
        let c = (b - *a).x * (at - *a).y - (b - *a).y * (at - *a).x;
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    pts.len() >= 3
}

/// The point of face `f` that shows at `at`: the face's plane, solved from its first corner and the two edges from it.
fn point_on(seen: &Seen, f: &Face, at: Pos2) -> Option<P3> {
    let (o, a, b) = (*f.pts.first()?, *f.pts.get(1)?, *f.pts.last()?);
    let (ea, eb) = (sub(a, o), sub(b, o));
    let (so, sa, sb) = (seen.at(o), seen.at(a) - seen.at(o), seen.at(b) - seen.at(o));
    let d = at - so;
    let det = f64::from(sa.x * sb.y - sa.y * sb.x);
    if det.abs() < 1e-9 {
        return None;
    }
    let u = f64::from(d.x * sb.y - d.y * sb.x) / det;
    let v = f64::from(sa.x * d.y - sa.y * d.x) / det;
    Some(add(o, add(scale(ea, u), scale(eb, v))))
}

/// The zone of the house at `at` in its square `rect`, seen through `cam`: the nearest face there, and the band of its side
/// the point is in. None off the house.
pub(crate) fn zone_at(cam: &Camera, rect: Rect, at: Pos2) -> Option<Zone> {
    let seen = Seen::new(cam, rect);
    let house = &*HOUSE;
    order(&seen).into_iter().rev().find_map(|i| {
        let f = &house.faces[i];
        let outline: Vec<Pos2> = f.pts.iter().map(|p| seen.at(*p)).collect();
        if !inside(&outline, at) {
            return None;
        }
        let q = point_on(&seen, f, at)?;
        Some(house.frames[f.frame].zone(q))
    })
}

/// `pts` cut to where coordinate `k` is at least `lo` and at most `hi` (Sutherland and Hodgman's, by two planes).
fn clip(pts: &[P3], k: usize, lo: f64, hi: f64) -> Vec<P3> {
    let cut = |pts: &[P3], keep: &dyn Fn(f64) -> bool, at: f64| -> Vec<P3> {
        let mut out = Vec::new();
        for (i, a) in pts.iter().enumerate() {
            let b = pts[(i + 1) % pts.len()];
            let (ka, kb) = (keep(a[k]), keep(b[k]));
            if ka {
                out.push(*a);
            }
            if ka != kb && (b[k] - a[k]).abs() > 1e-12 {
                let t = (at - a[k]) / (b[k] - a[k]);
                out.push(add(*a, scale(sub(b, *a), t)));
            }
        }
        out
    };
    let low = cut(pts, &|v| v >= lo, lo);
    if low.len() < 3 {
        return Vec::new();
    }
    cut(&low, &|v| v <= hi, hi)
}

/// The part of face `f` that is `zone`'s: the middle of its side for the side's own, a strip along its rim for an edge's, a
/// square in its corner for a corner's; none when the zone isn't on this face's side.
fn part(f: &Face, zone: Zone) -> Option<Vec<P3>> {
    let frame = &HOUSE.frames[f.frame];
    let k = frame.axis();
    if zone[k] != frame.normal[k] {
        return None;
    }
    let mut pts = f.pts.clone();
    for axis in (0..3).filter(|a| *a != k) {
        let (t0, t1) = match zone[axis] {
            -1 => (f64::NEG_INFINITY, BAND - 1.0),
            1 => (1.0 - BAND, f64::INFINITY),
            _ => (BAND - 1.0, 1.0 - BAND),
        };
        let at = |t: f64| if t.is_finite() { frame.at(axis, t) } else { t };
        let (lo, hi) = (at(t0).min(at(t1)), at(t0).max(at(t1)));
        pts = clip(&pts, axis, lo, hi);
        if pts.len() < 3 {
            return None;
        }
    }
    Some(pts)
}

/// Where `zone` shows on the house: on each side seen that lights for it, a point that picks it, the nearest face's.
/// Tests click and hover there.
#[cfg(test)]
pub(crate) fn zone_points(cam: &Camera, rect: Rect, zone: Zone) -> Vec<Pos2> {
    let seen = Seen::new(cam, rect);
    let house = &*HOUSE;
    let mut sides = Vec::new();
    let mut out = Vec::new();
    for i in order(&seen).into_iter().rev() {
        let f = &house.faces[i];
        let Some(pts) = part(f, zone).filter(|_| !sides.contains(&f.frame)) else { continue };
        let middle = seen.at(scale(pts.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / pts.len() as f64));
        if zone_at(cam, rect, middle) == Some(zone) {
            sides.push(f.frame);
            out.push(middle);
        }
    }
    out
}

/// The sides seen, with their names, as tests find them: the zone and where the side's middle shows.
#[cfg(test)]
pub(crate) fn sides_seen(cam: &Camera, rect: Rect) -> Vec<(Zone, &'static str)> {
    let seen = Seen::new(cam, rect);
    SIDES.iter().filter(|(n, ..)| seen.faces(n.map(f64::from))).map(|(n, name, ..)| (*n, *name)).collect()
}

/// `c` lit as a face whose outward normal is `n` is: a light over the front left, and a little toward the eye.
fn shade(c: Color32, n: P3, seen: &Seen) -> Color32 {
    let light = unit([-0.35, -0.55, 0.76]);
    let k = 0.66 + 0.26 * dot(n, light).max(0.0) + 0.1 * dot(n, seen.back).max(0.0);
    let f = |v: u8| (f64::from(v) * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// `pts`, a convex outline, filled in `colour` as a plain mesh. Not as egui's polygon, whose anti-aliased rim runs out along
/// each corner's bisector by one over its sine: a side seen nearly edge on has corners so sharp that its rim shot out in long
/// spikes as the house turned. The edges are drawn as lines over it.
fn fill(p: &Painter, pts: &[Pos2], colour: Color32) {
    if pts.len() < 3 || pts.iter().any(|q| !q.is_finite()) {
        return;
    }
    let mut mesh = Mesh::default();
    for q in pts {
        mesh.colored_vertex(*q, colour);
    }
    for k in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(0, k, k + 1);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The outline `pts`, each edge a line of its own (no joins to spike).
fn edges(p: &Painter, pts: &[Pos2], ink: Stroke) {
    for (k, a) in pts.iter().enumerate() {
        let b = pts[(k + 1) % pts.len()];
        if a.is_finite() && b.is_finite() {
            p.line_segment([*a, b], ink);
        }
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// `c` lighter (`k` over 1) or darker.
fn tone(c: Color32, k: f32) -> Color32 {
    let f =
        |v: u8| if k >= 1.0 { (f32::from(v) + (255.0 - f32::from(v)) * (k - 1.0)).round() as u8 } else { (f32::from(v) * k).round() as u8 };
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Whether lettering on `c` reads in dark ink.
fn light(c: Color32) -> bool {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b()) > 140.0
}

fn base(paint: Paint, colours: &Colours) -> Color32 {
    match paint {
        Paint::Roof => rgb(colours.roof),
        Paint::RoofEdge => tone(rgb(colours.roof), 1.55),
        Paint::Soffit => tone(rgb(colours.roof), 0.8),
        Paint::Wall => rgb(colours.walls),
        Paint::Floor => tone(rgb(colours.walls), 0.72),
        Paint::Door => rgb(colours.door),
        Paint::DoorFrame => tone(rgb(colours.door), 0.62),
        Paint::WindowFrame => Color32::from_rgb(78, 82, 90),
        Paint::Glass => rgb(colours.window),
    }
}

/// The house drawn on `p` in its square `rect` as `cam` turns it, in `colours`: its faces back to front, shaded and outlined;
/// the zone under `hover` lit on every side that shows it; the sides' names, `names` of the way faded in, in their planes;
/// and Home over its corner, lit under `hover`.
pub(crate) fn draw(p: &Painter, cam: &Camera, rect: Rect, hover: Option<Pos2>, names: f32, colours: &Colours) {
    let seen = Seen::new(cam, rect);
    let house = &*HOUSE;
    let cp = canvas_pal();
    let lit = hover.and_then(|h| zone_at(cam, rect, h));
    let faces = order(&seen);
    let on = facing(cam);
    let mut top_seen = false;
    let mut roofs = 0;
    for (n, i) in faces.iter().enumerate() {
        let f = &house.faces[*i];
        let colour = shade(base(f.paint, colours), f.normal, &seen);
        let outline: Vec<Pos2> = f.pts.iter().map(|q| seen.at(*q)).collect();
        let ink = Stroke::new(1.0, tone(colour, 0.42).gamma_multiply(0.9));
        fill(p, &outline, colour);
        edges(p, &outline, ink);
        if f.paint == Paint::Glass
            && let (Some(a), Some(c)) = (f.pts.first(), f.pts.get(2))
        {
            // A glint across the pane.
            let along = |t: f64, s: f64| add(*a, [0.0, (c[1] - a[1]) * t, (c[2] - a[2]) * s]);
            p.line_segment([seen.at(along(0.25, 0.35)), seen.at(along(0.55, 0.8))], Stroke::new(1.0, Color32::from_white_alpha(150)));
        }
        if f.paint == Paint::Roof {
            top_seen = true;
        }
        // After what lies on a face, the side's name (so what stands nearer, the eaves, covers it as it covers the side), and
        // the lit zone's part of it, over the door, the window and the name too.
        let last_on = faces.get(n + 1).is_none_or(|next| house.faces[*next].on != Some(f.on.unwrap_or(*i)));
        if last_on {
            let host = &house.faces[f.on.unwrap_or(*i)];
            let named = match host.paint {
                Paint::Wall | Paint::Floor => true,
                Paint::Roof => {
                    roofs += 1;
                    roof_label(&seen).map_or(roofs == 2, |s| host.normal[0].signum() == s)
                }
                _ => false,
            };
            if named && (names > 0.01 || on == Some(house.frames[host.frame].normal)) {
                let alpha = if on == Some(house.frames[host.frame].normal) { 1.0 } else { names };
                label(p, &seen, colours, alpha, host.frame);
            }
            if let Some(pts) = lit.and_then(|zone| part(host, zone)) {
                let shape: Vec<Pos2> = pts.iter().map(|q| seen.at(*q)).collect();
                fill(p, &shape, cp.hover.gamma_multiply(0.55));
            }
        }
    }
    // The ridge, a line of light along the roof's top.
    if top_seen {
        let y = D + OVER_GABLE;
        let ridge = Stroke::new(1.2, tone(rgb(colours.roof), 1.35));
        p.line_segment([seen.at([0.0, -y, house.ridge]), seen.at([0.0, y, house.ridge])], ridge);
    }
    let home = home_rect(rect);
    let home_lit = hover.is_some_and(|h| home.contains(h));
    let edge = if crate::style::canvas_dark() { Color32::from_rgb(150, 155, 165) } else { Color32::from_rgb(120, 124, 130) };
    crate::icons::paint(p, crate::icons::Icon::Home, home, if home_lit { cp.hover } else { edge });
}

/// The sides' names, each lettered in its side's plane, `alpha` of the way faded in: a side seen nearly edge on shows none.
/// A wall's reads along it, upright, over its door or window; the roof's and the floor's turn to read as upright as they can from where the eye is (the ViewCube's
/// top reads from the front alone, but the house has no square top). The roof's lies on the slope facing the eye, or over
/// both, folded at the ridge, where both face it well.
fn label(p: &Painter, seen: &Seen, colours: &Colours, alpha: f32, side: usize) {
    let house = &*HOUSE;
    let font_size = p.fonts(|f| f.font_image_size());
    for (frame, middle, right, up) in house.labels.iter().filter(|l| l.0 == side) {
        let normal = house.frames[*frame].normal.map(f64::from);
        if dot(normal, seen.back) < 0.3 {
            continue;
        }
        let name = SIDES.iter().find(|(n, ..)| *n == house.frames[*frame].normal).map_or("", |s| s.1);
        let ground = match *frame {
            TOP => rgb(colours.roof),
            BOTTOM => tone(rgb(colours.walls), 0.72),
            _ => rgb(colours.walls),
        };
        let ink = if light(ground) { Color32::from_rgb(34, 37, 43) } else { Color32::WHITE };
        let galley = p.layout_no_wrap(t(name).to_string(), crate::style::semibold_for(p, LABEL), ink);
        let size = galley.rect.size();
        if size.x <= 0.0 {
            continue;
        }
        // Where it lies and which way it reads: the wall's own; on the floor and the roof, the most upright way.
        let (mut middle, mut right, mut up, mut room) = (*middle, *right, *up, 2.0 * W);
        let mut fold = false;
        match *frame {
            TOP => {
                if let Some(s) = roof_label(seen) {
                    let n = slope(s);
                    let across = unit(cross([0.0, 1.0, 0.0], n));
                    (right, up) = upright(seen, n, &[[0., 1., 0.], across]);
                    middle = [s * house.eave / 2.0, 0.0, house.roof_at(house.eave / 2.0) + 0.004];
                    room = if right[1].abs() > 0.5 { 2.0 * (D + OVER_GABLE) } else { house.eave };
                } else {
                    fold = true;
                    (right, up) = upright(seen, [0.0, 0.0, 1.0], &[[1., 0., 0.], [0., 1., 0.]]);
                    room = if right[0].abs() > 0.5 { 2.0 * house.eave } else { 2.0 * (D + OVER_GABLE) };
                }
            }
            BOTTOM => {
                (right, up) = upright(seen, normal, &[[1., 0., 0.], [0., 1., 0.]]);
                room = if right[0].abs() > 0.5 { 2.0 * W } else { 2.0 * D };
            }
            RIGHT | LEFT => room = 2.0 * D,
            _ => {}
        }
        // Points to house units, as the side faces the eye; a long name is made to fit the side.
        let k = (1.0 / seen.scale).min(room * 0.86 / f64::from(size.x));
        let place = |x: f32, y: f32| -> Pos2 {
            let (dx, dy) = (f64::from(x - size.x / 2.0) * k, -f64::from(y - size.y / 2.0) * k);
            let mut q = add(middle, add(scale(right, dx), scale(up, dy)));
            if fold {
                q[2] = house.roof_at(q[0]) + 0.004;
            }
            seen.at(q)
        };
        let uv = vec2(1.0 / font_size[0].max(1) as f32, 1.0 / font_size[1].max(1) as f32);
        // A plate under it on a wall, so it reads over the door and the window.
        if matches!(*frame, FRONT | BACK | LEFT | RIGHT) {
            let (w, h, pad, cut) = (size.x, size.y, 3.0, 2.5);
            let plate = vec![
                place(-pad + cut, -pad + 2.0),
                place(w + pad - cut, -pad + 2.0),
                place(w + pad, -pad + 2.0 + cut),
                place(w + pad, h + pad - 2.0 - cut),
                place(w + pad - cut, h + pad - 2.0),
                place(-pad + cut, h + pad - 2.0),
                place(-pad, h + pad - 2.0 - cut),
                place(-pad, -pad + 2.0 + cut),
            ];
            fill(p, &plate, shade(tone(ground, 1.08), normal, seen).gamma_multiply(0.78 * alpha));
        }
        let mut mesh = Mesh::with_texture(TextureId::default());
        for row in &galley.rows {
            let first = mesh.vertices.len() as u32;
            mesh.indices.extend(row.row.visuals.mesh.indices.iter().map(|i| i + first));
            mesh.vertices.extend(row.row.visuals.mesh.vertices.iter().map(|v| {
                let at = row.pos + v.pos.to_vec2();
                Vertex { pos: place(at.x, at.y), uv: pos2(v.uv.x * uv.x, v.uv.y * uv.y), color: v.color.gamma_multiply(alpha) }
            }));
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

/// A roof slope's outward normal, the right one's (`s` 1) or the left one's (-1).
fn slope(s: f64) -> P3 {
    unit([s * (ZR - ZE), 0.0, W])
}

/// The slope the roof's name lies on, the right one's (1) or the left one's (-1): the one facing the eye, or none where both
/// face it well and the name lies over both, folded at the ridge.
fn roof_label(seen: &Seen) -> Option<f64> {
    let facing = [1.0, -1.0].map(|s| dot(slope(s), seen.back));
    if facing.iter().all(|f| *f > 0.35) { None } else { Some(if facing[0] >= facing[1] { 1.0 } else { -1.0 }) }
}

/// Of `rights` (and each turned the other way), the way along a face whose outward normal is `normal` that reads most upright
/// from `seen`: the way the lettering runs, and the way up it.
fn upright(seen: &Seen, normal: P3, rights: &[P3]) -> (P3, P3) {
    let mut best = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], f64::NEG_INFINITY);
    for r in rights.iter().flat_map(|r| [*r, scale(*r, -1.0)]) {
        let up = cross(normal, r);
        let score = dot(r, seen.right) + dot(up, seen.up);
        if score > best.2 {
            best = (r, up, score);
        }
    }
    (best.0, best.1)
}

/// Where the house stands in view `view`: left of `corner` (the navigation bar's top left corner, or the view's), level
/// with it. None where the view is too small to hold it.
pub(crate) fn rect(view: Rect, corner: Pos2) -> Option<Rect> {
    let rect = Rect::from_min_size(pos2(corner.x - GAP - SIZE, corner.y), vec2(SIZE, SIZE));
    view.shrink(2.0).contains_rect(rect).then_some(rect)
}

/// Where the house stands in a view with no navigation bar (the family's): in its top right corner.
pub(crate) fn corner(view: Rect) -> Pos2 {
    view.right_top() + vec2(-6.0, 12.0)
}

/// Whether `at` is on `gizmo` standing at `nav`: the house or its Home, or the triad.
pub(crate) fn on_gizmo(gizmo: Gizmo, nav: Nav, at: Pos2) -> bool {
    match gizmo {
        Gizmo::House => on(nav.canvas, nav.corner, at),
        Gizmo::Triad => Orbit::triad_rect(nav.canvas, nav.corner).is_some_and(|r| r.contains(at)),
    }
}

/// Whether `at` is on the house or its Home, standing left of `corner` in `view`.
pub(crate) fn on(view: Rect, corner: Pos2, at: Pos2) -> bool {
    rect(view, corner).is_some_and(|r| r.contains(at) || home_rect(r).contains(at))
}

/// The views of a family the house can orient its {3D} to: its plans from above and below, its elevations from their sides.
pub(crate) fn family_views() -> Vec<(Kind, String, Target)> {
    use bimcraft_core::family::views::{Side, Which};
    Which::ALL
        .into_iter()
        .map(|w| match w {
            Which::Plan => (Kind::FloorPlan, t("Ref. Level").to_string(), Target::Look(-90.0, 89.0)),
            Which::Ceiling => (Kind::CeilingPlan, t("Ref. Level").to_string(), Target::Look(-90.0, -89.0)),
            Which::Elevation(side) => {
                let azimuth = match side {
                    Side::Front => -90.0,
                    Side::Back => 90.0,
                    Side::Left => 180.0,
                    Side::Right => 0.0,
                };
                (Kind::Elevation, t(side.name()).to_string(), Target::Look(azimuth, 0.0))
            }
        })
        .collect()
}

/// Home, the little house over the big one's top left corner.
pub(crate) fn home_rect(house: Rect) -> Rect {
    Rect::from_min_size(house.left_top() + vec2(-2.0, -4.0), vec2(18.0, 18.0))
}

/// Which way a 3D view is turned from its corner: the view house or the navigation triad, never both. The project's 3D view
/// shows the house unless the user picks the triad; the family's {3D} the triad unless the user picks the house (both menus
/// offer the choice, and Settings keeps it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gizmo {
    #[default]
    House,
    Triad,
}

impl Gizmo {
    fn word(self) -> &'static str {
        match self {
            Gizmo::House => "house",
            Gizmo::Triad => "triad",
        }
    }

    fn read(v: &Value, base: Gizmo) -> Gizmo {
        match v.as_str() {
            Some("house") => Gizmo::House,
            Some("triad") => Gizmo::Triad,
            _ => base,
        }
    }
}

/// The gizmo each kind of 3D view shows: the project's, and the families'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gizmos {
    pub project: Gizmo,
    pub family: Gizmo,
}

impl Default for Gizmos {
    fn default() -> Self {
        Gizmos { project: Gizmo::House, family: Gizmo::Triad }
    }
}

impl Gizmos {
    pub(crate) fn to_json(self) -> Value {
        json!({"project": self.project.word(), "family": self.family.word()})
    }

    /// What `v` says, each of its two read alone; what it doesn't say (or says wrong) as `base` has it.
    pub(crate) fn from_json(v: &Value, base: Gizmos) -> Gizmos {
        Gizmos { project: Gizmo::read(&v["project"], base.project), family: Gizmo::read(&v["family"], base.family) }
    }
}

/// Where a 3D view's gizmo stands: `canvas`, the part of the window the view's picture takes (in the family editor, above
/// the view's own pane too, under the ribbon as the project's), and `corner`, which it stands left of, level with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Nav {
    pub canvas: Rect,
    pub corner: Pos2,
}

/// What a view of the project or of a family can be oriented to, as the house's menu lists it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    /// A view of the project (with `true`, a level's reflected ceiling plan): the core's `orient_to_view` says how.
    View(Id, bool),
    /// A family's view, which looks from a side: the camera's azimuth and elevation.
    Look(f64, f64),
}

/// What the gizmo's menu (the house's or the triad's) offers: whether the view is in perspective (none where it can't be),
/// the current axonometric preset, whether it shows the un-oriented default 3D view, the views to orient to by kind (each
/// with its name) and which one is current, and which gizmo shows.
#[derive(Clone, Debug, Default)]
pub(crate) struct Menu {
    pub perspective: Option<bool>,
    pub axonometric: Option<&'static str>,
    pub default_orientation: bool,
    pub views: Vec<(Kind, String, Target)>,
    pub current: Option<Target>,
    pub gizmo: Gizmo,
}

/// What the house was asked for in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    /// A click on a zone: look from it (azimuth, elevation).
    Look(f64, f64),
    /// A drag on the house, by this much on screen: orbit.
    Turn(egui::Vec2),
    /// Home, by its icon or the menu.
    Home,
    /// Back to the un-oriented, uncut default 3D view of the whole model.
    Default3D,
    Fit,
    /// Perspective (true) or parallel.
    Perspective(bool),
    /// An axonometric preset: isometric, military, cavalier or free.
    Axonometric(&'static str),
    Orient(Target),
    /// House Colors…
    Colours,
    /// The house or the triad instead.
    Gizmo(Gizmo),
}

/// Where the pointer was over the house in the last frame it was shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Over {
    /// Over its square (or dragging it), and where.
    pub at: Option<Pos2>,
    pub dragging: bool,
}

impl Orbit {
    /// The house's widget for the frame, over the view's own in `view`, left of `corner`: what the pointer is over, and what
    /// a click, a drag or its menu (`menu`, asked for only while it is open) asks for. The camera it works from is the one on
    /// screen, which the user sees. Its square, where it stands.
    pub(crate) fn house_input(&mut self, ui: &Ui, view: Rect, corner: Pos2, menu: &dyn Fn() -> Menu) -> (Option<Ask>, Option<Rect>) {
        let was_dragging = self.house.dragging;
        self.house = Over::default();
        let (Some(cam), Some(rect)) = (self.camera, rect(view, corner)) else { return (None, None) };
        let home = home_rect(rect);
        let response = ui.interact(rect.union(home), ui.id().with("view-house"), Sense::click_and_drag());
        let mut ask = None;
        let zone_of = |at: Pos2| if home.contains(at) { None } else { zone_at(&cam, rect, at) };
        if let Some(at) = response.hover_pos() {
            self.house.at = Some(at);
            if home.contains(at) || zone_of(at).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
        if response.dragged() && (was_dragging || response.drag_started()) {
            self.house.dragging = true;
            self.house.at = response.interact_pointer_pos().or(self.house.at);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let d = response.drag_delta();
            if d != egui::Vec2::ZERO {
                ask = Some(Ask::Turn(d));
            }
        }
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            ask = if home.contains(at) { Some(Ask::Home) } else { zone_of(at).map(look).map(|(a, e)| Ask::Look(a, e)) };
        }
        response.context_menu(|ui| {
            if let Some(chosen) = menu_items(ui, &menu()) {
                ask = Some(chosen);
                ui.close();
            }
        });
        (ask, Some(rect))
    }

    /// How far the house's names have faded in: in while the pointer is over it or drags it.
    pub(crate) fn house_names(&self, ctx: &egui::Context) -> f32 {
        let on = self.house.at.is_some() || self.house.dragging;
        ctx.animate_bool_with_time(egui::Id::new(("view-house-names", self.name)), on, 0.15)
    }

    /// The house drawn over the view in `view`, left of `corner`, as `cam` shows it, in `colours`.
    pub(crate) fn house_draw(&self, p: &Painter, view: Rect, corner: Pos2, cam: &Camera, colours: &Colours) {
        let Some(rect) = rect(view, corner) else { return };
        let names = self.house_names(p.ctx());
        draw(p, cam, rect, self.house.at, names, colours);
    }

    /// The gizmo that shows, drawn at `nav` as `cam` turns it (the house in `colours`).
    pub(crate) fn nav_draw(&self, p: &Painter, nav: Nav, cam: &Camera, colours: &Colours) {
        match self.gizmo {
            Gizmo::House => self.house_draw(p, nav.canvas, nav.corner, cam, colours),
            Gizmo::Triad => self.triad_draw(p, nav.canvas, nav.corner, cam),
        }
    }
}

/// The house's menu, as the ViewCube's, and the triad's: what was chosen.
pub(crate) fn menu_items(ui: &mut Ui, menu: &Menu) -> Option<Ask> {
    let mut chosen = None;
    if ui.button(t(msg!("Go Home"))).clicked() {
        chosen = Some(Ask::Home);
    }
    if ui.button(t("Zoom to Fit")).clicked() {
        chosen = Some(Ask::Fit);
    }
    if let Some(on) = menu.perspective {
        ui.separator();
        if ui.radio(on, t(msg!("Perspective"))).clicked() && !on {
            chosen = Some(Ask::Perspective(true));
        }
        if ui.radio(!on, t(msg!("Parallel"))).clicked() && on {
            chosen = Some(Ask::Perspective(false));
        }
        ui.menu_button(t(msg!("Axonometric")), |ui| {
            for (label, kind) in [
                (msg!("Isometric"), "isometric"),
                (msg!("Military"), "military"),
                (msg!("Cavalier"), "cavalier"),
                (msg!("Free Axonometric"), "free"),
            ] {
                let active = menu.axonometric == Some(kind);
                if ui.radio(active, t(label)).clicked() && !active {
                    chosen = Some(Ask::Axonometric(kind));
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    ui.menu_button(t(msg!("Orient to View")), |ui| {
        if ui.radio(menu.default_orientation, t(msg!("Default 3D View"))).clicked() && !menu.default_orientation {
            chosen = Some(Ask::Default3D);
            ui.close();
        }
        ui.separator();
        for kind in Kind::ALL {
            let views: Vec<_> = menu.views.iter().filter(|v| v.0 == kind).collect();
            if views.is_empty() {
                continue;
            }
            ui.menu_button(t(kind.name()), |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (_, name, target) in views {
                        let active = menu.current == Some(*target);
                        if ui.radio(active, name.as_str()).clicked() && !active {
                            chosen = Some(Ask::Orient(*target));
                            ui.close();
                        }
                    }
                });
            });
        }
    });
    ui.separator();
    for (gizmo, label) in [(Gizmo::House, msg!("View House")), (Gizmo::Triad, msg!("Navigation Triad"))] {
        if ui.radio(menu.gizmo == gizmo, t(label)).clicked() && menu.gizmo != gizmo {
            chosen = Some(Ask::Gizmo(gizmo));
        }
    }
    if ui.button(t(msg!("House Colors…"))).clicked() {
        chosen = Some(Ask::Colours);
    }
    chosen
}

/// A camera's glide toward another, a click's turn and then its fit: where it started, where it goes, how far it has come
/// (0 to 1), and whether the view fits the model once it arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glide {
    pub from: Camera,
    pub to: Camera,
    pub done: f64,
    pub then_fit: bool,
}

impl Glide {
    /// The camera `done` of the way there, eased in and out: the short way round, the scale by ratio.
    pub(crate) fn at(&self) -> Camera {
        let s = self.done.clamp(0.0, 1.0);
        let s = s * s * (3.0 - 2.0 * s);
        let turn = (self.to.azimuth - self.from.azimuth + 540.0).rem_euclid(360.0) - 180.0;
        let ratio = if self.from.scale > 0.0 && self.to.scale > 0.0 { (self.to.scale / self.from.scale).powf(s) } else { 1.0 };
        Camera {
            azimuth: self.from.azimuth + turn * s,
            elevation: self.from.elevation + (self.to.elevation - self.from.elevation) * s,
            scale: self.from.scale * ratio,
            target: std::array::from_fn(|i| self.from.target[i] + (self.to.target[i] - self.from.target[i]) * s),
            ..self.to
        }
    }
}

/// House Colors: the roof's, the walls', the door's and the window's swatches, and Reset. Whether it stays open.
pub(crate) fn colours_dialog(ctx: &egui::Context, colours: &mut Colours) -> bool {
    let mut open = true;
    let modal = crate::popup::Modal::new(egui::Id::new("view-house-colours"), t(msg!("House Colors"))).width(320.0).show(ctx, |ui| {
        crate::popup::body(ui, |ui| {
            ui.label(t(msg!("The colours of the view house in the corner of the 3D views.")));
            ui.add_space(6.0);
            egui::Grid::new("view-house-colours-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                for (label, c) in [
                    (msg!("Roof"), &mut colours.roof),
                    (msg!("Walls"), &mut colours.walls),
                    (msg!("Door"), &mut colours.door),
                    (msg!("Window"), &mut colours.window),
                ] {
                    ui.label(t(label));
                    crate::colour::srgb(ui, c);
                    ui.end_row();
                }
            });
        });
        crate::popup::footer(ui, |ui| {
            if ui.button(t("Close")).clicked() {
                open = false;
            }
            if ui.button(t(msg!("Reset"))).clicked() {
                *colours = Colours::default();
            }
        });
    });
    open && !modal.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(azimuth: f64, elevation: f64) -> Camera {
        Camera { azimuth, elevation, scale: 1.0, target: [0.0; 3], width: 100, height: 100, lens: None, oblique: None }
    }

    fn square() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(SIZE, SIZE))
    }

    #[test]
    fn the_home_view_sees_the_front_with_its_door_the_right_side_with_its_window_and_the_roof() {
        let seen = sides_seen(&cam(-45.0, 30.0), square());
        let names: Vec<&str> = seen.iter().map(|s| s.1).collect();
        assert_eq!(names, ["TOP", "FRONT", "RIGHT"]);
        // The door is on the front and the window on the right: their faces lie on those sides.
        let house = &*HOUSE;
        let on = |paint: Paint| house.faces.iter().find(|f| f.paint == paint).map(|f| house.frames[f.frame].normal);
        assert_eq!((on(Paint::Door), on(Paint::Glass)), (Some([0, -1, 0]), Some([1, 0, 0])));
    }

    #[test]
    fn every_side_edge_and_corner_seen_is_picked_where_it_shows_and_looks_from_its_direction() {
        let c = cam(-45.0, 30.0);
        // Of the front-right-top corner's 27 zones, those whose every direction faces the eye.
        for x in -1..=1i8 {
            for y in -1..=1i8 {
                for z in -1..=1i8 {
                    let zone = [x, y, z];
                    if zone == [0, 0, 0] || x < 0 || y > 0 || z < 0 {
                        continue;
                    }
                    let at = zone_points(&c, square(), zone);
                    assert!(!at.is_empty(), "{zone:?} shows");
                    let (az, el) = look(zone);
                    let back = [
                        el.to_radians().cos() * az.to_radians().cos(),
                        el.to_radians().cos() * az.to_radians().sin(),
                        el.to_radians().sin(),
                    ];
                    let d = unit(zone.map(f64::from));
                    assert!(dot(back, d) > 0.99, "{zone:?} looks from its direction");
                }
            }
        }
    }

    #[test]
    fn an_edge_lights_on_both_its_sides_and_a_corner_on_three() {
        let c = cam(-45.0, 30.0);
        let house = &*HOUSE;
        let seen = Seen::new(&c, square());
        let sides = |zone: Zone| {
            let mut frames: Vec<usize> =
                order(&seen).into_iter().filter(|i| part(&house.faces[*i], zone).is_some()).map(|i| house.faces[i].frame).collect();
            frames.sort_unstable();
            frames.dedup();
            frames
        };
        assert_eq!(sides([1, -1, 0]), [FRONT, RIGHT]);
        assert_eq!(sides([1, -1, 1]), [FRONT, RIGHT, TOP]);
        assert_eq!(sides([0, -1, 0]), [FRONT]);
    }

    #[test]
    fn a_glide_turns_the_short_way_round_and_arrives() {
        let g = Glide { from: cam(170.0, 0.0), to: cam(-170.0, 30.0), done: 0.5, then_fit: true };
        let mid = g.at();
        assert!((mid.azimuth - 180.0).abs() < 1e-9 && (mid.elevation - 15.0).abs() < 1e-9, "{mid:?}");
        let end = Glide { done: 1.0, ..g }.at();
        assert!(((end.azimuth - -170.0).rem_euclid(360.0)).abs() < 1e-9);
    }

    #[test]
    fn colours_read_back_and_a_bad_one_keeps_the_default() {
        let c = Colours { roof: [1, 2, 3], ..Colours::default() };
        assert_eq!(Colours::from_json(&c.to_json(), Colours::default()), c);
        let v = json!({"roof": "red", "door": [300, 0, 0]});
        assert_eq!(Colours::from_json(&v, Colours::default()), Colours::default());
    }
}
