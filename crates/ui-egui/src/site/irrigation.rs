//! The Irrigation tab: the Irrigation Pipe tool (IP) and its Options Bar's Follow Ground and Depth, which lay a pipe under the
//! toposolid it is drawn over, and the Sprinkler tool (SK), the Component tool placing a head with the Radius, Arc and Start
//! Angle of its Options Bar, the Valve tool (VI), the same with a zone's name, a depth and a size, the sources, and the colours a
//! view draws its irrigation in ([irrigation](../../../../docs/areas/irrigation.md#the-desktop)).

use bimcraft_core::codes::Discipline;
use bimcraft_core::family::Category;
use bimcraft_core::geom::P2;
use bimcraft_core::graphics::graphics_of;
use bimcraft_core::irrigation::colours::By;
use bimcraft_core::irrigation::commands::box_options;
use bimcraft_core::irrigation::{boxes, head, starters, symbol, zones};
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tc, tf};
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, big_button, panel, ribbon};

/// The Irrigation Pipe tool's Options Bar: whether a pipe follows the ground, and how deep its top lies, as typed.
pub(crate) struct IrrigationOptions {
    pub(crate) follow: bool,
    pub(crate) depth: String,
    /// A new sprinkler's throw (blank: its type's greatest), arc and where the arc starts, as typed.
    pub(crate) radius: String,
    pub(crate) arc: String,
    pub(crate) start: String,
    /// What a new zone valve's zone is called, as typed.
    pub(crate) zone: String,
    /// Whether a new valve takes the size of the pipe it goes on, not the type picked.
    pub(crate) as_pipe: bool,
    /// How many zone valves a new valve box gets, and whether it is of the smallest type they fit in, not the one picked.
    pub(crate) valves: usize,
    pub(crate) fit_box: bool,
    /// Whether they branch off both sides of its manifold, and how deep it is, as typed.
    pub(crate) branching: bool,
    pub(crate) box_depth: String,
    /// The Box Depth being typed for the box selected, and which box that is.
    typed_depth: Option<(Id, String)>,
}

impl Default for IrrigationOptions {
    fn default() -> Self {
        let none = String::new;
        IrrigationOptions {
            follow: true,
            depth: "300".into(),
            radius: none(),
            arc: none(),
            start: none(),
            zone: none(),
            as_pipe: true,
            valves: 3,
            fit_box: true,
            branching: false,
            box_depth: none(),
            typed_depth: None,
        }
    }
}

/// A list `width` points wide, labelled by `label`, of `names` with `now` picked: the name picked in it. An Options Bar's stays one
/// row high, which a list as wide as its panel wouldn't.
fn list(ui: &mut Ui, id: &str, label: egui::Id, width: f32, now: &str, names: &[String]) -> Option<String> {
    let mut picked = None;
    let r = egui::ComboBox::from_id_salt(id).selected_text(now).width(width).show_ui(ui, |ui| {
        for n in names {
            if ui.selectable_label(n == now, n).clicked() {
                picked = Some(n.clone());
            }
        }
    });
    r.response.labelled_by(label);
    picked
}

/// What Box Depth says.
const DEEP: &str = msg!("How deep the box is, from its lid to its foot. Blank, 150 mm under its pipes");

/// The number of valves of a box.
fn valves_field(ui: &mut Ui, valves: &mut usize) -> egui::Response {
    let l = ui.label(t("Valves:"));
    ui.add(egui::DragValue::new(valves).range(0..=boxes::MOST).speed(0.1))
        .labelled_by(l.id)
        .on_hover_text(t("How many zone valves stand in the box, each with an outlet of its own to draw its zone's pipe from"))
}

/// How the valves of a box stand along its manifold.
fn layout_field(ui: &mut Ui, id: &str, branching: &mut bool) {
    let l = ui.label(t("Layout:"));
    let names = [tc("valve box", "In a Row").to_string(), tc("valve box", "Branching").to_string()];
    if let Some(n) = list(ui, id, l.id, 100.0, &names[usize::from(*branching)], &names) {
        *branching = n == names[1];
    }
}

impl BimApp {
    /// The Irrigation tab: its pipes, and the segments and systems they are of, the plumbing code's sections.
    pub(crate) fn irrigation_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("Pipes"), |ui| {
            let pipe = (
                Icon::Pipe,
                "Irrigation Pipe",
                msg!(
                    "Irrigation Pipe (IP): click its start and its end; a chain of clicks makes a pipe for each step. With Follow Ground on, it lies under the toposolid it is drawn over, as deep as the Options Bar says"
                ),
                Tool::Run(bimcraft_core::irrigation::PIPE, None),
            );
            self.buttons(ui, &[pipe]);
            let tip = msg!(
                "Irrigation Settings: the drip lines, the sprinkler heads and their symbols, and the pipe segments and systems, in the plumbing code of Manage > Building Codes"
            );
            self.settings_button(
                ui,
                Icon::Pipe,
                "Irrigation Settings",
                tip,
                Discipline::Plumbing,
                &[
                    "drip_lines",
                    "sprinkler_heads",
                    "irrigation_symbols",
                    "irrigation_limits",
                    "irrigation_water",
                    "pipe_segments",
                    "pipe_systems",
                ],
            );
            self.show_disconnects_button(ui);
        });
        panel(ui, msg!("Sprinklers"), |ui| {
            self.sprinkler_button(ui);
            self.coverage_button(ui);
        });
        panel(ui, msg!("Zones"), |ui| {
            self.source_button(ui);
            self.valve_button(ui);
            self.irrigation_colors_button(ui);
            self.irrigation_check_button(ui);
        });
    }

    /// Water Source: the pumps and the taps of the project, to place as components are.
    fn source_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Water Source: a pump or a mains tap that feeds the irrigation, placed with the Component tool. Its Available Flow and Available Pressure, in Properties, are what the zones are checked against"
        );
        let r = big_button(ui, Icon::Equipment, "Water Source", false, tip);
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (family, ty) in self.types_of(zones::is_source) {
                    if ui.button(format!("{family}: {ty}")).clicked() {
                        picked = Some((family, ty));
                    }
                }
            });
        });
        if let Some(picked) = picked {
            self.set_tool(Tool::Component);
            self.component = Some(picked);
        }
    }

    /// The Valve tool, and under it each of the project's irrigation valves.
    fn valve_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Irrigation Valve (VI): click an irrigation pipe to put a valve in it, or the ground for a valve box or a quick coupler. A zone valve's zone is what its water reaches; name it on the Options Bar"
        );
        let r = big_button(ui, Icon::Accessory, "Irrigation Valve", self.placing_valve(), tip);
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            for family in self.valve_families() {
                if ui.button(&family).clicked() {
                    picked = Some(family);
                }
            }
        });
        if let Some(family) = picked {
            self.place_valve(family);
        }
    }

    /// Irrigation Colors: what the view on screen colours its irrigation by, and the legend of it.
    fn irrigation_colors_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Irrigation Colors: draws this view's pipes, sprinklers and valves in a color for each zone, valve, size or step of flow, and places the legend that says which is which"
        );
        let view = self.annotation_view();
        let now = view.and_then(|v| graphics_of(&self.session.model, v)).and_then(|g| g.irrigation_colors);
        let r = ui.add_enabled_ui(view.is_some(), |ui| big_button(ui, Icon::Paint, "Irrigation Colors", now.is_some(), tip)).inner;
        let r = r.on_disabled_hover_text(t("Open a plan first"));
        let (mut picked, mut legend) = (None, false);
        ribbon::choices(ui, &r, false, |ui| {
            let by = |by: Option<By>| match by {
                None => t("By System"),
                Some(By::Zone) => t("By Zone"),
                Some(By::Valve) => t("By Valve"),
                Some(By::Size) => t("By Size"),
                Some(By::Flow) => t("By Flow"),
            };
            for each in std::iter::once(None).chain(By::ALL.into_iter().map(Some)) {
                if ui.selectable_label(now == each, by(each)).clicked() {
                    picked = Some(each);
                }
            }
            ui.separator();
            let why = t("Color the irrigation first");
            legend = ui.add_enabled(now.is_some(), egui::Button::new(t("Colors Legend"))).on_disabled_hover_text(why).clicked();
        });
        if let (Some(by), Some(view)) = (picked, view) {
            self.run("graphics", json!({"view": view, "irrigation_colors": by}));
        }
        if legend {
            self.set_tool(Tool::IrrigationLegend);
        }
    }

    /// The Colors Legend's click: the legend, its top left there.
    pub(crate) fn irrigation_legend_click(&mut self, view: Id, p: P2) {
        self.tool = Tool::Modify;
        if let Some(made) = self.run("legend", json!({"view": view, "at": [p.0, p.1], "kind": bimcraft_core::irrigation::colours::LEGEND}))
        {
            self.selection = made["id"].as_u64().into_iter().collect();
        }
    }

    /// The families of irrigation valves, by name.
    fn valve_families(&self) -> Vec<String> {
        let valves = self.session.model.families.iter().filter(|(_, f)| f.category == Category::IrrigationValve);
        valves.map(|(n, _)| n.clone()).collect()
    }

    /// Whether what the Component tool places is an irrigation valve.
    pub(crate) fn placing_valve(&self) -> bool {
        let valve = |f: &String| self.session.model.families.get(f).is_some_and(|f| f.category == Category::IrrigationValve);
        self.tool == Tool::Component && self.placing().is_some_and(|(f, _)| valve(&f))
    }

    fn place_valve(&mut self, family: String) {
        let Some(ty) = self.session.model.families.get(&family).and_then(|f| f.types.keys().next().cloned()) else { return };
        self.set_tool(Tool::Component);
        self.component = Some((family, ty));
        self.site.irrigation.as_pipe = true;
    }

    /// The Valve tool: the valve placed last, else a zone valve.
    pub(crate) fn start_valve(&mut self) {
        let m = &self.session.model;
        let is = |f: &str, kind: Option<&str>| {
            m.families.get(f).is_some_and(|x| x.category == Category::IrrigationValve && (kind.is_none() || x.kind.as_deref() == kind))
        };
        let last = self.component.as_ref().map(|(f, _)| f.clone()).filter(|f| is(f, None));
        let families = self.valve_families();
        match last.or_else(|| families.iter().find(|f| is(f, Some("zone_valve"))).cloned()).or_else(|| families.first().cloned()) {
            Some(family) => self.place_valve(family),
            None => {
                let text = t("The project has no irrigation valve family: load one first.").into();
                self.status = Status { text, error: true, folders: Vec::new() };
            }
        }
    }

    /// The Options Bar while a valve is placed: which, its size, its zone and how deep its pipe lies where it goes on none.
    pub(crate) fn valve_options(&mut self, ui: &mut Ui) {
        let Some((family, ty)) = self.placing() else { return };
        let Some(f) = self.session.model.families.get(&family) else { return };
        let (zoned, through) = (f.kind.as_deref() == Some("zone_valve"), zones::goes_through(f));
        let types: Vec<String> = f.types.keys().cloned().collect();
        let families = self.valve_families();
        let l = ui.label(t("Valve:"));
        if let Some(n) = list(ui, "irrigation-valve", l.id, 170.0, &family, &families) {
            self.place_valve(n);
            return;
        }
        // The first of the sizes: a valve's its pipe's, a box's the smallest the valves it gets fit in.
        let boxed = box_options(f);
        let own = match boxed {
            Some(_) => Some((t("To Hold Its Valves").to_string(), self.site.irrigation.fit_box)),
            None => through.then(|| (t("As Its Pipe").to_string(), self.site.irrigation.as_pipe)),
        };
        let now = own.as_ref().filter(|(_, on)| *on).map_or(ty, |(n, _)| n.clone());
        let names: Vec<String> = own.iter().map(|(n, _)| n.clone()).chain(types).collect();
        let l = ui.label(t("Size:"));
        if let Some(n) = list(ui, "irrigation-valve-size", l.id, 130.0, &now, &names) {
            let first = own.is_some_and(|(own, _)| own == n);
            if boxed.is_some() {
                self.site.irrigation.fit_box = first;
            } else {
                self.site.irrigation.as_pipe = first;
            }
            if !first {
                self.component = Some((family, n));
            }
        }
        if let Some(branches) = boxed {
            let o = &mut self.site.irrigation;
            valves_field(ui, &mut o.valves);
            if branches {
                layout_field(ui, "irrigation-box-layout", &mut o.branching);
                let l = ui.label(t("Box Depth:"));
                let hint = self.session.model.units.name();
                ui.add(TextEdit::singleline(&mut o.box_depth).desired_width(56.0).hint_text(hint)).labelled_by(l.id).on_hover_text(t(DEEP));
            }
        }
        if zoned {
            let l = ui.label(t("Zone:"));
            ui.add(TextEdit::singleline(&mut self.site.irrigation.zone).desired_width(90.0))
                .labelled_by(l.id)
                .on_hover_text(t("What the zone it feeds is called. Blank names it by the valve"));
        }
        let hint = self.session.model.units.name();
        let l = ui.label(t("Depth:"));
        ui.add(TextEdit::singleline(&mut self.site.irrigation.depth).desired_width(56.0).hint_text(hint))
            .labelled_by(l.id)
            .on_hover_text(t("How deep its pipe lies. On a pipe, the pipe's own depth is taken"));
    }

    /// `component`'s `params` as `valve`'s, with what the Options Bar says. None, with the status saying so, where a box can't be
    /// read.
    pub(crate) fn valve_params(&mut self, params: Value) -> Option<Value> {
        let family = params["family"].as_str().and_then(|f| self.session.model.families.get(f))?;
        let (zoned, through) = (family.kind.as_deref() == Some("zone_valve"), zones::goes_through(family));
        let o = &self.site.irrigation;
        let mut out = json!({"family": params["family"], "at": params["at"], "angle": params["angle"]});
        for key in ["level", "host"] {
            if let Some(v) = params.get(key) {
                out[key] = v.clone();
            }
        }
        let boxed = family.kind.as_deref() == Some("valve_box");
        if !(through && o.as_pipe || boxed && o.fit_box) {
            out["type"] = params["type"].clone();
        }
        if boxed {
            out["zones"] = json!(o.valves);
            if box_options(family) == Some(true) {
                out["branching"] = json!(o.branching);
                let text = o.box_depth.trim();
                if !text.is_empty() {
                    let Some(d) = self.session.model.units.parse(text) else {
                        self.status = Status { text: tf("Box Depth: `{}` is not a length", &[text]), error: true, folders: Vec::new() };
                        return None;
                    };
                    out["box_depth"] = json!(d);
                }
            }
        }
        if zoned && !o.zone.trim().is_empty() {
            out["zone"] = json!(o.zone.trim());
        }
        let text = o.depth.trim();
        if !text.is_empty() {
            let Some(d) = self.session.model.units.parse(text) else {
                self.status = Status { text: tf("Depth: `{}` is not a length", &[text]), error: true, folders: Vec::new() };
                return None;
            };
            out["depth"] = json!(d);
        }
        // Over a valve box, or its symbol, it is the box's next, turned and as deep as the box says.
        let at = params["at"].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
        if zoned
            && let Some(id) = at.and_then(|q| self.box_symbol(q))
            && let Some(o) = out.as_object_mut()
        {
            o.insert("box".into(), json!(id));
            o.retain(|k, _| !matches!(k.as_str(), "angle" | "depth" | "level" | "host"));
        }
        Some(out)
    }

    /// The valve box at `q` of the plan on screen, by its symbol there or itself; none on a pipe, which a valve parts.
    pub(crate) fn box_symbol(&self, q: P2) -> Option<Id> {
        let (m, key) = (&self.session.model, self.plan_key()?);
        if bimcraft_core::irrigation::commands::on_pipe(m, q) {
            return None;
        }
        let n = bimcraft_core::graphics::scale_of(m, key);
        bimcraft_core::irrigation::symbol::box_under(m, key, n, q).or_else(|| boxes::over(m, q).map(|(id, _)| id))
    }

    /// What a valve box of `family` being placed is given: its number of valves and how they stand; nothing for another family.
    pub(crate) fn box_params(&self, family: &str) -> std::collections::BTreeMap<String, Value> {
        let o = &self.site.irrigation;
        match self.session.model.families.get(family).and_then(box_options) {
            Some(true) => [(zones::CAPACITY.into(), json!(o.valves as f64)), (starters::BRANCHING.into(), json!(o.branching))].into(),
            _ => Default::default(),
        }
    }

    /// The valve box selected alone, with Modify, of a family whose boxes have a number of valves of their own.
    pub(crate) fn box_selected(&self) -> Option<Id> {
        let (Tool::Modify, &[id]) = (&self.tool, self.selection.as_slice()) else { return None };
        let m = &self.session.model;
        let Some(Element::Component(c)) = m.elements.get(id) else { return None };
        m.families.get(&c.family).and_then(box_options).filter(|own| *own).map(|_| id)
    }

    /// The Options Bar with a valve box selected: its valves, how they stand and how deep it is, each changed there; the size it
    /// is built at, which its symbol isn't drawn at; and what doesn't fit in it.
    pub(crate) fn box_options(&mut self, ui: &mut Ui) {
        let Some(id) = self.box_selected() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let m = &*model;
        let Some(Element::Component(c)) = m.elements.get(id) else { return };
        let Some(frame) = boxes::Frame::of(m, c) else { return };
        let mut change = None;
        let mut valves = frame.count;
        // Typed or dragged, once it is done: each change is a step of Undo.
        let kept = ui.make_persistent_id(("irrigation-box-valves", id));
        if let Some(n) = ui.data(|d| d.get_temp::<usize>(kept)) {
            valves = n;
        }
        let r = valves_field(ui, &mut valves);
        if r.dragged() || r.has_focus() {
            ui.data_mut(|d| d.insert_temp(kept, valves));
        } else {
            ui.data_mut(|d| d.remove::<usize>(kept));
            if valves != frame.count {
                change = Some((zones::CAPACITY, json!(valves as f64)));
            }
        }
        let mut branching = frame.branching;
        layout_field(ui, "irrigation-box-layout", &mut branching);
        if branching != frame.branching {
            change = Some((starters::BRANCHING, json!(branching)));
        }
        let l = ui.label(t("Box Depth:"));
        let deep = boxes::depth(m, id).unwrap_or(0.0);
        let mut text = match &self.site.irrigation.typed_depth {
            Some((of, typed)) if *of == id => typed.clone(),
            _ => m.length(deep),
        };
        let field = ui.add(TextEdit::singleline(&mut text).desired_width(64.0)).labelled_by(l.id).on_hover_text(t(DEEP));
        if field.has_focus() {
            self.site.irrigation.typed_depth = Some((id, text));
        } else if field.lost_focus() {
            self.site.irrigation.typed_depth = None;
            match m.units.parse(text.trim()) {
                Some(d) if (d - deep).abs() > 1e-6 && text != m.length(deep) => change = Some((starters::BOX_DEPTH, json!(d))),
                Some(_) => {}
                None => {
                    let text = tf("Box Depth: `{}` is not a length", &[text.trim()]);
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
        } else {
            self.site.irrigation.typed_depth = None;
        }
        let size = [m.length(2.0 * frame.half.0), m.length(2.0 * frame.half.1)];
        ui.label(tf("Built {} by {}. Its symbol in plan is not to scale", &[&size[0], &size[1]]))
            .on_hover_text(t("The plan draws every valve large enough to read, whatever the box's size, which its type gives"));
        for why in boxes::tight(m, id) {
            ui.colored_label(pal().error, tf("Doesn't fit: {}", &[&why]));
        }
        if let Some((name, value)) = change {
            self.run("modify", json!({"id": id, "params": {name: value}}));
        }
    }

    /// The project's types of the families `is` picks, by family.
    fn types_of(&self, is: impl Fn(&bimcraft_core::family::Family) -> bool) -> Vec<(String, String)> {
        let families = self.session.model.families.iter().filter(|(_, f)| is(f));
        families.flat_map(|(n, f)| f.types.keys().map(move |ty| (n.clone(), ty.clone()))).collect()
    }

    /// The Sprinkler tool, and under it every sprinkler type of the project to place.
    fn sprinkler_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Sprinkler (SK): a head placed where you click, standing on the toposolid or the floor there. Radius, Arc and Start Angle on the Options Bar say what it waters"
        );
        let on = self.placing_sprinkler();
        let r = big_button(ui, Icon::Sprinkler, "Sprinkler", on, tip);
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (family, ty) in self.sprinkler_types() {
                    if ui.button(format!("{family}: {ty}")).clicked() {
                        picked = Some((family, ty));
                    }
                }
            });
        });
        if let Some((family, ty)) = picked {
            self.place_sprinkler(family, ty);
        }
    }

    /// Show Coverage: the hatch over what each sprinkler wets, on or off in the view on screen.
    fn coverage_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Show Coverage: hatches what each sprinkler waters in this view, so the ground left dry shows");
        let view = self.annotation_view();
        let on = view
            .and_then(|v| graphics_of(&self.session.model, v))
            .is_some_and(|g| !g.resolved(&self.session.model).hides(symbol::COVERAGE));
        let r = ui.add_enabled_ui(view.is_some(), |ui| big_button(ui, Icon::PlantingArea, "Show Coverage", on, tip)).inner;
        if r.on_disabled_hover_text(t("Open a plan first")).clicked()
            && let Some(view) = view
        {
            self.run("graphics", json!({"view": view, if on { "hide" } else { "show" }: [symbol::COVERAGE]}));
        }
    }

    /// The project's sprinkler types, by family.
    fn sprinkler_types(&self) -> Vec<(String, String)> {
        self.types_of(|f| f.category == Category::IrrigationSprinkler)
    }

    /// Whether what the Component tool places is a sprinkler.
    pub(crate) fn placing_sprinkler(&self) -> bool {
        self.tool == Tool::Component && self.placing().is_some_and(|(f, _)| self.session.model.families.get(&f).is_some_and(head::throws))
    }

    fn place_sprinkler(&mut self, family: String, ty: String) {
        self.set_tool(Tool::Component);
        self.component = Some((family, ty));
    }

    /// The Sprinkler tool: the head placed last, else the one the `sprinkler` command takes unasked.
    pub(crate) fn start_sprinkler(&mut self) {
        let m = &self.session.model;
        let last = self.component.clone().filter(|(f, ty)| m.families.get(f).is_some_and(|f| head::throws(f) && f.types.contains_key(ty)));
        match last.or_else(|| bimcraft_core::irrigation::commands::usual(m)) {
            Some((family, ty)) => self.place_sprinkler(family, ty),
            None => {
                self.status =
                    Status { text: t("The project has no sprinkler family: load one first.").into(), error: true, folders: Vec::new() };
            }
        }
    }

    /// The Options Bar while a sprinkler is placed: its type, and what it waters.
    pub(crate) fn sprinkler_options(&mut self, ui: &mut Ui) {
        let Some(now) = self.placing() else { return };
        let l = ui.label(t("Sprinkler:"));
        let mut picked = None;
        let r =
            egui::ComboBox::from_id_salt("sprinkler-type").selected_text(format!("{}: {}", now.0, now.1)).width(220.0).show_ui(ui, |ui| {
                for (f, ty) in self.sprinkler_types() {
                    if ui.selectable_label((&f, &ty) == (&now.0, &now.1), format!("{f}: {ty}")).clicked() {
                        picked = Some((f, ty));
                    }
                }
            });
        r.response.labelled_by(l.id);
        let units = self.session.model.units;
        let most = self.session.model.families.get(&now.0).and_then(|f| f.types.get(&now.1)?.get(head::MAX_RADIUS)?.as_f64());
        if let Some(picked) = picked {
            self.component = Some(picked);
        }
        let o = &mut self.site.irrigation;
        let l = ui.label(t("Radius:"));
        ui.add(TextEdit::singleline(&mut o.radius).desired_width(56.0).hint_text(most.map_or(String::new(), |r| units.length(r))))
            .labelled_by(l.id)
            .on_hover_text(t("How far it throws. Blank is as far as its type can"));
        let l = ui.label(t("Arc:"));
        ui.add(TextEdit::singleline(&mut o.arc).desired_width(40.0).hint_text("360°"))
            .labelled_by(l.id)
            .on_hover_text(t("The part of the circle it waters, in degrees. Blank is all of it"));
        let l = ui.label(t("Start Angle:"));
        ui.add(TextEdit::singleline(&mut o.start).desired_width(40.0).hint_text("0°"))
            .labelled_by(l.id)
            .on_hover_text(t("Where its arc starts, in degrees counter-clockwise from east; the arc goes on counter-clockwise"));
    }

    /// `component`'s `params` as `sprinkler`'s, with what the Options Bar says, the ghost's turn added to its Start Angle.
    /// None, with the status saying so, where a box can't be read.
    pub(crate) fn sprinkler_params(&mut self, params: Value) -> Option<Value> {
        let o = &self.site.irrigation;
        let degrees = |text: &str| text.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok().filter(|a| a.is_finite());
        let mut out = json!({"family": params["family"], "type": params["type"], "at": params["at"]});
        for key in ["level", "host"] {
            if let Some(v) = params.get(key) {
                out[key] = v.clone();
            }
        }
        let read = [
            ("radius", msg!("Radius: `{}` is not a length"), &o.radius, self.session.model.units.parse(o.radius.trim())),
            ("arc", msg!("Arc: `{}` is not an angle in degrees"), &o.arc, degrees(&o.arc)),
            ("start_angle", msg!("Start Angle: `{}` is not an angle in degrees"), &o.start, degrees(&o.start)),
        ];
        for (key, wrong, text, value) in read {
            match value {
                _ if text.trim().is_empty() => {}
                Some(x) => out[key] = json!(x),
                None => {
                    self.status = Status { text: tf(wrong, &[text.trim()]), error: true, folders: Vec::new() };
                    return None;
                }
            }
        }
        let turn = params["angle"].as_f64().unwrap_or(0.0);
        if turn != 0.0 {
            out["start_angle"] = json!((out["start_angle"].as_f64().unwrap_or(0.0) + turn).rem_euclid(360.0));
        }
        Some(out)
    }

    /// The Irrigation Pipe tool's own part of the Options Bar.
    pub(crate) fn irrigation_options(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.site.irrigation.follow, t("Follow Ground"));
        let hint = self.session.model.units.name();
        ui.add_enabled_ui(self.site.irrigation.follow, |ui| {
            let l = ui.label(t("Depth:"));
            ui.add(TextEdit::singleline(&mut self.site.irrigation.depth).desired_width(56.0).hint_text(hint)).labelled_by(l.id);
        });
    }

    /// How deep under the ground the Options Bar lays an irrigation pipe, mm; none with Follow Ground off. An error where the box
    /// can't be read.
    pub(crate) fn irrigation_depth(&self, m: &Model) -> Result<Option<f64>, String> {
        if !self.site.irrigation.follow {
            return Ok(None);
        }
        let text = self.site.irrigation.depth.trim();
        m.units.parse(text).map(Some).ok_or_else(|| tf("irrigation pipe: `{}` is not a depth", &[text]))
    }
}
