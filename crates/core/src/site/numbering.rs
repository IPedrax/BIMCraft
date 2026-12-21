//! Numbering: elements numbered in a row into a parameter of theirs — trees, lamps, parking spaces — in the order they
//! are named, or in the order a line drawn across them meets them ([the site](../../../../docs/areas/site.md#numbering)).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::commands::{absent, bad, category, ids_param, only, points, run_modify, string};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Id, MAX_TEXT, Model, ParameterKind};

/// The most elements one call numbers, and the most digits a number is padded to.
pub const MAX_NUMBERED: usize = 5000;
pub const MAX_DIGITS: u64 = 12;

/// Whether segment `a`–`b` touches the box from `lo` to `hi` (Liang–Barsky).
fn crosses(a: P2, b: P2, lo: P2, hi: P2) -> Option<f64> {
    let d = P2(b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-d.0, a.0 - lo.0), (d.0, hi.0 - a.0), (-d.1, a.1 - lo.1), (d.1, hi.1 - a.1)] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then_some((t0 + t1) / 2.0)
}

/// The elements of `m` whose boxes in plan the line `along` crosses, in the order it meets them (by the middle of its way
/// through each), each once: those with a shape in the model, of the categories `takes` says yes to.
pub fn along(m: &Model, line: &[P2], takes: impl Fn(&str) -> bool) -> Vec<Id> {
    let among: BTreeSet<Id> = m.elements.iter().filter(|(_, e)| takes(e.category())).map(|(id, _)| *id).collect();
    let mut met: Vec<(f64, Id)> = Vec::new();
    for (id, [lo, hi]) in crate::view3d::bounds_among(m, &among) {
        let (lo, hi) = (P2(lo[0], lo[1]), P2(hi[0], hi[1]));
        let mut run = 0.0;
        for w in line.windows(2) {
            let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if let Some(t) = crosses(*a, *b, lo, hi) {
                met.push((run + t * len, id));
                break;
            }
            run += len;
        }
    }
    met.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    met.into_iter().map(|(_, id)| id).collect()
}

fn whole(c: &str, p: &Value, key: &str, default: i64) -> Result<i64, String> {
    match p.get(key) {
        v if absent(v) => Ok(default),
        Some(v) => v.as_i64().filter(|n| n.abs() <= 1_000_000_000).ok_or_else(|| bad(c, format!("`{key}` is a whole number, not {v}"))),
        None => Ok(default),
    }
}

/// The `number` command.
pub fn number(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "number";
    only(c, p, &["ids", "id", "along", "categories", "parameter", "start", "step", "prefix", "suffix", "digits"])?;
    let m = &s.model;
    let parameter =
        string(c, p, "parameter")?.ok_or_else(|| bad(c, "`parameter`, the project parameter the numbers go in, is required"))?;
    let Some(defined) = m.parameters.get(&parameter) else {
        return Err(bad(c, format!("no project parameter `{parameter}`; make it with `parameter {{name, kind, categories}}`")));
    };
    let kind = defined.kind;
    let start = whole(c, p, "start", 1)?;
    let step = whole(c, p, "step", 1)?;
    if step == 0 {
        return Err(bad(c, "`step` is how much each number adds: not 0"));
    }
    let prefix = string(c, p, "prefix")?.unwrap_or_default();
    let suffix = string(c, p, "suffix")?.unwrap_or_default();
    if prefix.chars().count() > MAX_TEXT || suffix.chars().count() > MAX_TEXT {
        return Err(bad(c, format!("`prefix` and `suffix` have {MAX_TEXT} characters at most")));
    }
    let digits = match p.get("digits") {
        v if absent(v) => 0,
        Some(v) => v
            .as_u64()
            .filter(|n| *n <= MAX_DIGITS)
            .ok_or_else(|| bad(c, format!("`digits`, how many a number is padded to with zeros, is 0 to {MAX_DIGITS}")))?,
        None => 0,
    } as usize;
    // Which, in order: those named, or those a line crosses.
    let ids: Vec<Id> = match (absent(p.get("along")), absent(p.get("ids")) && absent(p.get("id"))) {
        (true, false) => {
            if !absent(p.get("categories")) {
                return Err(bad(c, "`categories` sifts what a line `along` crosses; `ids` are numbered as they are named"));
            }
            ids_param(c, m, p)?
        }
        (false, true) => {
            let line = points(c, p, "along")?;
            if line.len() < 2 {
                return Err(bad(c, "`along` is a line of two points at least"));
            }
            let categories: Vec<String> = match p.get("categories") {
                v if absent(v) => Vec::new(),
                Some(Value::Array(a)) if a.len() <= 64 => a
                    .iter()
                    .map(|v| v.as_str().map(category).ok_or_else(|| bad(c, format!("`categories` lists category names, not {v}"))))
                    .collect::<Result<_, _>>()?,
                _ => return Err(bad(c, "`categories` lists category names, 64 at most")),
            };
            // What can hold the parameter, of the categories asked for: the ground under a row of trees is not numbered.
            let met = along(m, &line, |k| {
                defined.categories.iter().any(|c| c == k) && (categories.is_empty() || categories.iter().any(|c| c == k))
            });
            if met.is_empty() {
                return Err(bad(c, "the line `along` crosses nothing to number"));
            }
            met
        }
        _ => return Err(bad(c, "give `ids` [id, …], numbered in that order, or `along` [[x, y], …], a line across them")),
    };
    if ids.len() > MAX_NUMBERED {
        return Err(bad(c, format!("{} elements, more than the {MAX_NUMBERED} one call numbers", ids.len())));
    }
    // A number or integer parameter holds the number itself; any other, its text, with what goes round it.
    let plain = prefix.is_empty() && suffix.is_empty() && digits == 0;
    let numeric = matches!(kind, ParameterKind::Integer | ParameterKind::Number);
    if numeric && !plain {
        return Err(bad(c, format!("`{parameter}` holds a number: `prefix`, `suffix` and `digits` need a text parameter")));
    }
    if !numeric && kind != ParameterKind::Text {
        return Err(bad(c, format!("`{parameter}` holds neither a number nor text: number into a text, integer or number parameter")));
    }
    let mut numbered: Vec<Value> = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        let n = i64::try_from(i).ok().and_then(|i| step.checked_mul(i)).and_then(|d| start.checked_add(d));
        let n = n.ok_or_else(|| bad(c, "the numbers run past what a whole number holds"))?;
        let value = if numeric {
            json!(n)
        } else {
            let sign = if n < 0 { "-" } else { "" };
            json!(format!("{prefix}{sign}{:0digits$}{suffix}", n.unsigned_abs()))
        };
        run_modify(s, &json!({"id": id, "params": {parameter.as_str(): value}}))?;
        numbered.push(json!({"id": id, "value": value}));
    }
    Ok(json!({"parameter": parameter, "count": numbered.len(), "numbered": numbered}))
}
