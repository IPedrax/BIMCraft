//! A title block's labels changed on its sheet: a label says the values of parameters kept in several places
//! (the project's information, the sheet, its sheet type, the title block or its type), and what is typed over it is written
//! where each is kept, by the command that sets the same thing anywhere else. [`on`] is what a front end picks and opens a
//! field over; [`set`] is what `title_block {sheet, values}` writes.

use std::sync::Arc;

use bimcraft_i18n::ui_msg;
use serde_json::{Map, Value, json};

use super::super::annotation::{PaperMark, marks_indexed, text_box};
use super::super::{Align, Kind, Label, VAlign, Val, lettering};
use super::{PROJECT_NAME, SHEET, values_on};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Key;
use crate::model::{Id, Model, SHEET_FIELDS, Scope};
use crate::project_info::FIELDS;
use crate::schedule::{self, cells};

const PICTURE: &str = ui_msg!("A picture: choose it in Properties");

/// Whose a value a label says is, and so what else changes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The project's information: every sheet says it.
    Project,
    Sheet,
    /// Its sheet type's: every sheet of the type says it.
    SheetType,
    TitleBlock,
    /// Its title block type's: every sheet with that title block says it.
    TitleBlockType,
}

impl Of {
    /// What commands call it.
    pub fn key(self) -> &'static str {
        match self {
            Of::Project => "project",
            Of::Sheet => "sheet",
            Of::SheetType => "sheet_type",
            Of::TitleBlock => "title_block",
            Of::TitleBlockType => "title_block_type",
        }
    }
}

/// A parameter a label reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub name: String,
    /// Its value as it is typed: a length in the project's units.
    pub text: String,
    /// Whether it may be of several lines.
    pub lines: bool,
    /// Whose it is, or why it can't be typed.
    pub of: Result<Of, &'static str>,
}

/// A label as the title block on a sheet letters it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lettered {
    /// Its box on the paper, mm: bottom left, bottom right, top right and top left as it stands unturned. One that says
    /// nothing has the box its parameters' names would take, so it can be found.
    pub corners: [P2; 4],
    /// How tall its lettering is, mm.
    pub size: f64,
    pub align: Align,
    pub text: String,
    /// What it reads, each once, in its order.
    pub reads: Vec<Read>,
}

impl Lettered {
    /// Whether paper point `p` is in its box, or within `near` mm of it.
    pub fn holds(&self, p: P2, near: f64) -> bool {
        let [o, x, _, y] = self.corners;
        let within = |to: P2| {
            let (along, d) = (to - o, p - o);
            let long = along.length();
            let at = if long > 0.0 { (d.0 * along.0 + d.1 * along.1) / long } else { 0.0 };
            (-near..=long + near).contains(&at)
        };
        within(x) && within(y)
    }

    fn area(&self) -> f64 {
        let [o, x, _, y] = self.corners;
        o.dist(x) * o.dist(y)
    }
}

/// The label of `labels` at paper point `p`: one whose box it is in, else one within `near` mm of it; the smallest of several.
pub fn at(labels: &[Lettered], p: P2, near: f64) -> Option<&Lettered> {
    let within = |near| labels.iter().filter(|l| l.holds(p, near)).min_by(|a, b| a.area().total_cmp(&b.area()));
    within(0.0).or_else(|| within(near))
}

/// The parameters label `l` reads, each once.
fn names(l: &Label) -> Vec<&str> {
    let named: Vec<&str> = if l.parts.is_empty() {
        super::super::fields(&l.value).unwrap_or_default()
    } else {
        l.parts.iter().map(|p| p.parameter.as_str()).collect()
    };
    let mut out: Vec<&str> = Vec::new();
    for n in named {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// The labels of the title block on sheet `sheet` that read a parameter, in the order they are drawn; none on a sheet with
/// no title block. A text of the title block's own words is its family's, and isn't among them.
pub fn on(m: &Model, sheet: impl Key) -> Result<Vec<Lettered>, String> {
    let Some(sheet) = m.elements.id(sheet) else { return Ok(Vec::new()) };
    let Some((_, a)) = m.title_block_on(sheet) else { return Ok(Vec::new()) };
    let f = m.families.get(&a.family).ok_or_else(|| format!("there's no family `{}`", a.family))?;
    let values = values_on(m, a, f)?;
    let mut out = Vec::new();
    for (i, mut mark) in marks_indexed(f, &values)? {
        let Some(l) = f.symbols.get(i).and_then(|s| s.text.as_ref()) else { continue };
        let named = names(l);
        let PaperMark::Label { at, height, text, text_type, align, angle, .. } = &mut mark else { continue };
        if named.is_empty() {
            continue;
        }
        let typed = text_type.as_deref().and_then(|n| f.text_type(m, n));
        let size = typed.map_or(*height, |t| t.size);
        let (said, align) = (text.clone(), *align);
        if said.trim().is_empty() {
            *text = named.join(" ");
        }
        let corners = match typed {
            Some(_) => crate::render::annotation_label_box(m, f, &mark),
            None => Some(lettered(text, *at, size, align, *angle)),
        };
        let Some(corners) = corners else { continue };
        let reads = named.into_iter().map(|name| read(m, sheet, name, values.get(name))).collect();
        out.push(Lettered { corners: corners.map(|p| p + a.at), size, align, text: said, reads });
    }
    Ok(out)
}

/// The corners of `text` in the family's own lettering, which stands centred on its point `at` whatever the label's Vertical
/// Align says: a line high at the least, so a dash can be pointed at too.
fn lettered(text: &str, at: P2, height: f64, align: Align, angle: f64) -> [P2; 4] {
    let point = P2(0.0, 0.0);
    let width = f64::from(crate::font::width(text, height as f32));
    let [lo, _, hi, _] = text_box(point, align, VAlign::Middle, width, height, 0.0);
    let ink = lettering(text, point, height, align).into_iter().flatten();
    let (lo, hi) = ink.fold((lo, hi), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))));
    let (sin, cos) = angle.to_radians().sin_cos();
    [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(|p| P2(at.0 + p.0 * cos - p.1 * sin, at.1 + p.0 * sin + p.1 * cos))
}

fn read(m: &Model, sheet: Id, name: &str, value: Option<&Val>) -> Read {
    let kept = kept(m, sheet, name);
    let kind = kept.as_ref().map_or(schedule::Kind::Text, |k| k.kind);
    // A family's areas and volumes are in mm² and mm³, a schedule's in m² and m³.
    let family = matches!(kept.as_ref().map(|k| k.of), Ok(Of::TitleBlock | Of::TitleBlockType));
    let text = match value {
        Some(Val::Text(t)) => t.clone(),
        Some(Val::Number(x)) => match kind {
            schedule::Kind::Number | schedule::Kind::Text | schedule::Kind::Image => format!("{x}"),
            schedule::Kind::YesNo => shown(m, kind, &json!(*x != 0.0)),
            schedule::Kind::Area if family => shown(m, kind, &json!(x / 1e6)),
            schedule::Kind::Volume if family => shown(m, kind, &json!(x / 1e9)),
            _ => shown(m, kind, &json!(x)),
        },
        Some(Val::Currency(x)) => x.to_string(),
        Some(v @ Val::Choice { .. }) => super::super::said_choice(v),
        Some(Val::Empty) | None => String::new(),
    };
    Read { name: name.to_string(), text, lines: kept.as_ref().is_ok_and(|k| k.lines), of: kept.map(|k| k.of) }
}

/// `v` as it is typed and read back ([`cells::typed`]): in the project's units, without the unit's name.
fn shown(m: &Model, kind: schedule::Kind, v: &Value) -> String {
    let show = schedule::Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: false, signs: None, rounding: None };
    schedule::shown_style(show, kind, v)
}

/// What sets a value.
#[derive(Clone, Copy)]
enum By {
    /// `project_info {name}`, and one of its fields.
    ProjectField(&'static str),
    /// `project_info {params}`.
    ProjectParameter,
    /// `modify`, by the key of one of the sheet's [`SHEET_FIELDS`]: a schedule calls some of them otherwise.
    SheetField(&'static str),
    /// The sheet's, or the title block's, as a schedule's cell of it is written.
    Element(Id),
}

struct Kept {
    by: By,
    of: Of,
    kind: schedule::Kind,
    lines: bool,
}

/// Where what a label of the title block on `sheet` says of `name` is kept, found in the order [`values_on`] reads it; or
/// why it can't be typed.
fn kept(m: &Model, sheet: Id, name: &str) -> Result<Kept, &'static str> {
    let (tb, a) = m.title_block_on(sheet).ok_or(cells::NONE_HERE)?;
    let own = m.families.get(&a.family).and_then(|f| f.parameters.iter().find(|p| p.name == name));
    let project = m.parameters.get(name);
    if project.is_some_and(|p| p.read_only) {
        return Err(cells::DICTIONARY);
    }
    if let Some(p) = project {
        let is = |c: &str| p.categories.iter().any(|x| x == c);
        let kind = schedule::held(p.kind);
        let found = if is("titleblock") && own.is_some() {
            None
        } else if is("sheet") {
            Some((By::Element(sheet), if p.scope == Scope::Type { Of::SheetType } else { Of::Sheet }))
        } else if is("project") {
            Some((By::ProjectParameter, Of::Project))
        } else {
            None
        };
        if let Some((by, of)) = found {
            if kind == schedule::Kind::Image {
                return Err(PICTURE);
            }
            return Ok(Kept { by, of, kind, lines: kind == schedule::Kind::Text });
        }
    }
    let text = |by, of, lines| Ok(Kept { by, of, kind: schedule::Kind::Text, lines });
    if name == PROJECT_NAME {
        return text(By::ProjectField("name"), Of::Project, false);
    }
    if let Some((key, _)) = FIELDS.iter().find(|(_, n)| *n == name) {
        return text(By::ProjectField(key), Of::Project, *key == "address");
    }
    if SHEET.contains(&name) {
        let typed = SHEET_FIELDS.iter().find(|(n, key)| *n == name && *key != "scale");
        return typed.map_or(Err(cells::WORKED_OUT), |(_, key)| text(By::SheetField(key), Of::Sheet, false));
    }
    let p = own.ok_or(cells::NONE_HERE)?;
    if p.kind == Kind::Image {
        return Err(PICTURE);
    }
    cells::writable(m, tb, name)?;
    let of = if p.instance { Of::TitleBlock } else { Of::TitleBlockType };
    Ok(Kept { by: By::Element(tb), of, kind: schedule::of_family(p.kind), lines: p.kind == Kind::MultilineText })
}

/// Writes `value`, as it is typed over a label, in parameter `name` of the title block on `sheet`, where it is kept. An empty
/// text or null empties it.
pub(crate) fn set(s: &mut Session, sheet: Id, name: &str, value: &Value) -> Result<(), String> {
    let m = Arc::clone(&s.model);
    let Kept { by, of, kind, .. } = kept(&m, sheet, name)?;
    let given = |k: &str, v: Value| Value::Object(Map::from_iter([(k.to_string(), v)]));
    // A text the title block or the sheet has of its own stays empty when it is emptied: null would go back to the family's, and
    // is no value of a sheet's.
    let empties = match of {
        Of::TitleBlock | Of::TitleBlockType => true,
        Of::Sheet => !m.parameters.contains_key(name),
        Of::Project | Of::SheetType => false,
    };
    let typed = match cells::typed(&m, kind, value)? {
        Value::Null if kind == schedule::Kind::Text && empties => json!(""),
        v => v,
    };
    match by {
        By::ProjectField(key) => {
            let text = if typed.is_null() { json!("") } else { typed };
            crate::project_info::project_info(s, &given(key, text)).map(|_| ())
        }
        By::ProjectParameter => crate::project_info::project_info(s, &json!({"params": given(name, typed)})).map(|_| ()),
        By::SheetField(key) => {
            let mut p = given(key, typed);
            p["id"] = json!(sheet);
            cells::run(s, "modify", &p).map(|_| ())
        }
        By::Element(id) => cells::set(s, id, name, &typed),
    }
}

/// What the title block on `sheet` says, label by label, as `title_block {sheet}` answers it.
pub(crate) fn said(m: &Model, sheet: Id) -> Result<Value, String> {
    let labels = on(m, sheet)?;
    let read = |r: &Read| match r.of {
        Ok(of) => json!({"name": r.name, "value": r.text, "of": of.key()}),
        Err(why) => json!({"name": r.name, "value": r.text, "read_only": why}),
    };
    Ok(labels.iter().map(|l| json!({"text": l.text, "reads": l.reads.iter().map(read).collect::<Vec<_>>()})).collect())
}
