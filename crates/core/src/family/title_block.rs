//! Title block families, as Revit's: a family of category `title_block`, two-dimensional as an annotation family is, its
//! millimetres the paper's, its 0,0 the paper's bottom left corner. Nothing about it is special but its paper: each type's is
//! its [`SHEET_WIDTH`] by its [`SHEET_HEIGHT`], two length type parameters every title block has, edited in Family Types as
//! any other family's, so another size is another type. A family has a drawing area (two corners, numbers or formulas,
//! inside every type's paper), where views are placed, and whether the standard's folding marks print (`folding_marks`).
//! [`starter`] is what a new one begins as: one type of the standard's paper, reference planes on its right and top edges
//! held to the paper by dimensions labelled with its width and height (its left and bottom edges are the centre datums), and
//! the standard's border and title box drawn as lines that follow every type.

pub mod labels;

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

    /// How many symbols it may hold.
    pub fn most_symbols(&self) -> usize {
        if self.is_title_block() { MAX_SYMBOLS } else { super::MAX_SYMBOLS }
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

/// The most symbols a title block family draws: a whole sheet's border, box and lettering, a CAD drawing read into one.
pub const MAX_SYMBOLS: usize = 20_000;

/// How far in from each edge of the paper a new title block's drawing area is, mm.
pub const DRAWING_MARGIN: f64 = 10.0;

/// A new title block family in the active standard of `m`, as the title block template is: one type of the standard's
/// paper, landscape, named for it; reference planes on the paper's right and top edges, each held by a dimension labelled
/// with Sheet Width or Sheet Height so they follow every type; nothing drawn on the paper; and its drawing area
/// [`DRAWING_MARGIN`] in from each edge.
pub fn starter(m: &Model) -> Result<Family, String> {
    let size = m.standard().default_sheet_size();
    let P2(w, h) = crate::model::paper(size).unwrap_or(P2(420.0, 297.0));
    let name = crate::model::named_paper(size).map_or_else(|| format!("{w} x {h}"), str::to_string);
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
    });
    let mut f: Family = serde_json::from_value(family).map_err(|e| e.to_string())?;
    let d = DRAWING_MARGIN;
    f.drawing_area = Some([
        [Expr::Number(d), Expr::Number(d)],
        [Expr::Formula(format!("{SHEET_WIDTH} - {d}")), Expr::Formula(format!("{SHEET_HEIGHT} - {d}"))],
    ]);
    f.check(&|_| true)?;
    Ok(f)
}

/// The sheet's parameters every title block reads without having them, as Revit's title block category's: the sheet's
/// built-in ones ([`crate::model::SHEET_FIELDS`]), its place in the set and what the last of its revisions says
/// ([`Model::current_revision_said`]), worked out where it is drawn ([`values_on`]).
pub const SHEET: &[&str] = &[
    msg!("Sheet Number"),
    msg!("Sheet Name"),
    msg!("Scale"),
    msg!("Created By"),
    msg!("Approved By"),
    msg!("Revision"),
    msg!("Date"),
    msg!("Scale Override"),
    msg!("Sheet Index"),
    msg!("Sheet Count"),
    msg!("Current Revision"),
    msg!("Current Revision Date"),
    msg!("Current Revision Description"),
    msg!("Current Revision Issued To"),
    msg!("Current Revision Issued By"),
];

/// The project's information every title block reads without having it: the project's name and each field of
/// [`crate::project_info::FIELDS`].
pub fn project() -> Vec<&'static str> {
    std::iter::once(PROJECT_NAME).chain(crate::project_info::FIELDS.iter().map(|(_, n)| *n)).collect()
}

/// The project's name, as a title block's label names it.
pub const PROJECT_NAME: &str = msg!("Project Name");

/// Whether `name` is one of the parameters every title block reads without having them ([`SHEET`], [`project`]).
pub fn is_built_in(name: &str) -> bool {
    SHEET.contains(&name) || project().contains(&name)
}

/// Whose value a title block placed on a sheet reads of project parameter `name`, when it isn't the title block's own:
/// `sheet` for a parameter for sheets, `project` for one of the project's information, and not for title blocks. None
/// for any other element, or a parameter the title block holds itself.
pub fn read_from(m: &Model, e: &crate::model::Element, name: &str) -> Option<&'static str> {
    if m.parameter_category(e) != "titleblock" {
        return None;
    }
    let p = m.parameters.get(name)?;
    let is = |c: &str| p.categories.iter().any(|x| x == c);
    if is("titleblock") {
        None
    } else if is("sheet") {
        Some("sheet")
    } else if is("project") {
        Some("project")
    } else {
        None
    }
}

/// What sheet `sheet` says of each of [`SHEET`] and the project of each of [`project`], by name, as a title block on it
/// letters them: Scale its views' or its override ([`crate::sheet::scale_text`]), Revision its last revision's number, or the
/// text typed for a sheet with none ([`Model::sheet_revision`]), its index among the project's sheets by
/// number and their count two digits each.
pub fn built_in_values(m: &Model, sheet: crate::ids::Guid) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(sh) = m.sheet(sheet) else { return out };
    for (name, key) in crate::model::SHEET_FIELDS {
        let v = match *key {
            "scale" => crate::sheet::scale_text(m, sheet),
            "revision" => m.sheet_revision(sheet),
            k => sh.field(k).unwrap_or("").to_string(),
        };
        out.insert((*name).to_string(), v);
    }
    for (name, _, v) in m.current_revision_said(sheet) {
        out.insert(name.into(), v);
    }
    let mut numbers: Vec<&str> = m.sheets().into_iter().filter_map(|id| Some(m.sheet(id)?.number.as_str())).collect();
    numbers.sort_by(|a, b| crate::schedule::natural_text(a, b));
    let index = numbers.iter().position(|n| *n == sh.number).map_or(0, |i| i + 1);
    out.insert(msg!("Sheet Index").into(), format!("{index:02}"));
    out.insert(msg!("Sheet Count").into(), format!("{:02}", numbers.len()));
    out.insert(PROJECT_NAME.into(), m.name.clone());
    let info = m.project_info().map(|(_, i)| i);
    for (key, name) in crate::project_info::FIELDS {
        out.insert(name.to_string(), info.and_then(|i| i.get(key)).unwrap_or("").to_string());
    }
    out
}

/// What title block `a` (of family `f`) is drawn with on its sheet: its parameters' values, its own and its type's, and over
/// them each built-in parameter's ([`built_in_values`]), the sheet's value of each of its parameters for sheets (its own, or
/// its sheet type's) and the project's of those of the project's information ([`read_from`]).
pub fn values_on(m: &Model, a: &crate::model::Annotation, f: &Family) -> Result<BTreeMap<String, Val>, String> {
    let own: BTreeMap<String, serde_json::Value> =
        a.params.iter().filter(|(k, _)| f.parameters.iter().any(|p| p.name == **k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut values = f.values(&a.type_name, &own)?;
    let Some(sheet) = m.elements.get(a.view) else { return Ok(values) };
    if !matches!(sheet, crate::model::Element::Sheet(_)) {
        return Ok(values);
    }
    for (name, v) in built_in_values(m, a.view) {
        values.insert(name, Val::Text(v));
    }
    super::revision_table::tell(m, m.guid(a.view), f, &mut values);
    let info = m.project_info().map(|(_, i)| i);
    for (name, pp) in m.parameters.iter() {
        let is = |c: &str| pp.categories.iter().any(|x| x == c);
        let given = if is("titleblock") && f.parameters.iter().any(|p| p.name == *name) {
            continue;
        } else if is("sheet") {
            crate::parameters::value_of(m, sheet, name, pp)
        } else if is("project") {
            info.and_then(|i| i.params.get(name))
        } else {
            continue;
        };
        let v = match given {
            Some(serde_json::Value::String(t)) => Val::Text(t.clone()),
            Some(serde_json::Value::Number(n)) => n.as_f64().map_or(Val::Text(n.to_string()), Val::Number),
            Some(serde_json::Value::Bool(b)) => Val::Number(if *b { 1.0 } else { 0.0 }),
            _ => Val::Text(String::new()),
        };
        values.insert(name.clone(), v);
    }
    Ok(values)
}

/// What the title block on sheet `sheet` letters, label by label as drawn: nothing for a sheet with none.
pub fn lettered(m: &Model, sheet: impl crate::model::Key) -> Result<Vec<String>, String> {
    let Some((_, a)) = m.title_block_on(sheet) else { return Ok(Vec::new()) };
    let f = m.families.get(&a.family).ok_or_else(|| format!("there's no family `{}`", a.family))?;
    let values = values_on(m, a, f)?;
    Ok(super::annotation::marks_indexed(f, &values)?
        .into_iter()
        .filter_map(|(_, mark)| match mark {
            super::annotation::PaperMark::Label { text, .. } => Some(text),
            _ => None,
        })
        .collect())
}
