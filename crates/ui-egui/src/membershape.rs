//! How a column leans, how a beam slopes and bows, and how the two ends of either are cut, in Properties: `modify`'s `slant` and
//! `curve`.

use bimcraft_core::ids::Id;
use bimcraft_core::member_axis::Cut;
use bimcraft_core::model::{Element, Model};
use bimcraft_i18n::msg;
use egui::Ui;
use serde_json::{Map, Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::{combo, grid, group_header};

const LEVEL: &str = msg!("Level");
const PLUMB: &str = msg!("Vertical");
const SQUARE: &str = msg!("Perpendicular to Centerline");
const ANGLED: &str = msg!("At an Angle");
const STRAIGHT: &str = msg!("Straight");
const IN_PLAN: &str = msg!("Curved in Plan");
const ARCHED: &str = msg!("Arched");

/// How far a beam turns when it is first curved, degrees.
const FIRST_TURN: f64 = 60.0;

/// Degrees as the panel shows them.
fn degrees(x: f64) -> String {
    format!("{}°", (x * 1e4).round() / 1e4 + 0.0)
}

fn parse(typed: &str) -> Option<f64> {
    typed.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

/// What the rows were changed to: `modify`'s object, and what was typed that is no angle.
#[derive(Default)]
struct Changed {
    to: Map<String, Value>,
    wrong: Option<String>,
}

impl BimApp {
    /// A row for an angle; what is typed there.
    fn angle_row(&mut self, ui: &mut Ui, id: Id, label: &str, key: &str, now: f64, out: &mut Changed) -> Option<f64> {
        let name = ui.label(t(label));
        let typed = self.field(ui, id, key, degrees(now), name.id, "");
        ui.end_row();
        let typed = typed?;
        let read = parse(&typed);
        if read.is_none() {
            out.wrong = Some(tf("`{}` is not an angle", &[typed.trim()]));
        }
        read
    }

    /// The rows for one end's cut: `own` is what it is unless told.
    fn cut_rows(&mut self, ui: &mut Ui, id: Id, (label, key, own): (&str, &str, &'static str), now: Option<Cut>, out: &mut Changed) {
        let shown = match now {
            None | Some(Cut::Level | Cut::Plumb) => own,
            Some(Cut::Square) => SQUARE,
            Some(Cut::Angle { .. }) => ANGLED,
        };
        let options = [own, SQUARE, ANGLED].map(|o| t(o).to_string());
        let name = ui.label(t(label));
        if let Some(picked) = combo(ui, (id, key), name.id, t(shown), &options) {
            let to = match options.iter().position(|o| *o == picked) {
                Some(1) => json!("square"),
                Some(2) => json!({"turn": 0.0, "tilt": 0.0}),
                _ => Value::Null,
            };
            out.to.insert(key.into(), to);
        }
        ui.end_row();
        if let Some(Cut::Angle { turn, tilt }) = now {
            let (across, up) = match key {
                "base" => (msg!("Base Cut Angle, Width"), msg!("Base Cut Angle, Depth")),
                "top" => (msg!("Top Cut Angle, Width"), msg!("Top Cut Angle, Depth")),
                "start" => (msg!("Start Cut Angle, Plan"), msg!("Start Cut Angle, Elevation")),
                _ => (msg!("End Cut Angle, Plan"), msg!("End Cut Angle, Elevation")),
            };
            if let Some(turn) = self.angle_row(ui, id, across, &format!("{key}-turn"), turn, out) {
                out.to.insert(key.into(), json!({"turn": turn, "tilt": tilt}));
            }
            if let Some(tilt) = self.angle_row(ui, id, up, &format!("{key}-tilt"), tilt, out) {
                out.to.insert(key.into(), json!({"turn": turn, "tilt": tilt}));
            }
        }
    }

    /// Properties' group Slant and End Cuts of a column, Slope, Curve and End Cuts of a beam; nothing for anything else, nor for
    /// one a family draws.
    pub(crate) fn member_shape(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let Some(e) = model.elements.get(id).filter(|e| !model.is_member_family(e)) else { return };
        let (group, field) = match e {
            Element::Column(_) | Element::StructuralColumn(_) => (msg!("Slant and End Cuts"), "slant"),
            Element::Beam(_) => (msg!("Slope, Curve and End Cuts"), "curve"),
            _ => return,
        };
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut out = Changed::default();
        let mut slope = None;
        grid(ui, ("member-shape", id), |ui| match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                if let Some(a) = self.angle_row(ui, id, msg!("Angle from Vertical"), "slant-angle", c.slant.angle, &mut out) {
                    out.to.insert("angle".into(), json!(a));
                }
                if c.slant.angle != 0.0
                    && let Some(a) = self.angle_row(ui, id, msg!("Slant Direction"), "slant-toward", c.slant.toward, &mut out)
                {
                    out.to.insert("toward".into(), json!(a));
                }
                self.cut_rows(ui, id, (msg!("Base Cut"), "base", LEVEL), c.slant.base, &mut out);
                self.cut_rows(ui, id, (msg!("Top Cut"), "top", LEVEL), c.slant.top, &mut out);
            }
            Element::Beam(r) => {
                let (plan, rise) = (r.start.dist(r.end), r.end_offset.unwrap_or(r.offset) - r.offset);
                if let Some(a) = self.angle_row(ui, id, msg!("Slope Angle"), "beam-slope", rise.atan2(plan).to_degrees(), &mut out) {
                    slope = Some((a, r.offset + plan * a.to_radians().tan()));
                }
                let bow = r.curve.bow;
                let shown = match bow {
                    None => STRAIGHT,
                    Some(b) if b.upright => ARCHED,
                    Some(_) => IN_PLAN,
                };
                let options = [STRAIGHT, IN_PLAN, ARCHED].map(|o| t(o).to_string());
                let name = ui.label(t(msg!("Beam Line")));
                if let Some(picked) = combo(ui, (id, "beam-line"), name.id, t(shown), &options) {
                    let turn = bow.map_or(FIRST_TURN, |b| b.turn);
                    let to = match options.iter().position(|o| *o == picked) {
                        Some(1) => json!({"turn": turn}),
                        // An arch turns no more than half a circle.
                        Some(2) => json!({"turn": turn.clamp(-180.0, 180.0), "upright": true}),
                        _ => Value::Null,
                    };
                    out.to.insert("bow".into(), to);
                }
                ui.end_row();
                if let Some(b) = bow
                    && let Some(turn) = self.angle_row(ui, id, msg!("Arc Angle"), "beam-turn", b.turn, &mut out)
                {
                    out.to.insert("bow".into(), json!({"turn": turn, "upright": b.upright}));
                }
                let own = if bow.is_some_and(|b| b.upright) { SQUARE } else { PLUMB };
                self.cut_rows(ui, id, (msg!("Start Cut"), "start", own), r.curve.start, &mut out);
                self.cut_rows(ui, id, (msg!("End Cut"), "end", own), r.curve.end, &mut out);
            }
            _ => {}
        });
        if let Some(text) = out.wrong {
            self.status = crate::Status { text, error: true, folders: Vec::new() };
        } else if let Some((a, end)) = slope {
            // 0 is level: its end follows its start again.
            let end = if a == 0.0 { Value::Null } else { json!((end * 1e3).round() / 1e3) };
            self.run("modify", json!({"id": id, "end_offset": end}));
        } else if !out.to.is_empty() {
            let mut p = json!({"id": id});
            p[field] = Value::Object(out.to);
            self.run("modify", p);
        }
    }
}
