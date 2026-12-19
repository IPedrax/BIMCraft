//! Paths in the window: Site > Path (By Centreline, By Area), its Options Bar (Width, Offset, Cross Slope, Crown, Curb
//! Left, Curb Right) and the Curb box, and Add Curb and Remove Curbs on a paved area
//! ([the site](../../../../docs/areas/site.md#paths-and-curbs)). Each runs a command.

use bimcraft_core::geom::P2;
use bimcraft_core::model::Id;
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Grid, Id as UiId, Layout, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, ribbon};

/// The profiles a curb may have, as `path` names them and as the box shows them.
const PROFILES: [(&str, &str); 3] = [("square", msg!("Square")), ("splayed", msg!("Splayed")), ("half_battered", msg!("Half Battered"))];

/// What a new path takes from the Options Bar, as typed, and the curb the Curb box holds.
pub(crate) struct PathOptions {
    pub(crate) width: String,
    pub(crate) offset: String,
    pub(crate) cross_slope: String,
    pub(crate) crown: bool,
    pub(crate) curb_left: bool,
    pub(crate) curb_right: bool,
    /// The curb's profile, height, width and reveal.
    pub(crate) profile: &'static str,
    pub(crate) height: String,
    pub(crate) curb_width: String,
    pub(crate) reveal: String,
    /// Whether the Curb box is open, and what it refused.
    pub(crate) curb_box: bool,
    pub(crate) error: Option<String>,
}

impl Default for PathOptions {
    fn default() -> PathOptions {
        PathOptions {
            width: String::new(),
            offset: String::new(),
            cross_slope: "2".into(),
            crown: false,
            curb_left: false,
            curb_right: false,
            profile: "square",
            height: String::new(),
            curb_width: String::new(),
            reveal: String::new(),
            curb_box: false,
            error: None,
        }
    }
}

impl BimApp {
    /// The Surface panel's Path: a path by its centreline or as an area on the toposolid selected, and on a path or a
    /// paved area selected, curbs along its outline and off again.
    pub(crate) fn path_button(&mut self, ui: &mut Ui, ground: Option<Id>, selected: Option<(Id, bool)>) {
        let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::PathCentreline(_) | Of::PathArea(_))) || self.site.path.curb_box;
        let tip = msg!(
            "Path: a paved strip on the selected toposolid, drawn as a centreline with a width or as an area, which follows the ground; and curbs along a paved area's outline"
        );
        let r = crate::stacked_button(ui, Icon::Ramp, "Path", on, tip);
        let area = selected.filter(|(_, sub)| *sub).map(|(id, _)| id);
        ribbon::choices(ui, &r, false, |ui| {
            let why = t("Select one toposolid first");
            if ui.add_enabled(ground.is_some(), Button::new(t("By Centreline"))).on_disabled_hover_text(why).clicked()
                && let Some(id) = ground
            {
                self.start_sketch(Of::PathCentreline(id), Vec::new());
            }
            if ui.add_enabled(ground.is_some(), Button::new(t("By Area"))).on_disabled_hover_text(why).clicked()
                && let Some(id) = ground
            {
                self.start_sketch(Of::PathArea(id), Vec::new());
            }
            ui.separator();
            let why = t("Select one sub-division first: a path or a paved area");
            let add = ui.add_enabled(area.is_some(), Button::new(t("Add Curb All Round"))).on_disabled_hover_text(why);
            if add.on_hover_text(t("A kerb all round the selected paved area's outline, as the Curb box sets it")).clicked()
                && let Some(id) = area
                && let Some(mut p) = self.curb_params()
            {
                p["id"] = json!(id);
                self.run("curb", p);
                self.selection = vec![id];
            }
            if ui.add_enabled(area.is_some(), Button::new(t("Remove Curbs"))).on_disabled_hover_text(why).clicked()
                && let Some(id) = area
            {
                self.run("curb", json!({"id": id, "remove": true}));
                self.selection = vec![id];
            }
            if ui.button(t("Curb…")).on_hover_text(t("The curb's profile, height, width and reveal")).clicked() {
                self.site.path.curb_box = true;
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

    /// The curb the Curb box holds, as `path` and `curb` take one. None, with the status saying so, when a field is no
    /// length.
    fn curb_params(&mut self) -> Option<Value> {
        let o = &self.site.path;
        let (profile, height, width, reveal) = (o.profile, o.height.clone(), o.curb_width.clone(), o.reveal.clone());
        Some(json!({
            "profile": profile,
            "height": self.typed_length("Height", &height, 300.0)?,
            "width": self.typed_length("Width", &width, 150.0)?,
            "reveal": self.typed_length("Reveal", &reveal, 150.0)?,
        }))
    }

    /// What Finish gives `path` for a centreline sketched over toposolid `ground`. None when a field is no number.
    pub(crate) fn path_params(&mut self, ground: Id, line: Vec<P2>) -> Option<Value> {
        let (width, offset) = (self.site.path.width.clone(), self.site.path.offset.clone());
        let width = self.typed_length("Width", &width, 3000.0)?;
        let offset = self.typed_length("Offset", &offset, 0.0)?;
        let slope = self.site.path.cross_slope.trim().trim_end_matches('%').trim().to_string();
        let cross = if slope.is_empty() { Some(0.0) } else { number(&slope) };
        let Some(cross) = cross else {
            self.status = Status { text: tf("Cross Slope: `{}` is not a number", &[&slope]), error: true, folders: Vec::new() };
            return None;
        };
        let mut p = json!({"host": ground, "centreline": line, "width": width, "offset": offset, "cross_slope": cross, "crown": self.site.path.crown});
        let (left, right) = (self.site.path.curb_left, self.site.path.curb_right);
        if left || right {
            let curb = self.curb_params()?;
            p["curbs"] = json!({"left": if left { curb.clone() } else { Value::Null }, "right": if right { curb } else { Value::Null }});
        }
        if let Some(ty) = self.types.get("toposolid") {
            p["type"] = json!(ty);
        }
        Some(p)
    }

    /// What Finish gives `path` for an area sketched over toposolid `ground`.
    pub(crate) fn path_area_params(&self, ground: Id, lines: Value) -> Value {
        let mut p = json!({"host": ground, "sketch": lines});
        if let Some(v) = self.session.model.units.parse(self.site.path.offset.trim()) {
            p["offset"] = json!(v);
        }
        if let Some(ty) = self.types.get("toposolid") {
            p["type"] = json!(ty);
        }
        p
    }

    /// The Options Bar while a path is sketched.
    pub(crate) fn path_options(&mut self, ui: &mut Ui) {
        let Some(of) = self.sketch.as_ref().map(|s| s.of) else { return };
        if !matches!(of, Of::PathCentreline(_) | Of::PathArea(_)) {
            return;
        }
        let units = self.session.model.units;
        let o = &mut self.site.path;
        if matches!(of, Of::PathCentreline(_)) {
            let l = ui.label(t("Width:"));
            ui.add(TextEdit::singleline(&mut o.width).desired_width(64.0).hint_text(units.length(3000.0))).labelled_by(l.id);
        }
        let l = ui.label(t("Offset:"));
        ui.add(TextEdit::singleline(&mut o.offset).desired_width(56.0).hint_text(units.length(0.0)))
            .labelled_by(l.id)
            .on_hover_text(t("How far its top stands over the ground; negative digs it in"));
        if matches!(of, Of::PathCentreline(_)) {
            let l = ui.label(t("Cross Slope %:"));
            ui.add(TextEdit::singleline(&mut o.cross_slope).desired_width(44.0))
                .labelled_by(l.id)
                .on_hover_text(t("How its top falls across: to the right of the way it is drawn when over 0, to the left when under"));
            ui.checkbox(&mut o.crown, t("Crown")).on_hover_text(t("Fall both ways from the centreline"));
            ui.separator();
            ui.checkbox(&mut o.curb_left, t("Curb Left"));
            ui.checkbox(&mut o.curb_right, t("Curb Right"));
            if ui.button(t("Curb…")).on_hover_text(t("The curb's profile, height, width and reveal")).clicked() {
                o.curb_box = true;
            }
        }
    }

    fn curb_window(&mut self, ctx: &Context) {
        if !self.site.path.curb_box {
            return;
        }
        let units = self.session.model.units;
        let o = &mut self.site.path;
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::new("site-path-curb"), t("Curb")).width(340.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-path-curb-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label(t("Profile"));
                    let shown = PROFILES.iter().find(|(k, _)| *k == o.profile).map_or("", |(_, n)| *n);
                    ComboBox::from_id_salt("site-path-curb-profile").selected_text(t(shown)).show_ui(ui, |ui| {
                        for (k, n) in PROFILES {
                            ui.selectable_value(&mut o.profile, k, t(n));
                        }
                    });
                    ui.end_row();
                    for (label, field, blank, tip) in [
                        (msg!("Height"), &mut o.height, 300.0, msg!("How deep the kerb is, from its top to its foot")),
                        (msg!("Width"), &mut o.curb_width, 150.0, msg!("How wide it is, out from the path's edge")),
                        (msg!("Reveal"), &mut o.reveal, 150.0, msg!("How far its top stands over the path's top")),
                    ] {
                        let l = ui.label(t(label));
                        ui.add_sized([110.0, 20.0], TextEdit::singleline(field).hint_text(units.length(blank)))
                            .labelled_by(l.id)
                            .on_hover_text(t(tip));
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t("A dropped kerb rises at the slope the project's building code allows a ramp.")).color(pal().muted),
                );
                if let Some(e) = &o.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add(Button::new(t("OK"))).clicked();
                });
            });
        });
        if ok {
            // Kept for the next path and the next Add Curb: said here when a field is no length.
            match self.curb_params() {
                Some(_) => {
                    self.site.path.curb_box = false;
                    self.site.path.error = None;
                }
                None => self.site.path.error = Some(std::mem::take(&mut self.status).text),
            }
        } else if close || r.should_close() {
            self.site.path.curb_box = false;
            self.site.path.error = None;
        }
    }

    pub(crate) fn path_windows(&mut self, ctx: &Context) {
        self.curb_window(ctx);
    }
}
