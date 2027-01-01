//! Insert > Import CAD in the Family Editor: the drawing's layers listed (the core's `dxf_layers`), each brought in as
//! profile lines (a profile's outline, which a sweep builds), as symbolic lines (drawn where a sweep is cut square, never
//! built) or left out, and the drawing's units; OK brings them in with `import_cad`, every layer at once, as one step of
//! the draft's history. A layer with lines comes in as symbolic lines unless the user says otherwise, as an import lands on
//! Symbolic Profile Lines; a layer with none, or one the file has off, is left out.

use std::path::PathBuf;
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::model::Model;
use egui::{Align, ComboBox, Context, Id as UiId, Layout};
use serde_json::{Value, json};

use super::{FamilyEditor, FormText};
use crate::lang::{t, tf};
use crate::popup::Modal;

/// What a layer of the drawing becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerAs {
    Profile,
    Symbolic,
    Skip,
}

impl LayerAs {
    fn name(self) -> &'static str {
        match self {
            LayerAs::Profile => bimcraft_i18n::msg!("Profile Lines"),
            LayerAs::Symbolic => bimcraft_i18n::msg!("Symbolic Lines"),
            LayerAs::Skip => bimcraft_i18n::msg!("Don't Import"),
        }
    }
}

/// A layer of the drawing: its name, how many entities it has and how many are lines, and what it becomes.
#[derive(Clone, Debug)]
pub(crate) struct LayerRow {
    pub(crate) name: String,
    entities: u64,
    lines: u64,
    pub(crate) into: LayerAs,
}

/// Import CAD, open on the drawing at `path`.
#[derive(Clone, Debug)]
pub(crate) struct CadDialog {
    pub(crate) path: PathBuf,
    /// The drawing's unit, as its file says (`in`, `mm`, `unitless`).
    unit: String,
    pub(crate) layers: Vec<LayerRow>,
    /// The units it is read in: `auto` (what its file says), or mm, cm, m, in, ft.
    pub(crate) units: String,
    /// A profile family's, whose layers may be its outline.
    profile: bool,
}

const UNITS: [&str; 6] = ["auto", "mm", "cm", "m", "in", "ft"];

impl CadDialog {
    /// The dialog on the drawing at `path`, its layers read by the core's `dxf_layers`; why not, if they can't be.
    pub(crate) fn read(base: &Arc<Model>, path: PathBuf, profile: bool) -> Result<CadDialog, String> {
        let mut s = Session::new();
        s.model = Arc::clone(base);
        let r = s.execute("dxf_layers", &json!({"path": path.to_string_lossy()}))?;
        let layers: Vec<LayerRow> = r["layers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|l| {
                        let lines = l["lines"].as_u64().unwrap_or(0);
                        let shown = l["shown"].as_bool().unwrap_or(true);
                        LayerRow {
                            name: l["name"].as_str().unwrap_or_default().to_string(),
                            entities: l["entities"].as_u64().unwrap_or(0),
                            lines,
                            into: if lines > 0 && shown { LayerAs::Symbolic } else { LayerAs::Skip },
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        if layers.is_empty() {
            return Err(tf("{} has nothing to bring in", &[&path.to_string_lossy()]));
        }
        Ok(CadDialog { path, unit: r["unit"].as_str().unwrap_or_default().to_string(), layers, units: "auto".into(), profile })
    }

    /// The layers that become `into`, by name.
    fn of(&self, into: LayerAs) -> Vec<String> {
        self.layers.iter().filter(|l| l.into == into).map(|l| l.name.clone()).collect()
    }
}

impl FamilyEditor {
    /// Import CAD, while it is open: OK brings the layers in; how many lines came in, or why not, for the status bar.
    pub(crate) fn cad_dialog(&mut self, ctx: &Context, base: &Arc<Model>) -> Option<Result<u64, String>> {
        let mut d = self.cad_dialog.take()?;
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::unique("family-import-cad"), t("Import CAD")).icon(crate::icons::Icon::ImportCad).width(460.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                let name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(egui::RichText::new(name).strong());
                ui.add_space(4.0);
                ui.label(t("Layers:"));
                egui::Grid::new("family-import-cad-layers").num_columns(3).striped(true).show(ui, |ui| {
                    ui.label(egui::RichText::new(t("Layer")).small());
                    ui.label(egui::RichText::new(t("Lines")).small());
                    ui.label(egui::RichText::new(t("Import As")).small());
                    ui.end_row();
                    let choices: &[LayerAs] =
                        if d.profile { &[LayerAs::Profile, LayerAs::Symbolic, LayerAs::Skip] } else { &[LayerAs::Symbolic, LayerAs::Skip] };
                    for (i, row) in d.layers.iter_mut().enumerate() {
                        let label = ui.label(&row.name);
                        ui.label(format!("{} / {}", row.lines, row.entities));
                        ComboBox::from_id_salt(("family-import-cad-layer", i))
                            .selected_text(t(row.into.name()))
                            .width(140.0)
                            .show_ui(ui, |ui| {
                                for c in choices {
                                    ui.selectable_value(&mut row.into, *c, t(c.name()));
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = ui.label(t("Import units:"));
                    let shown = |u: &str| if u == "auto" { tf("Auto-Detect ({})", &[&d.unit]) } else { u.to_string() };
                    ComboBox::from_id_salt("family-import-cad-units")
                        .selected_text(shown(&d.units))
                        .show_ui(ui, |ui| {
                            for u in UNITS {
                                ui.selectable_value(&mut d.units, u.to_string(), shown(u));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                });
                ui.label(
                    egui::RichText::new(t(
                        "Placed origin to origin. Profile lines are the outline a sweep builds; symbolic lines are drawn where a sweep is cut square and never built.",
                    ))
                    .small(),
                );
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if ok {
            return Some(self.import_dxf_layers(base, &d));
        }
        if !(cancel || r.should_close()) {
            self.cad_dialog = Some(d);
        }
        None
    }

    /// The dialog's layers brought in by `import_cad` on a private session holding the draft's family: those made profile
    /// lines into its outline, those made symbolic into its symbols, in one go; the draft takes the outline and the symbols
    /// back. How many lines came in, or why not, the draft as it was.
    fn import_dxf_layers(&mut self, base: &Arc<Model>, d: &CadDialog) -> Result<u64, String> {
        let (profile, symbolic) = (d.of(LayerAs::Profile), d.of(LayerAs::Symbolic));
        if profile.is_empty() && symbolic.is_empty() {
            return Err(t("Import CAD: every layer is left out; choose what one becomes").to_string());
        }
        let p = self.command(base)?;
        let mut s = Session::new();
        s.model = Arc::clone(base);
        s.execute("family", &p)?;
        let name = self.name.trim().to_string();
        let path = d.path.to_string_lossy().into_owned();
        let mut brought = 0;
        for (kind, layers) in [("profile", profile), ("symbolic", symbolic)] {
            if layers.is_empty() {
                continue;
            }
            let mut q = json!({"family": name, "path": path, "as": kind, "layers": layers});
            if d.units != "auto"
                && let Value::Object(o) = &mut q
            {
                o.insert("units".into(), json!(d.units));
            }
            brought += s.execute("import_cad", &q)?["lines"].as_u64().unwrap_or(0);
        }
        let back = s.model.families.get(&name).ok_or_else(|| tf("the family {} is gone", &[&name]))?;
        let fresh = FamilyEditor::of(&name, back);
        if d.profile {
            match (fresh.forms.first().cloned(), self.forms.first_mut()) {
                (Some(outline), Some(was)) => *was = FormText { tag: was.tag, ..outline },
                (Some(outline), None) => self.forms.push(outline),
                (None, _) => {}
            }
        }
        self.symbols = fresh.symbols;
        Ok(brought)
    }
}
