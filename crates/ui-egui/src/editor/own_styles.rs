//! A family's own line styles, line patterns, fill patterns and filled region types, edited in its document as Revit's family
//! document edits its own (Manage > Additional Settings): the project's Line Styles and Fill Patterns dialogs, opened from
//! the Family Editor's Manage tab on what the family carries (`family/styles.rs`). They open on its own, with a copy of the
//! project's it is drawn in and of the patterns those name (`styles::keep_used`); OK and Apply put the draft in the family,
//! one step of its document's history, and never change the project. A style, a region type or a pattern renamed is renamed
//! in the symbols drawn in it; one deleted that the project hasn't either leaves them in the default.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::family::Family;
use bimcraft_core::fills::{FillPattern, FilledRegionType};
use bimcraft_core::lines::{LinePattern, LineStyle};
use bimcraft_core::model::Model;

use super::tabs::DocId;
use super::{FamilyEditor, Manage, OwnStyles};
use crate::fillpatterns::FillPatternsDialog;
use crate::linestyles::LineStylesDialog;
use crate::{BimApp, Status};

/// The Line Styles dialog's draft as a family holds it.
pub(crate) struct LineDraft {
    pub(crate) patterns: BTreeMap<String, LinePattern>,
    pub(crate) styles: BTreeMap<String, LineStyle>,
    /// Each style it opened on that is still there: the name it had, the one it has.
    pub(crate) renamed: Vec<(String, String)>,
}

/// The Fill Patterns dialog's draft as a family holds it.
pub(crate) struct FillDraft {
    pub(crate) patterns: BTreeMap<String, FillPattern>,
    pub(crate) types: BTreeMap<String, FilledRegionType>,
    pub(crate) renamed_patterns: Vec<(String, String)>,
    pub(crate) renamed_types: Vec<(String, String)>,
}

/// What a symbol names that the dialogs edit.
#[derive(Clone, Copy)]
enum Named {
    LineStyle,
    RegionType,
    FillPattern,
}

/// The family region the Type Properties dialog assigns its chosen type to.
#[derive(Clone, Copy)]
pub(crate) enum RegionSubject {
    Sketch,
    Symbol(bimcraft_core::ids::Guid),
}

impl RegionSubject {
    fn current(self, ed: &FamilyEditor) -> Option<&str> {
        match self {
            Self::Sketch => Some(&ed.sketch.as_ref()?.region_type),
            Self::Symbol(g) => Some(&ed.symbols.iter().find(|y| y.ident.1 == g)?.fill_type),
        }
    }

    fn set(self, ed: &mut FamilyEditor, name: String) {
        match self {
            Self::Sketch => {
                if let Some(s) = &mut ed.sketch {
                    s.region_type = name;
                }
            }
            Self::Symbol(g) => {
                if let Some(y) = ed.symbols.iter_mut().find(|y| y.ident.1 == g) {
                    y.fill_type = name;
                    y.pattern.clear();
                }
            }
        }
    }
}

impl FamilyEditor {
    /// What its Line Styles and Fill Patterns dialogs open on: its own, with a copy of each of the project's its symbols are
    /// drawn in and of the patterns those and its own name.
    pub(crate) fn carried_styles(&self, project: &Model) -> OwnStyles {
        let mut f = Family {
            symbols: self.symbols.iter().filter_map(|y| y.symbol().ok()).collect(),
            line_styles: self.styles.line_styles.clone(),
            line_patterns: self.styles.line_patterns.clone(),
            fill_patterns: self.styles.fill_patterns.clone(),
            region_types: self.styles.region_types.clone(),
            ..Family::default()
        };
        bimcraft_core::family::styles::keep_used(&mut f, project);
        OwnStyles::of(&f)
    }

    fn region_dialog_styles(&self, project: &Model) -> OwnStyles {
        let mut styles = self.carried_styles(project);
        for (n, p) in &project.fill_patterns {
            styles.fill_patterns.entry(n.clone()).or_insert_with(|| p.clone());
        }
        for (n, r) in &project.region_types {
            styles.region_types.entry(n.clone()).or_insert_with(|| r.clone());
        }
        styles
    }

    /// Its symbols that name a `what` follow `renamed` (the name each had, the one it has); one that names a `what` neither
    /// `kept` (the family's now) nor `project` has is drawn in the default.
    fn restyle(&mut self, what: Named, renamed: &[(String, String)], kept: &dyn Fn(&str) -> bool, project: &dyn Fn(&str) -> bool) {
        for y in &mut self.symbols {
            let field = match what {
                Named::LineStyle => &mut y.style,
                Named::RegionType => &mut y.fill_type,
                Named::FillPattern => &mut y.pattern,
            };
            if field.trim().is_empty() {
                continue;
            }
            if let Some((_, to)) = renamed.iter().find(|(was, _)| was == field) {
                field.clone_from(to);
            } else if !kept(field) && !project(field) {
                field.clear();
            }
        }
    }
}

/// `next` if it is sound as a family's (`Family::check_styles`).
fn checked(next: OwnStyles) -> Result<OwnStyles, String> {
    let probe = Family {
        line_styles: next.line_styles.clone(),
        line_patterns: next.line_patterns.clone(),
        fill_patterns: next.fill_patterns.clone(),
        region_types: next.region_types.clone(),
        ..Family::default()
    };
    probe.check_styles()?;
    Ok(next)
}

impl BimApp {
    /// The same type selector and Type Properties entry point for a region being sketched or selected.
    pub(super) fn region_type_head(&mut self, ui: &mut egui::Ui, ed: &mut FamilyEditor, subject: RegionSubject) {
        let Some(current) = subject.current(ed) else { return };
        let project = &self.session.model;
        let current = if current.is_empty() { bimcraft_core::fills::SOLID_BLACK } else { current };
        let mut selected = current.to_string();
        let kind = |n: &str| ed.styles.region_types.get(n).or_else(|| project.region_types.get(n)).is_some_and(|r| r.masking);
        let masking = kind(current);
        let names = ed
            .styles
            .region_types
            .keys()
            .chain(project.region_types.keys())
            .filter(|n| kind(n) == masking)
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let (icon, label) = if masking {
            (crate::icons::Icon::MaskingRegion, "Masking Region")
        } else {
            (crate::icons::Icon::FilledRegion, "Filled Region")
        };
        if let Some(name) = super::text_types::type_selector(ui, icon, crate::lang::t(label), current, &names) {
            selected.clone_from(&name);
            subject.set(ed, name);
        }
        let mut edit = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                edit = ui.add_enabled(!names.is_empty(), egui::Button::new(crate::lang::t("Edit Type"))).clicked();
            });
        });
        if edit && let Some(doc) = self.active_doc() {
            self.fill_patterns_dialog =
                Some(FillPatternsDialog::edit_family_region(doc, &ed.region_dialog_styles(project), &selected, subject));
        }
    }

    /// Manage's Line Styles, Line Patterns or Fill Patterns from family document `doc`, `ed`: the dialog on what it carries.
    pub(super) fn family_styles_dialog(&mut self, ed: &FamilyEditor, doc: DocId, m: Manage) {
        let carried = ed.carried_styles(&self.session.model);
        match m {
            Manage::FillPatterns => {
                self.fill_patterns_dialog = Some(FillPatternsDialog::for_family(doc, &carried.fill_patterns, &carried.region_types));
            }
            _ => {
                let on_patterns = matches!(m, Manage::LinePatterns);
                self.line_styles_dialog =
                    Some(LineStylesDialog::for_family(doc, &carried.line_patterns, &carried.line_styles, on_patterns));
            }
        }
    }

    /// OK and Apply of the Line Styles dialog on family document `doc`'s own: the draft put in the family, or refused saying
    /// why in the dialog. Whether it was done.
    pub(crate) fn apply_family_line_styles(&mut self, d: &mut LineStylesDialog, doc: DocId, apply: bool) -> bool {
        let project = Arc::clone(&self.session.model);
        let Some(ed) = self.family_of_mut(doc) else { return true };
        let carried = ed.carried_styles(&project);
        let done = d.check(&carried.line_patterns, &carried.line_styles).and_then(|()| {
            let draft = d.drafted();
            let next = OwnStyles { line_patterns: draft.patterns, line_styles: draft.styles, ..carried.clone() };
            checked(next).map(|next| (next, draft.renamed))
        });
        let reopened = match done {
            Ok((next, renamed)) => {
                if next != carried {
                    let kept: Vec<String> = next.line_styles.keys().cloned().collect();
                    ed.styles = next;
                    ed.restyle(Named::LineStyle, &renamed, &|n| kept.iter().any(|k| k == n), &|n| project.line_styles.contains_key(n));
                }
                let now = ed.carried_styles(&project);
                Ok(LineStylesDialog::for_family(doc, &now.line_patterns, &now.line_styles, d.tab == 1))
            }
            Err(e) => Err(e),
        };
        match reopened {
            Ok(fresh) => {
                self.status = Status::default();
                if apply {
                    *d = fresh;
                }
                true
            }
            Err(e) => {
                d.error = Some(e.clone());
                self.status = Status { text: e, error: true, folders: Vec::new() };
                false
            }
        }
    }

    /// OK and Apply of the Fill Patterns dialog on family document `doc`'s own, as [`Self::apply_family_line_styles`].
    pub(crate) fn apply_family_fill_patterns(&mut self, d: &mut FillPatternsDialog, doc: DocId, apply: bool) -> bool {
        let project = Arc::clone(&self.session.model);
        let Some(ed) = self.family_of_mut(doc) else { return true };
        let subject = d.family_region;
        let carried = ed.carried_styles(&project);
        let held = if subject.is_some() { ed.region_dialog_styles(&project) } else { carried.clone() };
        let selected = d.selected_region_type().map(str::to_string);
        let done = d.check(&held.fill_patterns, &held.region_types).and_then(|()| {
            let mut draft = d.drafted_for_family();
            if subject.is_some() {
                draft.patterns.retain(|n, p| carried.fill_patterns.contains_key(n) || project.fill_patterns.get(n) != Some(p));
                draft.types.retain(|n, r| carried.region_types.contains_key(n) || project.region_types.get(n) != Some(r));
            }
            let next = OwnStyles { fill_patterns: draft.patterns, region_types: draft.types, ..carried.clone() };
            checked(next).map(|next| (next, draft.renamed_patterns, draft.renamed_types))
        });
        let reopened = match done {
            Ok((next, patterns, types)) => {
                if next != carried || subject.is_some() {
                    let (own_patterns, own_types): (Vec<String>, Vec<String>) =
                        (next.fill_patterns.keys().cloned().collect(), next.region_types.keys().cloned().collect());
                    ed.styles = next;
                    ed.restyle(Named::FillPattern, &patterns, &|n| own_patterns.iter().any(|k| k == n), &|n| {
                        project.fill_patterns.contains_key(n)
                    });
                    ed.restyle(Named::RegionType, &types, &|n| own_types.iter().any(|k| k == n), &|n| project.region_types.contains_key(n));
                    if let Some(s) = &mut ed.sketch
                        && let Some((_, name)) = types.iter().find(|(old, _)| old == &s.region_type)
                    {
                        s.region_type.clone_from(name);
                    }
                }
                let mut fresh = if let (Some(subject), Some(name)) = (subject, selected) {
                    subject.set(ed, name.clone());
                    FillPatternsDialog::edit_family_region(doc, &ed.region_dialog_styles(&project), &name, subject)
                } else {
                    let now = ed.carried_styles(&project);
                    FillPatternsDialog::for_family(doc, &now.fill_patterns, &now.region_types)
                };
                fresh.tab = d.tab;
                Ok(fresh)
            }
            Err(e) => Err(e),
        };
        match reopened {
            Ok(fresh) => {
                self.status = Status::default();
                if apply {
                    *d = fresh;
                }
                true
            }
            Err(e) => {
                d.error = Some(e.clone());
                self.status = Status { text: e, error: true, folders: Vec::new() };
                false
            }
        }
    }
}
