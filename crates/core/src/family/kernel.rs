//! Family forms and the forms that cut them. A backend receives the original form recipe, including
//! analytic sketch curves, and borrows the family's formula cache. Only the finished solids need to
//! become mesh pieces for existing consumers. Adaptive and project-view booleans have separate builders.

use super::faces::{self, FormFace, Table};
use super::groups::Item;
use super::nested::within_built;
use super::{Family, Form, Node, Piece, Val, drill, heights};
use crate::csg;
use crate::ids::Guid;
use crate::view3d::P3;
use std::collections::{BTreeMap, HashMap};

pub(super) trait FormKernel {
    /// What it builds, whose triangles are always at hand.
    type Solid: Into<Piece> + AsRef<Piece>;
    type Cutter;

    /// Build the visible form in family coordinates: its solid, or a form's code's several. Hidden forms build none.
    fn form<'a>(
        &self,
        family: &'a Family,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Self::Solid>, String>;

    /// `solids`, one form's, at each of `items` in turn.
    fn copies(&self, solids: Vec<Self::Solid>, items: &[Item]) -> Result<Vec<Self::Solid>, String>;

    /// `cutters`, one form's, at each of `items` in turn.
    fn moved_cutters(&self, cutters: &[Self::Cutter], items: &[Item]) -> Result<Vec<Self::Cutter>, String>;

    /// Keep the void's original geometry and face keys for subtraction.
    fn cutter(&self, form: &Form, solid: Self::Solid) -> Self::Cutter;

    /// Capture a solid's original geometry and face keys while retaining the solid for its own cuts.
    fn solid_cutter(&self, form: &Form, solid: &Self::Solid) -> Self::Cutter;

    /// Apply all the relevant implicit voids as profile holes, or leave the solid for mesh subtraction. `form` is the solid's
    /// form and which of that form's solids it is.
    fn drill<'c>(
        &self,
        solid: &mut Self::Solid,
        form: (usize, usize),
        cutters: impl Iterator<Item = (usize, &'c Self::Cutter)>,
        profiles: &mut drill::Profiles<'_, '_>,
    ) -> bool
    where
        Self::Cutter: 'c;

    /// Subtract this cutter using the CSG budget shared by the family build.
    fn cut(&self, solid: &mut Self::Solid, cutter: &Self::Cutter, budget: &mut csg::Meter) -> Result<(), String>;

    /// Subtract a cutter there are only the triangles of, a nested family's.
    fn cut_mesh(&self, solid: &mut Self::Solid, cutter: &MeshCutter, budget: &mut csg::Meter) -> Result<(), String>;
}

impl AsRef<Piece> for Piece {
    fn as_ref(&self) -> &Piece {
        self
    }
}

pub(super) struct MeshKernel;

/// A solid's triangles, every one turned out, the first `caps` of them its caps (where it was built so); and the face of its
/// form each is, as its place in `keys`, one per triangle (none: untagged).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub tris: Vec<[P3; 3]>,
    pub caps: usize,
    pub faces: Vec<u32>,
    pub keys: Vec<FormFace>,
}

pub(super) struct MeshCutter {
    pub(super) tris: Vec<[P3; 3]>,
    pub(super) bounds: (P3, P3),
    faces: Vec<u32>,
    keys: Vec<FormFace>,
}

impl MeshCutter {
    /// Name the faces a cutter makes in another solid under the cutter's GUID.
    pub(super) fn new(by: Guid, tris: Vec<[P3; 3]>, faces: Vec<u32>, keys: &[FormFace]) -> Self {
        let keys = keys.iter().map(|key| cut_key(by, key)).collect();
        Self { bounds: csg::bounds(&tris), tris, faces, keys }
    }
}

#[cfg(test)]
thread_local! {
    /// Calls entering triangle cutting on this test thread, including tag remapping before the BSP.
    pub(crate) static CUT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl FormKernel for MeshKernel {
    type Solid = Piece;
    type Cutter = MeshCutter;

    fn cut_mesh(&self, solid: &mut Piece, cutter: &MeshCutter, budget: &mut csg::Meter) -> Result<(), String> {
        self.cut(solid, cutter, budget)
    }

    fn form<'a>(
        &self,
        family: &'a Family,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Piece>, String> {
        family.mesh_form(form, values, read)
    }

    fn copies(&self, solids: Vec<Piece>, items: &[Item]) -> Result<Vec<Piece>, String> {
        within_built(solids.iter().map(|s| s.tris.len()).sum(), items.len())?;
        Ok(items.iter().flat_map(|i| solids.iter().map(|s| i.place.piece(s.clone()))).collect())
    }

    fn moved_cutters(&self, cutters: &[MeshCutter], items: &[Item]) -> Result<Vec<MeshCutter>, String> {
        within_built(cutters.iter().map(|c| c.tris.len()).sum(), items.len())?;
        let at = |i: &Item, c: &MeshCutter| {
            let tris: Vec<[P3; 3]> = c.tris.iter().map(|t| t.map(|p| i.place.point(p))).collect();
            MeshCutter { bounds: csg::bounds(&tris), tris, faces: c.faces.clone(), keys: c.keys.clone() }
        };
        Ok(items.iter().flat_map(|i| cutters.iter().map(|c| at(i, c))).collect())
    }

    fn cutter(&self, form: &Form, solid: Piece) -> MeshCutter {
        MeshCutter::new(form.guid, solid.tris, solid.faces, &solid.keys)
    }

    fn solid_cutter(&self, form: &Form, solid: &Piece) -> MeshCutter {
        MeshCutter::new(form.guid, solid.tris.clone(), solid.faces.clone(), &solid.keys)
    }

    fn drill<'c>(
        &self,
        solid: &mut Piece,
        form: (usize, usize),
        cutters: impl Iterator<Item = (usize, &'c MeshCutter)>,
        profiles: &mut drill::Profiles<'_, '_>,
    ) -> bool
    where
        Self::Cutter: 'c,
    {
        let Some(mesh) = profiles.mesh(form, &solid.tris, cutters) else { return false };
        (solid.bottom, solid.top) = heights(&mesh.tris);
        solid.caps = mesh.tris.len();
        solid.round = false;
        (solid.tris, solid.faces, solid.keys) = (mesh.tris, mesh.faces, mesh.keys);
        true
    }

    fn cut(&self, solid: &mut Piece, cutter: &MeshCutter, budget: &mut csg::Meter) -> Result<(), String> {
        #[cfg(test)]
        CUT_CALLS.set(CUT_CALLS.get() + 1);
        // Tagged where the solid is: the cutter's keys joined to the solid's, its triangles' tags moved to theirs; an
        // untagged cutter's, and a tag that names none of its keys, all (never the key numbered 0).
        let tagged = solid.faces.len() == solid.tris.len();
        let mut table = Table::of(solid.keys.clone());
        let moved: Vec<u32> = if !tagged {
            Vec::new()
        } else if cutter.faces.len() == cutter.tris.len() {
            let ids: Vec<u32> = cutter.keys.iter().map(|k| table.id(k.clone())).collect();
            let mut all = None;
            cutter.faces.iter().map(|f| ids.get(*f as usize).copied().unwrap_or_else(|| *all.get_or_insert_with(|| table.all()))).collect()
        } else {
            vec![table.all(); cutter.tris.len()]
        };
        let (tris, faces) = csg::subtract_tagged(&solid.tris, &solid.faces, &cutter.tris, &moved, budget)?;
        if tris != solid.tris {
            // The outline seen from above is retained after a cut.
            (solid.bottom, solid.top) = heights(&tris);
            solid.caps = tris.len();
            solid.round = false;
            solid.tris = tris;
            (solid.faces, solid.keys) = if tagged { (faces, table.keys) } else { (Vec::new(), Vec::new()) };
            // It names only the faces it has: a cutter's face that made none of it, out.
            faces::prune(&mut solid.faces, &mut solid.keys);
        }
        Ok(())
    }
}

/// A cutter's face as it appears on the solid it cuts. Cutters from files without GUIDs use [`FormFace::All`].
pub(super) fn cut_key(by: Guid, face: &FormFace) -> FormFace {
    if by.is_nil() { FormFace::All } else { FormFace::Cut { by, face: Box::new(face.clone()) } }
}
