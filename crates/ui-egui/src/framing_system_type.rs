//! A Framing System type in Type Properties: its rows and the picture beside them. It lays beams, steel, concrete or timber
//! alike: it has the beam type it lays (one of the project's, whose own Type Properties open from here), where the first and the
//! last lie, how far apart the ones between them are, measured from where, and the way they run, with a bay of them in plan and
//! in section as typed so far. One that follows a Framing Rule instead has that rule, whose members are in the same picture, and
//! can be made to lay beams.

use bimcraft_core::framing::beams::SpacingRule;
use bimcraft_core::framing::{Layout, beams};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align2, Button, Color32, ComboBox, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::properties::combo;
use crate::style::pal;
use crate::typeprops;

/// What a row's button asks for, which the dialog does once it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    EditBeamType,
    EditRule,
    NewRule,
    DeleteRule,
}

/// The way beams run, as the Direction row lists it: along the plan's width, up it, or at an angle typed under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Horizontal,
    Vertical,
    Angle,
}

const WAYS: [(Way, &str); 3] =
    [(Way::Horizontal, msg!("Horizontal")), (Way::Vertical, msg!("Vertical")), (Way::Angle, msg!("At an Angle"))];
pub(crate) const SPACING_RULES: [(SpacingRule, &str); 2] = [(SpacingRule::Fixed, msg!("Fixed")), (SpacingRule::Maximum, msg!("Maximum"))];
const LAYOUTS: [(Layout, &str); 3] = [(Layout::Start, msg!("Start")), (Layout::End, msg!("End")), (Layout::Centre, msg!("Centre"))];
/// What the systems of a type that follows a Framing Rule may be made of: beams (true), or that rule's members.
const MADE_OF: [(bool, &str); 2] = [(true, msg!("Beams")), (false, msg!("Framing Rule"))];

/// A length as the type has it, as shown and as typed: read back only once it is typed over.
struct Length {
    was: Option<f64>,
    shown: String,
    typed: String,
}

impl Length {
    fn new(m: &Model, was: Option<f64>) -> Length {
        let shown = was.map_or_else(String::new, |x| m.field(x));
        Length { was, typed: shown.clone(), shown }
    }

    /// The length typed under `label`, none where it is left blank.
    fn read(&self, label: &str, units: Units) -> Result<Option<f64>, String> {
        let typed = self.typed.trim();
        if self.typed == self.shown {
            return Ok(self.was);
        }
        if typed.is_empty() {
            return Ok(None);
        }
        units.parse(typed).map(Some).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))
    }
}

/// A Framing System type's own rows, as typed and picked.
pub(crate) struct SystemRows {
    /// Whether it follows a Framing Rule as the window opens: only then is there a choice of what it is made of.
    ruled: bool,
    /// Whether its systems lay beams; else they follow its Framing Rule.
    beams: bool,
    beam_type: String,
    /// Distances from the contour to the layout limits. A blank field means zero.
    start: Length,
    end: Length,
    spacing: Length,
    layout: Layout,
    spacing_rule: SpacingRule,
    way: Way,
    angle: String,
    framing_type: String,
    ask: Option<Ask>,
}

/// One of `options` picked in a row's drop-down, shown by its name.
fn pick<T: Copy + PartialEq>(tb: &mut typeprops::Table, label: &str, now: &mut T, options: &[(T, &str)]) {
    let names: Vec<String> = options.iter().map(|(_, n)| t(n).to_string()).collect();
    let mut shown = options.iter().find(|(v, _)| v == now).map_or("", |(_, n)| t(n)).to_string();
    tb.pick(label, &mut shown, &names);
    if let Some((v, _)) = options.iter().find(|(_, n)| t(n) == shown) {
        *now = *v;
    }
}

impl SystemRows {
    /// Type `name`'s; a new one's, or one's that says nothing yet, lay beams of the project's default type.
    pub(crate) fn new(m: &Model, name: &str) -> SystemRows {
        let ty = m.types.framing_system.get(name).cloned().unwrap_or_default();
        let beams = ty.lays_beams() || !ty.complete();
        let degrees = beams::bearing(ty.direction.as_deref()).unwrap_or(0.0);
        SystemRows {
            ruled: !beams,
            beams,
            start: Length::new(m, ty.start),
            end: Length::new(m, ty.end),
            spacing: Length::new(m, Some(ty.spacing.unwrap_or(beams::SPACING))),
            beam_type: ty
                .beam_type
                .filter(|n| !n.trim().is_empty())
                .or_else(|| m.default_type("beam").map(String::from))
                .unwrap_or_default(),
            layout: ty.layout.unwrap_or_default(),
            spacing_rule: ty.spacing_rule.unwrap_or_default(),
            way: match beams::direction_name(degrees).as_str() {
                "x" => Way::Horizontal,
                "y" => Way::Vertical,
                _ => Way::Angle,
            },
            angle: format!("{degrees}"),
            framing_type: ty.framing_type.unwrap_or_default(),
            ask: None,
        }
    }

    /// Its rows under `group`: all of them under Construction.
    pub(crate) fn rows(&mut self, tb: &mut typeprops::Table, group: &str, m: &Model) {
        if group != "Construction" {
            return;
        }
        if self.ruled {
            pick(tb, t(msg!("Made Of")), &mut self.beams, &MADE_OF);
        }
        if !self.beams {
            self.rule_row(tb, m);
            return;
        }
        tb.row(t(msg!("Beam Type")), |ui, l| {
            let names: Vec<String> = m.type_names("beam").into_iter().map(String::from).collect();
            let now = &mut self.beam_type;
            if typeprops::picker_with_button(ui, t(msg!("Edit Beam Type")), |ui| {
                if let Some(n) = combo(ui, (0, "framing-system-type-beam-type"), l, now, &names) {
                    *now = n;
                }
                names.contains(now)
            }) {
                self.ask = Some(Ask::EditBeamType);
            }
        });
        tb.text(t("Start Offset"), &mut self.start.typed, m.units.name());
        pick(tb, t(msg!("Spacing Rule")), &mut self.spacing_rule, &SPACING_RULES);
        tb.text(t("Spacing"), &mut self.spacing.typed, m.units.name());
        tb.text(t("End Offset"), &mut self.end.typed, m.units.name());
        if self.spacing_rule == SpacingRule::Fixed {
            pick(tb, t("Layout"), &mut self.layout, &LAYOUTS);
        }
        pick(tb, t("Direction"), &mut self.way, &WAYS);
        if self.way == Way::Angle {
            tb.text(t("Angle"), &mut self.angle, "°");
        }
    }

    fn rule_row(&mut self, tb: &mut typeprops::Table, m: &Model) {
        tb.row(t("Framing Rule"), |ui, l| {
            let names: Vec<String> = m.types.framing.keys().cloned().collect();
            let shown = if self.framing_type.is_empty() { t("None").to_string() } else { self.framing_type.clone() };
            let c = ComboBox::from_id_salt("framing-system-type-framing-type").selected_text(shown).width(180.0).show_ui(ui, |ui| {
                for name in &names {
                    ui.selectable_value(&mut self.framing_type, name.clone(), name);
                }
            });
            c.response.labelled_by(l);
            let named = !self.framing_type.is_empty();
            for (label, on, ask) in [("Edit", named, Ask::EditRule), ("New", true, Ask::NewRule), ("Delete", named, Ask::DeleteRule)] {
                if ui.add_enabled(on, Button::new(t(label))).clicked() {
                    self.ask = Some(ask);
                }
            }
        });
    }

    /// What a button of its rows asked for, once.
    pub(crate) fn asked(&mut self) -> Option<Ask> {
        self.ask.take()
    }

    pub(crate) fn beam_type(&self) -> &str {
        &self.beam_type
    }

    pub(crate) fn framing_type(&self) -> &str {
        &self.framing_type
    }

    /// The type picked in the dialog a button opened over this one: a beam type, or a Framing Rule.
    pub(crate) fn picked(&mut self, category: &str, name: String) {
        match category {
            "beam" => self.beam_type = name,
            _ => self.framing_type = name,
        }
    }

    /// The type as the `type` command takes it, or what is missing or isn't a length or an angle.
    pub(crate) fn params(&self, p: &mut Value, units: Units) -> Result<(), String> {
        if !self.beams {
            if self.framing_type.trim().is_empty() {
                return Err(t("Choose a Framing Rule, or make one with New").to_string());
            }
            p["framing_type"] = json!(self.framing_type);
            return Ok(());
        }
        if self.beam_type.trim().is_empty() {
            return Err(t(msg!("Choose a Beam Type")).to_string());
        }
        p["beam_type"] = json!(self.beam_type);
        p["start"] = json!(self.start.read("Start Offset", units)?);
        p["spacing"] = json!(self.spacing(units)?);
        p["end"] = json!(self.end.read("End Offset", units)?);
        p["layout"] = json!(self.layout);
        p["spacing_rule"] = json!(self.spacing_rule);
        p["direction"] = json!(beams::direction_name(self.degrees()?));
        Ok(())
    }

    fn spacing(&self, units: Units) -> Result<f64, String> {
        self.spacing.read("Spacing", units)?.ok_or_else(|| tf("{}: `{}` is not a length", &[t("Spacing"), ""]))
    }

    fn degrees(&self) -> Result<f64, String> {
        match self.way {
            Way::Horizontal => Ok(0.0),
            Way::Vertical => Ok(90.0),
            Way::Angle => beams::bearing(Some(self.angle.trim())).map_err(|_| tf("`{}` is not an angle", &[self.angle.trim()])),
        }
    }

    /// The bay its picture shows, as typed so far; none, what it is made of is still to pick.
    fn bay(&self, m: &Model) -> Option<Bay> {
        if self.beams {
            let ty = m.types.runs.get("beam")?.get(&self.beam_type)?;
            let depth = if ty.round { ty.width } else { ty.depth };
            let section = match &ty.profile {
                Some(profile) => profile.pieces(ty.width, ty.depth).iter().map(bimcraft_core::profiles::Piece::ring).collect(),
                None if ty.round => {
                    let at = |i: u32| f64::from(i) * std::f64::consts::TAU / 32.0;
                    vec![(0..32).map(|i| P2(at(i).cos(), at(i).sin()) * (ty.width / 2.0)).collect()]
                }
                None => vec![block(ty.width, depth)],
            };
            let sound = |x: &f64| x.is_finite() && *x > 0.0;
            let edge = |x: &Length, label: &str| x.read(label, m.units).unwrap_or(x.was).filter(|x| x.is_finite() && *x >= 0.0);
            return Some(Bay {
                name: self.beam_type.clone(),
                depth,
                section,
                grid: beams::Grid {
                    include_edges: false,
                    spacing_rule: self.spacing_rule,
                    width: ty.width,
                    spacing: self.spacing(m.units).ok().filter(sound).or(self.spacing.was.filter(sound)).unwrap_or(beams::SPACING),
                    layout: self.layout,
                    direction: self.degrees().unwrap_or(0.0),
                    start: edge(&self.start, "Start Offset"),
                    end: edge(&self.end, "End Offset"),
                },
            });
        }
        let rule = m.types.framing.get(&self.framing_type)?;
        Some(Bay {
            name: self.framing_type.clone(),
            depth: rule.depth,
            section: vec![block(rule.thickness, rule.depth)],
            grid: beams::Grid {
                include_edges: true,
                spacing_rule: SpacingRule::Fixed,
                width: rule.thickness,
                spacing: rule.spacing,
                layout: rule.layout,
                direction: 0.0,
                start: None,
                end: None,
            },
        })
    }

    /// The picture, `width` wide: a bay of its members in plan, across a contour, and in section, cut across them.
    pub(crate) fn picture(&self, ui: &mut Ui, width: f32, m: &Model) {
        let Some(bay) = self.bay(m) else {
            let none = if self.beams { msg!("Choose a Beam Type") } else { msg!("Choose a Framing Rule, or make one with New") };
            ui.label(RichText::new(t(none)).small().color(pal().muted));
            return;
        };
        ui.label(RichText::new(t("Plan")).small().color(pal().muted));
        let stations = bay.plan(ui, width, m);
        ui.add_space(4.0);
        ui.label(RichText::new(t("Section")).small().color(pal().muted));
        bay.cut(ui, width, m, &stations);
    }
}

fn block(width: f64, depth: f64) -> Vec<P2> {
    let (x, y) = (width / 2.0, depth / 2.0);
    vec![P2(-x, -y), P2(x, -y), P2(x, y), P2(-x, y)]
}

/// Members side by side, as the picture shows them: their type's name, how deep they are, their section's convex pieces about
/// its middle, and how they are laid.
struct Bay {
    name: String,
    depth: f64,
    section: Vec<Vec<P2>>,
    grid: beams::Grid,
}

const FILL: Color32 = Color32::from_rgb(170, 184, 202);
const EDGE: Color32 = Color32::from_rgb(62, 78, 100);

/// `mm` between `a` and `b`, in the units' words over the middle of a line with a dot at each end.
fn dimension(p: &egui::Painter, a: Pos2, b: Pos2, mm: f64, m: &Model) {
    let ink = pal().accent;
    p.line_segment([a, b], Stroke::new(1.25, ink));
    for q in [a, b] {
        p.circle_filled(q, 2.0, ink);
    }
    let text = p.layout_no_wrap(m.field(mm), FontId::proportional(10.0), ink);
    // Beside a line that runs up the page, over one that runs across it.
    let flat = (b.x - a.x).abs() >= (b.y - a.y).abs();
    let size = text.size();
    let middle = a + (b - a) / 2.0;
    let at = if flat { pos2(middle.x - size.x / 2.0, middle.y - size.y - 2.0) } else { pos2(middle.x + 5.0, middle.y - size.y / 2.0) };
    p.rect_filled(Rect::from_min_size(at, size).expand(1.0), 2.0, pal().surface.gamma_multiply(0.85));
    p.galley(at, text, ink);
}

impl Bay {
    /// The contour in plan, mm: 6 m by 4 m, larger where the members stand too far apart for it to have a few of them.
    fn contour(&self) -> (f64, f64) {
        let k = (2.6 * self.grid.spacing / 4000.0).clamp(1.0, 1e3);
        (6000.0 * k, 4000.0 * k)
    }

    fn plan(&self, ui: &mut Ui, width: f32, m: &Model) -> Vec<f64> {
        let (long, deep) = self.contour();
        let ring = [P2(0.0, 0.0), P2(long, 0.0), P2(long, deep), P2(0.0, deep)];
        let pad = 8.0;
        let k = (width - 2.0 * pad) / long as f32;
        let (rect, _) = ui.allocate_exact_size(vec2(width, deep as f32 * k + 2.0 * pad), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4.0, pal().surface);
        let at = |q: P2| pos2(rect.left() + pad + q.0 as f32 * k, rect.bottom() - pad - q.1 as f32 * k);
        let laid = beams::lines(&ring, &[], &self.grid).unwrap_or_default();
        let half = self.grid.width.max(0.0) / 2.0;
        for l in &laid {
            let across = (l.end - l.start).unit().perp() * half;
            let quad = [l.start + across, l.end + across, l.end - across, l.start - across].map(at).to_vec();
            p.add(Shape::convex_polygon(quad, FILL, Stroke::new(0.75, EDGE)));
        }
        let mut edge = ring.map(at).to_vec();
        edge.push(at(ring[0]));
        p.extend(Shape::dashed_line(&edge, Stroke::new(1.0, pal().muted), 5.0, 3.0));
        // Dimension each limit from the contour, independently of the first or last beam that fits.
        if self.grid.direction.rem_euclid(90.0) == 0.0 {
            let vertical = self.grid.direction.rem_euclid(180.0) == 90.0;
            let extent = if vertical { long } else { deep };
            let point = |x| at(if vertical { P2(x, deep * 0.25) } else { P2(long * 0.25, x) });
            for (edge, sign, offset) in [(0.0, 1.0, self.grid.start), (extent, -1.0, self.grid.end)] {
                if let Some(d) = offset.filter(|x| *x > 0.0 && *x <= extent) {
                    dimension(&p, point(edge), point(edge + sign * d), d, m);
                }
            }
        }
        // The spacing, between the two nearest the middle that stand one apart.
        let apart = laid.windows(2).enumerate().filter(|(_, w)| {
            self.grid.spacing_rule == SpacingRule::Maximum || (w[1].station - w[0].station - self.grid.spacing).abs() < 1.0
        });
        let middle = laid.len() / 2;
        if let Some((_, w)) = apart.min_by_key(|(i, _)| i.abs_diff(middle)) {
            let from = w[0].start + (w[0].end - w[0].start) * 0.5;
            let across = (w[0].end - w[0].start).unit().perp();
            let to = from + across * (w[1].start - w[0].start).dot(across);
            dimension(&p, at(from), at(to), w[1].station - w[0].station, m);
        }
        laid.iter().map(|l| l.station).collect()
    }

    fn cut(&self, ui: &mut Ui, width: f32, m: &Model, stations: &[f64]) {
        let (pad, tall) = (8.0, 92.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4.0, pal().surface);
        let (spacing, wide, depth) = (self.grid.spacing, self.grid.width.max(1.0), self.depth.max(1.0));
        let (long, deep) = self.contour();
        let (sin, cos) = self.grid.direction.to_radians().sin_cos();
        let span = long * sin.abs() + deep * cos.abs();
        let origin = if self.grid.direction > 0.0 && self.grid.direction < 90.0 { -long * sin } else { 0.0 };
        let k = (f64::from(width - 2.0 * pad) / span).min(44.0 / depth);
        let top = rect.top() + 20.0;
        // The level they hang from: their tops.
        p.line_segment([pos2(rect.left() + pad, top), pos2(rect.right() - pad, top)], Stroke::new(1.0, pal().muted));
        let middle = |i: f64| rect.center().x + ((i - origin - span / 2.0) * k) as f32;
        for &i in stations {
            let at = |q: &P2| pos2(middle(i) + (q.0 * k) as f32, top + ((depth / 2.0 - q.1) * k) as f32);
            for piece in &self.section {
                p.add(Shape::convex_polygon(piece.iter().map(at).collect(), FILL, Stroke::NONE));
            }
            // One outline round a plain section; a profile's pieces are its shape already.
            if let [one] = self.section.as_slice() {
                p.add(Shape::closed_line(one.iter().map(at).collect(), Stroke::new(0.75, EDGE)));
            }
        }
        let foot = top + (depth * k) as f32 / 2.0;
        let gap = (wide / 2.0 * k) as f32 + 2.0;
        if let Some(w) = stations.windows(2).find(|w| self.grid.spacing_rule == SpacingRule::Maximum || (w[1] - w[0] - spacing).abs() < 1.0)
            && middle(w[1]) - middle(w[0]) > 2.0 * gap + 24.0
        {
            dimension(&p, pos2(middle(w[0]), foot), pos2(middle(w[1]), foot), w[1] - w[0], m);
        }
        let size = tf("{} x {}", &[&m.length(self.grid.width), &m.length(self.depth)]);
        // A name that says its size already (`Beam 200 x 500`) says it once.
        let said = if self.name.contains(&size) { self.name.clone() } else { format!("{}: {size}", self.name) };
        p.text(pos2(rect.center().x, rect.bottom() - 5.0), Align2::CENTER_BOTTOM, said, FontId::proportional(11.0), pal().text);
    }
}
