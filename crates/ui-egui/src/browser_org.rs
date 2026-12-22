//! Browser Organization, from the Project Browser's right-click menu: how the browser organizes its views, sheets and
//! schedules, by parameters as Revit's schemes do or by hand in folders as Archicad's View Map does. What it shows is the
//! core's [`bimcraft_core::browser`]; OK runs its commands as one undo step.

use bimcraft_core::browser::{self as org, Field, GroupBy, MAX_CHARS, MAX_LEVELS, Mode, Scheme, Tree};
use bimcraft_core::ids::Guid;
use bimcraft_i18n::msg;
use egui::{Align, Context, Layout, RichText};
use serde_json::{Value, json};

use crate::BimApp;
use crate::browser::Ren;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// A scheme as the dialog has it: what it was called (none, made here), its name now, its grouping, and whether it is deleted.
#[derive(Clone, Debug)]
struct Draft {
    was: Option<String>,
    name: String,
    scheme: Scheme,
    gone: bool,
}

/// The dialog's state, until OK or Cancel.
#[derive(Clone, Debug)]
pub(crate) struct OrgDialog {
    /// The mode the project is in, and the one picked.
    from: Mode,
    mode: Mode,
    schemes: Vec<Draft>,
    /// The scheme in force for each tree (in `Tree::ALL`'s order), by its place in `schemes`; none, the default.
    in_force: [Option<usize>; 3],
    error: Option<String>,
}

fn tree_name(tree: Tree) -> &'static str {
    match tree {
        Tree::Views => msg!("Views"),
        Tree::Sheets => msg!("Sheets"),
        Tree::Schedules => "Schedules",
    }
}

fn default_name(tree: Tree) -> &'static str {
    match tree {
        Tree::Sheets => msg!("Default (one list)"),
        _ => msg!("Default (by type)"),
    }
}

impl BimApp {
    /// Opens Browser Organization on the project's organization.
    pub(crate) fn open_browser_org(&mut self) {
        let m = &self.session.model;
        let schemes: Vec<Draft> = m
            .browser_schemes
            .iter()
            .map(|(name, s)| Draft { was: Some(name.clone()), name: name.clone(), scheme: s.clone(), gone: false })
            .collect();
        let in_force = Tree::ALL.map(|tree| m.browser.branch(tree).scheme.as_ref().and_then(|s| schemes.iter().position(|d| d.name == *s)));
        self.browser_org = Some(OrgDialog { from: m.browser.mode, mode: m.browser.mode, schemes, in_force, error: None });
    }

    /// New Folder, at the top of `tree` or in folder `within`: a name no folder beside it has, then edited in its row.
    pub(crate) fn new_browser_folder(&mut self, tree: Tree, within: Option<Guid>) {
        let m = &self.session.model;
        let siblings: Vec<String> = match within.and_then(|g| m.browser.find(g)) {
            Some((t, at)) => m.browser.at(t, &at).map(|f| f.folders.iter().map(|f| f.name.clone()).collect()).unwrap_or_default(),
            None => m.browser.branch(tree).folders.iter().map(|f| f.name.clone()).collect(),
        };
        let base = t("New Folder").to_string();
        let name = (1..=siblings.len() + 1)
            .map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") })
            .find(|n| !siblings.contains(n))
            .unwrap_or(base);
        let mut params = json!({"tree": tree.key(), "name": name});
        if let Some(g) = within {
            params["in"] = json!(g);
        }
        let Some(reply) = self.run("browser_folder", params) else { return };
        let m = &self.session.model;
        let path = reply["folder"].as_str().unwrap_or_default();
        let names: Vec<&str> = path.split('/').collect();
        let made = m.browser.find_path(tree, &names).and_then(|at| m.browser.at(tree, &at)).map(|f| f.guid);
        if let Some(g) = made {
            // The folders above it open, and its name is edited.
            self.browser_reveal = Some(name);
            self.browser_scroll = true;
            self.begin_browser_rename(Some(Ren::Folder(g)));
        }
    }

    pub(crate) fn browser_org_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.browser_org.take() else { return };
        let fields: Vec<String> = {
            let m = &self.session.model;
            // The built-in parameters a sheet has a value of, its number and name aside, and its project parameters.
            let mut f: Vec<String> = (m.sheets().into_iter().filter_map(|id| m.sheet(id)))
                .flat_map(|s| {
                    let built_in = bimcraft_core::model::SHEET_FIELDS.iter();
                    built_in
                        .filter(|(_, k)| !matches!(*k, "number" | "name") && s.field(k).is_some_and(|v| !v.is_empty()))
                        .map(|(n, _)| n.to_string())
                        .chain(s.params.keys().cloned())
                })
                .collect();
            f.sort();
            f.dedup();
            f
        };
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(egui::Id::unique("browser-organization"), t("Browser Organization")).width(520.0).min_height(240.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(t("How the Project Browser organizes views, sheets and schedules."));
                    ui.add_space(6.0);
                    ui.radio_value(&mut d.mode, Mode::Parameters, t("By parameters"));
                    ui.label(RichText::new(t("Each tree grouped by a scheme of its own, as Revit does.")).small().color(pal().muted));
                    ui.radio_value(&mut d.mode, Mode::Folders, t("Manual folders"));
                    ui.label(
                        RichText::new(t("Folders you make, nest and drag views, sheets and schedules into, as Archicad does."))
                            .small()
                            .color(pal().muted),
                    );
                    ui.add_space(6.0);
                    match (d.from, d.mode) {
                        (Mode::Folders, Mode::Parameters) => {
                            ui.label(
                                RichText::new(t(
                                    "Organizing by parameters takes every folder away: the organization is reset to the default.",
                                ))
                                .color(pal().error),
                            );
                        }
                        (Mode::Parameters, Mode::Folders) => {
                            ui.label(t("The groups below become folders, to rename, nest and fill by dragging. New views go at the top."));
                        }
                        _ => {}
                    }
                    if d.mode == Mode::Parameters || d.from == Mode::Parameters {
                        for (k, tree) in Tree::ALL.into_iter().enumerate() {
                            ui.separator();
                            scheme_editor(ui, &mut d, k, tree, &fields);
                        }
                    }
                    if let Some(e) = &d.error {
                        ui.label(RichText::new(e.as_str()).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok |= ui.button(t("OK")).clicked();
                    });
                });
            },
        );
        if ok {
            let commands = d.commands(&self.session.model);
            if commands.is_empty() {
                return;
            }
            let commands: Vec<(&str, Value)> = commands.iter().map(|(c, p)| (*c, p.clone())).collect();
            match self.exec_batch("Browser Organization", &commands) {
                Ok(_) => {
                    // What was picked or edited in the old tree may be gone.
                    self.browser_edit = None;
                    self.browser_fold = None;
                    return;
                }
                Err(e) => d.error = Some(e),
            }
        }
        if !(cancel || r.should_close()) {
            self.browser_org = Some(d);
        }
    }
}

/// Tree `tree`'s scheme in force, and the grouping of the one picked: a field and how many of its first characters for each
/// level, outermost first.
fn scheme_editor(ui: &mut egui::Ui, d: &mut OrgDialog, k: usize, tree: Tree, fields: &[String]) {
    ui.strong(t(tree_name(tree)));
    let label = |d: &OrgDialog, i: Option<usize>| match i.and_then(|i| d.schemes.get(i)) {
        Some(s) => s.name.clone(),
        None => t(default_name(tree)).to_string(),
    };
    ui.horizontal(|ui| {
        ui.label(t("Scheme"));
        let shown = label(d, d.in_force[k]);
        let mut pick = d.in_force[k];
        egui::ComboBox::from_id_salt(("browser-scheme", tree.key())).selected_text(shown).width(220.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut pick, None, t(default_name(tree)));
            for (i, s) in d.schemes.iter().enumerate().filter(|(_, s)| s.scheme.tree == tree && !s.gone) {
                ui.selectable_value(&mut pick, Some(i), s.name.as_str());
            }
        });
        d.in_force[k] = pick;
        if ui.button(t("New")).on_hover_text(t("A scheme of its own, grouped as the one in force is to begin with.")).clicked() {
            let by = match d.in_force[k].and_then(|i| d.schemes.get(i)) {
                Some(s) => s.scheme.by.clone(),
                None => org::default_grouping(tree),
            };
            let base = tf("{} scheme", &[t(tree_name(tree))]);
            let taken = |n: &str| d.schemes.iter().any(|s| s.name == n && !s.gone);
            let name = (1..=d.schemes.len() + 1).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap_or(base);
            d.schemes.push(Draft { was: None, name, scheme: Scheme { tree, by }, gone: false });
            d.in_force[k] = Some(d.schemes.len() - 1);
        }
        let picked = d.in_force[k];
        if ui.add_enabled(picked.is_some(), egui::Button::new(t("Delete"))).clicked()
            && let Some(i) = picked
            && let Some(s) = d.schemes.get_mut(i)
        {
            s.gone = true;
            d.in_force[k] = None;
        }
    });
    let Some(s) = d.in_force[k].and_then(|i| d.schemes.get_mut(i)) else {
        let what = match tree {
            Tree::Sheets => t("Sheets are listed by number."),
            _ => t("Grouped by type, as the browser always has."),
        };
        ui.label(RichText::new(what).small().color(pal().muted));
        return;
    };
    ui.horizontal(|ui| {
        let l = ui.label(t("Name"));
        ui.add(egui::TextEdit::singleline(&mut s.name).char_limit(org::MAX_NAME).desired_width(220.0)).labelled_by(l.id);
    });
    let mut gone = None;
    let options: Vec<Field> =
        tree.fields().iter().cloned().chain(fields.iter().filter(|_| tree == Tree::Sheets).map(|f| Field::Field(f.clone()))).collect();
    for (i, g) in s.scheme.by.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(if i == 0 { t("Group by") } else { t("Then by") });
            egui::ComboBox::from_id_salt(("browser-group", tree.key(), i))
                .selected_text(t(&g.by.label()).to_string())
                .width(180.0)
                .show_ui(ui, |ui| {
                    for f in &options {
                        ui.selectable_value(&mut g.by, f.clone(), t(&f.label()));
                    }
                });
            let l = ui.label(t("First characters"));
            ui.add(egui::DragValue::new(&mut g.chars).range(0..=MAX_CHARS))
                .labelled_by(l.id)
                .on_hover_text(t("0 groups by the whole value."));
            if crate::icon_button(ui, crate::icons::Icon::Close, "Remove the Level").clicked() {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        s.scheme.by.remove(i);
    }
    if s.scheme.by.len() < MAX_LEVELS && ui.button(t("Add a Level")).clicked() {
        let by = options.first().cloned().unwrap_or(Field::Name);
        s.scheme.by.push(GroupBy { by, chars: 0 });
    }
}

impl OrgDialog {
    /// The commands OK runs: the schemes deleted, made and changed, then the mode and the schemes in force, in the order that
    /// turns the grouping picked into folders.
    fn commands(&self, m: &bimcraft_core::model::Model) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        for s in &self.schemes {
            match (&s.was, s.gone) {
                (Some(was), true) => out.push(("browser_scheme", json!({"name": was, "delete": true}))),
                (None, true) => {}
                (None, false) => out.push(("browser_scheme", json!({"name": s.name.trim(), "tree": s.scheme.tree, "by": s.scheme.by}))),
                (Some(was), false) => {
                    let same = m.browser_schemes.get(was) == Some(&s.scheme);
                    if s.name.trim() != was || !same {
                        let mut p = json!({"name": was, "by": s.scheme.by});
                        if s.name.trim() != was {
                            p["rename"] = json!(s.name.trim());
                        }
                        out.push(("browser_scheme", p));
                    }
                }
            }
        }
        let in_force: Vec<(Tree, Option<String>)> = Tree::ALL
            .into_iter()
            .zip(self.in_force)
            .map(|(tree, i)| (tree, i.and_then(|i| self.schemes.get(i)).filter(|s| !s.gone).map(|s| s.name.trim().to_string())))
            .collect();
        let schemes = |after_reset: bool| {
            let mut p = serde_json::Map::new();
            for (tree, name) in &in_force {
                let now = if after_reset { None } else { m.browser.branch(*tree).scheme.clone() };
                if *name != now {
                    p.insert(tree.key().into(), json!(name));
                }
            }
            (!p.is_empty()).then_some(("browser_organization", Value::Object(p)))
        };
        match (self.from, self.mode) {
            (Mode::Parameters, Mode::Parameters) => out.extend(schemes(false)),
            (Mode::Folders, Mode::Parameters) => {
                out.push(("browser_organization", json!({"mode": "parameters"})));
                out.extend(schemes(true));
            }
            (Mode::Parameters, Mode::Folders) => {
                out.extend(schemes(false));
                out.push(("browser_organization", json!({"mode": "folders"})));
            }
            (Mode::Folders, Mode::Folders) => {}
        }
        out
    }
}
