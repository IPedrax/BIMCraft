//! `families::family_forms`: a family file's symbols as triangle meshes, mm, for saving as BIMCraft families.

use super::walls::base;
use crate::project_fixture::{Rec, V, box_tree, graphics_block, root, tree_bytes};

const GENERIC_MODELS: i64 = -2_000_151;

#[test]
fn a_family_symbols_solid_is_read_as_triangles_in_mm() {
    for release in [2019, 2024] {
        let mut p = base(release);
        // A symbol of generic models, 6 x 0.5 x 0.5 ft, whose graphics draw a box of that size.
        let whole = [0.0, 0.0, 0.0, 6.0, 0.5, 0.5];
        p.recs.push(Rec { placed: false, ..Rec::new(303, GENERIC_MODELS) });
        let mut tree = box_tree(303, [6.0, 0.5, 0.5], None);
        tree.insert(2, root(303, vec![V::Own(3, "Geometry")], whole, whole));
        p.graphics.extend(graphics_block(303, &tree_bytes(&tree)));
        let forms = crate::families::family_forms(&p.file()).unwrap();
        let f = forms.iter().find(|f| f.name.contains("303") || !f.parts.is_empty()).expect("a form with parts");
        let tris: usize = f.parts.iter().map(|p| p.triangles.len()).sum();
        assert_eq!(tris, 12, "a box is 12 triangles, got {tris} for release {release}");
        // 6 ft long is 1828.8 mm along x.
        let xs: Vec<f64> = f.parts.iter().flat_map(|p| p.triangles.iter().flatten()).map(|q| q[0]).collect();
        let span = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min);
        assert!((span - 1828.8).abs() < 0.01, "span {span} mm, release {release}");
    }
}
