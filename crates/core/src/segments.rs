//! What a column's and a beam's type may be besides one section along its whole length: a stack of **segments**, each a plain
//! section or a steel one; a **finish** round a plain section; or a **family** of the project, drawn as it was modelled.
//!
//! The element stays one element, however many segments its type has: one id, one row in a schedule, one IFC product. What
//! draws, measures or cuts it asks for its *parts* ([`Model::member_parts`]): the element itself where its type is one
//! section, else a copy of it for each segment, standing only where that segment does and answering
//! [`Model::column_type`] and [`Model::run_type`] with that segment's section. So whatever is right for a column or a beam of
//! one section is right for each part, with no code of its own.
//!
//! A type's own width, depth, section, material and finish are its first segment's (a column's lowest, a beam's at its start);
//! `segments` holds the others in order. A segment's `length` is its own; 0, it takes what the others leave, shared where
//! several do, and where none is 0 the last one takes the rest. A column may hold the top of any segment but its last to a
//! level, or give it a length of its own ([`SegmentTop`]); its last ends where the column does.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::family::Category;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Column, ColumnType, Component, Element, Function, Layer, Model, Run, RunType, TOL, heading};

/// The most segments a type has.
pub const MAX_SEGMENTS: usize = 50;
/// The thickest finish, mm.
pub const MAX_FINISH: f64 = 1000.0;

/// The finish round a plain section, on every side of it: its thickness, mm, and what it is made of. It is never part of
/// the core: bars, the concrete's volume and its forms are the section's inside it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberFinish {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl MemberFinish {
    /// The layer it is on each side, as an instance's own composition would say it.
    fn layer(&self) -> Layer {
        Layer {
            id: Default::default(),
            guid: Default::default(),
            function: Function::Finish,
            material: self.material.clone(),
            thickness: self.thickness,
            variable: false,
            framed: false,
            demolished: false,
            new: false,
        }
    }
}

/// The family a column's or a beam's type is, and which of its types.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberFamily {
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
}

/// Where a column holds the top of one of its segments: `offset` mm over `level`, or, held to no level, the segment `height`
/// tall whatever its type says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentTop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Guid>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

pub(crate) fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// What a type, or a segment of one, is made as: the first thing its Type Properties ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Build {
    /// A rectangle or a circle, with a finish round it or none.
    #[default]
    Basic,
    /// A steel section.
    Steel,
    /// A family of the project, as it was modelled.
    Family,
}

/// A section as either kind of type has it.
#[derive(Clone, Copy, Debug)]
pub struct SectionOf<'a> {
    pub width: f64,
    pub depth: f64,
    pub round: bool,
    pub profile: Option<&'a crate::model::Profile>,
    pub material: &'a str,
    pub finish: Option<&'a MemberFinish>,
    pub length: f64,
    /// What the segment is called; empty, it goes by its number.
    pub name: &'a str,
}

/// What a column's and a beam's type have in common.
pub trait MemberType: Sized {
    fn section(&self) -> SectionOf<'_>;
    fn family(&self) -> Option<&MemberFamily>;
    /// The segments after the first.
    fn rest(&self) -> &[Self];

    fn build(&self) -> Build {
        match (self.family(), self.section().profile) {
            (Some(_), _) => Build::Family,
            (None, Some(_)) => Build::Steel,
            (None, None) => Build::Basic,
        }
    }

    /// Its segments, the first (itself) and the rest.
    fn all(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.rest())
    }

    /// Whether it is one section along its whole length with nothing round it: what a type was before it could be more.
    fn plain(&self) -> bool {
        self.family().is_none() && self.rest().is_empty() && self.section().finish.is_none()
    }
}

macro_rules! member_type {
    ($t:ty) => {
        impl MemberType for $t {
            fn section(&self) -> SectionOf<'_> {
                SectionOf {
                    width: self.width,
                    depth: self.depth,
                    round: self.round,
                    profile: self.profile.as_ref(),
                    material: &self.material,
                    finish: self.finish.as_ref(),
                    length: self.length,
                    name: &self.segment_name,
                }
            }
            fn family(&self) -> Option<&MemberFamily> {
                self.family.as_ref()
            }
            fn rest(&self) -> &[Self] {
                &self.segments
            }
        }
    };
}
member_type!(ColumnType);
member_type!(RunType);

/// Why `t`, `who`, can't be a type of a column or a beam, over what its sections' own checks say.
pub(crate) fn check<T: MemberType>(m: &Model, who: &str, t: &T, takes: bool, families: &[Category]) -> Result<(), String> {
    let first = t.section();
    for s in t.all().map(MemberType::section) {
        if s.name.chars().count() > crate::model::MAX_TEXT {
            return Err(format!("{who}: a segment's name is longer than {} characters", crate::model::MAX_TEXT));
        }
    }
    if !takes && !first.name.is_empty() {
        return Err(format!("{who}: only a column's and a beam's type has segments to name"));
    }
    if t.plain() && first.length == 0.0 {
        return Ok(());
    }
    if !takes {
        return Err(format!("{who}: only a column's and a beam's type has segments, a finish or a family"));
    }
    if let Some(f) = t.family() {
        if !t.rest().is_empty() || first.finish.is_some() || first.profile.is_some() || first.length != 0.0 {
            return Err(format!(
                "{who}: a type that is a family is as the family was modelled: it has no segments, finish or steel section"
            ));
        }
        let Some(made) = m.families.get(&f.family) else {
            return Err(format!("{who}: family `{}` isn't loaded in the project", f.family));
        };
        if !families.contains(&made.category) {
            return Err(format!(
                "{who}: family `{}` is no column or beam family of this kind; change its category in the Family Editor",
                f.family
            ));
        }
        if !made.types.contains_key(&f.type_name) {
            let there: Vec<&str> = made.types.keys().map(String::as_str).collect();
            return Err(format!("{who}: family `{}` has no type `{}`; it has {}", f.family, f.type_name, there.join(", ")));
        }
        return Ok(());
    }
    if t.rest().len() >= MAX_SEGMENTS {
        return Err(format!("{who}: a type has at most {MAX_SEGMENTS} segments"));
    }
    for (i, one) in t.all().enumerate() {
        let s = one.section();
        let who = if t.rest().is_empty() { who.to_string() } else { format!("{who} segment {}", i + 1) };
        if !(s.length.is_finite() && (0.0..=crate::model::MAX_COORD).contains(&s.length)) {
            return Err(format!("{who}: its length must be 0 (what the others leave) or more, got {}", s.length));
        }
        if i > 0 {
            if one.family().is_some() || !one.rest().is_empty() {
                return Err(format!("{who}: a segment is a plain or a steel section, with no family and no segments of its own"));
            }
            for (what, x) in [("width", s.width), ("depth", s.depth)] {
                if !(x.is_finite() && x > 0.0 && x <= crate::model::MAX_COORD) {
                    return Err(format!("{who}: its {what} must be over 0 mm, got {x}"));
                }
            }
            if s.round && s.depth != s.width {
                return Err(format!("{who}: a round section is as deep as it is wide ({} mm), not {} mm", s.width, s.depth));
            }
            if let Some(p) = s.profile {
                if p.shape.curb() {
                    return Err(format!("{who}: a {} section is a curb's", p.shape.word()));
                }
                p.check(&who, s.width, s.depth, s.round)?;
            }
            known(m, &who, s.material)?;
        }
        if let Some(f) = s.finish {
            if s.profile.is_some() {
                return Err(format!("{who}: a finish goes round a plain section, not a steel one"));
            }
            if !(f.thickness.is_finite() && f.thickness > 0.0 && f.thickness <= MAX_FINISH) {
                return Err(format!("{who}: its finish must be over 0 and up to {MAX_FINISH} mm thick, got {}", f.thickness));
            }
            known(m, &who, &f.material)?;
        }
    }
    Ok(())
}

/// Why column `c`, `who`, can't hold its segments' tops as it says, if it can't.
pub(crate) fn check_tops(m: &Model, who: &str, e: &Element, c: &Column) -> Result<(), String> {
    if c.segment_tops.is_empty() {
        return Ok(());
    }
    if matches!(e, Element::Footing(_)) {
        return Err(format!("{who}: a footing has no segments"));
    }
    if c.segment_tops.len() > MAX_SEGMENTS {
        return Err(format!("{who}: it holds the tops of more than {MAX_SEGMENTS} segments"));
    }
    for (i, top) in c.segment_tops.iter().enumerate() {
        let Some(top) = top else { continue };
        let who = format!("{who} segment {}", i + 1);
        if let Some(l) = top.level
            && m.level(l).is_none()
        {
            return Err(format!("{who}: its top level {} doesn't exist", m.shown(l)));
        }
        if !(top.offset.is_finite() && top.offset.abs() <= crate::model::MAX_COORD) {
            return Err(format!("{who}: its top offset is not a height, got {}", top.offset));
        }
        if let Some(h) = top.height
            && !(h.is_finite() && h > 0.0 && h <= crate::model::MAX_COORD)
        {
            return Err(format!("{who}: its height must be over 0 mm, got {h}"));
        }
    }
    Ok(())
}

/// The names a type's finish and family hold of library entries.
pub(crate) fn names(finish: &mut Option<MemberFinish>, family: &mut Option<MemberFamily>, f: &mut crate::names::Sink) {
    if let Some(MemberFinish { thickness: _, material }) = finish {
        crate::names::material(material, crate::names::Slot::on("finish"), f);
    }
    if let Some(MemberFamily { family, type_name }) = family {
        crate::library::family_and_type(family, type_name, &mut |k, n| f(crate::names::Slot::on("family"), k, n));
    }
}

/// `type`'s params with the first of its `segments` in them, as the type's own section; none where it gives no segments.
pub(crate) fn first_of(c: &str, p: &Value, cat: &str) -> Result<Option<Value>, String> {
    if !matches!(cat, "column" | "structuralcolumn" | "beam") {
        return match p.get("segments").or(p.get("finish")) {
            Some(v) if !v.is_null() && cat == "footing" => Err(format!("{c}: a footing's type has no segments and no finish")),
            _ => Ok(None),
        };
    }
    let rows = match p.get("segments") {
        Some(Value::Array(rows)) => rows,
        None | Some(Value::Null) => return Ok(None),
        Some(v) => return Err(format!("{c}: `segments` is a list of sections, or null for one, got {v}")),
    };
    if rows.is_empty() || rows.len() > MAX_SEGMENTS {
        return Err(format!("{c}: a type has 1 to {MAX_SEGMENTS} `segments`, got {}", rows.len()));
    }
    let mut out = p.clone();
    let Some(own) = out.as_object_mut() else { return Ok(None) };
    if let Some(k) = SECTION.iter().filter(|k| **k != "name").find(|k| own.get(**k).is_some_and(|v| !v.is_null())) {
        return Err(format!("{c}: with `segments`, each segment has its own `{k}`: give it there"));
    }
    if own.get("family").is_some_and(|v| !v.is_null()) {
        return Err(format!("{c}: a type that is a family has no segments: it is as the family was modelled"));
    }
    own.insert("family".into(), Value::Null);
    // What the first segment doesn't say it hasn't got, whatever the type had.
    for k in ["round", "finish", "material", "length", "segment_name"] {
        own.insert(k.into(), Value::Null);
    }
    for (i, row) in rows.iter().enumerate() {
        crate::commands::only(c, row, &SECTION).map_err(|e| format!("{e} (segment {})", i + 1))?;
    }
    for (k, v) in rows.first().and_then(Value::as_object).into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        // `name` is the type's: the segment's own is beside it.
        own.insert(if k == "name" { "segment_name".into() } else { k.clone() }, v.clone());
    }
    for (k, v) in [("round", json!(false)), ("length", json!(0.0))] {
        if own.get(k).is_some_and(Value::is_null) {
            own.insert(k.into(), v);
        }
    }
    Ok(Some(out))
}

/// What a segment, as `type` takes it, may say.
const SECTION: [&str; 14] = [
    "width",
    "depth",
    "round",
    "profile",
    "shape",
    "web",
    "flange",
    "thickness",
    "radius",
    "turned",
    "material",
    "finish",
    "length",
    "name",
];

/// What `type`'s params make a column's or a beam's type, over what `name` is already, besides its own section.
#[derive(Default)]
pub(crate) struct MadeOf {
    pub finish: Option<MemberFinish>,
    pub family: Option<MemberFamily>,
    pub length: f64,
    /// What its first segment is called.
    pub name: String,
    pub columns: Vec<ColumnType>,
    pub runs: Vec<RunType>,
    /// The box round its family, across and deep: the size the type is listed with.
    pub size: Option<(f64, f64)>,
}

fn finish_of(c: &str, p: &Value, old: Option<MemberFinish>) -> Result<Option<MemberFinish>, String> {
    match p.get("finish") {
        None => Ok(old),
        Some(Value::Null) => Ok(None),
        Some(v) => {
            let f: MemberFinish =
                serde_json::from_value(v.clone()).map_err(|e| format!("{c}: `finish` is {{thickness, material?}} or null: {e}"))?;
            Ok(Some(f).filter(|f| f.thickness != 0.0))
        }
    }
}

fn length_of(c: &str, p: &Value, old: f64) -> Result<f64, String> {
    Ok(crate::commands::num(c, p, "length")?.unwrap_or(old))
}

/// A segment's name as `key` of `p` gives it: null takes it away.
fn name_of(c: &str, p: &Value, key: &str, old: String) -> Result<String, String> {
    match p.get(key) {
        None => Ok(old),
        Some(Value::Null) => Ok(String::new()),
        Some(_) => Ok(crate::commands::string(c, p, key)?.unwrap_or_default().trim().to_string()),
    }
}

pub(crate) fn made_of(c: &str, m: &Model, p: &Value, cat: &str, name: &str) -> Result<MadeOf, String> {
    let column = match cat {
        "column" => m.types.column.get(name),
        "structuralcolumn" => m.types.structural_column.get(name),
        "beam" => None,
        _ => return Ok(MadeOf::default()),
    };
    let run = if cat == "beam" { m.types.runs.get("beam").and_then(|t| t.get(name)) } else { None };
    let mut out = match (column, run) {
        (Some(t), _) => MadeOf {
            finish: t.finish.clone(),
            family: t.family.clone(),
            length: t.length,
            name: t.segment_name.clone(),
            columns: t.segments.clone(),
            ..MadeOf::default()
        },
        (_, Some(t)) => MadeOf {
            finish: t.finish.clone(),
            family: t.family.clone(),
            length: t.length,
            name: t.segment_name.clone(),
            runs: t.segments.clone(),
            ..MadeOf::default()
        },
        _ => MadeOf::default(),
    };
    let said = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    // The kind it is asked to be takes away what only another kind has.
    if said("family") {
        let v = p.get("family").unwrap_or(&Value::Null);
        let (family, type_name) = match v {
            Value::String(s) => (s.clone(), None),
            _ => {
                crate::commands::only(c, v, &["family", "type"])?;
                (crate::commands::string(c, v, "family")?.unwrap_or_default(), crate::commands::string(c, v, "type")?)
            }
        };
        let made = m.families.get(&family).ok_or_else(|| format!("{c}: family `{family}` isn't loaded in the project"))?;
        let type_name = type_name.or_else(|| made.types.keys().next().cloned()).unwrap_or_default();
        out = MadeOf { family: Some(MemberFamily { family, type_name }), ..MadeOf::default() };
        out.size = out.family.as_ref().and_then(|f| family_size(m, f, cat == "beam"));
        return Ok(out);
    }
    if p.get("family").is_some_and(Value::is_null) || said("profile") || said("shape") {
        out.family = None;
    }
    out.finish =
        finish_of(c, p, out.finish.filter(|_| !said("profile") && (!said("shape") || p["shape"] == "rectangle" || p["shape"] == "round")))?;
    out.length = length_of(c, p, out.length)?;
    out.name = name_of(c, p, "segment_name", out.name)?;
    match p.get("segments") {
        Some(Value::Null) => {
            (out.columns, out.runs, out.length, out.name) = (Vec::new(), Vec::new(), 0.0, String::new());
        }
        Some(Value::Array(rows)) => {
            let rest: Vec<ColumnType> = rows
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, row)| segment_of(c, m, row).map_err(|e| format!("{e} (segment {})", i + 1)))
                .collect::<Result<_, _>>()?;
            if cat == "beam" {
                out.runs = rest.into_iter().map(run_segment).collect();
            } else {
                out.columns = rest;
            }
        }
        _ => {}
    }
    Ok(out)
}

/// A segment from what `type` gives of it.
fn segment_of(c: &str, m: &Model, p: &Value) -> Result<ColumnType, String> {
    use crate::commands::{num, string};
    let named = p.get("profile").and_then(Value::as_str).and_then(|n| m.steel_section(n));
    let section = crate::commands::steel(c, named, p, "column", None)?;
    let steel = matches!(section, crate::commands::Steel::Catalogue(..));
    let (width, depth) = section.size(num(c, p, "width")?, num(c, p, "depth")?);
    let width = width.ok_or_else(|| format!("{c}: a segment needs its `width`, or a `profile`"))?;
    let round = match section.round() {
        Some(r) => r,
        None => crate::commands::flag(c, p, "round")?,
    };
    let depth = if round { width } else { depth.unwrap_or(width) };
    let material = match string(c, p, "material")? {
        Some(x) => x,
        None if steel => crate::commands::steel_material(&m.language, &m.materials).unwrap_or_default(),
        None => String::new(),
    };
    Ok(ColumnType {
        width,
        depth,
        round,
        profile: section.profile(None, (width, depth)),
        material,
        finish: finish_of(c, p, None)?,
        length: length_of(c, p, 0.0)?,
        segment_name: name_of(c, p, "name", String::new())?,
        ..ColumnType::default()
    })
}

/// A column's segment as a beam's.
pub(crate) fn run_segment(t: ColumnType) -> RunType {
    let ColumnType { width, depth, round, profile, material, finish, family, length, segment_name, segments, above_cut: _ } = t;
    let segments = segments.into_iter().map(run_segment).collect();
    RunType { width, depth, round, profile, material, finish, family, length, segment_name, segments, ..RunType::default() }
}

/// The box round family `f` as it was modelled: a column's across and deep, a beam's across its run and its height.
fn family_size(m: &Model, f: &MemberFamily, beam: bool) -> Option<(f64, f64)> {
    let family = m.families.get(&f.family)?;
    let level = m.levels().first().map(|l| m.guid(l.0))?;
    let c = placed(f, level, P2(0.0, 0.0), 0.0, 0.0, None, BTreeMap::new());
    let values = m.component_values(family, &c).ok()?;
    let pieces = family.pieces(&values).ok()?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in pieces.iter().flat_map(|p| p.tris.iter().flatten()) {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k]));
        }
    }
    let size = |k: usize| Some(((hi[k] - lo[k]) * 1e3).round() / 1e3).filter(|x| x.is_finite() && *x > 0.0);
    if beam { Some((size(1)?, size(2)?)) } else { Some((size(0)?, size(1)?)) }
}

/// A component of family `f` standing at `at`.
fn placed(
    f: &MemberFamily,
    level: Guid,
    at: P2,
    angle: f64,
    offset: f64,
    tilt: Option<[[f64; 3]; 2]>,
    params: BTreeMap<String, Value>,
) -> Component {
    Component {
        adaptive: None,
        family: f.family.clone(),
        type_name: f.type_name.clone(),
        level,
        at,
        angle,
        offset,
        mirrored: false,
        tilt,
        params,
        host: None,
        panel: None,
        void_cuts: Vec::new(),
        top_level: None,
        top_offset: 0.0,
        face_paint: Vec::new(),
        fitting: None,
        in_box: None,
        hangs: None,
    }
}

fn known(m: &Model, who: &str, material: &str) -> Result<(), String> {
    if material.is_empty() || m.materials.contains_key(material) {
        return Ok(());
    }
    Err(format!("{who}: material `{material}` isn't in the library; add it with `material`"))
}

/// Where segments of `lengths` (0, what the others leave) start and end between `from` and `to`: one more than there are
/// segments, never going back. `held` says where a segment's end is held whatever its length (none, by its length); it has a
/// place for each segment, the last one's never read. Between two held places the segments are laid from the first up; what
/// doesn't fit is cut short at the far one, so a segment a level leaves no room for has none.
pub fn joints(from: f64, to: f64, lengths: &[f64], held: &[Option<f64>]) -> Vec<f64> {
    let n = lengths.len();
    let mut out = vec![from; n + 1];
    if n == 0 {
        return out;
    }
    let to = to.max(from);
    let mut start = 0;
    while start < n {
        let low = out[start];
        // The next held place at or after this segment's end.
        let end = (start + 1..n).find(|j| held.get(j - 1).copied().flatten().is_some()).unwrap_or(n);
        let high = if end == n { to } else { held.get(end - 1).copied().flatten().unwrap_or(to).clamp(low, to) };
        let own = |i: usize| lengths.get(i).copied().filter(|l| l.is_finite()).unwrap_or(0.0).max(0.0);
        let free = (start..end).filter(|i| own(*i) == 0.0).count();
        let fixed: f64 = (start..end).map(own).sum();
        let share = if free > 0 { ((high - low - fixed) / free as f64).max(0.0) } else { 0.0 };
        let mut at = low;
        for i in start..end {
            at = (at + if own(i) == 0.0 { share } else { own(i) }).min(high);
            out[i + 1] = at;
        }
        out[end] = high;
        start = end;
    }
    out
}

impl Column {
    /// What it says of segment `i`'s top.
    pub fn segment_top(&self, i: usize) -> Option<&SegmentTop> {
        self.segment_tops.get(i).and_then(Option::as_ref)
    }
}

impl Model {
    /// How many segments element `e`'s type has: 1 for anything of one section.
    pub fn segment_count(&self, e: &Element) -> usize {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => self.column_type(e).map_or(1, |t| 1 + t.segments.len()),
            Element::Beam(_) => self.run_type(e).map_or(1, |t| 1 + t.segments.len()),
            _ => 1,
        }
    }

    /// What the segments of element `e`'s type are called, in order; empty for one that goes by its number.
    pub fn segment_names(&self, e: &Element) -> Vec<String> {
        fn of<T: MemberType>(t: &T) -> Vec<String> {
            t.all().map(|s| s.section().name.to_string()).collect()
        }
        self.column_type(e).map(of).or_else(|| self.run_type(e).map(of)).unwrap_or_default()
    }

    /// The box a column's sections fill between them, across and deep, and whether it is round: every one of its segments is.
    pub fn column_size(&self, e: &Element) -> Option<(f64, f64, bool)> {
        let t = self.column_type(e)?;
        let (w, d) = t.all().fold((0.0_f64, 0.0_f64), |(w, d), s| (w.max(s.width), d.max(s.depth)));
        Some((w, d, t.all().all(|s| s.round)))
    }

    /// The heights column `e`'s segments meet at, its base first and its top last.
    pub fn column_joints(&self, e: &Element) -> Vec<f64> {
        let (bottom, top) = self.column_span(e);
        let (Some(c), Some(t)) = (e.column(), self.column_type(e)) else { return vec![bottom, top] };
        if c.segment.is_some() || t.segments.is_empty() {
            return vec![bottom, top];
        }
        let own = |i: usize| c.segment_top(i).filter(|s| s.level.is_none()).and_then(|s| s.height);
        let lengths: Vec<f64> = t.all().enumerate().map(|(i, s)| own(i).unwrap_or(s.length)).collect();
        let held: Vec<Option<f64>> =
            (0..lengths.len()).map(|i| c.segment_top(i).and_then(|s| Some(self.elevation(s.level?) + s.offset))).collect();
        joints(bottom, top, &lengths, &held)
    }

    /// How far along beam `e`'s line its segments meet, from 0 to its length, mm.
    pub fn beam_joints(&self, e: &Element) -> Vec<f64> {
        let length = self.member_length(e);
        match self.run_type(e) {
            Some(t) if !t.segments.is_empty() && matches!(e, Element::Beam(r) if r.segment.is_none()) => {
                let lengths: Vec<f64> = t.all().map(|s| s.length).collect();
                joints(0.0, length, &lengths, &[])
            }
            _ => vec![0.0, length],
        }
    }

    /// Element `e` as what draws, cuts and measures it takes it: itself where its type is one section, else a copy for each
    /// segment that has any length, from a column's base up or from a beam's start on.
    pub fn member_parts<'a>(&self, e: &'a Element) -> Vec<Cow<'a, Element>> {
        if self.segment_count(e) < 2 {
            return vec![Cow::Borrowed(e)];
        }
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                let parts = self.column_parts(e, c);
                let of = |c: Column| if matches!(e, Element::Column(_)) { Element::Column(c) } else { Element::StructuralColumn(c) };
                parts.into_iter().map(|c| Cow::Owned(of(c))).collect()
            }
            Element::Beam(r) => self.beam_parts(e, r).into_iter().map(|r| Cow::Owned(Element::Beam(r))).collect(),
            _ => vec![Cow::Borrowed(e)],
        }
    }

    fn column_parts(&self, e: &Element, c: &Column) -> Vec<Column> {
        let at = self.column_joints(e);
        let last = at.len().saturating_sub(2);
        let level = self.elevation(c.level);
        let (foot, lean) = (at.first().copied().unwrap_or(0.0), c.lean());
        let spans: Vec<(usize, f64, f64)> =
            at.windows(2).enumerate().filter_map(|(i, w)| Some((i, *w.first()?, *w.get(1)?))).filter(|(_, a, b)| b - a > TOL).collect();
        spans
            .into_iter()
            .map(|(i, a, b)| Column {
                segment: u16::try_from(i).ok(),
                // On the whole's line, which it leans along; where two segments meet both are cut level.
                at: c.at + lean * (a - foot),
                slant: crate::member_shape::Slant {
                    base: c.slant.base.filter(|_| i == 0),
                    top: c.slant.top.filter(|_| i == last),
                    ..c.slant
                },
                base_offset: a - level,
                top_level: None,
                top_offset: 0.0,
                height: b - a,
                attach_base: c.attach_base.filter(|_| i == 0),
                attach_top: c.attach_top.filter(|_| i == last),
                segment_tops: Vec::new(),
                imported: None,
                ..c.clone()
            })
            .collect()
    }

    fn beam_parts(&self, e: &Element, r: &Run) -> Vec<Run> {
        let at = self.beam_joints(e);
        let length = at.last().copied().unwrap_or(0.0);
        if length <= TOL {
            return Vec::new();
        }
        let last = at.len().saturating_sub(2);
        let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
        let (from, to) = ([r.start.0, r.start.1, z0], [r.end.0, r.end.1, z1]);
        let place = |s: f64| {
            let q = crate::member_axis::arc_point(from, to, r.curve.bow, s / length).unwrap_or(from);
            (P2(q[0], q[1]), q[2])
        };
        let curve = |i: usize, share: f64| {
            // Where two segments of one that bows or is cut its own way meet, both are square to its line.
            let own = |cut: Option<crate::member_axis::Cut>, mine: bool| {
                if mine || r.curve.is_plain() { cut } else { Some(crate::member_axis::Cut::Square) }
            };
            let bow = r.curve.bow.map(|b| crate::member_axis::Bow { turn: b.turn * share, ..b });
            crate::member_shape::Curve { bow, start: own(r.curve.start, i == 0), end: own(r.curve.end, i == last) }
        };
        at.windows(2)
            .enumerate()
            .filter_map(|(i, w)| Some((i, *w.first()?, *w.get(1)?)))
            .filter(|(_, a, b)| b - a > TOL)
            .map(|(i, a, b)| {
                let ((start, from), (end, to)) = (place(a), place(b));
                Run {
                    segment: u16::try_from(i).ok(),
                    start,
                    end,
                    offset: from,
                    // A piece of an arch climbs, whatever its two ends are at.
                    end_offset: (r.end_offset.is_some() || r.curve.bow.is_some_and(|b| b.upright)).then_some(to),
                    curve: curve(i, (b - a) / length),
                    start_extension: if i == 0 { r.start_extension } else { 0.0 },
                    end_extension: if i == last { r.end_extension } else { 0.0 },
                    imported: None,
                    ..r.clone()
                }
            })
            .collect()
    }

    /// Column `e` as its part at height `z`: itself where its type is one section; none where none of its segments is there.
    pub fn column_part_at<'a>(&self, e: &'a Element, z: f64) -> Option<Cow<'a, Element>> {
        self.member_parts(e).into_iter().find(|p| self.column_spans(p, z))
    }

    /// The holes of column `e`'s section at height `z`: a stacked one's, its segment's there.
    pub fn column_holes_at(&self, e: &Element, z: f64) -> Vec<Vec<P2>> {
        if self.is_shaped(e) {
            return self.member_holes_at(e, z);
        }
        if self.segment_count(e) < 2 {
            return self.column_holes(e);
        }
        self.column_part_at(e, z).map_or_else(Vec::new, |p| self.column_holes(&p))
    }

    /// Which ends of part `e` of a beam are the beam's own: a segment's others only meet the next segment.
    pub(crate) fn own_ends(&self, e: &Element) -> [bool; 2] {
        match (e.run().and_then(|r| r.segment), self.types.runs.get(e.category())) {
            (Some(i), Some(types)) => {
                let last = e.run().and_then(|r| types.get(&r.type_name)).map_or(0, |t| t.segments.len());
                [i == 0, usize::from(i) >= last]
            }
            _ => [true, true],
        }
    }

    /// The finish of element `e`'s type (a part's, its segment's) as layers on one side, or none.
    pub(crate) fn type_finish(&self, e: &Element) -> Option<Layer> {
        let finish = match e {
            Element::Column(_) | Element::StructuralColumn(_) => self.column_type(e)?.finish.as_ref(),
            Element::Beam(_) => self.run_type(e)?.finish.as_ref(),
            _ => None,
        }?;
        (finish.thickness > 0.0).then(|| finish.layer())
    }

    /// The family element `e`'s type is, placed where the element stands, as a component would be: what draws it. A column's
    /// stands on its base and a beam's runs from its start along its x. It is as it was modelled, but that a family with a
    /// `Height` (a column's) or a `Length` (a beam's) is as tall or as long as the element. None for any other type.
    pub fn member_family(&self, e: &Element) -> Option<Component> {
        let of = match e {
            Element::Column(_) | Element::StructuralColumn(_) => self.column_type(e)?.family.as_ref(),
            Element::Beam(_) => self.run_type(e)?.family.as_ref(),
            _ => None,
        }?;
        let family = self.families.get(&of.family)?;
        let (level, at, angle, offset, tilt, name, reach) = match e {
            Element::Beam(r) => {
                let base = self.elevation(r.level);
                let (z0, z1) = (base + r.offset, base + r.end_offset.unwrap_or(r.offset));
                let way = r.end - r.start;
                let plan = way.length();
                let long = plan.hypot(z1 - z0);
                let angle = way.1.atan2(way.0).to_degrees();
                // Down or up its slope, its x along the beam's line and its z square to it.
                let tilt = ((z1 - z0).abs() > TOL && long > TOL).then(|| {
                    let (c, s) = (plan / long, (z1 - z0) / long);
                    [[c, 0.0, s], [-s, 0.0, c]]
                });
                (r.level, r.start, angle, r.offset, tilt, crate::family::options::LENGTH, long)
            }
            _ => {
                let c = e.column()?;
                let (bottom, top) = self.column_span(e);
                (c.level, c.at, c.angle, bottom - self.elevation(c.level), None, crate::family::HEIGHT, top - bottom)
            }
        };
        let mut params = BTreeMap::new();
        let sized = |p: &crate::family::Parameter| p.name == name && p.formula.is_none();
        if reach > TOL && family.parameters.iter().any(sized) {
            params.insert(name.to_string(), json!((reach * 1e6).round() / 1e6));
        }
        let made = |params| placed(of, level, at, angle, offset, tilt, params);
        let own = made(params);
        // One that can't be built that long is drawn as it was modelled.
        let builds = own.params.is_empty() || self.component_values(family, &own).and_then(|v| family.pieces(&v)).is_ok();
        Some(if builds { own } else { made(BTreeMap::new()) })
    }

    /// Whether element `e` is drawn as a family, by its type.
    pub fn is_member_family(&self, e: &Element) -> bool {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => self.column_type(e).is_some_and(|t| t.family.is_some()),
            Element::Beam(_) => self.run_type(e).is_some_and(|t| t.family.is_some()),
            _ => false,
        }
    }

    /// The solids of the family element `e`'s type is, where it stands.
    pub(crate) fn member_family_pieces(&self, e: &Element) -> Vec<crate::family::Piece> {
        let Some(c) = self.member_family(e) else { return Vec::new() };
        crate::component_geometry::Components::new(self).pieces(&c)
    }

    /// What the family element `e`'s type is covers in plan: the outline round all of it.
    pub(crate) fn member_family_outline(&self, e: &Element) -> Vec<P2> {
        let points: Vec<P2> = self.member_family_pieces(e).iter().flat_map(|p| p.tris.iter().flatten().map(|q| P2(q[0], q[1]))).collect();
        geom::hull(points)
    }

    /// Whether element `e`'s type is more than one section along its length: segments, a finish or a family.
    pub fn is_built_up(&self, e: &Element) -> bool {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => self.column_type(e).is_some_and(|t| !t.plain()),
            Element::Beam(_) => self.run_type(e).is_some_and(|t| !t.plain()),
            _ => false,
        }
    }

    /// The outline round every segment of column `e`, where its type has several.
    pub(crate) fn stacked_outline(&self, e: &Element) -> Option<Vec<P2>> {
        let (c, t) = (e.column()?, self.column_type(e)?);
        if c.segment.is_some() || t.segments.is_empty() {
            return None;
        }
        let u = heading(c.angle);
        let mut points = Vec::new();
        for s in t.all() {
            let (w, d) = (s.width / 2.0, s.depth / 2.0);
            if s.round {
                points.extend((0..24).map(|i| c.at + heading(f64::from(i) * 15.0) * w));
            } else {
                points.extend([(-w, -d), (w, -d), (w, d), (-w, d)].map(|(x, y)| c.at + u * x + u.perp() * y));
            }
        }
        Some(geom::hull(points))
    }

    /// Column `e`'s segments as its JSON gives them: each one's number, its bottom and top, and what holds its top.
    pub(crate) fn segments_json(&self, e: &Element) -> Option<Value> {
        if self.segment_count(e) < 2 {
            return None;
        }
        let at = if e.column().is_some() { self.column_joints(e) } else { self.beam_joints(e) };
        let round = |x: f64| (x * 1e3).round() / 1e3;
        let section = |i: usize| -> Option<SectionOf<'_>> {
            match e {
                Element::Beam(_) => self.run_type(e)?.all().nth(i).map(MemberType::section),
                _ => self.column_type(e)?.all().nth(i).map(MemberType::section),
            }
        };
        let rows: Vec<Value> = at
            .windows(2)
            .enumerate()
            .filter_map(|(i, w)| Some((i, *w.first()?, *w.get(1)?, section(i)?)))
            .map(|(i, a, b, s)| {
                let mut row = json!({"segment": i + 1, "from": round(a), "to": round(b), "length": round(b - a),
                    "width": s.width, "depth": s.depth});
                if !s.name.is_empty() {
                    row["name"] = json!(s.name);
                }
                if let Some(p) = s.profile {
                    row["profile"] = json!(p.name);
                }
                if !s.material.is_empty() {
                    row["material"] = json!(s.material);
                }
                if let Some(top) = e.column().and_then(|c| c.segment_top(i)) {
                    row["top"] = json!(top);
                }
                row
            })
            .collect();
        Some(json!(rows))
    }
}

/// The families a column type may be (an architectural column's and a structural one's alike), and a beam type.
pub const COLUMN_FAMILIES: [Category; 2] = [Category::StructuralColumn, Category::Column];
pub const BEAM_FAMILIES: [Category; 1] = [Category::Beam];

#[cfg(test)]
mod tests {
    use super::joints;

    #[test]
    fn segments_share_what_the_fixed_ones_leave() {
        assert_eq!(joints(0.0, 3000.0, &[0.0], &[]), [0.0, 3000.0]);
        assert_eq!(joints(0.0, 3000.0, &[1000.0, 0.0], &[]), [0.0, 1000.0, 3000.0]);
        assert_eq!(joints(0.0, 3000.0, &[0.0, 1000.0, 0.0], &[]), [0.0, 1000.0, 2000.0, 3000.0]);
        // None takes the rest: the last does.
        assert_eq!(joints(0.0, 3000.0, &[1000.0, 500.0], &[]), [0.0, 1000.0, 3000.0]);
        // Longer than there is room for: cut short, never past the end.
        assert_eq!(joints(0.0, 1500.0, &[1000.0, 1000.0, 0.0], &[]), [0.0, 1000.0, 1500.0, 1500.0]);
    }

    #[test]
    fn a_held_joint_stands_whatever_the_lengths_say() {
        assert_eq!(joints(0.0, 9000.0, &[1000.0, 1000.0, 0.0], &[Some(3000.0), Some(6000.0), None]), [0.0, 3000.0, 6000.0, 9000.0]);
        // Above a held joint the lengths go on from it.
        assert_eq!(joints(0.0, 9000.0, &[1000.0, 2000.0, 0.0], &[Some(3000.0), None, None]), [0.0, 3000.0, 5000.0, 9000.0]);
        // One held under the base or over the top keeps inside.
        assert_eq!(joints(100.0, 900.0, &[0.0, 0.0], &[Some(-50.0), None]), [100.0, 100.0, 900.0]);
        assert_eq!(joints(100.0, 900.0, &[0.0, 0.0], &[Some(5000.0), None]), [100.0, 900.0, 900.0]);
    }
}
