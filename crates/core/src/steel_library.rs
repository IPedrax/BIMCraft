//! The library of standard steel sections: the lists a country's mills roll (`data/codes/steel/`), each size as its own
//! table gives it, with the standard it is of and where it was read. A structural building code says which lists a project
//! picks its sections from (its `steel` section, [`SteelRules`]); a name of any list is taken wherever it is typed.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::codes::{Discipline, Section};
use crate::engine::Session;
use crate::model::Model;
use crate::profiles::{Profile, Shape};

const FILES: [&str; 7] = [
    include_str!("../data/codes/steel/en.csv"),
    include_str!("../data/codes/steel/uk.csv"),
    include_str!("../data/codes/steel/us.csv"),
    include_str!("../data/codes/steel/ca.csv"),
    include_str!("../data/codes/steel/anz.csv"),
    include_str!("../data/codes/steel/jp.csv"),
    include_str!("../data/codes/steel/cn.csv"),
];

/// A list of sizes: a country's or a region's.
#[derive(Clone, Debug)]
pub struct List {
    /// What a building code names it by: `EN`.
    pub key: &'static str,
    pub region: &'static str,
    pub standard: &'static str,
    /// Where its numbers were read.
    pub source: &'static str,
    pub sizes: Vec<Size>,
}

/// One size: its series (`HEA`), its section, named as its list names it, and its mass as the table gives it, kg/m.
#[derive(Clone, Debug)]
pub struct Size {
    pub series: &'static str,
    pub width: f64,
    pub depth: f64,
    pub profile: Profile,
    pub mass: f64,
}

impl List {
    /// Its series, in its order.
    pub fn series(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for s in &self.sizes {
            if out.last() != Some(&s.series) && !out.contains(&s.series) {
                out.push(s.series);
            }
        }
        out
    }

    /// The sizes of `series`.
    pub fn of(&self, series: &str) -> impl Iterator<Item = &Size> {
        self.sizes.iter().filter(move |s| s.series.eq_ignore_ascii_case(series))
    }
}

fn size(row: &'static str) -> Option<Size> {
    let mut cells = row.split(',');
    let (series, name) = (cells.next()?, cells.next()?);
    let shape = Shape::parse(cells.next()?)?;
    let mut n = || cells.next().map(|c| if c.is_empty() { Some(0.0) } else { c.parse::<f64>().ok() });
    let (depth, width, web, flange, thickness, radius, slope, mass) = (n()??, n()??, n()??, n()??, n()??, n()??, n()??, n()??);
    let profile = Profile { shape, name: name.to_string(), web, flange, thickness, radius, slope, turned: false };
    Some(Size { series, width, depth, profile, mass })
}

fn list(text: &'static str) -> Option<List> {
    let said = |k: &str| text.lines().find_map(|l| l.strip_prefix("# ")?.strip_prefix(k)?.strip_prefix(": "));
    let sizes = text.lines().filter(|l| !l.starts_with('#')).skip(1).filter_map(size).collect();
    Some(List { key: said("list")?, region: said("region")?, standard: said("standard")?, source: said("source")?, sizes })
}

/// Every list.
pub fn lists() -> &'static [List] {
    static ALL: OnceLock<Vec<List>> = OnceLock::new();
    ALL.get_or_init(|| FILES.iter().filter_map(|t| list(t)).collect())
}

/// `name` as it is looked for: in any case and spacing, `HE 200 A` as HEA 200, an × as an x.
fn plain(name: &str) -> String {
    let key: String =
        name.chars().filter(|c| !c.is_whitespace()).map(|c| if c == '×' { 'x' } else { c }).collect::<String>().to_uppercase();
    match key.strip_prefix("HE") {
        Some(rest) if rest.ends_with(['A', 'B', 'M']) && rest.starts_with(|c: char| c.is_ascii_digit()) => {
            let (size, series) = rest.split_at(rest.len() - 1);
            format!("HE{series}{size}")
        }
        _ => key,
    }
}

/// The size a name is, in any list.
pub fn find(name: &str) -> Option<&'static Size> {
    static NAMES: OnceLock<HashMap<String, &'static Size>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut out = HashMap::new();
        for s in lists().iter().flat_map(|l| &l.sizes) {
            out.entry(plain(&s.profile.name)).or_insert(s);
        }
        out
    });
    names.get(&plain(name)).copied()
}

/// Which lists of standard steel sections a structural code has a project pick from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteelRules {
    /// The lists, by key (`EN`, `UK`, `US`, `CA`, `AU/NZ`, `JP`, `CN`), in the order they are offered; none, every one.
    pub lists: Vec<String>,
}

impl Section for SteelRules {
    const DISCIPLINE: Discipline = Discipline::Structural;
    const KEY: &'static str = "steel";

    fn check(&self) -> Result<(), String> {
        match self.lists.iter().find(|k| !lists().iter().any(|l| l.key.eq_ignore_ascii_case(k))) {
            Some(k) => {
                let there: Vec<&str> = lists().iter().map(|l| l.key).collect();
                Err(format!("`lists`: there is no list of steel sections `{k}`; there are {}", there.join(", ")))
            }
            None => Ok(()),
        }
    }
}

impl Model {
    /// The lists of steel sections the project's structural code offers.
    pub fn steel_lists(&self) -> Vec<&'static List> {
        let rules = self.rules::<SteelRules>();
        let named: Vec<&'static List> = rules.lists.iter().filter_map(|k| lists().iter().find(|l| l.key.eq_ignore_ascii_case(k))).collect();
        if named.is_empty() { lists().iter().collect() } else { named }
    }
}

/// `steel_library {list?, series?, all?}`: the lists the project's structural code offers, or a series' sizes.
pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "steel_library";
    crate::commands::only(c, p, &["list", "series", "all"])?;
    let (asked, series) = (crate::commands::string(c, p, "list")?, crate::commands::string(c, p, "series")?);
    let all = crate::commands::flag(c, p, "all")?;
    let offered = s.model.steel_lists();
    let from: Vec<&List> = match &asked {
        Some(k) => vec![lists().iter().find(|l| l.key.eq_ignore_ascii_case(k)).ok_or_else(|| {
            let there: Vec<&str> = lists().iter().map(|l| l.key).collect();
            format!("{c}: there is no list `{k}`; there are {}", there.join(", "))
        })?],
        None if all => lists().iter().collect(),
        None => offered.clone(),
    };
    if let Some(series) = &series {
        let sizes: Vec<Value> = from
            .iter()
            .flat_map(|l| l.of(series).map(move |z| (l, z)))
            .map(|(l, z)| {
                let mut row = json!({"name": z.profile.name, "list": l.key, "shape": z.profile.shape.word(), "depth": z.depth,
                    "width": z.width, "mass_kg_m": z.mass});
                for (k, x) in [("web", z.profile.web), ("flange", z.profile.flange), ("thickness", z.profile.thickness)] {
                    if x > 0.0 {
                        row[k] = json!(x);
                    }
                }
                row
            })
            .collect();
        if sizes.is_empty() {
            let there: Vec<&str> = from.iter().flat_map(|l| l.series()).collect();
            return Err(format!("{c}: no series `{series}`; there are {}", there.join(", ")));
        }
        return Ok(json!({"series": series, "sizes": sizes}));
    }
    let rows: Vec<Value> = from
        .iter()
        .map(|l| {
            let series: Vec<Value> = l.series().into_iter().map(|k| json!({"series": k, "sizes": l.of(k).count()})).collect();
            json!({"list": l.key, "region": l.region, "standard": l.standard, "source": l.source, "series": series,
                "offered": offered.iter().any(|o| o.key == l.key)})
        })
        .collect();
    Ok(json!({"lists": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::STEEL_DENSITY;

    #[test]
    fn every_size_reads_fits_and_weighs_what_its_table_says() {
        let rows: usize = FILES.iter().map(|t| t.lines().filter(|l| !l.starts_with('#')).count() - 1).sum();
        assert_eq!(lists().iter().map(|l| l.sizes.len()).sum::<usize>(), rows, "every row reads");
        assert_eq!(lists().len(), FILES.len());
        for l in lists() {
            for z in &l.sizes {
                let (name, p) = (&z.profile.name, &z.profile);
                p.check(name, z.width, z.depth, p.shape == Shape::Chs).unwrap();
                let kg = p.area(z.width, z.depth) * 1e-6 * STEEL_DENSITY;
                // The smallest American channels' own table is far off its dimensions.
                let room = if matches!(name.as_str(), "C3X3.5" | "C4X4.5") {
                    0.12
                } else if p.slope > 0.0 || z.series == "MC" {
                    0.06
                } else {
                    0.025
                };
                assert!((kg - z.mass).abs() / z.mass < room, "{name}: {kg:.2} kg/m, not {}", z.mass);
            }
        }
    }

    #[test]
    fn each_list_has_its_series_and_a_name_is_one_size() {
        let series: Vec<(&str, Vec<&str>)> = lists().iter().map(|l| (l.key, l.series())).collect();
        assert_eq!(
            series,
            [
                ("EN", vec!["HEA", "HEB", "HEM", "IPE", "IPN", "UPN", "UPE"]),
                ("UK", vec!["UB", "UC", "PFC"]),
                ("US", vec!["W", "S", "HP", "C", "MC"]),
                ("CA", vec!["W", "S", "HSS"]),
                ("AU/NZ", vec!["UB", "UC", "PFC"]),
                ("JP", vec!["H"]),
                ("CN", vec!["HW", "HM", "HN"]),
            ]
        );
        for z in lists().iter().flat_map(|l| &l.sizes) {
            assert_eq!(find(&z.profile.name).unwrap().profile, z.profile, "{} names two sizes", z.profile.name);
        }
        assert_eq!(find("he 200 m").unwrap().profile.name, "HEM 200");
        assert_eq!(find("UB 457×191×67").unwrap().profile.name, "UB 457x191x67");
    }
}
