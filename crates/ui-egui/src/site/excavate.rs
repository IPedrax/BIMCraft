//! Site > Excavate in the window: the elements that dig picked one by one, in a plan or the 3D view, then a box that asks
//! what to do (dig, or dig and fill), whether the earth over what digs goes or stays (a pit, or a buried foundation), and
//! how the sides are made (straight down, or sloped), in plain words ([the site](../../../../docs/areas/site.md#excavate)).
//! It runs `excavate`.

use bimcraft_core::model::{Element, Id};
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Id as UiId, Label, Layout, RichText, TextEdit, Ui};
use serde_json::json;

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, big_button};

/// The Excavate box: the ground, what digs it, and what was chosen.
pub(crate) struct ExcavateBox {
    ground: Id,
    by: Vec<Id>,
    /// Dig and fill: earth brought in under what stands over the ground too.
    fill: bool,
    /// The earth over what digs stays, as over a buried foundation; else it goes, from its underside up to the air.
    pub(crate) covered: bool,
    /// Sloped sides, which reshape the ground, and their steepness as typed, percent.
    sloped: bool,
    slope: String,
    pub(crate) error: Option<String>,
}

impl BimApp {
    /// The Excavate button: on with one toposolid of its own selected. Alone, it asks for what digs; with elements that
    /// can dig selected too, it goes to the box.
    pub(crate) fn excavate_button(&mut self, ui: &mut Ui, small: bool) {
        let (dig, cutters, _) = self.excavation_selected();
        let on = matches!(self.tool, Tool::Excavate(..)) || self.site.excavate.is_some();
        let tip = msg!(
            "Excavate: dig the selected toposolid out for a floor, a roof, a wall, a footing, a component or another toposolid. You pick what digs, then choose to dig only or dig and fill, whether the earth over it stays, and straight or sloped sides"
        );
        let r = ui
            .add_enabled_ui(dig.is_some(), |ui| {
                if small {
                    crate::stacked_button(ui, Icon::Excavate, "Excavate", on, tip)
                } else {
                    big_button(ui, Icon::Excavate, "Excavate", on, tip)
                }
            })
            .inner;
        if r.on_disabled_hover_text(t("Select one toposolid first")).clicked()
            && let Some(id) = dig
        {
            if cutters.is_empty() {
                self.set_tool(Tool::Excavate(id, Vec::new()));
                self.selection = vec![id];
            } else {
                self.open_excavate(id, cutters);
            }
        }
    }

    /// Excavate's click on element `id`: picked, or taken out when it was. What cannot dig says why.
    pub(crate) fn excavate_pick(&mut self, id: Id) {
        let Tool::Excavate(ground, picked) = &self.tool else { return };
        let (ground, mut picked) = (*ground, picked.clone());
        let m = &self.session.model;
        if let Some(why) = bimcraft_core::site::excavate::refusal(m, ground, m.guid(ground), id) {
            if id != ground {
                self.status = Status { text: tf("That cannot dig the ground: {}", &[&why]), error: true, folders: Vec::new() };
            }
            return;
        }
        match picked.iter().position(|x| *x == id) {
            Some(i) => {
                picked.remove(i);
            }
            None => picked.push(id),
        }
        // What is picked shows selected, with the ground.
        self.selection = std::iter::once(ground).chain(picked.iter().copied()).collect();
        self.tool = Tool::Excavate(ground, picked);
    }

    /// Finish Picking: on to the box, with what was picked.
    pub(crate) fn excavate_picked(&mut self) {
        let Tool::Excavate(ground, picked) = &self.tool else { return };
        if picked.is_empty() {
            let text = t("Click at least one element that digs into the ground first.").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let (ground, picked) = (*ground, picked.clone());
        self.tool = Tool::Modify;
        self.open_excavate(ground, picked);
    }

    fn open_excavate(&mut self, ground: Id, by: Vec<Id>) {
        let slope = self.site.excavate_slope.clone();
        // Foundations are buried: the earth over a footing stays unless asked otherwise.
        let m = &self.session.model;
        let covered =
            !by.is_empty() && by.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Footing(_) | Element::StripFooting(_))));
        self.site.excavate = Some(ExcavateBox { ground, by, fill: false, covered, sloped: false, slope, error: None });
    }

    /// The Options Bar while Excavate picks: the step, how many are picked, and Finish Picking.
    pub(crate) fn excavate_options(&mut self, ui: &mut Ui) {
        let Tool::Excavate(_, picked) = &self.tool else { return };
        let count = picked.len();
        ui.label(
            RichText::new(t("Step 1 of 2: click the elements that dig into the ground (floors, roofs, walls, footings, components, other toposolids). Click one again to take it out."))
                .color(pal().muted),
        );
        ui.separator();
        ui.label(tf("Picked: {}", &[&count.to_string()]));
        let done = ui
            .add_enabled(count > 0, Button::new(t("Finish Picking")))
            .on_hover_text(t("Go on to step 2: choose how to dig. Enter does the same."));
        if done.clicked() {
            self.excavate_picked();
        }
    }

    /// The Excavate box.
    pub(crate) fn excavate_window(&mut self, ctx: &Context) {
        let Some(b) = self.site.excavate.as_mut() else { return };
        let names: Vec<String> = {
            let m = &self.session.model;
            b.by.iter()
                .filter_map(|id| m.elements.get(*id).map(|e| (id, e)))
                .map(|(id, e)| match e {
                    Element::Toposolid(x) => format!("{} ({id})", x.name),
                    other => format!("{} {id}", crate::classification::category_label(other.category())),
                })
                .collect()
        };
        let (mut ok, mut close) = (false, false);
        let wrapped = |ui: &mut Ui, text: &str| {
            ui.add(Label::new(RichText::new(text).color(pal().muted)).wrap());
        };
        let r = Modal::new(UiId::unique("site-excavate"), t("Excavate")).icon(crate::icons::Icon::Excavate).width(560.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.add(Label::new(tf("Step 2 of 2. The ground will be dug for: {}.", &[&names.join(", ")])).wrap());
                ui.add_space(8.0);
                ui.label(RichText::new(t("1. What to do")).strong());
                ui.radio_value(&mut b.fill, false, t("Dig only"));
                wrapped(ui, t("Take the ground away where an element sits in it."));
                ui.radio_value(&mut b.fill, true, t("Dig and fill"));
                wrapped(ui, t("Dig as above, and also bring in earth under an element where it stands above the ground."));
                ui.add_space(8.0);
                ui.label(RichText::new(t("2. Over what digs")).strong());
                ui.add_enabled_ui(!b.sloped, |ui| {
                    ui.radio_value(&mut b.covered, false, t("Open to the air"));
                    wrapped(ui, t("The ground goes from the element's underside up to the open air, as a pit is dug for a basement."));
                    ui.radio_value(&mut b.covered, true, t("Keep the ground over it"));
                    wrapped(ui, t("Only the element's own solid is cut out and the earth over it stays, as over a buried foundation or a strip footing."));
                });
                ui.add_space(8.0);
                ui.label(RichText::new(t("3. The sides of the hole")).strong());
                ui.radio_value(&mut b.sloped, false, t("Straight down"));
                wrapped(
                    ui,
                    t("The sides are straight walls, as in Revit. The ground itself is not changed: its points and contours stay, and Remove Excavation puts it back."),
                );
                ui.radio_value(&mut b.sloped, true, t("Sloped"));
                wrapped(
                    ui,
                    t("The sides slope from the element's edge out to the natural ground, as earth is dug on a real site. A straight cut often cannot stand."),
                );
                if b.sloped {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        let l = ui.label(t("Steepness (%):"));
                        if ui.add(TextEdit::singleline(&mut b.slope).desired_width(60.0)).labelled_by(l.id).changed() {
                            b.error = None;
                        }
                        // What the number typed means, said in lengths and degrees.
                        let typed = number(b.slope.trim().trim_end_matches('%').trim()).filter(|v| *v >= 1.0 && *v <= 1000.0);
                        let means = match typed {
                            Some(pct) => {
                                let along = 100.0 / pct;
                                let along = if (along - along.round()).abs() < 0.005 { format!("{along:.0}") } else { format!("{along:.2}") };
                                tf("1 up for every {} along ({}°)", &[&along, &format!("{:.0}", (pct / 100.0).atan().to_degrees())])
                            }
                            None => t("100 is 1 up for 1 along (45°); a smaller number is a gentler slope").to_string(),
                        };
                        ui.label(RichText::new(means).color(pal().muted));
                    });
                    ui.add_space(6.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.add(
                            Label::new(t(
                                "Careful: a sloped cut is not a cut-out. It changes the ground itself: it moves the ground's points and adds new points and lines, until the slope meets the natural ground. Remove Excavation cannot take it back; use Undo. To keep the old ground and read the cut and fill volumes, use Graded Region first and excavate the new ground.",
                            ))
                            .wrap(),
                        );
                    });
                }
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.add(Label::new(RichText::new(e).color(pal().error)).wrap());
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.button(t("Dig")).clicked();
                });
            });
        });
        if ok {
            let Some(b) = self.site.excavate.as_mut() else { return };
            let (ground, sloped, fill, covered) = (b.ground, b.sloped, b.fill, b.covered);
            let mut p = json!({"id": ground, "by": b.by, "fill": fill});
            if sloped {
                let typed = b.slope.trim().trim_end_matches('%').trim().to_string();
                let Some(pct) = number(&typed) else {
                    b.error = Some(t("Steepness: type how steep the sides are, in percent.").to_string());
                    return;
                };
                p["slope"] = json!(pct);
                self.site.excavate_slope = typed;
            } else if !covered {
                p["open"] = json!(true);
            }
            match self.run("excavate", p) {
                Some(made) => {
                    self.site.excavate = None;
                    self.selection = vec![ground];
                    self.tool = Tool::Modify;
                    let text = if sloped {
                        tf(
                            "The ground was reshaped: {} points added, {} moved. Undo takes it back.",
                            &[&made["points"].as_u64().unwrap_or(0).to_string(), &made["moved"].as_u64().unwrap_or(0).to_string()],
                        )
                    } else if fill {
                        tf(
                            "Excavated: {} m³ taken out, {} m³ brought in.",
                            &[
                                &made["excavation_m3"].as_f64().unwrap_or(0.0).to_string(),
                                &made["fill_m3"].as_f64().unwrap_or(0.0).to_string(),
                            ],
                        )
                    } else {
                        tf("Excavated: {} m³ taken out.", &[&made["excavation_m3"].as_f64().unwrap_or(0.0).to_string()])
                    };
                    self.status = Status { text, error: false, folders: Vec::new() };
                }
                None => {
                    let e = std::mem::take(&mut self.status).text;
                    if let Some(b) = self.site.excavate.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.excavate = None;
        }
    }
}
