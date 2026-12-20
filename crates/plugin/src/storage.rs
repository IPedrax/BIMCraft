//! A plugin's own storage: the strings it keeps between calls and restarts, and the stable id of this installation.
//!
//! It is not a permission and it is not shown to the user key by key: every ABI 5 plugin has one, in `<plugins>/.data/<id>/`,
//! beside the plugin folders and skipped by the folder's own reading. A quota holds it (64 KiB and 256 keys, a value up to
//! 8 KiB), a write is atomic (a temporary file beside it, then a rename), and a file that doesn't parse is read as an empty
//! storage with one line in the log rather than failing the plugin. Nothing else is reachable: not the project, not the
//! model, not `state.json`, not another plugin's folder.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value, json};

use crate::Log;

/// The storage file's name in the plugin's data folder.
pub const STORAGE: &str = "storage.json";
/// The file the installation's id is kept in.
pub const INSTANCE: &str = "instance";
/// The key the host writes the plugin's sandbox failures to, reserved for the host. A plugin may read and clear it.
pub const ERRORS_KEY: &str = "host.errors";
/// The most failure records kept under [`ERRORS_KEY`].
pub const MAX_ERRORS: usize = 32;
/// The longest a failure record's `function` may be, characters.
const MAX_ERROR_FUNCTION: usize = 64;
/// The longest a failure record's `message` may be, characters.
const MAX_ERROR_MESSAGE: usize = 200;
/// The most the whole storage may be, bytes of its JSON.
pub const MAX_BYTES: usize = 64 << 10;
/// The most keys it may hold.
pub const MAX_KEYS: usize = 256;
/// The most one value may be, bytes of UTF-8.
pub const MAX_VALUE: usize = 8 << 10;
/// The longest a key may be, characters.
pub const MAX_KEY: usize = 64;

/// Why a storage call failed: the code the guest sees and a short English line, never a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    fn new(code: &'static str, message: impl Into<String>) -> Failure {
        Failure { code, message: message.into() }
    }

    /// The file couldn't be read, written or made: a read-only disk, or no folder at all.
    fn unavailable(what: &str) -> Failure {
        Failure::new("storage_unavailable", format!("the plugin's data folder can't be {what}"))
    }
}

/// One plugin's data folder: its storage and its instance id. Made per call, cheap, and holding no state between them.
pub struct Store {
    dir: PathBuf,
    plugin: String,
    log: std::sync::Arc<Log>,
}

impl Store {
    pub fn new(dir: PathBuf, plugin: String, log: std::sync::Arc<Log>) -> Store {
        Store { dir, plugin, log }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The size of the plugin's data folder, bytes: what Manage > Plugins shows.
    pub fn size(&self) -> u64 {
        let mut total = 0;
        for name in [STORAGE, INSTANCE] {
            if let Ok(meta) = std::fs::metadata(self.dir.join(name)) {
                total += meta.len();
            }
        }
        total
    }

    /// Whether `key` is one a plugin may use: `[a-z0-9._-]`, 1 to 64 characters.
    pub fn check_key(key: &str) -> Result<(), Failure> {
        if key.is_empty() || key.chars().count() > MAX_KEY {
            return Err(Failure::new("storage_key", format!("a key is 1 to {MAX_KEY} characters")));
        }
        if !key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')) {
            return Err(Failure::new("storage_key", "a key is lower-case letters, digits, `.`, `_` and `-`"));
        }
        Ok(())
    }

    /// The value `key` holds, or none.
    pub fn get(&self, key: &str) -> Result<Option<String>, Failure> {
        Self::check_key(key)?;
        let map = self.read();
        Ok(map.get(key).cloned())
    }

    /// Puts `value` under `key`, keeping the whole storage within its quota. The file is replaced whole or not at all.
    pub fn set(&self, key: &str, value: &str) -> Result<(), Failure> {
        Self::check_key(key)?;
        if value.len() > MAX_VALUE {
            return Err(Failure::new("storage_value", format!("a value is up to {MAX_VALUE} bytes")));
        }
        let mut map = self.read();
        if !map.contains_key(key) && map.len() >= MAX_KEYS {
            return Err(Failure::new("storage_full", format!("the plugin's storage holds {MAX_KEYS} keys, and it has them")));
        }
        map.insert(key.to_string(), value.to_string());
        self.write(&map)
    }

    /// Takes `key` out; a key that wasn't there is not an error.
    pub fn remove(&self, key: &str) -> Result<(), Failure> {
        Self::check_key(key)?;
        let mut map = self.read();
        if map.remove(key).is_some() {
            self.write(&map)?;
        }
        Ok(())
    }

    /// Adds one safe host failure record under [`ERRORS_KEY`], keeping the other keys and the storage's quota. Oldest
    /// records are dropped when the list passes [`MAX_ERRORS`] or the value passes [`MAX_VALUE`], counting them in
    /// `dropped`. Returns the written value's size in bytes.
    pub(crate) fn record_failure(&self, at: i64, function: &str, kind: &str, message: &str) -> Result<usize, Failure> {
        let mut map = self.read();
        if !map.contains_key(ERRORS_KEY) && map.len() >= MAX_KEYS {
            return Err(Failure::new("storage_full", format!("the plugin's storage holds {MAX_KEYS} keys, and it has them")));
        }
        let (mut dropped, mut items) = parse_errors(map.get(ERRORS_KEY).map(String::as_str));
        items.push(json!({
            "id": new_failure_id(&items),
            "at": at,
            "function": clip(function, MAX_ERROR_FUNCTION),
            "kind": kind,
            "message": clip(message, MAX_ERROR_MESSAGE),
        }));
        let mut text = serialize_errors(dropped, &items);
        while items.len() > MAX_ERRORS || (text.len() > MAX_VALUE && !items.is_empty()) {
            items.remove(0);
            dropped = dropped.saturating_add(1);
            text = serialize_errors(dropped, &items);
        }
        if text.len() > MAX_VALUE {
            return Err(Failure::new("storage_value", format!("a value is up to {MAX_VALUE} bytes")));
        }
        let size = text.len();
        map.insert(ERRORS_KEY.to_string(), text);
        self.write(&map)?;
        Ok(size)
    }

    /// The installation's id: 32 lower-case hex characters, made on the first call and kept in the data folder. A folder
    /// that can't be written falls back to one id for this session, with a line in the log, so a plugin still has an id.
    pub fn instance_id(&self, fallback: &Mutex<Option<String>>) -> String {
        let path = self.dir.join(INSTANCE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            let id = text.trim();
            if is_instance_id(id) {
                return id.to_string();
            }
        }
        let id = new_instance_id();
        if self.ensure_dir().is_ok() && write_atomic(&path, id.as_bytes()).is_ok() {
            return id;
        }
        self.log.note(
            &self.plugin,
            crate::Level::Warning,
            "the installation's id can't be kept on disk: this session's id is not kept after a restart",
        );
        fallback_instance(fallback)
    }

    fn storage_path(&self) -> PathBuf {
        self.dir.join(STORAGE)
    }

    fn ensure_dir(&self) -> Result<(), Failure> {
        std::fs::create_dir_all(&self.dir).map_err(|_| Failure::unavailable("made"))
    }

    /// The storage as it is on disk. A missing file is empty; a file that doesn't parse is empty with one line in the log.
    fn read(&self) -> BTreeMap<String, String> {
        let path = self.storage_path();
        let Ok(text) = std::fs::read_to_string(&path) else { return BTreeMap::new() };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(object)) => object.into_iter().filter_map(|(key, value)| Some((key, value.as_str()?.to_string()))).collect(),
            _ => {
                self.log.note(&self.plugin, crate::Level::Warning, "the plugin's storage isn't a JSON object: it starts empty");
                BTreeMap::new()
            }
        }
    }

    /// Writes the whole storage: checked against the quota, then replaced atomically.
    fn write(&self, map: &BTreeMap<String, String>) -> Result<(), Failure> {
        let object: Map<String, Value> = map.iter().map(|(key, value)| (key.clone(), Value::String(value.clone()))).collect();
        let text = serde_json::to_string(&Value::Object(object)).map_err(|_| Failure::new("storage_value", "the storage isn't JSON"))?;
        if text.len() > MAX_BYTES {
            return Err(Failure::new("storage_full", format!("the plugin's storage is up to {MAX_BYTES} bytes")));
        }
        self.ensure_dir()?;
        write_atomic(&self.storage_path(), text.as_bytes()).map_err(|_| Failure::unavailable("written"))
    }
}

/// One id for this session, when there is no folder to keep it in: the same for every call until the app ends.
pub fn fallback_instance(slot: &Mutex<Option<String>>) -> String {
    let mut slot = slot.lock().unwrap_or_else(|p| p.into_inner());
    slot.get_or_insert_with(new_instance_id).clone()
}

/// Parses the `host.errors` value: `dropped` and the list of records. A value that isn't that shape starts empty.
fn parse_errors(text: Option<&str>) -> (u64, Vec<Value>) {
    let Some(text) = text else { return (0, Vec::new()) };
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else { return (0, Vec::new()) };
    let dropped = object.get("dropped").and_then(Value::as_u64).unwrap_or(0);
    let items = object.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    (dropped, items)
}

fn serialize_errors(dropped: u64, items: &[Value]) -> String {
    serde_json::to_string(&json!({"dropped": dropped, "items": items})).unwrap_or_else(|_| r#"{"dropped":0,"items":[]}"#.to_string())
}

/// Truncates `text` to `max` characters.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { text.chars().take(max).collect() }
}

/// A failure id unique within the plugin: `hf_` and 16 hex characters. It retries on the unlikely clash with an item
/// still in the list, and falls back to a monotonic counter if the system's random source fails.
fn new_failure_id(items: &[Value]) -> String {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    for attempt in 0..16u64 {
        let mut bytes = [0u8; 8];
        let random = SystemRandom::new();
        if random.fill(&mut bytes).is_err() {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
            bytes = (nanos ^ seq.wrapping_add(attempt).wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes();
        }
        let id = format!("hf_{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
        if !items.iter().any(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str())) {
            return id;
        }
    }
    format!("hf_{seq:016x}")
}

/// Whether `id` is what [`Store::instance_id`] makes: 32 lower-case hex characters.
pub fn is_instance_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A new id: 128 bits from the system's random source, in lower-case hex.
fn new_instance_id() -> String {
    let mut bytes = [0u8; 16];
    let random = SystemRandom::new();
    if random.fill(&mut bytes).is_err() {
        // A system without a random source is no place for a secret; the id is not one, and a fixed value would still
        // tell two installations apart. Falling back keeps the plugin working.
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = (std::process::id() as usize >> (i % 8)) as u8 ^ (i as u8).wrapping_mul(31);
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes `bytes` to `path` whole or not at all: a temporary file beside it, flushed, then renamed over it.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        let _ = file.sync_all();
        drop(file);
        std::fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Store, crate::testing::Scratch) {
        let scratch = crate::testing::Scratch::new(name);
        let log = std::sync::Arc::new(Log::new());
        (Store::new(scratch.0.clone(), "sample".into(), log), scratch)
    }

    #[test]
    fn a_value_is_kept_between_calls_and_goes_when_it_is_removed() {
        let (store, _scratch) = store("storage");
        assert_eq!(store.get("runs").unwrap(), None);
        store.set("runs", "3").unwrap();
        assert_eq!(store.get("runs").unwrap().as_deref(), Some("3"));
        // A store made again, as a later call makes one, reads what the first wrote.
        let again = Store::new(store.dir().to_path_buf(), "sample".into(), std::sync::Arc::new(Log::new()));
        assert_eq!(again.get("runs").unwrap().as_deref(), Some("3"));
        again.remove("runs").unwrap();
        assert_eq!(again.get("runs").unwrap(), None);
        again.remove("runs").unwrap();
    }

    #[test]
    fn a_key_and_a_value_are_held_to_their_format_and_the_quota() {
        let (store, _scratch) = store("storage-quota");
        assert_eq!(store.get("Runs").unwrap_err().code, "storage_key");
        assert_eq!(store.set("a b", "x").unwrap_err().code, "storage_key");
        assert_eq!(store.set("k", &"é".repeat(MAX_VALUE / 2 + 1)).unwrap_err().code, "storage_value");
        // The quota by keys: small values, up to 256 keys.
        for i in 0..MAX_KEYS {
            store.set(&format!("k{i}"), "v").unwrap();
        }
        assert_eq!(store.set("one-more", "v").unwrap_err().code, "storage_full");
        // A key that is there may be written again though the count is full.
        store.set("k0", "small").unwrap();
        // The quota by bytes: 8 KiB values fill the 64 KiB before 256 keys do.
        let (big, _big_scratch) = super::tests::store("storage-quota-bytes");
        let value = "x".repeat(MAX_VALUE);
        let mut written = 0;
        loop {
            match big.set(&format!("big-{written}"), &value) {
                Ok(()) => written += 1,
                Err(failure) => {
                    assert_eq!(failure.code, "storage_full");
                    break;
                }
            }
            assert!(written < MAX_KEYS, "the byte quota is reached first");
        }
        assert!(written >= 7, "at least seven values of 8 KiB fit: {written}");
    }

    #[test]
    fn a_file_that_does_not_parse_is_an_empty_storage_not_a_failure() {
        let (store, _scratch) = store("storage-broken");
        std::fs::create_dir_all(store.dir()).unwrap();
        std::fs::write(store.dir().join(STORAGE), b"{not json").unwrap();
        assert_eq!(store.get("runs").unwrap(), None);
        store.set("runs", "1").unwrap();
        assert_eq!(store.get("runs").unwrap().as_deref(), Some("1"));
    }

    #[test]
    fn an_instance_id_is_hex_kept_on_disk_and_the_same_next_time() {
        let (store, _scratch) = store("storage-instance");
        let fallback = Mutex::new(None);
        let id = store.instance_id(&fallback);
        assert!(is_instance_id(&id), "{id}");
        let again = Store::new(store.dir().to_path_buf(), "sample".into(), std::sync::Arc::new(Log::new()));
        assert_eq!(again.instance_id(&Mutex::new(None)), id);
    }

    #[test]
    fn a_read_only_folder_gives_one_id_for_the_session() {
        let scratch = crate::testing::Scratch::new("storage-readonly");
        let dir = scratch.0.join("data");
        // A file where the folder would be: it can't be made, so nothing can be kept.
        std::fs::write(&dir, b"x").unwrap();
        let store = Store::new(dir, "sample".into(), std::sync::Arc::new(Log::new()));
        let fallback = Mutex::new(None);
        let first = store.instance_id(&fallback);
        let second = store.instance_id(&fallback);
        assert!(is_instance_id(&first));
        assert_eq!(first, second, "one id for the session");
    }

    #[test]
    fn failure_records_are_kept_under_host_errors_beside_other_keys_and_capped() {
        let (errors, _scratch) = store("storage-errors");
        errors.set("mine", "kept").unwrap();
        errors.record_failure(1_766_160_131, "run_script", "fuel", "all fuel consumed").unwrap();
        let text = errors.get(ERRORS_KEY).unwrap().unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["dropped"], json!(0));
        let first_id = value["items"][0]["id"].as_str().unwrap().to_string();
        assert!(first_id.starts_with("hf_") && first_id.len() == 19, "{first_id}");
        assert_eq!(value["items"][0]["at"], json!(1_766_160_131i64));
        assert_eq!(value["items"][0]["function"], json!("run_script"));
        assert_eq!(value["items"][0]["kind"], json!("fuel"));
        assert_eq!(value["items"][0]["message"], json!("all fuel consumed"));
        assert_eq!(errors.get("mine").unwrap().as_deref(), Some("kept"));
        for _ in 0..32 {
            errors.record_failure(1_766_160_132, "run_script", "trap", "wasm trap").unwrap();
        }
        let text = errors.get(ERRORS_KEY).unwrap().unwrap();
        assert!(text.len() <= MAX_VALUE, "{} bytes", text.len());
        let value: Value = serde_json::from_str(&text).unwrap();
        let items = value["items"].as_array().unwrap();
        assert_eq!(items.len(), MAX_ERRORS);
        assert_eq!(value["dropped"], json!(1));
        assert!(items.iter().all(|item| item["id"] != json!(first_id)), "the oldest record was evicted");
        assert_eq!(errors.get("mine").unwrap().as_deref(), Some("kept"));
        // A long message fills the 8 KiB value before 32 records do, and the oldest still go.
        let (long, _long_scratch) = store("storage-errors-bytes");
        let long_message = "x".repeat(200);
        for _ in 0..MAX_ERRORS {
            long.record_failure(1, "run", "host", &long_message).unwrap();
        }
        let text = long.get(ERRORS_KEY).unwrap().unwrap();
        assert!(text.len() <= MAX_VALUE, "{} bytes", text.len());
        let value: Value = serde_json::from_str(&text).unwrap();
        assert!(value["items"].as_array().unwrap().len() < MAX_ERRORS);
        assert!(value["dropped"].as_u64().unwrap() > 0);
        // A full storage refuses the failure key without touching the rest.
        let (full, _full_scratch) = store("storage-errors-full");
        for i in 0..MAX_KEYS {
            full.set(&format!("k{i}"), "v").unwrap();
        }
        assert_eq!(full.record_failure(1, "run", "trap", "wasm trap").unwrap_err().code, "storage_full");
        assert_eq!(full.get(ERRORS_KEY).unwrap(), None);
    }

    #[test]
    fn a_read_only_folder_refuses_failure_records_without_panicking() {
        let scratch = crate::testing::Scratch::new("storage-errors-readonly");
        let dir = scratch.0.join("data");
        std::fs::write(&dir, b"x").unwrap();
        let store = Store::new(dir, "sample".into(), std::sync::Arc::new(Log::new()));
        assert_eq!(store.record_failure(1, "run", "trap", "wasm trap").unwrap_err().code, "storage_unavailable");
    }
}
