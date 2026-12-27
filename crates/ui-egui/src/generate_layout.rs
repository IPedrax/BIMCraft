//! Generate Layout in the window (R-8): the contextual panel Revit opens for components selected (the kind of solution, the
//! run type, Previous and Next through the solutions, Settings: the perimeter's inset and the mains' height, Finish and
//! Cancel), and the solution shown drawn over the plan before it is built. The solutions are the core's
//! (`routing::tools::layouts`, the `generate_layout` command); Finish runs it with `apply`.

use std::sync::Arc;

use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::routing::Carrier;
use bimcraft_core::routing::tools;
use bimcraft_core::view3d::P3;
use bimcraft_i18n::msg;
use egui::{ComboBox, Painter, Rect, Stroke, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::style::canvas_pal;
use crate::{BimApp, Status, big_button};

/// The kinds of solution, by the command's word and the button's label.
const KINDS: [(&str, &str); 4] =
    [("network", "Network"), ("perimeter", "Perimeter"), ("intersections", "Intersections"), ("avoid", "Avoid")];

/// Solutions, each its polylines.
type Solutions = Vec<Vec<Vec<P3>>>;

/// What a click on the panel asks.
enum Act {
    Kind(&'static str),
    Type(String),
    System(String),
    Index(usize),
    Settings(bool),
    Finish,
    Cancel,
}

/// What the panel keeps while it is open: which components, of which carrier and type, the kind of solution and the one
/// shown, the settings as typed, and the solutions last found (for which parameters).
pub(crate) struct LayoutTab {
    pub(crate) ids: Vec<Id>,
    pub(crate) carrier: Carrier,
    pub(crate) type_name: String,
    /// The system the runs belong to, which also picks the connectors carrying what it carries; empty, none.
    pub(crate) system: String,
    pub(crate) solution: &'static str,
    pub(crate) index: usize,
    pub(crate) inset: String,
    pub(crate) height: String,
    pub(crate) settings: bool,
    found: Option<(usize, String, Result<Solutions, String>)>,
}

impl LayoutTab {
    /// For components `ids` of `m`: the carrier of their first connector that has one, and the type the core starts with
    /// for what it carries (`routing::tools::type_for`).
    pub(crate) fn new(m: &Model, ids: Vec<Id>) -> Option<LayoutTab> {
        let (carrier, domain) = ids.iter().find_map(|id| match m.elements.get(*id) {
            Some(Element::Component(c)) => {
                m.component_connectors(c).iter().find_map(|(v, ..)| v.kind.carrier().map(|k| (k, v.domain.map(|d| d.word()))))
            }
            _ => None,
        })?;
        let type_name = tools::type_for(m, carrier, domain)?;
        let system =
            domain.and_then(|d| m.systems(carrier).iter().find(|(_, s)| s.classification == d).map(|(n, _)| n.clone())).unwrap_or_default();
        Some(LayoutTab {
            ids,
            carrier,
            type_name,
            system,
            solution: "network",
            index: 0,
            inset: String::new(),
            height: String::new(),
            settings: false,
            found: None,
        })
    }

    /// The command's parameters for what the panel holds; a setting typed wrong is said.
    pub(crate) fn params(&self) -> Result<Value, String> {
        let mut p = json!({"ids": self.ids, "carrier": self.carrier.category(), "type": self.type_name, "solution": self.solution});
        if !self.system.is_empty() {
            p["system"] = json!(self.system);
        }
        for (key, text) in [("inset_mm", &self.inset), ("height", &self.height)] {
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            match text.parse::<f64>() {
                Ok(v) if v.is_finite() => p[key] = json!(v),
                _ => return Err(tf("Generate Layout: {} is not a number", &[text])),
            }
        }
        Ok(p)
    }

    /// The solutions for what the panel holds on `m`, found once for each model and set of parameters.
    fn solutions(&mut self, m: &Arc<Model>) -> Result<&Solutions, String> {
        let p = self.params()?;
        let key = (Arc::as_ptr(m) as usize, p.to_string());
        if self.found.as_ref().is_none_or(|(at, q, _)| (*at, q) != (key.0, &key.1)) {
            self.found = Some((key.0, key.1, tools::layouts(m, &p)));
        }
        match &self.found {
            Some((_, _, Ok(s))) => Ok(s),
            Some((_, _, Err(e))) => Err(e.clone()),
            None => Err(String::new()),
        }
    }

    /// How many solutions there are now.
    pub(crate) fn count(&mut self, m: &Arc<Model>) -> usize {
        self.solutions(m).map_or(0, |s| s.len())
    }

    /// The polylines of the solution shown.
    pub(crate) fn shown(&mut self, m: &Arc<Model>) -> Vec<Vec<P3>> {
        let i = self.index;
        self.solutions(m).ok().and_then(|s| s.get(i).cloned()).unwrap_or_default()
    }
}

impl BimApp {
    /// The components selected that have a connector of a carrier (fittings left out): what Generate Layout joins.
    pub(crate) fn selected_layout_ids(&self) -> Vec<Id> {
        let m = &self.session.model;
        self.selection
            .iter()
            .copied()
            .filter(|id| match m.elements.get(*id) {
                Some(Element::Component(c)) if c.fitting.is_none() => {
                    m.component_connectors(c).iter().any(|(v, ..)| v.kind.carrier().is_some())
                }
                _ => false,
            })
            .collect()
    }

    /// Generate Layout's button, for the components selected.
    pub(crate) fn generate_layout_button(&mut self, ui: &mut Ui, ids: &[Id]) {
        let tip = msg!("Generate Layout: ways to join the selected components' connectors with runs, to look through and build one");
        if big_button(ui, Icon::Connector, "Generate Layout", self.routing.layout.is_some(), tip).clicked() {
            self.routing.layout = LayoutTab::new(&self.session.model, ids.to_vec());
            if self.routing.layout.is_none() {
                self.status = Status {
                    text: t("Generate Layout: the selected components have no pipe, duct, cable tray or conduit connector").into(),
                    error: true,
                    folders: Vec::new(),
                };
            }
        }
    }

    /// The Generate Layout panel while it is open: the kind of solution, the type, Previous and Next, Settings, Finish and
    /// Cancel. It takes the Routing panel's place, and is kept whole while the tab makes room: it is a mode, as Revit's tab is.
    pub(crate) fn generate_layout_panel(&mut self, ui: &mut Ui) {
        let Some(mut tab) = self.routing.layout.take() else { return };
        let m = Arc::clone(&self.session.model);
        // What a click asks, done once after the panel: the ribbon may lay a panel out more than once a frame.
        let mut act: Option<Act> = None;
        crate::ribbon::kept(ui, msg!("Generate Layout"), |ui| {
            // The kind of solution, one under another.
            ui.vertical(|ui| {
                for (word, label) in KINDS {
                    if ui
                        .selectable_label(tab.solution == word, t(label))
                        .on_hover_text(t(msg!("The kind of solution to look through")))
                        .clicked()
                    {
                        act = Some(Act::Kind(word));
                    }
                }
            });
            ui.vertical(|ui| {
                let names: Vec<String> =
                    m.types.runs.get(tab.carrier.category()).map(|ts| ts.keys().cloned().collect()).unwrap_or_default();
                ComboBox::from_id_salt("layout-type").selected_text(tab.type_name.clone()).width(140.0).show_ui(ui, |ui| {
                    for n in names {
                        let on = n == tab.type_name;
                        if ui.selectable_label(on, n.as_str()).clicked() {
                            act = Some(Act::Type(n));
                        }
                    }
                });
                let systems: Vec<String> = m.systems(tab.carrier).keys().cloned().collect();
                let shown = if tab.system.is_empty() { t("No system").to_string() } else { tab.system.clone() };
                ComboBox::from_id_salt("layout-system").selected_text(shown).width(140.0).show_ui(ui, |ui| {
                    for n in systems {
                        if ui.selectable_label(n == tab.system, n.as_str()).clicked() {
                            act = Some(Act::System(n));
                        }
                    }
                });
                let n = tab.count(&m);
                let said = match tab.solutions(&m) {
                    Ok(_) if n > 0 => tf("Solution {} of {}", &[&(tab.index.min(n - 1) + 1).to_string(), &n.to_string()]),
                    Ok(_) => t("No solution").to_string(),
                    Err(e) => e,
                };
                ui.label(said);
                ui.horizontal(|ui| {
                    if ui.button(t("Previous")).on_hover_text(t(msg!("The previous solution"))).clicked() && n > 0 {
                        act = Some(Act::Index((tab.index + n - 1) % n));
                    }
                    if ui.button(t("Next")).on_hover_text(t(msg!("The next solution"))).clicked() && n > 0 {
                        act = Some(Act::Index((tab.index + 1) % n));
                    }
                });
            });
            ui.vertical(|ui| {
                if big_button(ui, Icon::TypeProperties, "Settings", tab.settings, msg!("The perimeter's inset and the mains' height"))
                    .clicked()
                {
                    act = Some(Act::Settings(!tab.settings));
                }
                if tab.settings {
                    ui.horizontal(|ui| {
                        ui.label(t("Inset"));
                        ui.add(TextEdit::singleline(&mut tab.inset).desired_width(56.0).hint_text("300"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(t("Height"));
                        ui.add(TextEdit::singleline(&mut tab.height).desired_width(56.0).hint_text("mm"));
                    });
                }
            });
            if big_button(ui, Icon::Check, "Finish", false, msg!("Finish: build the solution shown as runs, with their fittings")).clicked()
            {
                act = Some(Act::Finish);
            }
            if big_button(ui, Icon::Close, "Cancel", false, msg!("Cancel: close Generate Layout, building nothing")).clicked() {
                act = Some(Act::Cancel);
            }
        });
        let close = match act {
            None => false,
            Some(Act::Kind(word)) => {
                tab.solution = word;
                tab.index = 0;
                false
            }
            Some(Act::Type(n)) => {
                tab.type_name = n;
                false
            }
            Some(Act::System(n)) => {
                // The system's type, as the core starts a tool with for what it carries.
                let domain = m.systems(tab.carrier).get(&n).map(|s| s.classification.clone());
                if let Some(t) = tools::type_for(&m, tab.carrier, domain.as_deref()) {
                    tab.type_name = t;
                }
                tab.system = n;
                tab.index = 0;
                false
            }
            Some(Act::Index(i)) => {
                tab.index = i;
                false
            }
            Some(Act::Settings(on)) => {
                tab.settings = on;
                false
            }
            Some(Act::Finish) => match tab.params() {
                Ok(mut p) => {
                    p["index"] = json!(tab.index);
                    p["apply"] = json!(true);
                    self.run("generate_layout", p).is_some()
                }
                Err(e) => {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                    false
                }
            },
            Some(Act::Cancel) => true,
        };
        if !close {
            self.routing.layout = Some(tab);
        }
    }

    /// The solution shown, drawn over the plan.
    pub(crate) fn layout_overlay(&mut self, p: &Painter, rect: Rect, px: &dyn Fn(bimcraft_core::geom::P2) -> (f32, f32)) {
        let m = Arc::clone(&self.session.model);
        let Some(tab) = self.routing.layout.as_mut() else { return };
        let ink = canvas_pal();
        for (k, line) in tab.shown(&m).iter().enumerate() {
            let width = if k == 0 { 3.0 } else { 2.0 };
            for w in line.windows(2) {
                let (ax, ay) = px(bimcraft_core::geom::P2(w[0][0], w[0][1]));
                let (bx, by) = px(bimcraft_core::geom::P2(w[1][0], w[1][1]));
                p.line_segment([rect.min + vec2(ax, ay), rect.min + vec2(bx, by)], Stroke::new(width, ink.accent));
            }
        }
    }
}
