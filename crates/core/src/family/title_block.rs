//! Title block families, as Revit's: a family of category `title_block`, two-dimensional as an annotation family is, its
//! millimetres the paper's, its 0,0 the paper's bottom left corner. Each type is a paper: its [`SHEET_SIZE`] (a named size,
//! or `width x height` in mm) and [`ORIENTATION`], type parameters every title block has, from which [`SHEET_WIDTH`] and
//! [`SHEET_HEIGHT`] are worked out for its formulas and labels, never typed. A family has a drawing area (two corners,
//! numbers or formulas, inside every type's paper), where views are placed, and whether the standard's folding marks print
//! (`folding_marks`). [`starter`] is what a new one begins as: the active standard's border and title box drawn as lines that
//! follow every paper.

use std::collections::{BTreeMap, HashMap};

use bimcraft_i18n::msg;
use serde_json::json;

use super::{Expr, Family, Kind, Val, number};
use crate::geom::P2;
use crate::model::{MAX_PAPER, MIN_PAPER, Model};

/// The type parameter that names a title block type's paper: a named size (`A3`, `ARCH D`) or `width x height` in mm.
pub const SHEET_SIZE: &str = msg!("Sheet Size");
/// The type parameter that turns a title block type's paper: `Landscape` (a named size's long side across) or `Portrait`.
pub const ORIENTATION: &str = msg!("Orientation");
/// A title block type's paper's width, mm: worked out from its Sheet Size and Orientation, read by its formulas and labels.
pub const SHEET_WIDTH: &str = msg!("Sheet Width");
/// A title block type's paper's height, mm, as [`SHEET_WIDTH`].
pub const SHEET_HEIGHT: &str = msg!("Sheet Height");
/// What Orientation says of a paper whose long side runs across.
pub const LANDSCAPE: &str = "Landscape";
/// What Orientation says of a paper whose long side runs up.
pub const PORTRAIT: &str = "Portrait";

/// The paper `size` and `orientation` (as a title block type says them) make, width and height in mm, or why not.
pub fn paper_of(size: &str, orientation: &str) -> Result<P2, String> {
    let P2(w, h) = crate::model::paper(size).ok_or_else(|| {
        format!(
            "`{SHEET_SIZE}` `{}` isn't a paper: {}, or width x height in mm, {MIN_PAPER} to {MAX_PAPER} a side",
            size.chars().take(40).collect::<String>(),
            crate::model::PAPER_SIZES.join(", ")
        )
    })?;
    match orientation.trim() {
        o if o.eq_ignore_ascii_case(LANDSCAPE) => Ok(P2(w, h)),
        o if o.eq_ignore_ascii_case(PORTRAIT) => Ok(P2(h, w)),
        o => Err(format!("`{ORIENTATION}` `{}` is {LANDSCAPE} or {PORTRAIT}", o.chars().take(40).collect::<String>())),
    }
}

impl Family {
    /// Whether it is a title block's.
    pub fn is_title_block(&self) -> bool {
        self.category == super::Category::TitleBlock
    }

    /// Whether `name` is one its formulas and labels may say though it isn't one of its parameters: a door's or a window's
    /// Wall Thickness, a title block's Sheet Width and Sheet Height.
    pub fn built_in(&self, name: &str) -> bool {
        (self.category.hosted() && name == super::WALL) || (self.is_title_block() && (name == SHEET_WIDTH || name == SHEET_HEIGHT))
    }

    /// Whether its formulas and labels may say `name`: one of its parameters, or one it works out ([`Family::built_in`]).
    pub fn reads(&self, name: &str) -> bool {
        self.parameters.iter().any(|p| p.name == name) || self.built_in(name)
    }

    /// The paper its type `type_name` is, width and height in mm; none for a type it hasn't, one whose paper isn't one, or a
    /// family that isn't a title block's.
    pub fn paper(&self, type_name: &str) -> Option<P2> {
        if !self.is_title_block() {
            return None;
        }
        let set = self.types.get(type_name)?;
        self.paper_in(set).ok()
    }

    /// The paper the type values `set` say (its own, else the parameters' defaults), or why not.
    pub(super) fn paper_in(&self, set: &BTreeMap<String, serde_json::Value>) -> Result<P2, String> {
        let said = |name: &str| -> Result<String, String> {
            let p = self.parameters.iter().find(|p| p.name == name).ok_or_else(|| {
                format!("a title block names its paper with the type parameters `{SHEET_SIZE}` and `{ORIENTATION}`; it has no `{name}`")
            })?;
            let v = set.get(name).unwrap_or(&p.value);
            Ok(match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Null => String::new(),
                other => other.to_string(),
            })
        };
        let orientation = said(ORIENTATION)?;
        paper_of(&said(SHEET_SIZE)?, if orientation.trim().is_empty() { LANDSCAPE } else { &orientation })
    }

    /// Its paper's width and height into `done` (a type's values being worked out, its type values `set`), where it is a title
    /// block whose paper is one; what [`Family::values`] seeds its formulas with.
    pub(super) fn seed_paper(&self, set: &BTreeMap<String, serde_json::Value>, done: &mut BTreeMap<String, Val>) {
        if let Some(P2(w, h)) = self.is_title_block().then(|| self.paper_in(set).ok()).flatten() {
            done.insert(SHEET_WIDTH.to_string(), Val::Number(w));
            done.insert(SHEET_HEIGHT.to_string(), Val::Number(h));
        }
    }

    /// Its drawing area worked out for its type `type_name`, its least and greatest corners in paper mm; none when it has none.
    pub fn drawing_area_of(&self, type_name: &str) -> Result<Option<[P2; 2]>, String> {
        let Some([[x0, y0], [x1, y1]]) = &self.drawing_area else { return Ok(None) };
        let values = self.values(type_name, &BTreeMap::new())?;
        let mut read = HashMap::new();
        let mut at = |e| number(e, &values, &mut read);
        Ok(Some([P2(at(x0)?, at(y0)?), P2(at(x1)?, at(y1)?)]))
    }

    /// Whether it is a sound title block: its paper's parameters type parameters of text, a paper for each type, Sheet Width
    /// and Sheet Height none of its own, and a drawing area inside every paper; and that no other family says it has a drawing
    /// area or folding marks.
    pub(super) fn check_title_block(&self) -> Result<(), String> {
        if !self.is_title_block() {
            if self.drawing_area.is_some() {
                return Err("`drawing_area` is a title block's option: where its sheet's views go".into());
            }
            if !self.folding_marks {
                return Err("`folding_marks` is a title block's option: whether its sheet prints the standard's".into());
            }
            return Ok(());
        }
        for name in [SHEET_WIDTH, SHEET_HEIGHT] {
            if self.parameters.iter().any(|p| p.name == name) {
                return Err(format!("`{name}` is worked out from `{SHEET_SIZE}` and `{ORIENTATION}`: name the parameter otherwise"));
            }
        }
        for name in [SHEET_SIZE, ORIENTATION] {
            match self.parameters.iter().find(|p| p.name == name) {
                None => {
                    return Err(format!(
                        "a title block names its paper with the type parameters `{SHEET_SIZE}` and `{ORIENTATION}`; it has no `{name}`"
                    ));
                }
                Some(p) if p.instance || p.kind != Kind::Text || p.formula.is_some() => {
                    return Err(format!(
                        "`{name}` is a type parameter of text, typed: each type is a paper, which a sheet takes from its type"
                    ));
                }
                Some(_) => {}
            }
        }
        for (t, set) in &self.types {
            let paper = self.paper_in(set).map_err(|e| format!("type `{t}`: {e}"))?;
            let Some(area) = self.drawing_area_of(t).map_err(|e| format!("type `{t}`: `drawing_area`: {e}"))? else { continue };
            let [P2(x0, y0), P2(x1, y1)] = area;
            let inside = |x: f64, w: f64| x.is_finite() && (-1e-6..=w + 1e-6).contains(&x);
            if !(inside(x0, paper.0) && inside(x1, paper.0) && inside(y0, paper.1) && inside(y1, paper.1)) {
                return Err(format!(
                    "type `{t}`: `drawing_area` [[{x0}, {y0}], [{x1}, {y1}]] runs off its paper, {} x {} mm",
                    paper.0, paper.1
                ));
            }
            if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
                return Err(format!(
                    "type `{t}`: `drawing_area` [[{x0}, {y0}], [{x1}, {y1}]] is its least corner, then its greatest, at least 1 mm apart"
                ));
            }
        }
        Ok(())
    }
}

/// The name of a type of paper `size` turned `portrait`: the size, `Portrait` after it when it is.
pub fn type_name(size: &str, portrait: bool) -> String {
    let size = crate::model::named_paper(size).map_or_else(|| size.trim().to_string(), str::to_string);
    if portrait { format!("{size} {PORTRAIT}") } else { size }
}

/// A new title block family on paper `size` (`portrait` turned up) in the active standard of `m`: one type of that paper, the
/// standard's border at its margins and its title box in the border's bottom right corner, drawn in Wide Lines, each corner
/// a formula of the paper's width and height so they follow every type; its drawing area the border's inside over the box.
pub fn starter(m: &Model, size: &str, portrait: bool) -> Result<Family, String> {
    let orientation = if portrait { PORTRAIT } else { LANDSCAPE };
    let P2(w, h) = paper_of(size, orientation)?;
    let margins = m.standard_margins(size);
    let (l, b, r, t) = (margins.left, margins.bottom, margins.right, margins.top);
    let box_w = margins.title_width.min(w - l - r).max(0.0);
    let box_h = margins.title_height.min(h - b - t).max(0.0);
    let right = format!("{SHEET_WIDTH} - {r}");
    let top = format!("{SHEET_HEIGHT} - {t}");
    let box_left = format!("{SHEET_WIDTH} - {}", r + box_w);
    let box_top = b + box_h;
    let wide = "Wide Lines";
    let family = json!({
        "category": "title_block",
        "parameters": [
            {"name": SHEET_SIZE, "kind": "text", "value": crate::model::named_paper(size).unwrap_or(size.trim())},
            {"name": ORIENTATION, "kind": "text", "value": orientation},
        ],
        "types": {type_name(size, portrait): {}},
        "symbols": [
            {"line": [[l, b], [&right, b], [&right, &top], [l, &top], [l, b]], "style": wide},
            {"line": [[&box_left, b], [&box_left, box_top], [&right, box_top]], "style": wide},
        ],
    });
    let mut f: Family = serde_json::from_value(family).map_err(|e| e.to_string())?;
    f.drawing_area = Some([[Expr::Number(l), Expr::Number(box_top)], [Expr::Formula(right), Expr::Formula(top)]]);
    f.check(&|_| true)?;
    Ok(f)
}
