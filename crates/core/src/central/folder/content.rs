//! Immutable content files for heavy entries of a central folder's deltas.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Share, hash};
use crate::cowork::{Delta, HEAVY};
use crate::memory::{self, Budget};
use crate::model::Model;

pub(super) const ITEM_LIMIT: u64 = 256 << 20;
const DELTA_LIMIT: u64 = 1 << 30;
const EXTENSION_LIMIT: usize = 16;

/// A content-addressed file name: the lowercase SHA-256 digest and a normalized extension.
pub fn content_name(bytes: &[u8], extension: &str) -> Result<String, String> {
    content_name_for_digest(&hash(bytes), extension)
}

pub(super) fn content_name_for_digest(digest: &str, extension: &str) -> Result<String, String> {
    if !(1..=EXTENSION_LIMIT).contains(&extension.len()) || !extension.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("a content extension must have 1 to {EXTENSION_LIMIT} ASCII letters or digits"));
    }
    Ok(format!("{digest}.{}", extension.to_ascii_lowercase()))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    content: String,
    size: u64,
}

type Links = BTreeMap<String, Option<String>>;
type Entries = Map<String, Value>;

fn validate(delta: &Delta) -> Result<(), String> {
    match delta {
        Delta::Elements { .. } => Ok(()),
        Delta::Whole { .. } => Err("a central delta cannot replace the project".into()),
        Delta::Settings { settings, entries, dropped, .. } => {
            if settings.contains_key("uid") || settings.contains_key("format") {
                return Err("a central delta cannot replace the project or change its format".into());
            }
            if settings.keys().any(|k| HEAVY.contains(&k.as_str()))
                || entries.keys().chain(dropped.keys()).any(|k| !HEAVY.contains(&k.as_str()))
                || entries.values().any(|entries| !entries.is_object())
            {
                return Err("invalid heavy setting keys or entries in a central delta".into());
            }
            Ok(())
        }
    }
}

pub(super) fn has_references(delta: &Delta) -> bool {
    matches!(delta, Delta::Settings { entries, links, .. } if !entries.is_empty() || links.values().any(Option::is_some))
}

pub(super) fn apply(share: &impl Share, model: &Model, delta: &Delta) -> Result<Model, String> {
    if has_references(delta) {
        let mut delta = delta.clone();
        load(share, &mut delta)?;
        crate::cowork::apply(model, &delta)
    } else {
        validate(delta)?;
        crate::cowork::apply(model, delta)
    }
}

/// Store and verify every content file before the caller publishes the reference delta.
pub(super) fn store(share: &impl Share, writer: &str, delta: &mut Delta) -> Result<(), String> {
    validate(delta)?;
    let Delta::Settings { entries, links, .. } = delta else { return Ok(()) };
    let mut limits = Limits { item: ITEM_LIMIT, remaining: DELTA_LIMIT };
    let mut stored = BTreeSet::new();

    let stored_entries = map_entries(entries, |value| {
        let mut bytes = LimitedJson { bytes: Vec::new(), limit: limits.maximum() };
        serde_json::to_writer(&mut bytes, value).map_err(|e| format!("cannot encode central content: {e}"))?;
        serde_json::to_value(save(share, writer, &bytes.bytes, &mut limits, &mut stored)?).map_err(|e| e.to_string())
    })?;
    let stored_links = map_links(links, |text| Ok(save(share, writer, text.as_bytes(), &mut limits, &mut stored)?.content))?;
    (*entries, *links) = (stored_entries, stored_links);
    Ok(())
}

/// Take in an on-disk delta. An error leaves its references intact so the caller can retry.
fn load(share: &impl Share, delta: &mut Delta) -> Result<(), String> {
    load_with_limits(share, delta, Limits { item: ITEM_LIMIT, remaining: DELTA_LIMIT })
}

fn load_with_limits(share: &impl Share, delta: &mut Delta, mut limits: Limits) -> Result<(), String> {
    validate(delta)?;
    let Delta::Settings { entries, links, .. } = delta else { return Ok(()) };
    let budget = Budget::start(0, memory::PROJECT)?.unwrap_or_else(Budget::none);
    let mut fetch = |content: &str, size: Option<u64>| {
        let limit = budget.left().map_or(limits.maximum(), |left| limits.maximum().min(left / 2));
        if size.is_some_and(|size| size == 0 || size > limit) {
            return Err("central content exceeds the per-file, total or available memory limit".into());
        }
        let bytes = verified(share, content, size.unwrap_or(limit), size)?;
        limits.charge(bytes.len() as u64)?;
        budget.check()?;
        String::from_utf8(bytes).map_err(|e| format!("central content is not UTF-8: {e}"))
    };
    let loaded_entries = map_entries(entries, |value| {
        let reference = Reference::deserialize(value).map_err(|e| format!("invalid central content reference: {e}"))?;
        let text = fetch(&reference.content, Some(reference.size))?;
        memory::json(&text, &budget).map_err(|e| format!("invalid central content JSON: {e}"))
    })?;
    let loaded_links = map_links(links, |name| {
        let text = fetch(name, None)?;
        let raw: &serde_json::value::RawValue = serde_json::from_str(&text).map_err(|e| format!("invalid central link JSON: {e}"))?;
        if !raw.get().starts_with('{') {
            return Err("a linked model's central content must be a JSON object".into());
        }
        // The linked model is decoded with its full model budget by `cowork::apply`.
        Ok(text)
    })?;
    budget.check()?;
    (*entries, *links) = (loaded_entries, loaded_links);
    Ok(())
}

fn map_entries(entries: &Entries, mut map: impl FnMut(&Value) -> Result<Value, String>) -> Result<Entries, String> {
    entries
        .iter()
        .map(|(setting, entries)| {
            let entries = entries.as_object().ok_or("a central heavy setting must hold an object of entries")?;
            let entries = entries.iter().map(|(name, value)| Ok((name.clone(), map(value)?))).collect::<Result<Entries, String>>()?;
            Ok((setting.clone(), Value::Object(entries)))
        })
        .collect()
}

fn map_links(links: &Links, mut map: impl FnMut(&str) -> Result<String, String>) -> Result<Links, String> {
    links.iter().map(|(key, value)| Ok((key.clone(), value.as_deref().map(&mut map).transpose()?))).collect()
}

/// Project files contain only paths. Keep each loaded link beside the other
/// immutable objects so a checkpoint reopens without reading a moving external file.
pub(super) fn save_links(share: &impl Share, writer: &str, model: &crate::model::Model) -> Result<BTreeMap<String, String>, String> {
    let mut limits = Limits { item: ITEM_LIMIT, remaining: DELTA_LIMIT };
    let mut stored = BTreeSet::new();
    model
        .loaded
        .iter()
        .map(|(path, other)| {
            let bytes = other.to_json_with_derived()?;
            Ok((path.clone(), save(share, writer, bytes.as_bytes(), &mut limits, &mut stored)?.content))
        })
        .collect()
}

pub(super) fn load_links(share: &impl Share, links: BTreeMap<String, String>, model: &mut crate::model::Model) -> Result<(), String> {
    let mut limits = Limits { item: ITEM_LIMIT, remaining: DELTA_LIMIT };
    for (path, name) in links {
        let bytes = verified(share, &name, limits.maximum(), None)?;
        limits.charge(bytes.len() as u64)?;
        model.loaded.insert(path, std::sync::Arc::new(super::snapshot::decode(&bytes)?));
    }
    Ok(())
}

fn save(share: &impl Share, writer: &str, bytes: &[u8], limits: &mut Limits, stored: &mut BTreeSet<String>) -> Result<Reference, String> {
    let size = bytes.len() as u64;
    limits.charge(size)?;
    let content = format!("files/{}", content_name(bytes, "json")?);
    if stored.insert(content.clone()) {
        publish(share, writer, &content, bytes)?;
    }
    Ok(Reference { content, size })
}

pub(super) fn publish(share: &impl Share, writer: &str, content: &str, bytes: &[u8]) -> Result<(), String> {
    let result = share.publish(writer, content, bytes);
    let size = bytes.len() as u64;
    // Check both newly published content and a winner already at the name. A lost reply is harmless if the bytes verify.
    match verified(share, content, size, Some(size)) {
        Ok(found) if found.as_slice() == bytes => match result {
            Ok(_) => Ok(()),
            // The log entry must not outlive the content it names in a power cut.
            Err(_) => share.make_durable(content),
        },
        Ok(_) => Err(format!("central content {content} has different bytes at the same address")),
        Err(why) => match result {
            Ok(_) => Err(why),
            Err(error) => Err(format!("cannot publish central content: {error}; {why}")),
        },
    }
}

pub(super) fn verified(share: &impl Share, content: &str, limit: u64, size: Option<u64>) -> Result<Vec<u8>, String> {
    let digest = content
        .strip_prefix("files/")
        .and_then(|name| name.strip_suffix(".json"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .ok_or("invalid address for central content")?;
    for attempt in 0..9 {
        if let Some(bytes) = share.read(content, limit)? {
            let actual = bytes.len() as u64;
            if actual == 0 || actual > limit || size.is_some_and(|n| n != actual) {
                return Err(format!("central content {content} has the wrong size"));
            }
            if hash(&bytes) != digest {
                return Err(format!("central content {content} failed its SHA-256 check"));
            }
            return Ok(bytes);
        }
        share.look_again(content);
        if !cfg!(test) && attempt < 8 {
            std::thread::sleep(std::time::Duration::from_millis(1 << attempt));
        }
    }
    Err(format!("central content {content} is missing or not yet visible"))
}

struct Limits {
    item: u64,
    remaining: u64,
}

impl Limits {
    fn maximum(&self) -> u64 {
        self.item.min(self.remaining)
    }

    fn charge(&mut self, size: u64) -> Result<(), String> {
        if size == 0 || size > self.maximum() {
            return Err("central content exceeds the per-file or total byte limit".into());
        }
        self.remaining -= size;
        Ok(())
    }
}

struct LimitedJson {
    bytes: Vec<u8>,
    limit: u64,
}

impl Write for LimitedJson {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if (self.bytes.len() as u64).saturating_add(bytes.len() as u64) > self.limit {
            return Err(io::Error::other("central content exceeds the per-file byte limit"));
        }
        self.bytes.try_reserve(bytes.len()).map_err(|e| io::Error::other(e.to_string()))?;
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::central::folder::{Folder, Kind, LocalShare, claim::inside, snapshot};
    use crate::central::{Batch, Replica};
    use crate::engine::Session;
    use serde_json::json;
    use std::fs;

    fn share() -> (tempfile::TempDir, LocalShare) {
        let root = tempfile::tempdir().unwrap();
        for dir in ["files", "tmp"] {
            fs::create_dir(root.path().join(dir)).unwrap();
        }
        let share = LocalShare::new(root.path());
        (root, share)
    }

    fn delta(entries: Value, links: Value) -> Delta {
        serde_json::from_value(json!({
            "kind": "settings", "next_id": 100001, "put": [], "gone": [], "settings": {}, "entries": entries, "links": links,
        }))
        .unwrap()
    }

    #[test]
    fn names_normalize_extensions_and_refuse_separators() {
        assert_eq!(content_name(b"abc", "PnG").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad.png");
        for bad in ["", ".json", "../json", "x\\json", "json\n", "01234567890123456"] {
            assert!(content_name(b"abc", bad).is_err());
        }
    }

    #[test]
    fn heavy_settings_and_links_round_trip_and_deduplicate() {
        let (root, share) = share();
        let item = json!({"data": [1, 2, 3]});
        let original = delta(
            json!({"images":{"i":item},"pdfs":{"p":item},"clouds":{"c":item},"cads":{"d":item},"families":{"f":item}}),
            json!({"missing-link.bimc":null,"linked.bimc":"{\"name\":\"A linked model\"}"}),
        );
        let mut packed = original.clone();
        store(&share, "first", &mut packed).unwrap();
        let mut other = original.clone();
        store(&share, "second", &mut other).unwrap();
        assert_eq!(packed, other);
        assert_eq!(fs::read_dir(root.path().join("files")).unwrap().count(), 2);
        if let Delta::Settings { entries, links, .. } = &packed {
            assert!(entries["images"]["i"]["content"].as_str().unwrap().starts_with("files/"));
            assert!(links["linked.bimc"].as_deref().unwrap().starts_with("files/"));
            assert_eq!(links["missing-link.bimc"], None);
        } else {
            panic!("expected a settings delta");
        }
        load(&share, &mut packed).unwrap();
        assert_eq!(packed, original);
    }

    #[test]
    fn linked_checkpoint_content_preserves_shared_nested_ids() {
        let (_root, share) = share();
        let mut project = Model::new("Main");
        let linked = snapshot::project_with_shared_nested();
        project.loaded.insert("linked.bimc".into(), linked.clone());
        let links = save_links(&share, "first", &project).unwrap();
        let mut recovered = Model::new("Recovered");
        load_links(&share, links, &mut recovered).unwrap();
        assert_eq!(recovered.loaded["linked.bimc"], linked);
    }

    #[test]
    fn linked_shared_nested_ids_survive_whole_and_incremental_transfers() {
        let (_root, share) = share();
        let before = Model::new("Main");
        let mut after = before.clone();
        let linked = snapshot::project_with_shared_nested();
        after.loaded.insert("linked.bimc".into(), linked.clone());

        let whole = crate::cowork::whole(&after).unwrap();
        let recovered = crate::cowork::apply(&before, &whole).unwrap();
        assert_eq!(recovered.loaded["linked.bimc"], linked);

        let mut delta = crate::cowork::delta(&before, &after).unwrap();
        assert!(has_references(&delta));
        store(&share, "first", &mut delta).unwrap();
        let recovered = apply(&share, &before, &delta).unwrap();
        assert_eq!(recovered.loaded["linked.bimc"], linked);
    }

    #[test]
    fn missing_corrupt_and_malformed_references_leave_the_delta_unchanged() {
        let (root, share) = share();
        let mut packed = delta(json!({"images":{"i":{"bytes":"one"}}}), json!({}));
        store(&share, "first", &mut packed).unwrap();
        let expected = packed.clone();
        let Delta::Settings { entries, .. } = &packed else { panic!("expected a settings delta") };
        let content = entries["images"]["i"]["content"].as_str().unwrap().to_owned();
        let size = entries["images"]["i"]["size"].as_u64().unwrap() as usize;
        let path = inside(&root.path().join(&content));
        fs::remove_file(&path).unwrap();
        assert!(load(&share, &mut packed).unwrap_err().contains("missing"));
        assert_eq!(packed, expected);

        fs::write(&path, vec![b'x'; size]).unwrap();
        assert!(load(&share, &mut packed).unwrap_err().contains("SHA-256"));
        assert_eq!(packed, expected);
        let mut fresh = delta(json!({"images":{"i":{"bytes":"one"}}}), json!({}));
        let original = fresh.clone();
        assert!(store(&share, "second", &mut fresh).unwrap_err().contains("SHA-256"));
        assert_eq!(fresh, original);

        for mut bad in [
            delta(json!({"types":{"i":{}}}), json!({})),
            delta(json!({"images":{"i":{"content":content,"size":size,"unexpected":true}}}), json!({})),
            delta(json!({}), json!({"escape":"files/../outside.json"})),
            Delta::Whole { model: "{}".into(), links: BTreeMap::new() },
        ] {
            assert!(load(&share, &mut bad).is_err());
        }
    }

    #[test]
    fn limits_apply_to_each_file_and_the_combined_hydrated_delta() {
        let (_root, share) = share();
        let mut packed = delta(json!({"images":{"a":"hello","b":"hello"}}), json!({}));
        store(&share, "first", &mut packed).unwrap();
        let before = packed.clone();
        assert!(load_with_limits(&share, &mut packed, Limits { item: 6, remaining: 100 }).is_err());
        assert!(load_with_limits(&share, &mut packed, Limits { item: 100, remaining: 13 }).is_err());
        assert_eq!(packed, before);
        load_with_limits(&share, &mut packed, Limits { item: 7, remaining: 14 }).unwrap();
    }

    #[test]
    fn folder_history_keeps_references_and_loads_content_only_for_replay() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut reader = Folder::open_at(root.path()).unwrap();
        let original = reader.central().head();
        let mut replica = Replica::join(reader.central(), "reader");
        let mut linked = Session::new();
        linked.execute("wall", &json!({"points":[[0,0],[2400,0]]})).unwrap();
        let name = "links/frame.bimc";
        fs::write(root.path().join(name), snapshot::encode(&linked.model).unwrap()).unwrap();
        writer.submit("writer", 0, Batch::Commands(vec![("link".into(), json!({"path":name}))])).unwrap().unwrap();
        fs::remove_file(root.path().join(name)).unwrap();

        let changes = replica.pull_from(&mut reader).unwrap();
        assert_eq!(changes[0].version, 1);
        assert_eq!(replica.model(), writer.central().head().as_ref());
        assert_eq!(replica.model().loaded[name], linked.model);
        assert_eq!(reader.referenced_deltas, writer.referenced_deltas);
        assert!(reader.central().history()[0].delta.is_none());
        assert!(writer.central().history()[0].delta.is_none());
        let Delta::Settings { links, .. } = reader.referenced_deltas[&1].as_ref() else { panic!("expected a settings delta") };
        let content = inside(&root.path().join(links[name].as_ref().unwrap()));
        let bytes = fs::read(&content).unwrap();
        fs::write(&content, vec![b'x'; bytes.len()]).unwrap();

        // A reader at a checkpoint can recover metadata from older log records even while content is unavailable.
        reader.central.log.clear();
        reader.central.floor = 1;
        reader.referenced_deltas.clear();
        assert_eq!(reader.changes(0, Some(Kind::Commit)).unwrap(), changes);
        assert!(reader.catch_up(&original, 0).unwrap_err().contains("SHA-256"));
        fs::write(content, bytes).unwrap();
        assert_eq!(reader.catch_up(&original, 0).unwrap().as_ref(), Some(writer.central().head().as_ref()));

        writer.central.limits.full = 1;
        writer.submit("writer", 1, Batch::Commands(vec![("wall".into(), json!({"points":[[0,0],[2400,0]]}))])).unwrap().unwrap();
        assert!(writer.referenced_deltas.is_empty());
        assert!(writer.catch_up(&original, 0).unwrap().is_none());
    }
}
