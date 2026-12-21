//! `model_by_code` (MC): a family's Model by Code form, made or changed, and what each of the family's types makes of it
//! ([`crate::family::code`]): the way an agent builds a family's shape from code, and the code window's Save.

use super::*;
use crate::family::{Form, code};

/// A form whose shape its code makes: added to the family, or one of its own changed; each type's result said.
pub(super) fn model_by_code(s: &mut Session, p: &Value) -> R {
    let c = "model_by_code";
    only(c, p, &["family", "form", "code", "material", "void", "dry_run"])?;
    let name = string(c, p, "family")?.ok_or_else(|| bad(c, "`family` is required: the name of the family the form is of"))?;
    let text = match p.get("code") {
        v if absent(v) => None,
        Some(Value::String(t)) if t.len() <= code::MAX_CODE => Some(t.clone()),
        Some(Value::String(t)) => return Err(bad(c, format!("`code` is {} bytes; it may be {}", t.len(), code::MAX_CODE))),
        Some(v) => return Err(bad(c, format!("`code` is the script, as text, not {v}"))),
        None => None,
    };
    let material = string(c, p, "material")?;
    let void = optional_flag(c, p, "void")?;
    let dry_run = flag(c, p, "dry_run")?;
    let mut fam = s.model.families.get(&name).ok_or_else(|| bad(c, format!("family `{name}` doesn't exist")))?.clone();
    let (index, fresh) = match p.get("form").filter(|v| !v.is_null()) {
        Some(v) => {
            let g: Guid = serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`form` is an id or a GUID, not {v}")))?;
            let at = fam
                .forms
                .iter()
                .position(|f| f.guid == g || g.pending() == Some(f.id))
                .ok_or_else(|| bad(c, format!("family `{name}` has no form {v}")))?;
            if fam.forms[at].code.is_empty() {
                return Err(bad(
                    c,
                    format!("form {v} of family `{name}` isn't a Model by Code form: its shape is its sketch's; edit it with `family`"),
                ));
            }
            (at, false)
        }
        None => {
            let code = text.clone().ok_or_else(|| bad(c, "`code` is required for a new form: the script that makes it"))?;
            fam.forms.push(Form { code, guid: Guid::new(), ..Form::default() });
            (fam.forms.len() - 1, true)
        }
    };
    let form = &mut fam.forms[index];
    if let Some(t) = &text {
        form.code = t.clone();
    }
    if let Some(m) = &material {
        form.material = m.clone();
    }
    if let Some(v) = void {
        form.void = v;
    }
    let guid = form.guid;
    let types = report(c, &s.model, &fam, index)?;
    if !dry_run {
        // Through `family`, which checks the whole family as any change of it is, and keeps the parts' ids.
        let call = if fresh {
            json!({"name": name, "forms": fam.forms})
        } else {
            let mut patch = json!({"guid": guid});
            if let Some(t) = &text {
                patch["code"] = json!(t);
            }
            if let Some(m) = &material {
                patch["material"] = json!(m);
            }
            if let Some(v) = void {
                patch["void"] = json!(v);
            }
            json!({"name": name, "form": patch})
        };
        family(s, &call).map_err(|e| e.replacen("family: ", "model_by_code: ", 1))?;
    }
    let id =
        s.model.families.get(&name).and_then(|f| f.forms.iter().find(|f| f.guid == guid)).map(|f| f.id).filter(|id| !crate::ids::unset(id));
    Ok(json!({"family": name, "form": {"id": id, "guid": guid}, "types": types, "dry_run": dry_run}))
}

/// What form `index` of `fam` makes for each of its types (none: its parameters' own values): its solids (or surfaces),
/// triangles, volume (or area) by material, the box round it, the parameters it read, and what it printed. Refused at the
/// first type it fails for, or names a material the project hasn't.
fn report(c: &str, m: &Model, fam: &crate::family::Family, index: usize) -> Result<Vec<Value>, String> {
    let mut names: Vec<String> = fam.types.keys().cloned().collect();
    if names.is_empty() {
        names.push(String::new());
    }
    let mut out = Vec::new();
    for t in names {
        let who = if t.is_empty() { "its parameters' own values".to_string() } else { format!("type `{t}`") };
        let values = fam.values(&t, &BTreeMap::new()).map_err(|e| bad(c, format!("{who}: {e}")))?;
        let (made, materials) = fam.run_code(index, &values).map_err(|e| bad(c, format!("{who}: {e}")))?;
        if made.surfaces && fam.forms[index].void {
            return Err(bad(c, format!("{who}: a void cuts with solids: its code makes surfaces")));
        }
        let mut by: BTreeMap<String, f64> = BTreeMap::new();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut triangles = 0;
        for (body, mat) in made.bodies.iter().zip(&materials) {
            if !mat.is_empty() && !m.materials.contains_key(mat) {
                return Err(bad(c, format!("{who}: line {}: material `{mat}` isn't in the library; add it with `material`", body.line)));
            }
            let size = if made.surfaces {
                body.tris
                    .iter()
                    .map(|[a, b, c]| crate::view3d::cross(crate::view3d::sub(*b, *a), crate::view3d::sub(*c, *a)))
                    .map(|n| crate::view3d::dot(n, n).sqrt() / 2.0)
                    .sum::<f64>()
            } else {
                code::shapes::volume(&body.tris)
            };
            *by.entry(mat.clone()).or_default() += size;
            triangles += body.tris.len();
            for q in body.tris.iter().flatten() {
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
        }
        let mut one = json!({
            "type": t,
            "triangles": triangles,
            "materials": by,
            "bounds": [lo, hi],
            "reads": made.read,
            "printed": made.printed,
        });
        let (count, measure) = if made.surfaces { ("surfaces", "area") } else { ("solids", "volume") };
        one[count] = json!(made.bodies.len());
        one[measure] = json!(by.values().sum::<f64>());
        out.push(one);
    }
    Ok(out)
}
