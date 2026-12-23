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

/// The parameters every title block reads without having them, as Revit's title block category's: each a sheet's or the
/// project's, worked out where the title block is drawn ([`values_on`]), with the key of the old title blocks' automatic
/// field it was ([`crate::titleblock::AUTO`]).
pub const BUILT_IN: &[(&str, &str)] = &[
    ("Sheet Number", "SHEET_NUMBER"),
    ("Sheet Name", "SHEET_NAME"),
    ("Scale", "SCALE"),
    ("Sheet Issue Date", "DATE"),
    ("Paper Size", "PAPER"),
    ("Sheet Index", "SHEET_INDEX"),
    ("Sheet Count", "SHEET_COUNT"),
    ("Current Revision", "REVISION"),
    ("Current Revision Date", "REVISION_DATE"),
    ("Current Revision Description", "REVISION_DESCRIPTION"),
    ("Current Revision Issued To", "REVISION_ISSUED_TO"),
    ("Current Revision Issued By", "REVISION_ISSUED_BY"),
    ("Project Name", "PROJECT"),
    ("Project Number", "PROJECT_NUMBER"),
    ("Client Name", "CLIENT"),
    ("Project Address", "PROJECT_ADDRESS"),
    ("Project Status", "PROJECT_STATUS"),
    ("Project Issue Date", "ISSUE_DATE"),
    ("Author", "AUTHOR"),
    ("Organization Name", "ORGANIZATION"),
    ("Organization Description", "ORGANIZATION_DESCRIPTION"),
    ("Building Name", "BUILDING"),
];

/// The built-in parameter an old title block's automatic field `key` is ([`BUILT_IN`]).
pub fn built_in_of_key(key: &str) -> Option<&'static str> {
    BUILT_IN.iter().find(|(_, k)| k.eq_ignore_ascii_case(key)).map(|(n, _)| *n)
}

/// Whether `name` is one of [`BUILT_IN`].
pub fn is_built_in(name: &str) -> bool {
    BUILT_IN.iter().any(|(n, _)| *n == name)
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

/// What title block `a` (of family `f`) is drawn with on its sheet: its parameters' values, its own and its type's, and over
/// them each [`BUILT_IN`] parameter's, the sheet's value of each of its parameters for sheets and the project's of those of
/// the project's information ([`read_from`]).
pub fn values_on(m: &Model, a: &crate::model::Annotation, f: &Family) -> Result<BTreeMap<String, Val>, String> {
    let own: BTreeMap<String, serde_json::Value> =
        a.params.iter().filter(|(k, _)| f.parameters.iter().any(|p| p.name == **k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut values = f.values(&a.type_name, &own)?;
    let Some(sheet) = m.sheet(a.view) else { return Ok(values) };
    let said = crate::titleblock::values(m, a.view, &crate::sheet::scale_text(m, a.view));
    for (name, key) in BUILT_IN {
        values.insert((*name).to_string(), Val::Text(said.get(*key).cloned().unwrap_or_default()));
    }
    super::revision_table::tell(m, m.guid(a.view), f, &mut values);
    let info = m.project_info().map(|(_, i)| &i.params);
    for p in &f.parameters {
        let Some(pp) = m.parameters.get(&p.name) else { continue };
        let is = |c: &str| pp.categories.iter().any(|x| x == c);
        let given = if is("titleblock") {
            None
        } else if is("sheet") {
            sheet.params.get(&p.name)
        } else if is("project") {
            info.and_then(|i| i.get(&p.name))
        } else {
            None
        };
        let v = match given {
            Some(serde_json::Value::String(t)) => Val::Text(t.clone()),
            Some(serde_json::Value::Number(n)) => n.as_f64().map_or(Val::Text(n.to_string()), Val::Number),
            Some(serde_json::Value::Bool(b)) => Val::Number(if *b { 1.0 } else { 0.0 }),
            Some(_) | None if is("sheet") || is("project") => Val::Text(String::new()),
            _ => continue,
        };
        values.insert(p.name.clone(), v);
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

/// The name a project's title block family made for it by BIMCraft takes: Revit's default template's is alike.
pub const DEFAULT: &str = msg!("Default Title Block");

/// The name of the type of a title block of paper `paper`, mm, given as `size` (`A1`, `500 x 300`): its named size, or its
/// width by height, with "Portrait" after a named size stood up.
pub fn type_name(size: &str, paper: P2) -> String {
    match crate::model::named_paper(size) {
        Some(n) if crate::model::paper(n).is_some_and(|p| p.0 >= p.1) == (paper.0 >= paper.1) => n.to_string(),
        Some(n) => format!("{n} {}", msg!("Portrait")),
        None => format!("{} x {}", paper.0, paper.1),
    }
}

/// The type of title block family `f` whose paper is `paper`, mm, to a tenth of a millimetre: the first by name.
pub fn type_of_paper(f: &Family, paper: P2) -> Option<String> {
    f.types.keys().find(|t| f.paper(t).is_some_and(|p| (p.0 - paper.0).abs() < 0.1 && (p.1 - paper.1).abs() < 0.1)).cloned()
}

/// Title block family `f` given a type of paper `paper`, named `name` (another name where that is taken), as Revit's New
/// Size: its first type's values, its Sheet Width and Sheet Height `paper`'s. Its name.
pub fn add_paper_type(f: &mut Family, paper: P2, name: &str) -> String {
    let mut named = name.to_string();
    let mut n = 2;
    while f.types.contains_key(&named) {
        named = format!("{name} {n}");
        n += 1;
    }
    let mut values = f.types.values().next().cloned().unwrap_or_default();
    values.insert(SHEET_WIDTH.into(), json!(paper.0));
    values.insert(SHEET_HEIGHT.into(), json!(paper.1));
    f.types.insert(named.clone(), values);
    named
}

/// The title block family a project gets when it has none: its standard's own title block where the standard has one
/// (made a family, [`from_old`]), else [`starter`] with labels in its box of the project's name and its information's client
/// and number, and the sheet's name, scale and number, where the built-in title box lettered them. Its name, and it.
pub fn default_family(m: &Model) -> Result<(String, Family), String> {
    let definition = m.standard_definition();
    if let Some((name, tb)) = definition.adopted_title_block() {
        let size = m.standard().default_sheet_size();
        let paper = crate::model::paper(size).unwrap_or(P2(420.0, 297.0));
        return Ok((name.to_string(), from_old(m, tb, &[(type_name(size, paper), paper)], &BTreeMap::new())?));
    }
    let mut f = starter(m)?;
    let size = m.standard().default_sheet_size();
    let margins = m.standard_margins(size);
    let (r, b) = (margins.right, margins.bottom);
    let x = |from_right: f64| json!(format!("{SHEET_WIDTH} - {}", r + from_right));
    let w = margins.title_width;
    let label = |at: [serde_json::Value; 2], height: f64, align: &str, name: &str, sample: &str| {
        json!({"text": {"at": at, "height": height, "value": "", "align": align, "valign": "bottom",
            "parts": [{"parameter": name, "sample": sample}]}})
    };
    let more: Vec<serde_json::Value> = vec![
        label([x(w - 4.0), json!(b + 31.0)], 5.0, "left", "Project Name", "PROJECT"),
        label([x(4.0), json!(b + 34.5)], 2.5, "right", "Client Name", "CLIENT"),
        json!({"text": {"at": [x(4.0), json!(b + 29.0)], "height": 2.0, "value": "", "align": "right", "valign": "bottom",
            "parts": [{"parameter": "Project Number", "sample": "0001"}, {"parameter": "Project Status", "sample": "STATUS"},
                {"parameter": "Project Issue Date", "sample": "DATE"}]}}),
        label([x(w - 4.0), json!(b + 15.25)], 3.5, "left", "Sheet Name", "SHEET NAME"),
        label([x(w - 4.0), json!(b + 6.0)], 2.0, "left", "Scale", "1 : 100"),
        label([x(25.0), json!(b + 9.5)], 7.0, "center", "Sheet Number", "A101"),
    ];
    let mut symbols: Vec<super::Symbol> = serde_json::from_value(serde_json::Value::Array(more)).map_err(|e| e.to_string())?;
    // The built-in box's rules: across over the sheet's name, and up beside its number.
    let rules: Vec<super::Symbol> = serde_json::from_value(json!([
        {"line": [[x(w), b + 26.0], [x(0.0), b + 26.0]], "style": "Medium Lines"},
        {"line": [[x(50.0), b], [x(50.0), b + 26.0]], "style": "Medium Lines"},
    ]))
    .map_err(|e| e.to_string())?;
    f.symbols.extend(rules);
    f.symbols.append(&mut symbols);
    // As the built-in box: views go anywhere in the border, clear of the box.
    f.drawing_area = None;
    f.check(&|_| true)?;
    Ok((m.language.word(DEFAULT).to_string(), f))
}

/// An old title block `tb` (FORMAT 21 and older, a DXF read or a starter's) as a title block family of a type for each of
/// `papers` (name, paper): the standard's border unless it draws its own, its lines, fills and lettering moved to where it
/// stood, the bottom right corner inside the border, `{KEY}` lettering as labels (an automatic field's the built-in parameter
/// it is), its sheet fields instance parameters and its project fields type parameters of the value `values` gives them
/// (else their default). Its logos wait for pictures in families.
pub fn from_old(
    m: &Model,
    tb: &crate::titleblock::TitleBlock,
    papers: &[(String, P2)],
    values: &BTreeMap<String, String>,
) -> Result<Family, String> {
    from_old_named(m, tb, papers, values).map(|(f, _)| f)
}

/// [`from_old`], and the parameter each of `tb`'s fields became, by its uppercase key.
pub fn from_old_named(
    m: &Model,
    tb: &crate::titleblock::TitleBlock,
    papers: &[(String, P2)],
    values: &BTreeMap<String, String>,
) -> Result<(Family, BTreeMap<String, String>), String> {
    use crate::titleblock::Scope;
    let first = papers.first().map_or(P2(420.0, 297.0), |(_, p)| *p);
    let size = crate::model::PAPER_SIZES
        .iter()
        .find(|s| crate::model::paper(s).is_some_and(|p| p == first || P2(p.1, p.0) == first))
        .copied()
        .unwrap_or("A3");
    let margins = m.standard_margins(size);
    // A point of it, where it stands: from the paper's right edge, as formulas of its width.
    let from_right = margins.right + tb.width;
    let x = |px: f64| {
        let d = from_right - px;
        if d >= 0.0 { json!(format!("{SHEET_WIDTH} - {d}")) } else { json!(format!("{SHEET_WIDTH} + {}", -d)) }
    };
    let y = |py: f64| json!(margins.bottom + py);
    let at = |p: P2| json!([x(p.0), y(p.1)]);
    let mut parameters = vec![
        json!({"name": SHEET_WIDTH, "kind": "length", "value": first.0}),
        json!({"name": SHEET_HEIGHT, "kind": "length", "value": first.1}),
    ];
    let mut names = BTreeMap::new();
    for field in &tb.fields {
        let key = field.key.to_ascii_uppercase();
        if built_in_of_key(&key).is_some() {
            continue;
        }
        // Its label, as a parameter's name says it: what a name can't hold a space, so `Розробив — ПІБ` is `Розробив ПІБ`.
        let mut name = field
            .shown()
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '_' { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !super::nameable(&name)
            || is_built_in(&name)
            || name == SHEET_WIDTH
            || name == SHEET_HEIGHT
            || names.values().any(|n| *n == name)
        {
            name = key.clone();
        }
        let value = match field.scope {
            Scope::Sheet => field.default.clone(),
            Scope::Project => values.get(&key).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| field.default.clone()),
        };
        parameters.push(json!({"name": name, "kind": "text", "instance": field.scope == Scope::Sheet, "value": value}));
        names.insert(key, name);
    }
    let named = |key: &str| -> String {
        let key = key.to_ascii_uppercase();
        built_in_of_key(&key).map(str::to_string).or_else(|| names.get(&key).cloned()).unwrap_or(key)
    };
    let style_of = |pen: crate::pen::Pen| -> String {
        let n = pen.0;
        let mut by_pen: Vec<(&String, &crate::lines::LineStyle)> =
            m.line_styles.iter().filter(|(_, s)| s.pattern.is_none() && s.color == [0, 0, 0]).collect();
        by_pen.sort_by_key(|(_, s)| (i32::from(s.pen.0) - i32::from(n)).abs());
        by_pen.first().map_or_else(|| crate::lines::THIN.to_string(), |(k, _)| (*k).clone())
    };
    let mut symbols = Vec::new();
    if !tb.template_border {
        let (l, b, r, t) = (margins.left, margins.bottom, margins.right, margins.top);
        let (rx, ty) = (format!("{SHEET_WIDTH} - {r}"), format!("{SHEET_HEIGHT} - {t}"));
        symbols.push(json!({"line": [[l, b], [&rx, b], [&rx, &ty], [l, &ty], [l, b]], "style": style_of(crate::pen::Pen::BORDER)}));
    }
    for s in &tb.lines {
        let mut pts: Vec<serde_json::Value> = s.points.iter().map(|p| at(*p)).collect();
        if s.closed
            && let Some(p) = s.points.first()
        {
            pts.push(at(*p));
        }
        let mut sym = json!({"line": pts, "style": style_of(s.pen)});
        if let Some(c) = s.color {
            sym["color"] = json!(c);
        }
        symbols.push(sym);
    }
    for fill in &tb.fills {
        let rings: Vec<Vec<serde_json::Value>> = fill.rings.iter().map(|r| r.iter().map(|p| at(*p)).collect()).collect();
        let mut sym = json!({"fill": {"rings": rings, "type": crate::fills::SOLID_BLACK}});
        if let Some(c) = fill.color {
            sym["color"] = json!(c);
        }
        symbols.push(sym);
    }
    for text in &tb.texts {
        let align = match text.align {
            crate::titleblock::Align::Left => "left",
            crate::titleblock::Align::Center => "center",
            crate::titleblock::Align::Right => "right",
        };
        let keys = crate::titleblock::keys_in(&text.text);
        let mut label = json!({"at": at(text.at), "height": text.size, "align": align, "valign": "bottom"});
        match crate::titleblock::whole_key(&text.text) {
            Some(key) => {
                label["value"] = json!("");
                label["parts"] = json!([{"parameter": named(&key)}]);
            }
            None => {
                let mut v = text.text.clone();
                for key in &keys {
                    v = v.replace(&format!("{{{key}}}"), &format!("{{{}}}", named(key)));
                }
                label["value"] = json!(v);
            }
        }
        if text.angle != 0.0 {
            label["angle"] = json!(text.angle);
        }
        if let Some([w, _]) = text.wrap {
            label["wrap"] = json!(w);
        }
        let mut sym = json!({"text": label});
        if let Some(c) = text.color {
            sym["color"] = json!(c);
        }
        symbols.push(sym);
    }
    let types: serde_json::Map<String, serde_json::Value> =
        papers.iter().map(|(n, p)| (n.clone(), json!({SHEET_WIDTH: p.0, SHEET_HEIGHT: p.1}))).collect();
    let mut f: Family = serde_json::from_value(json!({
        "category": "title_block",
        "parameters": parameters,
        "types": if types.is_empty() { json!({type_name(size, first): {}}) } else { serde_json::Value::Object(types) },
        "symbols": symbols,
    }))
    .map_err(|e| e.to_string())?;
    f.drawing_area = tb.drawing_area.map(|[lo, hi]| [[Expr::Number(lo.0), Expr::Number(lo.1)], [Expr::Number(hi.0), Expr::Number(hi.1)]]);
    f.check(&|_| true)?;
    Ok((f, names))
}

/// An old sheet as `migrate` reads it: its id, the title block it named (none for the built-in box), its fields and paper.
type OldSheet = (crate::model::Id, Option<String>, BTreeMap<String, String>, P2);

/// A project of FORMAT 21 or older brought up to title block families: each title block of its own, and its standard's, a
/// family of that name ([`from_old`]) with a type for each paper of the sheets drawn with it; the built-in title box the
/// [`default_family`]; and each sheet's placed on it, its values of the title block's sheet fields the placed one's.
/// A title block that won't be a family leaves its sheets with none, and is said in what's returned.
pub(crate) fn migrate(m: &mut Model) -> Vec<String> {
    let mut said = Vec::new();
    // The sheets that have a title block placed already (a file of 22 stamped older), which keep it: read from the elements,
    // since a file being read has no indexes yet.
    let placed: std::collections::BTreeSet<crate::ids::Guid> = m
        .elements
        .values()
        .filter_map(|e| match e {
            // Its family named, or by its GUID, as a file holds it until it is read.
            crate::model::Element::Annotation(a)
                if m.families.iter().any(|(n, f)| {
                    f.is_title_block()
                        && (*n == a.family || m.library.guid(&crate::library::Kind::Family, n).is_some_and(|g| g.to_string() == a.family))
                }) =>
            {
                Some(a.view)
            }
            _ => None,
        })
        .collect();
    // Each sheet, and the title block it was drawn with: by name, or none for the built-in box.
    let sheets: Vec<OldSheet> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            crate::model::Element::Sheet(sh) if !sh.has_no_title_block() && !m.elements.guid(*id).is_some_and(|g| placed.contains(&g)) => {
                Some((*id, m.title_block_of(sh).map(|(n, _)| n.to_string()), sh.fields.clone(), sh.paper()?))
            }
            _ => None,
        })
        .collect();
    let old = m.title_blocks.clone();
    let standard = m.standard_title_block().map(|(n, t)| (n.to_string(), t.clone()));
    let values = std::mem::take(&mut m.title_values);
    let mut made: BTreeMap<Option<String>, (String, BTreeMap<String, String>)> = BTreeMap::new();
    for which in sheets.iter().map(|(_, w, ..)| w.clone()).collect::<std::collections::BTreeSet<_>>() {
        let mut papers: Vec<(String, P2)> = Vec::new();
        for (.., paper) in sheets.iter().filter(|(_, w, ..)| *w == which) {
            let size = crate::sheet::paper_size_name(*paper);
            let n = type_name(&size, *paper);
            if !papers.iter().any(|(_, p)| p == paper) {
                papers.push((n, *paper));
            }
        }
        let built = match &which {
            Some(name) => {
                let tb = old.get(name).cloned().or_else(|| standard.as_ref().filter(|(n, _)| n == name).map(|(_, t)| t.clone()));
                tb.ok_or_else(|| format!("there's no title block `{name}`"))
                    .and_then(|tb| from_old_named(m, &tb, &papers, &values))
                    .map(|(f, names)| (name.clone(), f, names))
            }
            None => default_family(m).map(|(name, mut f)| {
                for (n, paper) in &papers {
                    if type_of_paper(&f, *paper).is_none() {
                        add_paper_type(&mut f, *paper, n);
                    }
                }
                (name, f, BTreeMap::new())
            }),
        };
        match built {
            Ok((name, f, names)) => {
                let mut named = name.clone();
                let mut k = 2;
                while m.families.contains_key(&named) {
                    named = format!("{name} {k}");
                    k += 1;
                }
                m.families.insert(named.clone(), f);
                made.insert(which, (named, names));
            }
            Err(e) => said.push(format!("title block `{}`: {e}; its sheets have none", which.unwrap_or_default())),
        }
    }
    for (id, which, fields, paper) in sheets {
        let Some((family, names)) = made.get(&which) else { continue };
        let Some(f) = m.families.get(family) else { continue };
        let Some(ty) = type_of_paper(f, paper).or_else(|| f.types.keys().next().cloned()) else { continue };
        let params = fields
            .iter()
            .filter_map(|(k, v)| {
                let p = names.get(&k.to_ascii_uppercase())?;
                f.parameters.iter().any(|q| q.name == *p && q.instance).then(|| (p.clone(), json!(v)))
            })
            .collect();
        let view = m.guid(id);
        m.insert(crate::model::Element::Annotation(crate::model::Annotation {
            view,
            family: family.clone(),
            type_name: ty,
            at: P2(0.0, 0.0),
            angle: 0.0,
            mirrored: false,
            params,
        }));
    }
    m.title_blocks.clear();
    for e in m.elements.values_mut() {
        if let crate::model::Element::Sheet(sh) = e {
            sh.title_block.clear();
            sh.fields.clear();
        }
    }
    said
}
