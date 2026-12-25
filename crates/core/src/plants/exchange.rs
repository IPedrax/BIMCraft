//! Plant databases as files a user makes and reads elsewhere: XML as building codes have, CSV for spreadsheets, and JSON,
//! the library's own form ([planting](../../../../docs/areas/planting.md#files)). XML's attributes are CSV's columns: a
//! plant is a flat record either way, read by [`from_record`] and written by [`record`].

use std::collections::BTreeMap;

use serde_json::Value;

use crate::ids::Guid;
use crate::plants::Entry;

/// The most a plant database file may be: a library of 50,000 plants is some tens of megabytes.
pub const MAX_FILE: u64 = 128 << 20;

/// A file's format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Xml,
    Csv,
    Json,
}

impl Format {
    pub fn named(name: &str) -> Option<Format> {
        match name {
            "xml" => Some(Format::Xml),
            "csv" => Some(Format::Csv),
            "json" => Some(Format::Json),
            _ => None,
        }
    }

    /// By a path's extension.
    pub fn of_path(path: &str) -> Option<Format> {
        Format::named(&std::path::Path::new(path).extension()?.to_string_lossy().to_lowercase())
    }
}

/// What a file held: its name for itself, its plants, each refused row with its line, and what it held that this
/// version doesn't know.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub name: Option<String>,
    pub entries: Vec<Entry>,
    pub refused: Vec<(usize, String)>,
    pub left_out: Vec<String>,
}

/// The columns of a record, in the order a file is written in. A list is its items joined by `;`.
pub const COLUMNS: [&str; 29] = [
    "guid",
    "botanical",
    "synonyms",
    "family",
    "habit",
    "leaf",
    "height_min",
    "height_max",
    "spread_min",
    "spread_max",
    "years_to_mature",
    "growth_rate",
    "water_need",
    "water_mm_week",
    "min_temp_c",
    "hardiness_zone",
    "light",
    "soil",
    "ph_min",
    "ph_max",
    "foliage_color",
    "flower_color",
    "bloom",
    "uses",
    "native",
    "native_regions",
    "invasive",
    "toxic_pets",
    "popularity",
];

/// A plant as a flat record: its columns, and its common names by language.
pub fn record(e: &Entry) -> (BTreeMap<&'static str, String>, &BTreeMap<String, String>) {
    let mut r: BTreeMap<&'static str, String> = BTreeMap::new();
    let list = |l: &Option<Vec<String>>| l.as_ref().map(|l| l.join(";"));
    let num = |x: f64| format!("{}", (x * 1000.0).round() / 1000.0);
    let mut put = |k: &'static str, v: Option<String>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            r.insert(k, v);
        }
    };
    put("guid", (!e.guid.is_nil()).then(|| e.guid.to_string()));
    put("botanical", Some(e.botanical.clone()));
    put("synonyms", Some(e.synonyms.join(";")));
    put("family", e.family.clone());
    put("habit", Some(e.habit.clone()));
    put("leaf", e.leaf.clone());
    put("height_min", Some(num(e.mature_height[0])));
    put("height_max", Some(num(e.mature_height[1])));
    put("spread_min", e.mature_spread.map(|s| num(s[0])));
    put("spread_max", e.mature_spread.map(|s| num(s[1])));
    put("years_to_mature", e.years_to_mature.map(num));
    put("growth_rate", e.growth_rate.clone());
    put("water_need", e.water_need.clone());
    put("water_mm_week", e.water_mm_week.map(num));
    put("min_temp_c", e.min_temp_c.map(num));
    put("hardiness_zone", e.hardiness_zone.map(|z| z.to_string()));
    put("light", list(&e.light));
    put("soil", list(&e.soil));
    put("ph_min", e.ph.map(|p| num(p[0])));
    put("ph_max", e.ph.map(|p| num(p[1])));
    put("foliage_color", e.foliage_color.clone());
    put("flower_color", e.flower_color.clone());
    put("bloom", e.bloom.as_ref().map(|b| b.iter().map(u8::to_string).collect::<Vec<_>>().join(";")));
    put("uses", list(&e.uses));
    put("native", list(&e.native));
    put("native_regions", list(&e.native_regions));
    put("invasive", list(&e.invasive));
    put("toxic_pets", Some(e.toxic_pets.clone()));
    put("popularity", (e.popularity > 0.0).then(|| num(e.popularity)));
    (r, &e.common)
}

/// The plant a record is, or what is wrong with it. `sources` are its values' sources by field, where the file names them.
pub fn from_record(
    r: &BTreeMap<String, String>,
    common: BTreeMap<String, String>,
    sources: BTreeMap<String, String>,
) -> Result<Entry, String> {
    let text = |k: &str| r.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    let list = |k: &str| {
        text(k)
            .map(|v| v.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<String>>())
            .filter(|l| !l.is_empty())
    };
    let num = |k: &str| match text(k) {
        None => Ok(None),
        Some(v) => v
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| format!("`{k}` is `{v}`, not a number")),
    };
    let range = |lo: &str, hi: &str| -> Result<Option<[f64; 2]>, String> {
        Ok(match (num(lo)?, num(hi)?) {
            (None, None) => None,
            (Some(a), None) | (None, Some(a)) => Some([a, a]),
            (Some(a), Some(b)) => Some([a, b]),
        })
    };
    let botanical = text("botanical").ok_or("it has no `botanical` name")?.to_string();
    let guid = match text("guid") {
        None => Guid::default(),
        Some(g) => Guid::parse(g).filter(|g| g.pending().is_none() && !g.is_nil()).ok_or_else(|| format!("`guid` is `{g}`, not a GUID"))?,
    };
    let bloom = match list("bloom") {
        None => None,
        Some(months) => Some(
            months
                .iter()
                .map(|m| m.parse::<u8>().map_err(|_| format!("`bloom` holds `{m}`, not a month 1 to 12")))
                .collect::<Result<Vec<u8>, String>>()?,
        ),
    };
    let zone = match text("hardiness_zone") {
        None => None,
        Some(z) => Some(z.parse::<u8>().map_err(|_| format!("`hardiness_zone` is `{z}`, not a zone 1 to 13"))?),
    };
    let entry = Entry {
        guid,
        botanical,
        synonyms: list("synonyms").unwrap_or_default(),
        family: text("family").map(str::to_string),
        common,
        habit: text("habit").ok_or("it has no `habit`")?.to_string(),
        leaf: text("leaf").map(str::to_string),
        mature_height: range("height_min", "height_max")?.ok_or("it has no height: `height_min` and `height_max`, mm")?,
        mature_spread: range("spread_min", "spread_max")?,
        years_to_mature: num("years_to_mature")?,
        growth_rate: text("growth_rate").map(str::to_string),
        water_need: text("water_need").map(str::to_string),
        water_mm_week: num("water_mm_week")?,
        min_temp_c: num("min_temp_c")?,
        hardiness_zone: zone,
        light: list("light"),
        soil: list("soil"),
        ph: range("ph_min", "ph_max")?,
        foliage_color: text("foliage_color").map(str::to_lowercase),
        flower_color: text("flower_color").map(str::to_lowercase),
        bloom,
        uses: list("uses"),
        native: list("native"),
        native_regions: list("native_regions"),
        invasive: list("invasive"),
        toxic_pets: text("toxic_pets").unwrap_or("unknown").to_string(),
        popularity: num("popularity")?.unwrap_or(0.0),
        sources,
        ids: BTreeMap::new(),
    };
    crate::plants::check_entry(&entry, None)?;
    Ok(entry)
}

/// The fields of a row of CSV text from `at`: the fields, and where the next row starts. Quoted fields may hold commas,
/// line ends and doubled quotes.
fn csv_row(text: &str, mut at: usize) -> (Vec<String>, usize) {
    let bytes = text.as_bytes();
    let (mut fields, mut field, mut quoted) = (Vec::new(), String::new(), false);
    while let Some(&b) = bytes.get(at) {
        let rest = text.get(at..).unwrap_or_default();
        let ch = rest.chars().next().unwrap_or('\0');
        match (quoted, b) {
            (true, b'"') if bytes.get(at + 1) == Some(&b'"') => {
                field.push('"');
                at += 2;
                continue;
            }
            (true, b'"') => quoted = false,
            (false, b'"') if field.is_empty() => quoted = true,
            (false, b',') => fields.push(std::mem::take(&mut field)),
            (false, b'\n') | (false, b'\r') => {
                at += if b == b'\r' && bytes.get(at + 1) == Some(&b'\n') { 2 } else { 1 };
                fields.push(field);
                return (fields, at);
            }
            _ => field.push(ch),
        }
        at += ch.len_utf8().max(1);
    }
    fields.push(field);
    (fields, at)
}

/// A CSV file read: a header row of [`COLUMNS`] and `common_<language>`, then a plant a row.
pub fn read_csv(text: &str) -> Read {
    let mut out = Read::default();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (header, mut at) = csv_row(text, 0);
    let header: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    for h in header.iter().filter(|h| !h.is_empty() && !COLUMNS.contains(&h.as_str()) && !h.starts_with("common_")) {
        out.left_out.push(format!("column `{h}`"));
    }
    let mut line = 1;
    while at < text.len() {
        let from = at;
        let (fields, next) = csv_row(text, at);
        at = next;
        line += 1;
        let lines_in = text.get(from..next).map_or(0, |row| row.trim_end_matches(['\r', '\n']).matches('\n').count());
        if fields.iter().all(|f| f.trim().is_empty()) {
            line += lines_in;
            continue;
        }
        let (mut record, mut common) = (BTreeMap::new(), BTreeMap::new());
        for (h, v) in header.iter().zip(&fields).filter(|(_, v)| !v.trim().is_empty()) {
            match h.strip_prefix("common_") {
                Some(lang) if !lang.is_empty() => {
                    common.insert(lang.to_string(), v.trim().to_string());
                }
                _ if COLUMNS.contains(&h.as_str()) => {
                    record.insert(h.clone(), v.clone());
                }
                _ => {}
            }
        }
        match from_record(&record, common, BTreeMap::new()) {
            Ok(e) => out.entries.push(e),
            Err(why) => out.refused.push((line, why)),
        }
        line += lines_in;
        if out.entries.len() > crate::plants::database::MAX_PLANTS {
            out.refused.push((line, format!("more than {} plants: the rest was not read", crate::plants::database::MAX_PLANTS)));
            break;
        }
    }
    out
}

/// The line of each place in a file, counted on from the last one asked: counted from the file's start for each of its
/// plants, the whole library took minutes to read.
struct Lines<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
}

impl Lines<'_> {
    fn of(&mut self, place: usize) -> usize {
        if place < self.at {
            (self.at, self.line) = (0, 1);
        }
        self.line += self.text.get(self.at..place).unwrap_or_default().iter().filter(|b| **b == b'\n').count();
        self.at = place;
        self.line
    }
}

/// An XML file read: `<plant-database name="…"><plant botanical="…" habit="…" …><common lang="en">…</common>
/// <synonym>…</synonym><source field="…">…</source></plant>…</plant-database>`, a plant's attributes [`COLUMNS`].
pub fn read_xml(text: &str) -> Result<Read, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("it is not XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "plant-database" {
        return Err(format!("its root is <{}>, not <plant-database>", root.tag_name().name()));
    }
    let mut out = Read { name: root.attribute("name").map(str::to_string), ..Read::default() };
    let mut lines = Lines { text: text.as_bytes(), at: 0, line: 1 };
    for node in root.children().filter(roxmltree::Node::is_element) {
        let line = lines.of(node.range().start);
        if node.tag_name().name() != "plant" {
            // What a file says of itself (its sources, its licences) is its own; anything else is left out and said.
            if !matches!(node.tag_name().name(), "sources" | "licence" | "license" | "note") {
                out.left_out.push(format!("<{}> at line {line}", node.tag_name().name()));
            }
            continue;
        }
        let mut record = BTreeMap::new();
        for a in node.attributes() {
            match COLUMNS.contains(&a.name()) {
                true => {
                    record.insert(a.name().to_string(), a.value().to_string());
                }
                false => out.left_out.push(format!("attribute `{}` at line {line}", a.name())),
            }
        }
        let (mut common, mut sources, mut synonyms) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
        for child in node.children().filter(roxmltree::Node::is_element) {
            let said = child.text().unwrap_or_default().trim().to_string();
            match (child.tag_name().name(), child.attribute("lang"), child.attribute("field")) {
                ("common", Some(lang), _) if !said.is_empty() => {
                    common.insert(lang.to_string(), said);
                }
                ("synonym", _, _) if !said.is_empty() => synonyms.push(said),
                ("source", _, Some(field)) if !said.is_empty() => {
                    sources.insert(field.to_string(), said);
                }
                (other, _, _) => out.left_out.push(format!("<{other}> at line {}", lines.of(child.range().start))),
            }
        }
        if !synonyms.is_empty() {
            let had = record.remove("synonyms").unwrap_or_default();
            record.insert("synonyms".into(), std::iter::once(had).chain(synonyms).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(";"));
        }
        match from_record(&record, common, sources) {
            Ok(e) => out.entries.push(e),
            Err(why) => out.refused.push((line, why)),
        }
        if out.entries.len() > crate::plants::database::MAX_PLANTS {
            out.refused.push((line, format!("more than {} plants: the rest was not read", crate::plants::database::MAX_PLANTS)));
            break;
        }
    }
    Ok(out)
}

/// A JSON file read: `{name?, entries: [entry, …]}` or a bare list of entries, each as the library holds one. A key of an
/// entry this version doesn't know is left out and said.
pub fn read_json(text: &str) -> Result<Read, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("it is not JSON: {e}"))?;
    let mut out = Read { name: v.get("name").and_then(Value::as_str).map(str::to_string), ..Read::default() };
    let rows = match &v {
        Value::Array(a) => a.as_slice(),
        Value::Object(o) => match o.get("entries") {
            Some(Value::Array(a)) => {
                out.left_out.extend(
                    o.keys()
                        .filter(|k| !["name", "entries", "version", "licences", "hardiness_zones"].contains(&k.as_str()))
                        .map(|k| format!("`{k}`")),
                );
                a.as_slice()
            }
            _ => return Err("it holds no `entries`, a list of plants".into()),
        },
        _ => return Err("it is neither a list of plants nor {name, entries}".into()),
    };
    let known: Vec<String> = match serde_json::to_value(blank()) {
        Ok(Value::Object(o)) => o.keys().cloned().collect(),
        _ => Vec::new(),
    };
    for (n, row) in rows.iter().enumerate() {
        let Value::Object(o) = row else {
            out.refused.push((n + 1, "it is no plant: {botanical, habit, mature_height, …}".into()));
            continue;
        };
        let mut o = o.clone();
        for k in o.keys().filter(|k| !known.contains(k)).cloned().collect::<Vec<_>>() {
            o.remove(&k);
            out.left_out.push(format!("plant {}: `{k}`", n + 1));
        }
        o.entry("toxic_pets").or_insert(Value::String("unknown".into()));
        o.entry("sources").or_insert(Value::Object(Default::default()));
        match serde_json::from_value::<Entry>(Value::Object(o))
            .map_err(|e| e.to_string())
            .and_then(|e| crate::plants::check_entry(&e, None).map(|()| e))
        {
            Ok(e) => out.entries.push(e),
            Err(why) => out.refused.push((n + 1, why)),
        }
        if out.entries.len() > crate::plants::database::MAX_PLANTS {
            out.refused.push((n + 1, format!("more than {} plants: the rest was not read", crate::plants::database::MAX_PLANTS)));
            break;
        }
    }
    Ok(out)
}

/// An entry with every field, for its keys.
fn blank() -> Entry {
    Entry {
        guid: Guid::from_u128(u128::MAX),
        botanical: String::new(),
        synonyms: Vec::new(),
        family: None,
        common: BTreeMap::new(),
        habit: String::new(),
        leaf: None,
        mature_height: [0.0, 0.0],
        mature_spread: None,
        years_to_mature: None,
        growth_rate: None,
        water_need: None,
        water_mm_week: None,
        min_temp_c: None,
        hardiness_zone: None,
        light: None,
        soil: None,
        ph: None,
        foliage_color: None,
        flower_color: None,
        bloom: None,
        uses: None,
        native: None,
        native_regions: None,
        invasive: None,
        toxic_pets: String::new(),
        popularity: 0.0,
        sources: BTreeMap::new(),
        ids: BTreeMap::new(),
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn csv(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_string() }
}

/// `entries` written as `format`, named `name`. `notes` (a library's version and its sources' licences) go at the head
/// of an XML file as a comment and in a JSON file as its `licences`; a CSV file has no place for them.
pub fn write(format: Format, name: &str, entries: &[&Entry], notes: &BTreeMap<String, String>) -> String {
    match format {
        Format::Json => {
            let mut out = serde_json::json!({"name": name, "entries": entries});
            if !notes.is_empty() {
                out["licences"] = serde_json::json!(notes);
            }
            serde_json::to_string_pretty(&out).unwrap_or_default()
        }
        Format::Csv => {
            let mut langs: Vec<&String> = entries.iter().flat_map(|e| e.common.keys()).collect();
            langs.sort();
            langs.dedup();
            let mut out =
                COLUMNS.iter().map(|c| c.to_string()).chain(langs.iter().map(|l| format!("common_{l}"))).collect::<Vec<_>>().join(",");
            out.push('\n');
            for e in entries {
                let (r, common) = record(e);
                let row = COLUMNS.iter().map(|c| csv(r.get(c).map_or("", String::as_str)));
                let names = langs.iter().map(|l| csv(common.get(*l).map_or("", String::as_str)));
                out.push_str(&row.chain(names).collect::<Vec<_>>().join(","));
                out.push('\n');
            }
            out
        }
        Format::Xml => {
            let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
            if !notes.is_empty() {
                out.push_str("<!--\n");
                for (k, v) in notes {
                    out.push_str(&format!("  {k}: {}\n", v.replace("--", "- -")));
                }
                out.push_str("-->\n");
            }
            out.push_str(&format!("<plant-database name=\"{}\">\n", xml(name)));
            for e in entries {
                let (r, common) = record(e);
                out.push_str("  <plant");
                for c in COLUMNS.iter().filter(|c| **c != "synonyms") {
                    if let Some(v) = r.get(c) {
                        out.push_str(&format!(" {c}=\"{}\"", xml(v)));
                    }
                }
                out.push_str(">\n");
                for s in &e.synonyms {
                    out.push_str(&format!("    <synonym>{}</synonym>\n", xml(s)));
                }
                for (lang, n) in common {
                    out.push_str(&format!("    <common lang=\"{}\">{}</common>\n", xml(lang), xml(n)));
                }
                for (field, s) in &e.sources {
                    out.push_str(&format!("    <source field=\"{}\">{}</source>\n", xml(field), xml(s)));
                }
                out.push_str("  </plant>\n");
            }
            out.push_str("</plant-database>\n");
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_in_a_plant_file_is_on_its_line() {
        let mut lines = Lines { text: b"a\nb\n\nc", at: 0, line: 1 };
        // On, and back again.
        assert_eq!([0, 2, 5, 5, 2, 0].map(|at| lines.of(at)), [1, 2, 4, 4, 2, 1]);
        // Past the end: the last line known, and no crash.
        assert_eq!(lines.of(99), 1);
    }
}
