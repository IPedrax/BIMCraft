//! The `project_info` command: the engine's side of the project's information.

use serde_json::Value;

use crate::engine::Session;
use crate::model::Element;
use crate::params::bad;
use crate::project_info::{FIELDS, ProjectInfo, answer};

/// `project_info`: reads the project's information or sets fields of it, made the first time one is set.
pub(crate) fn project_info(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "project_info";
    let Value::Object(given) = p else { return Err(bad(c, "its params are an object")) };
    let known = |k: &str| k == "name" || k == "params" || FIELDS.iter().any(|(f, _)| *f == k);
    if let Some(k) = given.keys().find(|k| !known(k)) {
        let keys: Vec<&str> = FIELDS.iter().map(|(f, _)| *f).collect();
        return Err(bad(c, format!("`{k}` isn't a field of it; there are name, {}, params", keys.join(", "))));
    }
    let given: Vec<(&String, &Value)> = given.iter().filter(|(_, v)| !v.is_null()).collect();
    if given.is_empty() {
        return Ok(answer(&s.model));
    }
    let mut name = None;
    let mut fields = Vec::new();
    let mut params = None;
    for (k, v) in given {
        match k.as_str() {
            "params" => {
                let Value::Object(o) = v else { return Err(bad(c, "`params` is {parameter: value | null}")) };
                params = Some(o);
            }
            _ => {
                let text = v.as_str().ok_or_else(|| bad(c, format!("`{k}` is text, not {v}")))?;
                if k == "name" {
                    let n = text.trim();
                    if n.is_empty() {
                        return Err(bad(c, "`name`: a project has a name"));
                    }
                    name = Some(n.to_string());
                } else {
                    fields.push((k.as_str(), text.trim().to_string()));
                }
            }
        }
    }
    let m = s.model_mut();
    if let Some(n) = name {
        m.name = n;
    }
    let id = match m.project_info() {
        Some((id, _)) => id,
        None => m.insert(Element::ProjectInfo(ProjectInfo::default())),
    };
    let Some(Element::ProjectInfo(info)) = m.elements.get_mut(id) else { return Err(bad(c, "the project's information is gone")) };
    for (k, v) in fields {
        if let Some(slot) = info.get_mut(k) {
            *slot = v;
        }
    }
    for (k, v) in params.into_iter().flatten() {
        if v.is_null() {
            info.params.remove(k);
        } else {
            info.params.insert(k.clone(), v.clone());
        }
    }
    Ok(answer(m))
}
