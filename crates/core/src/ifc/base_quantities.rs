//! IFC quantity sets for occurrences, and the outside measures of swept sections.

use super::{QUANTITIES, QUANTITY_DEFINES, Step, ratio, real, refs, s};
use crate::model::Id;

impl Step {
    /// Quantity set `name` of `(name, kind, value)` for `ent`: kind `LENGTH` in mm, `AREA` in m², `VOLUME` in m³.
    pub(super) fn quantities(&mut self, ent: u64, name: &str, values: &[(&str, &str, f64)], key: u64) {
        let qs: Vec<u64> = values
            .iter()
            .map(|(n, kind, v)| {
                // In m² six decimal places round a wire's section to the nearest whole mm².
                let value = if matches!(*n, "CrossSectionArea" | "GrossCrossSectionArea") { ratio(*v) } else { real(*v) };
                self.add(format!("IFCQUANTITY{kind}({},$,$,{value},$)", s(n)))
            })
            .collect();
        let set = self.add(format!("IFCELEMENTQUANTITY({},$,{},$,$,({}))", self.guid(QUANTITIES, key), s(name), refs(&qs)));
        self.add(format!("IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{ent}),#{set})", self.guid(QUANTITY_DEFINES, key)));
    }

    /// A distribution segment's swept outside profile and centre line. The bore and mass are unknown.
    pub(super) fn segment_quantities(&mut self, ent: u64, class: &str, g: &crate::runs::Geom, length: f64, id: Id) {
        let (set, section) = match class {
            "IFCPIPESEGMENT" => ("Qto_PipeSegmentBaseQuantities", "GrossCrossSectionArea"),
            "IFCDUCTSEGMENT" => ("Qto_DuctSegmentBaseQuantities", "GrossCrossSectionArea"),
            "IFCCABLECARRIERSEGMENT" => ("Qto_CableCarrierSegmentBaseQuantities", "CrossSectionArea"),
            "IFCCABLESEGMENT" => ("Qto_CableSegmentBaseQuantities", "CrossSectionArea"),
            _ => return,
        };
        let (area, perimeter) = section_measures(g.width, g.depth, g.round);
        let values = [("Length", "LENGTH", length), (section, "AREA", area / 1e6), ("OuterSurfaceArea", "AREA", perimeter * length / 1e6)];
        self.quantities(ent, set, &values, id);
    }
}

/// Area (mm²) and perimeter (mm) of the circle or rectangle swept along an axis.
pub(super) fn section_measures(width: f64, depth: f64, round: bool) -> (f64, f64) {
    if round { (std::f64::consts::PI * width * width / 4.0, std::f64::consts::PI * width) } else { (width * depth, 2.0 * (width + depth)) }
}
