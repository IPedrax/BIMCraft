//! Numbers and formulas as a row shows and reads them (egui's `number_text`, `expr_text`, `text_expr`, `worth` and `split_top`, and the
//! typed length of its `number_row`): what is typed is hostile, so a number is finite and within reach and a text is capped.

use std::collections::BTreeMap;

use bimcraft_core::family::{Expr, Kind as Holds, Val};
use bimcraft_core::units::Units;
use serde_json::Value;

use crate::lang::tf;

/// The largest length or angle a row takes, mm or degrees.
pub const LIMIT: f64 = 1e7;
/// The most characters a typed box is read from (the core's formulas are no longer).
pub const MAX_TYPED: usize = 1024;

/// A number as typed: whole numbers whole, else to the millionth.
pub fn number_text(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if r == r.trunc() && r.abs() < 1e15 { format!("{}", r as i64) } else { format!("{r}") }
}

/// A number or a formula, as typed.
pub fn expr_text(e: &Expr) -> String {
    match e {
        Expr::Number(x) => number_text(*x),
        Expr::Formula(f) => f.clone(),
    }
}

/// What was typed, as a number if it is one, else a formula; nothing is zero.
pub fn text_expr(s: &str) -> Expr {
    let s = s.trim();
    if s.is_empty() {
        return Expr::Number(0.0);
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite()).map_or_else(|| Expr::Formula(s.to_string()), Expr::Number)
}

/// `s` cut at the commas that are not inside parentheses: `max(1, 2), 3` is two.
pub fn split_top(s: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0_i32, 0, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// What `e` comes to with the type's `values`; none for a formula that does not work out.
pub fn worth(e: &Expr, values: &BTreeMap<String, Val>) -> Option<f64> {
    match e {
        Expr::Number(x) => Some(*x).filter(|x| x.is_finite()),
        Expr::Formula(f) => bimcraft_core::family::eval(f, &mut |n| match values.get(n) {
            Some(Val::Number(x)) => Ok(*x),
            Some(Val::Currency(amount)) => Ok(amount.number()),
            _ => Err(format!("`{n}` is not a number")),
        })
        .ok()
        .filter(|x| x.is_finite()),
    }
}

/// A value of `holds` as a row shows it: a length in the project's units, any other number as it is.
pub fn shown(holds: Holds, x: f64, units: Units) -> String {
    if holds == Holds::Length { units.length(x) } else { number_text(x) }
}

/// What was typed into a row holding a `holds` (a length in the project's units, any other number plain), as a number the core takes:
/// finite and within reach, or why not.
pub fn typed(holds: Holds, s: &str, units: Units) -> Result<f64, String> {
    if s.chars().count() > MAX_TYPED {
        return Err(tf("`{}` is too long", &["…"]));
    }
    let read = if holds == Holds::Length { units.parse(s) } else { s.trim().replace(',', ".").parse::<f64>().ok() };
    match read {
        Some(x) if x.is_finite() && x.abs() <= LIMIT => Ok(x),
        Some(x) if x.is_finite() => Err(tf("`{}` is out of range", &[s.trim()])),
        _ if holds == Holds::Length => Err(tf("`{}` is not a length", &[s.trim()])),
        _ if holds == Holds::Angle => Err(tf("`{}` is not an angle", &[s.trim()])),
        _ => Err(tf("`{}` is not a number", &[s.trim()])),
    }
}

/// What was typed into a box that takes a number or a formula (a symbol's, a connector's): a number as `typed` reads it, else the text
/// as a formula, which the core checks against the family's parameters.
pub fn free(s: &str) -> Result<Expr, String> {
    if s.chars().count() > MAX_TYPED {
        return Err(tf("`{}` is too long", &["…"]));
    }
    match text_expr(s) {
        Expr::Number(x) if x.abs() > LIMIT => Err(tf("`{}` is out of range", &[s.trim()])),
        e => Ok(e),
    }
}

/// `e` as the JSON the `family` command reads.
pub fn json(e: &Expr) -> Value {
    serde_json::to_value(e).unwrap_or(Value::Null)
}

/// A key a row or a button is told apart by: the words in lower case, anything but a letter or a digit a dash.
pub fn slug(words: &str) -> String {
    words.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}
