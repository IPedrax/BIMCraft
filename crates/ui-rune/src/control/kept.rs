//! What `settings.json` keeps of the agents' door, under its `agents` key, in the shape egui keeps it in (so the two windows share it):
//! whether the window opens the control port when it starts, on which port (0 for any that is free), and whether agents may edit the
//! project or only read it. Every other key of the file is left as it is, and the file is written whole or not at all. What is read is
//! hostile: a key of the wrong kind, or a port no port can be, is the default.

use std::path::Path;

use serde_json::{Value, json};

/// What the file keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The window opens the port when it starts, and opened it when Settings' box was ticked.
    pub listen: bool,
    /// The port it opens on: 0 for any that is free.
    pub port: u16,
    /// Agents may change the project, as the user does; else they only read it.
    pub edit: bool,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept { listen: false, port: 0, edit: true }
    }
}

impl Kept {
    /// The `agents` key's value.
    fn json(self) -> Value {
        json!({"listen": self.listen, "port": self.port, "edit": self.edit})
    }

    /// What `v` (the file) keeps, field by field over the defaults.
    pub fn from_json(v: &Value) -> Kept {
        let base = Kept::default();
        let a = &v["agents"];
        Kept {
            listen: a["listen"].as_bool().unwrap_or(base.listen),
            port: a["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(base.port),
            edit: a["edit"].as_bool().unwrap_or(base.edit),
        }
    }
}

/// What the file at `path` keeps of the agents: the defaults for one that is not there or is damaged.
pub fn load(path: &Path) -> Kept {
    crate::settings::read(path).map_or_else(Kept::default, |v| Kept::from_json(&v))
}

/// Writes `kept` as the file's `agents` key: its folder made if need be, every other key left as it is, through a file beside it so a
/// crash never leaves half of one.
pub fn save(path: &Path, kept: Kept) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut file = crate::settings::read(path).filter(Value::is_object).unwrap_or_else(|| json!({}));
    file["agents"] = kept.json();
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    let staged = path.with_extension("json.new");
    std::fs::write(&staged, text).map_err(|e| e.to_string())?;
    std::fs::rename(&staged, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bimcraft-rune-kept-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn what_is_not_a_setting_of_the_agents_reads_as_the_defaults() {
        let base = Kept::default();
        assert_eq!(base, Kept { listen: false, port: 0, edit: true }, "closed, on any port, and agents may edit");
        assert_eq!(Kept::from_json(&json!({})), base);
        assert_eq!(Kept::from_json(&json!(7)), base, "a file that is no object");
        assert_eq!(Kept::from_json(&json!({"agents": {"listen": "yes", "port": 70000, "edit": 1}})), base, "wrong kinds, and no port");
        assert_eq!(Kept::from_json(&json!({"agents": {"port": -4}})), base);
        assert_eq!(Kept::from_json(&json!({"agents": {"port": 4.5}})), base);
        let kept = Kept::from_json(&json!({"agents": {"listen": true, "port": 65535, "edit": false}}));
        assert_eq!(kept, Kept { listen: true, port: 65535, edit: false });
    }

    #[test]
    fn writing_keeps_every_key_that_is_not_the_agents_and_a_bad_file_is_replaced() {
        let dir = folder("write");
        let path = dir.join("nested").join("settings.json");
        assert_eq!(load(&path), Kept::default(), "no file");
        let kept = Kept { listen: true, port: 4100, edit: false };
        save(&path, kept).expect("written");
        assert_eq!(load(&path), kept);
        assert!(!path.with_extension("json.new").exists(), "the file beside it is renamed away");
        std::fs::write(&path, r#"{"accent": [9, 9, 9], "theme": "light", "agents": {"listen": false}}"#).expect("a file of the others'");
        save(&path, kept).expect("written");
        let after = crate::settings::read(&path).expect("json");
        assert_eq!(
            (after["accent"].clone(), after["theme"].clone()),
            (json!([9, 9, 9]), json!("light")),
            "the others' keys are still there"
        );
        assert_eq!(after["agents"], json!({"listen": true, "port": 4100, "edit": false}));
        std::fs::write(&path, "{ not json").expect("a damaged file");
        assert_eq!(load(&path), Kept::default(), "a damaged file is ignored");
        save(&path, kept).expect("and written over");
        assert_eq!(load(&path), kept);
        std::fs::write(&path, "[1, 2]").expect("a file that is no object");
        save(&path, kept).expect("replaced by one");
        assert_eq!(load(&path), kept);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
