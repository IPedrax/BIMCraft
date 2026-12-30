//! Heating, ventilation and air conditioning in IFC: the units power and airflow are in, and what a placed family says of
//! either, and of how it hangs, in [`FAMILY_PARAMETERS`] under its own names. A unit's cooling capacity has no property of IFC4's
//! that fits (its sets ask for the sensible and the latent apart), so it is in the family's set alone, an `IfcPowerMeasure`.
use super::family_metadata::properties;
use super::*;
use crate::family::{Category, Family, Kind, Val};

/// Whether a placed family's parameter of `kind` is written on it: of a hanger any, of anything else its powers and airflows.
fn said(f: &Family, kind: Kind) -> bool {
    f.category == Category::Hanger || matches!(kind, Kind::Power | Kind::Airflow)
}

/// Whether `f`, or a family nested in it at any depth, has a power or an airflow.
fn holds(f: &Family) -> bool {
    f.parameters.iter().any(|p| matches!(p.kind, Kind::Power | Kind::Airflow)) || f.nested.iter().any(|n| holds(&n.family))
}

impl Step {
    /// The units of power (W) and of airflow (m³/s), where a placed family says either: a file with neither is as it was.
    pub(super) fn hvac_units(&mut self, m: &Model) -> Vec<u64> {
        let holding: BTreeSet<&str> = m.families.iter().filter(|(_, f)| holds(f)).map(|(n, _)| n.as_str()).collect();
        if holding.is_empty() {
            return Vec::new();
        }
        let (mut power, mut airflow) = (false, false);
        for e in m.elements.values() {
            // A shared nested family is as its host nests it, which the project may not have, or have another of that name.
            let host = match e {
                Element::Component(c) => Some(c),
                Element::Nested(n) => m.nested_host(n),
                _ => None,
            };
            if !host.is_some_and(|c| holding.contains(c.family.as_str())) {
                continue;
            }
            for p in m.family_of(e).into_iter().flat_map(|f| &f.parameters) {
                power |= p.kind == Kind::Power;
                airflow |= p.kind == Kind::Airflow;
            }
            if power && airflow {
                break;
            }
        }
        let mut out = Vec::new();
        if power {
            out.push(self.add("IFCSIUNIT(*,.POWERUNIT.,$,.WATT.)"));
        }
        if airflow {
            let metre = self.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
            let second = self.add("IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
            let cubed = self.add(format!("IFCDERIVEDUNITELEMENT(#{metre},3)"));
            let each = self.add(format!("IFCDERIVEDUNITELEMENT(#{second},-1)"));
            // IFC4.3 added the unit's name.
            let name = if self.schema == Schema::Ifc4x3 { ",$" } else { "" };
            out.push(self.add(format!("IFCDERIVEDUNIT((#{cubed},#{each}),.VOLUMETRICFLOWRATEUNIT.,${name})")));
        }
        out
    }

    /// What component `id` of family `f`, whose parameters are `values`, says of its capacity, its airflow and how it hangs.
    pub(super) fn hvac_component(&mut self, ent: u64, id: Id, f: &Family, values: Option<&BTreeMap<String, Val>>) {
        if !f.parameters.iter().any(|p| said(f, p.kind)) {
            return;
        }
        let Some(values) = values else { return };
        let props = properties(f, values, false, &|kind| said(f, kind));
        let props = self.family_property_ids(&props);
        if !props.is_empty() {
            self.define(ent, FAMILY_PARAMETERS, &props, (HVAC_PSET, HVAC_DEFINES), id);
        }
    }
}
