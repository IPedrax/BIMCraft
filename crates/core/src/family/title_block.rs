//! Title block families, as Revit's: a family of category `title_block`, two-dimensional as an annotation family is, its
//! millimetres the paper's, its 0,0 the paper's bottom left corner. Nothing about it is special but its paper: each type's is
//! its [`SHEET_WIDTH`] by its [`SHEET_HEIGHT`], two length type parameters every title block has, edited in Family Types as
//! any other family's, so another size is another type. A family has a drawing area (two corners, numbers or formulas,
//! inside every type's paper), where views are placed, and whether the standard's folding marks print (`folding_marks`).
//! [`starter`] is what a new one begins as: one type of the standard's paper, reference planes on its right and top edges
//! held to the paper by dimensions labelled with its width and height (its left and bottom edges are the centre datums), and
//! the standard's border and title box drawn as lines that follow every type.

use std::collections::{BTreeMap, HashMap};

use bimcraft_i18n::msg;
use serde_json::json;

use super::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Expr, Family, Kind, Val, number};
use crate::geom::P2;
use crate::model::{MAX_PAPER, MIN_PAPER, Model};

/// A title block type's paper's width, mm: a length type parameter every title block has.
pub const SHEET_WIDTH: &str = msg!("Sheet Width");
/// A title block type's paper's height, mm, as [`SHEET_WIDTH`].
pub const SHEET_HEIGHT: &str = msg!("Sheet Height");
/// The starter's reference plane on the paper's right edge, held at Sheet Width from Center (Left/Right).
pub const SHEET_RIGHT: &str = msg!("Sheet Right");
/// The starter's reference plane on the paper's top edge, held at Sheet Height from Center (Front/Back).
pub const SHEET_TOP: &str = msg!("Sheet Top");

impl Family {
    /// Whether it is a title block's.
    pub fn is_title_block(&self) -> bool {
        self.category == super::Category::TitleBlock
    }

    /// The paper its type `type_name` is, width and height in mm; none for a type it hasn't, one whose paper isn't one, or a
    /// family that isn't a title block's.
    pub fn paper(&self, type_name: &str) -> Option<P2> {
        if !self.is_title_block() {
            return None;
        }
        let values = self.values(type_name, &BTreeMap::new()).ok()?;
        paper_in(&values).ok()
    }

    /// What its canvas outlines for a type's worked-out `values`, never printed: its paper (`false`) and its drawing area
    /// (`true`), each by its least and greatest corners; nothing for a family that isn't a title block's, or a paper that isn't
    /// one.
    pub fn outlines(&self, values: &BTreeMap<String, Val>) -> Vec<([P2; 2], bool)> {
        let Some(P2(w, h)) = self.is_title_block().then(|| paper_in(values).ok()).flatten() else { return Vec::new() };
        let mut out = vec![([P2(0.0, 0.0), P2(w, h)], false)];
        if let Some([[x0, y0], [x1, y1]]) = &self.drawing_area {
            let mut read = HashMap::new();
            let mut at = |e| number(e, values, &mut read).ok();
            if let (Some(a), Some(b), Some(c), Some(d)) = (at(x0), at(y0), at(x1), at(y1)) {
                out.push(([P2(a, b), P2(c, d)], true));
            }
        }
        out
    }

    /// Its drawing area worked out for its type `type_name`, its least and greatest corners in paper mm; none when it has none.
    pub fn drawing_area_of(&self, type_name: &str) -> Result<Option<[P2; 2]>, String> {
        let Some([[x0, y0], [x1, y1]]) = &self.drawing_area else { return Ok(None) };
        let values = self.values(type_name, &BTreeMap::new())?;
        let mut read = HashMap::new();
        let mut at = |e| number(e, &values, &mut read);
        Ok(Some([P2(at(x0)?, at(y0)?), P2(at(x1)?, at(y1)?)]))
    }

    /// Whether it is a sound title block: Sheet Width and Sheet Height its length type parameters, a paper a sheet takes for
    /// each type, and a drawing area inside every paper; and that no other family says it has a drawing area or folding marks.
    pub fn check_title_block(&self) -> Result<(), String> {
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
            match self.parameters.iter().find(|p| p.name == name) {
                None => {
                    return Err(format!(
                        "a title block's paper is its type parameters `{SHEET_WIDTH}` and `{SHEET_HEIGHT}`, lengths; it has no `{name}`"
                    ));
                }
                Some(p) if p.instance || p.kind != Kind::Length => {
                    return Err(format!("`{name}` is a type parameter of length: each type is a paper, which a sheet takes from its type"));
                }
                Some(_) => {}
            }
        }
        for t in self.types.keys() {
            let values = self.values(t, &BTreeMap::new()).map_err(|e| format!("type `{t}`: {e}"))?;
            let paper = paper_in(&values).map_err(|e| format!("type `{t}`: {e}"))?;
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

/// The paper a title block type's worked-out `values` say, or why they say none a sheet takes.
fn paper_in(values: &BTreeMap<String, Val>) -> Result<P2, String> {
    let side = |name: &str| match values.get(name) {
        Some(Val::Number(x)) if x.is_finite() && (MIN_PAPER..=MAX_PAPER).contains(x) => Ok(*x),
        Some(Val::Number(x)) => Err(format!("`{name}` is {x} mm; a sheet's side is {MIN_PAPER} to {MAX_PAPER} mm")),
        _ => Err(format!("`{name}` isn't a length")),
    };
    Ok(P2(side(SHEET_WIDTH)?, side(SHEET_HEIGHT)?))
}

/// A new title block family in the active standard of `m`: one type of its default paper, landscape, named for it; reference
/// planes on the paper's right and top edges, each held by a dimension labelled with Sheet Width or Sheet Height so they
/// follow every type; the standard's border at its margins and its title box in the border's bottom right corner, drawn in
/// Wide Lines, each corner a formula of the paper's width and height; its drawing area the border's inside over the box.
pub fn starter(m: &Model) -> Result<Family, String> {
    let size = m.standard().default_sheet_size();
    let P2(w, h) = crate::model::paper(size).unwrap_or(P2(420.0, 297.0));
    let name = crate::model::named_paper(size).map_or_else(|| format!("{w} x {h}"), str::to_string);
    let margins = m.standard_margins(size);
    let (l, b, r, t) = (margins.left, margins.bottom, margins.right, margins.top);
    let box_w = margins.title_width.min(w - l - r).max(0.0);
    let box_h = margins.title_height.min(h - b - t).max(0.0);
    let right = format!("{SHEET_WIDTH} - {r}");
    let top = format!("{SHEET_HEIGHT} - {t}");
    let box_left = format!("{SHEET_WIDTH} - {}", r + box_w);
    let box_top = b + box_h;
    let wide = "Wide Lines";
    let (on_right, on_top) = (crate::ids::Guid::new(), crate::ids::Guid::new());
    let family = json!({
        "category": "title_block",
        "parameters": [
            {"name": SHEET_WIDTH, "kind": "length", "value": w},
            {"name": SHEET_HEIGHT, "kind": "length", "value": h},
        ],
        "types": {name: {}},
        "planes": [
            {"guid": on_right, "name": SHEET_RIGHT, "start": [w, -50.0, 0.0], "end": [w, h + 50.0, 0.0], "up": [0.0, 0.0, 1.0], "reference": "right"},
            {"guid": on_top, "name": SHEET_TOP, "start": [-50.0, h, 0.0], "end": [w + 50.0, h, 0.0], "up": [0.0, 0.0, 1.0], "reference": "top"},
        ],
        "dimensions": [
            {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": on_right}], "at": [0.0, -25.0, 0.0], "label": SHEET_WIDTH},
            {"view": "plan", "refs": [{"plane": CENTER_FRONT_BACK}, {"plane": on_top}], "at": [-25.0, 0.0, 0.0], "label": SHEET_HEIGHT},
        ],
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
