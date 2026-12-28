//! Capability evals: natural-language queries with the command ids that must be found, at least one in the top three.
//! Three negative queries make sure a search that matches everything does not pass.

use serde_json::{Value, json};

use crate::catalog::ids_for;
use crate::engine::catalog;

pub struct Eval {
    pub query: &'static str,
    pub lang: &'static str,
    /// At least one of these must be in the answer.
    pub expect: &'static [&'static str],
}

pub static EVALS: &[Eval] = &[
    // The first case: a glazed gable and a triangular opening.
    Eval {
        query: "как прорезать треугольный проём в стене", lang: "ru", expect: &["edit_profile", "opening"]
    },
    Eval { query: "остеклить фронтон до конька", lang: "ru", expect: &["glazing", "edit_profile"] },
    Eval { query: "профиль стены", lang: "ru", expect: &["edit_profile"] },
    Eval { query: "wall profile", lang: "en", expect: &["edit_profile"] },
    Eval {
        query: "как сделать витраж треугольным фронтоном", lang: "ru", expect: &["glazing", "edit_profile"]
    },
    Eval { query: "cut a triangular opening in a wall", lang: "en", expect: &["edit_profile", "opening"] },
    Eval { query: "glazed gable from floor to ridge", lang: "en", expect: &["glazing", "edit_profile"] },
    Eval { query: "прорезать проём в стене", lang: "ru", expect: &["opening", "edit_profile"] },
    Eval { query: "отверстие непрямоугольной формы", lang: "ru", expect: &["opening", "edit_profile"] },
    Eval { query: "витраж произвольного контура", lang: "ru", expect: &["glazing", "edit_profile"] },
    Eval { query: "как изменить профиль стены", lang: "ru", expect: &["edit_profile"] },
    Eval { query: "hole in a wall", lang: "en", expect: &["opening", "edit_profile"] },
    Eval { query: "уклон к воронке на плоской кровле", lang: "ru", expect: &["edit_shape", "falls"] },
    Eval { query: "slope a flat roof to a drain", lang: "en", expect: &["edit_shape", "falls"] },
    Eval { query: "изменить форму перекрытия", lang: "ru", expect: &["edit_shape"] },
    Eval { query: "add a point to a shaped floor", lang: "en", expect: &["add_point", "edit_shape"] },
    Eval { query: "сбросить форму пола", lang: "ru", expect: &["reset_shape", "edit_shape"] },
    Eval { query: "шахта через перекрытия", lang: "ru", expect: &["shaft", "opening"] },
    Eval { query: "void through floors", lang: "en", expect: &["shaft", "opening"] },
    Eval { query: "части витража и импосты", lang: "ru", expect: &["curtain_parts", "curtain_part"] },
    Eval { query: "сетка витража", lang: "ru", expect: &["curtain_grid", "curtain_parts"] },
    Eval { query: "curtain wall grid line", lang: "en", expect: &["curtain_grid", "curtain_parts"] },
    Eval { query: "схема полей стены", lang: "ru", expect: &["schema"] },
    Eval { query: "какие возможности есть в программе", lang: "ru", expect: &["capabilities"] },
    Eval { query: "capabilities of glazing", lang: "en", expect: &["capabilities", "glazing"] },
    // A family is made with Model by Code: its form a script of the family's parameters.
    Eval { query: "make a family", lang: "en", expect: &["model_by_code"] },
    Eval { query: "create a new family", lang: "en", expect: &["model_by_code"] },
    Eval { query: "model a table as a family", lang: "en", expect: &["model_by_code"] },
    Eval { query: "build a family's shape", lang: "en", expect: &["model_by_code"] },
    Eval { query: "создать семейство", lang: "ru", expect: &["model_by_code"] },
    // Negative queries: nothing in the catalog says these words.
    Eval { query: "qwertyuiop", lang: "en", expect: &[] },
    Eval { query: "teleport castle to mars", lang: "en", expect: &[] },
    Eval { query: "синхрофазотрон телепортирует замок", lang: "ru", expect: &[] },
];

/// Run the evals against the catalog; returns the failures, empty when all pass.
pub fn failures() -> Vec<String> {
    let all = catalog();
    let mut out = Vec::new();
    for e in EVALS {
        let ids = ids_for(&all, e.query, false);
        let top: Vec<&str> = ids.iter().take(3).map(String::as_str).collect();
        if e.expect.is_empty() {
            if !ids.is_empty() {
                out.push(format!("negative query `{}` returned {ids:?}", e.query));
            }
        } else if !e.expect.iter().any(|wanted| top.contains(wanted)) {
            out.push(format!("query `{}` ({}) expected one of {:?} in top 3, got {:?}", e.query, e.lang, e.expect, top));
        }
    }
    out
}

/// The eval table as JSON, for reports and tests.
pub fn table() -> Value {
    Value::Array(EVALS.iter().map(|e| json!({"query": e.query, "lang": e.lang, "expect": e.expect})).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_evals_pass() {
        let failed = failures();
        assert!(failed.is_empty(), "{}", failed.join("\n"));
        assert!(EVALS.len() >= 20);
        assert_eq!(EVALS.iter().filter(|e| e.expect.is_empty()).count(), 3);
    }
}
