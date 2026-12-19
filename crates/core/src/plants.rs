//! The plant library: the plants people grow, each with what a designer asks of one (how tall, how fast, how thirsty,
//! what light and soil, where it is native), collected from open sources by `tools/plants/collect.py`
//! ([the site](../../../docs/areas/site.md#the-plant-library)). It is data: `data/plants/library.json.gz`, every value with the source it
//! came from, none made up. It is large, so it is read when first asked for, never when a project opens.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// The shipped library, compressed.
static PACKED: &[u8] = include_bytes!("../data/plants/library.json.gz");
/// The most it may unpack to: a library is a few megabytes, and what unpacks to more is not one.
const MAX_BYTES: u64 = 96 << 20;
/// The most entries a library holds.
pub const MAX_ENTRIES: usize = 50_000;

/// How a plant grows, as it is drawn.
pub const HABITS: [&str; 20] = [
    "tree_round",
    "tree_oval",
    "tree_conical",
    "tree_columnar",
    "tree_weeping",
    "tree_spreading",
    "palm",
    "shrub",
    "shrub_dwarf",
    "climber",
    "perennial",
    "grass",
    "fern",
    "groundcover",
    "succulent",
    "bulb",
    "annual",
    "aquatic",
    "vegetable",
    "herb",
];
pub const LEAVES: [&str; 3] = ["evergreen", "semi_evergreen", "deciduous"];
pub const RATES: [&str; 3] = ["slow", "moderate", "fast"];
pub const WATER: [&str; 5] = ["very_low", "low", "moderate", "high", "aquatic"];
pub const LIGHT: [&str; 3] = ["full_sun", "part_shade", "shade"];
/// The regions a plant may be native to: the continents of the World Geographical Scheme for Recording Plant
/// Distributions (TDWG), level 1.
pub const REGIONS: [&str; 9] =
    ["Europe", "Africa", "Temperate Asia", "Tropical Asia", "Australasia", "Pacific", "Northern America", "Southern America", "Antarctic"];

/// A plant of the library. A field no source gives is none; every other has its source in `sources`, by its name (a
/// common name's as `common.<language>`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Its accepted botanical name.
    pub botanical: String,
    #[serde(default)]
    pub synonyms: Vec<String>,
    pub family: Option<String>,
    /// Its common names, by language.
    #[serde(default)]
    pub common: BTreeMap<String, String>,
    /// One of [`HABITS`].
    pub habit: String,
    /// One of [`LEAVES`].
    pub leaf: Option<String>,
    /// How tall it stands grown, mm: from, to.
    pub mature_height: [f64; 2],
    pub mature_spread: Option<[f64; 2]>,
    pub years_to_mature: Option<f64>,
    /// One of [`RATES`].
    pub growth_rate: Option<String>,
    /// One of [`WATER`].
    pub water_need: Option<String>,
    pub water_mm_week: Option<f64>,
    /// The coldest it bears, °C.
    pub min_temp_c: Option<f64>,
    /// Its USDA hardiness zone, worked out from `min_temp_c` by the zones' own table.
    pub hardiness_zone: Option<u8>,
    /// Of [`LIGHT`].
    pub light: Option<Vec<String>>,
    pub soil: Option<Vec<String>>,
    pub ph: Option<[f64; 2]>,
    /// `#rrggbb`.
    pub foliage_color: Option<String>,
    pub flower_color: Option<String>,
    /// The months it flowers in, 1 to 12.
    pub bloom: Option<Vec<u8>>,
    pub uses: Option<Vec<String>>,
    /// Of [`REGIONS`].
    pub native: Option<Vec<String>>,
    /// The same, by TDWG level 2 region.
    pub native_regions: Option<Vec<String>>,
    pub invasive: Option<Vec<String>>,
    /// yes, no or unknown.
    pub toxic_pets: String,
    /// How widely it is known and grown: its Wikidata sitelinks, and the log of its living specimens in GBIF.
    #[serde(default)]
    pub popularity: f64,
    /// Where each value is from, by the field's name: a key of the library's `licences`, or two joined by `+`.
    pub sources: BTreeMap<String, String>,
    /// What it is called in the sources: `gbif`, `wikidata`, `powo`, `usda`.
    #[serde(default)]
    pub ids: BTreeMap<String, serde_json::Value>,
}

/// The table hardiness zones are read from: zone 1 from `floor_f` °F, each `step_f` wide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zones {
    pub source: String,
    pub floor_f: f64,
    pub step_f: f64,
}

/// A plant library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    /// The day its sources were fetched.
    pub version: String,
    /// Each source's name, its owner and its licence, by the key `sources` name it by.
    pub licences: BTreeMap<String, String>,
    pub hardiness_zones: Zones,
    pub entries: Vec<Entry>,
}

static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();

/// The shipped library, unpacked the first time it is asked for. None if the file it was built with is not one.
pub fn library() -> Option<&'static Library> {
    LIBRARY.get_or_init(|| unpack(PACKED).ok()).as_ref()
}

/// Whether the shipped library has been unpacked yet: opening a project never does it.
pub fn loaded() -> bool {
    LIBRARY.get().is_some()
}

/// A library read from its gzip: no more than [`MAX_BYTES`] of it, and checked.
pub fn unpack(packed: &[u8]) -> Result<Library, String> {
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut text)
        .map_err(|e| format!("the plant library is no gzip: {e}"))?;
    if text.len() as u64 > MAX_BYTES {
        return Err(format!("the plant library unpacks to more than {MAX_BYTES} bytes"));
    }
    let library: Library = serde_json::from_slice(&text).map_err(|e| format!("the plant library is not as this version reads one: {e}"))?;
    check(&library)?;
    Ok(library)
}

impl Library {
    /// The entry of a botanical name, its accepted one or a synonym, whatever the case.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        let name = name.trim();
        self.entries
            .iter()
            .find(|e| e.botanical.eq_ignore_ascii_case(name))
            .or_else(|| self.entries.iter().find(|e| e.synonyms.iter().any(|s| s.eq_ignore_ascii_case(name))))
    }
}

/// The hardiness zone of a minimum temperature, °C, by `zones`: 1 to 13.
pub fn zone(zones: &Zones, min_temp_c: f64) -> Option<u8> {
    let f = min_temp_c * 9.0 / 5.0 + 32.0;
    let z = ((f - zones.floor_f) / zones.step_f).floor() + 1.0;
    (zones.step_f > 0.0 && z.is_finite()).then(|| z.clamp(1.0, 13.0) as u8)
}

/// An error saying what is wrong with it, unless `l` is a library: every entry named once, its ranges in order and in
/// bounds, its words the library's own, and every value with its source.
pub fn check(l: &Library) -> Result<(), String> {
    if l.entries.len() > MAX_ENTRIES {
        return Err(format!("the plant library holds {} entries, more than {MAX_ENTRIES}", l.entries.len()));
    }
    if !(l.hardiness_zones.step_f.is_finite() && l.hardiness_zones.step_f > 0.0 && l.hardiness_zones.floor_f.is_finite()) {
        return Err("the plant library's hardiness zones have no table".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for e in &l.entries {
        let who = format!("plant `{}`", e.botanical);
        if e.botanical.trim().is_empty() || e.botanical.chars().count() > 200 {
            return Err("a plant has no botanical name, or one past 200 characters".into());
        }
        if !names.insert(e.botanical.to_lowercase()) {
            return Err(format!("{who} is in the library twice"));
        }
        let one_of = |what: &str, value: &Option<String>, among: &[&str]| match value {
            Some(v) if !among.contains(&v.as_str()) => Err(format!("{who}: its {what} is `{v}`, not one of {}", among.join(", "))),
            _ => Ok(()),
        };
        one_of("habit", &Some(e.habit.clone()), &HABITS)?;
        one_of("leaf", &e.leaf, &LEAVES)?;
        one_of("growth rate", &e.growth_rate, &RATES)?;
        one_of("water need", &e.water_need, &WATER)?;
        one_of("toxicity to pets", &Some(e.toxic_pets.clone()), &["yes", "no", "unknown"])?;
        let range = |what: &str, r: &Option<[f64; 2]>, lo: f64, hi: f64| match r {
            Some([a, b]) if !(a.is_finite() && b.is_finite() && *a >= lo && a <= b && *b <= hi) => {
                Err(format!("{who}: its {what} runs from {a} to {b}: in order, {lo} to {hi}"))
            }
            _ => Ok(()),
        };
        range("mature height (mm)", &Some(e.mature_height), 10.0, 150_000.0)?;
        range("mature spread (mm)", &e.mature_spread, 10.0, 150_000.0)?;
        range("soil pH", &e.ph, 3.0, 10.0)?;
        // No colder than the coldest air measured on Earth: a tamarack bears -62 °C.
        if e.min_temp_c.is_some_and(|t| !(-90.0..=30.0).contains(&t)) {
            return Err(format!("{who}: it bears {:?} °C at the least: -90 to 30", e.min_temp_c));
        }
        // The temperature is kept to a tenth of a degree, so at a zone's edge either side of it is its zone.
        let zones = e.min_temp_c.map(|t| [zone(&l.hardiness_zones, t - 0.06), zone(&l.hardiness_zones, t + 0.06)]);
        if !zones.map_or(e.hardiness_zone.is_none(), |z| e.hardiness_zone.is_some() && z.contains(&e.hardiness_zone)) {
            return Err(format!("{who}: its hardiness zone {:?} is not its minimum temperature's", e.hardiness_zone));
        }
        if e.bloom.as_ref().is_some_and(|b| b.is_empty() || b.iter().any(|m| !(1..=12).contains(m))) {
            return Err(format!("{who}: it blooms in months 1 to 12, not {:?}", e.bloom));
        }
        if e.light.as_ref().is_some_and(|x| x.is_empty() || x.iter().any(|v| !LIGHT.contains(&v.as_str()))) {
            return Err(format!("{who}: its light is of {}, not {:?}", LIGHT.join(", "), e.light));
        }
        if e.native.as_ref().is_some_and(|x| x.is_empty() || x.iter().any(|v| !REGIONS.contains(&v.as_str()))) {
            return Err(format!("{who}: it is native to regions of {}, not {:?}", REGIONS.join(", "), e.native));
        }
        let color = |what: &str, c: &Option<String>| match c {
            Some(c) if !(c.len() == 7 && c.starts_with('#') && c.chars().skip(1).all(|x| x.is_ascii_hexdigit())) => {
                Err(format!("{who}: its {what} is `{c}`, not #rrggbb"))
            }
            _ => Ok(()),
        };
        color("foliage colour", &e.foliage_color)?;
        color("flower colour", &e.flower_color)?;
        // Every value has its source, and the source is one the library names.
        let given: [(&str, bool); 22] = [
            ("botanical", true),
            ("family", e.family.is_some()),
            ("habit", true),
            ("leaf", e.leaf.is_some()),
            ("mature_height", true),
            ("mature_spread", e.mature_spread.is_some()),
            ("years_to_mature", e.years_to_mature.is_some()),
            ("growth_rate", e.growth_rate.is_some()),
            ("water_need", e.water_need.is_some()),
            ("water_mm_week", e.water_mm_week.is_some()),
            ("min_temp_c", e.min_temp_c.is_some()),
            ("hardiness_zone", e.hardiness_zone.is_some()),
            ("light", e.light.is_some()),
            ("soil", e.soil.is_some()),
            ("ph", e.ph.is_some()),
            ("foliage_color", e.foliage_color.is_some()),
            ("flower_color", e.flower_color.is_some()),
            ("bloom", e.bloom.is_some()),
            ("uses", e.uses.is_some()),
            ("native", e.native.is_some()),
            ("native_regions", e.native_regions.is_some()),
            ("invasive", e.invasive.is_some()),
        ];
        for (field, has) in given {
            if has && !e.sources.contains_key(field) {
                return Err(format!("{who}: its `{field}` has no source"));
            }
        }
        if let Some(lang) = e.common.keys().find(|lang| !e.sources.contains_key(&format!("common.{lang}"))) {
            return Err(format!("{who}: its common name in `{lang}` has no source"));
        }
        if let Some((field, source)) = e.sources.iter().find(|(_, s)| s.split('+').any(|k| !l.licences.contains_key(k))) {
            return Err(format!("{who}: `{field}` is from `{source}`, which the library names no licence for"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_library() -> &'static Library {
        library().unwrap_or_else(|| panic!("the shipped plant library: {}", unpack(PACKED).err().unwrap_or_default()))
    }

    #[test]
    fn the_plant_library_is_valid() {
        let l = the_library();
        assert!(l.entries.len() >= 1000, "{} entries", l.entries.len());
        check(l).unwrap();
        // In the order of their names, which a search and a diff of two builds both want.
        assert!(l.entries.windows(2).all(|w| w[0].botanical < w[1].botanical));
        // A source the library names no licence for, a range out of order and a name twice are each refused.
        let mut bad = l.clone();
        bad.entries.truncate(3);
        bad.entries[0].sources.insert("leaf".into(), "somewhere".into());
        assert!(check(&bad).unwrap_err().contains("names no licence for"));
        let mut bad = l.clone();
        bad.entries.truncate(3);
        bad.entries[1].mature_height = [5000.0, 1000.0];
        assert!(check(&bad).unwrap_err().contains("mature height"));
        let mut bad = l.clone();
        bad.entries.truncate(3);
        bad.entries[2].botanical = bad.entries[0].botanical.to_uppercase();
        assert!(check(&bad).unwrap_err().contains("twice"));
        let mut bad = l.clone();
        bad.entries.truncate(3);
        bad.entries[0].sources.remove("mature_height");
        assert!(check(&bad).unwrap_err().contains("`mature_height` has no source"));
        // What is no library is said to be none, never a panic.
        assert!(unpack(b"not gzip").is_err());
    }

    #[test]
    fn the_plant_library_spans_every_region_and_habit() {
        let l = the_library();
        // Every region of the world's gardens has plants native to it. The sources' heights are the United States
        // Department of Agriculture's, so Northern America has most, and the rest what also grows there.
        for region in REGIONS.iter().filter(|r| **r != "Antarctic") {
            let n = l.entries.iter().filter(|e| e.native.as_ref().is_some_and(|x| x.iter().any(|v| v == region))).count();
            assert!(n >= 40, "{region}: {n} plants");
        }
        // Every habit the sources can tell apart. They say of no plant that it is a kitchen herb, a vegetable (those are
        // uses there, not habits) or a weeping tree.
        let told: std::collections::BTreeSet<&str> = l.entries.iter().map(|e| e.habit.as_str()).collect();
        let untold = ["herb", "vegetable", "tree_weeping"];
        for habit in HABITS {
            assert_eq!(told.contains(habit), !untold.contains(&habit), "{habit}");
        }
        // Names in the languages the app speaks, where Wikidata has them.
        for lang in ["en", "de", "fr", "es", "pt", "zh"] {
            let n = l.entries.iter().filter(|e| e.common.contains_key(lang)).count();
            assert!(n >= 150, "{lang}: {n} names");
        }
        assert!(l.entries.iter().all(|e| e.common.contains_key("en") || e.common.is_empty()));
    }

    #[test]
    fn spot_checks_hold() {
        let l = the_library();
        let of = |name: &str| l.find(name).unwrap_or_else(|| panic!("{name} is not in the library"));
        // A sugar maple: a tall deciduous tree of eastern North America that bears shade and deep cold.
        let maple = of("Acer saccharum");
        assert_eq!((maple.family.as_deref(), maple.leaf.as_deref()), (Some("Sapindaceae"), Some("deciduous")));
        assert!(maple.habit.starts_with("tree_") && maple.mature_height[1] > 20_000.0, "{maple:?}");
        assert!(maple.light.as_ref().unwrap().iter().any(|x| x == "shade"));
        assert!(maple.min_temp_c.unwrap() < -30.0 && maple.hardiness_zone.unwrap() <= 4);
        assert_eq!(maple.native.as_deref(), Some(&["Northern America".to_string()][..]));
        assert_eq!(maple.common.get("en").map(String::as_str), Some("sugar maple"));
        assert_eq!(maple.common.get("de").map(String::as_str), Some("Zucker-Ahorn"));
        // A quaking aspen wants full sun, and grows fast; a jack pine too.
        for name in ["Populus tremuloides", "Pinus banksiana"] {
            let tree = of(name);
            assert_eq!(tree.light.as_deref(), Some(&["full_sun".to_string()][..]), "{name}");
            assert_eq!(tree.growth_rate.as_deref(), Some("fast"), "{name}");
        }
        // An eastern hemlock is an evergreen that bears shade.
        let hemlock = of("Tsuga canadensis");
        assert_eq!(hemlock.leaf.as_deref(), Some("evergreen"));
        assert!(hemlock.light.as_ref().unwrap().iter().any(|x| x == "shade"));
        // Grasses, palms, ferns and cacti are what their families are, whatever shape a source gives them.
        assert_eq!(of("Andropogon gerardii").habit, "grass");
        assert_eq!(of("Sabal palmetto").habit, "palm");
        assert_eq!(of("Carnegiea gigantea").habit, "succulent");
        assert!(l.entries.iter().filter(|e| e.habit == "fern").all(|e| e.family.is_some()));
        // A synonym finds its accepted name, whatever the case.
        assert!(l.find("acer SACCHARUM").is_some() && l.find("No such plant").is_none());
        let with_synonym = l.entries.iter().find(|e| !e.synonyms.is_empty()).unwrap();
        assert_eq!(l.find(&with_synonym.synonyms[0]).map(|e| &e.botanical), Some(&with_synonym.botanical));
    }

    #[test]
    fn a_hardiness_zone_is_its_minimum_temperatures() {
        let zones = &the_library().hardiness_zones;
        // Zone 1 is under -50 °F, zone 7 from 0 °F, zone 10 from 30 °F, zone 13 from 60 °F.
        let f = |f: f64| zone(zones, (f - 32.0) * 5.0 / 9.0);
        assert_eq!((f(-55.0), f(-45.0), f(5.0), f(35.0), f(65.0), f(-90.0)), (Some(1), Some(2), Some(7), Some(10), Some(13), Some(1)));
    }
}
