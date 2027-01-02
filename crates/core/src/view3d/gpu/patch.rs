//! An edit's patch on the card: the mesh of a [`Patch`]'s scene, drawn over the mesh of the scene it patches, which leaves
//! out what the patch names gone, and picked through both as the mesh of the scene brought up to date picks
//! (`patch_tests.rs`). The base mesh, its upload and its pick hierarchy are kept as they are: an edit costs its patch.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::{CapPicker, Found, Hit, LAID, Lay, Mesh, Owner, Skin};
use crate::graphics::{Look, VisualStyle};
use crate::model::Id;
use crate::render::Rgb;
use crate::view3d::{Camera, P3, Patch, Surface, on_level, surface_of};

/// A mesh with an edit's patch over it.
pub struct Patched {
    /// The mesh of the scene the patch is over, as the card holds it.
    pub base: Arc<Mesh>,
    /// The patch's mesh ([`Mesh::patch`] of `base`).
    pub patch: Arc<Mesh>,
    /// The elements whose triangles in `base` aren't drawn or picked (the patch's `gone`).
    pub gone: Arc<BTreeSet<Id>>,
}

impl Mesh {
    /// The mesh of `patch`'s scene as `look` shows it, to be drawn over `base` (the mesh of the scene `patch` is over, in the
    /// same look): its vertices from `base`'s origin, its owners numbered on from `base`'s ([`Mesh::owners_from`] is
    /// `base.owners.len()`), its textures by `base`'s numbers, and every triangle its own (no shapes or copies). An error
    /// where it can't be drawn over `base`: a wireframe, or a texture `base` doesn't hold; none when cancelled.
    pub fn patch(base: &Mesh, patch: &Patch, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Option<Mesh>, String> {
        if cancelled() {
            return Ok(None);
        }
        if look.style() == VisualStyle::Wireframe {
            return Err("a wireframe is made whole".into());
        }
        let pool = (patch.scene.tris.len() >= 65_536).then(super::super::render_pool).flatten();
        let Some(mut mesh) = Mesh::build_on(&patch.scene, look, cancelled, false, pool)? else {
            return Ok(None);
        };
        let shift = base.owners.len() as u32;
        let lacks = |tex: u32| tex != 0 && base.skins.get(tex as usize).is_none_or(|s| *s == Skin::default());
        if mesh.lays.iter().any(|l| lacks(l.skin)) {
            return Err("the patch needs a texture the base mesh lacks".into());
        }
        // How its curved surfaces are laid is numbered on from the base's, as its owners are.
        let laid = base.lays.len() as u32;
        for v in &mut mesh.vertices {
            if v.tex & LAID != 0 {
                v.tex += laid;
            } else if lacks(v.tex) {
                return Err("the patch needs a texture the base mesh lacks".into());
            }
            if v.owner != 0 {
                v.owner += shift;
            }
        }
        for v in &mut mesh.shape_vertices {
            if v.owner != 0 {
                v.owner += shift;
            }
        }
        for w in &mut mesh.wires {
            if w.owner != 0 {
                w.owner += shift;
            }
        }
        for d in &mut mesh.dots {
            if d.owner != 0 {
                d.owner += shift;
            }
        }
        // Put the patch in the base's frame: its vertices and everything made from them from the base's origin.
        let own_origin = mesh.origin;
        let delta: P3 = std::array::from_fn(|k| own_origin[k] - base.origin[k]);
        for v in &mut mesh.vertices {
            v.position = std::array::from_fn(|k| (f64::from(v.position[k]) + delta[k]) as f32);
        }
        for l in &mut mesh.lays {
            l.origin = std::array::from_fn(|k| (f64::from(l.origin[k]) + delta[k]) as f32);
        }
        mesh.origin = base.origin;
        mesh.radius += delta.iter().map(|d| d * d).sum::<f64>().sqrt();
        for g in &mut mesh.groups {
            g.lo = std::array::from_fn(|k| g.lo[k] + delta[k]);
            g.hi = std::array::from_fn(|k| g.hi[k] + delta[k]);
        }
        mesh.group_spheres = mesh.groups.iter().map(|g| super::sphere((g.lo, g.hi))).collect();
        for (middle, _) in &mut mesh.copy_spheres {
            *middle = std::array::from_fn(|k| middle[k] + delta[k]);
        }
        mesh.cells = super::cells(&mesh.group_spheres, &mesh.copy_spheres, mesh.radius);
        mesh.owners_from = shift;
        mesh.skins.clear();
        mesh.texels.clear();
        Ok(Some(mesh))
    }
}

impl Patched {
    pub fn new(base: Arc<Mesh>, patch: Arc<Mesh>, gone: BTreeSet<Id>) -> Patched {
        Patched { base, patch, gone: Arc::new(gone) }
    }

    /// The owners the card draws both meshes with, numbered as their vertices are: `base`'s, then the patch's; each with whether
    /// it is hidden (one of `base`'s whose element is gone).
    pub fn owners(&self) -> Vec<(Owner, bool)> {
        self.base.owners.iter().map(|o| (*o, self.gone.contains(&o.id))).chain(self.patch.owners.iter().map(|o| (*o, false))).collect()
    }

    /// How the curved textured surfaces of both are laid, numbered as their vertices are: `base`'s, then the patch's.
    pub fn lays(&self) -> impl Iterator<Item = &Lay> {
        self.base.lays.iter().chain(&self.patch.lays)
    }

    /// The model lines (FE-15) both draw: the base's but those of what is gone, then the patch's.
    fn strokes(&self) -> impl Iterator<Item = &(Id, [P3; 2], Rgb)> {
        self.base.strokes.iter().filter(|(id, ..)| !self.gone.contains(id)).chain(&self.patch.strokes)
    }

    /// [`Mesh::strokes_cut`] of the picture both draw.
    pub fn strokes_cut(&self, tints: &[(Id, Rgb)], cut: Option<(P3, P3)>) -> Vec<([P3; 2], Rgb)> {
        self.base.strokes_of(self.strokes(), tints, cut)
    }

    /// The patch's pick hierarchy made (the base's is made already, or is made as it is asked), unless cancelled.
    pub fn prepare_picking_cancellable(&self, cancelled: &(dyn Fn() -> bool + Sync)) -> bool {
        self.base.prepare_picking_cancellable(cancelled) && self.patch.prepare_picking_cancellable(cancelled)
    }

    /// The combined opaque and seen-through candidates through both meshes: the base's without what is gone, and the patch's.
    fn nearest(&self, cam: &Camera, cut: Option<(P3, P3)>, at: (f64, f64)) -> (Found, Found) {
        let (base_opaque, base_clear) = self.base.nearest_except(cam, cut, at, &self.gone);
        let (patch_opaque, patch_clear) = self.patch.nearest(cam, cut, at);
        let nearer = |base: Found, patch: Found| match (base, patch) {
            (Some(a), Some(b)) if b.0 > a.0 => Some(b),
            (Some(a), _) => Some(a),
            (None, b) => b,
        };
        (nearer(base_opaque, patch_opaque), nearer(base_clear, patch_clear))
    }

    /// What the combined picture shows at pixel `at`, linked or not, with its triangle as placed.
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
        if self.base.wireframe {
            return self.base.pick_wire(cam, tints, cut, (x.floor() as i64, y.floor() as i64)).map(|hit| (hit, None));
        }
        let centre = (x.floor() + 0.5, y.floor() + 0.5);
        let found = self.nearest(cam, cut, centre);
        self.base.seen_found(cam, tints, cut, caps, centre, found, self.strokes())
    }

    /// [`Mesh::pick_capped`] of the picture both draw.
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

    /// [`Mesh::surface_capped`] of the picture both draw.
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
            (hit, None) => on_level(&self.base.levels, cam, at, hit.id),
        }
    }

    /// [`Mesh::point`] of the picture both draw.
    pub fn point(&self, cam: &Camera, x: f64, y: f64) -> Option<P3> {
        let (w, h) = (f64::from(cam.width), f64::from(cam.height));
        if self.base.wireframe || !(x >= 0.0 && y >= 0.0 && x < w && y < h) {
            return None;
        }
        let centre = (x.floor() + 0.5, y.floor() + 0.5);
        let (opaque, clear) = self.nearest(cam, self.base.section_box, centre);
        let seen = clear.filter(|(z, ..)| opaque.is_none_or(|(d, ..)| *z > d)).or(opaque);
        seen.map(|(z, ..)| cam.at_depth(centre, f64::from(z)))
    }
}
