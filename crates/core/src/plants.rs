//! The plant library: the plants people grow, each with what a designer asks of one (how tall, how fast, how thirsty,
//! what light and soil, where it is native), collected from open sources by `tools/plants/collect.py`
//! ([planting](../../../docs/areas/planting.md)). It is data: `data/plants/library.json.gz`, every value with the source it
//! came from, none made up. It is large, so it is read when first asked for, never when a project opens.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::ids::Guid;

pub mod commands;
pub mod database;
pub mod exchange;
pub mod generic;
pub mod growth;
pub(crate) mod lowpoly;
pub mod params;
pub mod schedule;
pub mod symbol;

pub use database::PlantDatabase;
pub use params::TypePlant;

/// The shipped library, compressed.
static PACKED: &[u8] = include_bytes!("../data/plants/library.json.gz");
/// The library's sources, what each one's licence says and what was taken from it: `data/plants/SOURCES.md`, as the
/// collector wrote it, for the window to show.
pub const SOURCES: &str = include_str!("../data/plants/SOURCES.md");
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
    /// What links name it by: made of its accepted botanical name ([`guid_of`]), so a plant is the same plant in every
    /// release of the library and in every project. A file of the shipped library holds none; a project's entries do.
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    pub guid: Guid,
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
    /// How tall it stands grown, mm: from, to. None where no source says it of this very species.
    pub mature_height: Option<[f64; 2]>,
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

/// The shipped library, unpacked the first time it is asked for, each plant given the GUID of its name. None if the
/// file it was built with is not one.
pub fn library() -> Option<&'static Library> {
    LIBRARY
        .get_or_init(|| {
            let mut library = unpack(PACKED).ok()?;
            for e in &mut library.entries {
                e.guid = guid_of(&e.botanical);
            }
            Some(library)
        })
        .as_ref()
}

/// The GUID of the plant whose accepted botanical name is `botanical`, whatever its case: the same every time.
pub fn guid_of(botanical: &str) -> Guid {
    // FNV-1a over the name, in a space of its own.
    let hash = botanical
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    Guid::seeded(0x706c_616e_7473_2e31, hash)
}

/// `text` as a search reads it: lower case, the accents of Latin letters taken off, so `chene` finds `Chêne`.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => 'c',
            'ď' | 'đ' => 'd',
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ł' | 'ĺ' | 'ļ' | 'ľ' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' => 's',
            'ţ' | 'ť' | 'ŧ' => 't',
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            other => other,
        })
        .collect()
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

/// An error saying what is wrong with it, unless `l` is a library: every entry named once and sound ([`check_entry`]),
/// every value with its source, and each source one the library names a licence for.
pub fn check(l: &Library) -> Result<(), String> {
    if l.entries.len() > MAX_ENTRIES {
        return Err(format!("the plant library holds {} entries, more than {MAX_ENTRIES}", l.entries.len()));
    }
    if !(l.hardiness_zones.step_f.is_finite() && l.hardiness_zones.step_f > 0.0 && l.hardiness_zones.floor_f.is_finite()) {
        return Err("the plant library's hardiness zones have no table".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for e in &l.entries {
        check_entry(e, Some(&l.hardiness_zones))?;
        let who = format!("plant `{}`", e.botanical);
        if !names.insert(e.botanical.to_lowercase()) {
            return Err(format!("{who} is in the library twice"));
        }
        // Every value has its source, and the source is one the library names.
        for (field, has) in e.given() {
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

/// The most a text of an entry holds, and the most names, synonyms or list items.
const MAX_NAME: usize = 200;
const MAX_LIST: usize = 600;

impl Entry {
    /// Each field a source is named for, and whether this entry has a value of it.
    pub fn given(&self) -> [(&'static str, bool); 22] {
        [
            ("botanical", true),
            ("family", self.family.is_some()),
            ("habit", true),
            ("leaf", self.leaf.is_some()),
            ("mature_height", self.mature_height.is_some()),
            ("mature_spread", self.mature_spread.is_some()),
            ("years_to_mature", self.years_to_mature.is_some()),
            ("growth_rate", self.growth_rate.is_some()),
            ("water_need", self.water_need.is_some()),
            ("water_mm_week", self.water_mm_week.is_some()),
            ("min_temp_c", self.min_temp_c.is_some()),
            ("hardiness_zone", self.hardiness_zone.is_some()),
            ("light", self.light.is_some()),
            ("soil", self.soil.is_some()),
            ("ph", self.ph.is_some()),
            ("foliage_color", self.foliage_color.is_some()),
            ("flower_color", self.flower_color.is_some()),
            ("bloom", self.bloom.is_some()),
            ("uses", self.uses.is_some()),
            ("native", self.native.is_some()),
            ("native_regions", self.native_regions.is_some()),
            ("invasive", self.invasive.is_some()),
        ]
    }

    /// Its common name in language `code`, else in English, else none.
    pub fn common_in(&self, code: &str) -> Option<&str> {
        self.common.get(code).or_else(|| self.common.get("en")).map(String::as_str)
    }
}

/// An error saying what to fix, unless `e` is a plant: its ranges in order and in bounds, its words the library's own,
/// its texts and lists no longer than a library holds. With `zones`, its hardiness zone is its minimum temperature's.
pub fn check_entry(e: &Entry, zones: Option<&Zones>) -> Result<(), String> {
    let who = format!("plant `{}`", e.botanical);
    let named = |t: &str| !t.trim().is_empty() && t.chars().count() <= MAX_NAME && !t.chars().any(char::is_control);
    if !named(&e.botanical) {
        return Err(format!("a plant has no botanical name, or one past {MAX_NAME} characters"));
    }
    if e.synonyms.len() > MAX_LIST || e.common.len() > MAX_LIST || e.sources.len() > 4 * MAX_LIST || e.ids.len() > MAX_LIST {
        return Err(format!("{who}: more than {MAX_LIST} synonyms, common names or ids"));
    }
    let texts = e.synonyms.iter().chain(e.common.values()).chain(e.common.keys()).chain(e.family.iter()).chain(e.sources.values());
    if let Some(t) = texts.chain(e.sources.keys()).chain(e.ids.keys()).find(|t| !named(t)) {
        return Err(format!("{who}: `{}` is no name: 1 to {MAX_NAME} characters", t.chars().take(40).collect::<String>()));
    }
    let lists = [&e.soil, &e.uses, &e.native_regions, &e.invasive];
    if lists.iter().any(|l| l.as_ref().is_some_and(|l| l.len() > MAX_LIST || l.iter().any(|t| !named(t)))) {
        return Err(format!("{who}: its soil, uses, native regions and invasive ranges are lists of names, {MAX_LIST} at most"));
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
    range("mature height (mm)", &e.mature_height, 10.0, 150_000.0)?;
    range("mature spread (mm)", &e.mature_spread, 10.0, 150_000.0)?;
    range("soil pH", &e.ph, 3.0, 10.0)?;
    if e.years_to_mature.is_some_and(|y| !(y.is_finite() && y > 0.0 && y <= 5000.0))
        || e.water_mm_week.is_some_and(|w| !(w.is_finite() && (0.0..=1000.0).contains(&w)))
    {
        return Err(format!("{who}: years to maturity are over 0 and up to 5000, water a week 0 to 1000 mm"));
    }
    if !e.popularity.is_finite() || e.popularity < 0.0 {
        return Err(format!("{who}: its popularity is a number, 0 or more"));
    }
    // No colder than the coldest air measured on Earth: a tamarack bears -62 °C.
    if e.min_temp_c.is_some_and(|t| !(-90.0..=30.0).contains(&t)) {
        return Err(format!("{who}: it bears {:?} °C at the least: -90 to 30", e.min_temp_c));
    }
    if let Some(zones) = zones {
        // The temperature is kept to a tenth of a degree, so at a zone's edge either side of it is its zone.
        let of = e.min_temp_c.map(|t| [zone(zones, t - 0.06), zone(zones, t + 0.06)]);
        if !of.map_or(e.hardiness_zone.is_none(), |z| e.hardiness_zone.is_some() && z.contains(&e.hardiness_zone)) {
            return Err(format!("{who}: its hardiness zone {:?} is not its minimum temperature's", e.hardiness_zone));
        }
    } else if e.hardiness_zone.is_some_and(|z| !(1..=13).contains(&z)) {
        return Err(format!("{who}: a hardiness zone is 1 to 13, not {:?}", e.hardiness_zone));
    }
    if e.bloom.as_ref().is_some_and(|b| b.is_empty() || b.len() > 12 || b.iter().any(|m| !(1..=12).contains(m))) {
        return Err(format!("{who}: it blooms in months 1 to 12, not {:?}", e.bloom));
    }
    if e.light.as_ref().is_some_and(|x| x.is_empty() || x.len() > 3 || x.iter().any(|v| !LIGHT.contains(&v.as_str()))) {
        return Err(format!("{who}: its light is of {}, not {:?}", LIGHT.join(", "), e.light));
    }
    if e.native.as_ref().is_some_and(|x| x.is_empty() || x.len() > 9 || x.iter().any(|v| !REGIONS.contains(&v.as_str()))) {
        return Err(format!("{who}: it is native to regions of {}, not {:?}", REGIONS.join(", "), e.native));
    }
    let color = |what: &str, c: &Option<String>| match c {
        Some(c) if !(c.len() == 7 && c.starts_with('#') && c.chars().skip(1).all(|x| x.is_ascii_hexdigit())) => {
            Err(format!("{who}: its {what} is `{c}`, not #rrggbb"))
        }
        _ => Ok(()),
    };
    color("foliage colour", &e.foliage_color)?;
    color("flower colour", &e.flower_color)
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
        assert!((3000..=6000).contains(&l.entries.len()), "{} entries", l.entries.len());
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
        bad.entries[1].mature_height = Some([5000.0, 1000.0]);
        assert!(check(&bad).unwrap_err().contains("mature height"));
        let mut bad = l.clone();
        bad.entries.truncate(3);
        bad.entries[2].botanical = bad.entries[0].botanical.to_uppercase();
        assert!(check(&bad).unwrap_err().contains("twice"));
        let mut bad = l.clone();
        bad.entries.retain(|e| e.mature_height.is_some());
        bad.entries.truncate(3);
        bad.entries[0].sources.remove("mature_height");
        assert!(check(&bad).unwrap_err().contains("`mature_height` has no source"));
        // What is no library is said to be none, never a panic.
        assert!(unpack(b"not gzip").is_err());
    }

    #[test]
    fn the_plant_library_spans_every_region_and_habit() {
        let l = the_library();
        // Every region of the world's gardens has 200 plants native to it and more: the floor its collector fills to.
        for region in REGIONS.iter().filter(|r| **r != "Antarctic") {
            let n = l.entries.iter().filter(|e| e.native.as_ref().is_some_and(|x| x.iter().any(|v| v == region))).count();
            assert!(n >= 200, "{region}: {n} plants");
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
        // Most have an English name; one no source gives an English name keeps those it has.
        let english = l.entries.iter().filter(|e| e.common.contains_key("en")).count();
        assert!(english * 4 >= l.entries.len() * 3, "{english} English names");
        // How wide a tree grows and how many years it takes are measured of some, and none for the rest.
        let spreads = l.entries.iter().filter(|e| e.mature_spread.is_some()).count();
        let years = l.entries.iter().filter(|e| e.years_to_mature.is_some()).count();
        assert!(spreads >= 200 && years >= 20, "{spreads} spreads, {years} years to maturity");
    }

    #[test]
    fn a_conifer_is_no_round_tree_unless_usda_says_so() {
        let l = library().expect("the plant library");
        let conifers = ["Pinaceae", "Cupressaceae", "Taxaceae", "Araucariaceae", "Podocarpaceae", "Sciadopityaceae"];
        let by = |e: &Entry, key: &str| e.sources["habit"].split('+').any(|s| s == key);
        let round: Vec<&str> = l
            .entries
            .iter()
            .filter(|e| e.habit == "tree_round" && e.family.as_deref().is_some_and(|f| conifers.contains(&f)) && !by(e, "usda"))
            .map(|e| e.botanical.as_str())
            .collect();
        assert!(round.is_empty(), "round conifers: {round:?}");
        // The few known to be otherwise, and a broadleaf, by default too.
        for (name, habit) in [
            ("Abies alba", "tree_conical"),
            ("Pinus pinea", "tree_spreading"),
            ("Cupressus sempervirens", "tree_columnar"),
            ("Cedrus libani", "tree_spreading"),
            ("Quercus robur", "tree_round"),
        ] {
            let e = l.find(name).unwrap_or_else(|| panic!("{name} is not in the library"));
            assert!(e.habit == habit && by(e, "default"), "{name}: {} by {}", e.habit, e.sources["habit"]);
        }
        // A tree's crown is USDA's or the default, and never passed off as another source's.
        for e in l.entries.iter().filter(|e| e.habit.starts_with("tree_")) {
            assert!(by(e, "usda") || by(e, "default"), "{}: its crown is by {}", e.botanical, e.sources["habit"]);
        }
        assert!(l.licences["default"].contains("no source's value"));
    }

    #[test]
    fn each_species_has_a_kew_id_of_its_own() {
        let l = library().expect("the plant library");
        // A species and a variety of it that Kew's checklist doesn't keep apart have one; two species never.
        let species = |e: &Entry| e.botanical.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let mut held: BTreeMap<&str, String> = BTreeMap::new();
        for e in &l.entries {
            let Some(id) = e.ids.get("powo").and_then(serde_json::Value::as_str) else { continue };
            let first = held.entry(id).or_insert_with(|| species(e));
            assert_eq!(*first, species(e), "{} has the Kew ID {id} of {first}", e.botanical);
        }
        // Names of two plants, and names GBIF puts others under: each by Kew's record of its own.
        for (name, id) in [
            ("Acer floridanum", "1772-2"),
            ("Acer saccharinum", "1892-2"),
            ("Bidens coronata", "32645-2"),
            ("Schedonorus arundinaceus", "973267-1"),
            ("Capparis spinosa", "146789-1"),
            ("Holodiscus australis", "725644-1"),
        ] {
            let e = l.find(name).unwrap_or_else(|| panic!("{name} is not in the library"));
            assert_eq!(e.ids["powo"], *id, "{name}");
        }
        // And what was read by the wrong one with it: the Florida maple is not native to eastern Canada.
        let regions = l.find("Acer floridanum").and_then(|e| e.native_regions.as_ref()).expect("where it is native");
        assert!(regions.iter().any(|r| r == "Southeastern U.S.A.") && !regions.iter().any(|r| r == "Eastern Canada"), "{regions:?}");
    }

    #[test]
    fn no_plant_has_another_species_values() {
        let l = library().expect("the plant library");
        let of = |name: &str| l.find(name).unwrap_or_else(|| panic!("{name} is not in the library"));
        // USDA's row under GBIF's name was another species', by Kew's checklist: nothing of USDA's is left in it.
        for name in [
            "Capparis spinosa",
            "Acorus calamus",
            "Arctostaphylos uva-ursi",
            "Eriogonum crosbyae",
            "Holodiscus australis",
            "Rhododendron columbianum",
            "Abelia chinensis",
            "Elymus violaceus",
            "Achnatherum calamagrostis",
        ] {
            let e = of(name);
            assert_eq!(e.botanical, name);
            let left: Vec<&String> = e.sources.iter().filter(|(_, s)| s.split('+').any(|k| k == "usda")).map(|(f, _)| f).collect();
            assert!(left.is_empty() && !e.ids.contains_key("usda"), "{name}: {left:?} of USDA's");
        }
        // The caper is a low shrub of the Mediterranean, not the six metres of Hawaii's.
        let caper = of("Capparis spinosa");
        assert!(caper.mature_height.is_some_and(|h| h[1] < 4_000.0) && caper.sources["mature_height"] == "austraits", "{caper:?}");
        // No source gives a height of this one, so it has none, and says no source of one.
        let buckwheat = of("Eriogonum crosbyae");
        assert!(buckwheat.mature_height.is_none() && !buckwheat.sources.contains_key("mature_height"), "{buckwheat:?}");
        // In general: a value of USDA's stands only in an entry that names the USDA plant it is of.
        for e in &l.entries {
            let usda = e.sources.values().any(|s| s.split('+').any(|k| k == "usda"));
            assert_eq!(usda, e.ids.contains_key("usda"), "{}", e.botanical);
        }
        // A variety of the same species keeps its values.
        assert_eq!(of("Taxodium distichum").sources["mature_height"], "usda");
    }

    #[test]
    fn spot_checks_hold() {
        let l = the_library();
        let of = |name: &str| l.find(name).unwrap_or_else(|| panic!("{name} is not in the library"));
        // A sugar maple: a tall deciduous tree of eastern North America that bears shade and deep cold.
        let maple = of("Acer saccharum");
        assert_eq!((maple.family.as_deref(), maple.leaf.as_deref()), (Some("Sapindaceae"), Some("deciduous")));
        assert!(maple.habit.starts_with("tree_") && maple.mature_height.is_some_and(|h| h[1] > 20_000.0), "{maple:?}");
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
        // Plants of the rest of the world's gardens, each about as tall as it is known to grow, m; and where it is from.
        for (name, habit, low, high, region) in [
            ("Quercus robur", "tree_", 15.0, 45.0, "Europe"),
            ("Olea europaea", "tree_", 4.0, 20.0, "Africa"),
            ("Acer palmatum", "tree_", 3.0, 16.0, "Temperate Asia"),
            ("Phoenix dactylifera", "palm", 10.0, 35.0, "Temperate Asia"),
            ("Eucalyptus regnans", "tree_", 50.0, 110.0, "Australasia"),
            ("Agapanthus praecox", "perennial", 0.4, 1.8, "Africa"),
            ("Lavandula angustifolia", "shrub_dwarf", 0.2, 1.2, "Europe"),
            ("Solanum lycopersicum", "shrub_dwarf", 0.4, 3.0, "Southern America"),
        ] {
            let e = of(name);
            let [from, to] = e.mature_height.unwrap_or_else(|| panic!("{name} has no height"));
            assert!(
                e.habit.starts_with(habit) && to >= low * 1000.0 && to <= high * 1000.0 && from <= to,
                "{name}: {} {from} to {to}",
                e.habit
            );
            assert!(e.native.as_ref().is_some_and(|n| n.iter().any(|r| r == region)), "{name}: {:?}", e.native);
        }
        // Spreads and years measured: a pedunculate oak is broad, a silver birch narrow; an oak takes longer than an alder.
        let middle = |r: [f64; 2]| (r[0] + r[1]) / 2000.0;
        let (oak, birch) = (of("Quercus robur"), of("Betula pendula"));
        let (broad, narrow) = (middle(oak.mature_spread.unwrap()), middle(birch.mature_spread.unwrap()));
        assert!((8.0..=25.0).contains(&broad) && (5.0..=13.0).contains(&narrow) && broad > narrow, "{broad} m, {narrow} m");
        let years = |name: &str| of(name).years_to_mature.unwrap_or_else(|| panic!("{name} has no years"));
        assert!((20.0..=90.0).contains(&years("Betula pendula")) && years("Quercus petraea") > years("Alnus glutinosa"));
        // Two authors named two maples Acer floridanum: the measures of one (the silver maple) are not the other's.
        assert!(of("Acer floridanum").mature_spread.is_none() && of("Acer floridanum").years_to_mature.is_none());
        // A tree is neither a pole nor a pancake.
        for e in l.entries.iter().filter(|e| e.mature_spread.is_some()) {
            let ratio = middle(e.mature_spread.unwrap()) / middle(e.mature_height.unwrap());
            assert!((0.1..=2.0).contains(&ratio), "{}: {ratio}", e.botanical);
        }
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
