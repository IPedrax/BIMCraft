//! What `settings.json` keeps of the Assistant, under its `assistant` key, in the shape egui keeps it in (so the two windows share it):
//! the provider, the model, the key only as sealed, and the tokens counted by project as `[in, out]`. Every other key of the file is left
//! as it is, and the file is written whole or not at all. What is read is hostile: a key that is no sealed text is none, and a count that
//! is not `[number, number]` is left out.

use std::collections::BTreeMap;
use std::path::Path;

use bimcraft_assistant::{Provider, Usage, model_ok, seal};
use serde_json::{Value, json};

use super::MAX_PROJECTS;

/// What the file keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub provider: Provider,
    pub model: String,
    /// The key as `bimcraft_assistant::seal` seals it; Debug of this struct shows it as the file does (sealed, never as typed).
    pub sealed: Option<String>,
    pub usage: BTreeMap<String, Usage>,
}

impl Default for Stored {
    fn default() -> Stored {
        Stored {
            provider: Provider::Anthropic,
            model: Provider::Anthropic.default_model().to_string(),
            sealed: None,
            usage: BTreeMap::new(),
        }
    }
}

impl Stored {
    /// The `assistant` key's value.
    fn json(&self) -> Value {
        let mut v = json!({"provider": self.provider.key(), "model": self.model, "key_sealed": self.sealed});
        if !self.usage.is_empty() {
            let counts: serde_json::Map<String, Value> = self.usage.iter().map(|(k, u)| (k.clone(), json!([u.input, u.output]))).collect();
            v["usage"] = Value::Object(counts);
        }
        v
    }

    /// What `v` (the file) keeps, field by field over the defaults.
    pub fn from_json(v: &Value) -> Stored {
        let base = Stored::default();
        let a = &v["assistant"];
        let provider = a["provider"].as_str().and_then(Provider::from_key).unwrap_or(base.provider);
        let model = a["model"].as_str().filter(|m| model_ok(m)).map_or_else(|| provider.default_model().to_string(), str::to_string);
        // A text that is no sealed key (a damaged file, a hand's edit, the plain key an earlier build kept) is none.
        let sealed = a["key_sealed"].as_str().filter(|s| seal::well_formed(s)).map(str::to_string);
        let usage = a["usage"].as_object().map_or_else(BTreeMap::new, |map| {
            map.iter()
                .filter(|(k, _)| k.len() <= 4096)
                .filter_map(|(k, v)| Some((k.clone(), Usage { input: v.get(0)?.as_u64()?, output: v.get(1)?.as_u64()? })))
                .take(MAX_PROJECTS + 1)
                .collect()
        });
        Stored { provider, model, sealed, usage }
    }
}

/// What the file at `path` keeps of the Assistant: the defaults for one that is not there or is damaged.
pub fn load(path: &Path) -> Stored {
    crate::settings::read(path).map_or_else(Stored::default, |v| Stored::from_json(&v))
}

/// Writes `kept` as the file's `assistant` key: its folder made if need be, every other key left as it is, through a file beside it so a
/// crash never leaves half of one.
pub fn save(path: &Path, kept: &Stored) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut file = crate::settings::read(path).filter(Value::is_object).unwrap_or_else(|| json!({}));
    file["assistant"] = kept.json();
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    let staged = path.with_extension("json.new");
    std::fs::write(&staged, text).map_err(|e| e.to_string())?;
    std::fs::rename(&staged, path).map_err(|e| e.to_string())
}
