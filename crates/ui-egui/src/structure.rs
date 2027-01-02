//! The Structure tab: Revit's Structure ribbon tab on the engine's beams, structural columns, isolated and wall footings and
//! structural walls and floors. A tool that makes a run takes its category (`Tool::Run`), and one that makes a column or a footing
//! takes its (`Tool::Stand`), so a tab that draws pipes or conduits adds a button and a row to the tables here, not a tool.

use bimcraft_i18n::msg;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Justify, Model, TOL};
use bimcraft_core::{runs_of, stood_of};
use egui::{ComboBox, TextEdit, Ui};
use serde_json::{Value, json};

use crate::DimMode;
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::steel::Page;
use crate::{BimApp, Status, Tool, big_button, panel, ribbon, top_params};

/// The command that makes elements of `category`.
pub(crate) fn command(category: &str) -> &'static str {
    bimcraft_core::command_of(category)
}

/// The title of the contextual tab while the tool is on.
pub(crate) fn title(tool: &Tool) -> Option<&'static str> {
    match tool {
        Tool::Run("beam", _) => Some(msg!("Place Beam")),
        Tool::Run("pipe", _) => Some(msg!("Place Pipe")),
        Tool::Run("duct", _) => Some(msg!("Place Duct")),
        Tool::Run("conduit", _) => Some(msg!("Place Conduit")),
        Tool::Run("cabletray", _) => Some(msg!("Place Cable Tray")),
        Tool::Run("wire", _) => Some(msg!("Place Wire")),
        Tool::Run("downconductor", _) => Some(msg!("Place Down Conductor")),
        Tool::Run("groundconductor", _) => Some(msg!("Place Earthing Conductor")),
        Tool::Run("cable", _) => Some(msg!("Place Cabling")),
        Tool::Run("curb", _) => Some(msg!("Place Curb")),
        Tool::Run("irrigationpipe", _) => Some(msg!("Place Irrigation Pipe")),
        Tool::Run(_, _) => Some(msg!("Place Wall Footing")),
        Tool::Member(_) => Some(msg!("Place Framing Member")),
        Tool::Truss(_) | Tool::TrussRun(_) => Some(msg!("Place Truss")),
        Tool::Stand("structuralcolumn") => Some(msg!("Place Structural Column")),
        Tool::Stand(_) => Some(msg!("Place Isolated Footing")),
        _ => None,
    }
}

/// What the status bar says to do next with a structure tool on.
pub(crate) fn hint(tool: &Tool) -> Option<&'static str> {
    match tool {
        Tool::Run(_, None) => Some(msg!("Click the start of the run: a chain of clicks makes one for each step, Esc ends it.")),
        Tool::Run(_, Some(_)) => Some(msg!("Click the end of the run. Esc stops the chain.")),
        Tool::Member(pl) if pl.start.is_none() => {
            Some(msg!("Click the framing member's start; its role and section are the Options Bar's."))
        }
        Tool::Member(_) => Some(msg!("Click the framing member's end; another click starts the next, Esc ends it.")),
        Tool::Truss(None) => Some(msg!("Click the wall the truss starts on: it takes its shape from the roof over it.")),
        Tool::Truss(Some(_)) => Some(msg!("Click the wall the truss ends on. Esc starts it over.")),
        Tool::TrussRun(_) => Some(msg!("Click where the last truss goes: they stand at the spacing between. Esc starts it over.")),
        Tool::Stand("structuralcolumn") => Some(msg!("Click to place a structural column, as high as the Options Bar says.")),
        Tool::Stand(_) => Some(msg!("Click to place an isolated footing: its top at the Options Bar's offset, as thick as it says.")),
        _ => None,
    }
}

/// Whether two tools are the same button's: the same kind, and of runs and standing things, the same category.
pub(crate) fn same_tool(a: &Tool, b: &Tool) -> bool {
    match (a, b) {
        (Tool::Run(x, _), Tool::Run(y, _)) | (Tool::Stand(x), Tool::Stand(y)) | (Tool::Fixture(x), Tool::Fixture(y)) => x == y,
        // Aligned is its own tool; Linear lays the others.
        (Tool::Dimension(x, _), Tool::Dimension(y, _)) => (*x == DimMode::Aligned) == (*y == DimMode::Aligned),
        (Tool::Round(x, _), Tool::Round(y, _)) => x == y,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

impl BimApp {
    /// Switching to the run tool of `category`: the justification and the offset on the Options Bar are the last that tool had,
    /// or its usual.
    pub(crate) fn keep_run_options(&mut self, category: &'static str) {
        if self.run_loaded == category {
            return;
        }
        let was = (self.run_justify, std::mem::take(&mut self.beam_offset));
        self.run_kept.insert(self.run_loaded, was);
        let zero = self.session.model.length(0.0);
        (self.run_justify, self.beam_offset) =
            self.run_kept.remove(category).unwrap_or_else(|| (bimcraft_core::runs::default_justify(category), zero));
        self.run_loaded = category;
    }

    /// The Structure tab: Revit's Structure panel (a column, a beam, a wall and a floor) and its Foundation panel.
    pub(crate) fn structure_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, "Structure", |ui| {
            let tools: [(Icon, &str, &str, Tool); 2] = [
                (Icon::Column, "Column", msg!("Structural Column (CL): click where it stands"), Tool::Stand("structuralcolumn")),
                (
                    Icon::Beam,
                    "Beam",
                    msg!("Beam (BM): click its start and its end; a chain of clicks makes a beam for each step"),
                    Tool::Run("beam", None),
                ),
            ];
            for (icon, label, tip, tool) in tools {
                if big_button(ui, icon, label, same_tool(&self.tool, &tool), tip).clicked() {
                    self.set_tool(tool);
                }
            }
            let tip = msg!("Wall: Structural: draw walls with the Structural property checked");
            if big_button(ui, Icon::Wall, msg!("Wall: Structural"), matches!(self.tool, Tool::Wall(_)) && self.wall_structural, tip)
                .clicked()
            {
                self.structural_wall();
            }
            let tip = msg!("Floor: Structural (SB): click inside the walls to floor them with a slab that carries load");
            if big_button(ui, Icon::Floor, "Floor: Structural", self.tool == Tool::Floor && self.floor_structural, tip).clicked() {
                self.structural_floor();
            }
        });
        panel(ui, msg!("Reinforcement"), |ui| {
            let tip = msg!("Reinforce (RF): bars by rules for the selected beam, column, footing or floor");
            if big_button(ui, Icon::Rebar, "Reinforce", self.reinforce_dialog.is_some(), tip).clicked() {
                self.open_reinforce();
            }
            let tip = msg!(
                "Detail (DD): the detail drawing of the selected reinforced beams, columns, footings or floors: elevation or plan, tagged bars, sections and steel list"
            );
            if big_button(ui, Icon::Schedule, "Detail", self.detail_dialog.is_some(), tip).clicked() {
                self.open_rebar_detail();
            }
        });
        panel(ui, msg!("Quantities"), |ui| {
            let open = self.steel_dialog.as_ref().map(|d| d.page);
            let tip =
                msg!("Materials (QT): what the beams, columns, footings and floors come to in concrete, formwork and steel, by level");
            if big_button(ui, Icon::Beam, "Materials", open == Some(Page::Materials), tip).clicked() {
                self.open_steel(Page::Materials);
            }
            let tip = msg!(
                "Steel List (BL): every bar's mark, shape, count, length and weight, by level or for the project, as a list or as schedules"
            );
            if big_button(ui, Icon::Schedule, "Steel List", open == Some(Page::List), tip).clicked() {
                self.open_steel(Page::List);
            }
            let tip = msg!("Cut Plan (CU): how many stock bars of the length you type to buy for the bars, and which pieces go in each");
            if big_button(ui, Icon::CutPlan, "Cut Plan", open == Some(Page::Plan), tip).clicked() {
                self.open_steel(Page::Plan);
            }
        });
        panel(ui, msg!("Framing"), |ui| {
            let tip = msg!(
                "Frame: the selected walls, floors and roofs framed, a wall's studs, plates and headers, a floor's joists, rims and trimmers and a roof's rafters and ridge boards worked out from each"
            );
            let r = big_button(ui, Icon::Frame, "Frame", false, tip);
            // Of several framing types, the button drops them down; of one or none, it frames with the project's default. With
            // nothing to frame, it runs at once and says what to select, rather than dropping a list down.
            let types: Vec<String> = self.session.model.types.framing.keys().cloned().collect();
            if types.len() > 1 && !self.selected_hosts().0.is_empty() {
                ribbon::choices(ui, &r, false, |ui| {
                    for name in &types {
                        if ui.button(name).clicked() {
                            self.frame_selection(Some(name));
                        }
                    }
                });
            } else if r.clicked() {
                self.frame_selection(None);
            }
            let tip = msg!("Remove Framing: the selected walls, floors and roofs framed no more; their framing type stays in the project");
            if big_button(ui, Icon::Unframe, "Remove Framing", false, tip).clicked() {
                self.unframe_selection();
            }
            let tip = msg!(
                "Framing System: draw a new system's contour, and Finish lays beams of its type's beam type across it; or change the selected one"
            );
            if big_button(ui, Icon::FramingSystem, "Framing System", self.framing_system_open(), tip).clicked() {
                // A single floor supplies the boundary. Without a host or a system the user draws one.
                let elements = &self.session.model.elements;
                let picked = self.selection.first().and_then(|id| elements.get(*id));
                let floor = self.selection.len() == 1 && matches!(picked, Some(Element::Floor(_)));
                if floor || matches!(picked, Some(Element::FramingSystem(_))) {
                    self.open_framing_system();
                } else {
                    self.new_framing_system();
                }
            }
            let tip = msg!("Truss: click the wall it starts on, then the wall it ends on; its top follows the roof over it");
            if big_button(ui, Icon::Truss, "Truss", matches!(self.tool, Tool::Truss(_) | Tool::TrussRun(_)), tip).clicked() {
                self.set_tool(Tool::Truss(None));
            }
            let tip = msg!(
                "Place Members: make or change framing members by key, as `framing_members` does; the selected member's values are filled in"
            );
            if big_button(ui, Icon::PlaceMember, "Place Members", self.framing_members_open(), tip).clicked() {
                self.open_framing_members();
            }
            let tip = msg!(
                "Members: the selected framed wall's, floor's or roof's members and cut list, a Framing System's members, or a Framing Member's data; Copy takes the tables"
            );
            if big_button(ui, Icon::Schedule, "Members", false, tip).clicked() {
                self.open_framing_info();
            }
        });
        ribbon::kept(ui, msg!("Foundation"), |ui| {
            let tools: [(Icon, &str, &str, Tool); 2] = [
                (Icon::Footing, "Isolated Footing", msg!("Isolated Footing (FI): click where the footing goes"), Tool::Stand("footing")),
                (
                    Icon::WallFooting,
                    "Wall Footing",
                    msg!("Wall Footing (FW): click its start and its end, or a chain of clicks, under a wall"),
                    Tool::Run("stripfooting", None),
                ),
            ];
            for (icon, label, tip, tool) in tools {
                if big_button(ui, icon, label, same_tool(&self.tool, &tool), tip).clicked() {
                    self.set_tool(tool);
                }
            }
        });
    }

    /// The walls, floors and roofs selected: what Frame and Remove Framing act on, and how many of each.
    fn selected_hosts(&self) -> (Vec<Id>, [usize; 3]) {
        let m = &self.session.model;
        let walls = self.selected_walls();
        let of = |floor: bool| -> Vec<Id> {
            let wanted = |e: &Element| if floor { matches!(e, Element::Floor(_)) } else { matches!(e, Element::Roof(_)) };
            self.selection.iter().copied().filter(|id| m.elements.get(*id).is_some_and(wanted)).collect()
        };
        let (floors, roofs) = (of(true), of(false));
        let n = [walls.len(), floors.len(), roofs.len()];
        (walls.into_iter().chain(floors).chain(roofs).collect(), n)
    }

    /// Whether one of `hosts` is of a type with no structure layer to frame, said in the window's words: what to tick, not the
    /// command to run.
    pub(crate) fn refuse_unframed(&mut self, hosts: &[Id]) -> bool {
        let model = std::sync::Arc::clone(&self.session.model);
        let Some(name) = hosts.iter().find_map(|id| bimcraft_core::framing::unframeable_type(&model, *id)) else { return false };
        let text = tf("`{}` has no layer to frame. Click Edit Type and tick Framed on its structure layer.", &[name]);
        self.status = Status { text, error: true, folders: Vec::new() };
        true
    }

    /// Structure > Frame: the selected walls, floors and roofs framed by `ty`, else by the project's default framing type (made
    /// when it has none), as one step.
    pub(crate) fn frame_selection(&mut self, ty: Option<&str>) {
        let (hosts, [walls, floors, roofs]) = self.selected_hosts();
        if hosts.is_empty() {
            self.status = Status { text: t("Select the walls, floors or roofs to frame first.").into(), error: true, folders: Vec::new() };
            return;
        }
        if self.refuse_unframed(&hosts) {
            return;
        }
        let mut p = json!({"ids": hosts});
        if let Some(ty) = ty {
            p["type"] = json!(ty);
        }
        if let Some(done) = self.run("frame", p) {
            let (w, f, r) = (walls.to_string(), floors.to_string(), roofs.to_string());
            let (ty, members) = (done["type"].as_str().unwrap_or_default(), done["members"].as_u64().unwrap_or(0).to_string());
            let mut text = match [walls, floors, roofs] {
                [_, 0, 0] => tf("{} walls framed as {}: {} members.", &[&w, ty, &members]),
                [0, _, 0] => tf("{} floors framed as {}: {} members.", &[&f, ty, &members]),
                [0, 0, _] => tf("{} roofs framed as {}: {} members.", &[&r, ty, &members]),
                [_, _, 0] => tf("{} walls and {} floors framed as {}: {} members.", &[&w, &f, ty, &members]),
                [_, 0, _] => tf("{} walls and {} roofs framed as {}: {} members.", &[&w, &r, ty, &members]),
                [0, _, _] => tf("{} floors and {} roofs framed as {}: {} members.", &[&f, &r, ty, &members]),
                _ => tf("{} walls, {} floors and {} roofs framed as {}: {} members.", &[&w, &f, &r, ty, &members]),
            };
            // What couldn't be framed as the type says is the core's own words, as its diagnostics are.
            let warnings: Vec<&str> = done["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if let Some(first) = warnings.first() {
                text = format!("{text} {} {first}", tf("Warnings ({}):", &[&warnings.len().to_string()]));
            }
            // A warning is not a failure: the framing was made, and this only says what it couldn't lay as the type asks.
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Structure > Remove Framing: the selected walls, floors and roofs framed no more, as one step.
    pub(crate) fn unframe_selection(&mut self) {
        let (hosts, _) = self.selected_hosts();
        if hosts.is_empty() {
            self.status = Status {
                text: t("Select the walls, floors or roofs to remove framing from first.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        self.run("unframe", json!({"ids": hosts}));
    }

    /// Start with the same basic wall types as Architecture > Wall, even after Curtain Wall.
    pub(crate) fn structural_wall(&mut self) {
        let m = &self.session.model;
        if self.types.get("wall").is_some_and(|n| m.types.wall.get(n).is_some_and(|t| t.curtain.is_some()))
            && let Some(name) = m.default_type("wall")
        {
            self.types.insert("wall", name.to_string());
        }
        self.set_tool(Tool::Wall(Vec::new()));
        self.wall_structural = true;
    }

    /// The Floor tool, making structural floors (SB).
    pub(crate) fn structural_floor(&mut self) {
        self.set_tool(Tool::Floor);
        self.floor_structural = true;
    }

    /// The Options Bar of a run's tool: its justification and its height over the level, a wall footing's top; Chain.
    pub(crate) fn run_options(&mut self, ui: &mut Ui, category: &'static str) {
        let hint = self.session.model.units.name();
        if category != "stripfooting" {
            let l = ui.label(t("Justification:"));
            let now = self.run_justify;
            let c = ComboBox::from_id_salt("run-justify").selected_text(t(justify_name(now))).width(90.0).show_ui(ui, |ui| {
                for j in [Justify::Top, Justify::Centre, Justify::Bottom] {
                    if ui.selectable_label(j == now, t(justify_name(j))).clicked() {
                        self.run_justify = j;
                    }
                }
            });
            c.response.labelled_by(l.id);
            let l = ui.label(t("Offset:"));
            ui.add(TextEdit::singleline(&mut self.beam_offset).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
        } else {
            let l = ui.label(t("Top Offset:"));
            ui.add(TextEdit::singleline(&mut self.footing_top).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
        }
        ui.checkbox(&mut self.chain, t("Chain"));
        if category == bimcraft_core::irrigation::PIPE {
            self.irrigation_options(ui);
        }
        self.routed_options(ui, category);
    }

    /// The Options Bar of a standing tool: a structural column's height; a footing's thickness and where its top is.
    pub(crate) fn stand_options(&mut self, ui: &mut Ui, category: &'static str) {
        if category == "structuralcolumn" {
            if let Some(level) = self.plan_level() {
                crate::height_options(
                    ui,
                    &self.session.model,
                    level,
                    &mut self.column_top,
                    &mut self.column_height,
                    "structural-column-top",
                );
            }
            return;
        }
        let hint = self.session.model.units.name();
        let l = ui.label(t("Thickness:"));
        ui.add(TextEdit::singleline(&mut self.footing_thickness).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
        let l = ui.label(t("Top Offset:"));
        ui.add(TextEdit::singleline(&mut self.footing_top).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
    }

    /// The parameters a run made between `a` and `b` on `level` has, from the Options Bar: its heights as typed, and the type
    /// picked for the tool.
    pub(crate) fn run_params(&self, m: &Model, category: &str, level: Id, a: P2, b: P2) -> Result<Value, String> {
        let command = command(category);
        let height = |text: &str| m.units.parse(text).ok_or_else(|| tf("{}: `{}` is not a height", &[command, text]));
        let mut p = json!({"points": [[a.0, a.1], [b.0, b.1]], "level": level});
        if category != "stripfooting" {
            p["justify"] = json!(self.run_justify);
            p["offset"] = json!(height(&self.beam_offset)?);
        } else {
            p["offset"] = json!(height(&self.footing_top)?);
        }
        let mut p = self.typed(category, p);
        self.routed_params(m, category, level, a, &mut p)?;
        Ok(p)
    }

    /// The parameters a standing thing made at `at` on `level` has, from the Options Bar; `lift` mm over the level, where it
    /// stands on a face higher than the level (in the 3D view).
    pub(crate) fn stand_params(&self, m: &Model, category: &str, level: Id, at: P2, lift: f64) -> Result<Value, String> {
        let command = command(category);
        let mut p = if category == "structuralcolumn" {
            let mut p = top_params(m, level, self.column_top, &self.column_height).map_err(|e| tf("{}: {}", &[command, &e]))?;
            if lift != 0.0 {
                p["base_offset"] = json!(lift);
            }
            p
        } else {
            let height = |text: &str| m.units.parse(text).ok_or_else(|| tf("{}: `{}` is not a height", &[command, text]));
            json!({"thickness": height(&self.footing_thickness)?, "offset": height(&self.footing_top)? + lift})
        };
        p["at"] = json!([at.0, at.1]);
        p["level"] = json!(level);
        Ok(self.typed(category, p))
    }

    /// A click of a run's tool at `p`: the start, then the end, which makes it, and with Chain starts the next there.
    pub(crate) fn place_run(&mut self, level: Id, p: P2) {
        self.place_run_lifted(level, p, (0.0, 0.0));
    }

    /// A click of a run's tool at `p`, its start `lift.0` mm over `level` and its end `lift.1` (in the 3D view, the faces they
    /// were clicked on): the Options Bar's offset over each; where they differ, the run climbs from one to the other (a
    /// brace), and over one point, it stands (a riser).
    pub(crate) fn place_run_lifted(&mut self, level: Id, p: P2, lift: (f64, f64)) {
        let Tool::Run(category, start) = self.tool.clone() else { return };
        let Some(a) = start else {
            self.tool = Tool::Run(category, Some(p));
            return;
        };
        let climbs = (lift.1 - lift.0).abs() > TOL;
        if a.dist(p) <= TOL && !climbs {
            return;
        }
        let m = std::sync::Arc::clone(&self.session.model);
        match self.run_params(&m, category, level, a, p) {
            Ok(mut params) => {
                let offset = params["offset"].as_f64().unwrap_or(0.0);
                if lift.0 != 0.0 {
                    params["offset"] = json!(offset + lift.0);
                }
                if climbs {
                    params["end_offset"] = json!(offset + lift.1);
                }
                if self.run(command(category), params).is_some() {
                    self.tool = Tool::Run(category, self.chain.then_some(p));
                }
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// A click of a standing tool at `at`.
    pub(crate) fn place_stand(&mut self, level: Id, at: P2, category: &'static str) {
        self.place_stand_lifted(level, at, category, 0.0);
    }

    /// A click of a standing tool at `at`, on a face `lift` mm over `level`.
    pub(crate) fn place_stand_lifted(&mut self, level: Id, at: P2, category: &'static str, lift: f64) {
        let m = std::sync::Arc::clone(&self.session.model);
        match self.stand_params(&m, category, level, at, lift) {
            Ok(params) => {
                self.run(command(category), params);
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// A click of the Column tool at `at`: an architectural column on `level`, its base `base` mm over it (on a face in the 3D
    /// view), as high as the Options Bar says.
    pub(crate) fn place_column(&mut self, level: Id, at: P2, base: f64) {
        match self.column_params(&self.session.model, level, at, base) {
            Ok(p) => {
                self.run("column", p);
            }
            Err(e) => self.status = Status { text: tf("column: {}", &[&e]), error: true, folders: Vec::new() },
        }
    }

    /// The `column` command's parameters for a click of the Column tool at `at`: of the type picked, one of the project's own
    /// or a column family's.
    fn column_params(&self, m: &Model, level: Id, at: P2, base: f64) -> Result<Value, String> {
        let mut p = top_params(m, level, self.column_top, &self.column_height)?;
        p["at"] = json!([at.0, at.1]);
        p["level"] = json!(level);
        if base != 0.0 {
            p["base_offset"] = json!(base);
        }
        Ok(self.typed("column", p))
    }

    /// The column a click of the Column tool at `at` would put down.
    pub(crate) fn column_sketch(&self, m: &Model, level: Id, at: P2) -> Option<Element> {
        self.column_params(m, level, at, 0.0).ok().and_then(|p| stood_of(m, &p, "column").ok())
    }

    /// What a click would make with the run's tool, its start picked, the end at `b`; none while the Options Bar says what
    /// isn't a height.
    pub(crate) fn run_sketch(&self, m: &Model, category: &str, level: Id, a: P2, b: P2) -> Vec<Element> {
        self.run_params(m, category, level, a, b).ok().and_then(|p| runs_of(m, &p, category).ok()).unwrap_or_default()
    }

    /// What a click would make with a standing tool at `at`.
    pub(crate) fn stand_sketch(&self, m: &Model, category: &str, level: Id, at: P2) -> Option<Element> {
        self.stand_params(m, category, level, at, 0.0).ok().and_then(|p| stood_of(m, &p, category).ok())
    }
}

fn justify_name(j: Justify) -> &'static str {
    match j {
        Justify::Top => "Top",
        Justify::Centre => "Centre",
        Justify::Bottom => "Bottom",
    }
}
