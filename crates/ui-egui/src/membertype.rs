//! A column's or a beam's type in Type Properties: which of its three kinds it is (a plain section, a standard steel one, a
//! family), and its segments, edited as a wall's layers are: a row each, with a grip, a name and a length, and a drawing of the
//! member beside them (a column's, standing) or over them (a beam's, with the section of the one picked). The rows under them are
//! the picked one's own. What is typed goes to `type` as its `segments`, or its `family`.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::lines::{HIDDEN_PATTERN, SOLID};
use bimcraft_core::member_shape::NOT_SHOWN;
use bimcraft_core::model::{Model, Profile};
use bimcraft_core::segments::{BEAM_FAMILIES, Build, COLUMN_FAMILIES, MAX_SEGMENTS, MemberFamily, MemberType, SectionOf, joints};
use bimcraft_core::steel_library::{self, List, OwnSection, Size};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Button, Color32, FontId, Id as UiId, Label, Layout, Rect, RichText, Role, Sense, Shape, Stroke, StrokeKind, TextEdit,
    Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::{OriginalLength, combo, grid, group_header, row_delete};
use crate::row_grips::{self, Asked};
use crate::style::pal;
use crate::typeprops::Table;

/// How tall a beam's drawings are.
const TALL: f32 = 210.0;

/// The room a column's drawing has beside the type's parameters, and so how much wider its dialog is.
pub(crate) const BESIDE: f32 = 214.0;

/// The least a column or a beam is drawn thick, in points, however slender it is.
const SLIM: f32 = 26.0;

/// The kinds, as Type Properties names them.
const KINDS: [(Build, &str); 3] = [
    (Build::Basic, msg!("Rectangular or Circular")),
    (Build::Steel, msg!("Standard Steel Section")),
    (Build::Family, msg!("Custom Family")),
];

/// A length as typed.
#[derive(Clone, Debug, PartialEq)]
struct Typed {
    text: String,
    was: OriginalLength,
}

impl Typed {
    /// `value`; blank for 0 where `blank`.
    fn new(m: &Model, value: f64, blank: bool) -> Typed {
        Typed { text: if blank && value == 0.0 { String::new() } else { m.field(value) }, was: OriginalLength::new(m, value) }
    }

    fn value(&self, units: Units) -> Option<f64> {
        if self.text.trim().is_empty() { Some(0.0) } else { self.was.parse(units, &self.text) }
    }

    fn read(&self, units: Units, label: &str) -> Result<f64, String> {
        self.value(units).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), &self.text]))
    }

    fn row(&mut self, tb: &mut Table, label: &str, hint: &str, about: &str) {
        self.was.edited |= tb.text_changed(label, &mut self.text, hint, about);
    }
}

/// A segment, as typed.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// What it is called; blank, it goes by its number.
    name: String,
    steel: Option<Profile>,
    round: bool,
    width: Typed,
    depth: Typed,
    material: String,
    finish: Typed,
    finish_material: String,
    length: Typed,
    /// The width and depth a steel section came with: at another it is no longer the size its name says.
    stood: (f64, f64),
}

impl Row {
    fn new(m: &Model, s: &SectionOf) -> Row {
        Row {
            name: s.name.to_string(),
            steel: s.profile.cloned(),
            round: s.round,
            width: Typed::new(m, s.width, false),
            depth: Typed::new(m, s.depth, false),
            material: s.material.to_string(),
            finish: Typed::new(m, s.finish.map_or(0.0, |f| f.thickness), true),
            finish_material: s.finish.map(|f| f.material.clone()).unwrap_or_default(),
            length: Typed::new(m, s.length, true),
            stood: (s.width, s.depth),
        }
    }

    /// Its steel section, without its name where its size was changed by hand.
    fn profile(&self, units: Units) -> Option<Profile> {
        let mut p = self.steel.clone()?;
        let (w, d) = self.size(units);
        if (w - self.stood.0).abs() > 0.01 || (!self.round && (d - self.stood.1).abs() > 0.01) {
            p.name.clear();
        }
        Some(p)
    }

    /// Its width and depth as they are typed, 0 where they are no length.
    fn size(&self, units: Units) -> (f64, f64) {
        let w = self.width.value(units).unwrap_or(0.0);
        (w, if self.round { w } else { self.depth.value(units).unwrap_or(0.0) })
    }

    fn take(&mut self, m: &Model, size: &Size) {
        self.take_section(m, (size.width, size.depth, size.profile.clone()));
    }

    fn take_section(&mut self, m: &Model, (width, depth, profile): (f64, f64, Profile)) {
        self.round = profile.shape == bimcraft_core::profiles::Shape::Chs;
        self.steel = Some(profile);
        (self.width, self.depth) = (Typed::new(m, width, false), Typed::new(m, depth, false));
        self.finish = Typed::new(m, 0.0, true);
        self.stood = (width, depth);
    }

    /// What it is, in a few words.
    fn said(&self, m: &Model) -> String {
        let (w, d) = self.size(m.units);
        match self.profile(m.units) {
            Some(p) if !p.name.is_empty() => p.name,
            _ if self.round => format!("Ø {}", m.length(w)),
            _ => format!("{} × {}", m.length(w), m.length(d)),
        }
    }

    fn params(&self, units: Units, last: bool) -> Result<Value, String> {
        let mut p = json!({"width": self.width.read(units, if self.round { "Diameter" } else { "Width" })?, "round": self.round});
        if !self.round {
            p["depth"] = json!(self.depth.read(units, "Depth")?);
        }
        if let Some(s) = self.profile(units) {
            p["profile"] = json!(s);
            if let Some(o) = p.as_object_mut() {
                o.remove("round");
            }
        } else {
            let thick = self.finish.read(units, FINISH)?;
            if thick != 0.0 {
                p["finish"] = json!({"thickness": thick, "material": self.finish_material});
            }
        }
        if !self.material.is_empty() {
            p["material"] = json!(self.material);
        }
        if !self.name.trim().is_empty() {
            p["name"] = json!(self.name.trim());
        }
        let length = self.length.read(units, "Length")?;
        if length != 0.0 && !last {
            p["length"] = json!(length);
        }
        Ok(p)
    }
}

const FINISH: &str = msg!("Finish Thickness");

/// A column's or a beam's type, as picked and typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MemberRows {
    beam: bool,
    family: Option<MemberFamily>,
    rows: Vec<Row>,
    /// The segment whose section is shown.
    picked: usize,
    /// A column's line over a plan's cut plane: a line pattern, `Solid`, or not shown; none, the project's Hidden.
    above_cut: Option<String>,
}

impl MemberRows {
    /// Those of type `name` of `category`, or of the first where there is none of that name yet; none for another category.
    pub(crate) fn new(m: &Model, category: &str, name: &str) -> Option<MemberRows> {
        fn of<T: MemberType>(m: &Model, t: &T) -> (Option<MemberFamily>, Vec<Row>) {
            (t.family().cloned(), t.all().map(|s| Row::new(m, &s.section())).collect())
        }
        let (family, rows) = match category {
            "column" => m.types.column.get(name).or_else(|| m.types.column.values().next()).map(|t| of(m, t)),
            "structuralcolumn" => {
                m.types.structural_column.get(name).or_else(|| m.types.structural_column.values().next()).map(|t| of(m, t))
            }
            "beam" => m.types.runs.get("beam").and_then(|r| r.get(name).or_else(|| r.values().next())).map(|t| of(m, t)),
            _ => return None,
        }
        .unwrap_or_else(|| {
            let plain =
                SectionOf { width: 300.0, depth: 300.0, round: false, profile: None, material: "", finish: None, length: 0.0, name: "" };
            (None, vec![Row::new(m, &plain)])
        });
        let columns = match category {
            "column" => Some(&m.types.column),
            "structuralcolumn" => Some(&m.types.structural_column),
            _ => None,
        };
        let above_cut = columns.and_then(|c| c.get(name)).and_then(|t| t.above_cut.clone());
        Some(MemberRows { beam: category == "beam", family, rows, picked: 0, above_cut })
    }

    /// The families the type may be, each with its types, as they are listed.
    fn families(&self, m: &Model) -> Vec<MemberFamily> {
        let of: &[_] = if self.beam { &BEAM_FAMILIES } else { &COLUMN_FAMILIES };
        let named = m.families.iter().filter(|(_, f)| of.contains(&f.category));
        named.flat_map(|(n, f)| f.types.keys().map(move |k| MemberFamily { family: n.clone(), type_name: k.clone() })).collect()
    }

    /// The kind of the type, or of the segment picked.
    fn kind(&self) -> Build {
        match (&self.family, self.rows.get(self.picked)) {
            (Some(_), _) => Build::Family,
            (None, Some(r)) if r.steel.is_some() => Build::Steel,
            _ => Build::Basic,
        }
    }

    fn set_kind(&mut self, m: &Model, to: Build) {
        if to == self.kind() {
            return;
        }
        if to == Build::Family {
            // With none loaded the row says so, and the type stays what it is.
            self.family = Some(self.families(m).into_iter().next().unwrap_or_default());
            return;
        }
        self.family = None;
        let Some(row) = self.rows.get_mut(self.picked) else { return };
        match to {
            Build::Steel if row.steel.is_none() => {
                let deep = row.size(m.units).1;
                let offered = m.steel_lists();
                let first = offered.first().and_then(|l| Some((l, *l.series().first()?)));
                if let Some(size) = first.and_then(|(l, s)| nearest(l, s, deep)) {
                    row.take(m, size);
                    let metal = m.language.word("Metal");
                    if m.materials.contains_key(metal) {
                        row.material = metal.to_string();
                    }
                }
            }
            Build::Basic => {
                row.steel = None;
                row.round = false;
            }
            _ => {}
        }
    }

    /// What segment `i` goes by: its name, or its number.
    fn called(&self, i: usize) -> String {
        match self.rows.get(i).map(|r| r.name.trim()) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => tf("Segment {}", &[&(i + 1).to_string()]),
        }
    }

    /// Whether it is a column's: its dialog is wider, for the drawing beside its parameters.
    pub(crate) fn upright(&self) -> bool {
        !self.beam
    }

    /// Whether it is drawn beside its parameters: a column, but for one that is a family.
    pub(crate) fn drawn_beside(&self) -> bool {
        !self.beam && self.family.is_none()
    }

    /// The row that says and changes the kind of the type, or of the segment picked.
    fn kind_row(&mut self, tb: &mut Table, m: &Model) {
        let kinds: Vec<String> = KINDS.iter().map(|(_, n)| t(n).to_string()).collect();
        let now = self.kind();
        let mut shown = KINDS.iter().find(|(k, _)| *k == now).map(|(_, n)| t(n).to_string()).unwrap_or_default();
        tb.pick(t(msg!("Kind")), &mut shown, &kinds);
        if let Some((to, _)) = KINDS.iter().find(|(_, n)| t(n) == shown) {
            self.set_kind(m, *to);
        }
    }

    /// Its rows in the table.
    pub(crate) fn show(&mut self, tb: &mut Table, m: &Model, strong: bool) {
        tb.group("Construction");
        // One section is the type itself: its kind comes first. Of several, each has its own, under the one picked.
        let many = self.rows.len() > 1 && self.family.is_none();
        if !many {
            self.kind_row(tb, m);
        }
        if let Some(family) = &self.family {
            let there = self.families(m);
            if there.is_empty() {
                tb.note(t(if self.beam {
                    msg!("No beam family is loaded: load one, or make one in the Family Editor.")
                } else {
                    msg!("No column family is loaded: load one, or make one in the Family Editor.")
                }));
                return;
            }
            let name = |f: &MemberFamily| format!("{} : {}", f.family, f.type_name);
            let options: Vec<String> = there.iter().map(name).collect();
            let mut shown = name(family);
            tb.pick(t("Family"), &mut shown, &options);
            if let Some(f) = there.into_iter().find(|f| name(f) == shown) {
                self.family = Some(f);
            }
            tb.note(t(msg!("Drawn as it was modelled in the Family Editor: it has no segments and no finish here.")));
            return;
        }
        tb.full(|ui| {
            if self.beam {
                self.drawings(ui, m);
            }
            self.segments(ui, m);
        });
        if many {
            tb.group(msg!("Selected Segment"));
            tb.shown(t("Segment"), &self.called(self.picked));
            self.kind_row(tb, m);
        }
        let units = m.units;
        if !self.beam {
            self.above_cut_row(tb, m);
        }
        tb.group("Dimensions");
        let Some(row) = self.rows.get_mut(self.picked) else { return };
        if row.steel.is_some() {
            steel_rows(tb, m, row);
        } else {
            let shapes = [t(msg!("Rectangular")).to_string(), t(msg!("Circular")).to_string()];
            let mut shown = shapes[usize::from(row.round)].clone();
            tb.pick(t("Shape"), &mut shown, &shapes);
            row.round = shown == shapes[1];
            row.width.row(tb, t(if row.round { "Diameter" } else { "Width" }), units.name(), "");
            if !row.round {
                row.depth.row(tb, t("Depth"), units.name(), "");
            }
        }
        tb.group("Materials and Finishes");
        let none = t("None").to_string();
        let materials: Vec<String> = std::iter::once(none.clone()).chain(m.materials.keys().cloned()).collect();
        let pick = |tb: &mut Table, label: &str, of: &mut String| {
            let mut shown = if of.is_empty() { none.clone() } else { of.clone() };
            tb.pick(label, &mut shown, &materials);
            *of = if shown == none { String::new() } else { shown };
        };
        pick(tb, t("Material"), &mut row.material);
        if strong {
            let carries = bimcraft_core::priority::CARRIES;
            tb.row(t("Intersection Priority"), |ui, _| crate::typeprops::priority_label(ui, m, &row.material, carries));
        }
        if row.steel.is_none() {
            row.finish.row(tb, t(FINISH), t("None"), t(msg!("Round the section, and no part of its core: bars go inside it")));
            if row.finish.value(units).is_some_and(|x| x > 0.0) {
                pick(tb, t(msg!("Finish Material")), &mut row.finish_material);
            }
        }
    }

    /// What a floor plan draws what of its columns is over the cut plane in.
    fn above_cut_row(&mut self, tb: &mut Table, m: &Model) {
        let (usual, gone, solid) = (m.language.word(HIDDEN_PATTERN).to_string(), t(msg!("Not Shown")).to_string(), t(SOLID).to_string());
        let mut options = vec![gone.clone(), solid.clone()];
        options.extend(m.line_patterns.keys().cloned());
        let now = match self.above_cut.as_deref() {
            None => usual.clone(),
            Some(NOT_SHOWN) => gone.clone(),
            Some(SOLID) => solid.clone(),
            Some(p) => p.to_string(),
        };
        let mut shown = now.clone();
        tb.group("Graphics");
        tb.pick(t(msg!("Above Cut Plane")), &mut shown, &options);
        if shown != now {
            self.above_cut = match shown {
                x if x == usual => None,
                x if x == gone => Some(NOT_SHOWN.to_string()),
                x if x == solid => Some(SOLID.to_string()),
                x => Some(x),
            };
        }
    }

    /// A beam's drawings, over its segments: it lying, a click picking a segment, and the section of the one picked.
    fn drawings(&mut self, ui: &mut Ui, m: &Model) {
        let wide = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(wide, TALL), Sense::hover());
        let split = area.left() + wide * 0.62;
        let along = Rect::from_min_max(area.min, pos2(split - 4.0, area.bottom()));
        let across = Rect::from_min_max(pos2(split + 4.0, area.top()), area.max);
        for r in [along, across] {
            ui.painter().rect(r, 4.0, pal().control, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        }
        self.elevation(ui, m, along);
        if let Some(row) = self.rows.get(self.picked) {
            section(ui, m, across, row);
        }
    }

    /// A column's drawing in `rect`, beside its parameters: it standing, its top and its base named as the rows' ends are.
    pub(crate) fn beside(&mut self, ui: &mut Ui, m: &Model, rect: Rect) {
        ui.painter().rect(rect, 4.0, pal().control, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        let side = |y: f32, text: &str| {
            let font = FontId::proportional(9.5);
            ui.painter().text(pos2(rect.center().x, y), Align2::CENTER_CENTER, text.to_uppercase(), font, pal().muted);
        };
        side(rect.top() + 11.0, t("Top"));
        side(rect.bottom() - 11.0, t("Base"));
        self.elevation(ui, m, rect.shrink2(vec2(0.0, 20.0)));
    }

    /// The segments as a wall's layers are edited: a row each in the drawing's order, a column's top one first, with a grip to
    /// drag it by, its name, what it is, its length and a cross; a click on a row picks it.
    fn segments(&mut self, ui: &mut Ui, m: &Model) {
        let n = self.rows.len();
        let room = n < MAX_SEGMENTS;
        let mut add: Option<usize> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Segments")).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(room, Button::new(t(msg!("Add Segment")))).clicked() {
                    add = Some(self.picked + 1);
                }
            });
        });
        let height = ui.spacing().interact_size.y;
        let gap = 6.0;
        ui.spacing_mut().item_spacing.x = gap;
        let table = ui.available_rect_before_wrap();
        let length = (crate::typeprops::text_width(ui, t("Length")) + 2.0).clamp(84.0, 120.0);
        let free = (table.width() - row_grips::GRIP - length - height - 4.0 * gap).max(0.0);
        let name = (free * 0.5).round();
        let what = free - name;
        let heads = ui
            .horizontal(|ui| {
                ui.add_space(row_grips::GRIP);
                let head = |ui: &mut Ui, text: &str, wide: f32| {
                    crate::typeprops::column_label(ui, wide, RichText::new(text).color(pal().muted)).id
                };
                (head(ui, t("Name"), name), head(ui, t("Section"), what), head(ui, t("Length"), length))
            })
            .inner;
        let (warm, cool) = row_grips::side_colours(ui);
        row_grips::side(ui, t(if self.beam { "Start" } else { "Top" }), warm);
        let order: Vec<usize> = if self.beam { (0..n).collect() } else { (0..n).rev().collect() };
        let lit = Self::lit(ui);
        let mut under = None;
        let mut picked = None;
        let mut gone = None;
        let mut rows = row_grips::Rows::default();
        for i in order {
            let called = self.called(i);
            let said = self.rows.get(i).map(|r| r.said(m)).unwrap_or_default();
            let on = i == self.picked;
            let Some(row) = self.rows.get_mut(i) else { continue };
            let top = ui.cursor().top();
            let band = Rect::from_x_y_ranges(table.x_range(), top..=top + height).expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0));
            let ground = ui.painter().add(Shape::Noop);
            // Under the row's own fields: a click anywhere else on it picks it.
            let whole = ui.interact(band, ui.scope_id().with(("segment-row", i)), Sense::click());
            whole.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("{called}: {said}")));
            if whole.clicked() {
                picked = Some(i);
            }
            if ui.rect_contains_pointer(band) {
                under = Some(i);
            }
            let grip = ui
                .horizontal(|ui| {
                    let grip = rows.grip(ui, height, t(msg!("Drag to move this segment")));
                    let number = tf("Segment {}", &[&(i + 1).to_string()]);
                    let r = ui.add_sized(vec2(name, height), TextEdit::singleline(&mut row.name).hint_text(number)).labelled_by(heads.0);
                    if r.gained_focus() {
                        picked = Some(i);
                    }
                    ui.allocate_ui(vec2(what, height), |ui| {
                        ui.set_width(what);
                        ui.add(Label::new(said.as_str()).truncate().selectable(false)).labelled_by(heads.1);
                    });
                    let size = vec2(length, height);
                    if i + 1 == n {
                        let rest = t(msg!("What the others leave"));
                        ui.add_enabled_ui(false, |ui| ui.add_sized(size, TextEdit::singleline(&mut String::new()).hint_text(rest)))
                            .response
                            .on_hover_text(rest);
                    } else {
                        let about = t(msg!("Blank: an equal share of what the segments with a length leave"));
                        let field = TextEdit::singleline(&mut row.length.text).hint_text(t(msg!("Shared")));
                        let r = ui.add_sized(size, field).labelled_by(heads.2).on_hover_text(about);
                        row.length.was.edited |= r.changed();
                        if r.gained_focus() {
                            picked = Some(i);
                        }
                    }
                    if row_delete(ui, n > 1, t(msg!("Take this segment away"))) {
                        gone = Some(i);
                    }
                    grip
                })
                .inner;
            let fill = match (on && n > 1, lit == Some(i)) {
                (true, _) => Some(pal().accent.gamma_multiply(0.2)),
                (false, true) => Some(pal().hover_fill),
                (false, false) => None,
            };
            ui.painter().set(ground, grip.ground(band, fill, on && n > 1));
            rows.row(band);
        }
        row_grips::side(ui, t(if self.beam { "End" } else { "Base" }), cool);
        Self::light(ui, true, under);
        self.picked = picked.unwrap_or(self.picked);
        // A place in the table is one in the rows: a column's are listed from its top down.
        let beam = self.beam;
        let at = |place: usize| if beam { place } else { n - place.min(n) };
        match rows.places(ui, table, t(msg!("Insert Segment Here"))) {
            Some(Asked::Insert(place)) if room => add = Some(at(place)),
            Some(Asked::Move(k, to)) => {
                let (from, to) = if beam { (k, to) } else { (n - 1 - k.min(n - 1), n - to.min(n)) };
                row_grips::put(&mut self.rows, from, to);
                self.picked = if to > from { to - 1 } else { to };
            }
            _ => {}
        }
        if let Some(i) = gone {
            self.rows.remove(i);
            self.picked = if self.picked > i { self.picked - 1 } else { self.picked }.min(n.saturating_sub(2));
        } else if let Some(at) = add.map(|i| i.min(n))
            && let Some(mut row) = self.rows.get(at.saturating_sub(1)).cloned()
        {
            // As the one it stands on or comes after, with a name and a length of its own to give.
            row.name.clear();
            row.length = Typed::new(m, 0.0, true);
            self.rows.insert(at, row);
            self.picked = at;
        }
    }

    /// The segment lit: the one under the pointer last frame, in the rows or in the drawing.
    fn lit(ui: &Ui) -> Option<usize> {
        ui.data(|d| [true, false].into_iter().find_map(|rows| d.get_temp::<usize>(UiId::unique(("member-segment-lit", rows)))))
    }

    /// Segment `now` is under the pointer in the `rows`, or in the drawing: the other marks it in turn.
    fn light(ui: &Ui, rows: bool, now: Option<usize>) {
        let id = UiId::unique(("member-segment-lit", rows));
        if ui.data(|d| d.get_temp::<usize>(id)) == now {
            return;
        }
        ui.data_mut(|d| match now {
            Some(i) => {
                d.insert_temp(id, i);
            }
            None => d.remove::<usize>(id),
        });
        ui.ctx().request_repaint();
    }

    /// The segments as an element 3 m long or more would have them: a column from its base up, a beam from its start on.
    fn elevation(&mut self, ui: &mut Ui, m: &Model, rect: Rect) {
        let units = m.units;
        let lengths: Vec<f64> = self.rows.iter().map(|r| r.length.value(units).unwrap_or(0.0).max(0.0)).collect();
        let fixed: f64 = lengths.iter().sum();
        let free = lengths.iter().enumerate().filter(|(i, l)| **l == 0.0 || i + 1 == lengths.len()).count();
        let total = if self.rows.len() == 1 { 3000.0 } else { (fixed + free as f64 * (fixed / 3.0).max(600.0)).max(3000.0) };
        let at = joints(0.0, total, &lengths, &[]);
        let room = rect.shrink2(if self.beam { vec2(16.0, 44.0) } else { vec2(58.0, 6.0) });
        if room.width() < 8.0 || room.height() < 8.0 {
            return;
        }
        let of = |r: &Row| {
            let (w, d) = r.size(units);
            let finish = r.finish.value(units).filter(|_| r.steel.is_none()).unwrap_or(0.0).max(0.0);
            (if self.beam { d } else { w }.clamp(0.0, 1e6), finish.min(1000.0))
        };
        let widest = self.rows.iter().map(|r| of(r).0 + 2.0 * of(r).1).fold(1.0, f64::max);
        let (long, thick) = if self.beam { (room.width(), room.height()) } else { (room.height(), room.width()) };
        // A beam's depth fills its room, so that its steps are seen. A column is as slender as it is, but never a thread, and
        // never wider than its room.
        let fits = f64::from(thick) / widest;
        let scale = if self.beam { fits } else { (f64::from(long) / total).max(f64::from(SLIM) / widest).min(fits) };
        let lit = Self::lit(ui);
        let (mut picked, mut under) = (None, None);
        for (i, (span, row)) in at.windows(2).zip(&self.rows).enumerate() {
            let &[a, b] = span else { continue };
            let [a, b] = [a, b].map(|x| (x / total) as f32 * long);
            let (size, finish) = of(row);
            let band = |half: f32| {
                if self.beam {
                    // Hung from one top, as beams are.
                    let top = room.top();
                    Rect::from_min_max(pos2(room.left() + a, top), pos2(room.left() + b, top + 2.0 * half))
                } else {
                    let x = room.center().x;
                    Rect::from_min_max(pos2(x - half, room.bottom() - b), pos2(x + half, room.bottom() - a))
                }
            };
            let core = band((size * scale / 2.0) as f32);
            if finish > 0.0 {
                let outer = band(((size + 2.0 * finish) * scale / 2.0) as f32);
                ui.painter().rect(outer, 0.0, colour(m, &row.finish_material), Stroke::new(1.0, pal().muted), StrokeKind::Inside);
            }
            ui.painter().rect(core, 0.0, colour(m, &row.material), Stroke::new(1.0, pal().text), StrokeKind::Inside);
            if let Some(p) = row.steel.as_ref().filter(|p| p.flange > 0.0) {
                // A steel section's flanges, seen from the side.
                let f = (p.flange * scale) as f32;
                let line = Stroke::new(1.0, pal().text);
                if !self.beam && p.web > 0.0 && p.shape == bimcraft_core::profiles::Shape::I {
                    // Its web, behind the flange it is seen by.
                    let half = ((p.web * scale / 2.0) as f32).max(0.75);
                    for x in [core.center().x - half, core.center().x + half] {
                        ui.painter().vline(x, core.y_range(), Stroke::new(1.0, pal().text.gamma_multiply(0.35)));
                    }
                }
                if self.beam {
                    ui.painter().hline(core.x_range(), core.top() + f, line);
                    ui.painter().hline(core.x_range(), core.bottom() - f, line);
                }
            }
            let touch = if self.beam {
                Rect::from_x_y_ranges(core.x_range(), rect.y_range())
            } else {
                Rect::from_x_y_ranges(rect.x_range(), core.y_range())
            };
            let r = ui.interact(touch, ui.scope_id().with(("segment", i)), Sense::click());
            let name = format!("{}: {}", self.called(i), row.said(m));
            let on = i == self.picked;
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Pick {} in the Drawing", &[&self.called(i)])));
            if r.hovered() {
                under = Some(i);
            }
            if (on && self.rows.len() > 1) || r.hovered() || lit == Some(i) {
                let glow = if on { 0.22 } else { 0.1 };
                ui.painter().rect(touch, 2.0, pal().accent.gamma_multiply(glow), Stroke::new(1.5, pal().accent), StrokeKind::Inside);
            }
            let free = if self.beam { touch.width() - 6.0 } else { core.left() - touch.left() - 12.0 };
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.called(i),
                FontId::proportional(if self.beam { 11.0 } else { 10.0 }),
                pal().text,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(free.max(8.0));
            let galley = ui.painter().layout_job(job);
            let place = if self.beam {
                pos2(touch.center().x - galley.size().x / 2.0, touch.top() + 14.0 - galley.size().y / 2.0)
            } else {
                pos2(touch.left() + 6.0, touch.center().y - galley.size().y / 2.0)
            };
            ui.painter().galley(place, galley, pal().text);
            let length = lengths.get(i).copied().filter(|l| *l > 0.0 && i + 1 < self.rows.len());
            if let Some(l) = length {
                let place =
                    if self.beam { pos2(touch.center().x, touch.bottom() - 12.0) } else { pos2(touch.right() - 4.0, touch.center().y) };
                let align = if self.beam { Align2::CENTER_CENTER } else { Align2::RIGHT_CENTER };
                ui.painter().text(place, align, m.length(l), FontId::proportional(9.5), pal().muted);
            }
            if r.on_hover_text(name).clicked() {
                picked = Some(i);
            }
        }
        Self::light(ui, false, under);
        self.picked = picked.unwrap_or(self.picked);
    }

    /// What `type` is given for them, or why a size isn't a length.
    pub(crate) fn params(&self, p: &mut Value, units: Units) -> Result<(), String> {
        if let Some(f) = &self.family {
            if f.family.is_empty() {
                return Err(t(msg!("Pick the family the type is")).to_string());
            }
            p["family"] = json!({"family": f.family, "type": f.type_name});
            return Ok(());
        }
        let n = self.rows.len();
        let rows: Result<Vec<Value>, String> = self.rows.iter().enumerate().map(|(i, r)| r.params(units, i + 1 == n)).collect();
        p["segments"] = json!(rows?);
        if !self.beam {
            p["above_cut"] = json!(self.above_cut);
        }
        Ok(())
    }

    /// As its drop-downs and fields would set it, in tests.
    #[cfg(test)]
    pub(crate) fn pick_kind(&mut self, m: &Model, to: Build) {
        self.set_kind(m, to);
    }

    #[cfg(test)]
    pub(crate) fn section_name(&self) -> String {
        self.rows.get(self.picked).and_then(|r| r.steel.as_ref()).map(|p| p.name.clone()).unwrap_or_default()
    }
}

/// The size of `series` nearest `deep`.
fn nearest(l: &'static List, series: &str, deep: f64) -> Option<&'static Size> {
    l.sizes.iter().filter(|z| z.series == series).min_by(|a, b| (a.depth - deep).abs().total_cmp(&(b.depth - deep).abs()))
}

/// A steel segment's: the region's series and its size, as the structural building code offers them, or one of the sections the
/// project names itself; its width and depth, which make it a custom one when they are typed over; and what the table says of it.
fn steel_rows(tb: &mut Table, m: &Model, row: &mut Row) {
    let Some(now) = row.profile(m.units) else { return };
    let mut lists: Vec<&'static List> = m.steel_lists();
    let own = m.own_steel();
    let of = |l: &&'static List| l.sizes.iter().any(|z| z.profile.name == now.name);
    let here = lists.iter().copied().find(of).or_else(|| steel_library::lists().iter().find(of));
    // One of a region the project's code doesn't offer keeps its series, listed after the rest.
    if let Some(l) = here.filter(|l| !lists.iter().any(|o| o.key == l.key)) {
        lists.push(l);
    }
    let size = here.and_then(|l| l.sizes.iter().find(|z| z.profile.name == now.name));
    let mine = own.iter().find(|s| !now.name.is_empty() && s.name.trim() == now.name);
    let deep = row.size(m.units).1;
    let region: Vec<&str> = m.steel_lists().iter().map(|l| t(l.region)).collect();
    tb.row(t("Region"), |ui, _| {
        ui.add(Label::new(region.join(", ")).truncate()).on_hover_text(t(msg!(
            "Picked in Manage > Building Codes, Structural, Steel Sections, where sections of your own are added too"
        )));
    });
    // Several regions may have a series of one name: each is then told by its region.
    let many = lists.len() > 1;
    let named = |l: &List, s: &str| if many { format!("{s} ({})", t(l.region)) } else { s.to_string() };
    let (custom, project) = (t(msg!("Custom")).to_string(), t(msg!("Project Sections")).to_string());
    let mut series: Vec<String> = lists.iter().flat_map(|l| l.series().into_iter().map(|s| named(l, s))).collect();
    if !own.is_empty() {
        series.push(project.clone());
    }
    let mut shown = match (size.zip(here), mine) {
        (_, Some(_)) => project.clone(),
        (Some((z, l)), None) => named(l, z.series),
        _ => custom.clone(),
    };
    if shown == custom {
        series.insert(0, custom);
    }
    let before = shown.clone();
    tb.pick(t(msg!("Series")), &mut shown, &series);
    if shown != before {
        if shown == project {
            let near = own.iter().min_by(|a, b| (a.section().1 - deep).abs().total_cmp(&(b.section().1 - deep).abs()));
            if let Some(s) = near {
                row.take_section(m, s.section());
            }
        } else if let Some(z) =
            lists.iter().find_map(|l| l.series().into_iter().find(|s| named(l, s) == shown).and_then(|s| nearest(l, s, deep)))
        {
            row.take(m, z);
        }
        return;
    }
    let names: Vec<String> = match (mine, size.zip(here)) {
        (Some(_), _) => own.iter().map(|s| s.name.trim().to_string()).collect(),
        (None, Some((z, l))) => l.of(z.series).map(|z| z.profile.name.clone()).collect(),
        _ => Vec::new(),
    };
    if !names.is_empty() {
        let mut shown = now.name.clone();
        tb.pick(t("Size"), &mut shown, &names);
        if shown != now.name
            && let Some(taken) = own.iter().find(|s| s.name.trim() == shown).map(OwnSection::section).or_else(|| m.steel_section(&shown))
        {
            row.take_section(m, taken);
            return;
        }
    }
    let about = t(msg!("Another size than the list's makes it a custom section"));
    row.width.row(tb, t(if row.round { "Diameter" } else { "Width" }), m.units.name(), about);
    if !row.round {
        row.depth.row(tb, t("Depth"), m.units.name(), about);
    }
    let (w, d) = row.size(m.units);
    for (label, x) in [(msg!("Web Thickness"), now.web), (msg!("Flange Thickness"), now.flange), (msg!("Wall Thickness"), now.thickness)] {
        if x > 0.0 {
            tb.shown(t(label), &m.length(x));
        }
    }
    tb.shown(t(msg!("Mass")), &mass(&now, (w, d), size));
}

/// How heavy a metre of section `p` is: what the list says of `size`, or worked out.
pub(crate) fn mass(p: &Profile, (w, d): (f64, f64), size: Option<&Size>) -> String {
    let kg = size.map_or_else(|| p.area(w, d) * 1e-6 * bimcraft_core::profiles::STEEL_DENSITY, |z| z.mass);
    format!("{} kg/m", (kg * 10.0).round() / 10.0)
}

fn colour(m: &Model, material: &str) -> Color32 {
    m.materials.get(material).map_or(pal().surface, |m| Color32::from_rgb(m.color[0], m.color[1], m.color[2]))
}

/// Steel section `p`, `w` by `d`, to scale in `rect`, with its width and depth under and beside it.
pub(crate) fn steel_section(ui: &Ui, m: &Model, rect: Rect, (w, d, p): &(f64, f64, Profile)) {
    let of = SectionOf {
        width: *w,
        depth: *d,
        round: p.shape == bimcraft_core::profiles::Shape::Chs,
        profile: Some(p),
        material: "",
        finish: None,
        length: 0.0,
        name: "",
    };
    section(ui, m, rect, &Row::new(m, &of));
}

/// The section of `row`, to scale in `rect`, with its width and depth under and beside it.
fn section(ui: &Ui, m: &Model, rect: Rect, row: &Row) {
    let units = m.units;
    let (w, d) = row.size(units);
    let fits = |x: f64| x.is_finite() && x > 0.0 && x < 1e6;
    if !fits(w) || !fits(d) {
        return;
    }
    let finish = row.finish.value(units).filter(|f| row.steel.is_none() && *f > 0.0 && *f <= 1000.0).unwrap_or(0.0);
    let room = rect.shrink2(vec2(40.0, 30.0));
    let (all_w, all_d) = (w + 2.0 * finish, d + 2.0 * finish);
    let scale = (f64::from(room.width()) / all_w).min(f64::from(room.height()) / all_d);
    let at = |p: P2| pos2(room.center().x + (p.0 * scale) as f32, room.center().y - (p.1 * scale) as f32);
    let painter = ui.painter_at(rect);
    let line = Stroke::new(1.0, pal().text);
    let plain = |half_w: f64, half_d: f64, fill: Color32, edge: Stroke| {
        if row.round {
            painter.circle(at(P2(0.0, 0.0)), (half_w * scale) as f32, fill, edge);
        } else {
            let r = Rect::from_two_pos(at(P2(-half_w, -half_d)), at(P2(half_w, half_d)));
            painter.rect(r, 0.0, fill, edge, StrokeKind::Inside);
        }
    };
    match &row.steel {
        Some(p) => {
            for piece in p.pieces(w, d) {
                let ring = piece.ring().into_iter().map(at).collect();
                painter.add(Shape::convex_polygon(ring, colour(m, &row.material), Stroke::NONE));
            }
            for ring in p.rings(w, d) {
                painter.add(Shape::closed_line(ring.into_iter().map(at).collect(), line));
            }
        }
        None => {
            if finish > 0.0 {
                plain(all_w / 2.0, all_d / 2.0, colour(m, &row.finish_material), Stroke::new(1.0, pal().muted));
            }
            plain(w / 2.0, d / 2.0, colour(m, &row.material), line);
        }
    }
    let font = FontId::proportional(10.5);
    painter.text(pos2(room.center().x, rect.bottom() - 12.0), Align2::CENTER_CENTER, m.length(w), font.clone(), pal().muted);
    if !row.round {
        let galley = painter.layout_no_wrap(m.length(d), font, pal().muted);
        let size = galley.size();
        let place = pos2(rect.left() + 14.0 - size.y / 2.0, room.center().y + size.x / 2.0);
        painter.add(egui::epaint::TextShape::new(place, galley, pal().muted).with_angle(-std::f32::consts::FRAC_PI_2));
    }
}

impl BimApp {
    /// A segmented column's or beam's segments in Properties: how long each comes out, and what a column holds the top of each
    /// to: what its type says, a height of its own, or a level and an offset from it. The last ends where the element does.
    pub(crate) fn member_segments(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(e) = model.elements.get(id).filter(|e| model.segment_count(e) > 1) else { return };
        let group = msg!("Segments");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let column = e.column();
        let at = if column.is_some() { model.column_joints(e) } else { model.beam_joints(e) };
        let last = at.len().saturating_sub(2);
        let mut tops: Vec<Value> = column.map_or_else(Vec::new, |c| (0..last).map(|i| json!(c.segment_top(i))).collect());
        let (mut changed, mut failed) = (false, None);
        let names = model.segment_names(e);
        let units = model.units;
        let levels: Vec<(Id, String)> = model.levels().iter().map(|(i, l)| (*i, l.name.clone())).collect();
        let (by_type, unconnected) = (t(msg!("By Type")).to_string(), t("Unconnected").to_string());
        grid(ui, ("member-segments", id), |ui| {
            for (i, span) in at.windows(2).enumerate() {
                let &[from, to] = span else { continue };
                let which = (i + 1).to_string();
                let called = names.get(i).map_or("", String::as_str);
                // One with a name goes by it.
                let label = |numbered: &str, plain: &str| {
                    if called.is_empty() { tf(numbered, &[&which]) } else { format!("{called} · {}", t(plain)) }
                };
                ui.label(label(msg!("Segment {} Length"), "Length"));
                ui.label(units.length(to - from));
                ui.end_row();
                let (Some(c), Some(top)) = (column, tops.get_mut(i)) else { continue };
                let name = ui.label(label(msg!("Segment {} Top"), "Top"));
                let held = c.segment_top(i);
                let on = held.and_then(|s| s.level).and_then(|g| model.elements.id(g));
                let now = match held {
                    None => by_type.clone(),
                    Some(_) => levels.iter().find(|(l, _)| Some(*l) == on).map_or_else(|| unconnected.clone(), |(_, n)| n.clone()),
                };
                let options: Vec<String> =
                    [by_type.clone(), unconnected.clone()].into_iter().chain(levels.iter().map(|(_, n)| n.clone())).collect();
                if let Some(picked) = combo(ui, (id, &format!("segment-top-{i}")), name.id, &now, &options) {
                    // Where it is now is kept: as its height, or as the offset from the level picked.
                    *top = if picked == by_type {
                        Value::Null
                    } else if let Some((l, _)) = levels.iter().find(|(_, n)| *n == picked) {
                        json!({"level": l, "offset": 0.0})
                    } else {
                        json!({"height": to - from})
                    };
                    changed = true;
                }
                ui.end_row();
                let Some(held) = held else { continue };
                let (said, value) = match on {
                    Some(_) => (label(msg!("Segment {} Top Offset"), "Top Offset"), held.offset),
                    None => (label(msg!("Segment {} Height"), "Height"), held.height.unwrap_or(to - from)),
                };
                let name = ui.label(said);
                if let Some(typed) = self.field(ui, id, &format!("segment-at-{i}"), model.field(value), name.id, units.name()) {
                    match units.parse(&typed) {
                        Some(x) => {
                            *top = match on {
                                Some(l) => json!({"level": l, "offset": x}),
                                None => json!({"height": x}),
                            };
                            changed = true;
                        }
                        None => failed = Some(tf("`{}` is not a length", &[typed.trim()])),
                    }
                }
                ui.end_row();
            }
        });
        let split = ui
            .add_enabled(!model.is_pinned(id), Button::new(t(msg!("Split by Segments"))))
            .on_hover_text(t(msg!("Makes each segment an element of its own, where it stands")));
        if let Some(text) = failed {
            self.status = crate::Status { text, error: true, folders: Vec::new() };
        } else if changed {
            self.run("modify", json!({"id": id, "segment_tops": tops}));
        } else if split.clicked()
            && let Some(made) = self.run("split_segments", json!({"id": id}))
        {
            // What it was is still what is selected, in its pieces.
            self.selection =
                made["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(|i| Id::try_from(i).ok()).collect();
        }
    }
}
