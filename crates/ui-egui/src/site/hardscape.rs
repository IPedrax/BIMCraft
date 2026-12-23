//! Hardscape and Curb in the window ([the site](../../../../docs/areas/site.md#hardscape)): Site > Hardscape (By
//! Centerline and By Area on a toposolid, By Sketch drawn free), its Options Bar (Width, Offset), and Site > Curb, which
//! draws curbs as a beam is drawn and adds them to, or takes them off, the edges clicked. Each runs a command.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_i18n::msg;
use egui::{Button, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, ribbon};

/// What a new hardscape takes from the Options Bar, as typed.
#[derive(Default)]
pub(crate) struct HardscapeOptions {
    pub(crate) width: String,
    pub(crate) offset: String,
}

impl BimApp {
    /// The toposolid a hardscape on the ground lies on: the one selected, or the project's only one.
    fn hardscape_ground(&self, selected: Option<Id>) -> Option<Id> {
        let m = &self.session.model;
        let mut grounds = m.elements.iter().filter(|(_, e)| matches!(e, Element::Toposolid(t) if t.host.is_none())).map(|(id, _)| *id);
        selected.or_else(|| grounds.next().filter(|_| grounds.next().is_none()))
    }

    /// The Surface panel's Hardscape: paving by its centreline or as an area on a toposolid, or sketched free.
    pub(crate) fn hardscape_button(&mut self, ui: &mut Ui, ground: Option<Id>) {
        let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::HardscapeCentreline(_) | Of::HardscapeArea(_) | Of::Hardscape(_)));
        let tip = msg!(
            "Hardscape: paving such as a path, a drive or a patio. On a toposolid it follows the ground, drawn as a centerline with a width or as an area; By Sketch draws it anywhere, as a floor is drawn"
        );
        let r = crate::stacked_button(ui, Icon::Hardscape, "Hardscape", on, tip);
        let ground = self.hardscape_ground(ground);
        let level = self.site_level();
        ribbon::choices(ui, &r, false, |ui| {
            let why = t("Select the toposolid it lies on first");
            if ui.add_enabled(ground.is_some(), Button::new(t("By Centerline (on Toposolid)"))).on_disabled_hover_text(why).clicked()
                && let Some(id) = ground
            {
                self.start_site_sketch(Of::HardscapeCentreline(id));
            }
            if ui.add_enabled(ground.is_some(), Button::new(t("By Area (on Toposolid)"))).on_disabled_hover_text(why).clicked()
                && let Some(id) = ground
            {
                self.start_site_sketch(Of::HardscapeArea(id));
            }
            let why = t("Open a plan or the 3D view first");
            if ui.add_enabled(level.is_some(), Button::new(t("By Sketch"))).on_disabled_hover_text(why).clicked()
                && let Some(level) = level
            {
                self.start_site_sketch(Of::Hardscape(level));
            }
        });
    }

    /// A length typed on the Options Bar, or its default when blank; None, with the status saying so, when it is none.
    fn typed_length(&mut self, what: &str, text: &str, blank: f64) -> Option<f64> {
        if text.trim().is_empty() {
            return Some(blank);
        }
        let units = self.session.model.units;
        let v = units.parse(text.trim());
        if v.is_none() {
            self.status = Status { text: tf("{}: `{}` is not a length", &[t(what), text.trim()]), error: true, folders: Vec::new() };
        }
        v
    }

    /// What Finish gives `hardscape` for a centreline sketched over toposolid `ground`. None when a field is no length.
    pub(crate) fn hardscape_line_params(&mut self, ground: Id, line: Vec<P2>) -> Option<Value> {
        let (width, offset) = (self.site.hardscape.width.clone(), self.site.hardscape.offset.clone());
        let width = self.typed_length("Width", &width, 1500.0)?;
        let offset = self.typed_length("Offset", &offset, 0.0)?;
        Some(self.hardscape_typed(json!({"host": ground, "centreline": line, "width": width, "offset": offset})))
    }

    /// What Finish gives `hardscape` for an outline sketched as `lines`: over toposolid `ground`, or free on `level`.
    pub(crate) fn hardscape_area_params(&mut self, ground: Option<Id>, level: Option<Id>, lines: Value) -> Option<Value> {
        let offset = self.site.hardscape.offset.clone();
        let offset = self.typed_length("Offset", &offset, 0.0)?;
        let mut p = json!({"sketch": lines, "offset": offset});
        if let Some(ground) = ground {
            p["host"] = json!(ground);
        } else if let Some(level) = level {
            p["level"] = json!(level);
        }
        Some(self.hardscape_typed(p))
    }

    /// `p` with the hardscape type Properties shows for a new one.
    fn hardscape_typed(&self, mut p: Value) -> Value {
        if let Some(ty) = self.types.get("hardscape").filter(|ty| self.session.model.type_names("hardscape").contains(&ty.as_str())) {
            p["type"] = json!(ty);
        }
        p
    }

    /// The Options Bar while a hardscape is sketched.
    pub(crate) fn hardscape_options(&mut self, ui: &mut Ui) {
        let Some(of) = self.sketch.as_ref().map(|s| s.of) else { return };
        if !matches!(of, Of::HardscapeCentreline(_) | Of::HardscapeArea(_) | Of::Hardscape(_)) {
            return;
        }
        let units = self.session.model.units;
        let o = &mut self.site.hardscape;
        if matches!(of, Of::HardscapeCentreline(_)) {
            let l = ui.label(t("Width:"));
            ui.add(TextEdit::singleline(&mut o.width).desired_width(64.0).hint_text(units.length(1500.0))).labelled_by(l.id);
        }
        let (label, tip) = if matches!(of, Of::Hardscape(_)) {
            (msg!("Offset from Level:"), msg!("How far its top is over the level"))
        } else {
            (msg!("Offset from Ground:"), msg!("How far its top is over the ground: 0 lies flush with it"))
        };
        let l = ui.label(t(label));
        ui.add(TextEdit::singleline(&mut o.offset).desired_width(56.0).hint_text(units.length(0.0)))
            .labelled_by(l.id)
            .on_hover_text(t(tip));
        if matches!(of, Of::HardscapeCentreline(_)) {
            ui.label(
                RichText::new(t("Draw the middle line of the path. An end drawn past the ground's edge stops at the edge."))
                    .color(pal().muted),
            );
        }
    }

    /// The Site tab's Curb: curbs drawn as a beam is drawn; its Options Bar adds them to edges and takes them off.
    pub(crate) fn curb_button(&mut self, ui: &mut Ui) {
        let on = matches!(self.tool, Tool::Run("curb", _) | Tool::CurbEdges(_));
        let tip = msg!(
            "Curb: an edging of its own type and shape. Draw it as a line, or use Add to Edges on the Options Bar and click the edges of a hardscape, a floor or a toposolid"
        );
        if crate::stacked_button(ui, Icon::Curb, "Curb", on, tip).clicked() {
            self.set_tool(Tool::Run("curb", None));
        }
    }

    /// The Options Bar of the Curb tool: how curbs are placed, then what that way asks.
    pub(crate) fn curb_options(&mut self, ui: &mut Ui) {
        let mode = match self.tool {
            Tool::CurbEdges(false) => 1,
            Tool::CurbEdges(true) => 2,
            _ => 0,
        };
        let ways = [
            (msg!("Draw"), msg!("Draw a curb as a line, click by click"), Tool::Run("curb", None)),
            (
                msg!("Add to Edges"),
                msg!("Click an edge of a hardscape, a floor or a toposolid to stand a curb along it"),
                Tool::CurbEdges(false),
            ),
            (msg!("Remove from Edges"), msg!("Click an edge to take the curb along it away"), Tool::CurbEdges(true)),
        ];
        for (i, (name, tip, tool)) in ways.into_iter().enumerate() {
            if ui.selectable_label(mode == i, t(name)).on_hover_text(t(tip)).clicked() && mode != i {
                self.set_tool(tool);
            }
        }
        ui.separator();
        match mode {
            0 => self.run_options(ui, "curb"),
            1 => {
                ui.label(
                    RichText::new(t("Click each edge that gets a curb. The curb's type is the one in Properties. Esc ends."))
                        .color(pal().muted),
                );
            }
            _ => {
                ui.label(RichText::new(t("Click each edge whose curb goes away. Esc ends.")).color(pal().muted));
            }
        }
    }

    /// The edges of a hardscape, a floor or a toposolid a click at plan point `q` takes, within `reach`: one, or all of a curve.
    pub(crate) fn curb_edges_at(&self, q: P2, reach: f64, remove: bool) -> Option<bimcraft_core::site::curb::Picked> {
        bimcraft_core::site::curb::edges_at(&self.session.model, q, reach, remove)
    }

    /// Add to Edges and Remove from Edges: a click at plan point `q`, `reach` near enough to an edge.
    pub(crate) fn curb_edge_click(&mut self, q: Option<P2>, reach: f64, remove: bool) {
        let Some(picked) = q.and_then(|q| self.curb_edges_at(q, reach, remove)) else {
            let text = t("Click an edge of a hardscape, a floor or a toposolid").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        let mut p = json!({"host": picked.host, "edges": picked.edges});
        if remove {
            p["remove"] = json!(true);
        } else if let Some(ty) = self.types.get("curb").filter(|ty| self.session.model.type_names("curb").contains(&ty.as_str())) {
            p["type"] = json!(ty);
        }
        // The tool stays on for the next edge.
        let tool = self.tool.clone();
        if self.run("curb", p).is_some() {
            let text = if remove {
                t("Curb removed. Click another edge, or press Esc.")
            } else {
                t("Curb added. Click another edge, or press Esc.")
            };
            self.status = Status { text: text.to_string(), error: false, folders: Vec::new() };
        }
        self.tool = tool;
        self.selection.clear();
    }
}
