//! Cast shadows: what stands between a view's light and a face darkens it. The scene's opaque triangles are drawn once
//! from the light, depths only (a shadow map), with the rasterizer the picture uses; a pixel of the picture is then in
//! shadow where its model point lies behind the map's depth. The map depends on the scene, the light and what the view
//! shows, never on the camera, and the scene keeps it: turning the view makes none.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::light::Shade;
use super::{Boxed, Camera, P3, Patch, Scene, Tri, add, dot, mul, sub};
use crate::graphics::Look;
use crate::model::Id;

/// The size of the map's texels the map aims at, mm; the most texels along a side, and in all (a map is drawn again after
/// each edit, and four million texels take a second of a tower: more would do for paper alone, once the card draws the
/// window's shadows); and the least along a side.
const TEXEL: f64 = 25.0;
const MOST: f64 = 4096.0;
const MOST_IN_ALL: f64 = 4_194_304.0;
const LEAST: f64 = 16.0;
/// How far out along its face's normal a point is tested, in texels: this for a face square to the light, and this much
/// more for one edge on to it, whose depth in the map changes most from texel to texel (the nine texels round a point
/// reach 2.1 across a corner). And the depth, in texels, a point may lie behind the map's and still be lit. A painter
/// that samples the map another way (the card's shader) reads these three, so the two cannot drift.
pub const OUT_SQUARE: f64 = 0.4;
pub const OUT_EDGE_ON: f64 = 1.9;
pub const DEPTH_SPARE: f64 = 0.5;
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
    /// How many of its texels were drawn to make it: all of them, or after an edit those round what the edit touched.
    drawn: usize,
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

    /// How many of its texels were drawn to make it: all of them, or after an edit only those round what the edit
    /// touched, the rest being the map before's.
    pub fn drawn(&self) -> usize {
        self.drawn
    }

    /// The map's depths, a row of texels after another from the top: how near the light what it sees there is, mm toward
    /// it from [`Frame::target`], and negative infinity where it sees nothing.
    pub fn depths(&self) -> &[f32] {
        &self.depth
    }

    /// Where the map lies in the model: what a painter that samples it itself (the card's shader) places a point by.
    pub fn frame(&self) -> Frame {
        let (back, right, up) = self.cam.axes();
        Frame { right, up, back, target: self.cam.target, scale: self.cam.scale }
    }

    /// How much of the light reaches model point `p` of a face whose normal, on the side seen, is `n`: 1 in the open, 0 in
    /// shadow, between at a shadow's edge. The point is tested a little out along the normal ([`OUT_SQUARE`],
    /// [`OUT_EDGE_ON`]), so a face doesn't shade itself and no light leaks where it meets what shades it. The nine texels
    /// round it are weighed by where it lies in its own: a window two texels wide centred on the point, so the edge of a
    /// shadow is smooth however near the camera stands, not a comb of texels.
    pub fn lit(&self, p: P3, n: P3) -> f64 {
        let (toward, ..) = self.cam.axes();
        let facing = dot(n, toward).clamp(-1.0, 1.0);
        let out = OUT_SQUARE + OUT_EDGE_ON * (1.0 - facing * facing).max(0.0).sqrt();
        let (x, y, z) = self.cam.project(add(p, mul(n, self.texel * out)));
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            return 1.0;
        }
        let spare = self.texel * DEPTH_SPARE;
        let (cx, cy) = (x.floor(), y.floor());
        let (fx, fy) = (x - cx, y - cy);
        let (cx, cy) = (cx as i64, cy as i64);
        // Whether the map's texel is nearer the light than the point: past the map's edge nothing was drawn.
        let shaded = |tx: i64, ty: i64| {
            (tx >= 0 && ty >= 0 && (tx as usize) < self.width && (ty as usize) < self.height)
                .then(|| self.depth.get(ty as usize * self.width + tx as usize))
                .flatten()
                .is_some_and(|d| f64::from(*d) > z + spare)
        };
        let mut dark = 0.0;
        for (dy, wy) in [(-1, 1.0 - fy), (0, 1.0), (1, fy)] {
            for (dx, wx) in [(-1, 1.0 - fx), (0, 1.0), (1, fx)] {
                if shaded(cx + dx, cy + dy) {
                    dark += wx * wy;
                }
            }
        }
        (1.0 - dark / 4.0).clamp(0.0, 1.0)
    }
}

/// Where a [`ShadowMap`] lies in the model. Model point `p` falls in the map at texel
/// `(width / 2 + (p - target)·right × scale, height / 2 - (p - target)·up × scale)`, and is `(p - target)·back` mm toward
/// the light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub right: P3,
    pub up: P3,
    /// Toward the light.
    pub back: P3,
    pub target: P3,
    /// Texels a mm.
    pub scale: f64,
}

impl ShadowMap {
    /// What a cast shadow leaves of the colour of a face at `p` whose normal, on the side seen, is `n`: 1 in the open.
    /// Shaded, a face in shadow shows what one turned straight from the light does; Hidden Line (`flat`), one tone for a face in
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
        let map = Arc::new(self.make_shadow_map(look, toward, None, cancelled)?);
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

    /// What casts a shadow in `look`: what it shows that is less than half clear.
    fn casts<'a>(&'a self, look: &'a Look) -> impl Fn(&Tri) -> bool + 'a {
        let plain = look.is_plain();
        move |t: &Tri| (plain || t.seen_in(look)) && look.forms_show(t.vis, false) && t.alpha(look) < CLEAR
    }

    /// The camera a shadow map of what `look` shows is drawn through, for a light that stands `toward`, and the size of
    /// its texels in the model, mm: looking down the light (its back is `toward`), over what casts that isn't ground,
    /// inside the view's section box. The ground receives, and casts where it falls in the map, but the map is fitted
    /// to what stands on it. None where nothing casts, or when cancelled. Whoever draws the map (the processor here, the
    /// card from its own mesh) draws it through this.
    pub fn shadow_fit(&self, look: &Look, toward: P3, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<(Camera, f64)> {
        self.shadow_fit_over(look, toward, None, cancelled)
    }

    /// [`shadow_fit`](Self::shadow_fit) of the scene with an edit's `patch` over it: less what the patch says is gone,
    /// with the patch's own triangles.
    fn shadow_fit_over(
        &self,
        look: &Look,
        toward: P3,
        patch: Option<(&Patch, &BTreeSet<Id>)>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<(Camera, f64)> {
        // Ground the edit brought is ground: the patch's scene knows none of its own.
        let (patch, grounds) = (patch.map(|p| p.0), patch.map_or(&self.grounds, |p| p.1));
        if !toward.iter().all(|x| x.is_finite()) {
            return None;
        }
        let casts = self.casts(look);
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
        let mut take = |p: P3| {
            let at = [dot(p, right), dot(p, up), dot(p, back)];
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(at[k]), hi[k].max(at[k]));
            }
        };
        // A box being dragged casts as the box before it did.
        let section = look.shadow_section();
        // A face the box cuts may have no corner inside it: what counts is the box round the face, cut to the section
        // box, which holds whatever of the face the box keeps.
        let mut face = |t: &Tri| reach(t, section, &mut take);
        for (i, t) in self.tris.iter().enumerate() {
            if i % 4096 == 0 && cancelled() {
                return None;
            }
            if casts(&t) && !grounds.contains(&t.owner) && !patch.is_some_and(|p| p.gone.contains(&t.owner)) {
                face(&t);
            }
        }
        for t in patch.iter().flat_map(|p| p.scene.tris.iter()) {
            if casts(&t) && !grounds.contains(&t.owner) {
                face(&t);
            }
        }
        if !lo.iter().chain(&hi).all(|x| x.is_finite()) {
            return None;
        }
        // A margin of four texels, and as fine as the sizes let it be.
        let (wide, high) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
        let scale = (1.0 / TEXEL).min((MOST - 8.0) / wide.max(high)).min((MOST_IN_ALL / (wide * high)).sqrt());
        let side = |k: usize| (((hi[k] - lo[k]) * scale).ceil() + 8.0).clamp(LEAST, MOST) as u32;
        let middle: P3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        let target = add(add(mul(right, middle[0]), mul(up, middle[1])), mul(back, middle[2]));
        Some((Camera { scale, target, width: side(0), height: side(1), ..aim }, 1.0 / scale))
    }

    /// The shadow map of the scene with an edit's `patch` over it, which makes `after` of the scene's model, as
    /// [`shadow_map`](Self::shadow_map) makes one of a scene: what the scene holds less what the patch says is gone, and
    /// the patch's own triangles. It starts from the scene's own map, made and kept here where the scene has none for
    /// this light yet (so the edits after a change of light each draw a part, not the first one alone), and draws again
    /// only the texels round what casts otherwise than before; where nothing does (an edit to glass, a change of light)
    /// it is the scene's own map, the same `Arc`, which whoever holds it need not send again. Else it is the patch's,
    /// not the scene's: whoever holds the patch keeps it. None where nothing casts, or when cancelled.
    pub fn shadow_map_over(
        &self,
        look: &Look,
        toward: P3,
        patch: &Patch,
        after: &crate::model::Model,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Arc<ShadowMap>> {
        if patch.gone.is_empty() && patch.scene.tris.len() == 0 {
            return self.shadow_map(look, toward, cancelled);
        }
        if !toward.iter().all(|x| x.is_finite()) {
            return None;
        }
        // Ground the edit brought is ground: the patch's scene knows none of its own.
        let grounds = super::grounds_of(after);
        if let Some(base) = self.shadow_map(look, toward, cancelled) {
            match self.touch_shadow_map(&base, look, patch, &grounds, cancelled) {
                Touched::Nothing => return Some(base),
                Touched::Part(map) => return Some(Arc::new(map)),
                Touched::Cancelled => return None,
                Touched::Past => {}
            }
        }
        if cancelled() {
            return None;
        }
        self.make_shadow_map(look, toward, Some((patch, &grounds)), cancelled).map(Arc::new)
    }

    /// `base`, the scene's own map, with an edit's `patch` over it: its depths, drawn again only in the rectangle round
    /// the triangles the patch says are gone and the patch's own, through a camera of the map's axes and scale moved by
    /// whole texels, so what it draws falls where the whole map's would. None where the edit reaches past the map (what
    /// casts and isn't ground must lie inside it, as [`shadow_fit`](Self::shadow_fit) has it) or over more than half of
    /// it, when the whole map is made; and when cancelled.
    fn touch_shadow_map(
        &self,
        base: &ShadowMap,
        look: &Look,
        patch: &Patch,
        grounds: &BTreeSet<Id>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Touched {
        let casts = self.casts(look);
        let section = look.shadow_section();
        let (wide, high) = (base.width as f64, base.height as f64);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut inside = true;
        let mut take = |t: &Tri| {
            let ground = grounds.contains(&t.owner);
            reach(t, section, &mut |p| {
                let (x, y, _) = base.cam.project(p);
                // Ground runs past the map, which is fitted to what stands on it: only its part inside counts.
                inside &= ground || (x >= 2.0 && y >= 2.0 && x <= wide - 2.0 && y <= high - 2.0);
                (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
            });
        };
        // What casts of each element the patch made again, as the scene holds it and as the patch does. A patch makes
        // again what touches what was edited too (the floor a moved wall stands on), most of it as it was: only an
        // element that casts otherwise than before counts.
        let mut was: BTreeMap<Id, Vec<Tri>> = BTreeMap::new();
        let mut is: BTreeMap<Id, Vec<Tri>> = BTreeMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            if i % 4096 == 0 && cancelled() {
                return Touched::Cancelled;
            }
            if patch.gone.contains(&t.owner) && casts(&t) {
                was.entry(t.owner).or_default().push(t);
            }
        }
        for t in patch.scene.tris.iter().filter(|t| casts(t)) {
            is.entry(t.owner).or_default().push(t);
        }
        let none = Vec::new();
        for id in was.keys().chain(is.keys().filter(|id| !was.contains_key(id))) {
            let (a, b) = (was.get(id).unwrap_or(&none), is.get(id).unwrap_or(&none));
            if a.len() != b.len() || a.iter().zip(b).any(|(a, b)| a.p != b.p) {
                a.iter().chain(b).for_each(&mut take);
            }
        }
        if !inside {
            return Touched::Past;
        }
        if !lo.iter().chain(&hi).all(|x| x.is_finite()) {
            return Touched::Nothing;
        }
        // Four texels round it: the nine a point reads, and a triangle's edge texels.
        let from = [(lo[0].floor() - 4.0).max(0.0) as usize, (lo[1].floor() - 4.0).max(0.0) as usize];
        let to = [((hi[0].ceil() + 4.0).min(wide)) as usize, ((hi[1].ceil() + 4.0).min(high)) as usize];
        if from[0] >= to[0] || from[1] >= to[1] {
            return Touched::Nothing;
        }
        let (w, h) = (to[0] - from[0], to[1] - from[1]);
        if w * h * 2 > base.width * base.height {
            return Touched::Past;
        }
        // The rectangle's own camera: the map's, its middle moved by whole and half texels to the rectangle's.
        let (_, right, up) = base.cam.axes();
        let across = (from[0] as f64 + w as f64 / 2.0 - wide / 2.0) * base.texel;
        let down = (from[1] as f64 + h as f64 / 2.0 - high / 2.0) * base.texel;
        let target = add(base.cam.target, add(mul(right, across), mul(up, -down)));
        let cam = Camera { target, width: w as u32, height: h as u32, ..base.cam };
        let mut part = vec![f32::NEG_INFINITY; w * h];
        let mut hit = vec![u32::MAX; w * h];
        let mut lit = vec![0.0; w * h];
        let cut = section.map(|b| Boxed::new(&cam, b));
        let stays = |t: &Tri| casts(t) && !patch.gone.contains(&t.owner);
        for (scene, keep) in [(self, &stays as &dyn Fn(&Tri) -> bool), (&patch.scene, &casts)] {
            scene.raster_cancellable((&cam, None, cut.as_ref()), (w, h), keep, None, &|_| None, (&mut part, &mut hit, &mut lit), cancelled);
        }
        if cancelled() {
            return Touched::Cancelled;
        }
        let mut depth = base.depth.clone();
        for (row, drawn) in part.chunks_exact(w).enumerate() {
            let at = (from[1] + row) * base.width + from[0];
            match depth.get_mut(at..at + w) {
                Some(into) => into.copy_from_slice(drawn),
                None => return Touched::Past,
            }
        }
        Touched::Part(ShadowMap { depth, drawn: w * h, ..*base })
    }

    fn make_shadow_map(
        &self,
        look: &Look,
        toward: P3,
        patch: Option<(&Patch, &BTreeSet<Id>)>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<ShadowMap> {
        let (cam, texel) = self.shadow_fit_over(look, toward, patch, cancelled)?;
        let patch = patch.map(|p| p.0);
        let (width, height) = (cam.width as usize, cam.height as usize);
        // Three buffers while it is drawn, 50 MB at the most: a machine with no room to spare draws the view without shadows.
        let needs = (width * height * 12) as u64;
        if crate::memory::free().is_some_and(|free| free < needs.saturating_mul(4)) {
            return None;
        }
        let mut depth = vec![f32::NEG_INFINITY; width * height];
        let mut hit = vec![u32::MAX; width * height];
        let mut lit = vec![0.0; width * height];
        let cut = look.shadow_section().map(|b| Boxed::new(&cam, b));
        let casts = self.casts(look);
        // The nearest of what each draws stays: the scene's, then the patch's over the same depths.
        let stays = |t: &Tri| casts(t) && !patch.is_some_and(|p| p.gone.contains(&t.owner));
        for (scene, keep) in [(Some(self), &stays as &dyn Fn(&Tri) -> bool), (patch.map(|p| &p.scene), &casts)] {
            let Some(scene) = scene else { continue };
            scene.raster_cancellable(
                (&cam, None, cut.as_ref()),
                (width, height),
                keep,
                None,
                &|_| None,
                (&mut depth, &mut hit, &mut lit),
                cancelled,
            );
        }
        if cancelled() {
            return None;
        }
        Some(ShadowMap { cam, width, height, depth, texel, drawn: width * height })
    }
}

/// What an edit's patch makes of the scene's own shadow map ([`Scene::touch_shadow_map`]).
enum Touched {
    /// Nothing that casts changed: the map is the scene's as it is.
    Nothing,
    /// The map with the texels round what changed drawn again.
    Part(ShadowMap),
    /// The edit reaches past the map or over more than half of it: a map is made whole.
    Past,
    Cancelled,
}

/// The points of triangle `t` that say how far it reaches under section box `section`: its corners, or the corners of the
/// box round it cut to the section box (a face the box cuts may have no corner inside it), none where the box holds none of it.
fn reach(t: &Tri, section: Option<(P3, P3)>, take: &mut dyn FnMut(P3)) {
    match section {
        None => t.p.iter().for_each(|p| take(*p)),
        Some((a, b)) => {
            let from: P3 = std::array::from_fn(|k| t.p.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min).max(a[k]));
            let to: P3 = std::array::from_fn(|k| t.p.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max).min(b[k]));
            if (0..3).all(|k| from[k] <= to[k]) {
                for corner in 0..8 {
                    take(std::array::from_fn(|k| if corner >> k & 1 == 0 { from[k] } else { to[k] }));
                }
            }
        }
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
