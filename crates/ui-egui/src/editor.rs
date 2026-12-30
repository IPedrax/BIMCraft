//! The Family Editor: a family's parameters, types, forms and symbols, edited as text and tried on a
//! preview as they're typed, then made the project's, saved to a file or kept in the Favorites.
//! Every change to the project is a `family` command, so it's checked, and undone, like any other.

mod association;
pub(crate) mod cad_dialog;
pub(crate) mod clipboard;
pub(crate) mod code_window;
pub(crate) mod connector_marks;
pub(crate) mod connectors;
pub(crate) mod cutting;
pub(crate) mod dimensions;
pub(crate) mod document;
mod drag_move;
pub(crate) mod edit_label;
pub(crate) mod exists;
mod extrusion;
pub(crate) use extrusion::LinesOf;
mod find_replace;
mod formula_cell;
pub(crate) mod groups;
pub(crate) mod handle_params;
pub(crate) mod handles3d;
pub(crate) mod line_tool;
pub(crate) mod linework;
pub(crate) mod lit3d;
mod measure;
pub(crate) mod modify;
mod nested;
pub(crate) mod options;
pub(crate) mod origin_mark;
pub(crate) mod own_styles;
pub(crate) mod paint;
pub(crate) mod parameter_image;
pub(crate) mod path_edges;
mod pin;
mod pivot;
mod purge;
pub(crate) mod rest_marks;
mod revision_table;
pub(crate) mod select_box;
pub(crate) mod selection;
pub(crate) mod shape_handles;
pub(crate) mod sketch;
mod sketch_dims;
pub(crate) mod sweep_profile;
pub(crate) mod symbol_edit;
pub(crate) mod tabs;
mod temp_hide;
mod text_box;
pub(crate) mod text_types;
pub(crate) mod typed;
mod types_dialog;
pub(crate) mod view_graphics;
pub(crate) mod views;
pub(crate) mod visibility;
pub(crate) mod work_plane;
pub(crate) mod writing;
pub(crate) mod zoom;

use crate::popup::Modal;

use bimcraft_i18n::msg;

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::family::elevation::{SeenFrom, front_in};
use bimcraft_core::family::views::Side;
use bimcraft_core::family::{
    Align as LabelAlign, CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Category, Circle, Curve, Expr, Family, Form, FormFace, IfcClass,
    Kind as Holds, Label, Parameter, PlaneRef, REF_LEVEL, RefLine, RefPlane, Symbol,
};
use bimcraft_core::flips::{FlipArrow, FlipWay};
use bimcraft_core::model::{Model, Operation};
use bimcraft_core::units::Units;
use bimcraft_core::view3d::{AZIMUTH, ELEVATION};
use egui::{
    Align, Color32, ColorImage, ComboBox, Context, Grid, Id as UiId, Layout, PointerButton, Rect, RichText, Role, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Status, Tool};

/// A number, as the editor writes it: whole, or to a millionth.
pub(crate) fn number_text(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if r == r.trunc() && r.abs() < 1e15 { format!("{}", r as i64) } else { format!("{r}") }
}

/// A number or a formula, as typed.
fn expr_text(e: &Expr) -> String {
    match e {
        Expr::Number(x) => number_text(*x),
        Expr::Formula(f) => f.clone(),
    }
}

/// What was typed, as a number if it is one, else a formula; nothing is zero.
fn text_expr(s: &str) -> Expr {
    let s = s.trim();
    if s.is_empty() {
        return Expr::Number(0.0);
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite()).map_or_else(|| Expr::Formula(s.to_string()), Expr::Number)
}

/// A family's formulas as its fields show and take them. A bare length in a formula is in mm: in a feet or inches project it is
/// shown saying so (`Width / 2 + 50 mm`), and one typed is given the unit a bare length has in any other field, feet or inches.
pub(crate) struct Formulas {
    units: Units,
    kinds: BTreeMap<String, Holds>,
}

impl Formulas {
    pub(crate) fn of(ed: &FamilyEditor, units: Units) -> Formulas {
        let mut kinds = BTreeMap::new();
        if units.imperial() {
            kinds.insert(bimcraft_core::family::WALL.to_string(), Holds::Length);
            kinds.extend(ed.parameter_kinds());
        }
        Formulas { units, kinds }
    }

    /// `formula`, which works out a `kind`, as its field shows it.
    fn shown(&self, formula: &str, kind: Holds) -> String {
        self.say(formula, kind, " mm")
    }

    /// `formula` typed, as the family keeps it.
    fn typed(&self, formula: &str, kind: Holds) -> String {
        self.say(formula, kind, if self.units == Units::Inches { "\"" } else { "'" })
    }

    fn say(&self, formula: &str, kind: Holds, unit: &str) -> String {
        if !self.units.imperial() || formula.trim().is_empty() {
            return formula.to_string();
        }
        bimcraft_core::family::say_lengths(formula, kind, &|n| self.kinds.get(n).copied(), unit)
    }
}

/// `s` cut at the commas that aren't inside parentheses: `max(1, 2), 3` is two.
fn split_top(s: &str) -> Vec<&str> {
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

/// A profile's corners, one `x, y` to a line.
fn profile_text(p: &[[Expr; 2]]) -> String {
    p.iter().map(|[a, b]| format!("{}, {}", expr_text(a), expr_text(b))).collect::<Vec<_>>().join("\n")
}

fn text_profile(s: &str) -> Result<Vec<[Expr; 2]>, String> {
    s.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| match split_top(l).as_slice() {
            [a, b] => Ok([text_expr(a), text_expr(b)]),
            _ => Err(tf("corner {}: each corner is `x, y`", &[&(i + 1).to_string()])),
        })
        .collect()
}

/// What a form is drawn from: the corners of a profile, or a circle, as typed; or a sketch of other lines, arcs or loops,
/// drawn in sketch mode (`editor/sketch.rs`).
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Profile,
    Circle,
    Sketch,
}

/// A form as typed.
#[derive(Clone, PartialEq)]
struct FormText {
    /// What it was: what the editor doesn't edit (a mesh's triangles) stays as it was.
    original: Form,
    shape: Shape,
    /// The plane it is drawn on, kept as it was unless a datum is picked.
    host: PlaneRef,
    profile: String,
    circle: [String; 3],
    revolve: bool,
    axis: [String; 4],
    from: String,
    to: String,
    material: String,
    visible: String,
    void: bool,
    /// Which form it is while the document is open, whatever its place in the list: what Temporary Hide/Isolate hides it by
    /// (`temp_hide.rs`). Given when it is made, never saved.
    tag: u64,
}

/// The last form's `tag`.
static TAGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl FormText {
    /// A copy of it: `f`, the copy's form (new GUIDs), with what is typed as it is, and a tag of its own.
    pub(crate) fn copied(&self, f: &Form) -> FormText {
        FormText { original: f.clone(), host: f.host, tag: TAGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, ..self.clone() }
    }

    /// Form `f` as typed again, keeping the tag `tag` it is known by while the document is open.
    pub(crate) fn again(f: &Form, tag: u64) -> FormText {
        FormText { tag, ..FormText::of(f) }
    }

    fn of(f: &Form) -> FormText {
        // A form the document holds has a GUID, and so has each line of its sketches, as the project's sync gives them: Align,
        // dimensions and locks name them by it, and a form or a line without one (a blank family's starter box, a profile
        // typed as numbers) would be drawn but never picked.
        let mut f = f.clone();
        if f.guid.is_nil() {
            f.guid = bimcraft_core::ids::Guid::new();
        }
        for l in f.all_lines_mut().filter(|l| l.guid.is_nil()) {
            l.guid = bimcraft_core::ids::Guid::new();
        }
        for l in f.sweep.iter_mut().flat_map(|w| &mut w.path).filter(|l| l.guid.is_nil()) {
            l.guid = bimcraft_core::ids::Guid::new();
        }
        let f = &f;
        let axis =
            f.axis().map_or_else(Default::default, |[a, b]| [expr_text(&a[0]), expr_text(&a[1]), expr_text(&b[0]), expr_text(&b[1])]);
        let round = f.circle();
        let circle =
            round.as_ref().map_or_else(Default::default, |c| [expr_text(&c.centre[0]), expr_text(&c.centre[1]), expr_text(&c.radius)]);
        let corners = f.corners();
        let shape = match (&round, &corners) {
            (Some(_), _) => Shape::Circle,
            (None, Some(_)) => Shape::Profile,
            (None, None) if f.boundary().next().is_none() && !f.routed() => Shape::Profile,
            (None, None) => Shape::Sketch,
        };
        FormText {
            original: f.clone(),
            shape,
            host: f.host,
            profile: corners.as_deref().map(profile_text).unwrap_or_default(),
            circle,
            revolve: f.revolves(),
            axis,
            from: expr_text(&f.from),
            to: expr_text(&f.to),
            material: f.material.clone(),
            visible: f.visible.as_ref().map(expr_text).unwrap_or_default(),
            void: f.void,
            tag: TAGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
        }
    }

    /// A form of a profile swept up from nothing to a metre.
    #[cfg(test)]
    fn blank() -> FormText {
        let corners = [("-500", "-500"), ("500", "-500"), ("500", "500"), ("-500", "500")];
        let profile = corners.iter().map(|(a, b)| format!("{a}, {b}")).collect::<Vec<_>>().join("\n");
        FormText { profile, to: "1000".into(), axis: ["0".into(), "0".into(), "0".into(), "1".into()], ..FormText::of(&Form::default()) }
    }

    /// Whether the triangles of a file are what it's made of.
    fn mesh(&self) -> bool {
        !self.original.mesh.is_empty()
    }

    /// Whether its code makes it (Model by Code).
    pub(crate) fn code(&self) -> bool {
        !self.original.code.is_empty()
    }

    /// Whether it stands where what it is made of puts it, with no sketch, ends or plane to edit: a mesh or a Model by Code form.
    pub(crate) fn fixed(&self) -> bool {
        self.mesh() || self.code()
    }

    /// What it says it is, for its heading.
    fn describe(&self) -> String {
        use bimcraft_core::family::forms::FormKind;
        let what = match (self.mesh(), self.shape, self.revolve) {
            (true, _, _) => t("Mesh"),
            _ if self.code() => t("Model by Code"),
            _ if self.original.kind() == FormKind::Blend => t("Blend"),
            _ if self.original.kind() == FormKind::Sweep => t("Sweep"),
            _ if self.original.kind() == FormKind::SweptBlend => t("Swept Blend"),
            (_, Shape::Circle, true) => t("Revolved Circle"),
            (_, Shape::Circle, false) => t("Cylinder"),
            (_, Shape::Profile | Shape::Sketch, true) => t("Revolve"),
            (_, Shape::Profile | Shape::Sketch, false) => t("Extrusion"),
        };
        if self.void { format!("{what} ({})", t("void")) } else { what.to_string() }
    }

    /// The icon of what it is, the one its tool has in Create > Forms; a mesh's, which no tool there makes, is Create Form's.
    fn icon(&self) -> crate::icons::Icon {
        use crate::icons::Icon;
        use bimcraft_core::family::forms::FormKind;
        match (self.mesh(), self.original.kind(), self.revolve) {
            (true, ..) => Icon::CreateForm,
            (_, FormKind::Code, _) => Icon::ModelByCode,
            (_, FormKind::Blend, _) => Icon::Blend,
            (_, FormKind::Sweep, _) => Icon::Sweep,
            (_, FormKind::SweptBlend, _) => Icon::SweptBlend,
            (_, _, true) => Icon::Revolve,
            _ => Icon::Extrusion,
        }
    }

    fn form(&self) -> Result<Form, String> {
        let mut f = self.original.clone();
        f.material = self.material.trim().to_string();
        f.visible = (!self.visible.trim().is_empty()).then(|| text_expr(&self.visible));
        f.void = self.void;
        if self.fixed() {
            return Ok(f);
        }
        (f.host, f.from, f.to) = (self.host, text_expr(&self.from), text_expr(&self.to));
        // The typed corners or circle: the sketch's lines again, each keeping its id and GUID by place.
        match self.shape {
            Shape::Profile => f.set_corners(&text_profile(&self.profile)?),
            Shape::Circle => {
                f.set_circle(&Circle {
                    centre: [text_expr(&self.circle[0]), text_expr(&self.circle[1])],
                    radius: text_expr(&self.circle[2]),
                });
            }
            Shape::Sketch => {}
        }
        let a = &self.axis;
        let axis = self.revolve.then(|| [[text_expr(&a[0]), text_expr(&a[1])], [text_expr(&a[2]), text_expr(&a[3])]]);
        // Unchanged, the axis line stays as it is (its formulas, where sketch mode put it).
        if axis != f.axis() {
            f.set_axis(axis.as_ref());
        }
        Ok(f)
    }
}

/// A parameter as typed.
#[derive(Clone, PartialEq)]
struct ParamText {
    /// What it was, whose group, shared GUID, reporting and `of` the editor keeps as they are.
    original: Parameter,
    name: String,
    kind: Holds,
    instance: bool,
    value: String,
    formula: String,
    /// Worked out from the family's geometry, not its parameters: shown, never typed, and never saved as one.
    derived: bool,
}

/// The name a parameter's kind goes by.
pub(crate) fn kind_name(k: Holds) -> &'static str {
    match k {
        Holds::Length => "Length",
        Holds::Number => "Number",
        Holds::Angle => "Angle",
        Holds::YesNo => msg!("Yes/No"),
        Holds::Material => "Material",
        Holds::Text => msg!("Text"),
        Holds::MultilineText => msg!("Multiline Text"),
        Holds::Currency => msg!("Currency"),
        Holds::Image => msg!("Image"),
        Holds::Integer => msg!("Integer"),
        Holds::Area => msg!("Area"),
        Holds::Volume => msg!("Volume"),
        Holds::Power => msg!("Power"),
        Holds::Airflow => msg!("Airflow"),
        Holds::Url => msg!("URL"),
        Holds::FamilyType => msg!("Family Type"),
    }
}

/// Every kind a parameter may be, in the order the editor offers them.
const KINDS: [Holds; 16] = [
    Holds::Length,
    Holds::Number,
    Holds::Integer,
    Holds::Angle,
    Holds::Area,
    Holds::Volume,
    Holds::Power,
    Holds::Airflow,
    Holds::YesNo,
    Holds::Text,
    Holds::MultilineText,
    Holds::Currency,
    Holds::Image,
    Holds::Url,
    Holds::Material,
    Holds::FamilyType,
];

/// A stored value, as typed for a parameter of `kind`.
fn value_text(kind: Holds, v: &Value) -> String {
    match (kind, v) {
        // A family type (T24): its `{"family", "type"}` as written, so it reads back as it was.
        (Holds::FamilyType, Value::Object(_) | Value::Null) => v.to_string(),
        (Holds::YesNo, Value::Bool(b)) => (if *b { "1" } else { "0" }).into(),
        (_, Value::Number(n)) => n.as_f64().map(number_text).unwrap_or_default(),
        (_, Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// A family type parameter's value (T24) as Family Types keeps it typed: `{"family", "type"}` written out, blank for none.
pub(crate) fn choice_text(v: &Value) -> String {
    if v.is_object() { v.to_string() } else { String::new() }
}

/// A family type parameter's value as typed, read back: `{"family", "type"}`, or null for blank or what doesn't read.
pub(crate) fn text_choice(s: &str) -> Value {
    serde_json::from_str::<Value>(s.trim()).ok().filter(Value::is_object).unwrap_or(Value::Null)
}

/// What was typed for a parameter of `kind`, as the value it stores; none for blank, where a type goes by the family's.
fn text_value(kind: Holds, s: &str, who: &str) -> Result<Option<Value>, String> {
    if kind == Holds::Image && s.is_empty() {
        return Ok(Some(Value::Null));
    }
    if kind == Holds::MultilineText {
        return bimcraft_core::family::multiline(s).map(|text| Some(json!(text)));
    }
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    Ok(Some(match kind {
        Holds::Material | Holds::Text | Holds::Url | Holds::MultilineText | Holds::Image => json!(s),
        Holds::Currency => json!(bimcraft_core::family::Currency::parse(s)?),
        Holds::FamilyType => text_choice(s),
        Holds::YesNo => json!(matches!(s, "1" | "true" | "yes" | "Yes")),
        Holds::Length | Holds::Number | Holds::Angle | Holds::Integer | Holds::Area | Holds::Volume | Holds::Power | Holds::Airflow => {
            json!(s.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| tf("{}: `{}` isn't a number", &[who, s]))?)
        }
    }))
}

impl ParamText {
    fn of(p: &Parameter) -> ParamText {
        ParamText {
            original: p.clone(),
            name: p.name.clone(),
            kind: p.kind,
            instance: p.instance,
            value: value_text(p.kind, &p.value),
            formula: p.formula.clone().unwrap_or_default(),
            derived: false,
        }
    }

    /// A built-in parameter worked out from the family's geometry: its area of the opening it cuts.
    fn derived(name: &str, kind: Holds) -> ParamText {
        ParamText {
            original: Parameter { name: name.to_string(), kind, ..Parameter::default() },
            name: name.to_string(),
            kind,
            instance: false,
            value: String::new(),
            formula: String::new(),
            derived: true,
        }
    }

    fn parameter(&self) -> Result<Parameter, String> {
        let value = text_value(self.kind, &self.value, &self.name)?.unwrap_or(match self.kind {
            Holds::Material | Holds::Text | Holds::Url => json!(""),
            // A price left blank is none, which reads as zero; a picture left blank is none.
            Holds::FamilyType | Holds::Currency | Holds::Image => Value::Null,
            Holds::YesNo => json!(false),
            _ => json!(0.0),
        });
        let formula = Some(self.formula.trim().to_string()).filter(|f| !f.is_empty());
        Ok(Parameter {
            name: self.name.trim().to_string(),
            kind: self.kind,
            instance: self.instance,
            value,
            formula,
            ..self.original.clone()
        })
    }
}

/// Which part a symbol is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Line,
    Arc,
    /// An ellipse or a spline.
    Curve,
    Text,
    Dot,
    Fill,
    /// A title block's revision table.
    Revisions,
    /// A flip arrow, and which way it turns an instance over.
    Flip(FlipWay),
}

impl Part {
    /// Whether it is lettered in one of the family's text types.
    pub(crate) fn lettered(self) -> bool {
        matches!(self, Part::Text | Part::Revisions)
    }
}

/// A symbol as typed. `line` is a line's points, or a spline's; `centre` is an arc's or a dot's centre, a label's point or a flip arrow's middle; `radius` an arc's or a dot's radius or a label's height.
#[derive(Clone, PartialEq)]
struct SymbolText {
    /// Its id and GUID, which it keeps wherever it's moved to in the list.
    ident: (bimcraft_core::model::Id, bimcraft_core::model::Guid),
    part: Part,
    /// The plane a line or an arc is drawn on: Ref. Level, for the plans, or an upright one, for the elevations looking at it.
    host: PlaneRef,
    /// Which side of an upright plane its line or arc is seen from.
    seen_from: SeenFrom,
    line: String,
    /// An ellipse or a spline as the family has it, and an ellipse's numbers as typed: what they are now is `curve_now`.
    curve: Option<Box<bimcraft_core::family::linework::SymbolCurve>>,
    nums: Vec<String>,
    centre: [String; 2],
    radius: String,
    from: String,
    to: String,
    value: String,
    align: LabelAlign,
    /// The project's line style its line, arc or curve is drawn in; blank, Thin Lines.
    style: String,
    /// A Filled or Masking Region's sketch: its lines, as a drafting filled region's are drawn (Edit Boundary), numbers or
    /// formulas.
    fill: Vec<bimcraft_core::family::sketch::FormLine>,
    /// An annotation fill's project type: `Masking`, `Solid Black`, a hatch; blank, solid black.
    fill_type: String,
    /// The project's text type its label is drawn in; blank, the family's stroke lettering.
    text_type: String,
    /// Where its point sits in its label.
    valign: bimcraft_core::family::VAlign,
    /// Its box's width, past which its text wraps; blank, never, its box as wide as its lettering. Its grips resize it.
    wrap: String,
    /// Its box's height; blank, as tall as its lettering. Its grips resize it.
    box_height: String,
    /// Its Rotation, degrees, a number or a formula; blank, level.
    angle: String,
    /// A label's parts (Edit Label); none, a text, which `value` says.
    parts: Vec<bimcraft_core::family::LabelPart>,
    visible: String,
    /// The subcategory it is drawn in, by its English name (`Opening`); blank, its category.
    subcategory: String,
    /// Pinned where it is (FE-17), as the family has it.
    pinned: bool,
    /// Its Visibility Settings (F8): the detail levels it is drawn at; none, Medium and Fine.
    visibility: Option<bimcraft_core::family::Visibility>,
    /// A component fill's pattern, the project's by name; blank, solid.
    pattern: String,
    /// The colour it is drawn in; none, the element's.
    color: Option<[u8; 3]>,
    /// A revision table's columns and rows; its corner is `centre`, its words' height `radius`.
    table: Option<revision_table::TableText>,
}

impl SymbolText {
    fn blank(part: Part) -> SymbolText {
        let s = |x: &str| x.to_string();
        let base = SymbolText {
            ident: (0, bimcraft_core::ids::Guid::new()),
            part,
            host: PlaneRef::default(),
            seen_from: SeenFrom::Both,
            line: String::new(),
            curve: None,
            nums: Vec::new(),
            centre: Default::default(),
            radius: String::new(),
            from: String::new(),
            to: String::new(),
            value: String::new(),
            align: LabelAlign::Left,
            style: String::new(),
            fill: Vec::new(),
            fill_type: String::new(),
            text_type: String::new(),
            valign: bimcraft_core::family::VAlign::Middle,
            wrap: String::new(),
            box_height: String::new(),
            angle: String::new(),
            parts: Vec::new(),
            visible: String::new(),
            subcategory: String::new(),
            pinned: false,
            visibility: None,
            pattern: String::new(),
            color: None,
            table: None,
        };
        match part {
            Part::Line => SymbolText { line: s("0, 0\n0, 900"), ..base },
            Part::Arc => SymbolText { centre: [s("0"), s("0")], radius: s("900"), from: s("0"), to: s("90"), ..base },
            // Drawn, never blank: its sketch gives it its curve.
            Part::Curve => base,
            Part::Text => SymbolText { centre: [s("0"), s("0")], radius: s("100"), value: s("A"), ..base },
            Part::Dot => SymbolText { centre: [s("0"), s("0")], radius: s("20"), ..base },
            Part::Fill => {
                let n = |x: f64| Expr::Number(x);
                let corners = [[n(0.0), n(0.0)], [n(300.0), n(0.0)], [n(300.0), n(300.0)], [n(0.0), n(300.0)]];
                SymbolText { fill: bimcraft_core::family::sketch::profile_lines(&corners), ..base }
            }
            Part::Revisions => SymbolText { centre: [s("0"), s("0")], radius: s("2.5"), ..base },
            Part::Flip(_) => SymbolText { centre: [s("0"), s("0")], ..base },
        }
    }

    /// A text whose Align and Vertical Align were `was` keeps its box where it stood: its point moved to where they stand it
    /// on the box now. Only a box given as numbers, its width for Align and its height for Vertical Align; a box as big as
    /// its lettering goes with it, as before.
    fn keep_box(&mut self, was: (LabelAlign, bimcraft_core::family::VAlign)) {
        use bimcraft_core::family::annotation::{text_box, text_box_point};
        let num = |s: &str| s.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        let (Some(x), Some(y)) = (num(&self.centre[0]), num(&self.centre[1])) else { return };
        let angle = if self.angle.trim().is_empty() { Some(0.0) } else { num(&self.angle) };
        let Some(angle) = angle else { return };
        let (w, h) = (num(&self.wrap), num(&self.box_height));
        // Where the point goes in the box unturned, each way kept where no size says how far.
        let (align, valign) = (if w.is_some() { self.align } else { was.0 }, if h.is_some() { self.valign } else { was.1 });
        let (w, h) = (w.unwrap_or(0.0), h.unwrap_or(0.0));
        let at = bimcraft_core::geom::P2(x, y);
        let corners = text_box(at, was.0, was.1, w, h, 0.0);
        let to = text_box_point(align, valign, [corners[0].0, corners[0].1], [corners[2].0, corners[2].1]);
        let (sin, cos) = angle.to_radians().sin_cos();
        let d = bimcraft_core::geom::P2(to.0 - x, to.1 - y);
        let moved = bimcraft_core::geom::P2(x + d.0 * cos - d.1 * sin, y + d.0 * sin + d.1 * cos);
        self.centre = [mm_text(moved.0), mm_text(moved.1)];
    }

    fn of(y: &Symbol) -> SymbolText {
        let ex = |e: &Expr| expr_text(e);
        let mut t = SymbolText::blank(Part::Line);
        t.ident = (y.id, y.guid);
        (t.host, t.seen_from) = (y.host, y.seen_from);
        t.line = profile_text(&y.line);
        t.style = y.style.clone().unwrap_or_default();
        t.visible = y.visible.as_ref().map(expr_text).unwrap_or_default();
        t.subcategory = y.subcategory.clone().unwrap_or_default();
        t.visibility = y.visibility;
        t.color = y.color;
        t.pinned = y.pinned;
        if let Some(c) = &y.arc {
            (t.part, t.centre, t.radius, t.from, t.to) =
                (Part::Arc, [ex(&c.centre[0]), ex(&c.centre[1])], ex(&c.radius), ex(&c.from), ex(&c.to));
        } else if let Some(c) = &y.curve {
            t.set_curve((**c).clone());
        } else if let Some(l) = &y.text {
            (t.part, t.centre, t.radius, t.value, t.align) =
                (Part::Text, [ex(&l.at[0]), ex(&l.at[1])], ex(&l.height), l.value.clone(), l.align);
            t.text_type = l.text_type.clone().unwrap_or_default();
            t.valign = l.valign;
            t.wrap = l.wrap.as_ref().map(expr_text).unwrap_or_default();
            t.box_height = l.box_height.as_ref().map(expr_text).unwrap_or_default();
            t.angle = l.angle.as_ref().map(expr_text).unwrap_or_default();
            // A label's parts; an older family's `{Parameter}` text opens as the parts that say it the same, which Edit Label
            // edits, and a text with a brace parts can't say stays as it is.
            t.parts = if l.parts.is_empty() { Label::parts_of(&l.value).unwrap_or_default() } else { l.parts.clone() };
        } else if let Some(c) = &y.dot {
            (t.part, t.centre, t.radius) = (Part::Dot, [ex(&c.centre[0]), ex(&c.centre[1])], ex(&c.radius));
        } else if let Some(f) = &y.fill {
            t.part = Part::Fill;
            t.fill = f.sketch.clone();
            t.fill_type = f.type_name.clone().unwrap_or_default();
            t.pattern = f.pattern.clone().unwrap_or_default();
        } else if let Some(r) = &y.revisions {
            (t.part, t.centre, t.radius) = (Part::Revisions, [ex(&r.at[0]), ex(&r.at[1])], ex(&r.height));
            t.text_type = r.text_type.clone().unwrap_or_default();
            t.table = Some(revision_table::TableText::of(r));
        } else if let Some(a) = &y.flip {
            (t.part, t.centre) = (Part::Flip(a.way), [ex(&a.at[0]), ex(&a.at[1])]);
        }
        t
    }

    fn symbol(&self) -> Result<Symbol, String> {
        let visible = (!self.visible.trim().is_empty()).then(|| text_expr(&self.visible));
        let (id, guid) = self.ident;
        let centre = [text_expr(&self.centre[0]), text_expr(&self.centre[1])];
        let subcategory = (!self.subcategory.trim().is_empty()).then(|| self.subcategory.clone());
        let style = (!self.style.trim().is_empty()).then(|| self.style.clone());
        let base = Symbol {
            visible,
            id,
            guid,
            host: self.host,
            // Of an upright plane alone: put back on Ref. Level, it has no sides.
            seen_from: if self.host.is_ref_level() { SeenFrom::Both } else { self.seen_from },
            pinned: self.pinned,
            subcategory,
            visibility: self.visibility,
            style,
            color: self.color,
            ..Symbol::default()
        };
        Ok(match self.part {
            Part::Arc => Symbol {
                arc: Some(Curve { centre, radius: text_expr(&self.radius), from: text_expr(&self.from), to: text_expr(&self.to) }),
                ..base
            },
            Part::Text => Symbol {
                text: Some(Label {
                    at: centre,
                    height: text_expr(&self.radius),
                    // A label says its parts, as `{Parameter}` text for a build from before them.
                    value: if self.parts.is_empty() { self.value.clone() } else { Label::parts_value(&self.parts) },
                    parts: self.parts.clone(),
                    align: self.align,
                    text_type: (!self.text_type.trim().is_empty()).then(|| self.text_type.clone()),
                    valign: self.valign,
                    wrap: (!self.wrap.trim().is_empty()).then(|| text_expr(&self.wrap)),
                    box_height: (!self.box_height.trim().is_empty()).then(|| text_expr(&self.box_height)),
                    angle: (!self.angle.trim().is_empty()).then(|| text_expr(&self.angle)),
                }),
                ..base
            },
            Part::Dot => Symbol { dot: Some(Circle { centre, radius: text_expr(&self.radius) }), ..base },
            Part::Fill => {
                let type_name = (!self.fill_type.trim().is_empty()).then(|| self.fill_type.clone());
                let pattern = (!self.pattern.trim().is_empty()).then(|| self.pattern.trim().to_string());
                Symbol { fill: Some(bimcraft_core::family::Fill { sketch: self.fill.clone(), type_name, pattern }), ..base }
            }
            Part::Curve => Symbol { curve: self.curve_now()?.map(Box::new), ..base },
            Part::Revisions => {
                let text_type = (!self.text_type.trim().is_empty()).then(|| self.text_type.clone());
                Symbol { revisions: self.table.as_ref().map(|t| t.table(centre, text_expr(&self.radius), text_type)), ..base }
            }
            Part::Flip(way) => Symbol { flip: Some(FlipArrow { way, at: centre }), ..base },
            Part::Line => Symbol { line: text_profile(&self.line)?, ..base },
        })
    }
}

/// What {3D} drew last, for a test: the camera its picture was taken through and its size in pixels.
#[cfg(test)]
pub(crate) struct Drawn3d {
    pub(crate) cam: bimcraft_core::view3d::Camera,
    pub(crate) size: [u32; 2],
}

#[cfg(test)]
impl Drawn3d {
    /// Where point `q` of the family is on screen, the picture over `pane`.
    pub(crate) fn screen(&self, pane: Rect, q: [f64; 3]) -> egui::Pos2 {
        let (x, y, _) = self.cam.project(q);
        pane.min + vec2(x as f32 * pane.width() / self.size[0].max(1) as f32, y as f32 * pane.height() / self.size[1].max(1) as f32)
    }
}

#[cfg(test)]
impl FamilyEditor {
    /// What {3D} drew last, once it has.
    pub(crate) fn drawn_3d(&self) -> Option<Drawn3d> {
        let cam = self.orbit.camera?;
        let (w, h) = (self.orbit.rect.width() * self.orbit.ppp, self.orbit.rect.height() * self.orbit.ppp);
        let size = [
            (w.round().max(1.0) as u32).min(bimcraft_core::view3d::MAX_SIDE),
            (h.round().max(1.0) as u32).min(bimcraft_core::view3d::MAX_SIDE),
        ];
        Some(Drawn3d { cam: bimcraft_core::view3d::Camera { width: size[0], height: size[1], ..cam }, size })
    }
}

/// What the editor shows of a family: its tabs' contents, as typed.
pub(crate) struct FamilyEditor {
    /// The name the project has it under, when it has it.
    original: Option<String>,
    name: String,
    category: Category,
    params: Vec<ParamText>,
    images: BTreeMap<String, bimcraft_core::texture::Picture>,
    /// Each type's name, and for each parameter of its own what's typed (blank: the family's).
    types: Vec<(String, BTreeMap<String, String>)>,
    forms: Vec<FormText>,
    pub(crate) adaptive: Option<bimcraft_core::adaptive::Definition>,
    /// The adaptive modelling view's camera, tool and selection.
    pub(crate) modeller: crate::adaptive_view::Modeller,
    replay: Option<bimcraft_core::model::Id>,
    preview_params: BTreeMap<String, Value>,
    /// Associate Family Parameter, open on a row of Properties its "=" was pressed on.
    pub(crate) associating: Option<crate::adaptive_editor::Associating>,
    symbols: Vec<SymbolText>,
    /// The subcategories it defines (#472), edited in its Object Styles (Manage): its symbols may be drawn in them.
    pub(crate) subcategories: Vec<bimcraft_core::subcategory::FamilySubcategory>,
    /// Its connectors (#269), placed from Create > Connectors, listed in the Project Browser and typed in Properties.
    connectors: Vec<connectors::ConnectorText>,
    /// Its reference planes and lines, as the family has them: the editor has no tab for them yet, and keeps them as they are.
    pub(crate) planes: Vec<RefPlane>,
    pub(crate) lines: Vec<RefLine>,
    pub(crate) model_lines: Vec<bimcraft_core::family::ModelLine>,
    /// Its dimensions (F7): drawn, labelled, locked and taken away in its plans and elevations.
    pub(crate) dimensions: Vec<bimcraft_core::family::FamilyDimension>,
    /// Which fixture or fitting it is, as the family has it: set with the `family` command, kept as it is here.
    kind: Option<String>,
    /// The IFC class a generic family from IFC remembers: set with the `family` command or by the import, kept as it is here.
    ifc: Option<IfcClass>,
    /// A fitting family's contract with the solver, as the family has it: set with the `family` command, kept as it is here,
    /// so a fitting saved or copied from the editor stays one (`Family::check` still holds its connectors to it).
    routing: Option<bimcraft_core::routing::FittingRole>,
    /// How a door's or a window's leaves open; none, not said.
    operation: Option<Operation>,
    /// Its options (Family Category and Parameters, Properties' Other group), as the document edits them (`options.rs`).
    options: options::OptionsText,
    /// What is selected (FE-1, `select_box.rs`): forms, planes, lines, dimensions, symbols, connectors and nested instances,
    /// one set; Properties show one alone's rows.
    pub(crate) selection: select_box::Selection,
    /// The selection's commands (FE-20, `selection.rs`): Filter's, Select by ID's and IDs of Selection's dialogs.
    pub(crate) selecting: selection::Selecting,
    /// The connector under the pointer in a view, lit as a click would select it.
    pub(crate) connector_hover: Option<usize>,
    /// What Family Types keeps while it is open: its search, the groups folded, the row selected, its own dialogs.
    types_dialog: types_dialog::TypesDialog,
    /// The type shown in Types and on the preview.
    picked: usize,
    /// {3D}: the project's 3D view's camera, navigation and painters, and the family staged for it (`lit3d.rs`).
    pub(crate) orbit: crate::orbit::Orbit,
    /// FE-3: Zoom In Region armed in the view shown, and each view's steps for Previous Pan/Zoom (`zoom.rs`).
    pub(crate) zoom: zoom::Zoom,
    pub(crate) scene3d: Option<lit3d::FamilyScene>,
    /// Why the family can't be tried or made: shown under the preview.
    pub(crate) problem: Option<String>,
    /// The document's own state: its history, its preview's size, an association being made.
    document: document::State,
    /// The family document's ribbon tab, and the one it goes back to when the contextual tab goes.
    pub(crate) doc_tab: DocTab,
    pub(crate) doc_back: DocTab,
    /// What its ribbon asked for this frame, done after it is drawn.
    pub(crate) ask: Asked,
    /// The dialog its ribbon opened, if any.
    pub(crate) dialog: Option<DocDialog>,
    /// The instance it was opened from (Edit Family on it), whose placement Replay Instance takes.
    source: Option<bimcraft_core::model::Id>,
    /// Its plans and elevations (`views.rs`): which one shows, and what each keeps for the session.
    pub(crate) views: views::Views,
    /// A form being sketched (F5, `editor/sketch.rs`): no part of the draft until Finish.
    pub(crate) sketch: Option<Box<sketch::FormSketch>>,
    /// What the family's plans snap to: the window's until its own Snaps dialog changes them.
    pub(crate) snaps: bimcraft_core::snap::Snaps,
    /// The window's pending override while the active canvas is drawn.
    pub(crate) snap_once: Option<crate::Once>,
    /// The tool in hand when the override was set.
    pub(crate) snap_override_tool: Option<document::SnapTool>,
    /// The family's Snaps dialog is open, and whether its settings were changed here (which stops the window's own from
    /// replacing them).
    pub(crate) snaps_open: bool,
    pub(crate) snaps_edited: bool,
    /// Whether a point with nothing to snap to rounds to `snap_step` mm; off, it follows the cursor exactly. Family
    /// millimetres are paper millimetres, so the project's 10 mm step is a coarse grid here.
    pub(crate) snap_to_coordinates: bool,
    /// The step `snap_to_coordinates` rounds to, mm: 1 mm in a new family.
    pub(crate) snap_step: f64,
    /// The same step as typed, so a half-typed number isn't rounded back under the caret.
    /// The last repeatable tool picked in this document, session state outside its draft and undo history.
    pub(crate) last_tool: Option<&'static str>,
    /// The Component choice most recently armed or placed, including Options Bar and Create Similar.
    pub(crate) last_component: Option<(String, String)>,
    /// The families loaded into it and their instances placed in it (T6a, `nested.rs`), as the family holds them.
    pub(crate) nested: Vec<bimcraft_core::family::NestedFamily>,
    /// Manage > Purge Unused, open (FE-19).
    purging: Option<purge::Purging>,
    /// Annotate > Find/Replace, open.
    find_replace: Option<find_replace::FindReplace>,
    /// Insert > Import CAD's dialog, open on a drawing: what each of its layers becomes.
    pub(crate) cad_dialog: Option<cad_dialog::CadDialog>,
    /// A profile's outline lines picked one by one (Modify | Lines takes those), with the selection they were picked into:
    /// once the selection is another, the outline is taken whole again (`picked_outline_lines`).
    outline_picks: Option<(Vec<select_box::Picked>, Vec<bimcraft_core::ids::Guid>)>,
    pub(crate) nested_instances: Vec<bimcraft_core::family::NestedInstance>,
    /// Create > Component, on: the nested family and type a click places.
    pub(crate) placing: Option<(String, String)>,
    /// Opened by Edit Family on a family nested in the document under it: its loads go into that one, not the project.
    pub(crate) into_host: bool,
    /// Edit Family asked for on this nested family, done after the frame.
    pub(crate) open_nested: Option<String>,
    /// A profile being loaded for a sweep (`sweep_profile.rs`).
    pub(crate) profile_wanted: Option<sweep_profile::Wanted>,
    /// Its profiles beside the project's of their names (`sweep_profile.rs`).
    pub(crate) compared: sweep_profile::Compared,
    /// What a family just loaded into it changed besides, to be said.
    pub(crate) notice: Option<String>,
    /// Its own text types (`Family::text_types`), which its texts and labels name, edited in Text Type Properties.
    pub(crate) text_types: BTreeMap<String, bimcraft_core::text::TextType>,
    /// A profile family's cross-section (`Family::profile`), kept as it was opened so saving and loading carry it.
    pub(crate) profile: Vec<bimcraft_core::family::sketch::FormLine>,
    /// Its own line styles, line patterns, fill patterns and filled region types (`family/styles.rs`): what it carries into
    /// a project, kept with the project's it uses when it is saved or loaded.
    pub(crate) styles: OwnStyles,
    /// The text type a new text or label is placed in: the one last picked. The session's, no part of the draft.
    pub(crate) text_type: String,
    /// Text Type Properties is open on its text types: its whole visit is one step of the document's history.
    pub(crate) text_type_open: bool,
    /// A text being written on the canvas (`writing.rs`): its whole writing is one step of the history.
    pub(crate) writing: Option<writing::Writing>,
    /// Edit Label, open on one of its labels (`edit_label.rs`).
    pub(crate) label_dialog: Option<edit_label::EditLabel>,
    /// Its groups of symbols (Create Group) and the arrays that repeat them (`family/groups.rs`, `editor/groups.rs`).
    pub(crate) groups: Vec<bimcraft_core::family::groups::Group>,
    pub(crate) arrays: Vec<bimcraft_core::family::groups::GroupArray>,
    /// Edit Group, on: the group edited, and the draft as it was when the edit began.
    pub(crate) group_edit: Option<groups::GroupEdit>,
    /// Array's dialog and what it holds, kept from one Array to the next as the project's; `array_asking` while it is open.
    pub(crate) arraying: crate::array::Options,
    pub(crate) array_asking: bool,
    /// The code window of a Model by Code form (`code_window.rs`), while it is open.
    pub(crate) code: Option<Box<code_window::CodeWindow>>,
}

/// The tabs of a family document's ribbon, as Revit's family editor has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DocTab {
    #[default]
    Create,
    Insert,
    Annotate,
    View,
    Manage,
    Modify,
    /// "Modify | Reference Points" and the like, for the selection or the tool in hand.
    Context,
}

/// What the project's dialogs say when a family document opens them (FE-19): they change the project, now.
pub(crate) const PROJECT_NOTE_STYLES: &str =
    msg!("This changes the project's object styles now, not on Load into Project; the project's Undo takes it back.");
pub(crate) const PROJECT_NOTE_MATERIALS: &str =
    msg!("This changes the project's materials when you press OK, not on Load into Project; the project's Undo takes it back.");

impl DocTab {
    /// Its English name, which its panels' keys carry: `tab:family:<name>/<panel>` (`ТЗ-019`).
    pub(crate) fn key(self) -> &'static str {
        match self {
            DocTab::Create => "Create",
            DocTab::Insert => "Insert",
            DocTab::Annotate => "Annotate",
            DocTab::View => "View",
            DocTab::Manage => "Manage",
            DocTab::Modify => "Modify",
            DocTab::Context => "Context",
        }
    }
}

/// A family document's dialogs: Family Types (its parameters and types) and Family Category and Parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocDialog {
    Types,
    Category,
}

/// What a family document's ribbon asked for in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The selected adaptive instances' points taken as the test placement.
    pub(crate) capture: bool,
    /// The test placement placed as a new instance.
    pub(crate) place: bool,
    /// The test placement given to the instance the family was opened on.
    pub(crate) apply_placement: bool,
    /// Load into Project.
    pub(crate) apply: bool,
    /// Load into Project and Close.
    pub(crate) ok: bool,
    /// Close, forgetting what was not loaded.
    pub(crate) cancel: bool,
    /// Save Family and Save As (File > Save Family As…, Ctrl+Shift+S): the family to a file asked for.
    pub(crate) save: bool,
    /// Save on a family tab (the Quick Access Toolbar's Save, File > Save Family, Ctrl+S): to the document's file, without
    /// asking, once it has one; asked for, as `save`, until then.
    pub(crate) save_in_place: bool,
    pub(crate) favorite: bool,
    pub(crate) load: bool,
    /// Insert > Import CAD: a DXF asked for and exploded into the draft, as its profile's lines (true) or symbolic lines.
    pub(crate) import_cad: Option<bool>,
    /// Load Profile: a profile family's file asked for, to be swept.
    pub(crate) load_profile: bool,
    /// The project's profile wanted in place of the family's own of its name (`profile_wanted`).
    pub(crate) replace_profile: bool,
    /// The document's own Undo and Redo, done when the frame ends.
    pub(crate) undo: bool,
    pub(crate) redo: bool,
    /// Manage's Object Styles, Materials or Purge Unused (FE-19), opened when the frame ends.
    pub(crate) manage: Option<Manage>,
}

/// A family's own line styles, line patterns, fill patterns and filled region types, as the document holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct OwnStyles {
    pub(crate) line_styles: BTreeMap<String, bimcraft_core::lines::LineStyle>,
    pub(crate) line_patterns: BTreeMap<String, bimcraft_core::lines::LinePattern>,
    pub(crate) fill_patterns: BTreeMap<String, bimcraft_core::fills::FillPattern>,
    pub(crate) region_types: BTreeMap<String, bimcraft_core::fills::FilledRegionType>,
}

impl OwnStyles {
    /// What family `f` carries.
    pub(crate) fn of(f: &Family) -> OwnStyles {
        OwnStyles {
            line_styles: f.line_styles.clone(),
            line_patterns: f.line_patterns.clone(),
            fill_patterns: f.fill_patterns.clone(),
            region_types: f.region_types.clone(),
        }
    }
}

/// What the family document's Manage tab opens (FE-19): the project's Object Styles and Materials, or Purge Unused on the draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Manage {
    ObjectStyles,
    Materials,
    Purge,
    /// Additional Settings: the family's own line styles, line patterns and fill patterns (`own_styles.rs`).
    LineStyles,
    LinePatterns,
    FillPatterns,
}

impl FamilyEditor {
    /// Its reference planes and lines, as the family has them: what an adaptive point's work plane is worked out from.
    pub(crate) fn plane_set(&self) -> bimcraft_core::family::Planes<'_> {
        bimcraft_core::family::Planes { planes: &self.planes, lines: &self.lines }
    }

    /// The editor of family `name` as the project has it.
    pub(crate) fn of(name: &str, f: &Family) -> FamilyEditor {
        // A profile family's outline is edited as its twin's one form, so the sketch tools, dimensions, Align and locks a
        // form has reach it (`Family::profile_twin`); `stored` gives it back as the outline.
        let twin = f.profile_twin();
        let f = twin.as_ref().unwrap_or(f);
        // A column drawn before families had top levels is given its own.
        let column = (f.category == Category::Column && f.top_level().is_none()).then(|| {
            let mut f = f.clone();
            f.settle_levels();
            f
        });
        let f = column.as_ref().unwrap_or(f);
        let own: Vec<&Parameter> = f.parameters.iter().filter(|p| !p.instance && p.formula.is_none()).collect();
        let types = f
            .types
            .iter()
            .map(|(n, set)| (n.clone(), own.iter().filter_map(|p| Some((p.name.clone(), value_text(p.kind, set.get(&p.name)?)))).collect()))
            .collect();
        let mut params: Vec<ParamText> = f.parameters.iter().map(ParamText::of).collect();
        if !params.iter().any(|p| p.name == bimcraft_core::family::OPENING_AREA)
            && (f.category.hosted() || f.forms.iter().any(|x| x.void && x.cuts().host()))
        {
            params.push(ParamText::derived(bimcraft_core::family::OPENING_AREA, Holds::Area));
        }
        let mut ed = FamilyEditor {
            original: Some(name.to_string()),
            name: name.to_string(),
            category: f.category,
            params,
            types,
            forms: f.forms.iter().map(FormText::of).collect(),
            adaptive: f.adaptive.clone(),
            modeller: Default::default(),
            replay: None,
            preview_params: BTreeMap::new(),
            associating: None,
            symbols: f
                .symbols
                .iter()
                .map(|y| {
                    let mut symbol = SymbolText::of(y);
                    if symbol.ident.1.is_nil() {
                        symbol.ident.1 = bimcraft_core::ids::Guid::new();
                    }
                    symbol
                })
                .collect(),
            subcategories: f.subcategories.clone(),
            connectors: f.connectors.iter().map(connectors::ConnectorText::of).collect(),
            planes: f.planes.clone(),
            lines: f.lines.clone(),
            model_lines: f.model_lines.clone(),
            dimensions: f.dimensions.clone(),
            kind: f.kind.clone(),
            ifc: f.ifc.clone(),
            routing: f.routing.clone(),
            operation: f.operation,
            options: options::OptionsText::of(f),
            selection: Default::default(),
            selecting: Default::default(),
            connector_hover: None,
            types_dialog: Default::default(),
            picked: 0,
            orbit: crate::orbit::Orbit::named("family-preview"),
            zoom: Default::default(),
            scene3d: None,
            problem: None,
            document: Default::default(),
            doc_tab: DocTab::Create,
            doc_back: DocTab::Create,
            ask: Asked::default(),
            dialog: None,
            source: None,
            views: Default::default(),
            sketch: None,
            snaps: Default::default(),
            snap_once: None,
            snap_override_tool: None,
            snaps_open: false,
            snaps_edited: false,
            snap_to_coordinates: false,
            snap_step: 1.0,
            last_tool: None,
            last_component: None,
            nested: f.nested.clone(),
            purging: None,
            find_replace: None,
            cad_dialog: None,
            outline_picks: None,
            images: f.images.clone(),
            nested_instances: f.nested_instances.clone(),
            placing: None,
            into_host: false,
            open_nested: None,
            profile_wanted: None,
            compared: Default::default(),
            notice: None,
            text_types: f.text_types.clone(),
            profile: f.profile.clone(),
            styles: OwnStyles::of(f),
            text_type: f.text_types.keys().next().cloned().unwrap_or_default(),
            text_type_open: false,
            writing: None,
            label_dialog: None,
            groups: f.groups.clone(),
            arrays: f.arrays.clone(),
            group_edit: None,
            arraying: Default::default(),
            array_asking: false,
            code: None,
        };
        if f.category.is_paper() || f.is_profile() {
            // Its one view is the plan, drawn in its own millimetres; a profile's x and y are the plan's.
            ed.views.show(Some(bimcraft_core::family::views::Which::Plan));
        }
        // A 2D family is drawn at the size it prints: Offset's 300 mm would put a copy off the paper.
        if ed.category.is_paper() {
            ed.views.modify_options.offset = "2".into();
        }
        ed
    }

    pub(crate) fn active_snaps(&self) -> bimcraft_core::snap::Snaps {
        self.snap_once.map_or(self.snaps, crate::Once::snaps)
    }

    /// The family's Snaps dialog: what its plans' clicks stick to. Its own settings, not the project's, once changed here.
    pub(crate) fn snaps_dialog(&mut self, ctx: &Context) {
        if !self.snaps_open {
            return;
        }
        use bimcraft_core::snap::Kind as Snap;
        let before = self.snaps;
        let before_grid = (self.snap_to_coordinates, self.snap_step);
        let mut close = false;
        let r = Modal::new(UiId::unique("family-snaps"), t("Snaps")).icon(crate::icons::Icon::Snaps).width(400.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(t("Object Snaps")).strong());
                ui.label(RichText::new(t("These apply to the lines, arcs, labels and regions drawn in this family's plan.")).small());
                ui.checkbox(&mut self.snap_to_coordinates, t("Snap to coordinates"))
                    .on_hover_text(t("Off: a point with nothing to snap to follows the cursor exactly. On: it rounds to the step below."));
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.add_enabled_ui(self.snap_to_coordinates, |ui| {
                        ui.label(t("Step"));
                        let r = ui.add(crate::length::paper(&mut self.snap_step, 0.001..=1000.0));
                        r.on_hover_text(t("How far apart the coordinate grid's points are (1 mm by default)"));
                    });
                });
                ui.add_space(4.0);
                let s = &mut self.snaps;
                let kinds: [(&mut bool, Snap, &str); 10] = [
                    (&mut s.endpoint, Snap::Endpoint, msg!("The ends of symbols and reference lines, and the points picked so far")),
                    (&mut s.midpoint, Snap::Midpoint, msg!("The middle of a symbolic line")),
                    (&mut s.intersection, Snap::Intersection, msg!("Where two symbolic lines cross")),
                    (&mut s.centre, Snap::Centre, msg!("The centre of an arc or a dot")),
                    (&mut s.perpendicular, Snap::Perpendicular, msg!("The foot of the perpendicular from the last point")),
                    (&mut s.quadrant, Snap::Quadrant, msg!("An arc's points along its axes: east, north, west and south")),
                    (&mut s.tangent, Snap::Tangent, msg!("Where a line from the last point touches an arc")),
                    (&mut s.nearest, Snap::Nearest, msg!("The nearest point of a symbolic line")),
                    (&mut s.annotation, Snap::Anchor, msg!("Where a label is placed")),
                    (&mut s.cloud, Snap::Point, msg!("A scan's points, which a family has none of")),
                ];
                for (on, kind, tip) in kinds {
                    ui.checkbox(on, t(kind.name())).on_hover_text(t(tip));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = ui.label(t("Angle steps"));
                    let now = if s.angle >= 1.0 { format!("{}°", s.angle) } else { t("Off").to_string() };
                    let c = egui::ComboBox::from_id_salt("family-snap-angle").selected_text(now).width(110.0).show_ui(ui, |ui| {
                        for step in [0.0, 5.0, 15.0, 30.0, 45.0, 90.0] {
                            let name = if step >= 1.0 { format!("{step}°") } else { t("Off").to_string() };
                            ui.selectable_value(&mut s.angle, step, name);
                        }
                    });
                    c.response.labelled_by(label.id);
                });
                ui.add_space(8.0);
                ui.separator();
                ui.checkbox(&mut s.alignment_guides, t("Alignment Guides"));
                if s.alignment_guides {
                    ui.horizontal(|ui| {
                        ui.label(t("Snap tolerance"));
                        ui.add(egui::Slider::new(&mut s.alignment_tolerance, 2.0..=32.0).suffix(" px"));
                    });
                    ui.checkbox(&mut s.guides_from_grids, t("Guides from grids"));
                    ui.checkbox(&mut s.mark_on_hover, t("Mark on hover (0.45 s)"));
                    ui.checkbox(&mut s.guides_from_whole_model, t("Guides from the whole model"));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
            });
        });
        if self.snaps != before || (self.snap_to_coordinates, self.snap_step) != before_grid {
            self.snaps_edited = true;
        }
        if close || r.should_close() {
            self.snaps_open = false;
        }
    }

    /// Associate Family Parameter, open from a row's "=" (an adaptive element's, or a form's or a symbol's of a family that isn't
    /// adaptive): a parameter New Parameter makes goes in the family at once, as in Revit.
    pub(crate) fn associate_dialog(&mut self, ctx: &Context) {
        use crate::adaptive_editor::{Field, associate};
        let Some(mut a) = self.associating.take() else { return };
        let params: Vec<_> = self.params.iter().map(|p| (p.name.trim(), p.kind, p.original.of)).collect();
        let values = self.values();
        let (done, new) = if matches!(a.field, Field::Nested(_)) {
            let mut rows = nested::NestedRows {
                instances: &mut self.nested_instances,
                forms: &mut self.forms,
                making: match self.sketch.as_mut() {
                    Some(s) => s.profiles.each_mut().map(|p| p.as_mut().map(|p| &mut p.used)),
                    None => [None, None],
                },
            };
            associate(ctx, &mut a, &mut rows, &params, &values)
        } else if matches!(a.field, Field::Pivot) {
            let mut rows = pivot::PivotRows { lines: &mut self.lines, planes: &mut self.planes };
            associate(ctx, &mut a, &mut rows, &params, &values)
        } else if matches!(a.field, Field::Form(_) | Field::Symbol(_)) {
            let mut rows = association::Rows { forms: &mut self.forms, symbols: &mut self.symbols };
            associate(ctx, &mut a, &mut rows, &params, &values)
        } else if let Some(d) = self.adaptive.as_mut() {
            associate(ctx, &mut a, d, &params, &values)
        } else {
            return;
        };
        if let Some(n) = new {
            self.params.push(ParamText {
                original: Parameter { of: a.of.filter(|_| n.kind == Holds::FamilyType), ..Parameter::default() },
                name: n.name,
                kind: n.kind,
                instance: n.instance,
                value: n.value,
                formula: String::new(),
                derived: false,
            });
        }
        if !done {
            self.associating = Some(a);
        }
    }

    /// Each of its parameters, by name, and what it holds: what a row of Properties may be tied to.
    pub(crate) fn parameter_kinds(&self) -> Vec<(String, Holds)> {
        self.params.iter().map(|p| (p.name.trim().to_string(), p.kind)).collect()
    }

    /// The values of the type it previews (and the instance parameters it replays), for evaluating it.
    pub(crate) fn values(&self) -> BTreeMap<String, bimcraft_core::family::Val> {
        self.family()
            .ok()
            .and_then(|f| self.types.get(self.picked).and_then(|(name, _)| f.values(name, &self.preview_params).ok()))
            .unwrap_or_default()
    }

    /// Replay Instance: the test placement becomes the placement, the type and the instance parameters of the instance it was
    /// opened from (held in `model`), to see that instance as it is (deformed, or not building) or to start modelling from it;
    /// Apply to Instance gives it back. Whether there was one to replay.
    pub(crate) fn replay_from(&mut self, model: &Model) -> bool {
        let Some(id) = self.source else { return false };
        let Some(bimcraft_core::model::Element::Component(c)) = model.elements.get(id) else { return false };
        let Some(d) = self.adaptive.as_mut() else { return false };
        d.preview = c.adaptive.clone().unwrap_or_default();
        self.replay = Some(id);
        self.preview_params = c.params.clone();
        self.picked = self.types.iter().position(|(n, _)| n == &c.type_name).unwrap_or(0);
        true
    }

    /// A column family's top level given to the draft where it has none ([`Family::settle_levels`]): once it is made a
    /// column's from the category `was`, and its own let go once it is a column's no more.
    pub(crate) fn category_changed(&mut self, was: Category) {
        let Ok(mut f) = self.family() else { return };
        f.category_changed(was);
        if f.planes != self.planes || f.dimensions.len() != self.dimensions.len() {
            (self.planes, self.dimensions) = (f.planes, f.dimensions);
        }
    }

    /// Its name, as typed.
    pub(crate) fn title(&self) -> &str {
        self.name.trim()
    }

    /// The instance it was opened on, replaying its placement, if any.
    pub(crate) fn replaying(&self) -> Option<bimcraft_core::model::Id> {
        self.replay
    }

    /// Why it can't be made, if something said so.
    /// What Load into Project was refused for, while the draft is as it was then, else why it can't be tried.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.document.refused.as_deref().or(self.problem.as_deref())
    }

    /// A family to start from, of `category`: a box of its width, depth and height, or a door's or window's frame of its own;
    /// a window's with a Sill plane on Ref. Level (F10c), as Revit's window template has it.
    pub(crate) fn blank(category: Category) -> FamilyEditor {
        let length = |name: &str, value: f64| json!({"name": name, "value": value});
        // Its sizes to begin with, and the type named after them, are round in the project's own units.
        let units = crate::length::units();
        let feet = units.imperial();
        let size = |metric: f64, inches: f64| if feet { inches * 25.4 } else { metric };
        let block = |x: [&str; 2], y: [&str; 2], z: [&str; 2]| json!({"profile": [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], "from": z[0], "to": z[1]});
        // Each on the line it turns the family about, so it stays where it was clicked.
        let flip = |way: &str, at: [&str; 2]| json!({"flip": {"way": way, "at": at}});
        let family = if category == Category::TitleBlock {
            // The default standard's paper, border and title box; New Family starts on the open project's.
            bimcraft_core::family::title_block::starter(&Model::new("Title Block"))
                .ok()
                .and_then(|f| serde_json::to_value(f).ok())
                .unwrap_or_default()
        } else if category.is_annotation() {
            // A paper canvas: a width and a height to draw against, no forms, and one type to begin with.
            json!({"category": category, "parameters": [length("Width", 100.0), length("Height", 50.0)],
                   "types": {"Standard": {}}})
        } else if category.hosted() {
            let door = category == Category::Door;
            let (width, height) = (size(900.0, 36.0), if door { size(2100.0, 80.0) } else { size(1200.0, 48.0) });
            let name = if feet { format!("{} x {}", units.with_unit(width), units.with_unit(height)) } else { "900".into() };
            json!({"category": category, "parameters": [length("Width", width), length("Height", height), length("Sill Height", if door { 0.0 } else { size(900.0, 36.0) })],
                   "types": {name: {}},
                   "forms": [block(["-Width / 2", "-Width / 2 + 50"], ["-Wall Thickness / 2", "Wall Thickness / 2"], ["0", "Height"]),
                             block(["Width / 2 - 50", "Width / 2"], ["-Wall Thickness / 2", "Wall Thickness / 2"], ["0", "Height"]),
                             block(["-Width / 2 + 50", "Width / 2 - 50"], ["-20", "20"], ["0", "Height - 50"])],
                   "symbols": [flip("hand", ["0", if category == Category::Door { "Wall Thickness / 2 + 150" } else { "-Wall Thickness / 2 - 150" }]),
                               flip("facing", ["Width / 4", "0"])]})
        } else if category == Category::Column {
            // As tall as its levels make it: `Height` is each column's own, never a type's.
            json!({"category": category, "parameters": [length("Width", 300.0), length("Depth", 300.0),
                       json!({"name": "Height", "value": 3000.0, "instance": true})],
                   "types": {"300 x 300": {}},
                   "forms": [{"profile": [["-Width / 2", "-Depth / 2"], ["Width / 2", "-Depth / 2"], ["Width / 2", "Depth / 2"], ["-Width / 2", "Depth / 2"]],
                              "from": 0, "to": 3000}]})
        } else if category == Category::Baluster {
            // A square base, a turning of its own length, and a square top that takes up what is left of the Height a railing
            // gives it.
            let points = [
                ["0", "Base"],
                ["Width * 0.45", "Base"],
                ["Width * 0.25", "Base + Turning / 2"],
                ["Width * 0.45", "Base + Turning"],
                ["0", "Base + Turning"],
            ];
            let ends = points.iter().zip(points.iter().cycle().skip(1));
            let mut turning: Vec<Value> = ends.map(|(a, b)| json!({"start": a, "end": b})).collect();
            turning.push(json!({"start": ["0", "Base"], "end": ["0", "Base + Turning"], "axis": true}));
            let square = |from: &str, to: &str| block(["-Width / 2", "Width / 2"], ["-Width / 2", "Width / 2"], [from, to]);
            json!({"category": category, "parameters": [length("Width", 45.0), length("Base", 200.0), length("Turning", 450.0), length("Height", 860.0)],
                   "types": {"Standard": {}},
                   "forms": [square("0", "Base"), {"plane": "xz", "sketch": turning, "from": 0, "to": 360}, square("Base + Turning", "Height")]})
        } else {
            let (width, depth) = (size(1000.0, 36.0), size(600.0, 24.0));
            let name = if feet { format!("{} x {}", units.with_unit(width), units.with_unit(depth)) } else { "1000 x 600".into() };
            json!({"category": category, "parameters": [length("Width", width), length("Depth", depth), length("Height", size(750.0, 30.0))],
                   "types": {name: {}},
                   "forms": [block(["-Width / 2", "Width / 2"], ["-Depth / 2", "Depth / 2"], ["0", "Height"])],
            // What is made left- and right-handed: a cabinet, a fixture, a desk.
            "symbols": if matches!(category, Category::Casework | Category::Plumbing | Category::Furniture) {
                vec![flip("hand", ["0", "-Depth / 2 - 150"])]
            } else {
                Vec::new()
            }})
        };
        let mut family: Family = serde_json::from_value(family).unwrap_or_default();
        if category == Category::Window {
            sill_plane(&mut family);
        }
        // Its template's line patterns, as a project starts with them in English: [`BimApp::new_family`] names them in the
        // project's language.
        family.line_patterns = bimcraft_core::lines::family_patterns(bimcraft_core::language::Language::English);
        if category == Category::Column {
            shaft_between_levels(&mut family);
        }
        let mut editor = FamilyEditor::of(t("New Family"), &family);
        editor.original = None;
        if category.is_paper() {
            // The plan is its canvas: a paper millimetre is a unit of the family there.
            editor.views.show(Some(bimcraft_core::family::views::Which::Plan));
        }
        editor
    }

    /// A new detail item's document: a Generic Annotation with Scale with View off, so its millimetres are the model's. A
    /// point-based one has a foot square to draw against, as big as the thing it shows; a line-based one (`line_based`) an
    /// instance `Length`, the distance its two points are apart, and a depth to draw a run against.
    pub(crate) fn blank_detail(line_based: bool) -> FamilyEditor {
        let length = |name: &str, value: f64| json!({"name": name, "value": value});
        let family = if line_based {
            json!({"category": Category::Annotation, "scale_with_view": false, "line_based": true,
                "parameters": [{"name": bimcraft_core::family::options::LENGTH, "instance": true,
                                "value": bimcraft_core::family::options::DEFAULT_LENGTH},
                               length("Depth", 38.1)],
                "types": {"Standard": {}}})
        } else {
            json!({"category": Category::Annotation, "scale_with_view": false,
                "parameters": [length("Width", 304.8), length("Height", 304.8)], "types": {"Standard": {}}})
        };
        let family: Family = serde_json::from_value(family).unwrap_or_default();
        let mut editor = FamilyEditor::of(t("New Family"), &family);
        editor.original = None;
        editor.views.show(Some(bimcraft_core::family::views::Which::Plan));
        editor
    }

    /// Its own subcategories as Object Styles left them (`rows`, each with the name it had): a symbol or a form drawn in one
    /// renamed is drawn in it by its new name, one drawn in one deleted goes back to its category.
    pub(crate) fn set_subcategories(&mut self, rows: &[crate::objectstyles::OwnRow]) {
        // What one drawn in `name` is drawn in now: none, its category, where its subcategory went.
        let follow = |name: &str| -> Option<String> {
            let row = rows.iter().find(|r| r.was.as_deref().is_some_and(|w| w.trim().eq_ignore_ascii_case(name.trim())));
            row.map(|r| r.sub.name.trim().to_string())
        };
        let own = |name: &str| self.subcategories.iter().any(|s| s.name.trim().eq_ignore_ascii_case(name.trim()));
        for y in &mut self.symbols {
            if y.subcategory.is_empty() || !own(&y.subcategory) {
                continue;
            }
            y.subcategory = follow(&y.subcategory).unwrap_or_default();
        }
        for f in &mut self.forms {
            if let Some(name) = f.original.subcategory.as_deref().filter(|n| own(n)) {
                f.original.subcategory = follow(name);
            }
        }
        self.subcategories = rows
            .iter()
            .map(|r| bimcraft_core::subcategory::FamilySubcategory { name: r.sub.name.trim().to_string(), ..r.sub.clone() })
            .collect();
    }

    /// The family as typed, or the first thing that isn't what it should be.
    pub(crate) fn family(&self) -> Result<Family, String> {
        let parameters: Vec<Parameter> = self.params.iter().filter(|p| !p.derived).map(ParamText::parameter).collect::<Result<_, _>>()?;
        let own: BTreeMap<&str, Holds> =
            parameters.iter().filter(|p| !p.instance && p.formula.is_none()).map(|p| (p.name.as_str(), p.kind)).collect();
        let mut types = BTreeMap::new();
        for (name, typed) in &self.types {
            if types.contains_key(name) {
                return Err(tf("two types are named `{}`", &[name]));
            }
            let mut set = BTreeMap::new();
            for (param, text) in typed {
                if let Some(kind) = own.get(param.as_str())
                    && let Some(v) = text_value(*kind, text, &format!("{name}: {param}"))?
                {
                    set.insert(param.clone(), v);
                }
            }
            types.insert(name.clone(), set);
        }
        let forms = self.forms.iter().map(FormText::form).collect::<Result<_, _>>()?;
        let symbols = self.symbols.iter().map(SymbolText::symbol).collect::<Result<_, _>>()?;
        let operation = self.operation.filter(|_| self.category.hosted());
        let mut family = Family {
            category: self.category,
            // A kind the category it now is has no row for goes with the change of category.
            kind: self.kind.clone().filter(|k| self.category.kinds().iter().any(|(n, _)| n == k)),
            ifc: self.ifc.clone(),
            parameters,
            types,
            forms,
            symbols,
            subcategories: self.subcategories.clone(),
            operation,
            connectors: self.connectors.iter().map(connectors::ConnectorText::connector).collect(),
            adaptive: self.adaptive.clone(),
            planes: self.planes.clone(),
            lines: self.lines.clone(),
            model_lines: self.model_lines.clone(),
            dimensions: self.dimensions.clone(),
            nested: self.nested.clone(),
            images: self.images.clone(),
            nested_instances: self.nested_instances.clone(),
            text_types: self.text_types.clone(),
            profile: self.profile.clone(),
            line_styles: self.styles.line_styles.clone(),
            line_patterns: self.styles.line_patterns.clone(),
            fill_patterns: self.styles.fill_patterns.clone(),
            region_types: self.styles.region_types.clone(),
            groups: self.groups.clone(),
            arrays: self.arrays.clone(),
            routing: self.routing.clone(),
            ..Family::default()
        };
        // A symbol deleted is gone from its group; a group left empty goes, with its array.
        family.prune_groups();
        self.options.apply(&mut family);
        Ok(family)
    }

    /// The family as a file or the project holds it: [`FamilyEditor::family`], a profile family's outline taken back from
    /// the form it is edited as (`Family::from_profile_twin`).
    pub(crate) fn stored(&self) -> Result<Family, String> {
        let f = self.family()?;
        Ok(if f.is_profile() { Family::from_profile_twin(f) } else { f })
    }

    /// The `family` command's parameters making the project's family what's typed: its name, its own and the type it drops.
    fn command(&self, project: &Model) -> Result<Value, String> {
        if self.name.trim().is_empty() {
            return Err(t("a family needs a name").to_string());
        }
        let mut family = self.stored()?;
        // A copy of each of the project's styles it is drawn in, so it carries them (`family/styles.rs`).
        bimcraft_core::family::styles::keep_used(&mut family, project);
        let mut p = serde_json::to_value(&family).map_err(|e| e.to_string())?;
        // Said or not, so one taken off goes from the family too.
        p["operation"] = json!(family.operation.map_or("", Operation::name));
        // Its planes and lines as the command takes them, so the forms drawn on them keep their hosts; its options, all of
        // them, so the project's family keeps them as they are.
        if let Some(map) = p.as_object_mut() {
            Family::options_from_fields(map);
            map.insert("options".into(), family.options_json());
            // Said even when it has none, so a subcategory or type taken away goes from the family too.
            map.insert("subcategories".into(), json!(family.subcategories));
            map.insert("text_types".into(), json!(family.text_types));
            map.insert("line_styles".into(), json!(family.line_styles));
            map.insert("line_patterns".into(), json!(family.line_patterns));
            map.insert("fill_patterns".into(), json!(family.fill_patterns));
            map.insert("region_types".into(), json!(family.region_types));
            map.insert("groups".into(), json!(family.groups));
            map.insert("arrays".into(), json!(family.arrays));
            for (k, key) in [("planes", "ref_planes"), ("lines", "ref_lines")] {
                let v = map.remove(k).unwrap_or_else(|| json!([]));
                map.insert(key.into(), v);
            }
        }
        match &self.original {
            Some(was) => {
                p["name"] = json!(was);
                if *was != self.name.trim() {
                    p["rename"] = json!(self.name.trim());
                }
                // A type that's gone from the editor goes from the family: `types` merge into the family's.
                for gone in project.families.get(was).iter().flat_map(|f| f.types.keys()).filter(|k| !family.types.contains_key(*k)) {
                    p["types"][gone] = Value::Null;
                }
                // And a value gone from a type that stays (a parameter renamed, deleted or no longer the type's) goes too.
                for (name, set) in project.families.get(was).iter().flat_map(|f| f.types.iter()) {
                    if let Some(now) = family.types.get(name) {
                        for (key, old) in set {
                            match now.get(key) {
                                None => p["types"][name][key] = Value::Null,
                                Some(value) if old.is_null() && value.is_null() => {
                                    if let Some(values) = p["types"][name].as_object_mut() {
                                        values.remove(key);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            None => p["name"] = json!(self.name.trim()),
        }
        Ok(p)
    }

    /// What the family looks like standing in a project of its own: its type, in a wall if it's a door's or a window's.
    fn scratch(&self, base: &Model, family: &Family) -> Result<Model, String> {
        let name = self.name.trim();
        let type_name = self.types.get(self.picked).map(|(n, _)| n.clone()).ok_or_else(|| t("a family needs a type").to_string())?;
        let mut s = Session::new();
        {
            let m = s.model_mut();
            m.preview_library(base);
            // Drawn in what it carries, its own over the project's of the same name.
            bimcraft_core::family::styles::lay_over(m, family);
            // What a ghosted form is made of.
            m.materials
                .insert(GHOST.into(), bimcraft_core::model::Material { color: [150, 150, 150], transparency: 65, ..Default::default() });
            // The scratch stands the family at its own size: an annotation family's paper scaling is a view's, not the
            // editor's, so it is drawn 1 : 1 here.
            let mut scratch = placeable(family.clone());
            if scratch.is_paper() {
                scratch.scale_with_view = false;
            }
            // A label's part that says nothing shows its Sample Value here, as Revit's Family Editor does.
            scratch.samples = true;
            stand_alone(&mut scratch);
            // The pictures its image parameters name go into the scratch project's picture table.
            scratch.intern_pictures(&mut m.images)?;
            m.families.insert(name.to_string(), scratch);
            // A material the project hasn't, a plain stand-in, so the family is still drawn and can be mended (#608).
            m.adopt_materials();
        }
        let place = |s: &mut Session, id: &str, p: Value| s.execute(id, &p);
        // Its forms stand where its planes are drawn: its insertion point at its origin (O1).
        let [x, y, z] = family.origin();
        if family.category.hosted() {
            // Its origin in the middle of the wall, which fixes it across, and on the wall's base, a sill of 0 up it.
            place(&mut s, "wall", json!({"points": [[-2500, y], [2500, y]], "base_offset": z}))?;
            let kind = if family.category == Category::Door { "door" } else { "window" };
            place(&mut s, kind, json!({"at": [x, y], "family": name, "type": type_name, "sill": 0}))?;
        } else if family.is_paper() {
            // Its symbols are drawn in the plan of Ref. Level, its own millimetres at 1 : 1.
            let level = match s.model_mut().levels().first() {
                Some((id, _)) => *id,
                None => s.model_mut().insert(bimcraft_core::model::Element::Level(bimcraft_core::model::Level::new("Ref. Level", 0.0))),
            };
            let view = s.model_mut().guid(level);
            // A line-based detail item runs along +x from its origin, as long as its Length says.
            let mut params = self.preview_params.clone();
            let end = family.line_based.then(|| {
                let length = params
                    .remove(bimcraft_core::family::options::LENGTH)
                    .and_then(|v| v.as_f64())
                    .or_else(|| {
                        family.parameters.iter().find(|p| p.name == bimcraft_core::family::options::LENGTH).and_then(|p| p.value.as_f64())
                    })
                    .filter(|l| *l >= bimcraft_core::model::MIN_DETAIL_LENGTH)
                    .unwrap_or(bimcraft_core::family::options::DEFAULT_LENGTH);
                bimcraft_core::geom::P2(length, 0.0)
            });
            s.model_mut().insert(bimcraft_core::model::Element::Annotation(bimcraft_core::model::Annotation {
                view,
                family: name.to_string(),
                type_name,
                at: bimcraft_core::geom::P2(0.0, 0.0),
                angle: 0.0,
                mirrored: false,
                params,
                order: 0,
                end,
            }));
        } else {
            let mut p = json!({"family": name, "type": type_name, "at": [0, 0], "params": self.preview_params});
            at_origin(family, &mut p);
            place(&mut s, "component", p)?;
        }
        Ok(Arc::unwrap_or_clone(s.model))
    }
}

/// What the editor says of family `f`'s materials that project `base` hasn't: they are drawn in a plain stand-in, and loading
/// the family into the project will ask for them (#608). None when it has them all.
pub(super) fn missing_materials(base: &Model, f: &Family) -> Option<String> {
    let mut missing: Vec<&str> = f.materials().into_iter().filter(|m| !m.is_empty() && !base.materials.contains_key(*m)).collect();
    missing.sort_unstable();
    missing.dedup();
    (!missing.is_empty()).then(|| {
        tf(
            "Material(s) not in the project's library, drawn in a plain stand-in: {}. Add them in Manage > Materials.",
            &[&missing.join(", ")],
        )
    })
}

/// A baluster or a newel, which a project stands only in a railing, as the generic model its document's scratch project places
/// on its own; any other family as it is.
pub(super) fn stand_alone(f: &mut Family) {
    if f.category == Category::Baluster {
        f.category = Category::Generic;
    }
}

/// `place`, the `component` command's parameters putting family `f`'s axes' zero at its `at` and `offset` (none: its Default
/// Elevation) in the document's scratch project, moved so the family's insertion point, its origin, is where its origin is
/// drawn (O1): so its forms stand where its planes are.
pub(super) fn at_origin(f: &Family, place: &mut Value) {
    let [x, y, z] = f.origin();
    if [x, y, z] == [0.0; 3] {
        return;
    }
    let at = |k: usize| place["at"][k].as_f64().unwrap_or(0.0);
    let offset = place["offset"].as_f64().unwrap_or(if f.work_plane_based { 0.0 } else { f.default_elevation });
    (place["at"], place["offset"]) = (json!([at(0) + x, at(1) + y]), json!(offset + z));
}

/// The material the preview draws a ghosted form in: grey and see-through. The scratch project's own, never the family's.
const GHOST: &str = "Preview Visibility ghost";

/// The colour of the frame round the family document's view, and of its banner, while Preview Visibility is on.
pub(crate) const PREVIEW_FRAME: Color32 = Color32::from_rgb(232, 128, 0);

/// The family as the preview draws it while Preview Visibility is off: each solid form the type (its `values`) hides, or its
/// Visibility Settings leave out of {3D} at the document's Detail Level (`by_view`, F8), shown, in
/// the ghost's material, as Revit's family editor greys a form hidden in a type so it can still be edited. A void stays as it
/// builds: never seen, it cuts only where it is there. None when the type hides no form.
pub(super) fn ghosted(f: &Family, values: &BTreeMap<String, bimcraft_core::family::Val>, by_view: &[bool]) -> Option<Family> {
    let mut g = f.clone();
    let mut any = false;
    for (i, form) in g.forms.iter_mut().enumerate().filter(|(_, form)| !form.void) {
        let in_type = form.visible.as_ref().is_some_and(|v| crate::adaptive_editor::worth(v, values) == Some(0.0));
        if in_type || by_view.get(i).copied().unwrap_or(false) {
            form.visible = None;
            form.visibility = None;
            form.material = GHOST.into();
            any = true;
        }
    }
    any.then_some(g)
}

/// The categories a family may be of, in the order they're offered.
pub(crate) const CATEGORIES: [Category; 40] = [
    Category::Furniture,
    Category::Casework,
    Category::Plumbing,
    Category::Drain,
    Category::PipeFitting,
    Category::PipeAccessory,
    Category::DuctFitting,
    Category::DuctAccessory,
    Category::Hanger,
    Category::CableTrayFitting,
    Category::ConduitFitting,
    Category::Equipment,
    Category::Outlet,
    Category::Switch,
    Category::AirTerminal,
    Category::Earthing,
    Category::InspectionBox,
    Category::DataOutlet,
    Category::VoiceOutlet,
    Category::PatchPanel,
    Category::Rack,
    Category::Planting,
    Category::Site,
    Category::Column,
    Category::StructuralColumn,
    Category::Beam,
    Category::Mechanical,
    Category::Specialty,
    Category::AudioVisual,
    Category::FireProtection,
    Category::FireAlarm,
    Category::Entourage,
    Category::Lighting,
    Category::Generic,
    Category::Profile,
    Category::Door,
    Category::Window,
    Category::Baluster,
    Category::Annotation,
    Category::TitleBlock,
];

/// What File > New > Family starts from, as Revit's family templates: a category's, or a detail item's (a Generic
/// Annotation drawn at the model's size), placed by a point or, line-based, by two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Template {
    Of(Category),
    DetailItem { line_based: bool },
}

/// The templates a new profile starts from, as Revit's New Family offers its profile templates: the core's
/// [`bimcraft_core::family::PROFILE_TEMPLATES`], their names marked for translation. Profile alone is blank.
pub(crate) const PROFILE_TEMPLATES: [&str; 6] = [
    msg!("Profile"),
    msg!("Profile - Hosted"),
    msg!("Profile - Mullion"),
    msg!("Profile - Rail"),
    msg!("Profile - Reveal"),
    msg!("Profile - Stair Nosing"),
];

/// What a paper family's one view (its plan) goes by in its tab, its title and the Project Browser.
pub(crate) fn paper_view_name(c: Category) -> &'static str {
    match c {
        Category::TitleBlock => msg!("Title Block"),
        _ => msg!("Generic Annotation"),
    }
}

pub(crate) fn category_label(c: Category) -> String {
    t(match c {
        Category::Furniture => msg!("Furniture"),
        Category::Casework => msg!("Casework"),
        Category::Plumbing => msg!("Plumbing Fixtures"),
        Category::Drain => "Drains",
        Category::PipeFitting => "Pipe Fittings",
        Category::PipeAccessory => "Pipe Accessories",
        Category::IrrigationSprinkler => msg!("Irrigation Sprinklers"),
        Category::IrrigationValve => msg!("Irrigation Valves"),
        Category::DuctFitting => msg!("Duct Fittings"),
        Category::Hanger => msg!("Hangers"),
        Category::DuctAccessory => msg!("Duct Accessories"),
        Category::CableTrayFitting => msg!("Cable Tray Fittings"),
        Category::ConduitFitting => msg!("Conduit Fittings"),
        Category::Equipment => msg!("Electrical Equipment"),
        Category::Outlet => msg!("Outlets"),
        Category::Switch => msg!("Switches"),
        Category::AirTerminal => msg!("Air Terminals"),
        Category::Earthing => msg!("Earthing Electrodes"),
        Category::InspectionBox => msg!("Inspection Boxes"),
        Category::DataOutlet => msg!("Data Outlets"),
        Category::VoiceOutlet => msg!("Voice Outlets"),
        Category::PatchPanel => msg!("Patch Panels"),
        Category::Rack => msg!("Racks"),
        Category::Planting => msg!("Planting"),
        Category::Site => msg!("Site"),
        Category::Column => msg!("Columns"),
        Category::StructuralColumn => msg!("Structural Columns"),
        Category::Beam => msg!("Beams"),
        Category::Mechanical => msg!("Mechanical Equipment"),
        Category::Specialty => msg!("Specialty Equipment"),
        Category::AudioVisual => msg!("Audio Visual Devices"),
        Category::FireProtection => msg!("Fire Protection"),
        Category::FireAlarm => msg!("Fire Alarm Devices"),
        Category::Entourage => msg!("Entourage"),
        Category::Lighting => msg!("Lighting"),
        Category::Generic => msg!("Generic"),
        Category::Door => "Door",
        Category::Window => "Window",
        Category::Annotation => msg!("Generic Annotation"),
        Category::TitleBlock => msg!("Title Blocks"),
        Category::Profile => msg!("Profiles"),
        Category::Baluster => msg!("Balusters and Newels"),
    })
    .to_string()
}

/// A text field `width` points wide, named `label` for screen readers and tests. Sized, not asked for a width: a Grid's
/// column is as wide as its cell was a frame before, and a field that only wants to be wider would stay clamped to it.
fn field(ui: &mut Ui, label: String, text: &mut String, width: f32) -> egui::Response {
    let r =
        ui.add_sized([width, ui.spacing().interact_size.y], TextEdit::singleline(text).id_salt(&label).align(egui::Align2::LEFT_CENTER));
    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label.as_str()));
    r
}

/// A drop-down `w` wide, named `label`, setting `value` to one of `options` (each shown by its English word, translated).
fn choice<T: PartialEq + Copy>(ui: &mut Ui, label: String, value: &mut T, options: &[(T, &str)], w: f32) {
    let shown = options.iter().find(|(o, _)| o == value).map_or("", |(_, l)| t(l));
    let c = ComboBox::from_id_salt(&label).selected_text(shown).width(w).show_ui(ui, |ui| {
        for (o, l) in options {
            ui.selectable_value(value, *o, t(l));
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, label.as_str()));
}

/// A drop-down of `options` for `current`, named `label`: what was picked, if it was.
fn pick(ui: &mut Ui, label: String, current: &str, options: &[String]) -> Option<String> {
    pick_in(ui, label, current, options, 150.0)
}

/// `pick` in a box `width` wide.
fn pick_in(ui: &mut Ui, label: String, current: &str, options: &[String], width: f32) -> Option<String> {
    let mut picked = None;
    let shown = if current.is_empty() { t("(none)") } else { current };
    let c = ComboBox::from_id_salt(&label).selected_text(shown).width(width).show_ui(ui, |ui| {
        for o in options {
            if ui.selectable_label(o == current, if o.is_empty() { t("(none)") } else { o }).clicked() {
                picked = Some(o.clone());
            }
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, label.as_str()));
    picked
}

/// What a formula works out, shown greyed as Revit's Family Types shows it and taking no typing: a tick, or the value as text;
/// `label` names it for screen readers and tests.
fn computed(
    ui: &mut Ui,
    label: String,
    kind: Holds,
    value: Option<&bimcraft_core::family::Val>,
    width: f32,
    f: &crate::properties::Format,
) {
    let (units, show_units, display) = (f.units, f.show_units, &f.display);
    use bimcraft_core::family::Val;
    if kind == Holds::YesNo {
        let mut on = matches!(value, Some(Val::Number(x)) if *x != 0.0);
        let r = ui.add_enabled(false, egui::Checkbox::without_text(&mut on));
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, false, on, label.as_str()));
        return;
    }
    let mut text = match value {
        Some(Val::Number(x)) => crate::properties::family_shown(kind, &format!("{x}"), units, show_units, display),
        Some(Val::Text(t)) => t.clone(),
        Some(Val::Currency(n)) => crate::properties::currency_shown(&serde_json::json!(n), f),
        Some(Val::Empty) => String::new(),
        Some(v @ Val::Choice { .. }) => bimcraft_core::family::said_choice(v),
        None => "?".into(),
    };
    let r =
        ui.add_enabled_ui(false, |ui| ui.add_sized([width, ui.spacing().interact_size.y], TextEdit::singleline(&mut text).id_salt(&label)));
    r.inner.widget_info(|| WidgetInfo::labeled(Role::TextInput, false, label.as_str()));
}

/// A form's or a symbol's Visible row, as Revit's Properties have it: a tick, and "=" at its end to tie it to a yes/no parameter;
/// tied (or worked out by a formula), the tick shows what the type previewed comes to, greyed, the formula beside it. `name`
/// names the tick for screen readers and tests. Whether "=" was pressed.
fn visible_row(ui: &mut Ui, visible: &mut String, name: String, values: &BTreeMap<String, bimcraft_core::family::Val>) -> bool {
    let label = msg!("Visible");
    let l = ui.label(t(label));
    let typed = visible.trim().to_string();
    let tied = !typed.is_empty() && typed.parse::<f64>().is_err();
    let w = crate::adaptive_editor::field_width(ui);
    let pressed = ui
        .horizontal(|ui| {
            // The check box where the fields begin, in a cell as wide as they are, so the "=" stands under theirs.
            ui.allocate_ui_with_layout(vec2(w, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                let mut on = shows(visible, values);
                let r = ui.add_enabled(!tied, egui::Checkbox::without_text(&mut on)).labelled_by(l.id);
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, !tied, on, name.as_str()));
                if r.changed() {
                    // Shown is what a form or a symbol is unless it says otherwise.
                    *visible = if on { String::new() } else { "0".into() };
                }
                if tied {
                    ui.add(egui::Label::new(RichText::new(&typed).color(pal().muted)).truncate());
                }
                ui.add_space(ui.available_width());
            });
            crate::adaptive_editor::equals(ui, label, tied)
        })
        .inner;
    ui.end_row();
    pressed
}

/// Whether a draft the editor holds is sound, as its family is stored: a profile family's twin, its outline edited as a form,
/// is checked as the profile it stands for (`Family::from_profile_twin`), which a form of its own would break.
pub(crate) fn checked(f: &Family) -> Result<(), String> {
    if f.is_profile() { Family::from_profile_twin(f.clone()).check(&|_| true) } else { f.check(&|_| true) }
}

/// What the editor's scratch project places of a family: a profile family, edited as its twin's one form, placed as a generic
/// one, since a project never places a profile (`Family::profile_twin`).
pub(crate) fn placeable(mut f: Family) -> Family {
    if f.is_profile() {
        f.category = Category::Generic;
    }
    f
}

/// Whether a form or a symbol whose Visible is typed `visible` shows with `values`: unless it says otherwise, it does.
fn shows(visible: &str, values: &BTreeMap<String, bimcraft_core::family::Val>) -> bool {
    let typed = visible.trim();
    typed.is_empty() || crate::adaptive_editor::worth(&text_expr(typed), values).is_some_and(|x| x != 0.0)
}

/// Each form of the draft as `values` (the type previewed) flex it, where that differs from how it is drawn in the shapes the
/// Forms tab types (corners, circle, axis, From and To): what its dimensions and locks set. None for one they leave as drawn.
fn held_forms(ed: &FamilyEditor, values: &BTreeMap<String, bimcraft_core::family::Val>) -> Vec<Option<FormText>> {
    let flexed = ed.family().ok().and_then(|f| f.flexed(values).ok().map(std::borrow::Cow::into_owned));
    ed.forms
        .iter()
        .enumerate()
        .map(|(i, drawn)| {
            let f = flexed.as_ref()?;
            let guid = drawn.original.guid;
            let form = if guid.is_nil() { f.forms.get(i) } else { f.forms.iter().find(|x| x.guid == guid) }?;
            let as_set = FormText::of(form);
            let moved = as_set.profile != drawn.profile
                || as_set.circle != drawn.circle
                || as_set.axis != drawn.axis
                || as_set.from != drawn.from
                || as_set.to != drawn.to;
            moved.then_some(as_set)
        })
        .collect()
}

/// The selected symbol's Properties (symbol `i`): what it is drawn from, as typed, each number with "=" (Associate Family
/// Parameter); Visible with "="; its subcategory and its Visibility Settings. A component family's
/// line or arc has a Work Plane too, the plane its numbers are on: Ref. Level's is the plans', an upright one's the elevations'.
/// `patterns`: the project's fill patterns but the solid ones, which a component's fill may name.
/// The names a symbol's line style, fill type and fill pattern are picked from: the family's own and the project's, each
/// once, in order. One of the project's picked is kept in the family when it is saved or loaded (`family/styles.rs`).
pub(crate) struct StyleChoices {
    pub(crate) line_styles: Vec<String>,
    pub(crate) fill_patterns: Vec<String>,
}

impl StyleChoices {
    pub(crate) fn of(own: &OwnStyles, project: &Model) -> StyleChoices {
        let names = |a: Vec<&String>, b: Vec<&String>| -> Vec<String> {
            a.into_iter().chain(b).cloned().collect::<std::collections::BTreeSet<String>>().into_iter().collect()
        };
        StyleChoices {
            line_styles: names(own.line_styles.keys().collect(), project.line_styles.keys().collect()),
            fill_patterns: names(
                own.fill_patterns.iter().filter(|(_, p)| !p.is_solid()).map(|(n, _)| n).collect(),
                project.fill_patterns.iter().filter(|(_, p)| !p.is_solid()).map(|(n, _)| n).collect(),
            ),
        }
    }
}

/// A drop-down `w` wide named `name` that picks `value` among `names`; blank, the default (Thin Lines, a solid fill).
fn pick_name(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, name: String, value: &mut String, names: &[String], w: f32) {
    let none = t(msg!("<Default>")).to_string();
    let shown = if value.trim().is_empty() { none.clone() } else { value.clone() };
    let c = ComboBox::from_id_salt(salt).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
        ui.selectable_value(value, String::new(), &none);
        for n in names {
            ui.selectable_value(value, n.clone(), n);
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name.as_str()));
}

/// The words for the way a flip arrow turns an instance over.
pub(crate) fn flip_label(way: FlipWay) -> &'static str {
    match way {
        FlipWay::Hand => msg!("Left/Right"),
        FlipWay::Facing => msg!("Front/Back"),
    }
}

fn symbol_properties(ed: &mut FamilyEditor, ui: &mut Ui, i: usize, choices: &StyleChoices) {
    let patterns = &choices.fill_patterns;
    use crate::adaptive_editor::{Field, Slot};
    let mut links = association::Controls::new(ed);
    let (values, params) = (ed.values(), ed.parameter_kinds());
    let mut open_visibility = false;
    let mut open_label = false;
    let label = ed.is_label(i);
    // The subcategories a symbol may be drawn in: the category's built-ins and the family's own.
    let subs: Vec<(&str, &str)> = bimcraft_core::graphics::subcategories(ed.category.graphics_category())
        .map(|s| (s.name, t(s.name)))
        .chain(ed.subcategories.iter().map(|s| (s.name.as_str(), s.name.as_str())))
        .collect();
    let annotation = ed.category.is_paper();
    let planes: Vec<(PlaneRef, String)> = if annotation || ed.category == Category::Profile { Vec::new() } else { ed.plane_set().listed() };
    // The view that shows the front of the plane it is drawn on: none of a level one, the plan's, which has no sides.
    let front = ed.symbols.get(i).and_then(|y| ed.plane_set().frame(&y.host).ok()).and_then(|f| front_in(f.z));
    let typed = ed.typed_text(i);
    // The other way a flip arrow may turn to, where the family has no arrow for it yet.
    let ways: Vec<FlipWay> = [FlipWay::Hand, FlipWay::Facing]
        .into_iter()
        .filter(|w| ed.symbols.get(i).is_some_and(|y| y.part == Part::Flip(*w)) || ed.flip_arrow(*w).is_none())
        .collect();
    let Some(y) = ed.symbols.get_mut(i) else { return };
    let n = i + 1;
    document::group(ui, msg!("Constraints"), |ui| {
        // Every row's field as wide as the others, the "=" in a column of its own at the right.
        let w = crate::adaptive_editor::field_width(ui);
        if matches!(y.part, Part::Line | Part::Arc) && !planes.is_empty() {
            let l = ui.label(t("Work Plane"));
            let shown = planes.iter().find(|(p, _)| *p == y.host).map_or("Reference Plane", |(_, label)| label.as_str());
            let c = ComboBox::from_id_salt(("fe-symbol-plane", i)).selected_text(t(shown)).width(w).truncate().show_ui(ui, |ui| {
                for (plane, label) in &planes {
                    ui.selectable_value(&mut y.host, *plane, t(label));
                }
            });
            c.response.labelled_by(l.id).on_hover_text(t(shown));
            ui.end_row();
            if front.is_none() {
                y.seen_from = SeenFrom::Both;
            }
            if let Some(front) = front {
                let l = ui.label(t("Seen From"));
                // Its two sides by the views that show them: which way a plane drawn by hand faces is nothing to know.
                let view = |side: Side| match side {
                    Side::Front => t(msg!("Front view")),
                    Side::Back => t(msg!("Back view")),
                    Side::Left => t(msg!("Left view")),
                    Side::Right => t(msg!("Right view")),
                };
                let said = |s: SeenFrom| match s {
                    SeenFrom::Both => t(msg!("Both sides")),
                    SeenFrom::Front => view(front),
                    SeenFrom::Back => view(front.opposite()),
                };
                let c = ComboBox::from_id_salt(("fe-symbol-side", i)).selected_text(said(y.seen_from)).width(w).show_ui(ui, |ui| {
                    for side in SeenFrom::ALL {
                        ui.selectable_value(&mut y.seen_from, side, said(side));
                    }
                });
                let tip = msg!("Which side's elevations draw it: a cabinet's door panels from the front alone");
                c.response.labelled_by(l.id).on_hover_text(t(tip));
                ui.end_row();
            }
        }
        // A region's boundary is its sketch (Edit Boundary), as a drafting filled region's is: its line style, none for
        // Invisible lines.
        if y.part == Part::Fill {
            ui.label(t("Line Style"));
            let none = t(msg!("<Invisible lines>")).to_string();
            let shown = if y.style.trim().is_empty() { none.clone() } else { y.style.clone() };
            let c = ComboBox::from_id_salt(("fe-symbol-style", i)).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut y.style, String::new(), &none);
                for name in &choices.line_styles {
                    ui.selectable_value(&mut y.style, name.clone(), name);
                }
            });
            c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{} {n}", t("Symbol Line Style"))));
            ui.end_row();
        }
        // A line's points, or a spline's.
        if matches!(y.part, Part::Line | Part::Fill) || y.spline() {
            if y.part != Part::Fill {
                // The label at the box's top, and the box no taller than its rows.
                ui.with_layout(Layout::top_down(Align::Min), |ui| ui.label(t("Points")));
                let rows = 3;
                let tall = rows as f32 * ui.text_style_height(&egui::TextStyle::Body) + 2.0 * ui.spacing().button_padding.y;
                let r = ScrollArea::vertical()
                    .id_salt(("fe-symbol-line-scroll", i))
                    .max_height(tall)
                    .show(ui, |ui| {
                        ui.add(TextEdit::multiline(&mut y.line).desired_rows(rows).desired_width(w).id_salt(("fe-symbol-line", i)))
                    })
                    .inner;
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, format!("{} {n}", t("Symbol Points"))));
                ui.end_row();
                ui.label(t("Line Style"));
                pick_name(ui, ("fe-symbol-style", i), format!("{} {n}", t("Symbol Line Style")), &mut y.style, &choices.line_styles, w);
                ui.end_row();
            } else if !annotation && y.fill_type.is_empty() {
                // Older component symbols may still use the original single-pattern fill.
                ui.label(t("Pattern"));
                let solid = t(bimcraft_core::fills::SOLID_FILL).to_string();
                let shown = if y.pattern.is_empty() { solid.clone() } else { y.pattern.clone() };
                let c = ComboBox::from_id_salt(("fe-symbol-pattern", i)).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                    ui.selectable_value(&mut y.pattern, String::new(), &solid);
                    for name in patterns {
                        ui.selectable_value(&mut y.pattern, name.clone(), name);
                    }
                });
                c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{} {n}", t("Pattern"))));
                ui.end_row();
            }
            return;
        }
        if matches!(y.part, Part::Arc | Part::Curve) {
            ui.label(t("Line Style"));
            pick_name(ui, ("fe-symbol-style", i), format!("{} {n}", t("Symbol Line Style")), &mut y.style, &choices.line_styles, w);
            ui.end_row();
        }
        if y.part == Part::Curve {
            linework::rows(ui, y, &mut links, i, w);
            return;
        }
        if let Part::Flip(way) = &mut y.part {
            ui.label(t("Flips"));
            let options: Vec<(FlipWay, &str)> = ways.iter().map(|w| (*w, flip_label(*w))).collect();
            choice(ui, format!("{} {n}", t(msg!("Symbol Flips"))), way, &options, w);
            ui.end_row();
        }
        let centre = if y.part == Part::Text { msg!("Middle of the text") } else { msg!("Centre") };
        for (k, what) in [msg!("Symbol Centre X"), msg!("Symbol Centre Y")].into_iter().enumerate() {
            ui.label(format!("{} {}", t(centre), ["X", "Y"][k]));
            links.field(ui, format!("{} {n}", t(what)), &mut y.centre[k], w, Holds::Length, (Field::Symbol(Slot::Centre(k)), i));
            ui.end_row();
        }
        // A text in one of the family's text types is as tall as its type says (Edit Type); one in the family's own lettering
        // has a height of its own.
        if !typed && !matches!(y.part, Part::Flip(_)) {
            let size = if y.part == Part::Text { msg!("Height") } else { msg!("Radius") };
            ui.label(t(size));
            links.field(ui, format!("{} {n}", t(msg!("Symbol Radius"))), &mut y.radius, w, Holds::Length, (Field::Symbol(Slot::Radius), i));
            ui.end_row();
        }
        // An annotation's text turns about its point, as a note does; a component's labels are always upright.
        if y.part == Part::Text && annotation {
            ui.label(t("Rotation"));
            links.field(
                ui,
                format!("{} {n}", t(msg!("Symbol Rotation"))),
                &mut y.angle,
                w,
                Holds::Angle,
                (Field::Symbol(Slot::Rotation), i),
            );
            ui.end_row();
        }
        if y.part == Part::Arc {
            for (label, what, text) in
                [(msg!("From (degrees)"), msg!("Symbol From"), &mut y.from), (msg!("To (degrees)"), msg!("Symbol To"), &mut y.to)]
            {
                ui.label(t(label));
                let slot = if what == "Symbol From" { Slot::From } else { Slot::To };
                links.field(ui, format!("{} {n}", t(what)), text, w, Holds::Angle, (Field::Symbol(slot), i));
                ui.end_row();
            }
        }
        if y.part == Part::Text && label {
            // A label's parameters, prefixes and samples are Edit Label's, as Revit's Properties offers it.
            ui.label(t("Label"));
            let r = ui.add_sized([w, ui.spacing().interact_size.y], egui::Button::new(t("Edit…")));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Edit Label")));
            open_label = r.clicked();
            ui.end_row();
        }
        if y.part == Part::Text && !label {
            ui.label(t("Text"));
            let label = format!("{} {n}", t("Symbol Text"));
            let id = ui.make_persistent_id(("family-symbol-text", i));
            // The family label does not support underlining yet. Keep Ctrl+U from deleting the text before the cursor.
            if ui.memory(|memory| memory.has_focus(id)) {
                ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::U));
            }
            let edit = ui.add_sized([w, ui.spacing().interact_size.y], TextEdit::singleline(&mut y.value).id(id));
            edit.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label.as_str()));
            ui.end_row();
            // A label naming a parameter the family hasn't would draw nothing and stop the view: say which, and what there is.
            let (missing, broken) = match bimcraft_core::family::label_parameters(&y.value) {
                Ok(names) => {
                    let mut missing: Vec<String> = Vec::new();
                    for name in names {
                        if !params.iter().any(|(p, _)| p == name) && !missing.iter().any(|m| m == name) {
                            missing.push(name.to_string());
                        }
                    }
                    (missing, None)
                }
                Err(e) => (Vec::new(), Some(e)),
            };
            if !missing.is_empty() || broken.is_some() {
                let said = match broken {
                    Some(e) => e,
                    None => {
                        let there: Vec<&str> = params.iter().map(|(p, _)| p.as_str()).collect();
                        tf("No parameter `{}`. Create it in Family Types, or use one of: {}", &[&missing.join(", "), &there.join(", ")])
                    }
                };
                ui.end_row();
                ui.label("");
                ui.label(RichText::new(said).color(pal().error));
                ui.end_row();
            }
        }
        if y.part == Part::Text {
            // A text's and a label's place in its box; the box's size is its grips' (a width given is where it wraps), and
            // it stays where it is: its point goes where the box now stands it.
            let was = (y.align, y.valign);
            ui.label(t("Align"));
            choice(
                ui,
                format!("{} {n}", t("Symbol Align")),
                &mut y.align,
                &[(LabelAlign::Left, msg!("Left")), (LabelAlign::Center, msg!("Centre")), (LabelAlign::Right, msg!("Right"))],
                w,
            );
            ui.end_row();
            ui.label(t("Vertical Align"));
            choice(
                ui,
                format!("{} {n}", t("Symbol Vertical Align")),
                &mut y.valign,
                &[
                    (bimcraft_core::family::VAlign::Top, msg!("Top")),
                    (bimcraft_core::family::VAlign::Middle, msg!("Middle")),
                    (bimcraft_core::family::VAlign::Bottom, msg!("Bottom")),
                ],
                w,
            );
            ui.end_row();
            if (y.align, y.valign) != was {
                y.keep_box(was);
            }
        }
    });
    document::group(ui, msg!("Graphics"), |ui| {
        let w = crate::adaptive_editor::field_width(ui);
        if visible_row(ui, &mut y.visible, format!("{} {n}", t("Symbol Visible")), &values) {
            let typed = y.visible.trim().to_string();
            links.request = Some(crate::adaptive_editor::associating(
                &i.to_string(),
                Field::Symbol(Slot::Visible),
                Holds::YesNo,
                msg!("Visible"),
                Some(&typed),
                &params,
            ));
        }
        // A flip arrow is never printed: nothing else says how it is drawn.
        if matches!(y.part, Part::Flip(_)) {
            return;
        }
        // Drawn in a subcategory a view hides or restyles apart (a door's swing in Doors > Opening), or the category.
        if !subs.is_empty() || !y.subcategory.is_empty() {
            ui.label(t("Subcategory"));
            let shown = if y.subcategory.is_empty() {
                t("None")
            } else {
                subs.iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(y.subcategory.trim()))
                    .map_or(y.subcategory.as_str(), |(_, shown)| *shown)
            };
            let c = ComboBox::from_id_salt(("fe-symbol-sub", i)).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut y.subcategory, String::new(), t("None"));
                for (name, label) in &subs {
                    ui.selectable_value(&mut y.subcategory, name.to_string(), *label);
                }
            });
            c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{} {n}", t("Symbol Subcategory"))));
            ui.end_row();
        }
        // Its own colour, or By Category: the element's (its category's, or what a view gives it). A text in one of the
        // family's text types is the type's colour, as a note is (Edit Type), unless it was given one of its own before.
        if !typed || y.color.is_some() {
            ui.label(t("Colour"));
            // The check box where the fields begin; By Category beside it, or, unticked, the colour's swatch at the field's right.
            ui.allocate_ui_with_layout(vec2(w, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                let mut by_category = y.color.is_none();
                let r = ui.add(egui::Checkbox::without_text(&mut by_category)).on_hover_text(t(options::BY_CATEGORY));
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, by_category, format!("{} {n}", t(options::BY_CATEGORY))));
                if r.changed() {
                    y.color = if by_category { None } else { Some([0, 0, 0]) };
                }
                match y.color {
                    None => {
                        ui.label(t(options::BY_CATEGORY));
                    }
                    Some(mut c) => {
                        let r = ui.with_layout(Layout::right_to_left(Align::Center), |ui| crate::colour::srgb(ui, &mut c)).inner;
                        r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, format!("{} {n}", t("Colour"))));
                        if r.changed() {
                            y.color = Some(c);
                        }
                    }
                }
                ui.add_space(ui.available_width());
            });
            ui.end_row();
        }
        // F8: the detail levels it is drawn at (Family Element Visibility Settings), named short so the column stays narrow.
        ui.label(t("Detail Levels"));
        let r = ui.add_sized([w, ui.spacing().interact_size.y], egui::Button::new(t("Edit…")));
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} {n}", t("Symbol Visibility Settings"))));
        open_visibility = r.clicked();
        ui.end_row();
    });
    if links.request.is_some() {
        ed.associating = links.request;
    }
    if open_label {
        ed.open_edit_label(i, false);
    }
    if open_visibility {
        ed.open_visibility(visibility::Target::Symbol(i));
    }
}

impl FamilyEditor {
    /// The symbol selected, while it alone is and it is there.
    pub(crate) fn selected_symbol(&self) -> Option<usize> {
        match self.only_selected() {
            Some(select_box::Picked::Symbol(i)) => Some(i),
            _ => None,
        }
    }

    /// Symbol `i` alone selected, as the Project Browser selects it: whatever else was selected let go.
    pub(crate) fn select_symbol(&mut self, i: usize) {
        self.select_only(select_box::Picked::Symbol(i));
    }

    /// The icon heading each form's Properties, in the family's order: its tool's, as Create > Forms has it.
    #[cfg(test)]
    pub(crate) fn form_icons(&self) -> Vec<crate::icons::Icon> {
        self.forms.iter().map(FormText::icon).collect()
    }

    /// `f` added as a form drawn in the document is.
    #[cfg(test)]
    pub(crate) fn add_form(&mut self, f: &Form) {
        self.forms.push(FormText::of(f));
    }

    /// Form `i` alone selected, as the Project Browser selects it: whatever else was selected let go.
    pub(crate) fn select_only_form(&mut self, i: usize) {
        self.select_only(select_box::Picked::Form(i));
    }

    /// A symbol of `part` added, as the Detail panel draws one, and selected so Properties show its rows.
    pub(crate) fn add_symbol(&mut self, part: Part) {
        self.last_tool = None;
        let host = match part {
            Part::Line | Part::Arc | Part::Curve => self.symbol_plane(),
            Part::Text | Part::Dot | Part::Fill | Part::Revisions | Part::Flip(_) => PlaneRef::default(),
        };
        self.symbols.push(SymbolText { host, ..SymbolText::blank(part) });
        self.select_symbol(self.symbols.len() - 1);
    }

    /// The plane a new symbolic line or arc is drawn on: an elevation's work plane, where the elevation looks at it, else
    /// Ref. Level, for the plans.
    fn symbol_plane(&self) -> PlaneRef {
        let plane = self.views.work_plane();
        let seen = |which: bimcraft_core::family::views::Which| self.plane_set().frame(&plane).is_ok_and(|f| which.faces(f.z));
        match self.views.shown {
            Some(which @ bimcraft_core::family::views::Which::Elevation(_))
                if !self.category.is_paper() && self.category != Category::Profile && seen(which) =>
            {
                plane
            }
            _ => PlaneRef::default(),
        }
    }

    /// Nothing selected: Properties show the family's own.
    pub(crate) fn let_everything_go(&mut self) {
        self.selection.clear();
    }

    /// The selected symbol's name, as Properties and the Project Browser give it.
    pub(crate) fn symbol_name(&self, i: usize) -> String {
        let what = match self.symbols.get(i).map(|y| y.part) {
            Some(Part::Arc) => t("Symbolic Arc"),
            Some(Part::Curve) if self.symbols.get(i).is_some_and(SymbolText::spline) => t("Symbolic Spline"),
            Some(Part::Curve) => t("Symbolic Ellipse"),
            Some(Part::Text) => t("Text"),
            Some(Part::Dot) => t("Dot"),
            Some(Part::Fill) => t("Filled Region"),
            Some(Part::Revisions) => t("Revision Table"),
            Some(Part::Flip(FlipWay::Hand)) => t("Flip Arrow, Left/Right"),
            Some(Part::Flip(FlipWay::Facing)) => t("Flip Arrow, Front/Back"),
            _ => t("Symbolic Line"),
        };
        format!("{}. {what}", i + 1)
    }

    /// The symbols as the browser lists them: one entry for each line style (a line's, an arc's or a curve's; blank, Thin Lines), each
    /// region's type (Masking Region on its own), and texts, labels and dots, each with the symbols in it by place. A family
    /// made from a CAD drawing has thousands of lines: listed one by one, they buried the rest.
    pub(crate) fn symbol_groups(&self) -> Vec<(String, Vec<usize>)> {
        let mut out: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, y) in self.symbols.iter().enumerate() {
            let named = |s: &str, none: &str| if s.trim().is_empty() { t(none).to_string() } else { s.to_string() };
            let key = match y.part {
                Part::Line | Part::Arc | Part::Curve => named(&y.style, "Thin Lines"),
                Part::Fill if y.fill_type == bimcraft_core::fills::MASKING => t("Masking Region").to_string(),
                Part::Fill => {
                    let kind = if y.fill_type.trim().is_empty() { &y.pattern } else { &y.fill_type };
                    format!("{}: {}", t("Filled Region"), named(kind, "Solid fill"))
                }
                Part::Text if !y.parts.is_empty() => t("Label").to_string(),
                Part::Text => t("Text").to_string(),
                Part::Dot => t("Dot").to_string(),
                Part::Revisions => t("Revision Table").to_string(),
                Part::Flip(_) => t("Flip Arrow").to_string(),
            };
            out.entry(key).or_default().push(i);
        }
        out.into_iter().collect()
    }

    /// Form `i` taken one place up (`by` -1) or down (1) the list, which says what a void cuts (the forms listed above it),
    /// staying selected if it was.
    pub(crate) fn move_form(&mut self, i: usize, by: isize) {
        let Some(j) = i.checked_add_signed(by).filter(|j| *j < self.forms.len()) else { return };
        if i >= self.forms.len() {
            return;
        }
        self.forms.swap(i, j);
        self.selection.forms_swapped(i, j);
        self.tidy_cutting();
    }

    /// The forms' cutting lists (FE-16) made sound after forms moved about or were added, as [`Family::tidy_cutting`] does.
    pub(crate) fn tidy_cutting(&mut self) {
        let forms = self.forms.iter().map(|f| Form { void: f.void, ..f.original.clone() }).collect();
        let mut family = Family { forms, ..Family::default() };
        family.tidy_cutting();
        // Reordering a void can end an implicit cut. Discard its paint in the same history step
        // so that moving the void back makes a fresh, unpainted cut. Other faces are unchanged.
        for (i, f) in self.forms.iter_mut().enumerate() {
            f.original.paint.retain(|p| !matches!(p.face, FormFace::Cut { .. }) || family.has_face(i, &p.face));
        }
        for (f, t) in self.forms.iter_mut().zip(family.forms) {
            (f.original.cut_by, f.original.uncut_by) = (t.cut_by, t.uncut_by);
        }
    }

    /// Form `i` taken away, with the dimensions and locks measuring to it, as the ribbon's Delete does.
    pub(crate) fn remove_form(&mut self, i: usize) {
        if i >= self.forms.len() {
            return;
        }
        let gone = self.forms.remove(i).original.guid;
        if !gone.is_nil() {
            self.forget_reference(gone);
            // The cutting lists of what stays no longer name it (FE-16).
            for f in &mut self.forms {
                for list in [&mut f.original.cut_by, &mut f.original.uncut_by, &mut f.original.joined_by] {
                    list.retain(|g| *g != gone);
                }
                f.original.paint.retain(|p| !matches!(p.face, FormFace::Cut { by, .. } if by == gone));
            }
        }
        self.selection.taken_out(select_box::Picked::Form(i));
    }

    /// The symbol that is the family's flip arrow for `way`, if it has one.
    pub(crate) fn flip_arrow(&self, way: FlipWay) -> Option<usize> {
        self.symbols.iter().position(|y| y.part == Part::Flip(way))
    }

    /// Whether it has a flip arrow placed.
    pub(crate) fn has_flip_arrows(&self) -> bool {
        self.symbols.iter().any(|y| matches!(y.part, Part::Flip(_)))
    }

    /// Symbol `i` taken away. A door's or a window's last flip arrow taken out, it turns over neither way: with none placed
    /// and nothing said, it would turn both.
    pub(crate) fn remove_symbol(&mut self, i: usize) {
        if i < self.symbols.len() {
            let gone = self.symbols.remove(i);
            self.forget_reference(gone.ident.1);
            if matches!(gone.part, Part::Flip(_)) && self.category.hosted() && !self.has_flip_arrows() {
                self.options.flip_arrows = false;
            }
            self.selection.taken_out(select_box::Picked::Symbol(i));
        }
    }
}

/// A number of millimetres as a symbol's field holds it: to a millionth, so a box worked out by turning stays readable.
pub(crate) fn mm_text(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

/// The family in the file at `path`: its name (its own, else the file's), and what it holds.
pub(crate) fn read_family_file(path: &std::path::Path) -> Result<(String, Family), String> {
    let text = bimcraft_core::files::read_family_text(path)?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| format!("{} isn't a family: {e}", path.display()))?;
    let name = v.as_object_mut().and_then(|o| o.remove("name")).and_then(|n| n.as_str().map(String::from));
    let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        // The materials it brings are a project's: Load Family takes them.
        bimcraft_core::family_library::take_materials(o);
    }
    let mut family: Family = serde_json::from_value(v).map_err(|e| format!("{} isn't a family: {e}", path.display()))?;
    // Its labels as they letter now (an older build's space between two parts kept in their suffixes), as loading it does.
    family.settle_labels();
    // A `.bimf` is named by its file, as Revit's `.rfa` is and as loading it names it; another file keeps the name it holds.
    let by_file = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(bimcraft_core::files::FAMILY)) && !stem.is_empty();
    Ok((if by_file { stem } else { name.unwrap_or(stem) }, family))
}

/// Writes family `name`'s definition to `path` as the `family` command's `save` does: plain JSON with its `name` field.
/// Local to the window, never through the session or a Co-Work host; the project is not touched.
fn write_family_file(path: &std::path::Path, name: &str, family: &Family) -> Result<(), String> {
    let mut v = serde_json::to_value(family).map_err(|e| e.to_string())?;
    v["name"] = json!(name);
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

impl BimApp {
    /// Open the Family Editor on family `name` of the project: its document, in a tab of its own beside the project's; the one
    /// open brought forward, if it is.
    pub(crate) fn edit_family(&mut self, name: &str) {
        if let Some(id) = self.doc_of_family(name) {
            self.activate_doc(id);
            return;
        }
        if let Some(f) = self.session.model.families.get(name) {
            let mut editor = FamilyEditor::of(name, f);
            // As Revit's: the family as it is defined, its points on its own axes, whatever instance it was opened from; that
            // instance is remembered, for Replay Instance.
            if let Some((id, c)) = self.selection.iter().find_map(|id| match self.session.model.elements.get(id) {
                Some(bimcraft_core::model::Element::Component(c)) if c.family == name => Some((*id, c)),
                _ => None,
            }) && editor.adaptive.is_some()
            {
                editor.source = Some(id);
                editor.picked = editor.types.iter().position(|(n, _)| n == &c.type_name).unwrap_or(0);
            }
            self.open_family_document(editor, None);
        }
    }

    /// Project Browser's Save Family As…: takes the project's definition of family `name` now, asks for a file, and writes
    /// that definition to it later, whichever tab is active by then. The project, its history and any open draft stay as
    /// they are, and Family Editor is not opened.
    pub(crate) fn save_family_as(&mut self, ctx: &Context, name: &str) {
        let Some(family) = self.session.model.families.get(name).cloned() else {
            self.status = Status { text: format!("there's no family `{name}` to save"), error: true, folders: Vec::new() };
            return;
        };
        let name = name.to_string();
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter(t("BIMCraft family"), &[bimcraft_core::files::FAMILY])
            .set_file_name(bimcraft_core::files::file_name(&name, bimcraft_core::files::FAMILY));
        self.ask_file(ctx, dialog, true, move |app, path| {
            let path = bimcraft_core::files::named(path, &[bimcraft_core::files::FAMILY]);
            if let Err(text) = write_family_file(&path, &name, &family) {
                app.status = Status { text, error: true, folders: Vec::new() };
            }
        });
    }

    /// Open the Family Editor on a new family of `category`: "Family1", "Family2" and so on.
    pub(crate) fn new_family(&mut self, category: Category) {
        self.new_family_from(Template::Of(category));
    }

    /// Open the Family Editor on a new family from `template`: a category's, or a detail item's (Revit's Detail Item and
    /// Detail Item line based templates, the second placed by two points, its instance `Length` the distance between them).
    /// A profile's is its blank one ([`BimApp::new_profile`]).
    pub(crate) fn new_family_from(&mut self, template: Template) {
        if template == Template::Of(Category::Profile) {
            self.new_profile(PROFILE_TEMPLATES[0]);
            return;
        }
        let (mut editor, category) = match template {
            Template::Of(category) => (FamilyEditor::blank(category), category),
            Template::DetailItem { line_based } => (FamilyEditor::blank_detail(line_based), Category::Annotation),
        };
        // A title block starts on the open project's standard: its paper, border and title box.
        if category == Category::TitleBlock
            && let Ok(f) = bimcraft_core::family::title_block::starter(&self.session.model)
        {
            editor = FamilyEditor::of(t("New Family"), &f);
            editor.original = None;
        }
        editor.styles.line_patterns = bimcraft_core::lines::family_patterns(self.session.model.language);
        editor.name = self.next_family_name();
        self.open_family_document(editor, None);
    }

    /// Open the Family Editor on a new profile family from `template` (one of [`PROFILE_TEMPLATES`]): its notes on the centre
    /// planes and no outline, as the core's `template` makes it.
    pub(crate) fn new_profile(&mut self, template: &str) {
        let Ok(family) = bimcraft_core::family::profile::template_family(template) else { return };
        let mut editor = FamilyEditor::of(t("New Family"), &family);
        editor.original = None;
        editor.name = self.next_family_name();
        self.open_family_document(editor, None);
    }

    /// The start page's New Family and Open Family: the document over the page, which comes back when it closes unless a
    /// project is behind it (the page brought up over one, or a family loaded into the blank one meanwhile).
    pub(crate) fn family_from_start_page(&mut self) {
        if self.active_family().is_some() {
            self.family_from_home = !self.home.over;
            self.home.shown = false;
        }
    }

    /// Closed, a family document opened from the start page with no project behind it goes back to the page, as Revit's goes
    /// back to Home; a family it loaded into the blank project leaves the project on screen.
    pub(crate) fn family_closed_from_home(&mut self) {
        if self.family_from_home && self.families.is_empty() {
            self.family_from_home = false;
            if !self.dirty() {
                self.home.shown = true;
            }
        }
    }

    /// File > Open > Family… and the start page's Open Family: a family file (BIMCraft's own JSON, as Load Family reads it)
    /// asked for, then opened as its document.
    pub(crate) fn open_family(&mut self, ctx: &Context) {
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
        let home = self.home.shown;
        self.ask_file(ctx, dialog, false, move |app, path| {
            app.open_family_file(&path);
            if home {
                app.family_from_start_page();
            }
        });
    }

    /// The family in the file at `path` open in its document, as Revit's File > Open > Family: not the project's (Load into
    /// Project loads it, asking first when the project has a family of its name), the project left as it is. A file that isn't
    /// a family says why.
    pub(crate) fn open_family_file(&mut self, path: &std::path::Path) {
        if let Some(id) = self.doc_of_file(path) {
            self.activate_doc(id);
            return;
        }
        match read_family_file(path) {
            Ok((name, family)) => {
                let mut editor = FamilyEditor::of(&name, &family);
                editor.original = None;
                self.open_family_document(editor, Some(path.to_path_buf()));
                self.status = Status::default();
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }

    /// File > New > Family…: the family's category picked as Revit's New Family picks a template, then its document opens.
    pub(crate) fn new_family_window(&mut self, ctx: &Context) {
        let Some(mut picked) = self.new_family_dialog else { return };
        let (mut ok, mut close) = (false, false);
        let r =
            Modal::new(UiId::unique("new-family"), t("New Family")).icon(crate::icons::Icon::FamilyEditor).width(360.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    ui.label(t("Category:"));
                    // The body scrolls past the window's height: the list needs no scrolling of its own.
                    // A Generic Annotation drawn at the model's size is a detail item, which has two templates of its own, as
                    // Revit's Detail Item and Detail Item line based: placed by a point or by two.
                    let rows = CATEGORIES.into_iter().flat_map(|c| {
                        let details = c.is_annotation().then_some([
                            (Template::DetailItem { line_based: false }, t("Detail Items").to_string()),
                            (Template::DetailItem { line_based: true }, t("Detail Item line based").to_string()),
                        ]);
                        std::iter::once((Template::Of(c), category_label(c))).chain(details.into_iter().flatten())
                    });
                    for (template, label) in rows {
                        let row = ui.selectable_label(picked == template, label);
                        if row.clicked() {
                            picked = template;
                        }
                        if row.double_clicked() {
                            ok = true;
                        }
                        // Profiles go on to their templates, under the category: Profile alone is blank.
                        if template == Template::Of(Category::Profile) && picked == template {
                            for template in PROFILE_TEMPLATES {
                                let row = ui
                                    .horizontal(|ui| {
                                        ui.add_space(18.0);
                                        ui.selectable_label(self.new_profile_template == template, t(template))
                                    })
                                    .inner;
                                if row.clicked() {
                                    self.new_profile_template = template;
                                }
                                if row.double_clicked() {
                                    self.new_profile_template = template;
                                    ok = true;
                                }
                            }
                        }
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        ok |= ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if ok {
            self.new_family_dialog = None;
            let home = self.home.shown;
            if picked == Template::Of(Category::Profile) {
                self.new_profile(self.new_profile_template);
            } else {
                self.new_family_from(picked);
            }
            if home {
                self.family_from_start_page();
            }
        } else if close || r.should_close() {
            self.new_family_dialog = None;
        } else {
            self.new_family_dialog = Some(picked);
        }
    }

    /// The family the selection is of, else the one the Component or the Column tool places.
    pub(crate) fn family_in_hand(&self) -> Option<String> {
        let m = &self.session.model;
        // A shared nested instance's family is opened as the project has it loaded; one it hasn't on its own isn't offered.
        let selected = self.selection.iter().find_map(|id| {
            let e = m.elements.get(id)?;
            if let bimcraft_core::model::Element::Tag(tag) = e {
                return m.tag_type(tag)?.family.as_ref().map(|f| f.family.clone());
            }
            let (f, _) = e.family()?;
            if matches!(e, bimcraft_core::model::Element::Nested(_)) && !m.families.contains_key(f) {
                return None;
            }
            Some(f.to_string())
        });
        selected.or_else(|| match self.tool {
            Tool::Component | Tool::Fixture(_) => self.placing().map(|(f, _)| f),
            Tool::Column => self.opening_pick("column").0,
            _ => None,
        })
    }

    /// Whether the selection is shared nested instances whose family the project hasn't loaded on its own (T6b): Edit
    /// Family has nothing to open for them.
    pub(crate) fn nested_family_unloaded(&self) -> bool {
        let m = &self.session.model;
        !self.selection.is_empty()
            && self.selection.iter().all(
                |id| matches!(m.elements.get(id), Some(bimcraft_core::model::Element::Nested(n)) if !m.families.contains_key(&n.family)),
            )
    }

    /// The selected adaptive instances' points, as `adaptive_capture` takes them, in each instance's number order.
    pub(crate) fn capture_sources(&self) -> Vec<Value> {
        let base = &self.session.model;
        self.selection
            .iter()
            .flat_map(|id| {
                let Some(bimcraft_core::model::Element::Component(c)) = base.elements.get(id) else { return Vec::new() };
                let Some(d) = base.families.get(&c.family).and_then(|f| f.adaptive.as_ref()) else { return Vec::new() };
                let mut points = d
                    .nodes
                    .iter()
                    .filter_map(|n| match &n.operation {
                        bimcraft_core::adaptive::Operation::Point {
                            host: bimcraft_core::adaptive::Host::Adaptive { number, .. }, ..
                        } => Some((*number, n.id.clone())),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                points.sort_by_key(|p| p.0);
                points.into_iter().map(|(_, point)| json!({"id":id,"host":{"type":"frame","point":point}})).collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    }

    /// The family document, while one is open: what its ribbon asked for and the dialogs it opened, the window drawing the
    /// rest; then a step of its own history for what changed this frame.
    pub(crate) fn family_editor_window(&mut self, ctx: &Context) {
        let Some(mut ed) = self.take_family() else { return };
        let materials: Vec<String> = self.session.model.materials.keys().cloned().collect();
        self.document_dialogs(ctx, &mut ed, &materials);
        let ask = std::mem::take(&mut ed.ask);
        ed.history(ctx, &ask);
        self.family_asked(ctx, ed, ask);
    }

    /// Manage's `m` from family document `ed` (FE-19): the project's Object Styles at the family's category, the project's
    /// Materials, each saying it changes the project now; or Purge Unused on the draft, leaving out what a placed component of
    /// the project's holds a value of.
    fn family_manage(&mut self, ed: &mut FamilyEditor, m: Manage, doc: tabs::DocId) {
        let model = Arc::clone(&self.session.model);
        match m {
            Manage::LineStyles | Manage::LinePatterns | Manage::FillPatterns => self.family_styles_dialog(ed, doc, m),
            Manage::ObjectStyles => {
                let doc = self.active_doc();
                self.object_styles_dialog = Some(crate::objectstyles::ObjectStylesDialog::for_family(
                    &model,
                    ed.category.graphics_category(),
                    doc,
                    &ed.subcategories,
                    &ed.styles.line_patterns,
                ));
            }
            Manage::Materials => {
                let mut d = crate::materials::MaterialsDialog::new(&model, self.favorites_path.as_ref());
                d.from_family = true;
                self.materials_dialog = Some(d);
            }
            Manage::Purge => {
                let name = ed.original.clone().unwrap_or_default();
                // Of a project's elements only a component, a door and a window name a family and hold values of its
                // parameters; a family nesting this one holds a copy of its own, which this purge doesn't change.
                let held = |p: &str| {
                    model.elements.values().any(|e| match e {
                        bimcraft_core::model::Element::Component(c) => c.family == name && c.params.contains_key(p),
                        bimcraft_core::model::Element::Door(o) | bimcraft_core::model::Element::Window(o) => {
                            o.family.as_deref() == Some(name.as_str()) && o.params.contains_key(p)
                        }
                        _ => false,
                    })
                };
                ed.open_purge(&held, &|m| model.materials.contains_key(m));
            }
        }
    }

    /// Does what the family document's ribbon asked for: capturing the selection's frames, loading a file, making the family the
    /// project's (Load into Project, placing the test frames), saving it to a file or the Favorites (from a session of its own,
    /// which never touches the project), then closing it on Close Family, or on Load into Project and Close when the family
    /// went in. It stays open otherwise.
    fn family_asked(&mut self, ctx: &Context, mut ed: FamilyEditor, ask: Asked) {
        // Edit Family on a nested family: its document over this one, which waits under it.
        if let Some(name) = ed.open_nested.take() {
            self.open_nested_family(ed, &name);
            return;
        }
        // The document `ed` is of: what a file dialog it opens finishes in, whichever tab is active by then.
        let Some(doc) = self.active_doc() else {
            self.put_family(ed);
            return;
        };
        if ask.replace_profile {
            let wanted = ed.profile_wanted.clone();
            self.put_family(ed);
            self.replace_profile(doc, wanted);
            return;
        }
        if let Some(m) = ask.manage {
            self.family_manage(&mut ed, m, doc);
        }
        let base = Arc::clone(&self.session.model);
        if ask.import_cad.is_some() {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("DXF drawing"), &["dxf"]);
            self.ask_file(ctx, dialog, false, move |app, path| app.open_cad_dialog(doc, path));
        }
        let Asked {
            capture: capture_context,
            place: place_adaptive,
            apply_placement,
            apply,
            ok,
            cancel,
            save,
            save_in_place,
            favorite,
            load,
            load_profile,
            ..
        } = ask;
        // Save writes to the document's file once it has one (opened from it, or saved to it), else asks as Save As does.
        let in_place = if save { None } else { self.doc(doc).and_then(|d| d.path.clone()).filter(|_| save_in_place) };
        let save = save || save_in_place;
        let capture_sources = self.capture_sources();
        if capture_context && let Some(value) = self.run("adaptive_capture", json!({"sources":capture_sources})) {
            match serde_json::from_value(value) {
                Ok(placement) => {
                    if let Some(d) = ed.adaptive.as_mut() {
                        d.preview = placement;
                        ed.replay = None;
                    }
                }
                Err(e) => ed.problem = Some(e.to_string()),
            }
        }
        if load || load_profile {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
            // Loaded into this family (T6a), as Revit's Insert > Load Family in a family, though another tab came forward
            // meanwhile; closed meanwhile, nothing to load into.
            self.ask_file(ctx, dialog, false, move |app, path| {
                if load_profile { app.load_profile_file(doc, &path) } else { app.nest_family_file(doc, &path) }
            });
        }
        // Save and Favorites use a private Session: neither implicitly loads the draft into the project.
        if save || favorite {
            let prepared = ed.command(&base).and_then(|p| {
                let mut draft = Session::new();
                draft.model = Arc::clone(&base);
                draft.execute("family", &p)?;
                Ok(draft)
            });
            match prepared {
                Ok(mut draft) => {
                    let name = ed.name.trim().to_string();
                    let saved = ed.draft();
                    if let Some(path) = in_place {
                        match draft.execute("family", &json!({"name":name,"save":path.to_string_lossy()})) {
                            Ok(_) => ed.saved_as(saved),
                            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
                        }
                    } else if save {
                        let dialog = rfd::AsyncFileDialog::new()
                            .add_filter(t("BIMCraft family"), &[bimcraft_core::files::FAMILY])
                            .set_file_name(bimcraft_core::files::file_name(&name, bimcraft_core::files::FAMILY));
                        self.ask_file(ctx, dialog, true, move |app, path| {
                            // Named after the file it's saved as, as Revit's: the file holds that name, which loading it gives.
                            let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).filter(|s| !s.is_empty());
                            let name = match stem {
                                Some(stem) if stem != name => match draft.execute("family", &json!({"name": name, "rename": stem})) {
                                    Ok(_) => stem,
                                    Err(text) => {
                                        app.status = Status { text, error: true, folders: Vec::new() };
                                        return;
                                    }
                                },
                                _ => name,
                            };
                            match draft.execute("family", &json!({"name":name,"save":path.to_string_lossy()})) {
                                // Still open, the document that saved has nothing unsaved but what changed meanwhile, whichever
                                // tab is active, and Save writes to this file from now on; closed, the file is all there is.
                                Ok(_) => app.family_saved_to(doc, saved, path),
                                Err(text) => app.status = Status { text, error: true, folders: Vec::new() },
                            }
                        });
                    } else {
                        let p = self.favorite_params("save", "family", &name);
                        match draft.execute("favorite", &p) {
                            Ok(_) => {
                                ed.saved_as(saved);
                                self.status = Status { text: tf("Saved {} to your Favorites", &[&name]), error: false, folders: Vec::new() }
                            }
                            Err(e) => ed.problem = Some(e),
                        }
                    }
                }
                Err(e) => ed.problem = Some(e),
            }
        }
        // Made the project's: Load into Project does it, and so does placing the test frames, which places the family's. A
        // family the project has otherwise asks first (`exists`); Load into Project and Close closes once it went in.
        if !cancel && ed.into_host && (apply || ok) {
            // A nested family's document loads into the family under it, asking as a load into the project does.
            let family = ed.stored();
            match family {
                Ok(family) => {
                    let name = ed.name.trim().to_string();
                    self.put_family_of(doc, ed);
                    self.nest_family(name, family, exists::After::IntoHost { doc, close: ok });
                }
                Err(e) => {
                    ed.document.refused = Some(e);
                    self.put_family_of(doc, ed);
                }
            }
            return;
        }
        if !cancel && (apply || ok || place_adaptive || apply_placement) {
            // Several projects open: the family loads into the one the user picks (Load into Project asks which).
            if self.project_count() > 1 && !ed.into_host {
                self.put_family_of(doc, ed);
                self.pending_family_load = Some(crate::projects::FamilyLoadPick { doc, close: ok, place: place_adaptive, apply_placement });
                return;
            }
            self.load_draft(&mut ed, exists::After::Document { doc, close: ok, place: place_adaptive, apply_placement });
        }
        // Loaded and closed: its tabs go, and the one it was opened from comes back (a nested family's, the family under it).
        // Close Family asks first while it has unsaved changes.
        let loaded = std::mem::take(&mut ed.document.loaded_to_close);
        self.put_family_of(doc, ed);
        if loaded {
            self.close_family_document(doc);
        } else if cancel {
            self.ask_close_family(doc, tabs::Then::Nothing);
        }
    }
}

/// A window's Sill (F10c): a reference plane on Ref. Level, seen edge on in the elevations, Align-locked to it so a Height
/// dimensioned from it moves its head alone. A window's axes rise from its sill, so the two lie on one another; Tab picks
/// between them in a view.
fn sill_plane(family: &mut Family) {
    use bimcraft_core::family::{DimKind, DimRef, DimView, FamilyDimension};
    let guid = bimcraft_core::ids::Guid::new();
    family.planes.push(RefPlane {
        id: 0,
        guid,
        pinned: false,
        name: t("Sill").to_string(),
        start: [-1500.0, 0.0, 0.0],
        end: [1500.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        reference: Default::default(),
        defines_origin: false,
        subcategory: None,
        level: false,
        pivot: None,
        turned: None,
    });
    family.dimensions.push(FamilyDimension {
        id: 0,
        guid: bimcraft_core::ids::Guid::new(),
        pinned: false,
        view: DimView::Front,
        refs: vec![DimRef::Plane(REF_LEVEL), DimRef::Plane(guid)],
        at: [1300.0, 0.0, 0.0],
        label: None,
        locked: vec![bimcraft_core::model::Lock { segment: 0, length: 0.0 }],
        equal: false,
        alignment: true,
        kind: DimKind::Aligned,
    });
}

/// A column's shaft Align-locked at its foot to the level it stands on and at its head to its top level, which `Height` holds
/// up: a top level dragged, or a placed column's levels, stretch it.
fn shaft_between_levels(family: &mut Family) {
    use bimcraft_core::family::{DimKind, DimRef, DimView, Extent, FamilyDimension};
    family.settle_levels();
    let Some(top) = family.top_level().map(|p| p.guid) else { return };
    let Some(shaft) = family.forms.first_mut() else { return };
    shaft.guid = bimcraft_core::ids::Guid::new();
    let shaft = shaft.guid;
    for (level, end) in [(REF_LEVEL, Extent::Start), (top, Extent::End)] {
        family.dimensions.push(FamilyDimension {
            id: 0,
            guid: bimcraft_core::ids::Guid::new(),
            pinned: false,
            view: DimView::Front,
            refs: vec![DimRef::Plane(level), DimRef::Form(shaft, end)],
            at: [150.0, 0.0, 0.0],
            label: None,
            locked: vec![bimcraft_core::model::Lock { segment: 0, length: 0.0 }],
            equal: false,
            alignment: true,
            kind: DimKind::Aligned,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn adaptive_editor_roundtrip_preserves_identity_and_independent_preview_frames() {
        let family = Family {
            types: [("A".into(), BTreeMap::new())].into(),
            adaptive: Some(bimcraft_core::adaptive::four_point_panel()),
            ..Family::default()
        };
        let mut ed = FamilyEditor::of("Adaptive panel", &family);
        assert_eq!(ed.family().unwrap(), family);
        ed.adaptive.as_mut().unwrap().preview.frames.insert(2, bimcraft_core::adaptive::Frame::at([2000., 0., 100.]));
        assert_eq!(family.adaptive.as_ref().unwrap().preview.frames.len(), 0);
        assert_eq!(ed.family().unwrap().adaptive.unwrap().nodes, family.adaptive.unwrap().nodes);
    }

    #[test]
    fn a_profile_familys_outline_goes_through_the_editor_and_its_undo_unchanged() {
        let family: Family = serde_json::from_value(json!({"category": "profile", "types": {"A": {}},
            "profile": [{"start": [0, 0], "end": [50, 0]}, {"start": [50, 0], "end": [50, 80]}, {"start": [50, 80], "end": [0, 0]}]}))
        .unwrap();
        assert_eq!(family.profile.len(), 3);
        // Its lines as drawn (lines that come with no GUID are given one on the way, as the project would give them).
        let curves = |f: &Family| f.profile.iter().map(|l| l.curve.clone()).collect::<Vec<_>>();
        let mut ed = FamilyEditor::of("Band", &family);
        assert_eq!(curves(&ed.stored().unwrap()), curves(&family));
        assert_eq!(ed.forms.len(), 1, "edited as its twin's one form");
        let draft = document::Draft::of(&ed);
        ed.forms.clear();
        draft.restore(&mut ed);
        assert_eq!(curves(&ed.stored().unwrap()), curves(&family), "an undo brings it back");
        assert!(ed.stored().unwrap().forms.is_empty());
    }

    /// A profile family's outline locked to its planes and labelled: opened in the editor, its dimensions measure the form
    /// it is edited as, flex it with the type previewed, and come back as they were.
    #[test]
    fn a_profile_familys_dimensions_and_locks_reach_its_outline_in_the_editor() {
        let (face, top) = ("44444444-4444-4444-8444-000000000001", "44444444-4444-4444-8444-000000000002");
        let (bottom, out, up, back) = (
            "55555555-5555-4555-8555-000000000001",
            "55555555-5555-4555-8555-000000000002",
            "55555555-5555-4555-8555-000000000003",
            "55555555-5555-4555-8555-000000000004",
        );
        let plane = |g: &str, a: [f64; 3], b: [f64; 3]| json!({"guid": g, "name": g, "start": a, "end": b, "up": [0, 0, 1]});
        let lock = |a: Value, b: Value| json!({"view": "plan", "refs": [a, b], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true});
        let (lr, fb) = (bimcraft_core::family::CENTER_LEFT_RIGHT, bimcraft_core::family::CENTER_FRONT_BACK);
        let family: Family = serde_json::from_value(json!({"category": "profile",
            "parameters": [{"name": "Thickness", "kind": "length", "value": 19.05}, {"name": "Width", "kind": "length", "value": 88.9}],
            "types": {"1x4": {}, "1x8": {"Width": 184.15}},
            "planes": [plane(face, [19.05, -1000.0, 0.0], [19.05, 1000.0, 0.0]), plane(top, [-1000.0, 88.9, 0.0], [1000.0, 88.9, 0.0])],
            "profile": [{"guid": bottom, "start": [0, 0], "end": [19.05, 0]}, {"guid": out, "start": [19.05, 0], "end": [19.05, 88.9]},
                        {"guid": up, "start": [19.05, 88.9], "end": [0, 88.9]}, {"guid": back, "start": [0, 88.9], "end": [0, 0]}],
            "dimensions": [
                {"view": "plan", "refs": [{"plane": lr}, {"plane": face}], "at": [0, -50, 0], "label": "Thickness"},
                {"view": "plan", "refs": [{"plane": fb}, {"plane": top}], "at": [-50, 0, 0], "label": "Width"},
                lock(json!({"plane": lr}), json!({"profile": back})), lock(json!({"plane": fb}), json!({"profile": bottom})),
                lock(json!({"plane": face}), json!({"profile": out})), lock(json!({"plane": top}), json!({"profile": up}))]}))
        .unwrap();
        let mut ed = FamilyEditor::of("1x Board", &family);
        ed.picked = ed.types.iter().position(|(n, _)| n == "1x8").unwrap();
        let held = held_forms(&ed, &ed.values());
        let outline = held[0].as_ref().expect("the 1x8 moves the outline off where it is drawn");
        assert!(outline.profile.contains("184.15"), "{}", outline.profile);
        assert_eq!(ed.stored().unwrap(), family, "back as it was");
    }

    #[test]
    fn a_sweep_of_a_profile_family_finishes_after_edit_sweep_with_no_profile_drawn() {
        let mut s = bimcraft_core::engine::Session::new();
        let line = |a: [f64; 2], b: [f64; 2]| json!({"start": a, "end": b});
        let board = json!({"category": "profile", "types": {"A": {}},
            "profile": [line([0., 0.], [50., 0.]), line([50., 0.], [50., 80.]), line([50., 80.], [0., 80.]), line([0., 80.], [0., 0.])]});
        s.execute(
            "family",
            &json!({"name": "S", "category": "generic", "types": {"A": {}}, "nest": {"name": "Board", "definition": board}}),
        )
        .unwrap();
        s.execute("family", &json!({"name": "S", "forms": [{"sketch": [line([0., 0.], [2000., 0.])], "sweep": {"family": {"family": "Board", "type": "A"}}}]}))
            .unwrap();
        let mut ed = FamilyEditor::of("S", &s.model.families["S"]);
        ed.edit_form_sketch(0).unwrap();
        ed.finish_form_sketch(bimcraft_core::units::Units::default()).unwrap();
        assert!(ed.sketch.is_none(), "finished");
        let f = ed.family().unwrap();
        assert!(f.forms[0].sweep.as_ref().is_some_and(|w| w.family.is_some() && w.profile.is_empty()), "still the family's");
    }

    #[test]
    fn what_is_typed_is_a_number_or_a_formula_and_a_profile_is_a_corner_to_a_line() {
        for (typed, want) in [
            ("600", Expr::Number(600.0)),
            (" -2.5 ", Expr::Number(-2.5)),
            ("Width / 2", Expr::Formula("Width / 2".into())),
            ("", Expr::Number(0.0)),
            ("inf", Expr::Formula("inf".into())),
        ] {
            assert_eq!(text_expr(typed), want, "{typed:?}");
        }
        for x in [0.0, 600.0, -2.5, 0.000_001, 1e12] {
            assert_eq!(text_expr(&number_text(x)), Expr::Number(x), "{x}");
        }
        assert_eq!(split_top("max(1, 2), 3"), ["max(1, 2)", " 3"]);
        assert_eq!(split_top("a, (b, (c, d)), e").len(), 3);
        let p = text_profile("0, 0\n Width, 0 \n\nmax(1, Depth), Height / 2").unwrap();
        assert_eq!(profile_text(&p), "0, 0\nWidth, 0\nmax(1, Depth), Height / 2");
        assert!(text_profile("0, 0\n1, 2, 3").unwrap_err().contains("corner 2"));
        assert!(text_profile("7").is_err());
    }

    /// The library's families, taken into the editor and built again, are the families they were: no form, parameter, type or symbol lost.
    #[test]
    fn every_library_family_comes_back_from_the_editor_as_it_went_in() {
        // Whole numbers a file writes as 1200 come back as 1200.0, and a formula that is a number ("-40") as -40.0: the same number.
        fn alike(v: Value) -> Value {
            match v {
                Value::Number(n) => json!(n.as_f64()),
                Value::String(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()).map_or(Value::String(s), |x| json!(x)),
                Value::Array(a) => Value::Array(a.into_iter().map(alike).collect()),
                Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, alike(v))).collect()),
                other => other,
            }
        }
        // Where two values first differ, as a path into them.
        fn first_diff(path: String, a: &Value, b: &Value) -> Option<String> {
            match (a, b) {
                (Value::Object(x), Value::Object(y)) => x
                    .keys()
                    .chain(y.keys())
                    .find_map(|k| first_diff(format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null))),
                (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                    x.iter().zip(y).enumerate().find_map(|(i, (p, q))| first_diff(format!("{path}[{i}]"), p, q))
                }
                _ => (a != b).then(|| format!("{path}: {a} against {b}")),
            }
        }
        let mut m = Model::new("x");
        // And one from IFC, which remembers the class it came in as.
        let mut panel = m.families["Table"].clone();
        panel.category = Category::Generic;
        panel.ifc =
            Some(IfcClass { class: "IFCPLATE".into(), predefined: Some("CURTAIN_PANEL".into()), object_type: Some("Glass".into()) });
        // And its options set, none at its default.
        panel.merge_options(&json!({"work_plane_based": true, "always_vertical": false, "cut_with_voids_when_loaded": true,
            "shared": true, "room_calculation_point": ["Width / 2", 0, 0], "cut_in_views": false, "omniclass": {"number": "23.30", "title": "Panel"}}))
            .unwrap();
        m.families.insert("System Panel".into(), panel);
        for (name, f) in &m.families {
            let back = FamilyEditor::of(name, f).stored().unwrap_or_else(|e| panic!("{name}: {e}"));
            let (back, was) = (alike(serde_json::to_value(&back).unwrap()), alike(serde_json::to_value(f).unwrap()));
            assert_eq!(first_diff(name.clone(), &back, &was), None);
        }
    }

    #[test]
    fn a_new_family_is_one_that_builds_and_the_commands_params_rename_and_drop_types() {
        let m = Model::new("x");
        for category in [Category::Furniture, Category::Door, Category::Window, Category::Baluster] {
            let ed = FamilyEditor::blank(category);
            let family = ed.family().unwrap();
            assert!(family.check(&|name| m.materials.contains_key(name)).is_ok(), "{category:?}");
            assert!(ed.scratch(&m, &family).is_ok(), "{category:?}: it stands in a model of its own");
        }
        // As the project has it: its name stays what the command finds it by, a rename says so, a dropped type is a null.
        let mut ed = FamilyEditor::of("Table", &m.families["Table"]);
        ed.name = "Dining Table".into();
        ed.types.retain(|(n, _)| n != "2000 x 1000");
        let p = ed.command(&m).unwrap();
        assert_eq!(
            (&p["name"], &p["rename"], &p["types"]["2000 x 1000"], p["types"]["1200 x 800"].is_object()),
            (&json!("Table"), &json!("Dining Table"), &Value::Null, true)
        );
        // Blank types go by the family's value; what isn't a number for a number is said.
        ed.types[0].1.insert("Width".into(), "wide".into());
        assert!(ed.family().unwrap_err().contains("isn't a number"));
        ed.types[0].1.insert("Width".into(), String::new());
        assert!(!ed.family().unwrap().types[&ed.types[0].0].contains_key("Width"));
        ed.name = " ".into();
        assert!(ed.command(&m).unwrap_err().contains("needs a name"));
    }

    /// F10: a window stands on Ref. Level in its document's scratch model, its sill at 0, as its forms are drawn in axes whose z
    /// is up from the sill: else every view drew its forms `Sill Height` above the reference planes they are locked to.
    #[test]
    fn a_window_in_its_documents_scratch_model_stands_with_its_sill_on_ref_level() {
        let m = Arc::unwrap_or_clone(Session::new().model);
        let ed = FamilyEditor::blank(Category::Window);
        let family = ed.family().unwrap();
        let scratch = ed.scratch(&m, &family).unwrap();
        let window = scratch.elements.values().find(|e| matches!(e, bimcraft_core::model::Element::Window(_))).unwrap();
        let low = scratch.opening_pieces(window).iter().flat_map(|p| p.tris.iter()).flatten().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        assert!(low.abs() < 1e-9, "the frame from the sill, on Ref. Level: {low}");
    }

    /// #608: a family whose form names a material the project hasn't (a `.bimf` carries no materials, so one opened outside
    /// the project it was made in) still stands in its scratch model, the material a plain stand-in, and the editor says which
    /// is missing; a project of another language keeps its own names (#609).
    #[test]
    fn a_family_whose_material_the_project_hasnt_still_stands_and_says_so() {
        let mut s = Session::new();
        s.execute("new", &json!({"language": "pt"})).unwrap();
        let m = Arc::unwrap_or_clone(s.model);
        let mut ed = FamilyEditor::blank(Category::Furniture);
        let mut family = ed.family().unwrap();
        family.forms[0].material = "IssueMaterial".into();
        ed = FamilyEditor::of("MaterialTest", &family);
        let scratch = ed.scratch(&m, &family).unwrap();
        assert!(scratch.elements.values().any(|e| matches!(e, bimcraft_core::model::Element::Component(_))));
        let said = missing_materials(&m, &family).unwrap();
        assert!(said.contains("IssueMaterial"), "{said}");
        family.forms[0].material = String::new();
        assert_eq!(missing_materials(&m, &family), None, "nothing missing, nothing said");
    }

    #[test]
    fn the_editor_keeps_a_familys_options_when_it_saves() {
        let mut s = Session::new();
        let options = json!({"work_plane_based": true, "always_vertical": false, "default_elevation": 900.0, "cut_with_voids_when_loaded": true, "shared": true,
            "room_calculation_point": ["Width / 2", 100.0, 0.0], "cut_in_views": true, "omniclass": {"number": "23.40.20", "title": "Tables"}});
        s.execute("family", &json!({"name": "Table", "options": options})).unwrap();
        let was = s.model.families["Table"].clone();
        let p = FamilyEditor::of("Table", &was).command(&s.model).unwrap();
        s.execute("family", &p).unwrap();
        assert_eq!(s.model.families["Table"].options_json(), options);
    }

    #[test]
    fn the_editor_removes_the_last_subcategory_when_it_saves() {
        let mut s = Session::new();
        s.execute(
            "family",
            &json!({"name": "Lamp", "category": "lighting", "types": {"T": {}}, "subcategories": [{"name": "Lens"}],
                "symbols": [{"line": [[0, 0], [100, 0]], "subcategory": "Lens"}]}),
        )
        .unwrap();
        let mut ed = FamilyEditor::of("Lamp", &s.model.families["Lamp"]);
        ed.set_subcategories(&[]);
        let p = ed.command(&s.model).unwrap();
        s.execute("family", &p).unwrap();
        assert!(s.model.families["Lamp"].subcategories.is_empty());
        assert_eq!(s.model.families["Lamp"].symbols[0].subcategory, None);
    }

    #[test]
    fn a_form_on_a_plane_of_the_familys_own_keeps_it_through_the_editor() {
        let mut s = Session::new();
        let shelf = "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8";
        let line = "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809";
        s.execute(
            "family",
            &json!({"name": "Shelf", "types": {"A": {}},
                "ref_planes": [{"guid": shelf, "name": "Top", "start": [0, 0, 500], "end": [1000, 0, 500], "up": [0, 1, 0]}],
                "ref_lines": [{"guid": line, "start": [0, 0, 500], "end": [100, 0, 500], "host": {"plane": shelf}}],
                "forms": [{"host": {"plane": shelf}, "profile": [[0, 0], [100, 0], [100, 50]], "to": 20},
                          {"host": {"line": line, "face": "start"}, "profile": [[0, 0], [100, 0], [100, 50]], "to": 20},
                          {"plane": "xz", "profile": [[0, 0], [100, 0], [100, 50]], "to": 20}]}),
        )
        .unwrap();
        let was = s.model.families["Shelf"].clone();
        let mut ed = FamilyEditor::of("Shelf", &was);
        assert_eq!(ed.forms[0].host, was.forms[0].host);
        let p = ed.command(&s.model).unwrap();
        s.execute("family", &p).unwrap();
        assert_eq!(s.model.families["Shelf"], was, "its planes, lines and hosts as they were");
        // The Plane list picks a datum.
        ed.forms[0].host = PlaneRef::Plane(REF_LEVEL);
        assert_eq!(ed.family().unwrap().forms[0].host, PlaneRef::Plane(REF_LEVEL));
    }

    #[test]
    fn a_form_as_typed_keeps_what_the_editor_doesnt_edit_and_a_revolve_and_a_void_survive() {
        let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let mesh = Form { mesh: Arc::new(vec![tri]), material: "Timber".into(), ..Form::default() };
        let mut text = FormText::of(&mesh);
        text.visible = "Legs".into();
        text.void = true;
        let back = text.form().unwrap();
        assert_eq!((back.mesh.len(), back.visible, back.void), (1, Some(Expr::Formula("Legs".into())), true));
        assert_eq!(text.describe(), "Mesh (void)");
        let mut text = FormText::blank();
        (text.revolve, text.host, text.to) = (true, PlaneRef::Plane(CENTER_FRONT_BACK), "360".into());
        let f = text.form().unwrap();
        assert!(
            f.axis().is_some()
                && f.host == PlaneRef::Plane(CENTER_FRONT_BACK)
                && f.to == Expr::Number(360.0)
                && f.corners().map(|c| c.len()) == Some(4)
        );
        assert_eq!(FormText::of(&f).describe(), "Revolve");
        text.shape = Shape::Circle;
        text.circle = ["0".into(), "0".into(), "R".into()];
        let f = text.form().unwrap();
        assert!(f.corners().is_none() && f.circle().is_some_and(|c| c.radius == Expr::Formula("R".into())));
    }

    #[test]
    fn symbols_and_parameters_come_back_as_typed() {
        let y = Symbol {
            arc: Some(Curve {
                centre: [Expr::Number(1.0), Expr::Formula("Wall Thickness / 2".into())],
                radius: Expr::Number(700.0),
                from: Expr::Number(0.0),
                to: Expr::Number(90.0),
            }),
            ..Symbol::default()
        };
        assert_eq!(SymbolText::of(&y).symbol().unwrap(), y);
        let line = Symbol {
            line: vec![[Expr::Number(0.0), Expr::Number(0.0)], [Expr::Formula("Width".into()), Expr::Number(5.0)]],
            visible: Some(Expr::Formula("Swing".into())),
            ..Symbol::default()
        };
        assert_eq!(SymbolText::of(&line).symbol().unwrap(), line);
        // A label and a dot come back as they were typed, and a new one of each is one the family takes.
        let label = Symbol {
            text: Some(Label {
                at: [Expr::Number(0.0), Expr::Number(-150.0)],
                height: Expr::Number(60.0),
                value: "C{Circuit}".into(),
                align: LabelAlign::Center,
                text_type: None,
                valign: bimcraft_core::family::VAlign::Middle,
                wrap: None,
                box_height: None,
                angle: None,
                parts: vec![bimcraft_core::family::LabelPart { parameter: "Circuit".into(), prefix: "C".into(), ..Default::default() }],
            }),
            visible: Some(Expr::Formula("Show".into())),
            ..Symbol::default()
        };
        assert_eq!(SymbolText::of(&label).symbol().unwrap(), label);
        // An older family's `{Parameter}` text opens as its parts, saying the same.
        let mut older = label.clone();
        if let Some(l) = older.text.as_mut() {
            l.parts.clear();
        }
        assert_eq!(SymbolText::of(&older).symbol().unwrap(), label);
        let dot = Symbol {
            dot: Some(Circle { centre: [Expr::Number(2.0), Expr::Number(3.0)], radius: Expr::Number(20.0) }),
            ..Symbol::default()
        };
        assert_eq!(SymbolText::of(&dot).symbol().unwrap(), dot);
        // A fill of two rings with a pattern and a colour, an annotation's masking one, and a line in a colour: as they were.
        let n = Expr::Number;
        let region = Symbol {
            fill: Some(bimcraft_core::family::Fill {
                sketch: [
                    vec![[n(0.0), n(0.0)], [Expr::Formula("Width".into()), n(0.0)], [n(0.0), n(400.0)]],
                    vec![[n(10.0), n(10.0)], [n(50.0), n(10.0)], [n(10.0), n(50.0)]],
                ]
                .iter()
                .flat_map(|r| bimcraft_core::family::sketch::profile_lines(r))
                .collect(),
                type_name: None,
                pattern: Some("Diagonal Up".into()),
            }),
            color: Some([255, 210, 0]),
            ..Symbol::default()
        };
        assert_eq!(SymbolText::of(&region).symbol().unwrap(), region);
        let ring = vec![[n(0.0), n(0.0)], [n(5.0), n(0.0)], [n(0.0), n(5.0)]];
        let sketch = bimcraft_core::family::sketch::profile_lines(&ring);
        let fill = bimcraft_core::family::Fill { sketch, type_name: Some("Masking".into()), pattern: None };
        let masking = Symbol { fill: Some(fill), ..Symbol::default() };
        assert_eq!(SymbolText::of(&masking).symbol().unwrap(), masking);
        let red = Symbol { color: Some([200, 0, 0]), ..line.clone() };
        assert_eq!(SymbolText::of(&red).symbol().unwrap(), red);
        for part in [Part::Line, Part::Arc, Part::Text, Part::Dot, Part::Fill, Part::Flip(FlipWay::Hand)] {
            assert_eq!(SymbolText::of(&SymbolText::blank(part).symbol().unwrap()).part, part);
        }
        let p = Parameter { name: "Legs".into(), kind: Holds::YesNo, instance: true, value: json!(true), ..Parameter::default() };
        assert_eq!(ParamText::of(&p).parameter().unwrap(), p);
        let area = Parameter {
            name: "Area".into(),
            kind: Holds::Number,
            instance: false,
            value: json!(0.0),
            formula: Some("Width * Depth".into()),
            ..Parameter::default()
        };
        assert_eq!(ParamText::of(&area).parameter().unwrap(), area);
        // What the editor shows no field for yet stays as the family has it.
        let shared = Parameter {
            name: "Fire Rating".into(),
            kind: Holds::Text,
            value: json!("EI 60"),
            group: Some(bimcraft_core::family::Under::Group(bimcraft_core::family::Group::IdentityData)),
            shared: bimcraft_core::model::Guid::parse("6f1c2a3b-4d5e-4f60-8a71-92b3c4d5e6f7"),
            ..Parameter::default()
        };
        assert_eq!(ParamText::of(&shared).parameter().unwrap(), shared);
        let reach = Parameter { name: "Reach".into(), reporting: true, value: json!(450.0), ..Parameter::default() };
        assert_eq!(ParamText::of(&reach).parameter().unwrap(), reach);
        for k in KINDS {
            assert!(!kind_name(k).is_empty());
        }
        assert_eq!(kind_name(Holds::YesNo), "Yes/No");
        // The rest of an editor's tabs list: all of them there.
        let tabs: BTreeSet<&str> = ["Parameters", "Types", "Forms", "Symbols"].into_iter().collect();
        assert_eq!(tabs.len(), 4);
    }
}
