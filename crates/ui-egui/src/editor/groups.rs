//! Groups and arrays in the Family Editor, as the project's (`groups.rs`, `array.rs`): Create Group (GP) makes the symbols
//! selected one group; a click on one of them selects it whole; Edit Group changes it, and Finish makes every group of its
//! name what it now is (`Family::regroup`); Ungroup lets its symbols go, an array of it left as plain copies where they
//! stand. Array (AR) asks how in the project's dialog (Linear, Radial, Matrix), takes its clicks on the plan, and with Group
//! and Associate keeps the items as an array of the group (`family/groups.rs`), whose Number in Properties may be a
//! parameter's formula; without, it makes plain copies.

use std::collections::BTreeSet;

use bimcraft_core::array::{Fit, Kind, MAX_ITEMS, Rigid};
use bimcraft_core::family::annotation::PaperMark;
use bimcraft_core::family::groups::{Group, GroupArray, moved};
use bimcraft_core::family::{Expr, Symbol};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::TOL;
use bimcraft_i18n::msg;
use egui::{Context, Pos2, Rect, Stroke, Ui, vec2};

use super::select_box::Picked;
use super::views::SymbolKind;
use super::{FamilyEditor, SymbolText};
use crate::array::{Method, Mode};
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::{BimApp, big_button, ribbon};

/// The layouts a family's Array offers: no path to follow, nothing to stack.
pub(crate) const MODES: [Mode; 3] = [Mode::Linear, Mode::Radial, Mode::Matrix];

/// Edit Group, on: the group edited, its symbols as they were, the symbols the family had (what is drawn meanwhile joins),
/// and the draft to go back to on Cancel.
pub(crate) struct GroupEdit {
    pub(crate) group: Guid,
    before: Vec<Symbol>,
    had: BTreeSet<Guid>,
    draft: super::document::Draft,
}

fn number(x: f64) -> Expr {
    Expr::Number((x * 1e6).round() / 1e6 + 0.0)
}

fn pair(p: P2) -> [Expr; 2] {
    [number(p.0), number(p.1)]
}

impl FamilyEditor {
    /// The GUID of symbol `i`, given one where it has none yet: what a group names it by.
    fn symbol_guid(&mut self, i: usize) -> Option<Guid> {
        let y = self.symbols.get_mut(i)?;
        if y.ident.1.is_nil() {
            y.ident.1 = Guid::new();
        }
        Some(y.ident.1)
    }

    /// The group symbol `i` is in.
    pub(crate) fn group_of_symbol(&self, i: usize) -> Option<&Group> {
        let g = self.symbols.get(i)?.ident.1;
        (!g.is_nil()).then(|| self.groups.iter().find(|x| x.symbols.contains(&g))).flatten()
    }

    /// The places of group `g`'s symbols.
    fn members(&self, g: &Group) -> Vec<usize> {
        self.symbols.iter().enumerate().filter(|(_, y)| !y.ident.1.is_nil() && g.symbols.contains(&y.ident.1)).map(|(i, _)| i).collect()
    }

    /// The symbols selected, by place.
    pub(crate) fn picked_symbols(&self) -> Vec<usize> {
        self.selection
            .items()
            .iter()
            .filter_map(|p| match p {
                Picked::Symbol(i) if *i < self.symbols.len() => Some(*i),
                _ => None,
            })
            .collect()
    }

    /// The group selected: what the selection is, all of one group's symbols and nothing else.
    pub(crate) fn picked_group(&self) -> Option<Guid> {
        if self.group_edit.is_some() {
            return None;
        }
        let picked = self.picked_symbols();
        if picked.is_empty() || picked.len() != self.selection.len() {
            return None;
        }
        let g = self.group_of_symbol(picked[0])?;
        let members = self.members(g);
        (members.len() == picked.len() && members.iter().all(|i| picked.contains(i))).then_some(g.guid)
    }

    /// The array of group `g`, if one repeats it.
    pub(crate) fn array_of(&self, g: Guid) -> Option<usize> {
        self.arrays.iter().position(|a| a.group == g)
    }

    /// What a click or a box took, each symbol in a group with the rest of its group; while a group is edited, its own
    /// symbols one by one, and none of another group's.
    pub(crate) fn whole_groups(&self, taken: &[Picked]) -> Vec<Picked> {
        let mut out: Vec<Picked> = Vec::new();
        for p in taken {
            match (*p, &self.group_edit) {
                (Picked::Symbol(i), Some(e)) => {
                    if self.group_of_symbol(i).is_none_or(|g| g.guid == e.group) {
                        out.push(*p);
                    }
                }
                (Picked::Symbol(i), None) => match self.group_of_symbol(i) {
                    Some(g) => {
                        for q in self.members(g).into_iter().map(Picked::Symbol) {
                            if !out.contains(&q) {
                                out.push(q);
                            }
                        }
                    }
                    None => out.push(*p),
                },
                _ => out.push(*p),
            }
        }
        out
    }

    /// Create Group (GP): the symbols selected made one group, named the next "Group n" free; or why not.
    pub(crate) fn create_group(&mut self) -> Result<Guid, String> {
        let picked = self.picked_symbols();
        if picked.is_empty() {
            return Err(t(msg!("Create Group: select the lines, arcs, regions, texts and dots to group first.")).to_string());
        }
        if picked.iter().any(|i| self.group_of_symbol(*i).is_some()) {
            return Err(t(msg!("A symbol selected is in a group already: Ungroup it first.")).to_string());
        }
        let symbols: Vec<Guid> = picked.iter().filter_map(|i| self.symbol_guid(*i)).collect();
        let name =
            (1..).map(|n| format!("{} {n}", t(msg!("Group")))).find(|n| !self.groups.iter().any(|g| g.name == *n)).unwrap_or_default();
        let guid = Guid::new();
        self.groups.push(Group { guid, name, symbols });
        Ok(guid)
    }

    /// Ungroup (UG): the group selected let go, its symbols plain where they are; an array of it leaves its items as plain
    /// copies where they stand for the type shown.
    pub(crate) fn ungroup(&mut self) -> Option<String> {
        let g = self.picked_group()?;
        if let Some(k) = self.array_of(g) {
            let a = self.arrays.remove(k);
            let values = self.values();
            if let Ok(motions) = a.motions(&values) {
                self.bake(&self.picked_symbols(), &motions);
            }
        }
        self.groups.retain(|x| x.guid != g);
        None
    }

    /// Copies of symbols `of`, one for each of `motions`, added to the family as plain symbols.
    fn bake(&mut self, of: &[usize], motions: &[Rigid]) {
        let values = self.values();
        let Ok(f) = self.family() else { return };
        let originals: Vec<Symbol> = of.iter().filter_map(|i| f.symbols.get(*i).cloned()).collect();
        for r in motions {
            for y in &originals {
                let mut c = moved(y, &|p| r.map(p), r.turn, &values);
                (c.id, c.guid) = (Default::default(), Guid::default());
                self.symbols.push(SymbolText::of(&c));
            }
        }
    }

    /// Edit Group on the group selected: its symbols picked one by one until Finish or Cancel.
    pub(crate) fn edit_group(&mut self) {
        let Some(g) = self.picked_group() else { return };
        let draft = self.draft();
        let Ok(f) = self.family() else { return };
        let before: Vec<Symbol> = f.symbols.iter().filter(|y| f.group_of(y.guid).is_some_and(|x| x.guid == g)).cloned().collect();
        // Each symbol given a GUID now, so what is drawn meanwhile is told from what was there.
        let had = (0..self.symbols.len()).filter_map(|i| self.symbol_guid(i)).collect();
        self.group_edit = Some(GroupEdit { group: g, before, had, draft });
        self.let_everything_go();
    }

    /// Finish Edit Group: what was drawn meanwhile joins the group, and every group of its name becomes what it now is.
    pub(crate) fn finish_group_edit(&mut self) -> Option<String> {
        let e = self.group_edit.take()?;
        let all: Vec<Guid> = (0..self.symbols.len()).filter_map(|i| self.symbol_guid(i)).collect();
        let new: Vec<Guid> = all.into_iter().filter(|g| !e.had.contains(g) && self.groups.iter().all(|x| !x.symbols.contains(g))).collect();
        if let Some(x) = self.groups.iter_mut().find(|x| x.guid == e.group) {
            x.symbols.extend(new);
        }
        let values = self.values();
        let mut f = match self.family() {
            Ok(f) => f,
            Err(err) => return Some(err),
        };
        f.regroup(e.group, &e.before, &values);
        self.symbols = f.symbols.iter().map(SymbolText::of).collect();
        (self.groups, self.arrays) = (f.groups, f.arrays);
        // The group, selected again.
        let members = self.groups.iter().find(|x| x.guid == e.group).map(|x| self.members(x)).unwrap_or_default();
        self.selection.apply(&members.into_iter().map(Picked::Symbol).collect::<Vec<_>>(), super::select_box::How::Replace);
        None
    }

    /// Cancel Edit Group: everything as it was when the edit began.
    pub(crate) fn cancel_group_edit(&mut self) {
        if let Some(e) = self.group_edit.take() {
            self.put_back(e.draft);
        }
    }

    /// Array (AR) on the selection: its dialog asks how; or why not.
    pub(crate) fn array_start(&mut self) -> Result<(), String> {
        if self.picked_symbols().is_empty() {
            return Err(t(msg!("Array: select the symbols to array first.")).to_string());
        }
        if let Some(g) = self.picked_group()
            && self.array_of(g).is_some()
        {
            return Err(t(msg!("That group is arrayed already: change its Number in Properties.")).to_string());
        }
        if !MODES.contains(&self.arraying.mode) {
            self.arraying.mode = Mode::Linear;
        }
        self.arraying.error = None;
        self.array_asking = true;
        Ok(())
    }

    /// Whether Array is taking its clicks.
    pub(crate) fn arraying(&self) -> bool {
        self.views.symbol.as_ref().is_some_and(|d| d.kind == SymbolKind::Array)
    }

    /// The array the points clicked make, `at` the last (none while more are to come), its group left to be given.
    pub(crate) fn array_layout(&self, points: &[P2], at: P2) -> Option<GroupArray> {
        let o = &self.arraying;
        let n = crate::array::numbers(o, bimcraft_core::units::Units::default()).ok()?;
        let spread = o.method == Method::Spread;
        let fit = if spread { Fit::Second } else { o.method.fit() };
        let mut a = GroupArray { count: number(n.count as f64), fit, ..GroupArray::default() };
        let count = |reach: f64, s: f64| crate::array::fitting(reach, s);
        match (o.mode, points) {
            (Mode::Linear, [start]) | (Mode::Matrix, [start]) if o.mode == Mode::Linear => {
                let v = at - *start;
                if v.length() <= TOL {
                    return None;
                }
                (a.kind, a.to) = (Kind::Linear, Some(pair(v)));
                if spread {
                    let s = n.spacing?.abs();
                    (a.count, a.to) = (number(count(v.length(), s) as f64), Some(pair(v.unit() * s)));
                }
            }
            (Mode::Matrix, [start, second]) => {
                let (v, w) = (*second - *start, at - *start);
                if w.length() <= TOL || v.unit().cross(w.unit()).abs() < 1e-3 {
                    return None;
                }
                (a.kind, a.to, a.to2, a.rows) = (Kind::Matrix, Some(pair(v)), Some(pair(w)), Some(number(n.rows as f64)));
                if spread {
                    let s = n.spacing?.abs();
                    (a.count, a.rows) = (number(count(v.length(), s) as f64), Some(number(count(w.length(), s) as f64)));
                    (a.to, a.to2) = (Some(pair(v.unit() * s)), Some(pair(w.unit() * s)));
                }
            }
            (Mode::Radial, []) if !spread && n.angle.is_some() => {
                (a.kind, a.centre, a.angle) = (Kind::Radial, Some(pair(at)), Some(number(n.angle?)));
            }
            (Mode::Radial, [centre, from]) => {
                let raw = crate::array::heading(at - *centre) - crate::array::heading(*from - *centre);
                let sweep = (raw + 540.0).rem_euclid(360.0) - 180.0;
                if sweep.abs() < 1e-3 {
                    return None;
                }
                (a.kind, a.centre, a.angle) = (Kind::Radial, Some(pair(*centre)), Some(number(sweep)));
                if spread {
                    let step = n.angle?.abs();
                    (a.count, a.angle) = (number(count(sweep.abs(), step) as f64), Some(number(step * sweep.signum())));
                }
            }
            _ => return None,
        }
        // At least the original and one copy, at most what an array holds.
        let items = a.layout(&Default::default()).ok()?.items();
        (2..=MAX_ITEMS).contains(&items).then_some(a)
    }

    /// The motions of the array the points clicked and `at` would make: what the preview draws the selection by.
    pub(crate) fn array_preview(&self, points: &[P2], at: P2) -> Vec<Rigid> {
        self.array_layout(points, at).and_then(|a| a.motions(&self.values()).ok()).unwrap_or_default()
    }

    /// A click at `p` with Array: its next point, the array made once it has them all. Whether it was made, and what to say.
    pub(crate) fn array_click(&mut self, points: &mut Vec<P2>, p: P2) -> (bool, Option<String>) {
        let Some(a) = self.array_layout(points, p) else {
            points.push(p);
            let most = match self.arraying.mode {
                Mode::Matrix | Mode::Radial => 2,
                _ => 1,
            };
            if points.len() > most {
                points.clear();
                return (false, Some(t(msg!("Those points make no array: click again.")).to_string()));
            }
            return (false, None);
        };
        points.clear();
        (true, self.array_make(a))
    }

    /// Array `a` made of the selection: with Group and Associate, kept as an array of its group (the selection grouped when
    /// it isn't one); else plain copies.
    fn array_make(&mut self, mut a: GroupArray) -> Option<String> {
        if !self.arraying.group {
            let motions = match a.motions(&self.values()) {
                Ok(m) => m,
                Err(e) => return Some(e),
            };
            self.bake(&self.picked_symbols(), &motions);
            return None;
        }
        let g = match self.picked_group() {
            Some(g) => g,
            None => match self.create_group() {
                Ok(g) => g,
                Err(e) => return Some(e),
            },
        };
        (a.group, a.guid) = (g, Guid::new());
        self.arrays.push(a);
        let members = self.groups.iter().find(|x| x.guid == g).map(|x| self.members(x)).unwrap_or_default();
        self.selection.apply(&members.into_iter().map(Picked::Symbol).collect::<Vec<_>>(), super::select_box::How::Replace);
        None
    }

    /// The Number of the array of the group selected, as typed: a number or a formula of the family's parameters.
    pub(crate) fn array_number(&self) -> Option<String> {
        let k = self.array_of(self.picked_group()?)?;
        Some(super::expr_text(&self.arrays[k].count))
    }

    /// The Number of the array of the group selected made `text`: a whole number from 2, or a formula.
    pub(crate) fn set_array_number(&mut self, text: &str) -> Result<(), String> {
        let k = self.picked_group().and_then(|g| self.array_of(g)).ok_or_else(|| t(msg!("Select an arrayed group first.")).to_string())?;
        let e = super::text_expr(text);
        if let Expr::Number(x) = e
            && !(x.fract() == 0.0 && (2.0..=MAX_ITEMS as f64).contains(&x))
        {
            return Err(tf(msg!("The number is 2 to {}, the original among them."), &[&MAX_ITEMS.to_string()]));
        }
        self.arrays[k].count = e;
        Ok(())
    }
}

impl FamilyEditor {
    /// Properties of group `g`: its type's name and, while an array repeats it, the array's Number, a whole number or a
    /// formula of the family's parameters (a type's own count). What is wrong with what is typed.
    pub(crate) fn group_properties(&mut self, ui: &mut Ui, g: Guid) -> Option<String> {
        let name = self.groups.iter().find(|x| x.guid == g).map(|x| x.name.clone())?;
        let arrayed = self.array_of(g).is_some();
        let title = if arrayed { t(msg!("Array Group")) } else { t(msg!("Group")) };
        super::document::selector(ui, Icon::CreateGroup, &format!("{title}: {name}"));
        ui.add_space(6.0);
        let mut said = None;
        super::document::group(ui, msg!("Identity Data"), |ui| {
            let l = ui.label(t("Name"));
            let mut typed = name.clone();
            if ui.add(egui::TextEdit::singleline(&mut typed).desired_width(f32::INFINITY)).labelled_by(l.id).changed()
                && !typed.trim().is_empty()
            {
                for x in self.groups.iter_mut().filter(|x| x.name == name) {
                    x.name = typed.clone();
                }
            }
            ui.end_row();
        });
        if arrayed {
            let id = egui::Id::new(("family-array-number", g));
            let mut text: String = ui.data(|d| d.get_temp(id)).or_else(|| self.array_number()).unwrap_or_default();
            super::document::group(ui, msg!("Array"), |ui| {
                let l = ui.label(t(msg!("Number")));
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).labelled_by(l.id);
                r.clone().on_hover_text(t(msg!("How many items, the group among them: a number, or a parameter's name or formula")));
                if r.changed() {
                    if let Err(e) = self.set_array_number(&text) {
                        said = Some(e);
                    }
                    ui.data_mut(|d| d.insert_temp(id, text.clone()));
                }
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(id));
                }
                ui.end_row();
                if let Some(kind) = self.array_kind() {
                    let l = ui.label(t(msg!("Layout")));
                    ui.label(t(kind)).labelled_by(l.id);
                    ui.end_row();
                }
                // Move To, keeping the items where they stand, as the project's.
                let fit = self.array_of(g).map(|k| self.arrays[k].fit).unwrap_or_default();
                ui.label(t(msg!("Move To")));
                let name = |f: Fit| match f {
                    Fit::Second => t(msg!("2nd")),
                    Fit::Last => t(msg!("Last")),
                    Fit::LastSpace => t(msg!("Last −1")),
                };
                let mut picked = fit;
                let c = egui::ComboBox::from_id_salt(("family-array-fit", g)).selected_text(name(fit)).show_ui(ui, |ui| {
                    for f in [Fit::Second, Fit::Last, Fit::LastSpace] {
                        ui.selectable_value(&mut picked, f, name(f));
                    }
                });
                c.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, t("Move To")));
                if picked != fit {
                    self.set_array_fit(picked);
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let tip = msg!("Select All Items: the group, every item of the array lit with it; a click on any item selects them too");
                if ui.button(t(msg!("Select All Items"))).on_hover_text(t(tip)).clicked() {
                    let members = self.groups.iter().find(|x| x.guid == g).map(|x| self.members(x)).unwrap_or_default();
                    let all: Vec<Picked> = members.into_iter().map(Picked::Symbol).collect();
                    self.selection.apply(&all, super::select_box::How::Replace);
                }
                let tip = msg!("Dissolve Array: the array let go, each item another group of this one's name where it stands");
                if ui.button(t(msg!("Dissolve Array"))).on_hover_text(t(tip)).clicked() {
                    self.dissolve_array();
                }
            });
        }
        said
    }
}

/// Every point of `m`: what a group's frame is drawn round.
fn mark_points(m: &PaperMark) -> Vec<P2> {
    match m {
        PaperMark::Line { pts, .. } => pts.clone(),
        PaperMark::Fill { shape, .. } => shape.lines.iter().flat_map(|l| l.points()).collect(),
        PaperMark::Dot { centre, radius } => vec![*centre - P2(*radius, *radius), *centre + P2(*radius, *radius)],
        PaperMark::Label { at, .. } => vec![*at],
    }
}

/// Expression `e` times `k`: a number's product, or the formula multiplied.
fn scaled(e: &Expr, k: f64) -> Expr {
    match e {
        Expr::Number(x) => number(x * k),
        Expr::Formula(_) if (k - 1.0).abs() < 1e-12 => e.clone(),
        Expr::Formula(_) => super::text_expr(&format!("({}) * {}", super::expr_text(e), super::number_text(k))),
    }
}

impl FamilyEditor {
    /// The marks of group `g`'s symbols as the family draws them, its array's items left out.
    fn group_marks(&self, g: &Group) -> Vec<PaperMark> {
        let Ok(mut f) = self.shown_family() else { return Vec::new() };
        f.arrays.clear();
        let members = self.members(g);
        bimcraft_core::family::annotation::marks_indexed(&f, &self.values())
            .unwrap_or_default()
            .into_iter()
            .filter(|(i, _)| members.contains(i))
            .map(|(_, m)| m)
            .collect()
    }

    /// The group selected framed, as the project's: a dashed frame round its symbols and a cross at its middle. With an array
    /// of it, the array's controls as the project's: its items lit, a dashed line through its first row (an arc round a
    /// radial array's centre), a dot at each item, the centre's cross and its count past the last.
    pub(crate) fn paint_group_controls(&self, painter: &egui::Painter, screen: &dyn Fn(P2) -> Pos2) {
        let Some(g) = self.picked_group().and_then(|g| self.groups.iter().find(|x| x.guid == g)) else { return };
        let marks = self.group_marks(g);
        let points: Vec<P2> = marks.iter().flat_map(mark_points).collect();
        if points.is_empty() {
            return;
        }
        let ink = crate::style::canvas_pal().accent;
        let thin = Stroke::new(1.0, ink);
        let (mut lo, mut hi) = (Pos2::new(f32::INFINITY, f32::INFINITY), Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
        for q in &points {
            let s = screen(*q);
            (lo, hi) = (lo.min(s), hi.max(s));
        }
        let r = Rect::from_min_max(lo, hi).expand(6.0);
        let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        painter.extend(egui::Shape::dashed_line(&ring, thin, 6.0, 4.0));
        let (a, b) =
            points.iter().fold((points[0], points[0]), |(a, b), q| (P2(a.0.min(q.0), a.1.min(q.1)), P2(b.0.max(q.0), b.1.max(q.1))));
        let middle = (a + b) * 0.5;
        let cross = |o: Pos2, stroke: Stroke| {
            painter.line_segment([o - vec2(6.0, 0.0), o + vec2(6.0, 0.0)], stroke);
            painter.line_segment([o - vec2(0.0, 6.0), o + vec2(0.0, 6.0)], stroke);
        };
        cross(screen(middle), Stroke::new(1.5, ink));
        let Some(arr) = self.array_of(g.guid).and_then(|k| self.arrays[k].layout(&self.values()).ok()) else { return };
        let motions: Vec<Rigid> = (0..arr.items()).map(|i| arr.motion(i)).collect();
        // Its items, lit as the group is.
        for r in motions.iter().skip(1).take(crate::canvas::ARRAY_GHOSTS) {
            for m in &marks {
                match m.moved(r) {
                    PaperMark::Fill { shape, .. } => {
                        for l in &shape.lines {
                            painter.add(egui::Shape::line(l.points().into_iter().map(screen).collect(), thin));
                        }
                    }
                    moved => {
                        painter.add(egui::Shape::line(mark_points(&moved).into_iter().map(screen).collect(), thin));
                    }
                }
            }
        }
        // The line through its first row, a dot at each item, the centre's cross and the count past the last.
        let origins: Vec<P2> = motions.iter().map(|r| r.map(middle)).collect();
        let row: Vec<P2> = origins.iter().take(arr.count).copied().collect();
        let line: Vec<Pos2> = match arr.kind {
            Kind::Radial => {
                let (rad, from) = (middle.dist(arr.centre), crate::array::heading(middle - arr.centre));
                let sweep = arr.angle_step() * (arr.count.max(1) - 1) as f64;
                let n = ((sweep.abs() / 5.0).ceil() as usize).clamp(2, 180);
                (0..=n)
                    .map(|k| {
                        let a = (from + sweep * k as f64 / n as f64).to_radians();
                        screen(arr.centre + P2(rad * a.cos(), rad * a.sin()))
                    })
                    .collect()
            }
            _ => row.iter().map(|q| screen(*q)).collect(),
        };
        for w in line.windows(2) {
            painter.extend(egui::Shape::dashed_line(w, thin, 6.0, 4.0));
        }
        for o in &origins {
            painter.circle_filled(screen(*o), 2.5, ink);
        }
        if arr.kind == Kind::Radial {
            cross(screen(arr.centre), thin);
        }
        if let (Some(last), Some(before)) = (line.last(), line.len().checked_sub(2).and_then(|i| line.get(i))) {
            let along = (*last - *before).normalized();
            let at = *last + if along.is_finite() { along * 18.0 } else { vec2(18.0, 0.0) };
            let font = egui::FontId::proportional(13.0);
            painter.text(at, egui::Align2::CENTER_CENTER, arr.count.to_string(), font, ink);
        }
    }

    /// The array of the group selected: its layout's name, as Properties says it.
    fn array_kind(&self) -> Option<&'static str> {
        let k = self.array_of(self.picked_group()?)?;
        Some(match self.arrays[k].kind {
            Kind::Radial => msg!("Radial"),
            Kind::Matrix => msg!("Matrix"),
            _ => msg!("Linear"),
        })
    }

    /// Move To of the array of the group selected made `fit`, its items kept where they stand for the type shown: its reach
    /// (or angle) scaled from the spaces it measured to the ones it now does.
    pub(crate) fn set_array_fit(&mut self, fit: Fit) {
        let Some(k) = self.picked_group().and_then(|g| self.array_of(g)) else { return };
        let values = self.values();
        let a = &self.arrays[k];
        let Ok(laid) = a.layout(&values) else { return };
        let whole = a.kind == Kind::Radial && (laid.angle.abs() - 360.0).abs() < 1e-9;
        let k_by = fit.spaces(laid.count, whole) / a.fit.spaces(laid.count, whole);
        let a = &mut self.arrays[k];
        if !k_by.is_finite() || a.fit == fit {
            return;
        }
        a.to = a.to.as_ref().map(|[x, y]| [scaled(x, k_by), scaled(y, k_by)]);
        a.to2 = a.to2.as_ref().map(|[x, y]| [scaled(x, k_by), scaled(y, k_by)]);
        a.angle = a.angle.as_ref().map(|x| scaled(x, k_by));
        a.fit = fit;
    }

    /// Dissolve Array: the array of the group selected let go, each of its items another group of its name where it stands.
    pub(crate) fn dissolve_array(&mut self) {
        let Some(g) = self.picked_group() else { return };
        let Some(k) = self.array_of(g) else { return };
        let a = self.arrays.remove(k);
        let values = self.values();
        let Ok(motions) = a.motions(&values) else { return };
        let Ok(f) = self.family() else { return };
        let Some(group) = self.groups.iter().find(|x| x.guid == g).cloned() else { return };
        let originals: Vec<Symbol> = f.symbols.iter().filter(|y| group.symbols.contains(&y.guid)).cloned().collect();
        for r in motions {
            let mut symbols = Vec::new();
            for y in &originals {
                let mut c = moved(y, &|p| r.map(p), r.turn, &values);
                (c.id, c.guid) = (Default::default(), Guid::new());
                symbols.push(c.guid);
                self.symbols.push(SymbolText::of(&c));
            }
            self.groups.push(Group { guid: Guid::new(), name: group.name.clone(), symbols });
        }
    }
}

impl BimApp {
    /// The Family Editor's Array dialog, while it asks: the project's form with the layouts a family takes.
    pub(crate) fn family_array_window(&mut self, ctx: &Context, ed: &mut FamilyEditor) {
        if !ed.array_asking {
            return;
        }
        let (mut ok, mut cancel) = (false, false);
        let o = &mut ed.arraying;
        let r = crate::popup::Modal::new(egui::Id::new("family-array-how"), t("Array")).width(470.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| crate::array::form(ui, o, &MODES));
            crate::popup::footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok |= ui.button(t("OK")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            ed.array_asking = false;
            return;
        }
        if ok {
            match crate::array::numbers(&ed.arraying, self.session.model.units) {
                Ok(_) => {
                    ed.array_asking = false;
                    ed.start_symbol_draw(SymbolKind::Array);
                }
                Err(e) => ed.arraying.error = Some(e),
            }
        }
    }

    /// The Modify tab's Create panel and, with a group selected or edited, the Group or Edit Group panel.
    pub(crate) fn family_group_panels(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        if ed.group_edit.is_some() {
            ribbon::panel(ui, msg!("Edit Group"), |ui| {
                let tip = msg!("Finish: the group's type becomes what it now is, and every group of it changes with it");
                if crate::inked_button(ui, Icon::Check, msg!("Finish Edit Group"), false, tip, Some(crate::style::pal().context)).clicked()
                    && let Some(e) = ed.finish_group_edit()
                {
                    self.status = crate::Status { text: e, error: true };
                }
                let tip = msg!("Cancel: the group and everything else as it was when the edit began");
                if crate::inked_button(ui, Icon::Close, msg!("Cancel Edit Group"), false, tip, Some(crate::style::pal().error)).clicked() {
                    ed.cancel_group_edit();
                }
            });
            return;
        }
        ribbon::panel(ui, msg!("Create"), |ui| {
            let tip = msg!("Create Group (GP): the selected symbols made one group");
            if big_button(ui, Icon::CreateGroup, "Create Group", false, tip).clicked()
                && let Err(e) = ed.create_group()
            {
                self.status = crate::Status { text: e, error: true };
            }
        });
        if ed.picked_group().is_none() {
            return;
        }
        ribbon::panel(ui, msg!("Group"), |ui| {
            let tip = msg!("Edit Group: change its symbols; Finish changes every group of its type");
            if big_button(ui, Icon::EditGroup, msg!("Edit Group"), false, tip).clicked() {
                ed.edit_group();
            }
            let tip = msg!("Ungroup (UG): its symbols as plain symbols, where they are");
            if big_button(ui, Icon::Ungroup, "Ungroup", false, tip).clicked() {
                ed.ungroup();
            }
        });
    }
}
