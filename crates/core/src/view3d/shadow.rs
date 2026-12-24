//! Cast shadows: what stands between a view's light and a face darkens it. The scene's opaque triangles are drawn once
//! from the light, depths only (a shadow map), with the rasterizer the picture uses; a pixel of the picture is then in
//! shadow where its model point lies behind the map's depth. The map depends on the scene, the light and what the view
//! shows, never on the camera, and the scene keeps it: turning the view makes none.

use std::sync::{Arc, Mutex};

use super::light::Shade;
use super::{Boxed, Camera, P3, Scene, Tri, add, dot, mul, sub};
use crate::graphics::Look;
use crate::ids::Id;

/// The size of the map's texels the map aims at, mm; the most texels along a side, and in all (a map is drawn again after
/// each edit, and four million texels take a second of a tower); and the least along a side.
const TEXEL: f64 = 25.0;
const MOST: f64 = 4096.0;
const MOST_IN_ALL: f64 = 4_194_304.0;
const LEAST: f64 = 16.0;
/// How clear a surface is, percent, from which it casts no shadow: glass doesn't, a roof made a little see-through does.
pub const CLEAR: u8 = 50;
/// What Hidden Line leaves of the paper on a face in shadow, and on a face turned from the light.
pub const HIDDEN_LINE_TONE: f64 = 0.8;
/// The maps a scene keeps: the window's view and one other (a sheet's, a second view's).
const KEPT: usize = 2;

/// The scene's depths as the light sees them.
pub struct ShadowMap {
    cam: Camera,
    width: usize,
    height: usize,
    depth: Vec<f32>,
    /// A texel's size in the model, mm.
    texel: f64,
}

impl ShadowMap {
    /// A texel's size in the model, mm.
    pub fn texel(&self) -> f64 {
        self.texel
    }

    /// The map's size, texels.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// How much of the light reaches model point `p` of a face whose normal, on the side seen, is `n`: 1 in the open, 0 in
    /// shadow, between at a shadow's edge (the map's nine texels round the point). The point is tested a little out along
    /// the normal, so a face doesn't shade itself and no light leaks where it meets what shades it: 0.4 of a texel for a
    /// face square to the light, up to 2.3 for one edge on to it, whose depth in the map changes most from texel to texel
    /// (the nine reach 2.1 texels across a corner).
    pub fn lit(&self, p: P3, n: P3) -> f64 {
        let (toward, ..) = self.cam.axes();
        let facing = dot(n, toward).clamp(-1.0, 1.0);
        let out = 0.4 + 1.9 * (1.0 - facing * facing).max(0.0).sqrt();
        let (x, y, z) = self.cam.project(add(p, mul(n, self.texel * out)));
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            return 1.0;
        }
        let bias = self.texel * 0.5;
        let (cx, cy) = (x.floor() as i64, y.floor() as i64);
        let mut open = 0u32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (tx, ty) = (cx + dx, cy + dy);
                // Past the map's edge nothing was drawn: lit.
                let nearer = (tx >= 0 && ty >= 0 && (tx as usize) < self.width && (ty as usize) < self.height)
                    .then(|| self.depth.get(ty as usize * self.width + tx as usize))
                    .flatten()
                    .is_some_and(|d| f64::from(*d) > z + bias);
                open += u32::from(!nearer);
            }
        }
        f64::from(open) / 9.0
    }
}

impl ShadowMap {
    /// What a cast shadow leaves of the colour of a face at `p` whose normal, on the side seen, is `n`: 1 in the open.
    /// Shaded, a face in shadow shows what one edge on to the light does; Hidden Line (`flat`), one tone for a face in
    /// shadow and a face turned from the light.
    pub(crate) fn leaves(&self, shade: &Shade, flat: bool, p: P3, n: P3) -> f64 {
        let facing = dot(n, shade.toward) > 0.0;
        let share = if facing { self.lit(p, n) } else { 0.0 };
        if flat {
            1.0 - (1.0 - HIDDEN_LINE_TONE) * (1.0 - share)
        } else {
            let open = shade.of(n);
            if facing && open > 1e-9 { shade.shadowed(n, share) / open } else { 1.0 }
        }
    }
}

/// Where the ray of `cam`'s pixel at `(x, y)` meets the plane through `on` whose normal is `n`: the model point the pixel
/// shows of a face in that plane, worked out in `f64`. The picture's own depth `z` there, an `f32`, only says where along the
/// ray to start: far from the camera it is metres coarse.
pub(crate) fn on_plane(cam: &Camera, at: (f64, f64), z: f32, on: P3, n: P3) -> P3 {
    let a = cam.point_at(at, f64::from(z));
    let ray = sub(cam.point_at(at, f64::from(z) + 1.0), a);
    let along = dot(ray, n);
    let s = if along.abs() > 1e-9 { dot(sub(on, a), n) / along } else { 0.0 };
    if s.is_finite() && s.abs() < 1e7 { add(a, mul(ray, s)) } else { a }
}

/// The maps a scene has made, each with the light and the look it was made for.
#[derive(Default)]
pub(crate) struct Kept(Mutex<Vec<(P3, Look, Arc<ShadowMap>)>>);

impl Scene {
    /// The shadow map of what `look` shows, for a light that stands `toward` in the model (a unit vector): kept by the
    /// scene, so made once for every camera, and again only for another light or another look of what casts
    /// ([`Look::casts_as`]). None where nothing casts, or when cancelled.
    pub fn shadow_map(&self, look: &Look, toward: P3, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Arc<ShadowMap>> {
        if !toward.iter().all(|x| x.is_finite()) {
            return None;
        }
        if let Ok(kept) = self.shadows.0.lock()
            && let Some((.., map)) = kept.iter().find(|(l, of, _)| *l == toward && of.casts_as(look))
        {
            return Some(Arc::clone(map));
        }
        let map = Arc::new(self.make_shadow_map(look, toward, cancelled)?);
        if let Ok(mut kept) = self.shadows.0.lock() {
            kept.insert(0, (toward, look.clone(), Arc::clone(&map)));
            kept.truncate(KEPT);
        }
        Some(map)
    }

    /// How many shadow maps the scene holds now.
    pub fn shadow_maps(&self) -> usize {
        self.shadows.0.lock().map_or(0, |k| k.len())
    }

    fn make_shadow_map(&self, look: &Look, toward: P3, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<ShadowMap> {
        let plain = look.is_plain();
        // What casts: what the view shows that isn't clear. The ground receives, and casts where it falls in the map,
        // but the map is fitted to what stands on it.
        let casts = |t: &Tri| (plain || t.seen_in(look)) && look.forms_show(t.vis, false) && t.alpha(look) < CLEAR;
        let ground = |owner: Id| self.grounds.contains(&owner);
        // Looking down the light: the camera's back is toward it.
        let aim = Camera {
            azimuth: toward[1].atan2(toward[0]).to_degrees(),
            elevation: toward[2].clamp(-1.0, 1.0).asin().to_degrees(),
            scale: 1.0,
            target: [0.0; 3],
            width: 1,
            height: 1,
            lens: None,
            oblique: None,
        };
        let (back, right, up) = aim.axes();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let section = look.section_box();
        let inside = |p: P3| section.is_none_or(|(a, b)| (0..3).all(|i| p[i] >= a[i] && p[i] <= b[i]));
        for (i, t) in self.tris.iter().enumerate() {
            if i % 4096 == 0 && cancelled() {
                return None;
            }
            if !casts(&t) || ground(t.owner) {
                continue;
            }
            for p in t.p.iter().filter(|p| inside(**p)) {
                let at = [dot(*p, right), dot(*p, up), dot(*p, back)];
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(at[k]), hi[k].max(at[k]));
                }
            }
        }
        if !lo.iter().chain(&hi).all(|x| x.is_finite()) {
            return None;
        }
        // A margin of four texels, and as fine as the size lets it be.
        let (wide, high) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
        let scale = (1.0 / TEXEL).min((MOST - 8.0) / wide.max(high)).min((MOST_IN_ALL / (wide * high)).sqrt());
        let side = |k: usize| (((hi[k] - lo[k]) * scale).ceil() + 8.0).clamp(LEAST, MOST) as usize;
        let (width, height) = (side(0), side(1));
        let middle: P3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        let target = add(add(mul(right, middle[0]), mul(up, middle[1])), mul(back, middle[2]));
        let cam = Camera { scale, target, width: width as u32, height: height as u32, ..aim };
        // Three buffers while it is drawn, 50 MB at the most: a machine with no room to spare draws the view without shadows.
        let needs = (width * height * 12) as u64;
        if crate::memory::free().is_some_and(|free| free < needs.saturating_mul(4)) {
            return None;
        }
        let mut depth = vec![f32::NEG_INFINITY; width * height];
        let mut hit = vec![u32::MAX; width * height];
        let mut lit = vec![0.0; width * height];
        let cut = section.map(|b| Boxed::new(&cam, b));
        self.raster_cancellable(
            (&cam, None, cut.as_ref()),
            (width, height),
            casts,
            None,
            &|_| None,
            (&mut depth, &mut hit, &mut lit),
            cancelled,
        );
        if cancelled() {
            return None;
        }
        Some(ShadowMap { cam, width, height, depth, texel: 1.0 / scale })
    }
}

/// Why a view lit by `light` casts no shadow though asked to, in words that say what to change; None when it casts them.
pub fn why_not(m: &crate::model::Model, light: super::light::Light) -> Option<&'static str> {
    use super::light::Light;
    match light {
        Light::Viewer => Some("the light is the viewer's, which lights whatever is seen: give the view a fixed light or the sun"),
        Light::Fixed { .. } => None,
        Light::Sun(at) => match at.sun(m) {
            Err(_) => Some("the project has no place for the sun to stand over: set its location, or give the view a fixed light"),
            Ok(sun) if sun.down() => Some("the sun is down at that date and time, so the view is lit from the viewer"),
            Ok(_) => None,
        },
    }
}
