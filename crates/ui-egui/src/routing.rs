//! Routing in the window (WP15): the pipe, duct, cable tray and conduit tools' Options Bar (Size, Slope, Inherit Elevation,
//! Inherit Size, Tag on Placement), the fittings a click would make drawn before it (`routing::tools::preview`), a selected
//! fitting's `+` and `−` grips, Show Disconnects, the Modify | Pipes panel (Connect Into, Cap Open Ends, Reapply Type,
//! Change Slope, Routing Preferences) and the Routing Preferences dialog. What any of it decides is the core's
//! (`bimcraft_core::routing::tools`, the `connect`, `fitting`, `fittings`, `cap_open_ends`, `slope` and `type` commands);
//! this only draws it and runs them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::routing::tools::{self, Grip};
use bimcraft_core::routing::{Carrier, FittingRule, Junction, Part, RoutingPreference, SegmentRange, Size};
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Id as UiId, Layout, Painter, Pos2, Rect, RichText, Stroke, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Status, Tool, big_button};

const SLOPE_TIP: &str = msg!("The selected pipes re-graded to fall at this slope, toward the lowest");
/// How far from its fitting's joint a `+` or `−` grip is drawn, points.
pub(crate) const GRIP_REACH: f32 = 22.0;
/// How near a click must land on a grip to be the grip's, points.
const GRIP_HIT: f32 = 8.0;

/// What a start point takes from what it lands on: its height over the level and its size.
type Inherited = Option<(f64, Option<Size>)>;

/// What the window keeps for routing: the Options Bar's choices, Show Disconnects, the last preview and the open dialog.
#[derive(Default)]
pub(crate) struct RoutingUi {
    /// The size the tool draws in, by run category; none, the type's (a type without a routing preference is one size).
    pub(crate) size: BTreeMap<&'static str, Size>,
    /// The slope a pipe is drawn at, per cent as typed; empty, level.
    pub(crate) slope: String,
    pub(crate) inherit_elevation: bool,
    pub(crate) inherit_size: bool,
    pub(crate) tag: bool,
    /// Show Disconnects: the open ends of every carrier's runs marked in plans.
    pub(crate) show_disconnects: bool,
    /// The last preview: of which model (its address) and which command, and the fittings it showed.
    preview: RefCell<Option<(usize, String, Vec<Element>)>>,
    /// What the last start point inherited: of which model and point, its height and size (a look over every port, so once).
    inherit: RefCell<Option<(usize, P2, Inherited)>>,
    /// The last open ends found: of which model and level.
    open: RefCell<Option<(usize, Id, Vec<P2>)>>,
    /// Where the run under way began (`route_draw.rs`).
    pub(crate) from: Option<crate::route_draw::RunFrom>,
    /// The connectors last shown on a component (`connectors.rs`).
    pub(crate) offered: crate::connectors::Kept,
    /// Their marks on screen.
    pub(crate) laid: crate::connectors::Laid,
    /// The type a connector gave its tool, by run category: another picked by hand stays.
    pub(crate) given: BTreeMap<&'static str, String>,
    pub(crate) prefs: Option<PrefsDialog>,
    /// Generate Layout's panel, while it is open.
    pub(crate) layout: Option<crate::generate_layout::LayoutTab>,
}

impl RoutingUi {
    /// The slope typed in the Options Bar, per cent; none, level.
    pub(crate) fn slope_typed(&self) -> Result<Option<f64>, String> {
        let text = self.slope.trim().trim_end_matches('%').trim();
        if text.is_empty() {
            return Ok(None);
        }
        let slope = text.parse::<f64>().ok().filter(|s| s.is_finite());
        slope.map(Some).ok_or_else(|| tf("pipe: `{}` is not a slope in per cent", &[text]))
    }
}

/// The parts a group of a routing preference holds.
fn parts(group: &str) -> &'static [Part] {
    match group {
        "elbow" => &[Part::Elbow],
        "junction" => &[Part::Tee, Part::Wye],
        "cross" => &[Part::Cross],
        "transition" => &[Part::Transition],
        "union" => &[Part::Union],
        "cap" => &[Part::Cap],
        "tap" => &[Part::Tap],
        _ => &[],
    }
}

/// The groups of the dialog, as Revit lists them: the segments first, then each group of fittings.
pub(crate) const GROUPS: [(&str, &str); 8] = [
    ("segments", msg!("Pipe Segments")),
    ("elbow", msg!("Elbows")),
    ("junction", msg!("Junctions")),
    ("cross", msg!("Crosses")),
    ("transition", msg!("Transitions")),
    ("union", msg!("Unions")),
    ("cap", msg!("Caps")),
    ("tap", msg!("Taps")),
];

/// Type Properties > Routing Preferences: a run type's segments and the fittings it joins with, each group's rows in order of
/// priority, the first that fits winning. OK sets them with `type {category, name, routing}`.
pub(crate) struct PrefsDialog {
    pub(crate) category: &'static str,
    pub(crate) name: String,
    pub(crate) pref: RoutingPreference,
    /// The group shown, a key of [`GROUPS`].
    pub(crate) group: &'static str,
    /// The row picked, which Move Up, Move Down and Remove Row work on.
    pub(crate) row: Option<usize>,
    pub(crate) error: Option<String>,
}

impl PrefsDialog {
    /// The dialog on type `name` of run `category`: its preference, or a new one taking the carrier's first segment.
    pub(crate) fn new(m: &Model, category: &'static str, name: &str) -> Option<PrefsDialog> {
        let carrier = Carrier::of(category)?;
        let t = m.types.runs.get(category)?.get(name)?;
        let pref = t.routing.clone().unwrap_or_else(|| RoutingPreference {
            carrier,
            segments: m
                .segments(carrier)
                .keys()
                .next()
                .map(|s| SegmentRange { segment: s.clone(), min: None, max: None })
                .into_iter()
                .collect(),
            elbow: Vec::new(),
            junction: Vec::new(),
            cross: Vec::new(),
            transition: Vec::new(),
            union: Vec::new(),
            cap: Vec::new(),
            tap: Vec::new(),
            preferred_junction: Junction::Tee,
            angles: Vec::new(),
            bend_in_run: false,
        });
        Some(PrefsDialog { category, name: name.to_string(), pref, group: "elbow", row: None, error: None })
    }

    fn rules(&mut self, group: &str) -> Option<&mut Vec<FittingRule>> {
        let p = &mut self.pref;
        Some(match group {
            "elbow" => &mut p.elbow,
            "junction" => &mut p.junction,
            "cross" => &mut p.cross,
            "transition" => &mut p.transition,
            "union" => &mut p.union,
            "cap" => &mut p.cap,
            "tap" => &mut p.tap,
            _ => return None,
        })
    }

    fn len(&mut self) -> usize {
        let g = self.group;
        if g == "segments" { self.pref.segments.len() } else { self.rules(g).map_or(0, |r| r.len()) }
    }

    /// The picked row one up (`up`) or one down in its group: its priority raised or lowered.
    pub(crate) fn shift(&mut self, up: bool) {
        let Some(i) = self.row else { return };
        let n = self.len();
        let j = if up { i.checked_sub(1) } else { (i + 1 < n).then_some(i + 1) };
        let Some(j) = j else { return };
        let g = self.group;
        if g == "segments" {
            self.pref.segments.swap(i, j);
        } else if let Some(r) = self.rules(g) {
            r.swap(i, j);
        }
        self.row = Some(j);
    }

    /// The families of the model that may be a row of `group` for this carrier: those whose contract is of a part of it.
    fn families(&self, m: &Model, group: &str) -> Vec<String> {
        m.families
            .iter()
            .filter(|(_, f)| f.routing.as_ref().is_some_and(|r| r.carrier == self.pref.carrier && parts(group).contains(&r.part)))
            .map(|(n, _)| n.clone())
            .collect()
    }

    fn add_row(&mut self, m: &Model) {
        let g = self.group;
        if g == "segments" {
            let segs = m.segments(self.pref.carrier);
            if let Some(s) = segs.keys().find(|s| !self.pref.segments.iter().any(|r| &r.segment == *s)).or_else(|| segs.keys().next()) {
                self.pref.segments.push(SegmentRange { segment: s.clone(), min: None, max: None });
                self.row = Some(self.pref.segments.len() - 1);
            }
            return;
        }
        let Some(family) = self.families(m, g).into_iter().next() else {
            self.error = Some(tf(
                "No family keeps the fitting contract for {}: load one first",
                &[t(GROUPS.iter().find(|x| x.0 == g).map_or(g, |x| x.1))],
            ));
            return;
        };
        if let Some(r) = self.rules(g) {
            r.push(FittingRule { family, type_name: None, min: None, max: None, when: None });
            let n = r.len();
            self.row = Some(n - 1);
        }
    }

    fn remove_row(&mut self) {
        let Some(i) = self.row else { return };
        let g = self.group;
        if g == "segments" {
            if i < self.pref.segments.len() {
                self.pref.segments.remove(i);
            }
        } else if let Some(r) = self.rules(g)
            && i < r.len()
        {
            r.remove(i);
        }
        self.row = None;
    }
}

/// A range's bound as typed: empty is none.
fn bound(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

fn bound_text(x: Option<f64>) -> String {
    x.map(|x| format!("{x}")).unwrap_or_default()
}

impl BimApp {
    /// The run tool's Options Bar for a pipe, duct, cable tray or conduit, after its justification and offset.
    pub(crate) fn routed_options(&mut self, ui: &mut Ui, category: &'static str) {
        let Some(carrier) = Carrier::of(category) else { return };
        let m = Arc::clone(&self.session.model);
        let type_name = self.types.get(category).cloned().or_else(|| m.default_type(category).map(String::from)).unwrap_or_default();
        let sizes = tools::sizes(&m, category, &type_name);
        if !sizes.is_empty() {
            let now = self.routing.size.get(category).copied().filter(|s| sizes.contains(s));
            let l = ui.label(t("Size:"));
            let shown = now.map_or_else(|| t("Type's").to_string(), |s| s.shown());
            let c = ComboBox::from_id_salt("routing-size").selected_text(shown).width(110.0).show_ui(ui, |ui| {
                if ui.selectable_label(now.is_none(), t("Type's")).clicked() {
                    self.routing.size.remove(category);
                }
                for s in &sizes {
                    if ui.selectable_label(now == Some(*s), s.shown()).clicked() {
                        self.routing.size.insert(category, *s);
                    }
                }
            });
            c.response.labelled_by(l.id);
        }
        if carrier == Carrier::Pipe {
            let l = ui.label(t("Slope:"));
            ui.add(TextEdit::singleline(&mut self.routing.slope).desired_width(48.0).hint_text("%")).labelled_by(l.id);
        }
        ui.checkbox(&mut self.routing.inherit_elevation, t("Inherit Elevation"));
        ui.checkbox(&mut self.routing.inherit_size, t("Inherit Size"));
        ui.checkbox(&mut self.routing.tag, t("Tag on Placement"));
    }

    /// The Options Bar's routing choices put into a run command's parameters `p` for a run starting at `a` on `level`: its
    /// size, its slope, and what Inherit Elevation and Inherit Size take from the run end or connector it starts on.
    pub(crate) fn routed_params(&self, m: &Model, category: &str, level: Id, a: P2, p: &mut Value) -> Result<(), String> {
        let Some(carrier) = Carrier::of(category) else { return Ok(()) };
        if let Some(size) = self.routing.size.iter().find(|(c, _)| **c == category).map(|(_, s)| *s) {
            let type_name = p["type"].as_str().map(String::from).or_else(|| m.default_type(category).map(String::from)).unwrap_or_default();
            if tools::sizes(m, category, &type_name).contains(&size) {
                p["size"] = json!(size);
            }
        }
        if carrier == Carrier::Pipe
            && let Some(slope) = self.routing.slope_typed()?
        {
            p["slope"] = json!(slope);
        }
        if self.routing.inherit_elevation || self.routing.inherit_size {
            let key = std::ptr::from_ref(m) as usize;
            let cached = self.routing.inherit.borrow().as_ref().filter(|(k, at, _)| (*k, *at) == (key, a)).map(|(_, _, got)| *got);
            let got = cached.unwrap_or_else(|| {
                let got = tools::inherited(m, level, a, carrier);
                *self.routing.inherit.borrow_mut() = Some((key, a, got));
                got
            });
            if let Some((z, size)) = got {
                if self.routing.inherit_elevation {
                    p["offset"] = json!(z);
                    p["justify"] = json!("centre");
                }
                if let (true, Some(size)) = (self.routing.inherit_size, size) {
                    p["size"] = json!(size);
                }
            }
        }
        Ok(())
    }

    /// The fittings a click of run tool `category` from `a` to `b` on `level` would make.
    #[cfg(test)]
    pub(crate) fn routing_preview(&self, category: &'static str, level: Id, a: P2, b: P2) -> Vec<Element> {
        match self.plan_next(&self.session.model, category, level, a, b) {
            Ok(Some((params, _))) => self.fittings_of(category, &params),
            _ => Vec::new(),
        }
    }

    /// The fittings `category`'s command with `params` would make, worked out once for each model and place and kept while the
    /// pointer stays.
    pub(crate) fn fittings_of(&self, category: &str, params: &Value) -> Vec<Element> {
        let m = &self.session.model;
        let key = (Arc::as_ptr(m) as usize, params.to_string());
        if let Some((at, p, shown)) = self.routing.preview.borrow().as_ref()
            && (*at, p) == (key.0, &key.1)
        {
            return shown.clone();
        }
        let shown = tools::preview(m, crate::structure::command(category), params).map(|p| p.fittings).unwrap_or_default();
        *self.routing.preview.borrow_mut() = Some((key.0, key.1, shown.clone()));
        shown
    }

    /// The open ends Show Disconnects marks on `level`'s plan, worked out once for each model.
    pub(crate) fn disconnect_marks(&self, level: Id) -> Vec<P2> {
        let m = &self.session.model;
        let at = Arc::as_ptr(m) as usize;
        if let Some((a, l, marks)) = self.routing.open.borrow().as_ref()
            && (*a, *l) == (at, level)
        {
            return marks.clone();
        }
        let marks: Vec<P2> = tools::open_ends(m, None, Some(level)).into_iter().map(|p| P2(p.at[0], p.at[1])).collect();
        *self.routing.open.borrow_mut() = Some((at, level, marks.clone()));
        marks
    }

    /// The fitting selected alone with Modify, and its grips.
    pub(crate) fn fitting_grips(&self) -> Option<(Id, Vec<Grip>)> {
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) => {
                let g = tools::grips(&self.session.model, id);
                (!g.is_empty()).then_some((id, g))
            }
            _ => None,
        }
    }

    /// Where grip `g` stands on screen, its view's `px` mapping a model point to the canvas.
    pub(crate) fn grip_screen(g: &Grip, rect: Rect, px: &dyn Fn(P2) -> (f32, f32)) -> Pos2 {
        let (x, y) = px(g.at);
        let (x1, y1) = px(g.at + g.toward * 1000.0);
        let d = vec2(x1 - x, y1 - y);
        let d = if d.length() > 1e-3 { d / d.length() } else { vec2(0.0, -1.0) };
        rect.min + vec2(x, y) + d * GRIP_REACH
    }

    /// A click at `at` on a selected fitting's `+` or `−`: the fitting upgraded or downgraded, and the click taken.
    pub(crate) fn fitting_grip_click(&mut self, at: Pos2, rect: Rect, px: &dyn Fn(P2) -> (f32, f32)) -> bool {
        let Some((id, grips)) = self.fitting_grips() else { return false };
        let Some(g) = grips.iter().find(|g| Self::grip_screen(g, rect, px).distance(at) <= GRIP_HIT) else { return false };
        let key = if g.upgrade { "upgrade" } else { "downgrade" };
        self.run("fitting", json!({"id": id, key: true}));
        true
    }

    /// The selected fitting's grips and Show Disconnects' marks, over the plan of `level`.
    pub(crate) fn routing_overlay(&self, p: &Painter, rect: Rect, level: Id, px: &dyn Fn(P2) -> (f32, f32)) {
        let ink = canvas_pal();
        if let Some((_, grips)) = self.fitting_grips() {
            for g in &grips {
                let c = Self::grip_screen(g, rect, px);
                p.circle_filled(c, 7.0, ink.accent);
                let s = Stroke::new(1.6, egui::Color32::WHITE);
                p.line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], s);
                if g.upgrade {
                    p.line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 4.0)], s);
                }
            }
        }
        if self.routing.show_disconnects {
            let warn = pal().error;
            for q in self.disconnect_marks(level) {
                let (x, y) = px(q);
                let c = rect.min + vec2(x, y);
                p.circle_stroke(c, 8.0, Stroke::new(2.0, warn));
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], Stroke::new(2.0, warn));
                p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], Stroke::new(2.0, warn));
            }
        }
    }

    /// The routed runs selected.
    fn selected_routed(&self) -> Vec<(Id, Carrier)> {
        let m = &self.session.model;
        self.selection
            .iter()
            .filter_map(|id| m.elements.get(*id).and_then(bimcraft_core::routing::preference::routed).map(|(c, _)| (*id, c)))
            .collect()
    }

    /// The component selected alone that has a connector of a carrier: what Connect Into starts from.
    fn selected_connectable(&self) -> Option<Id> {
        let m = &self.session.model;
        match self.selection.as_slice() {
            &[id] => match m.elements.get(id) {
                Some(Element::Component(c)) if c.fitting.is_none() => {
                    m.component_connectors(c).iter().any(|(v, ..)| v.kind.carrier().is_some()).then_some(id)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Show Disconnects, a button that turns the marks on and off.
    pub(crate) fn show_disconnects_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Show Disconnects: mark every open end of the pipes, ducts, cable trays and conduits in the plan");
        if big_button(ui, Icon::Check, "Show Disconnects", self.routing.show_disconnects, tip).clicked() {
            self.routing.show_disconnects = !self.routing.show_disconnects;
        }
    }

    /// Revit's Modify | Pipes (and Ducts, Cable Trays, Conduits) panel for the selection: Connect Into from a fixture,
    /// Cap Open Ends, Reapply Type, Change Slope, Routing Preferences and Show Disconnects.
    pub(crate) fn routing_panel(&mut self, ui: &mut Ui) {
        if self.tool != Tool::Modify && !matches!(self.tool, Tool::ConnectInto(_)) || self.routing.layout.is_some() {
            return;
        }
        let runs = self.selected_routed();
        let layout = self.selected_layout_ids();
        let fixture = self.selected_connectable();
        let fittings: Vec<Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Component(c)) if c.fitting.is_some()))
            .collect();
        if runs.is_empty() && fixture.is_none() && fittings.is_empty() && layout.is_empty() {
            return;
        }
        // It yields its room first, so a narrow ribbon keeps the Modify panel's tools (Rotate, Move…) in sight.
        crate::ribbon::yielding(ui, msg!("Routing"), |ui| {
            if let Some(from) = fixture {
                let tip =
                    msg!("Connect Into: click a pipe, duct, cable tray or conduit to join the selected component's connector into it");
                if big_button(ui, Icon::Connector, "Connect Into", matches!(self.tool, Tool::ConnectInto(_)), tip).clicked() {
                    self.set_tool(Tool::ConnectInto(from));
                }
            }
            if !layout.is_empty() {
                self.generate_layout_button(ui, &layout);
            }
            if !runs.is_empty() {
                let ids: Vec<Id> = runs.iter().map(|(id, _)| *id).collect();
                let tip = msg!("Cap Open Ends: a cap on each open end of the selected runs");
                if big_button(ui, Icon::Fitting, "Cap Open Ends", false, tip).clicked() {
                    self.run("cap_open_ends", json!({"ids": ids}));
                }
                let tip = msg!("Reapply Type: the fittings of the selected runs chosen again by their types' routing preferences");
                if big_button(ui, Icon::Reload, "Reapply Type", false, tip).clicked() {
                    self.run("fittings", json!({"ids": ids, "reapply": true}));
                }
                let pipes: Vec<Id> = runs.iter().filter(|(_, c)| *c == Carrier::Pipe).map(|(id, _)| *id).collect();
                if !pipes.is_empty() {
                    let tip =
                        msg!("Change Slope: the selected pipes re-graded to fall at the slope typed in the Options Bar, toward the lowest");
                    if big_button(ui, Icon::SpotSlope, "Change Slope", false, tip).clicked() {
                        self.change_slope(&pipes);
                    }
                }
                if let [(id, c)] = runs.as_slice() {
                    let tip = msg!("Routing Preferences: the segments and the fittings of the selected run's type, in order of priority");
                    if big_button(ui, Icon::TypeProperties, "Routing Preferences", self.routing.prefs.is_some(), tip).clicked() {
                        let name = self.session.model.elements.get(*id).and_then(|e| e.run().map(|r| r.type_name.clone()));
                        if let Some(name) = name {
                            self.open_routing_preferences(c.category(), &name);
                        }
                    }
                }
            }
            if !runs.is_empty() || !fittings.is_empty() {
                self.show_disconnects_button(ui);
            }
        });
    }

    /// The pipes selected with Modify: whose slope the Options Bar sets.
    pub(crate) fn pipes_to_slope(&self) -> Vec<Id> {
        if self.tool != Tool::Modify {
            return Vec::new();
        }
        self.selected_routed().into_iter().filter(|(_, c)| *c == Carrier::Pipe).map(|(id, _)| id).collect()
    }

    /// The Options Bar with pipes selected: the slope Change Slope gives them, Enter in it doing it too.
    pub(crate) fn slope_options(&mut self, ui: &mut Ui) {
        let pipes = self.pipes_to_slope();
        if pipes.is_empty() {
            return;
        }
        let l = ui.label(t("Slope:"));
        let field = ui.add(TextEdit::singleline(&mut self.routing.slope).desired_width(56.0).hint_text("%")).labelled_by(l.id);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button(t(msg!("Apply Slope"))).on_hover_text(t(SLOPE_TIP)).clicked() || enter {
            self.change_slope(&pipes);
        }
    }

    fn change_slope(&mut self, pipes: &[Id]) {
        match self.routing.slope_typed() {
            Ok(Some(percent)) => {
                self.run("slope", json!({"ids": pipes, "percent": percent}));
            }
            _ => {
                let text = t(msg!("Change Slope: type the slope in per cent in the Options Bar first")).into();
                self.status = Status { text, error: true, folders: Vec::new() };
            }
        }
    }

    /// A click of Connect Into on the plan: `hovered`, a run, joined from component `from`.
    pub(crate) fn connect_into_click(&mut self, from: Id, hovered: Option<Id>) {
        let m = &self.session.model;
        let Some(to) = hovered.filter(|id| m.elements.get(*id).and_then(bimcraft_core::routing::preference::routed).is_some()) else {
            self.status =
                Status { text: t("Connect Into: click a pipe, duct, cable tray or conduit").into(), error: true, folders: Vec::new() };
            return;
        };
        if self.run("connect", json!({"from": {"id": from}, "to": {"id": to}})).is_some() {
            self.tool = Tool::Modify;
        }
    }

    /// Routing Preferences on run type `name` of `category`.
    pub(crate) fn open_routing_preferences(&mut self, category: &str, name: &str) {
        let Some(category) = Carrier::of(category).map(Carrier::category) else { return };
        self.routing.prefs = PrefsDialog::new(&self.session.model, category, name);
    }

    pub(crate) fn routing_preferences_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.routing.prefs.take() else { return };
        let m = Arc::clone(&self.session.model);
        let (mut ok, mut cancel, mut standard) = (false, false, false);
        let title = tf("Routing Preferences: {}", &[&d.name]);
        let r = Modal::new(UiId::unique("routing-preferences"), title).icon(crate::icons::Icon::Pipe).width(620.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (key, label) in GROUPS {
                        let label = if key == "segments" && d.pref.carrier != Carrier::Pipe { msg!("Segments") } else { label };
                        if ui.selectable_label(d.group == key, t(label)).clicked() {
                            d.group = key;
                            d.row = None;
                        }
                    }
                });
                ui.separator();
                let segs: Vec<String> = m.segments(d.pref.carrier).keys().cloned().collect();
                let g = d.group;
                let families = d.families(&m, g);
                egui::Grid::new("routing-rows").striped(true).num_columns(5).show(ui, |ui| {
                    ui.label(RichText::new("#").strong());
                    ui.label(RichText::new(t(if g == "segments" { "Segment" } else { "Family" })).strong());
                    ui.label(RichText::new(t(if g == "segments" { "" } else { "Type" })).strong());
                    ui.label(RichText::new(t("Min")).strong());
                    ui.label(RichText::new(t("Max")).strong());
                    ui.end_row();
                    let n = d.len();
                    for i in 0..n {
                        if ui.selectable_label(d.row == Some(i), format!("{}", i + 1)).clicked() {
                            d.row = Some(i);
                        }
                        if g == "segments" {
                            let r = &mut d.pref.segments[i];
                            ComboBox::from_id_salt(("routing-seg", i)).selected_text(r.segment.clone()).width(200.0).show_ui(ui, |ui| {
                                for s in &segs {
                                    ui.selectable_value(&mut r.segment, s.clone(), s);
                                }
                            });
                            ui.label("");
                            let (mut lo, mut hi) = (bound_text(r.min), bound_text(r.max));
                            if ui.add(TextEdit::singleline(&mut lo).desired_width(56.0).hint_text(t("All"))).changed() {
                                r.min = bound(&lo);
                            }
                            if ui.add(TextEdit::singleline(&mut hi).desired_width(56.0).hint_text(t("All"))).changed() {
                                r.max = bound(&hi);
                            }
                        } else if let Some(rules) = d.rules(g) {
                            let r = &mut rules[i];
                            ComboBox::from_id_salt(("routing-family", i)).selected_text(r.family.clone()).width(200.0).show_ui(ui, |ui| {
                                for f in &families {
                                    if ui.selectable_label(&r.family == f, f).clicked() {
                                        r.family = f.clone();
                                        r.type_name = None;
                                    }
                                }
                            });
                            let types: Vec<String> =
                                m.families.get(&r.family).map(|f| f.types.keys().cloned().collect()).unwrap_or_default();
                            let shown = r.type_name.clone().unwrap_or_else(|| t("Any").to_string());
                            ComboBox::from_id_salt(("routing-type", i)).selected_text(shown).width(110.0).show_ui(ui, |ui| {
                                if ui.selectable_label(r.type_name.is_none(), t("Any")).clicked() {
                                    r.type_name = None;
                                }
                                for ty in &types {
                                    if ui.selectable_label(r.type_name.as_deref() == Some(ty), ty).clicked() {
                                        r.type_name = Some(ty.clone());
                                    }
                                }
                            });
                            let (mut lo, mut hi) = (bound_text(r.min), bound_text(r.max));
                            if ui.add(TextEdit::singleline(&mut lo).desired_width(56.0).hint_text(t("All"))).changed() {
                                r.min = bound(&lo);
                            }
                            if ui.add(TextEdit::singleline(&mut hi).desired_width(56.0).hint_text(t("All"))).changed() {
                                r.max = bound(&hi);
                            }
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(t("Add Row")).clicked() {
                        d.add_row(&m);
                    }
                    if ui.add_enabled(d.row.is_some(), Button::new(t("Remove Row"))).clicked() {
                        d.remove_row();
                    }
                    if ui.add_enabled(d.row.is_some_and(|i| i > 0), Button::new(t("Move Up"))).clicked() {
                        d.shift(true);
                    }
                    let last = d.len().saturating_sub(1);
                    if ui.add_enabled(d.row.is_some_and(|i| i < last), Button::new(t("Move Down"))).clicked() {
                        d.shift(false);
                    }
                    let tip = msg!("Standard Fittings: every standard fitting of the carrier loaded and set for the type, at once");
                    standard = ui.button(t(msg!("Standard Fittings"))).on_hover_text(t(tip)).clicked();
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Preferred Junction Type:"));
                    let now = d.pref.preferred_junction;
                    let name = |j: Junction| match j {
                        Junction::Tee => t("Tee"),
                        Junction::Wye => t("Wye"),
                        Junction::Tap => t("Tap"),
                    };
                    ComboBox::from_id_salt("routing-junction")
                        .selected_text(name(now))
                        .show_ui(ui, |ui| {
                            for j in [Junction::Tee, Junction::Wye, Junction::Tap] {
                                ui.selectable_value(&mut d.pref.preferred_junction, j, name(j));
                            }
                        })
                        .response
                        .labelled_by(l.id);
                });
                ui.label(
                    RichText::new(t("Each group's rows are tried from the top; the first that fits is used.")).color(pal().muted).small(),
                );
                if let Some(e) = &d.error {
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let size = vec2(76.0, 0.0);
                    cancel = ui.add(Button::new(t("Cancel")).min_size(size)).clicked();
                    ok = ui.add(crate::popup::primary(t("OK")).min_size(size)).clicked();
                });
            });
        });
        if standard {
            if self.run("type", json!({"category": d.category, "name": d.name, "routing": "standard"})).is_some()
                && let Some(fresh) = PrefsDialog::new(&self.session.model, d.category, &d.name)
            {
                self.routing.prefs = Some(PrefsDialog { group: d.group, ..fresh });
                return;
            }
            d.error = Some(std::mem::take(&mut self.status).text);
        }
        if ok {
            let routing = serde_json::to_value(&d.pref).unwrap_or(Value::Null);
            if self.run("type", json!({"category": d.category, "name": d.name, "routing": routing})).is_some() {
                return;
            }
            d.error = Some(std::mem::take(&mut self.status).text);
            self.routing.prefs = Some(d);
        } else if !(cancel || r.should_close()) {
            self.routing.prefs = Some(d);
        }
    }
}
