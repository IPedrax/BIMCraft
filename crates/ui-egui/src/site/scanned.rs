//! Site > Import Toposurface > From Point Cloud: the box that makes a toposurface of a placed scan's ground (`toposurface_from_cloud`,
//! [the site](../../../../docs/areas/site.md#ground-from-a-point-cloud)).

use bimcraft_core::model::{Element, Id};
use bimcraft_core::site::scanned::{class_counts, class_name};
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit};
use serde_json::json;

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Status};

/// The box: which scan, which of its points, and how they are thinned.
pub(crate) struct CloudGroundBox {
    cloud: Id,
    /// Its classes, how many points of each the project holds, and whether they are read; none in a scan nobody classified.
    classes: Vec<(u8, usize, bool)>,
    spacing: String,
    median: bool,
    error: Option<String>,
}

impl BimApp {
    /// The point clouds placed, by their scans' names.
    fn clouds_placed(&self) -> Vec<(Id, String)> {
        let m = &self.session.model;
        m.elements.iter().filter_map(|(id, e)| if let Element::PointCloud(pc) = e { Some((*id, pc.cloud.clone())) } else { None }).collect()
    }

    /// Opens the box on the point cloud selected, or the first placed.
    pub(crate) fn open_cloud_ground(&mut self) {
        let placed = self.clouds_placed();
        let chosen = placed.iter().find(|(id, _)| self.selection.contains(id)).or(placed.first());
        let Some((id, _)) = chosen else {
            let text = t("No point cloud is placed: bring one in with Insert > Point Cloud first.").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        let spacing = self.session.model.units.length(1000.0);
        self.site.cloud_ground = Some(CloudGroundBox { cloud: *id, classes: Vec::new(), spacing, median: false, error: None });
        self.read_classes();
    }

    /// The chosen scan's classes, ground alone picked where it has any.
    fn read_classes(&mut self) {
        let m = &self.session.model;
        let Some(b) = self.site.cloud_ground.as_mut() else { return };
        let Some(Element::PointCloud(pc)) = m.elements.get(b.cloud) else { return };
        let counts = m.clouds.get(&pc.cloud).map(class_counts).unwrap_or_default();
        b.classes = counts.into_iter().map(|(k, n)| (k, n, k == bimcraft_core::cloud::GROUND)).collect();
        b.error = None;
    }

    pub(crate) fn cloud_ground_window(&mut self, ctx: &Context) {
        let placed = self.clouds_placed();
        let unit = self.session.model.units.name();
        let Some(b) = self.site.cloud_ground.as_mut() else { return };
        let was = b.cloud;
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-cloud-ground"), t("Toposurface from Point Cloud")).icon(crate::icons::Icon::GroundFromCloud).width(460.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-cloud-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Point cloud"));
                    let shown = placed.iter().find(|(id, _)| *id == b.cloud).map_or(String::new(), |(id, n)| format!("{n} ({id})"));
                    let c = ComboBox::from_id_salt("site-cloud-which").width(260.0).selected_text(shown).show_ui(ui, |ui| {
                        for (id, n) in &placed {
                            ui.selectable_value(&mut b.cloud, *id, format!("{n} ({id})"));
                        }
                    });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("One point every"));
                    ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut b.spacing).hint_text(unit))
                        .labelled_by(l.id)
                        .on_hover_text(t("The side of the square one point is kept in: smaller follows the ground closer and makes a heavier surface"));
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(t("Points to read"));
                if b.classes.is_empty() {
                    ui.label(
                        RichText::new(t("This scan has no classification, so every point is read: the lowest in each square is near the ground where the square is wider than what stands on it."))
                            .color(pal().muted),
                    );
                } else {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                            for (class, n, on) in &mut b.classes {
                                ui.horizontal(|ui| {
                                    ui.checkbox(on, format!("{class}  {}", t(class_name(*class))));
                                    ui.label(RichText::new(tf("{} points", &[&n.to_string()])).color(pal().muted));
                                });
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                ui.label(t("In each square"));
                ui.radio_value(&mut b.median, false, t("The lowest point")).on_hover_text(t("Under what a scan sees over the ground"));
                ui.radio_value(&mut b.median, true, t("The middle point by height"))
                    .on_hover_text(t("Not pulled down by a stray low point: for points classified as ground"));
                if let Some(e) = &b.error {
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
        let moved = b.cloud != was;
        if moved {
            self.read_classes();
        }
        if ok {
            self.make_cloud_ground();
        } else if close || r.should_close() {
            self.site.cloud_ground = None;
        }
    }

    /// Runs `toposurface_from_cloud` for the box. A refusal stays in the box; what it made is selected.
    fn make_cloud_ground(&mut self) {
        let units = self.session.model.units;
        let Some(b) = self.site.cloud_ground.as_mut() else { return };
        let Some(spacing) = units.parse(&b.spacing) else {
            b.error = Some(tf("One point every: `{}` is not a length", &[b.spacing.trim()]));
            return;
        };
        let classes: Vec<u8> = b.classes.iter().filter(|(.., on)| *on).map(|(k, ..)| *k).collect();
        if classes.is_empty() && !b.classes.is_empty() {
            b.error = Some(t("Tick the points to read.").to_string());
            return;
        }
        let p = json!({
            "cloud": b.cloud,
            "classes": if b.classes.is_empty() { json!(null) } else { json!(classes) },
            "spacing": spacing,
            "method": if b.median { "median" } else { "lowest" },
        });
        match self.run("toposurface_from_cloud", p) {
            Some(v) => {
                self.site.cloud_ground = None;
                self.selection = v["id"].as_u64().into_iter().collect();
                let n = |k: &str| v[k].as_u64().unwrap_or(0).to_string();
                let text = tf(
                    msg!("A toposurface of {} points from the {} read; Create Toposolid makes ground to edit from it"),
                    &[&n("points"), &n("read")],
                );
                self.status = Status { text, error: false, folders: Vec::new() };
            }
            None => {
                let e = std::mem::take(&mut self.status).text;
                if let Some(b) = self.site.cloud_ground.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }
}
