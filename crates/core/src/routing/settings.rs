//! The segments and systems of each carrier, as sections of the building codes (Revit's Mechanical and Electrical
//! Settings: Segments and Sizes, the duct sizes, the tray and conduit sizes, and the systems). Each section holds entries
//! by name, a rule each, so a project changes, adds or takes away (null) one segment or system and keeps the rest the code
//! gives. They are catalogues: the library's entries are laid under the project's layers, never replaced by them
//! (`codes::CATALOGS`), so a Brazilian project's PVC comes with the international PE and copper.
//!
//! A segment is a material and class of run with the sizes it comes in: rows of a nominal size with its inside and outside
//! diameters for a round one, or the widths and depths a rectangular one is made in. A system is a name with what it
//! carries (its classification), the abbreviation tags print and the colour views may give it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Carrier;
use crate::codes::{Discipline, Section};
use crate::model::Model;

/// The most sizes a segment lists, of each kind.
pub const MAX_SEGMENT_SIZES: usize = 200;
/// The most segments or systems a section holds.
pub const MAX_ENTRIES: usize = 500;
/// The largest size a carrier comes in, mm: a culvert's.
pub const MAX_SIZE: f64 = 10_000.0;
/// The bounds of a flexible segment's least bend radius over its outside diameter, and of a Hazen-Williams coefficient.
pub const FLEXIBLE: (f64, f64) = (5.0, 500.0);
pub const HAZEN_WILLIAMS: (f64, f64) = (50.0, 160.0);
/// The roughest wall, mm: a corrugated one.
pub const MAX_ROUGHNESS: f64 = 50.0;
/// How near and how far apart a ladder tray's rungs may be, mm.
pub const RUNGS: std::ops::RangeInclusive<f64> = 20.0..=2000.0;
/// The longest text of an entry.
const MAX_TEXT: usize = 256;

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// One size of a round segment: its nominal size (DN, or what the standard names it by), its inside and outside
/// diameters, mm, and how a list shows it (`½"`, `15 × 0.7`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundSize {
    pub dn: f64,
    pub inner: f64,
    pub outer: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// A segment: what runs of a material and class are made of, and the sizes they come in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub material: String,
    /// Its class or series: "SDR 11", "PN 10", "Sch 40".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub class: String,
    /// The roughness of its inside wall, mm (Darcy-Weisbach).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub roughness_mm: f64,
    /// Its Hazen-Williams coefficient, where a method uses one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hazen_williams_c: Option<f64>,
    /// A run that bends without a fitting (PE, PEX): its least bend radius over its outside diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flexible: Option<f64>,
    /// A round one's sizes, by nominal size.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<RoundSize>,
    /// A rectangular one's widths and depths, mm: it is made in any of the one by any of the other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depths: Vec<f64>,
    /// A ladder tray's: how far apart its rungs are, mm; none, its bottom is a plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rungs: Option<f64>,
    /// Its fittings' equivalent lengths, m, by nominal size: rows of `dn` and a length for each fitting
    /// (`{"dn": 25, "elbow90": 1.2, …}`), which water sizing adds to a run's length.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equivalent_lengths: Vec<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Segment {
    /// Whether it is round: it lists sizes, not widths and depths.
    pub fn round(&self) -> bool {
        !self.sizes.is_empty()
    }

    /// Its size of nominal size `dn`.
    pub fn size(&self, dn: f64) -> Option<&RoundSize> {
        self.sizes.iter().find(|s| (s.dn - dn).abs() < 1e-6)
    }

    /// The inside diameter (mm) of its size `dn`.
    pub fn inside(&self, dn: f64) -> Option<f64> {
        self.size(dn).map(|s| s.inner)
    }

    /// The nominal sizes it comes in, smallest first.
    pub fn dns(&self) -> Vec<f64> {
        self.sizes.iter().map(|s| s.dn).collect()
    }

    /// The fittings its equivalent lengths name.
    pub fn fittings(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for k in self.equivalent_lengths.iter().flat_map(|r| r.keys()).filter(|k| *k != "dn") {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
        out
    }

    /// A fitting's equivalent length (m) in size `dn`, or `None` for a size or a fitting its table lacks.
    pub fn equivalent_length(&self, dn: f64, fitting: &str) -> Option<f64> {
        if fitting == "dn" {
            return None;
        }
        self.equivalent_lengths.iter().find(|r| r.get("dn").is_some_and(|d| (d - dn).abs() < 1e-6))?.get(fitting).copied()
    }

    /// Whether it is made `width` by `depth`.
    pub fn makes(&self, width: f64, depth: f64) -> bool {
        let has = |list: &[f64], x: f64| list.iter().any(|v| (v - x).abs() < 1e-6);
        has(&self.widths, width) && has(&self.depths, depth)
    }

    /// The sizes it lists, as an error says them: `20, 25, 32` or `100–600 by 60–110`.
    pub fn listed(&self) -> String {
        let n = |x: f64| format!("{}", (x * 100.0).round() / 100.0);
        if self.round() {
            self.sizes.iter().map(|s| n(s.dn)).collect::<Vec<_>>().join(", ")
        } else {
            let all = |l: &[f64]| l.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", ");
            format!("widths {} by depths {}", all(&self.widths), all(&self.depths))
        }
    }

    /// The largest it is across, mm.
    pub fn largest(&self) -> f64 {
        let max = |l: &mut dyn Iterator<Item = f64>| l.fold(0.0_f64, f64::max);
        max(&mut self.sizes.iter().map(|s| s.outer)).max(max(&mut self.widths.iter().chain(&self.depths).copied()))
    }

    /// What can't be a segment named `name` of `carrier`.
    pub fn check(&self, name: &str, carrier: Carrier) -> Result<(), String> {
        let bad = |what: String| Err(format!("segment `{name}`: {what}"));
        if name.trim().is_empty() || name.len() > MAX_TEXT {
            return Err(format!("a segment's name is 1 to {MAX_TEXT} letters"));
        }
        if self.material.trim().is_empty() || [&self.material, &self.class, &self.note].iter().any(|t| t.len() > MAX_TEXT) {
            return bad(format!("it names its material, in up to {MAX_TEXT} letters"));
        }
        if !self.roughness_mm.is_finite() || !(0.0..=MAX_ROUGHNESS).contains(&self.roughness_mm) {
            return bad(format!("its roughness is 0 to {MAX_ROUGHNESS} mm"));
        }
        if let Some(c) = self.hazen_williams_c
            && !(HAZEN_WILLIAMS.0..=HAZEN_WILLIAMS.1).contains(&c)
        {
            return bad(format!("its Hazen-Williams coefficient is {} to {}", HAZEN_WILLIAMS.0, HAZEN_WILLIAMS.1));
        }
        if let Some(f) = self.flexible
            && !(FLEXIBLE.0..=FLEXIBLE.1).contains(&f)
        {
            return bad(format!("a flexible one bends round {} to {} times its outside diameter", FLEXIBLE.0, FLEXIBLE.1));
        }
        let round = !self.sizes.is_empty();
        let rect = !self.widths.is_empty() || !self.depths.is_empty();
        match (round, rect) {
            (false, false) => return bad("it lists its sizes, or its widths and depths".into()),
            (true, true) => return bad("it is round (sizes) or rectangular (widths and depths), not both".into()),
            _ => {}
        }
        if rect && (carrier == Carrier::Pipe || carrier == Carrier::Conduit) {
            return bad(format!("a {} is round: it lists sizes", carrier.category()));
        }
        if let Some(r) = self.rungs
            && (carrier != Carrier::CableTray || !r.is_finite() || !RUNGS.contains(&r))
        {
            return bad(format!("only a cable tray has rungs, {} to {} mm apart", RUNGS.start(), RUNGS.end()));
        }
        if self.flexible.is_some() && !round {
            return bad("only a round one is flexible".into());
        }
        let length = |l: usize| l > MAX_SEGMENT_SIZES;
        if length(self.sizes.len()) || length(self.widths.len()) || length(self.depths.len()) {
            return bad(format!("it lists up to {MAX_SEGMENT_SIZES} sizes"));
        }
        let size = |x: f64| x.is_finite() && x > 0.0 && x <= MAX_SIZE;
        let mut last = 0.0;
        for s in &self.sizes {
            if !size(s.dn) || !size(s.inner) || !size(s.outer) {
                return bad(format!("its sizes are over 0 and up to {MAX_SIZE} mm"));
            }
            if s.inner >= s.outer {
                return bad(format!("size {}: its inside diameter {} is not under its outside one {}", s.dn, s.inner, s.outer));
            }
            if s.dn <= last {
                return bad(format!("its sizes go up, each once: {} after {last}", s.dn));
            }
            if s.label.len() > MAX_TEXT {
                return bad(format!("a size's label is up to {MAX_TEXT} letters"));
            }
            last = s.dn;
        }
        for (what, list) in [("widths", &self.widths), ("depths", &self.depths)] {
            if rect && list.is_empty() {
                return bad(format!("a rectangular one lists its {what}"));
            }
            let mut last = 0.0;
            for x in list {
                if !size(*x) || *x <= last {
                    return bad(format!("its {what} go up, each once, over 0 and up to {MAX_SIZE} mm"));
                }
                last = *x;
            }
        }
        if self.equivalent_lengths.len() > MAX_SEGMENT_SIZES {
            return bad(format!("it lists equivalent lengths for up to {MAX_SEGMENT_SIZES} sizes"));
        }
        for row in &self.equivalent_lengths {
            let Some(dn) = row.get("dn") else { return bad("each row of its equivalent lengths names its `dn`".into()) };
            if row.len() > 51 || row.keys().any(|k| k.len() > MAX_TEXT) {
                return bad("a row of equivalent lengths names up to 50 fittings".into());
            }
            if row.values().any(|v| !v.is_finite() || *v < 0.0 || *v > MAX_SIZE) {
                return bad(format!("size {dn}: an equivalent length is 0 or more metres"));
            }
        }
        Ok(())
    }
}

/// A system: what it carries, the abbreviation a tag prints, and the colour a view may give it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemDef {
    pub classification: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub abbreviation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
}

impl SystemDef {
    /// What can't be a system named `name` of `carrier`.
    pub fn check(&self, name: &str, carrier: Carrier) -> Result<(), String> {
        if name.trim().is_empty() || name.len() > MAX_TEXT || self.abbreviation.len() > MAX_TEXT {
            return Err(format!("a system's name and abbreviation are up to {MAX_TEXT} letters, and it has a name"));
        }
        let kinds = carrier.classifications();
        if !kinds.contains(&self.classification.as_str()) {
            return Err(format!(
                "system `{name}`: a {} system is classified as one of {}, not `{}`",
                carrier.category(),
                kinds.join(", "),
                self.classification
            ));
        }
        Ok(())
    }
}

/// The entries of a section, each checked, and no more than [`MAX_ENTRIES`].
fn check_entries<T>(
    entries: &BTreeMap<String, Option<T>>,
    carrier: Carrier,
    check: impl Fn(&T, &str, Carrier) -> Result<(), String>,
) -> Result<(), String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!("a section holds up to {MAX_ENTRIES} entries"));
    }
    entries.iter().try_for_each(|(k, v)| v.as_ref().map_or(Ok(()), |v| check(v, k, carrier)))
}

/// A section of entries by name, of a carrier's segments or systems: null is one the project took away.
macro_rules! entries {
    ($(#[$doc:meta])* $name:ident, $t:ty, $d:ident, $key:literal, $carrier:expr) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub BTreeMap<String, Option<$t>>);

        impl Section for $name {
            const DISCIPLINE: Discipline = Discipline::$d;
            const KEY: &'static str = $key;
            fn check(&self) -> Result<(), String> {
                check_entries(&self.0, $carrier, <$t>::check)
            }
        }
    };
}

entries!(
    /// The plumbing code's pipe segments.
    PipeSegments,
    Segment,
    Plumbing,
    "pipe_segments",
    Carrier::Pipe
);
entries!(
    /// The plumbing code's pipe systems.
    PipeSystems,
    SystemDef,
    Plumbing,
    "pipe_systems",
    Carrier::Pipe
);
entries!(
    /// The mechanical code's duct segments.
    DuctSegments,
    Segment,
    Mechanical,
    "duct_segments",
    Carrier::Duct
);
entries!(
    /// The mechanical code's duct systems.
    DuctSystems,
    SystemDef,
    Mechanical,
    "duct_systems",
    Carrier::Duct
);
entries!(
    /// The electrical code's cable tray segments.
    CableTraySegments,
    Segment,
    Electrical,
    "cable_tray_segments",
    Carrier::CableTray
);
entries!(
    /// The electrical code's cable tray systems.
    CableTraySystems,
    SystemDef,
    Electrical,
    "cable_tray_systems",
    Carrier::CableTray
);
entries!(
    /// The electrical code's conduit segments.
    ConduitSegments,
    Segment,
    Electrical,
    "conduit_segments",
    Carrier::Conduit
);
entries!(
    /// The electrical code's conduit systems.
    ConduitSystems,
    SystemDef,
    Electrical,
    "conduit_systems",
    Carrier::Conduit
);

/// The check of a section, as the codes' registry reads it: `check_as` for the carrier's section.
pub(crate) fn read_section(key: &str, v: &serde_json::Value) -> Result<serde_json::Value, String> {
    fn as_<S: Section>(v: &serde_json::Value) -> Result<serde_json::Value, String> {
        let s: S = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        s.check()?;
        serde_json::to_value(&s).map_err(|e| e.to_string())
    }
    match key {
        "pipe_segments" => as_::<PipeSegments>(v),
        "pipe_systems" => as_::<PipeSystems>(v),
        "duct_segments" => as_::<DuctSegments>(v),
        "duct_systems" => as_::<DuctSystems>(v),
        "cable_tray_segments" => as_::<CableTraySegments>(v),
        "cable_tray_systems" => as_::<CableTraySystems>(v),
        "conduit_segments" => as_::<ConduitSegments>(v),
        "conduit_systems" => as_::<ConduitSystems>(v),
        _ => Err(format!("`{key}` is no routing section")),
    }
}

/// The fields and columns of the routing sections' entries, by the keys from the section down: what the window takes a
/// cell typed in as.
pub(crate) fn columns(at: &[String]) -> Option<crate::codes::ColumnKind> {
    use crate::codes::ColumnKind::*;
    let at: Vec<&str> = at.iter().map(String::as_str).collect();
    match at.as_slice() {
        [_, "material" | "class" | "note" | "classification" | "abbreviation"] | [_, "sizes", "[]", "label"] => Some(Text),
        [_, "roughness_mm" | "hazen_williams_c" | "flexible" | "rungs"] | [_, "sizes", "[]", "dn" | "inner" | "outer"] => Some(Number),
        [_, "widths" | "depths" | "colour"] => Some(Numbers),
        _ => None,
    }
}

/// The entries in force of a section: what wasn't taken away.
fn in_force<T: Clone>(entries: &BTreeMap<String, Option<T>>) -> BTreeMap<String, T> {
    entries.iter().filter_map(|(k, v)| v.clone().map(|v| (k.clone(), v))).collect()
}

/// The entries in force of section `S`, kept with the model's codes as `S` is.
struct InForce<S, T>(Arc<BTreeMap<String, T>>, std::marker::PhantomData<fn() -> S>);

fn kept<S: Section, T: Clone + Send + Sync + 'static>(
    m: &Model,
    of: impl Fn(&S) -> &BTreeMap<String, Option<T>>,
) -> Arc<BTreeMap<String, T>> {
    let kept = m.code_cache.keep(&m.codes, || InForce::<S, T>(Arc::new(in_force(of(&m.rules::<S>()))), std::marker::PhantomData));
    Arc::clone(&kept.0)
}

impl Model {
    /// The segments of `carrier` in force for the project: its codes', as it changed them. Kept until the codes change.
    pub fn segments(&self, carrier: Carrier) -> Arc<BTreeMap<String, Segment>> {
        match carrier {
            Carrier::Pipe => kept::<PipeSegments, _>(self, |s| &s.0),
            Carrier::Duct => kept::<DuctSegments, _>(self, |s| &s.0),
            Carrier::CableTray => kept::<CableTraySegments, _>(self, |s| &s.0),
            Carrier::Conduit => kept::<ConduitSegments, _>(self, |s| &s.0),
        }
    }

    /// The systems of `carrier` in force for the project.
    pub fn systems(&self, carrier: Carrier) -> Arc<BTreeMap<String, SystemDef>> {
        match carrier {
            Carrier::Pipe => kept::<PipeSystems, _>(self, |s| &s.0),
            Carrier::Duct => kept::<DuctSystems, _>(self, |s| &s.0),
            Carrier::CableTray => kept::<CableTraySystems, _>(self, |s| &s.0),
            Carrier::Conduit => kept::<ConduitSystems, _>(self, |s| &s.0),
        }
    }
}
