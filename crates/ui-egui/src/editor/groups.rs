//! Groups and arrays in the Family Editor, as the project's (`groups.rs`, `array.rs`): Create Group (GP) makes the symbols
//! selected one group; a click on one of them selects it whole; Edit Group changes it, and Finish makes every group of its
//! name what it now is (`Family::regroup`); Ungroup lets its symbols go, an array of it left as plain copies where they
//! stand. Array (AR) asks how in the project's dialog (Linear, Radial, Matrix), takes its clicks on the plan, and with Group
//! and Associate keeps the items as an array of the group (`family/groups.rs`), whose Number in Properties may be a
//! parameter's formula; without, it makes plain copies.
//!
//! Forms and nested instances are grouped and arrayed too, apart from symbols: in a plan or an elevation, whose work plane the
//! array lies in, always kept as an array. Its items may stand between the two clicks, and a spacing may set how many there are.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::array::{Fit, Kind, MAX_ITEMS, Rigid};
use bimcraft_core::family::annotation::PaperMark;
use bimcraft_core::family::groups::{Group, GroupArray, Spacing, moved};
use bimcraft_core::family::views::{self as fv, Staged, Which};
use bimcraft_core::family::{Expr, Family, Symbol, Val};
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
use crate::properties::Format;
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
    /// The GUID of `p`, a symbol, a form or a nested instance, given one where it has none yet: what a group names it by.
    fn part_guid(&mut self, p: Picked) -> Option<Guid> {
        let g = match p {
            Picked::Symbol(i) => &mut self.symbols.get_mut(i)?.ident.1,
            Picked::Form(i) => &mut self.forms.get_mut(i)?.original.guid,
            Picked::Nested(i) => &mut self.nested_instances.get_mut(i)?.guid,
            _ => return None,
        };
        if g.is_nil() {
            *g = Guid::new();
        }
        Some(*g)
    }

    /// The group `p` is in.
    fn group_of(&self, p: Picked) -> Option<&Group> {
        let (g, of): (Guid, fn(&Group) -> &Vec<Guid>) = match p {
            Picked::Symbol(i) => (self.symbols.get(i)?.ident.1, |x| &x.symbols),
            Picked::Form(i) => (self.forms.get(i)?.original.guid, |x| &x.forms),
            Picked::Nested(i) => (self.nested_instances.get(i)?.guid, |x| &x.instances),
            _ => return None,
        };
        (!g.is_nil()).then(|| self.groups.iter().find(|x| of(x).contains(&g))).flatten()
    }

    /// The symbols, forms and nested instances of group `g`.
    fn members(&self, g: &Group) -> Vec<Picked> {
        let of = |guids: Vec<Guid>, listed: &[Guid], what: fn(usize) -> Picked| -> Vec<Picked> {
            guids.iter().enumerate().filter(|(_, x)| !x.is_nil() && listed.contains(x)).map(|(i, _)| what(i)).collect()
        };
        let mut out = of(self.symbols.iter().map(|y| y.ident.1).collect(), &g.symbols, Picked::Symbol);
        out.extend(of(self.forms.iter().map(|f| f.original.guid).collect(), &g.forms, Picked::Form));
        out.extend(of(self.nested_instances.iter().map(|n| n.guid).collect(), &g.instances, Picked::Nested));
        out
    }

    /// Group `g` selected, whole.
    fn select_group(&mut self, g: Guid) {
        let members = self.groups.iter().find(|x| x.guid == g).map(|x| self.members(x)).unwrap_or_default();
        self.selection.apply(&members, super::select_box::How::Replace);
    }

    /// What a group may hold of what is selected: its symbols, forms and nested instances. A profile's outline, edited as its
    /// twin's one form, is lines a sweep builds, never a part of a group.
    pub(crate) fn picked_parts(&self) -> Vec<Picked> {
        let outline = |p: &Picked| self.category == bimcraft_core::family::Category::Profile && matches!(p, Picked::Form(_));
        let part = |p: &Picked| matches!(p, Picked::Symbol(_) | Picked::Form(_) | Picked::Nested(_)) && !outline(p) && self.holds(*p);
        self.selection.items().iter().copied().filter(part).collect()
    }

    /// Whether 3D parts are selected, forms or nested instances.
    pub(crate) fn picked_solid(&self) -> bool {
        self.picked_parts().iter().any(|p| !matches!(p, Picked::Symbol(_)))
    }

    /// The edges view `which` sees the 3D parts selected with, in its millimetres.
    pub(super) fn picked_edges(&self, f: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which) -> Vec<(P2, P2)> {
        let edges = |p: Picked| match p {
            Picked::Form(i) => fv::outline_edges(f, values, st, which, i),
            Picked::Nested(i) => fv::nested_outline_edges(f, values, st, which, i),
            _ => Vec::new(),
        };
        self.picked_parts().into_iter().flat_map(edges).collect()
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

    /// The group selected: what the selection is, all of one group and nothing else.
    pub(crate) fn picked_group(&self) -> Option<Guid> {
        if self.group_edit.is_some() {
            return None;
        }
        let picked = self.picked_parts();
        if picked.len() != self.selection.len() {
            return None;
        }
        let g = self.group_of(*picked.first()?)?;
        let members = self.members(g);
        (members.len() == picked.len() && members.iter().all(|p| picked.contains(p))).then_some(g.guid)
    }

    /// The array of group `g`, if one repeats it.
    pub(crate) fn array_of(&self, g: Guid) -> Option<usize> {
        self.arrays.iter().position(|a| a.group == g)
    }

    /// What a click or a box took, each symbol, form and nested instance in a group with the rest of its group; while a group
    /// is edited, its own one by one, and none of another group's.
    pub(crate) fn whole_groups(&self, taken: &[Picked]) -> Vec<Picked> {
        let mut out: Vec<Picked> = Vec::new();
        for p in taken {
            match (self.group_of(*p), &self.group_edit) {
                (Some(g), Some(e)) if g.guid != e.group => {}
                (Some(g), None) => {
                    for q in self.members(g) {
                        if !out.contains(&q) {
                            out.push(q);
                        }
                    }
                }
                _ => out.push(*p),
            }
        }
        out
    }

    /// Create Group (GP): the symbols selected made one group, or the forms and nested instances, named the next "Group n"
    /// free; or why not.
    pub(crate) fn create_group(&mut self) -> Result<Guid, String> {
        if self.is_truss() {
            return Err(t(msg!("A truss family's webs aren't grouped.")).to_string());
        }
        let picked = self.picked_parts();
        if picked.is_empty() {
            return Err(t(msg!("Create Group: select the symbols, forms or nested families to group first.")).to_string());
        }
        if picked.iter().any(|p| self.group_of(*p).is_some()) {
            return Err(t(msg!("Something selected is in a group already: Ungroup it first.")).to_string());
        }
        let name =
            (1..).map(|n| format!("{} {n}", t(msg!("Group")))).find(|n| !self.groups.iter().any(|g| g.name == *n)).unwrap_or_default();
        let mut made = Group { guid: Guid::new(), name, ..Group::default() };
        self.join(&mut made, &picked);
        if made.solid() && !made.symbols.is_empty() {
            return Err(t(msg!("A group doesn't hold symbols and 3D parts together yet: group each on its own.")).to_string());
        }
        let guid = made.guid;
        self.groups.push(made);
        Ok(guid)
    }

    /// `parts` put in group `g`, each by its GUID.
    fn join(&mut self, g: &mut Group, parts: &[Picked]) {
        for p in parts {
            let Some(guid) = self.part_guid(*p) else { continue };
            match p {
                Picked::Symbol(_) => g.symbols.push(guid),
                Picked::Form(_) => g.forms.push(guid),
                Picked::Nested(_) => g.instances.push(guid),
                _ => {}
            }
        }
    }

    /// Every symbol, form and nested instance.
    fn every_part(&self) -> Vec<Picked> {
        let symbols = (0..self.symbols.len()).map(Picked::Symbol);
        symbols.chain((0..self.forms.len()).map(Picked::Form)).chain((0..self.nested_instances.len()).map(Picked::Nested)).collect()
    }

    /// Ungroup (UG): the group selected let go, its symbols plain where they are; an array of it leaves its items as plain
    /// copies where they stand for the type shown (one of 3D parts, the parts alone, where they are drawn).
    pub(crate) fn ungroup(&mut self) -> Option<String> {
        let g = self.picked_group()?;
        if let Some(k) = self.array_of(g) {
            let a = self.arrays.remove(k);
            let values = self.values();
            if !self.picked_solid()
                && let Ok(motions) = a.motions(&values)
            {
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
        // Each part given a GUID now, so what is drawn meanwhile is told from what was there.
        let had = self.every_part().into_iter().filter_map(|p| self.part_guid(p)).collect();
        self.group_edit = Some(GroupEdit { group: g, before, had, draft });
        self.let_everything_go();
    }

    /// Finish Edit Group: what was drawn meanwhile joins the group, and every group of its name becomes what it now is.
    pub(crate) fn finish_group_edit(&mut self) -> Option<String> {
        let e = self.group_edit.take()?;
        let solid = self.groups.iter().find(|x| x.guid == e.group).is_some_and(Group::solid);
        // What was drawn of the group's own sort: symbols join a group of symbols, 3D parts one of 3D parts.
        let mut new = self.every_part();
        new.retain(|p| {
            matches!(p, Picked::Symbol(_)) != solid
                && self.group_of(*p).is_none()
                && self.part_guid(*p).is_some_and(|g| !e.had.contains(&g))
        });
        if let Some(k) = self.groups.iter().position(|x| x.guid == e.group) {
            let mut g = self.groups[k].clone();
            self.join(&mut g, &new);
            self.groups[k] = g;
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
        self.select_group(e.group);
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
        let picked = self.picked_parts();
        if picked.is_empty() {
            return Err(t(msg!("Array: select the symbols, forms or nested families to array first.")).to_string());
        }
        if self.picked_solid() {
            if picked.iter().any(|p| matches!(p, Picked::Symbol(_))) {
                return Err(t(msg!("Array takes symbols or 3D parts, not both at once yet.")).to_string());
            }
            if !self.editing_2d() {
                return Err(t(msg!("Array: open a plan or an elevation, where its two points are clicked.")).to_string());
            }
        } else if self.arraying.method == Method::Between {
            self.arraying.method = Method::Increment;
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
        let n = crate::array::numbers(o, o.units).ok()?;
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
        // At least the original and one copy (between two ends, one), at most what an array holds.
        let items = a.layout(&Default::default()).ok()?.items();
        (if fit == Fit::Between { 1 } else { 2 }..=MAX_ITEMS).contains(&items).then_some(a)
    }

    /// The motions of the array the points clicked and `at` would make: what the preview draws the selection by.
    pub(crate) fn array_preview(&self, points: &[P2], at: P2) -> Vec<Rigid> {
        let Some(a) = self.array_layout(points, at) else { return Vec::new() };
        let first = usize::from(a.fit != Fit::Between);
        a.item_motions(&self.values()).unwrap_or_default().into_iter().skip(first).map(|(_, _, r)| r).collect()
    }

    /// A click at `p` with Array: its next point, the array made once it has them all. Whether it was made, and what to say. `seen` is the view
    /// clicked in, whose work plane an array of 3D parts lies in.
    pub(crate) fn array_click(&mut self, points: &mut Vec<P2>, p: P2, seen: Option<(&Staged, Which)>) -> (bool, Option<String>) {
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
        let a = match seen.filter(|_| self.picked_solid()) {
            Some((st, which)) => match self.on_work_plane_of(a, st, which) {
                Ok(a) => a,
                Err(e) => return (true, Some(e)),
            },
            None => a,
        };
        (true, self.array_make(a))
    }

    /// Array `a`, laid out in the millimetres of view `which`, laid out in the axes of the view's work plane.
    fn on_work_plane_of(&self, mut a: GroupArray, st: &Staged, which: Which) -> Result<GroupArray, String> {
        let host = self.views.work_plane();
        let (f, values) = (self.family()?, self.values());
        let frame = f.flexed(&values).map_err(|e| e.to_string())?.frame(&host)?;
        let on = |q: P2| {
            super::sketch::on_plane(st, which, &frame, q)
                .ok_or_else(|| t(msg!("This view sees its work plane edge-on: set another with Work Plane > Set.")).to_string())
        };
        let zero = on(P2(0.0, 0.0))?;
        let read = |[x, y]: &[Expr; 2]| match (x, y) {
            (Expr::Number(x), Expr::Number(y)) => P2(*x, *y),
            _ => P2(0.0, 0.0),
        };
        for v in [&mut a.to, &mut a.to2].into_iter().flatten() {
            *v = pair(on(read(v))? - zero);
        }
        if let Some(c) = &mut a.centre {
            *c = pair(on(read(c))?);
        }
        // Seen from behind, the plane turns the other way.
        if (on(P2(1.0, 0.0))? - zero).cross(on(P2(0.0, 1.0))? - zero) < 0.0 {
            a.angle = a.angle.as_ref().map(|x| scaled(x, -1.0));
        }
        a.host = Some(host);
        Ok(a)
    }

    /// Array `a` made of the selection: with Group and Associate, kept as an array of its group (the selection grouped when
    /// it isn't one); else plain copies.
    fn array_make(&mut self, mut a: GroupArray) -> Option<String> {
        if !self.arraying.group && !self.picked_solid() {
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
        self.select_group(g);
        None
    }

    /// The Number of the array of the group selected, as typed: a number or a formula of the family's parameters.
    pub(crate) fn array_number(&self) -> Option<String> {
        let k = self.array_of(self.picked_group()?)?;
        Some(super::expr_text(&self.arrays[k].count))
    }

    /// The Number of the array of the group selected made `text`: a whole number from 2 (from none, of 3D parts),
    /// or a formula.
    pub(crate) fn set_array_number(&mut self, text: &str) -> Result<(), String> {
        let k = self.picked_group().and_then(|g| self.array_of(g)).ok_or_else(|| t(msg!("Select an arrayed group first.")).to_string())?;
        let e = super::text_expr(text);
        let least = if self.picked_solid() { 0.0 } else { 2.0 };
        if let Expr::Number(x) = e
            && !(x.fract() == 0.0 && (least..=MAX_ITEMS as f64).contains(&x))
        {
            return Err(if least == 0.0 {
                tf(msg!("The number is 0 to {}."), &[&MAX_ITEMS.to_string()])
            } else {
                tf(msg!("The number is 2 to {}, the original among them."), &[&MAX_ITEMS.to_string()])
            });
        }
        self.arrays[k].count = e;
        Ok(())
    }
}

impl FamilyEditor {
    /// Properties of group `g`: its type's name and, while an array repeats it, the array's Number, a whole number or a
    /// formula of the family's parameters (a type's own count). What is wrong with what is typed.
    pub(crate) fn group_properties(&mut self, ui: &mut Ui, g: Guid, format: &Format) -> Option<String> {
        let name = self.groups.iter().find(|x| x.guid == g).map(|x| x.name.clone())?;
        let arrayed = self.array_of(g).is_some();
        let solid = self.picked_solid();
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
            let id = egui::Id::unique(("family-array-number", g));
            let mut text: String = ui.data(|d| d.get_temp(id)).or_else(|| self.array_number()).unwrap_or_default();
            super::document::group(ui, msg!("Array"), |ui| {
                if solid && self.spaced_rows(ui, g, format, &mut said) {
                    self.reach_rows(ui, g, format, &mut said);
                    return;
                }
                let linear = self.array_of(g).is_some_and(|k| self.arrays[k].kind == Kind::Linear);
                let l = ui.label(if solid && linear { t(msg!("Items")) } else { t(msg!("Number")) });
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
                if solid {
                    self.reach_rows(ui, g, format, &mut said);
                } else {
                    self.layout_rows(ui, g, false);
                }
            });
            ui.horizontal(|ui| {
                let tip = msg!("Select All Items: the group, every item of the array lit with it; a click on any item selects them too");
                if ui.button(t(msg!("Select All Items"))).on_hover_text(t(tip)).clicked() {
                    self.select_group(g);
                }
                let tip = msg!("Dissolve Array: the array let go, each item another group of this one's name where it stands");
                if !solid && ui.button(t(msg!("Dissolve Array"))).on_hover_text(t(tip)).clicked() {
                    self.dissolve_array();
                }
            });
        }
        said
    }
}

/// Which way a spacing sets an array's count, as Count By offers it.
#[derive(Clone, Copy, PartialEq)]
enum CountBy {
    Most,
    Least,
}

impl CountBy {
    fn of(s: &Spacing) -> CountBy {
        match s {
            Spacing::Most(_) => CountBy::Most,
            Spacing::Least(_) => CountBy::Least,
        }
    }

    fn at(self, apart: Expr) -> Spacing {
        match self {
            CountBy::Most => Spacing::Most(apart),
            CountBy::Least => Spacing::Least(apart),
        }
    }
}

impl FamilyEditor {
    /// The rows of an array's Layout and Move To; of 3D parts (`solid`) its Method, as the dialog names them.
    fn layout_rows(&mut self, ui: &mut Ui, g: Guid, solid: bool) {
        let fits: &[Fit] =
            if solid { &[Fit::Second, Fit::Last, Fit::LastSpace, Fit::Between] } else { &[Fit::Second, Fit::Last, Fit::LastSpace] };
        let row = if solid { msg!("Method") } else { msg!("Move To") };
        if let Some(kind) = self.array_kind() {
            let l = ui.label(t(msg!("Layout")));
            ui.label(t(kind)).labelled_by(l.id);
            ui.end_row();
        }
        // Move To, keeping the items where they stand, as the project's.
        let fit = self.array_of(g).map(|k| self.arrays[k].fit).unwrap_or_default();
        ui.label(t(row));
        let name = |f: Fit| t(if solid { Method::of(f).label() } else { crate::array::fit_label(f) });
        let mut picked = fit;
        let c = egui::ComboBox::from_id_salt(("family-array-fit", g)).selected_text(name(fit)).show_ui(ui, |ui| {
            for f in fits {
                ui.selectable_value(&mut picked, *f, name(*f));
            }
        });
        c.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t(row)));
        if picked != fit {
            self.set_array_fit(picked);
        }
        ui.end_row();
    }

    /// What sets how many items a linear array of 3D parts has: a number, or a spacing over its reach, with the spacing's row
    /// and how many it makes. Whether a spacing does.
    fn spaced_rows(&mut self, ui: &mut Ui, g: Guid, format: &Format, said: &mut Option<String>) -> bool {
        let Some(k) = self.array_of(g).filter(|k| self.arrays[*k].kind == Kind::Linear) else { return false };
        let now = self.arrays[k].spacing.clone();
        let by = now.as_ref().map(CountBy::of);
        let name = |by: Option<CountBy>| match by {
            None => t(msg!("Number")),
            Some(CountBy::Most) => t(msg!("Max Spacing")),
            Some(CountBy::Least) => t(msg!("Min Spacing")),
        };
        ui.label(t(msg!("Count By")));
        let mut picked = by;
        let c = egui::ComboBox::from_id_salt(("family-array-by", g)).selected_text(name(by)).show_ui(ui, |ui| {
            for x in [None, Some(CountBy::Most), Some(CountBy::Least)] {
                ui.selectable_value(&mut picked, x, name(x));
            }
        });
        c.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t(msg!("Count By"))));
        let tip = msg!(
            "A number you type or a parameter's; or a spacing, center to center, that sets how many the reach takes: the fewest that stay within a maximum, or the most that keep a minimum"
        );
        c.response.on_hover_text(t(tip));
        ui.end_row();
        let items = self.arrays[k].item_motions(&self.values()).map_or(0, |m| m.len());
        if picked != by {
            if let Err(e) = self.count_by(k, picked, items) {
                *said = Some(e);
            }
            return picked.is_some();
        }
        let (Some(by), Some(s)) = (by, now) else {
            // A number typed: the spacing it comes to, where the one typed would be.
            let step = self.arrays[k].layout_from(0, &self.values()).map_or(0.0, |a| a.step().length());
            let l = ui.label(t(msg!("Spacing")));
            let raw = super::number_text((step * 1e3).round() / 1e3);
            let shown = crate::properties::family_shown(
                bimcraft_core::family::Kind::Length,
                &raw,
                format.units,
                format.show_units,
                &format.display,
            );
            ui.label(shown).labelled_by(l.id);
            ui.end_row();
            return false;
        };
        if let Some(e) = self.length_row(ui, ("family-array-spacing", g), msg!("Spacing"), s.length(), format, said) {
            if crate::adaptive_editor::worth(&e, &self.values()).is_some_and(|x| x > 0.0) {
                self.arrays[k].spacing = Some(by.at(e));
            } else {
                *said = Some(t(msg!("The spacing is more than 0.")).to_string());
            }
        }
        let l = ui.label(t(msg!("Items")));
        ui.label(items.to_string()).labelled_by(l.id);
        ui.end_row();
        true
    }

    /// Array `k`'s count set by `by` from now on, its `items` kept: a number, or the spacing they stand at. Its reach becomes
    /// the whole one, to the last item, where it was to the second.
    fn count_by(&mut self, k: usize, by: Option<CountBy>, items: usize) -> Result<(), String> {
        let Some(by) = by else {
            (self.arrays[k].count, self.arrays[k].spacing) = (number(items as f64), None);
            return Ok(());
        };
        if self.arrays[k].fit == Fit::Second {
            self.set_array_fit(Fit::Last);
        }
        let apart = match &self.arrays[k].spacing {
            Some(s) => s.length().clone(),
            None => number(self.arrays[k].layout_from(0, &self.values())?.step().length()),
        };
        self.arrays[k].spacing = Some(by.at(apart));
        Ok(())
    }

    /// The rows of how far an array of 3D parts reaches: along its plane's two axes, a matrix's rows too, a radial one's
    /// angle; each a number or a formula of the family's parameters, so the items follow its width.
    fn reach_rows(&mut self, ui: &mut Ui, g: Guid, format: &Format, said: &mut Option<String>) {
        self.layout_rows(ui, g, true);
        let Some(k) = self.array_of(g) else { return };
        let was = self.arrays[k].clone();
        let mut now = was.clone();
        let rows = [
            (&was.to, &mut now.to, [msg!("Reach Across"), msg!("Reach Up")]),
            (&was.to2, &mut now.to2, [msg!("Rows Across"), msg!("Rows Up")]),
        ];
        for (from, to, labels) in rows {
            let (Some(from), Some(to)) = (from, to) else { continue };
            for i in 0..2 {
                if let Some(e) = self.length_row(ui, ("family-array-reach", g, labels[i]), labels[i], &from[i], format, said) {
                    to[i] = e;
                }
            }
        }
        if let Some(rows) = &was.rows
            && let Some(e) = self.expr_row(ui, ("family-array-rows", g), msg!("Rows"), super::expr_text(rows), said, &super::text_expr)
        {
            now.rows = Some(e);
        }
        if let Some(angle) = &was.angle
            && let Some(e) = self.expr_row(ui, ("family-array-angle", g), msg!("Angle"), super::expr_text(angle), said, &super::text_expr)
        {
            now.angle = Some(e);
        }
        if now != was {
            self.arrays[k] = now;
        }
    }

    /// A row holding length `e`, in the project's units, or a formula: what is typed there, once it can be worked out.
    fn length_row(
        &self,
        ui: &mut Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        label: &'static str,
        e: &Expr,
        format: &Format,
        said: &mut Option<String>,
    ) -> Option<Expr> {
        use bimcraft_core::family::Kind as Holds;
        let shown = crate::properties::family_shown(Holds::Length, &super::expr_text(e), format.units, format.show_units, &format.display);
        self.expr_row(ui, id, label, shown, said, &|text| match crate::properties::family_typed(Holds::Length, text, format.units) {
            Ok(mm) => super::text_expr(&mm),
            Err(_) => super::text_expr(text),
        })
    }

    /// A row holding a number or a formula, `shown` now: what is typed there, read by `read`, taken on Enter or a click away
    /// once it can be worked out; what is wrong with it said otherwise.
    fn expr_row(
        &self,
        ui: &mut Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        label: &'static str,
        shown: String,
        said: &mut Option<String>,
        read: &dyn Fn(&str) -> Expr,
    ) -> Option<Expr> {
        let id = egui::Id::unique(id);
        let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| shown.clone());
        let l = ui.label(t(label));
        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).labelled_by(l.id);
        r.clone().on_hover_text(t(msg!("A length or a number, or a parameter's name or formula")));
        ui.end_row();
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(id, text.clone()));
        }
        if !r.lost_focus() {
            return None;
        }
        ui.data_mut(|d| d.remove::<String>(id));
        if text.trim() == shown.trim() || text.trim().is_empty() {
            return None;
        }
        let e = read(&text);
        if crate::adaptive_editor::worth(&e, &self.values()).is_none() {
            *said = Some(tf(msg!("{} can't be worked out"), &[text.trim()]));
            return None;
        }
        Some(e)
    }

    /// The array of 3D parts selected, over view `which`: a dashed line along its reach from where the parts are drawn, a tick
    /// at each end, a dot at each item, a radial one's centre, and how many there are past the end. `f` is the family drawn.
    pub(super) fn paint_solid_controls(
        &self,
        painter: &egui::Painter,
        screen: &dyn Fn(P2) -> Pos2,
        f: &Family,
        values: &BTreeMap<String, Val>,
        st: &Staged,
        which: Which,
    ) {
        let Some(k) = self.picked_group().filter(|_| self.picked_solid()).and_then(|g| self.array_of(g)) else { return };
        let a = &self.arrays[k];
        // Where the parts are drawn: the middle of what the view sees of them alone.
        let mut alone = f.clone();
        alone.arrays.clear();
        let ends = self.picked_edges(&alone, values, st, which).into_iter().flat_map(|(a, b)| [a, b]);
        let Some((lo, hi)) = ends.fold(None, |r: Option<(P2, P2)>, q| {
            let (lo, hi) = r.unwrap_or((q, q));
            Some((P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))))
        }) else {
            return;
        };
        let Ok(frame) = f.flexed(values).map_err(|e| e.to_string()).and_then(|f| f.frame(&a.host.unwrap_or_default())) else { return };
        let Some(middle) = super::sketch::on_plane(st, which, &frame, (lo + hi) * 0.5) else { return };
        let (Ok(laid), Ok(items)) = (a.layout_from(0, values), a.item_motions(values)) else { return };
        let at = |q: P2| screen(super::sketch::in_view(st, which, &frame, q));
        let ink = crate::style::canvas_pal().accent;
        let thin = Stroke::new(1.0, ink);
        let tick = |o: Pos2, along: egui::Vec2| {
            let side = along.normalized().rot90() * 7.0;
            if side.is_finite() {
                painter.line_segment([o - side, o + side], Stroke::new(1.5, ink));
            }
        };
        // What is clicked for the reach: the first step, or the whole of it.
        let line: Vec<Pos2> = if a.kind == Kind::Radial {
            let steps = 32;
            let turn = |k: usize| Rigid { about: laid.centre, turn: laid.angle * k as f64 / steps as f64, ..Rigid::NONE };
            (0..=steps).map(|k| at(turn(k).map(middle))).collect()
        } else {
            let last = items.iter().filter(|(row, _, _)| *row == 0).map(|(_, _, r)| r.map(middle)).next_back();
            let reach = if a.fit == Fit::Second { last.unwrap_or(middle) } else { middle + laid.to };
            vec![at(middle), at(reach)]
        };
        for w in line.windows(2) {
            painter.extend(egui::Shape::dashed_line(w, thin, 6.0, 4.0));
        }
        for (_, _, r) in items.iter().take(crate::canvas::ARRAY_GHOSTS) {
            painter.circle_filled(at(r.map(middle)), 2.5, ink);
        }
        if a.kind == Kind::Radial {
            let o = at(laid.centre);
            painter.line_segment([o - vec2(6.0, 0.0), o + vec2(6.0, 0.0)], thin);
            painter.line_segment([o - vec2(0.0, 6.0), o + vec2(0.0, 6.0)], thin);
        }
        if let ([first, second, ..], [.., before, last]) = (line.as_slice(), line.as_slice()) {
            tick(*first, *second - *first);
            tick(*last, *last - *before);
            let along = (*last - *before).normalized();
            let past = *last + if along.is_finite() { along * 18.0 } else { vec2(18.0, 0.0) };
            painter.text(past, egui::Align2::CENTER_CENTER, format!("×{}", items.len()), egui::FontId::proportional(13.0), ink);
        }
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
            .filter(|(i, _)| members.contains(&Picked::Symbol(*i)))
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
        // Between the ends, or no longer: the same reach, taken otherwise. A spacing that sets the count goes on setting it,
        // but to the second item, whose reach is the spacing: as many items as it had.
        if self.arrays[k].spacing.is_some() && fit == Fit::Second {
            let items = self.arrays[k].item_motions(&values).map_or(2, |m| m.len());
            (self.arrays[k].count, self.arrays[k].spacing) = (number(items as f64), None);
        }
        if self.arrays[k].fit == Fit::Between || fit == Fit::Between || self.arrays[k].spacing.is_some() {
            self.arrays[k].fit = fit;
            return;
        }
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
        let Some(g) = self.picked_group().filter(|_| !self.picked_solid()) else { return };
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
            self.groups.push(Group { guid: Guid::new(), name: group.name.clone(), symbols, ..Group::default() });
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
        let methods: &[Method] = if ed.picked_solid() { &Method::SOLID } else { &Method::ALL };
        let width = if methods.len() > 4 { 540.0 } else { 470.0 };
        let o = &mut ed.arraying;
        o.units = self.session.model.units;
        let r = crate::popup::Modal::new(egui::Id::unique("family-array-how"), t("Array"))
            .icon(crate::icons::Icon::Array)
            .width(width)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| crate::array::form(ui, o, &MODES, methods));
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok |= ui.add(crate::popup::primary(t("OK"))).clicked();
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
                if crate::finish_button(ui, msg!("Finish Edit Group"), tip).clicked()
                    && let Some(e) = ed.finish_group_edit()
                {
                    self.status = crate::Status { text: e, error: true, folders: Vec::new() };
                }
                let tip = msg!("Cancel: the group and everything else as it was when the edit began");
                if crate::cancel_button(ui, msg!("Cancel Edit Group"), tip).clicked() {
                    ed.cancel_group_edit();
                }
            });
            return;
        }
        // A web is in no group: the truss lays it.
        if ed.is_truss() {
            return;
        }
        ribbon::panel(ui, msg!("Create"), |ui| {
            let tip = msg!("Create Group (GP): the selected symbols, or forms and nested families, made one group");
            if big_button(ui, Icon::CreateGroup, "Create Group", false, tip).clicked()
                && let Err(e) = ed.create_group()
            {
                self.status = crate::Status { text: e, error: true, folders: Vec::new() };
            }
        });
        if ed.picked_group().is_none() {
            return;
        }
        ribbon::panel(ui, msg!("Group"), |ui| {
            let tip = msg!("Edit Group: change what it holds; Finish changes every group of its type");
            if big_button(ui, Icon::EditGroup, msg!("Edit Group"), false, tip).clicked() {
                ed.edit_group();
            }
            // An array of 3D parts goes with its items: said by its name, before it is done.
            let array = ed.picked_solid() && ed.picked_group().is_some_and(|g| ed.array_of(g).is_some());
            let (name, tip) = if array {
                (msg!("Remove Array"), msg!("Remove Array (UG): its copies go, and the part you drew stays where it is drawn"))
            } else {
                (msg!("Ungroup"), msg!("Ungroup (UG): what it holds on its own again, where it is drawn"))
            };
            if big_button(ui, Icon::Ungroup, name, false, tip).clicked() {
                ed.ungroup();
            }
        });
    }
}
