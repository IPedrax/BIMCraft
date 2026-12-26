//! Site > Site Check: what may be built on a property and what is
//! ([the site](../../../../docs/areas/site.md#what-may-be-built-on-a-property)). One box: the property's setbacks, height,
//! coverage and floor area ratio, what each of its edges faces, its plot drawn with what they leave to build on, its figures
//! against its limits, and each issue shown in the plan. It runs `modify` and `site_check`.

use bimcraft_core::geom::{self, P2, Region};
use bimcraft_core::model::{Element, Id, PropertyLine};
use bimcraft_core::site::limits::{BUILDABLE, EdgeRole, buildable};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Button, Color32, ComboBox, Context, Grid, Id as UiId, Layout, Pos2, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
    Vec2,
};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::style::pal;
use crate::{BimApp, Icon, Status};

/// The colours of the edges by what they face: the street, the sides, the rear.
const ROLES: [Color32; 3] = [Color32::from_rgb(214, 90, 60), Color32::from_rgb(70, 130, 200), Color32::from_rgb(140, 100, 190)];
/// The buildable area's colour, as the 3D view's volume has it.
const BUILD: Color32 = Color32::from_rgb(96, 170, 120);

/// A property's limits as typed; blank is none, or the code's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Typed {
    /// Front, side and rear.
    pub(crate) setbacks: [String; 3],
    pub(crate) height: String,
    pub(crate) base: String,
    pub(crate) coverage: String,
    pub(crate) far: String,
    /// What each edge faces, and its own setback.
    pub(crate) edges: Vec<(EdgeRole, String)>,
}

impl Typed {
    fn of(pl: &PropertyLine, units: Units) -> Typed {
        let length = |v: Option<f64>| v.map(|v| units.length(v)).unwrap_or_default();
        let s = pl.setbacks.clone().unwrap_or_default();
        Typed {
            setbacks: [s.front, s.side, s.rear].map(length),
            height: length(pl.max_height),
            base: length(pl.height_base),
            coverage: pl.max_coverage_pct.map(|v| v.to_string()).unwrap_or_default(),
            far: pl.max_far.map(|v| v.to_string()).unwrap_or_default(),
            edges: (0..pl.points.len())
                .map(|i| (pl.edge_roles.get(i).copied().unwrap_or_default(), length(s.per_edge.get(i).copied().flatten())))
                .collect(),
        }
    }

    /// `modify`'s fields for it; `Err` says what is typed that is no length or number.
    fn fields(&self, units: Units) -> Result<Value, String> {
        let length = |what: &str, v: &str| match v.trim() {
            "" => Ok(None),
            typed => units.parse(typed).map(Some).ok_or_else(|| tf("{}: `{}` is not a length", &[t(what), typed])),
        };
        let plain = |what: &str, v: &str| match v.trim() {
            "" => Ok(None),
            typed => number(typed).map(Some).ok_or_else(|| tf("{}: `{}` is not a number", &[t(what), typed])),
        };
        let mut setbacks = json!({});
        for (k, what) in
            [("front", msg!("Front Setback")), ("side", msg!("Side Setback")), ("rear", msg!("Rear Setback"))].iter().enumerate()
        {
            if let Some(v) = self.setbacks.get(k).map_or(Ok(None), |v| length(what.1, v))? {
                setbacks[what.0] = json!(v);
            }
        }
        let own = self.edges.iter().map(|(_, v)| length(msg!("Own Setback"), v)).collect::<Result<Vec<_>, _>>()?;
        if own.iter().any(Option::is_some) {
            setbacks["per_edge"] = json!(own);
        }
        let empty = setbacks.as_object().is_none_or(serde_json::Map::is_empty);
        // Every edge a side is what a property that says nothing has.
        let roles: Vec<EdgeRole> = self.edges.iter().map(|(r, _)| *r).collect();
        let sides = roles.iter().all(|r| *r == EdgeRole::Side);
        Ok(json!({
            "setbacks": if empty { Value::Null } else { setbacks },
            "edge_roles": if sides { json!([]) } else { json!(roles) },
            "max_height": length(msg!("Height Limit"), &self.height)?,
            "height_base": length(msg!("Measured From"), &self.base)?,
            "max_coverage_pct": plain(msg!("Largest Coverage"), &self.coverage)?,
            "max_far": plain(msg!("Largest Floor Area Ratio"), &self.far)?,
        }))
    }
}

/// The Site Check box.
pub(crate) struct LimitsBox {
    pub(crate) property: Id,
    pub(crate) typed: Typed,
    /// What `site_check` last said of the property.
    pub(crate) found: Value,
    pub(crate) error: Option<String>,
    /// The edge under the pointer, in the list or in the picture.
    over: Option<usize>,
}

impl BimApp {
    fn property(&self, id: Id) -> Option<&PropertyLine> {
        match self.session.model.elements.get(id) {
            Some(Element::PropertyLine(pl)) => Some(pl),
            _ => None,
        }
    }

    /// Site > Modify Site > Site Check, on the property line selected or the first.
    pub(crate) fn site_check_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Site Check: a property's setbacks, height limit, coverage and floor area ratio, and what is built outside them");
        if crate::stacked_button(ui, Icon::SiteCheck, "Site Check", self.site.limits.is_some(), tip).clicked() {
            let first = || self.session.model.elements.iter().find(|(_, e)| matches!(e, Element::PropertyLine(_))).map(|(id, _)| *id);
            match self.selection.iter().copied().find(|id| self.property(*id).is_some()).or_else(first) {
                Some(id) => self.open_site_check(id),
                None => {
                    let text = t("Draw a property line first: Site > Property Line.").into();
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
        }
    }

    pub(crate) fn open_site_check(&mut self, id: Id) {
        let Some(pl) = self.property(id) else { return };
        let typed = Typed::of(pl, self.session.model.units);
        self.site.limits = Some(LimitsBox { property: id, typed, found: Value::Null, error: None, over: None });
        self.check_site();
    }

    fn check_site(&mut self) {
        let Some(id) = self.site.limits.as_ref().map(|b| b.property) else { return };
        let done = self.exec("site_check", &json!({"property_line": id}));
        let Some(b) = self.site.limits.as_mut() else { return };
        match done {
            Ok(v) => (b.found, b.error) = (v["properties"][0].clone(), None),
            Err(e) => (b.found, b.error) = (Value::Null, Some(e)),
        }
    }

    /// What is typed given to the property, and checked again. A refusal stays in the box.
    pub(crate) fn apply_limits(&mut self) {
        let units = self.session.model.units;
        let Some(b) = self.site.limits.as_ref() else { return };
        let id = b.property;
        let done = b.typed.fields(units).and_then(|mut p| {
            p["id"] = json!(id);
            self.exec("modify", &p)
        });
        match done {
            Ok(_) => {
                let typed = self.property(id).map(|pl| Typed::of(pl, units));
                if let (Some(b), Some(typed)) = (self.site.limits.as_mut(), typed) {
                    b.typed = typed;
                }
                self.check_site();
            }
            Err(e) => {
                if let Some(b) = self.site.limits.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }

    pub(crate) fn limits_window(&mut self, ctx: &Context) {
        let model = self.session.model.clone();
        let units = model.units;
        let view = self.active_view_id();
        let volume = view.and_then(|v| bimcraft_core::graphics::graphics_of(&model, v)).is_some_and(|g| !g.hides(BUILDABLE));
        let Some(b) = self.site.limits.as_mut() else { return };
        let Some(Element::PropertyLine(pl)) = model.elements.get(b.property) else {
            self.site.limits = None;
            return;
        };
        let all: Vec<(Id, &str)> = model
            .elements
            .iter()
            .filter_map(|(id, e)| if let Element::PropertyLine(pl) = e { Some((*id, pl.name.as_str())) } else { None })
            .collect();
        let (mut apply, mut close, mut other, mut show) = (false, false, None, None);
        let (mut label, mut shown) = (pl.label, volume);
        let changed = b.typed != Typed::of(pl, units);
        let r = Modal::new(UiId::unique("site-check"), t("Site Check")).icon(crate::icons::Icon::SiteCheck).width(860.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Property line:"));
                    ComboBox::from_id_salt("site-check-property")
                        .selected_text(pl.name.as_str())
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in &all {
                                if ui.selectable_label(*id == b.property, *name).clicked() && *id != b.property {
                                    other = Some(*id);
                                }
                            }
                        })
                        .response
                        .labelled_by(l.id);
                    ui.add_space(12.0);
                    ui.checkbox(&mut label, t("Name and area in plans"));
                    ui.add_enabled(view.is_some(), egui::Checkbox::new(&mut shown, t("Buildable area in this view")))
                        .on_hover_text(t("A dashed line in a plan; in 3D a see-through volume up to the height limit"));
                });
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        picture(ui, pl, b, units);
                        legend(ui);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| typed(ui, b, units, pl));
                });
                if let Some(e) = &b.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
                ui.add_space(6.0);
                ui.separator();
                show = found(ui, &b.found, units);
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    apply = ui.add_enabled(changed, Button::new(t("Apply and Check"))).clicked();
                });
            });
        });
        let (id, was) = (b.property, pl.label);
        if let Some(id) = other {
            self.open_site_check(id);
        } else if let Some((at, ids)) = show {
            self.site.limits = None;
            self.show_on_ground(at, ids);
        } else if apply {
            self.apply_limits();
        } else if close || r.should_close() {
            self.site.limits = None;
        } else if label != was {
            self.run("modify", json!({"id": id, "label": label}));
        } else if shown != volume
            && let Some(v) = view
        {
            self.run("graphics", json!({"view": v, "buildable": shown}));
        }
    }

    /// Properties' Site Limits group of the property line selected alone.
    pub(crate) fn property_limits(&mut self, ui: &mut Ui, model: &bimcraft_core::model::Model, ids: &[Id]) {
        let [id] = ids else { return };
        let Some(Element::PropertyLine(pl)) = model.elements.get(*id) else { return };
        let group = "Site Limits";
        let open = !self.collapsed.contains(group);
        if crate::properties::group_header(ui, t(msg!("Site Limits")), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let units = model.units;
        let s = pl.setbacks.clone().unwrap_or_default();
        let length = |v: Option<f64>| v.map_or_else(|| "–".to_string(), |v| units.length_with_unit(v));
        Grid::new(("property-limits", *id)).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (name, v) in [
                (msg!("Front Setback"), length(s.front)),
                (msg!("Side Setback"), length(s.side)),
                (msg!("Rear Setback"), length(s.rear)),
                (msg!("Height Limit"), length(pl.max_height)),
            ] {
                ui.label(t(name));
                ui.label(v);
                ui.end_row();
            }
        });
        if ui.button(t("Site Check…")).on_hover_text(t("The property's limits, and what is built outside them")).clicked() {
            self.open_site_check(*id);
        }
    }
}

/// What each edge's colour stands for.
fn legend(ui: &mut Ui) {
    ui.horizontal(|ui| {
        for (role, colour) in EdgeRole::ALL.iter().zip(ROLES) {
            ui.label(RichText::new("■").color(colour));
            ui.label(RichText::new(t(role.label())).color(pal().muted));
        }
        ui.label(RichText::new("■").color(BUILD));
        ui.label(RichText::new(t("Buildable")).color(pal().muted));
    });
}

/// The setbacks a property has as typed, mm; the ones in force where nothing is typed.
fn setbacks(b: &LimitsBox, units: Units) -> Vec<f64> {
    let own = |v: &str| units.parse(v.trim()).filter(|v| v.is_finite() && *v >= 0.0);
    (b.typed.edges.iter().enumerate())
        .map(|(i, (role, v))| {
            let role = EdgeRole::ALL.iter().position(|r| r == role).unwrap_or(1);
            let least = b.found["limits"]["setbacks"][i].as_f64().unwrap_or(0.0);
            own(v).or_else(|| b.typed.setbacks.get(role).and_then(|v| own(v))).unwrap_or(least)
        })
        .collect()
}

/// The plot, its edges numbered and in the colour of what they face, and what the setbacks typed leave to build on.
fn picture(ui: &mut Ui, pl: &PropertyLine, b: &mut LimitsBox, units: Units) {
    let (r, p) = ui.allocate_painter(Vec2::new(330.0, 270.0), Sense::hover());
    p.rect(r.rect, 4.0, pal().surface, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
    let (lo, hi) = pl.points.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
        (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
    });
    let room = r.rect.shrink(24.0);
    let scale = (f64::from(room.width()) / (hi.0 - lo.0).max(1.0)).min(f64::from(room.height()) / (hi.1 - lo.1).max(1.0));
    let middle = (lo + hi) * 0.5;
    let at = |q: P2| {
        let d = (q - middle) * scale;
        room.center() + Vec2::new(d.0 as f32, -d.1 as f32)
    };
    for region in buildable(&pl.points, &setbacks(b, units)) {
        fill(&p, &region, &at);
    }
    let edges: Vec<(P2, P2)> = geom::ring_edges(&pl.points).collect();
    let pointer = r.hover_pos();
    if let Some(q) = pointer {
        let far = |(a, c): &(P2, P2)| {
            let [a, c, q] = [at(*a), at(*c), q].map(|v| P2(f64::from(v.x), f64::from(v.y)));
            geom::dist_to_segment(q, a, c)
        };
        b.over = edges
            .iter()
            .enumerate()
            .map(|(i, e)| (i, far(e)))
            .filter(|(_, d)| *d < 10.0)
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(i, _)| i);
    }
    // Numbers only where they have room.
    for (i, (a, c)) in edges.iter().enumerate() {
        let role = b.typed.edges.get(i).map_or(EdgeRole::Side, |e| e.0);
        let colour = EdgeRole::ALL.iter().zip(ROLES).find(|(r, _)| **r == role).map_or(BUILD, |(_, c)| c);
        let on = b.over == Some(i);
        let (a, c) = (at(*a), at(*c));
        p.line_segment([a, c], Stroke::new(if on { 5.0 } else { 2.5 }, colour));
        if on || a.distance(c) > 22.0 {
            let out = (c - a).rot90().normalized() * if geom::area(&pl.points) >= 0.0 { -1.0 } else { 1.0 };
            let mid = a + (c - a) * 0.5;
            // Outward of the plot; the screen's y runs down, so the turn is the other way.
            p.text(mid - out * 11.0, Align2::CENTER_CENTER, (i + 1).to_string(), crate::style::semibold(11.0), pal().text);
        }
    }
}

/// A region filled: its triangles, since an outline that turns in is no convex shape egui can fill.
fn fill(p: &egui::Painter, r: &Region, at: &dyn Fn(P2) -> Pos2) {
    let Ok(cut) = bimcraft_core::triangulation::constrained(&r.outer, &r.holes, &[], &[]) else { return };
    let mut mesh = egui::Mesh::default();
    for q in &cut.points {
        mesh.colored_vertex(at(*q), BUILD.gamma_multiply(0.35));
    }
    for [a, b, c] in &cut.triangles {
        mesh.add_triangle(*a as u32, *b as u32, *c as u32);
    }
    p.add(egui::Shape::mesh(mesh));
    for ring in std::iter::once(&r.outer).chain(&r.holes) {
        let mut points: Vec<Pos2> = ring.iter().map(|q| at(*q)).collect();
        points.extend(ring.first().map(|q| at(*q)));
        p.extend(egui::Shape::dashed_line(&points, Stroke::new(1.5, BUILD), 6.0, 4.0));
    }
}

/// The limits' fields, and the list of the edges.
fn typed(ui: &mut Ui, b: &mut LimitsBox, units: Units, pl: &PropertyLine) {
    let limits = &b.found["limits"];
    // A blank field is held to the code's, which its hint shows.
    let hint = |v: &Value, length: bool| match v.as_f64().filter(|v| *v > 0.0) {
        Some(v) if length => units.length(v),
        Some(v) => v.to_string(),
        None => t("none").to_string(),
    };
    let ground = b.found["ground"].as_f64();
    let field = |ui: &mut Ui, name: &str, text: &mut String, hint: String, unit: &str, tip: &str| {
        let l = ui.label(t(name));
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(text).desired_width(76.0).hint_text(hint)).labelled_by(l.id).on_hover_text(t(tip));
            ui.label(RichText::new(unit).color(pal().muted));
        });
    };
    Grid::new("site-check-limits").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
        let [front, side, rear] = &mut b.typed.setbacks;
        let blank = msg!("Blank: the building code's zoning section, or no limit");
        let none = || t("none").to_string();
        field(ui, msg!("Front Setback"), front, none(), units.name(), blank);
        field(ui, msg!("Height Limit"), &mut b.typed.height, hint(&limits["max_height"], true), units.name(), blank);
        ui.end_row();
        field(ui, msg!("Side Setback"), side, none(), units.name(), blank);
        field(
            ui,
            msg!("Measured From"),
            &mut b.typed.base,
            limits["height_base"].as_f64().map(|v| units.length(v)).unwrap_or_default(),
            units.name(),
            msg!("The elevation the height is measured from; blank, the property line's level"),
        );
        ui.end_row();
        field(ui, msg!("Rear Setback"), rear, none(), units.name(), blank);
        ui.label("");
        let r = ui.add_enabled(ground.is_some(), Button::new(t("Average Ground")).small());
        if r.on_hover_text(t("Measure from the ground's mean height along the property line"))
            .on_disabled_hover_text(t("No ground lies under the property line"))
            .clicked()
            && let Some(z) = ground
        {
            b.typed.base = units.length(z);
        }
        ui.end_row();
        field(ui, msg!("Largest Coverage"), &mut b.typed.coverage, hint(&limits["max_coverage_pct"], false), "%", blank);
        field(ui, msg!("Largest Floor Area Ratio"), &mut b.typed.far, hint(&limits["max_far"], false), "", blank);
        ui.end_row();
    });
    ui.add_space(6.0);
    let mut over = None;
    ScrollArea::vertical().id_salt("site-check-edges").max_height(138.0).show(ui, |ui| {
        Grid::new("site-check-edges").num_columns(4).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            for head in [msg!("Edge"), msg!("Length"), msg!("Faces"), msg!("Own Setback")] {
                ui.label(RichText::new(t(head)).color(pal().muted));
            }
            ui.end_row();
            for (i, ((role, own), (a, c))) in b.typed.edges.iter_mut().zip(geom::ring_edges(&pl.points)).enumerate() {
                let n = (i + 1).to_string();
                let text = RichText::new(&n);
                let l = ui.label(if b.over == Some(i) { text.strong().underline() } else { text });
                ui.label(units.length_with_unit(a.dist(c)));
                let combo = ComboBox::from_id_salt(("site-check-role", i)).selected_text(t(role.label())).width(80.0).show_ui(ui, |ui| {
                    for r in EdgeRole::ALL {
                        ui.selectable_value(role, r, t(r.label()));
                    }
                });
                let combo = combo.response.labelled_by(l.id);
                let field = ui
                    .add(TextEdit::singleline(own).desired_width(70.0).hint_text(t("by side")))
                    .on_hover_text(t("Blank: by what the edge faces"));
                if l.hovered() || combo.hovered() || field.hovered() || field.has_focus() {
                    over = Some(i);
                }
                ui.end_row();
            }
        });
    });
    if over.is_some() {
        b.over = over;
    }
}

/// The figures against their limits, and the issues: what the one shown shows.
fn found(ui: &mut Ui, v: &Value, units: Units) -> Option<(P2, Vec<Id>)> {
    if v.is_null() {
        return None;
    }
    let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let limit = |k: &str| v["limits"][k].as_f64();
    let area = |m2: f64| {
        let (a, unit) = units.area(m2 * 1e6);
        format!("{a:.2} {unit}")
    };
    let volume = |m3: f64| {
        let (a, unit) = units.volume(m3 * 1e9);
        format!("{a:.1} {unit}")
    };
    let of = |value: String, most: Option<String>, over: bool| {
        let text = most.map_or(value.clone(), |m| tf("{} of {}", &[&value, &m]));
        if over { RichText::new(text).color(pal().error).strong() } else { RichText::new(text) }
    };
    Grid::new("site-check-figures").num_columns(6).spacing([12.0, 4.0]).show(ui, |ui| {
        let muted = |ui: &mut Ui, s: &str| {
            ui.label(RichText::new(t(s)).color(pal().muted));
        };
        muted(ui, msg!("Site Area"));
        ui.label(area(n("site_area_m2")));
        muted(ui, msg!("Building Footprint"));
        ui.label(area(n("footprint_m2")));
        muted(ui, msg!("Coverage"));
        let most = limit("max_coverage_pct");
        ui.label(of(
            format!("{:.1} %", n("coverage_pct")),
            most.map(|m| format!("{m} %")),
            most.is_some_and(|m| n("coverage_pct") > m + 0.005),
        ));
        ui.end_row();
        muted(ui, msg!("Buildable Area"));
        ui.label(area(n("buildable_m2")));
        muted(ui, msg!("Gross Floor Area"));
        ui.label(area(n("gross_floor_area_m2")));
        muted(ui, msg!("Floor Area Ratio"));
        let most = limit("max_far");
        ui.label(of(format!("{:.2}", n("far")), most.map(|m| m.to_string()), most.is_some_and(|m| n("far") > m + 0.0005)));
        ui.end_row();
        muted(ui, msg!("Buildable Volume"));
        ui.label(v["buildable_m3"].as_f64().map_or_else(|| t("no height limit").to_string(), volume));
        muted(ui, msg!("Height"));
        let most = limit("max_height");
        ui.label(of(
            units.length_with_unit(n("height")),
            most.map(|m| units.length_with_unit(m)),
            most.is_some_and(|m| n("height") > m + 1.0),
        ));
        ui.end_row();
    });
    ui.add_space(6.0);
    let issues: Vec<&Value> = v["issues"].as_array().into_iter().flatten().collect();
    if issues.is_empty() {
        ui.label(RichText::new(t("Nothing stands outside the property's limits.")).color(BUILD).strong());
        return None;
    }
    let count = v["issue_count"].as_u64().unwrap_or(issues.len() as u64).to_string();
    ui.label(RichText::new(tf("Issues ({}):", &[&count])).strong());
    let mut show = None;
    ScrollArea::vertical().id_salt("site-check-issues").max_height(132.0).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        for (i, issue) in issues.iter().enumerate() {
            ui.horizontal(|ui| {
                let ids: Vec<Id> = issue["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                let at = issue["at"].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
                if ui.small_button(t("Show")).on_hover_text(tf("Show issue {} in the plan", &[&(i + 1).to_string()])).clicked() {
                    // Its element alone is selected, not the property too.
                    show = Some((at, ids.into_iter().take(1).collect::<Vec<Id>>()));
                }
                let title = match issue["kind"].as_str().unwrap_or_default() {
                    "over_setback" => msg!("Over a setback"),
                    "outside_property" => msg!("Outside the property"),
                    "over_height" => msg!("Too high"),
                    "over_coverage" => msg!("Too much covered"),
                    "over_far" => msg!("Too much floor area"),
                    "setback_under_code" => msg!("Setback under the code's"),
                    "underground_over_setback" => msg!("Over a setback, underground"),
                    _ => msg!("Outside the property, underground"),
                };
                ui.label(RichText::new(t(title)).strong());
                ui.label(issue["message"].as_str().unwrap_or_default());
            });
        }
    });
    let whole = || v["buildable"][0]["outer"][0].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    show.map(|(at, ids)| (at.or_else(whole).unwrap_or(P2(0.0, 0.0)), ids))
}
