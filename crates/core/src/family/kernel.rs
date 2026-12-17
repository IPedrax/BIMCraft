//! Family forms and the voids that cut them. A backend receives the original form recipe, including
//! analytic sketch curves, and borrows the family's formula cache. Only the finished solids need to
//! become mesh pieces for existing consumers. Adaptive and project-view booleans have separate builders.

use super::faces::{self, FormFace, Table};
use super::{Family, Form, Node, Piece, Val, heights};
use crate::csg;
use crate::view3d::P3;
use std::collections::{BTreeMap, HashMap};

pub(super) trait FormKernel {
    type Solid: Into<Piece>;
    type Cutter;

    /// Build the visible form in family coordinates. Hidden forms return `None`.
    fn form<'a>(
        &self,
        family: &'a Family,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Option<Self::Solid>, String>;

    /// Keep just the geometry that subtraction needs, void `form`'s.
    fn cutter(&self, form: &Form, solid: Self::Solid) -> Self::Cutter;

    /// Subtract this void using the CSG budget shared by the family build.
    fn cut(&self, solid: &mut Self::Solid, cutter: &Self::Cutter, budget: &mut csg::Meter) -> Result<(), String>;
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

impl FormKernel for MeshKernel {
    type Solid = Piece;
    type Cutter = Mesh;

    fn form<'a>(
        &self,
        family: &'a Family,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Option<Piece>, String> {
        family.mesh_form(form, values, read)
    }

    /// The void's own faces as the faces it makes in what it cuts: each under its GUID ([`cut_key`]).
    fn cutter(&self, form: &Form, solid: Piece) -> Mesh {
        let keys = solid.keys.iter().map(|k| cut_key(form.guid, k)).collect();
        Mesh { tris: solid.tris, caps: 0, faces: solid.faces, keys }
    }

    fn cut(&self, solid: &mut Piece, cutter: &Mesh, budget: &mut csg::Meter) -> Result<(), String> {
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

/// The face void `by` makes cutting another with its own face `face`: [`FormFace::Cut`]; a void without a GUID (a file from
/// before them) can't be told from another, so the faces it cuts are [`FormFace::All`].
pub(super) fn cut_key(by: crate::ids::Guid, face: &FormFace) -> FormFace {
    if by.is_nil() { FormFace::All } else { FormFace::Cut { by, face: Box::new(face.clone()) } }
}
