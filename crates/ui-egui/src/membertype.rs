//! A column's or a beam's type in Type Properties: which of its three kinds it is (a plain section, a standard steel one, a
//! family), then its segments drawn to scale beside the section of the one picked, and that one's size, material and finish.
//! What is typed goes to `type` as its `segments`, or its `family`.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Model, Profile};
use bimcraft_core::segments::{BEAM_FAMILIES, Build, COLUMN_FAMILIES, MAX_SEGMENTS, MemberFamily, MemberType, SectionOf, joints};
use bimcraft_core::steel_library::{self, List, Size};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align2, Button, Color32, FontId, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::{OriginalLength, combo, grid, group_header};
use crate::style::pal;
use crate::typeprops::Table;

/// How tall the drawings are.
const TALL: f32 = 210.0;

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
        self.steel = Some(size.profile.clone());
        self.round = size.profile.shape == bimcraft_core::profiles::Shape::Chs;
        (self.width, self.depth) = (Typed::new(m, size.width, false), Typed::new(m, size.depth, false));
        self.finish = Typed::new(m, 0.0, true);
        self.stood = (size.width, size.depth);
    }

    /// What it is, in a few words.
    fn said(&self, m: &Model) -> String {
        let (w, d) = self.size(m.units);
        match self.profile(m.units) {
            Some(p) if !p.name.is_empty() => p.name,
            _ if self.round => format!("⌀ {}", m.length(w)),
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
            let plain = SectionOf { width: 300.0, depth: 300.0, round: false, profile: None, material: "", finish: None, length: 0.0 };
            (None, vec![Row::new(m, &plain)])
        });
        Some(MemberRows { beam: category == "beam", family, rows, picked: 0 })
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

    /// Its rows in the table.
    pub(crate) fn show(&mut self, tb: &mut Table, m: &Model, strong: bool) {
        tb.group("Construction");
        let kinds: Vec<String> = KINDS.iter().map(|(_, n)| t(n).to_string()).collect();
        let now = self.kind();
        let mut shown = KINDS.iter().find(|(k, _)| *k == now).map(|(_, n)| t(n).to_string()).unwrap_or_default();
        tb.pick(t(msg!("Kind")), &mut shown, &kinds);
        if let Some((to, _)) = KINDS.iter().find(|(_, n)| t(n) == shown) {
            self.set_kind(m, *to);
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
        tb.full(|ui| self.editor(ui, m));
        let many = self.rows.len() > 1;
        let last = self.picked + 1 == self.rows.len();
        let units = m.units;
        tb.group("Dimensions");
        if many {
            let which = tf("{} of {}", &[&(self.picked + 1).to_string(), &self.rows.len().to_string()]);
            tb.shown(t("Segment"), &which);
        }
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
        if many {
            if last {
                tb.shown(t("Length"), t(msg!("What the others leave")));
            } else {
                let about = msg!("Blank: an equal share of what the segments with a length leave");
                row.length.row(tb, t("Length"), t(msg!("Shared")), t(about));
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

    /// The segments drawn to scale, a click picking one, the section of the one picked beside them, and the buttons that add,
    /// move and take away.
    fn editor(&mut self, ui: &mut Ui, m: &Model) {
        let wide = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(wide, TALL), Sense::hover());
        let split = area.left() + if self.beam { wide * 0.62 } else { wide * 0.42 };
        let along = Rect::from_min_max(area.min, pos2(split - 4.0, area.bottom()));
        let across = Rect::from_min_max(pos2(split + 4.0, area.top()), area.max);
        for r in [along, across] {
            ui.painter().rect(r, 4.0, pal().control, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        }
        self.elevation(ui, m, along);
        if let Some(row) = self.rows.get(self.picked) {
            section(ui, m, across, row);
        }
        ui.horizontal_wrapped(|ui| {
            let (k, n) = (self.picked, self.rows.len());
            // A column's first segment is its lowest: up is on.
            let (on, back) =
                if self.beam { (msg!("Move Toward End"), msg!("Move Toward Start")) } else { (msg!("Move Up"), msg!("Move Down")) };
            if ui.add_enabled(n < MAX_SEGMENTS, Button::new(t(msg!("Add Segment")))).clicked()
                && let Some(mut row) = self.rows.get(k).cloned()
            {
                row.length = Typed::new(m, 0.0, true);
                self.rows.insert(k + 1, row);
                self.picked = k + 1;
            }
            if ui.add_enabled(k + 1 < n, Button::new(t(on))).clicked() {
                self.rows.swap(k, k + 1);
                self.picked = k + 1;
            }
            if ui.add_enabled(k > 0 && n > 1, Button::new(t(back))).clicked() {
                self.rows.swap(k, k - 1);
                self.picked = k - 1;
            }
            if ui.add_enabled(n > 1, Button::new(t(msg!("Remove Segment")))).clicked() {
                self.rows.remove(k);
                self.picked = k.min(n.saturating_sub(2));
            }
        });
    }

    /// The segments as an element 3 m long or more would have them: a column from its base up, a beam from its start on.
    fn elevation(&mut self, ui: &mut Ui, m: &Model, rect: Rect) {
        let units = m.units;
        let lengths: Vec<f64> = self.rows.iter().map(|r| r.length.value(units).unwrap_or(0.0).max(0.0)).collect();
        let fixed: f64 = lengths.iter().sum();
        let free = lengths.iter().enumerate().filter(|(i, l)| **l == 0.0 || i + 1 == lengths.len()).count();
        let total = if self.rows.len() == 1 { 3000.0 } else { (fixed + free as f64 * (fixed / 3.0).max(600.0)).max(3000.0) };
        let at = joints(0.0, total, &lengths, &[]);
        let room = rect.shrink2(if self.beam { vec2(16.0, 44.0) } else { vec2(44.0, 16.0) });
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
        let scale = f64::from(thick) / widest;
        let mut picked = None;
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
            let name = tf("Segment {}: {}", &[&(i + 1).to_string(), &row.said(m)]);
            let on = i == self.picked;
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
            if (on && self.rows.len() > 1) || r.hovered() {
                let glow = if on { 0.22 } else { 0.1 };
                ui.painter().rect(touch, 2.0, pal().accent.gamma_multiply(glow), Stroke::new(1.5, pal().accent), StrokeKind::Inside);
            }
            let label = pos2(
                if self.beam { touch.center().x } else { touch.left() + 14.0 },
                if self.beam { touch.top() + 14.0 } else { touch.center().y },
            );
            ui.painter().text(label, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(11.0), pal().text);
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

/// A steel segment's: its list where the building code offers several, its series and its size, its width and depth, which make it
/// a custom one when they are typed over, and what the table says of it.
fn steel_rows(tb: &mut Table, m: &Model, row: &mut Row) {
    let Some(now) = row.profile(m.units) else { return };
    let mut lists: Vec<&'static List> = m.steel_lists();
    let of = |l: &&'static List| l.sizes.iter().any(|z| z.profile.name == now.name);
    let here = lists.iter().copied().find(of).or_else(|| steel_library::lists().iter().find(of));
    // One of a list the project's code doesn't offer keeps its list, listed after the rest.
    if let Some(l) = here.filter(|l| !lists.iter().any(|o| o.key == l.key)) {
        lists.push(l);
    }
    let deep = row.size(m.units).1;
    let custom = t(msg!("Custom")).to_string();
    let named = |l: &List| format!("{} ({})", t(l.region), l.standard);
    let list = if lists.len() > 1 {
        let mut options: Vec<String> = lists.iter().map(|l| named(l)).collect();
        let mut shown = here.map_or_else(|| custom.clone(), named);
        if here.is_none() {
            options.insert(0, custom.clone());
        }
        let before = shown.clone();
        tb.pick(t(msg!("Section List")), &mut shown, &options);
        if shown != before
            && let Some(l) = lists.iter().copied().find(|l| named(l) == shown)
        {
            if let Some(z) = l.series().first().and_then(|s| nearest(l, s, deep)) {
                row.take(m, z);
            }
            return;
        }
        here
    } else {
        here.or(lists.first().copied())
    };
    let size = here.and_then(|l| l.sizes.iter().find(|z| z.profile.name == now.name));
    if let Some(l) = list {
        let mut series: Vec<String> = l.series().into_iter().map(String::from).collect();
        let mut shown = size.map_or_else(|| custom.clone(), |z| z.series.to_string());
        if size.is_none() {
            series.insert(0, custom.clone());
        }
        let before = shown.clone();
        tb.pick(t(msg!("Series")), &mut shown, &series);
        if shown != before {
            if let Some(z) = nearest(l, &shown, deep) {
                row.take(m, z);
            }
            return;
        }
        if let Some(z) = size {
            let names: Vec<String> = l.of(z.series).map(|z| z.profile.name.clone()).collect();
            let mut shown = now.name.clone();
            tb.pick(t("Size"), &mut shown, &names);
            if shown != now.name
                && let Some(z) = l.sizes.iter().find(|z| z.profile.name == shown)
            {
                row.take(m, z);
                return;
            }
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
    let mass = size.map_or_else(|| now.area(w, d) * 1e-6 * bimcraft_core::profiles::STEEL_DENSITY, |z| z.mass);
    tb.shown(t(msg!("Mass")), &format!("{} kg/m", (mass * 10.0).round() / 10.0));
}

fn colour(m: &Model, material: &str) -> Color32 {
    m.materials.get(material).map_or(pal().surface, |m| Color32::from_rgb(m.color[0], m.color[1], m.color[2]))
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
        let units = model.units;
        let levels: Vec<(Id, String)> = model.levels().iter().map(|(i, l)| (*i, l.name.clone())).collect();
        let (by_type, unconnected) = (t(msg!("By Type")).to_string(), t("Unconnected").to_string());
        grid(ui, ("member-segments", id), |ui| {
            for (i, span) in at.windows(2).enumerate() {
                let &[from, to] = span else { continue };
                let which = (i + 1).to_string();
                ui.label(tf(msg!("Segment {} Length"), &[&which]));
                ui.label(units.length(to - from));
                ui.end_row();
                let (Some(c), Some(top)) = (column, tops.get_mut(i)) else { continue };
                let name = ui.label(tf(msg!("Segment {} Top"), &[&which]));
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
                let (label, value) = match on {
                    Some(_) => (msg!("Segment {} Top Offset"), held.offset),
                    None => (msg!("Segment {} Height"), held.height.unwrap_or(to - from)),
                };
                let name = ui.label(tf(label, &[&which]));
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
