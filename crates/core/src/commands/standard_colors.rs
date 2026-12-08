//! The `standard_color` command: colours from RAL and the other collections, and materials made of them.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::commands::{bad, flag, only, string};
use crate::engine::Session;
use crate::model::{Material, Pattern};
use crate::standard_colors::*;

pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "standard_color";
    only(c, p, &["action", "collection", "search", "code", "name", "file", "source", "replace", "path"])?;
    let action =
        string(c, p, "action")?.unwrap_or_else(|| if p.get("code").is_some_and(|v| !v.is_null()) { "create" } else { "list" }.into());
    let path = match string(c, p, "path")? {
        Some(path) => Some(PathBuf::from(path)),
        None => default_path(),
    };
    let need_path = || path.clone().ok_or_else(|| bad(c, "there's no folder to keep colours in here: give `path`"));
    let mut kept = match &path {
        Some(path) => Kept::read(path).map_err(|e| bad(c, e))?,
        None => Kept::default(),
    };
    let wanted = string(c, p, "collection")?.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    let collections = all(&kept);
    let pick = || -> Result<&Collection, String> {
        let id = wanted.as_deref().unwrap_or("RAL");
        collections.iter().find(|x| x.id.eq_ignore_ascii_case(id)).ok_or_else(|| {
            let ids: Vec<&str> = collections.iter().map(|x| x.id.as_str()).collect();
            bad(c, format!("there's no collection `{id}`: one of {}", ids.join(", ")))
        })
    };
    match action.as_str() {
        "list" => {
            let x = pick()?;
            let found = x.search(&string(c, p, "search")?.unwrap_or_default());
            let colors: Vec<Value> = found
                .iter()
                .map(|k| json!({"code": k.label(&x.id), "name": k.name, "rgb": k.rgb, "material": k.material_name(&x.id)}))
                .collect();
            let names: Vec<Value> = collections
                .iter()
                .map(|k| json!({"id": k.id, "count": k.colors.len(), "imported": k.imported, "source": k.source}))
                .collect();
            Ok(json!({"collection": x.id, "count": colors.len(), "colors": colors, "source": x.source, "collections": names}))
        }
        "create" => {
            let x = pick()?;
            let code = p.get("code").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`code` is required: the colour's, from `list`"))?;
            let Some(color) = x.find(code) else {
                return Err(bad(c, format!("`code`: {code} isn't a colour of {}; `search` lists them", x.id)));
            };
            let name =
                string(c, p, "name")?.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| color.material_name(&x.id));
            let rgb = color.rgb;
            if s.model.materials.contains_key(&name) {
                return Ok(json!({"name": name, "created": false, "color": rgb}));
            }
            let material = Material {
                color: rgb,
                surface: Pattern::Solid,
                surface_color: Some(rgb),
                cut: Pattern::Solid,
                cut_color: Some(rgb),
                ..Material::default()
            };
            s.model_mut().materials.insert(name.clone(), material);
            Ok(json!({"name": name, "created": true, "color": rgb}))
        }
        "import" => {
            let id = wanted.clone().ok_or_else(|| bad(c, "`collection` is required: the name to keep it under"))?;
            check_name(&id).map_err(|e| bad(c, e))?;
            if built_in().iter().any(|x| x.id.eq_ignore_ascii_case(&id)) {
                return Err(bad(c, format!("`{id}` is one of BIMCraft's collections; name it otherwise")));
            }
            if kept.collections.contains_key(&id) && !flag(c, p, "replace")? {
                return Err(bad(c, format!("you have a collection `{id}` already: name it otherwise, or `replace` it")));
            }
            let file = string(c, p, "file")?.map(PathBuf::from).ok_or_else(|| bad(c, "`file` is required: the CSV file to read"))?;
            let size = std::fs::metadata(&file).map_err(|e| bad(c, format!("{}: {e}", file.display())))?.len();
            if size > MAX_CSV {
                return Err(bad(c, format!("{} is too large ({size} bytes)", file.display())));
            }
            let bytes = std::fs::read(&file).map_err(|e| bad(c, format!("{}: {e}", file.display())))?;
            let text = String::from_utf8_lossy(&bytes);
            let colors = parse_csv(text.trim_start_matches('\u{feff}')).map_err(|e| bad(c, format!("{}: {e}", file.display())))?;
            let count = colors.len();
            let source = string(c, p, "source")?.unwrap_or_default();
            kept.collections.insert(id.clone(), Imported { source, colors });
            kept.version = 1;
            kept.check().and_then(|()| kept.write(&need_path()?)).map_err(|e| bad(c, e))?;
            Ok(json!({"imported": id, "count": count}))
        }
        "remove" => {
            let id = wanted.clone().ok_or_else(|| bad(c, "`collection` is required: the one to take away"))?;
            if kept.collections.remove(&id).is_none() {
                return Err(bad(c, format!("you have no collection `{id}`; BIMCraft's own can't be taken away")));
            }
            kept.write(&need_path()?).map_err(|e| bad(c, e))?;
            Ok(json!({"removed": id}))
        }
        other => Err(bad(c, format!("`action` is list, create, import or remove, not `{other}`"))),
    }
}
