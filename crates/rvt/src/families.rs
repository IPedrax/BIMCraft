//! A family file's (`.rfa`) symbols as triangle meshes, in millimetres, so a user's own Revit family can be
//! saved as a BIMCraft family (`.bimf`) and placed in a project. Reads the user's file only; nothing of it is
//! kept in the project or shipped (see `docs/rvt-provenance.md`).

use std::collections::BTreeSet;

use crate::container::{Limits, Revit};
use crate::import::Facts;
use crate::inventory::Wants;
use crate::placement::Transform;

/// One family type (symbol) of the file: its name, and its solid as parts of one material each, mm, in the
/// family's own axes.
pub struct FamilyForm {
    pub name: String,
    /// The category the file gives it (2024 and later), if it gives one.
    pub category: Option<i64>,
    pub parts: Vec<Part>,
}

/// Triangles of one material, mm.
pub struct Part {
    pub material: String,
    pub triangles: Vec<[[f64; 3]; 3]>,
}

/// The family types a Revit file holds, each with its solid read from its own graphics, in mm. A symbol whose
/// graphics hold no solid is left out.
pub fn family_forms(bytes: &[u8]) -> Result<Vec<FamilyForm>, String> {
    let e = |e: crate::Error| e.to_string();
    let mut revit = Revit::from_bytes(bytes.to_vec(), Limits::default()).map_err(e)?;
    let survey = revit.survey(&|_| true).map_err(e)?;
    let release = survey.release;
    let (facts, _inv) = Facts::of(survey);
    let wants =
        Wants { materials: facts.materials.clone(), symbols: facts.symbols.values().flatten().copied().collect(), ..Wants::default() };
    let g = revit.gather(release, &facts.tags, &facts.ids, &wants).map_err(e)?;
    let identity = Transform { axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: [0.0, 0.0, 0.0] };
    // `place` gives millimetres already; round to the micron.
    let micron = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut out = Vec::new();
    for symbol in wants.symbols.iter().copied().collect::<BTreeSet<_>>() {
        let Some(Ok(shape)) = g.shapes.get(&symbol) else { continue };
        let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
        let mut marks: Vec<[f64; 3]> = Vec::new();
        let mut mats: Vec<Option<u32>> = Vec::new();
        crate::shapes::place(shape, &identity, &mut tris, &mut marks, &mut mats)?;
        if tris.is_empty() {
            continue;
        }
        mats.resize(tris.len(), None);
        let mut parts: Vec<Part> = Vec::new();
        for (t, m) in tris.iter().zip(&mats) {
            let name = m.and_then(|id| g.materials.get(&id)).cloned().unwrap_or_default();
            let tri = t.map(|p| p.map(micron));
            match parts.iter_mut().find(|p| p.material == name) {
                Some(p) => p.triangles.push(tri),
                None => parts.push(Part { material: name, triangles: vec![tri] }),
            }
        }
        let (name, category) = g.names.get(&symbol).cloned().unwrap_or_else(|| (format!("Family {symbol}"), None));
        out.push(FamilyForm { name, category, parts });
    }
    Ok(out)
}

/// [`family_forms`], reading the file at `path`.
pub fn family_forms_path(path: &std::path::Path) -> Result<Vec<FamilyForm>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    family_forms(&bytes)
}
