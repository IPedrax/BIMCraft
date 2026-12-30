//! Structure > Framing's buttons and dialogs. `frame` and `unframe` work on the selection; `framing_system` and
//! `framing_members` open forms; `framing` reads a host's members into tables. `timber_framing` stays a scripting command
//! only: the legacy wall query has no button.

use std::sync::Arc;

use bimcraft_core::framing::beams::SpacingRule;
use bimcraft_core::framing::{Layout as Measured, Role, beams};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, FramingMember, FramingSystem, FramingSystemType, Id, Model};
use bimcraft_i18n::msg;
use egui::{ComboBox, Context, Grid, Layout, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::framing_system_type::SPACING_RULES;
use crate::lang::{t, tf};
use crate::popup::{self, Modal};
use crate::{BimApp, Sheet, Status, Tool};

/// A framing dialog open in the window.
pub(crate) enum FramingDialog {
    System(Box<SystemDraft>),
    Members(MembersDraft),
    Report(ReportDraft),
}

/// A read-only report: summary rows and tables, never raw JSON.
pub(crate) struct ReportDraft {
    title: String,
    summary: Vec<(String, String)>,
    tables: Vec<Table>,
    warnings: Vec<String>,
}

struct Table {
    title: String,
    head: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl ReportDraft {
    /// The report as tabbed text, for a spreadsheet or a note.
    fn as_text(&self) -> String {
        let mut out = String::new();
        for (label, value) in &self.summary {
            out.push_str(label);
            out.push_str(": ");
            out.push_str(value);
            out.push('\n');
        }
        for table in &self.tables {
            out.push('\n');
            out.push_str(&table.title);
            out.push('\n');
            out.push_str(&table.head.join("\t"));
            out.push('\n');
            for row in &table.rows {
                out.push_str(&row.join("\t"));
                out.push('\n');
            }
        }
        if !self.warnings.is_empty() {
            out.push('\n');
            out.push_str(t("Warnings"));
            out.push('\n');
            for warning in &self.warnings {
                out.push_str(warning);
                out.push('\n');
            }
        }
        out
    }
}

pub(crate) struct SystemDraft {
    id: Option<Id>,
    name: String,
    /// Whether it lays beams: as its type says, but for what is given here.
    beams: bool,
    beam_type: String,
    layout: String,
    spacing_rule: Option<SpacingRule>,
    start: String,
    end: String,
    kind: String,
    host: Option<Id>,
    /// A manual system's plan point, as typed `x, y`.
    at: String,
    framing_type: String,
    spacing: String,
    thickness: String,
    depth: String,
    header_height: String,
    offset: String,
    length: String,
    material: String,
    density: String,
    direction: String,
    error: Option<String>,
}

/// One member row of the Place Members table.
struct MemberRow {
    key: String,
    role: String,
    start: [String; 3],
    end: [String; 3],
    width: String,
    depth: String,
    plies: String,
    material: String,
    density: String,
}

impl Default for MemberRow {
    fn default() -> Self {
        MemberRow {
            key: String::new(),
            role: "stud".into(),
            start: ["".into(), "".into(), "".into()],
            end: ["".into(), "".into(), "".into()],
            width: "38".into(),
            depth: "89".into(),
            plies: "1".into(),
            material: String::new(),
            density: String::new(),
        }
    }
}

pub(crate) struct MembersDraft {
    system: Option<Id>,
    host: Option<Id>,
    prune: bool,
    rows: Vec<MemberRow>,
    error: Option<String>,
    /// The Place by 2 Clicks button was pressed: close this table and start the two-point tool.
    place: bool,
}

/// A member being placed by two clicks: its system or host, its role and section, the height its axis lies at, and the start
/// once clicked.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberPlacement {
    pub system: Option<Id>,
    pub host: Option<Id>,
    pub role: String,
    pub width: String,
    pub depth: String,
    pub plies: String,
    pub material: String,
    /// Its axis's height, as typed.
    pub elevation: String,
    pub start: Option<P2>,
}

impl BimApp {
    /// Whether a framing dialog of this kind is open, for its button's lit state.
    pub(crate) fn framing_system_open(&self) -> bool {
        matches!(self.framing_dialog, Some(FramingDialog::System(_)))
    }

    pub(crate) fn framing_members_open(&self) -> bool {
        matches!(self.framing_dialog, Some(FramingDialog::Members(_)))
    }

    /// Structure > Framing > Framing System, with none selected: a new system made at once, of the project's Framing System
    /// Type, and its contour drawn in the shared sketch, as Edit Boundary does. Finish lays its members at once; Cancel deletes
    /// the empty system again.
    pub(crate) fn new_framing_system(&mut self) {
        // From nothing: no element, no box, no host's outline. Finish makes the system from the contour, so Cancel leaves
        // the project exactly as it was.
        self.begin_contour(crate::contour::ContourTarget::FramingSystem { id: None });
        self.status =
            Status { text: t("Draw the Framing System's contour, then Finish Edit Mode.").into(), error: false, folders: Vec::new() };
    }

    /// The Framing System Type a new system takes, one that lays beams: the project's default, else any other, else one made of
    /// the project's default beam type.
    pub(crate) fn ensure_system_type(&mut self) -> Option<String> {
        let m = &self.session.model;
        let lays = |name: &&str| m.types.framing_system.get(*name).is_some_and(FramingSystemType::lays_beams);
        let default = m.default_type("framingsystem").filter(lays);
        if let Some(name) = default.or_else(|| m.types.framing_system.keys().map(String::as_str).find(lays)) {
            return Some(name.to_string());
        }
        let Some(beam) = m.default_type("beam").or_else(|| m.type_names("beam").first().copied()).map(String::from) else {
            self.status = Status { text: t(msg!("The project has no beam type to lay")).into(), error: true, folders: Vec::new() };
            return None;
        };
        self.new_system_type(json!({"beam_type": beam}))
    }

    /// A Framing System Type that follows Framing Rule `rule`: one there is, else one made.
    pub(crate) fn system_type_of_rule(&mut self, rule: &str) -> Option<String> {
        let there = self.session.model.types.framing_system.iter().find(|(_, t)| t.framing_type.as_deref() == Some(rule));
        match there.map(|(name, _)| name.clone()) {
            Some(name) => Some(name),
            None => self.new_system_type(json!({"framing_type": rule})),
        }
    }

    /// A Framing System Type made of `what`, a beam type or a Framing Rule, under the next free name.
    fn new_system_type(&mut self, what: Value) -> Option<String> {
        let name = {
            let m = &self.session.model;
            let mut name = "Framing System Type".to_string();
            let mut n = 2;
            while m.types.framing_system.contains_key(&name) {
                name = format!("Framing System Type {n}");
                n += 1;
            }
            name
        };
        let mut p = what;
        (p["category"], p["name"]) = (json!("framingsystem"), json!(name));
        self.run("type", p)?;
        Some(name)
    }

    /// A Framing System Type that follows a Framing Rule saved: every system of it takes the rule again and lays its members, so
    /// a rule picked or changed there reaches the systems already made. The systems of one that lays beams follow it as it is.
    pub(crate) fn sync_systems_of_type(&mut self, name: &str) {
        if self.session.model.types.framing_system.get(name).is_none_or(|t| t.lays_beams()) {
            return;
        }
        let systems: Vec<Id> = self
            .session
            .model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::FramingSystem(s) if s.type_name == name => Some(*id),
                _ => None,
            })
            .collect();
        for id in systems {
            self.run("framing_system", json!({"id": id, "type": name, "generate": true}));
        }
    }

    /// A Framing Rule saved: every system whose type follows it takes the rule again and lays its members.
    pub(crate) fn sync_systems_using_rule(&mut self, rule: &str) {
        let systems: Vec<(Id, String)> = self
            .session
            .model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::FramingSystem(s) if s.rule.framing_type.as_deref() == Some(rule) && !s.type_name.is_empty() => {
                    Some((*id, s.type_name.clone()))
                }
                _ => None,
            })
            .collect();
        for (id, name) in systems {
            self.run("framing_system", json!({"id": id, "type": name, "generate": true}));
        }
    }

    /// Structure > Framing > Framing System: the selected system, or a new one on the selected wall, floor or roof.
    pub(crate) fn open_framing_system(&mut self) {
        let m = &self.session.model;
        let mut draft = SystemDraft {
            id: None,
            name: String::new(),
            beams: false,
            beam_type: String::new(),
            layout: String::new(),
            spacing_rule: None,
            start: String::new(),
            end: String::new(),
            kind: "manual".into(),
            host: None,
            at: "0, 0".into(),
            framing_type: String::new(),
            spacing: String::new(),
            thickness: String::new(),
            depth: String::new(),
            header_height: String::new(),
            offset: String::new(),
            length: String::new(),
            material: String::new(),
            density: String::new(),
            direction: String::new(),
            error: None,
        };
        if let Some(Element::FramingSystem(sys)) = self.selection.first().and_then(|id| m.elements.get(*id)) {
            draft.id = self.selection.first().copied();
            draft.name = sys.name.clone();
            draft.beams = beams::settings(m, sys).is_some();
            draft.beam_type = sys.rule.beam_type.clone().unwrap_or_default();
            draft.spacing_rule = sys.rule.spacing_rule;
            draft.layout = sys.rule.layout.map_or_else(String::new, |l| layout_name(l).into());
            draft.kind = sys.kind.name().into();
            draft.host = sys.host.and_then(|g| m.elements.id(g));
            draft.at = sys.at.map_or_else(|| "0, 0".into(), |[x, y]| format!("{}, {}", m.field(x), m.field(y)));
            let rule = &sys.rule;
            let len = |v: Option<f64>| v.map_or_else(String::new, |x| m.field(x));
            draft.framing_type = rule.framing_type.clone().unwrap_or_default();
            (draft.start, draft.end) = (len(rule.start), len(rule.end));
            draft.spacing = len(rule.spacing);
            draft.thickness = len(rule.thickness);
            draft.depth = len(rule.depth);
            draft.header_height = len(rule.header_height);
            draft.offset = len(rule.offset);
            draft.length = len(rule.length);
            draft.material = rule.material.clone().unwrap_or_default();
            draft.density = rule.density.map_or_else(String::new, |x| x.to_string());
            draft.direction = rule.direction.clone().unwrap_or_default();
        } else if let Some((id, e)) = self.selection.first().and_then(|id| Some((*id, m.elements.get(*id)?))) {
            draft.host = Some(id);
            draft.kind = match e {
                Element::Wall(_) => "wall",
                Element::Floor(_) => "joists",
                Element::Roof(_) => "rafters",
                _ => "manual",
            }
            .into();
            if draft.kind == "manual" {
                draft.host = None;
            }
            // Beams under a floor, unless it has framing of its own to take members from.
            draft.beams = matches!(e, Element::Floor(_)) && !matches!(bimcraft_core::framing::of(m, id), Ok(Some(_)));
        }
        self.framing_dialog = Some(FramingDialog::System(Box::new(draft)));
    }

    /// Structure > Framing > Place Members: the `framing_members` package as a table, filled from the selected system or
    /// member (or one blank row).
    pub(crate) fn open_framing_members(&mut self) {
        let m = &self.session.model;
        let mut draft = MembersDraft { system: None, host: None, prune: false, rows: Vec::new(), error: None, place: false };
        match self.selection.first().and_then(|id| Some((*id, m.elements.get(*id)?))) {
            Some((id, Element::FramingMember(mb))) => {
                draft.system = mb.system.and_then(|g| m.elements.id(g));
                draft.host = mb.host.and_then(|g| m.elements.id(g));
                draft.rows.push(row_of(m, mb));
                let _ = id;
            }
            Some((id, Element::FramingSystem(sys))) => {
                draft.system = Some(id);
                draft.host = sys.host.and_then(|g| m.elements.id(g));
                draft.prune = true;
                draft.rows = sys
                    .members
                    .iter()
                    .filter_map(|g| m.elements.id(*g))
                    .filter_map(|mid| match m.elements.get(mid) {
                        Some(Element::FramingMember(mb)) => Some(row_of(m, mb)),
                        _ => None,
                    })
                    .collect();
            }
            Some((id, Element::Wall(_) | Element::Floor(_) | Element::Roof(_))) => draft.host = Some(id),
            _ => {}
        }
        if draft.rows.is_empty() {
            draft.rows.push(MemberRow::default());
        }
        self.framing_dialog = Some(FramingDialog::Members(draft));
    }

    /// Place Members' `Place by 2 Clicks`: close the table and hand the plan the two-click tool, its role, section and height
    /// taken from the first row that has them (or from the host's kind), so a new member needs no typed coordinates.
    pub(crate) fn start_member_placement(&mut self, d: &MembersDraft) {
        // The tool draws in a plan: from a 3D view, a section or a sheet, open the first level's plan first.
        if self.plan_key().is_none()
            && let Some((level, _)) = self.session.model.levels().first().copied()
        {
            self.open_sheet(Sheet::Plan(level));
        }
        let m = &self.session.model;
        let row = d.rows.iter().find(|r| !r.key.trim().is_empty() || !r.role.trim().is_empty());
        let typed = |value: Option<&String>| value.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let role = typed(row.map(|r| &r.role)).unwrap_or_else(|| {
            match d.host.and_then(|id| m.elements.get(id)) {
                Some(Element::Roof(_)) => "rafter",
                Some(Element::Wall(_)) => "stud",
                _ => "joist",
            }
            .to_string()
        });
        let elevation = self.plan_level().map_or_else(|| m.field(0.0), |level| m.field(m.elevation(level)));
        let plies = typed(row.map(|r| &r.plies)).unwrap_or_else(|| "1".into());
        let pl = MemberPlacement {
            system: d.system,
            host: d.host,
            role,
            width: typed(row.map(|r| &r.width)).unwrap_or_else(|| m.field(38.0)),
            depth: typed(row.map(|r| &r.depth)).unwrap_or_else(|| m.field(235.0)),
            plies,
            material: row.map(|r| r.material.clone()).unwrap_or_default(),
            elevation: row.and_then(|r| typed(Some(&r.start[2]))).unwrap_or(elevation),
            start: None,
        };
        self.set_tool(Tool::Member(pl));
        self.framing_dialog = None;
        self.status = Status {
            text: t("Click the framing member's start, then its end. The Options Bar sets its role and section.").into(),
            error: false,
            folders: Vec::new(),
        };
    }

    /// The Options Bar of the two-click Place Members tool: the role, the section, the plies and the height its axis lies at.
    pub(crate) fn member_options(&mut self, ui: &mut Ui) {
        let hint = self.session.model.units.name();
        let Tool::Member(pl) = &mut self.tool else { return };
        let l = ui.label(t("Role:"));
        let c = ComboBox::from_id_salt("member-role").selected_text(pl.role.clone()).width(110.0).show_ui(ui, |ui| {
            for role in Role::ALL {
                if ui.selectable_label(pl.role == role.name(), role.name()).clicked() {
                    pl.role = role.name().into();
                }
            }
        });
        c.response.labelled_by(l.id);
        for (label, field) in [
            (msg!("Width:"), &mut pl.width),
            (msg!("Depth:"), &mut pl.depth),
            (msg!("Plies:"), &mut pl.plies),
            (msg!("Elevation:"), &mut pl.elevation),
        ] {
            let l = ui.label(t(label));
            ui.add(TextEdit::singleline(field).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
        }
    }

    /// A click of the two-click Place Members tool: the start, then the end, which makes the member. The tool stays on so a
    /// chain of members can be laid, each click after the first ending one and starting the next.
    pub(crate) fn place_member(&mut self, p: P2) {
        let Tool::Member(pl) = self.tool.clone() else { return };
        let Some(start) = pl.start else {
            if let Tool::Member(pl) = &mut self.tool {
                pl.start = Some(p);
            }
            return;
        };
        if start.dist(p) <= bimcraft_core::model::TOL {
            return;
        }
        let m = Arc::clone(&self.session.model);
        let height =
            |text: &str, what: &str| -> Result<f64, String> { parse_len(&m, text)?.ok_or_else(|| tf("`{}` is required", &[what])) };
        let built = (|| -> Result<Value, String> {
            let width = height(&pl.width, "Width")?;
            let depth = height(&pl.depth, "Depth")?;
            let z = height(&pl.elevation, "Elevation")?;
            let plies = parse_num(&pl.plies)?.unwrap_or(1.0).max(1.0);
            let plies = u32::try_from(plies as u64).unwrap_or(1);
            let key = next_member_key(&m, pl.system, pl.host);
            let mut params = json!({"members": [{
                "key": key, "role": pl.role, "start": [start.0, start.1, z], "end": [p.0, p.1, z],
                "width": width, "depth": depth, "plies": plies, "material": pl.material,
            }]});
            if let Some(id) = pl.system {
                params["system"] = json!(id);
            }
            if let Some(id) = pl.host {
                params["host"] = json!(id);
            }
            self.run("framing_members", params).ok_or_else(|| t("The member was refused.").to_string())
        })();
        if let Tool::Member(pl) = &mut self.tool {
            pl.start = None;
        }
        match built {
            Ok(made) => {
                let key = made["members"].as_array().and_then(|a| a.first()).and_then(|v| v["key"].as_str()).unwrap_or_default();
                self.status = Status { text: tf("Framing member {} placed.", &[key]), error: false, folders: Vec::new() };
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// Structure > Framing > Members: a framed host's members and cut list, a Framing System's stored members, or a
    /// Framing Member's own data. Every framing element the selection may be.
    pub(crate) fn open_framing_info(&mut self) {
        let Some(&id) = self.selection.first() else {
            self.status = Status {
                text: t("Select a wall, floor, roof, framing system or framing member first.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        };
        {
            let m = &self.session.model;
            match m.elements.get(id) {
                Some(Element::Wall(_) | Element::Floor(_) | Element::Roof(_)) => {}
                Some(Element::FramingSystem(sys)) => {
                    self.framing_dialog = Some(FramingDialog::Report(system_report(m, id, sys)));
                    return;
                }
                Some(Element::FramingMember(mb)) => {
                    self.framing_dialog = Some(FramingDialog::Report(member_report(m, id, mb)));
                    return;
                }
                _ => {
                    self.status = Status {
                        text: t("Select a wall, floor, roof, framing system or framing member first.").into(),
                        error: true,
                        folders: Vec::new(),
                    };
                    return;
                }
            }
        }
        let Some(v) = self.run("framing", json!({"id": id})) else { return };
        let m = &self.session.model;
        let mut summary = vec![(t("Host").to_string(), m.shown(id))];
        for (label, key) in [(msg!("Type"), "type"), (msg!("Layer"), "layer"), (msg!("Material"), "material")] {
            let text = v.get(key).map_or_else(String::new, num_text);
            if !text.is_empty() {
                summary.push((t(label).to_string(), text));
            }
        }
        let mut tables = Vec::new();
        if let Some(rows) = v.get("members").and_then(Value::as_array)
            && !rows.is_empty()
        {
            tables.push(Table {
                title: tf("Members ({})", &[&rows.len().to_string()]),
                head: [msg!("Key"), msg!("Role"), msg!("Section"), msg!("Plies"), msg!("Length"), msg!("Stock")]
                    .iter()
                    .map(|h| t(h).to_string())
                    .collect(),
                rows: rows
                    .iter()
                    .map(|r| {
                        ["key", "role", "section", "plies", "length", "stock"]
                            .iter()
                            .map(|k| r.get(*k).map_or_else(String::new, num_text))
                            .collect()
                    })
                    .collect(),
            });
        }
        if let Some(rows) = v.get("cut_list").and_then(Value::as_array)
            && !rows.is_empty()
        {
            tables.push(Table {
                title: t("Cut List").to_string(),
                head: [msg!("Role"), msg!("Section"), msg!("Plies"), msg!("Length"), msg!("Stock"), msg!("Count")]
                    .iter()
                    .map(|h| t(h).to_string())
                    .collect(),
                rows: rows
                    .iter()
                    .map(|r| {
                        ["role", "section", "plies", "length", "stock", "count"]
                            .iter()
                            .map(|k| r.get(*k).map_or_else(String::new, num_text))
                            .collect()
                    })
                    .collect(),
            });
        }
        let warnings = v.get("warnings").and_then(Value::as_array).map(|w| w.iter().map(num_text).collect()).unwrap_or_default();
        self.framing_dialog = Some(FramingDialog::Report(ReportDraft {
            title: tf("Framing of {}", &[&self.session.model.shown(id)]),
            summary,
            tables,
            warnings,
        }));
    }

    /// The framing dialog, if one is open.
    pub(crate) fn framing_window(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.framing_dialog.take() else { return };
        // Escape closes it, as any dialog; an open list takes its own Escape first.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape) && i.modifiers.is_none()) {
            return;
        }
        let model = Arc::clone(&self.session.model);
        let mut ok = false;
        let mut close = false;
        let (title, width) = match &dialog {
            FramingDialog::System(_) => (t("Framing System").to_string(), 560.0),
            FramingDialog::Members(_) => (t("Framing Members").to_string(), 1160.0),
            FramingDialog::Report(d) => (d.title.clone(), 900.0),
        };
        // What Copy takes: a report's tables, or the members table's rows, as tabbed text.
        let copy = match &dialog {
            FramingDialog::Report(d) => Some(d.as_text()),
            FramingDialog::Members(d) => Some(members_text(d)),
            _ => None,
        };
        let mut copied = false;
        let r = Modal::new(egui::Id::unique("framing-dialog"), title).icon(crate::icons::Icon::Frame).width(width).show(ctx, |ui| {
            popup::body(ui, |ui| match &mut dialog {
                FramingDialog::System(d) => system_fields(ui, &model, d),
                FramingDialog::Members(d) => members_fields(ui, &model, d),
                FramingDialog::Report(d) => report_fields(ui, d),
            });
            popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(egui::Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if !matches!(dialog, FramingDialog::Report(_)) {
                        ok = ui.button(t("OK")).clicked();
                    }
                    if let Some(text) = &copy
                        && ui.button(t("Copy")).clicked()
                    {
                        ctx.copy_text(text.clone());
                        copied = true;
                    }
                });
            });
        });
        if r.should_close() || close {
            return;
        }
        if copied {
            self.framing_dialog = Some(dialog);
            return;
        }
        if let FramingDialog::Members(d) = &dialog
            && d.place
        {
            self.start_member_placement(d);
            return;
        }
        if ok {
            match &mut dialog {
                FramingDialog::System(d) => {
                    if let Err(e) = system_run(self, &model, d) {
                        d.error = Some(e);
                    } else {
                        return;
                    }
                }
                FramingDialog::Members(d) => {
                    if let Err(e) = members_run(self, &model, d) {
                        d.error = Some(e);
                    } else {
                        return;
                    }
                }
                FramingDialog::Report(_) => {}
            }
        }
        self.framing_dialog = Some(dialog);
    }
}

fn report_fields(ui: &mut Ui, d: &ReportDraft) {
    if !d.summary.is_empty() {
        Grid::new("framing-report-summary").num_columns(2).spacing(egui::vec2(12.0, 3.0)).show(ui, |ui| {
            for (label, value) in &d.summary {
                ui.label(RichText::new(label).strong());
                ui.label(value);
                ui.end_row();
            }
        });
    }
    for table in &d.tables {
        ui.add_space(6.0);
        ui.label(RichText::new(&table.title).strong());
        Grid::new(format!("framing-report-{}", table.title))
            .num_columns(table.head.len())
            .striped(true)
            .spacing(egui::vec2(10.0, 3.0))
            .show(ui, |ui| {
                for h in &table.head {
                    ui.label(RichText::new(h).small().strong());
                }
                ui.end_row();
                for row in &table.rows {
                    for cell in row {
                        ui.label(cell);
                    }
                    ui.end_row();
                }
            });
    }
    if !d.warnings.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(t("Warnings")).strong());
        for w in &d.warnings {
            ui.label(w);
        }
    }
}

/// A JSON value as a table cell: a number without trailing zeros, else its text.
fn num_text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.as_f64().map_or_else(
            || n.to_string(),
            |x| {
                if (x - x.round()).abs() < 1e-9 { format!("{}", x.round() as i64) } else { format!("{x:.3}") }
            },
        ),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A name no Framing System has: `Framing System 1`, `Framing System 2`, and so on.
pub(crate) fn free_system_name(m: &Model) -> String {
    let taken: Vec<&str> = m
        .elements
        .iter()
        .filter_map(|(_, e)| match e {
            Element::FramingSystem(sys) => Some(sys.name.as_str()),
            _ => None,
        })
        .collect();
    (1..=9999)
        .map(|n| format!("Framing System {n}"))
        .find(|candidate| !taken.contains(&candidate.as_str()))
        .unwrap_or_else(|| "Framing System".to_string())
}

/// What an element is, in the project's words: `Wall`, `Floor`, `Roof`.
fn what(model: &Model, id: Id) -> String {
    model.elements.get(id).map_or_else(String::new, |e| crate::lang::category(e.category(), false))
}

/// A length as a field, or empty; an error in the project's units.
/// The next free `manual/<n>` key in the scope a placed member joins: its system's, or its host's own group.
fn next_member_key(m: &Model, system: Option<Id>, host: Option<Id>) -> String {
    let (sys, hst) = (system.map(|id| m.guid(id)), host.map(|id| m.guid(id)));
    let mut next = 1u32;
    for (_, e) in m.elements.iter() {
        if let Element::FramingMember(mb) = e {
            let inside = if system.is_some() { mb.system == sys } else { mb.system.is_none() && mb.host == hst };
            if inside && let Some(n) = mb.key.strip_prefix("manual/").and_then(|s| s.parse::<u32>().ok()) {
                next = next.max(n + 1);
            }
        }
    }
    format!("manual/{next}")
}

fn parse_len(model: &Model, text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    model.units.parse(text).map(Some).ok_or_else(|| tf("`{}` is not a length", &[text]))
}

fn parse_num(text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.trim().parse::<f64>().map(Some).map_err(|_| tf("`{}` is not a number", &[text]))
}

fn parse_point(model: &Model, text: &str) -> Result<Option<[f64; 2]>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let (x, y) = text.split_once(',').ok_or_else(|| tf("`{}` is `x, y`", &[text]))?;
    let x = model.units.parse(x.trim()).ok_or_else(|| tf("`{}` is not a length", &[x.trim()]))?;
    let y = model.units.parse(y.trim()).ok_or_else(|| tf("`{}` is not a length", &[y.trim()]))?;
    Ok(Some([x, y]))
}

/// The system dialog's rule fields as a Framing Rule has them: what that rule lays, so picking another rule shows its
/// configuration rather than the one the dialog was opened with.
fn rule_fields_from_type(m: &Model, name: &str, d: &mut SystemDraft) {
    let ft = m.types.framing.get(name);
    let len = |v: Option<f64>| v.map_or_else(String::new, |x| m.field(x));
    d.spacing = len(ft.map(|t| t.spacing));
    d.thickness = len(ft.map(|t| t.thickness));
    d.depth = len(ft.map(|t| t.depth));
    d.header_height.clear();
    d.offset.clear();
    d.length.clear();
    d.material = ft.and_then(|t| t.material.clone()).unwrap_or_default();
    d.density.clear();
    d.direction = ft.and_then(|t| t.direction.clone()).unwrap_or_default();
}

/// Where a system's beams are measured from, as the commands say it and as its lists do.
const LAYOUTS: [(Measured, &str, &str); 3] =
    [(Measured::Start, "start", msg!("Start")), (Measured::End, "end", msg!("End")), (Measured::Centre, "centre", msg!("Centre"))];

fn layout_name(layout: Measured) -> &'static str {
    LAYOUTS.iter().find(|(l, _, _)| *l == layout).map_or("start", |(_, name, _)| name)
}

/// The dialog of a system that lays beams: what is its own of them, each blank as its type says.
fn beam_system_fields(ui: &mut Ui, model: &Model, d: &mut SystemDraft) {
    let by_type = t("By Type");
    let row = |ui: &mut Ui, label: &str, add: &mut dyn FnMut(&mut Ui, egui::Id)| {
        let l = ui.label(t(label));
        add(ui, l.id);
        ui.end_row();
    };
    let typed = |value: &mut String, hint: &str, ui: &mut Ui, label: egui::Id| {
        ui.add(TextEdit::singleline(value).desired_width(200.0).hint_text(hint)).labelled_by(label);
    };
    let host = d.host.map_or_else(|| t("None").to_string(), |id| tf("{} {}", &[&what(model, id), &model.shown(id)]));
    Grid::new("framing-system-beams").num_columns(2).spacing(egui::vec2(12.0, 6.0)).show(ui, |ui| {
        row(ui, "Name", &mut |ui, l| typed(&mut d.name, "", ui, l));
        row(ui, "Host", &mut |ui, _| {
            ui.label(&host);
        });
        row(ui, "Beam Type", &mut |ui, l| {
            let shown = if d.beam_type.is_empty() { by_type } else { d.beam_type.as_str() };
            let c = ComboBox::from_id_salt("framing-system-beam-type").selected_text(shown.to_string()).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut d.beam_type, String::new(), by_type);
                for name in model.type_names("beam") {
                    ui.selectable_value(&mut d.beam_type, name.to_string(), name);
                }
            });
            c.response.labelled_by(l);
        });
        row(ui, "Start Offset", &mut |ui, l| typed(&mut d.start, by_type, ui, l));
        row(ui, msg!("Spacing Rule"), &mut |ui, l| {
            let now = SPACING_RULES.iter().find(|(rule, _)| Some(*rule) == d.spacing_rule).map_or(by_type, |(_, shown)| t(shown));
            let c = ComboBox::from_id_salt("framing-system-spacing-rule").selected_text(now).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut d.spacing_rule, None, by_type);
                for (rule, shown) in SPACING_RULES {
                    ui.selectable_value(&mut d.spacing_rule, Some(rule), t(shown));
                }
            });
            c.response.labelled_by(l);
        });
        row(ui, "Spacing", &mut |ui, l| typed(&mut d.spacing, by_type, ui, l));
        row(ui, "End Offset", &mut |ui, l| typed(&mut d.end, by_type, ui, l));
        let inherited = d.id.and_then(|id| match model.elements.get(id)? {
            Element::FramingSystem(sys) => model.types.framing_system.get(&sys.type_name)?.spacing_rule,
            _ => None,
        });
        if d.spacing_rule.or(inherited).unwrap_or_default() == SpacingRule::Fixed {
            row(ui, "Layout", &mut |ui, l| {
                let now = LAYOUTS.iter().find(|(_, name, _)| *name == d.layout).map_or(by_type, |(_, _, shown)| t(shown));
                let c = ComboBox::from_id_salt("framing-system-layout").selected_text(now).width(200.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.layout, String::new(), by_type);
                    for (_, name, shown) in LAYOUTS {
                        ui.selectable_value(&mut d.layout, name.to_string(), t(shown));
                    }
                });
                c.response.labelled_by(l);
            });
        }
        row(ui, "Direction", &mut |ui, l| typed(&mut d.direction, by_type, ui, l));
    });
    ui.add_space(4.0);
    ui.label(RichText::new(t(msg!("Blank, a setting is its type's: Edit Type changes it for every system of the type."))).weak());
    if let Some(error) = &d.error {
        ui.colored_label(crate::style::pal().error, error);
    }
}

fn system_fields(ui: &mut Ui, model: &Model, d: &mut SystemDraft) {
    if d.beams {
        beam_system_fields(ui, model, d);
        return;
    }
    ui.horizontal(|ui| {
        let l = ui.label(t("Kind"));
        let c = egui::ComboBox::from_id_salt("framing-system-kind").selected_text(&d.kind).show_ui(ui, |ui| {
            for kind in ["wall", "joists", "rafters", "manual"] {
                ui.selectable_value(&mut d.kind, kind.into(), kind);
            }
        });
        c.response.labelled_by(l.id);
    });
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut d.name).desired_width(240.0));
    });
    ui.horizontal(|ui| {
        ui.label(t("Host"));
        match d.host.and_then(|id| model.elements.get(id).map(|_| id)) {
            Some(id) => {
                ui.label(tf("{} {}", &[&what(model, id), &model.shown(id)]));
            }
            None => {
                ui.label(t("none: select a wall, floor or roof, or make a manual system"));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Location"));
        ui.add(TextEdit::singleline(&mut d.at).desired_width(140.0).hint_text("x, y"));
        ui.label(RichText::new(t("for a manual system's dashed outline")).weak());
    });
    let row = |ui: &mut Ui, label: &str, value: &mut String, hint: &str| {
        ui.horizontal(|ui| {
            ui.label(label);
            ui.add(TextEdit::singleline(value).desired_width(140.0).hint_text(hint));
        });
    };
    ui.horizontal(|ui| {
        let l = ui.label(t("Framing Rule"));
        let current = if d.framing_type.trim().is_empty() { t("None") } else { d.framing_type.as_str() };
        let before = d.framing_type.clone();
        let c = egui::ComboBox::from_id_salt("framing-system-framing-type").selected_text(current).width(220.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut d.framing_type, String::new(), t("None"));
            for name in model.types.framing.keys() {
                ui.selectable_value(&mut d.framing_type, name.clone(), name);
            }
        });
        c.response.labelled_by(l.id);
        // A rule picked anew brings its own configuration: the fields below are that rule's, not the one before it.
        if d.framing_type != before {
            let name = d.framing_type.clone();
            rule_fields_from_type(model, &name, d);
        }
    });
    row(ui, t("Spacing"), &mut d.spacing, model.units.name());
    row(ui, t("Thickness"), &mut d.thickness, model.units.name());
    row(ui, t("Depth"), &mut d.depth, model.units.name());
    row(ui, t("Header Height"), &mut d.header_height, model.units.name());
    row(ui, t("Offset"), &mut d.offset, model.units.name());
    row(ui, t("Length"), &mut d.length, model.units.name());
    row(ui, t("Material"), &mut d.material, "");
    row(ui, t("Density"), &mut d.density, "kg/m³");
    row(ui, t("Direction"), &mut d.direction, "");
    if d.kind == "manual" && d.host.is_none() {
        ui.label(
            RichText::new(t(
                "A manual system is a container, not a shape: it has no geometry on screen until members are placed in it with Place Members.",
            ))
            .weak(),
        );
    }
    if let Some(error) = &d.error {
        ui.colored_label(crate::style::pal().error, error);
    }
}

/// A Framing System's report: what it is and the members it holds, for any of its kinds.
fn system_report(m: &Model, id: Id, sys: &FramingSystem) -> ReportDraft {
    let host = sys.host.and_then(|g| m.elements.id(g)).map_or_else(|| t("None").to_string(), |h| m.shown(h));
    let origin = system_origin(sys);
    let mut summary = vec![
        (t("Name").to_string(), m.shown(id)),
        (t("Type").to_string(), if sys.type_name.is_empty() { t("None").to_string() } else { sys.type_name.clone() }),
        (t("Kind").to_string(), sys.kind.name().to_string()),
        (t("Host").to_string(), host),
        (t("Members").to_string(), sys.members.len().to_string()),
    ];
    if let Some([x, y]) = origin {
        summary.push((t("Origin").to_string(), format!("{}, {}", m.field(x), m.field(y))));
    }
    if let Some(rule) = &sys.rule.framing_type
        && !rule.is_empty()
    {
        summary.push((t("Framing Rule").to_string(), rule.clone()));
    }
    if let Some(set) = beams::settings(m, sys) {
        let rule = SPACING_RULES.iter().find(|(rule, _)| *rule == set.spacing_rule).map_or("", |(_, name)| t(name));
        let layout = LAYOUTS.iter().find(|(l, _, _)| *l == set.layout).map_or("", |(_, _, shown)| t(shown));
        let actual = beams::actual_spacing(m, sys, &set);
        summary.extend([
            (t("Beam Type").to_string(), set.beam_type),
            (t("Spacing Rule").to_string(), rule.to_string()),
            (t("Spacing").to_string(), m.field(set.spacing)),
            (t("Direction").to_string(), format!("{}°", set.direction)),
        ]);
        if set.spacing_rule == SpacingRule::Fixed {
            summary.push((t("Layout").to_string(), layout.to_string()));
        } else if let Some(actual) = actual {
            summary.push((t("Actual Spacing").to_string(), m.field(actual)));
        }
        let rows: Vec<Vec<String>> = beams::beams(m, sys)
            .into_iter()
            .filter_map(|id| m.elements.get(id)?.run().map(|r| vec![m.shown(id), r.type_name.clone(), m.field(r.start.dist(r.end))]))
            .collect();
        let warnings = beams::laid(m, sys).and_then(|laid| laid.map_or_else(Some, |laid| laid.note)).into_iter().collect();
        let title = tf("Beams ({})", &[&rows.len().to_string()]);
        let head = [msg!("Beam"), msg!("Beam Type"), msg!("Length")].iter().map(|h| t(h).to_string()).collect();
        let tables = if rows.is_empty() { Vec::new() } else { vec![Table { title, head, rows }] };
        return ReportDraft { title: tf("Framing of {}", &[&m.shown(id)]), summary, tables, warnings };
    }
    let rows: Vec<Vec<String>> = sys
        .members
        .iter()
        .filter_map(|g| m.elements.id(*g))
        .filter_map(|mid| match m.elements.get(mid) {
            Some(Element::FramingMember(mb)) => {
                let mut cells = member_cells(m, mb);
                cells.push(system_offset(m, sys, mb).unwrap_or_default());
                Some(cells)
            }
            _ => None,
        })
        .collect();
    let mut tables = Vec::new();
    if !rows.is_empty() {
        tables.push(system_member_table(rows));
    }
    let warnings = if sys.members.is_empty() {
        vec![t("No members yet: its Framing Rule lays them once its contour is drawn and generate runs.").to_string()]
    } else {
        Vec::new()
    };
    ReportDraft { title: tf("Framing of {}", &[&m.shown(id)]), summary, tables, warnings }
}

/// A Framing Member's own report.
fn member_report(m: &Model, id: Id, mb: &FramingMember) -> ReportDraft {
    let system = mb.system.and_then(|g| m.elements.id(g)).map_or_else(|| t("None").to_string(), |s| m.shown(s));
    let host = mb.host.and_then(|g| m.elements.id(g)).map_or_else(|| t("None").to_string(), |h| m.shown(h));
    let summary = vec![
        (t("Key").to_string(), mb.key.clone()),
        (t("Role").to_string(), mb.role.name().to_string()),
        (t("Section").to_string(), section_text(m, mb)),
        (t("Plies").to_string(), mb.plies.to_string()),
        (t("Material").to_string(), mb.material.clone()),
        (t("System").to_string(), system),
        (t("Host").to_string(), host),
    ];
    let tables = vec![member_table(vec![member_cells(m, mb)])];
    ReportDraft { title: tf("Framing Member {}", &[&m.shown(id)]), summary, tables, warnings: Vec::new() }
}

fn member_table(rows: Vec<Vec<String>>) -> Table {
    Table {
        title: tf("Members ({})", &[&rows.len().to_string()]),
        head: [msg!("Key"), msg!("Role"), msg!("Section"), msg!("Plies"), msg!("Length"), msg!("Material")]
            .iter()
            .map(|h| t(h).to_string())
            .collect(),
        rows,
    }
}

/// A Framing System's members, each with how far it stands from the system's start point across the contour.
fn system_member_table(rows: Vec<Vec<String>>) -> Table {
    Table {
        title: tf("Members ({})", &[&rows.len().to_string()]),
        head: [msg!("Key"), msg!("Role"), msg!("Section"), msg!("Plies"), msg!("Length"), msg!("Material"), msg!("Offset")]
            .iter()
            .map(|h| t(h).to_string())
            .collect(),
        rows,
    }
}

/// The point a system starts from: its grips' box corner, its outline's first point, or its plan point.
fn system_origin(sys: &FramingSystem) -> Option<[f64; 2]> {
    sys.envelope.map(|[lo, _]| [lo[0], lo[1]]).or_else(|| sys.outline.as_ref().and_then(|o| o.first().map(|p| [p.0, p.1]))).or(sys.at)
}

/// How far a member's start stands from the system's start point across the members (the station offset), in the project's
/// units, for the report's Offset column.
fn system_offset(m: &Model, sys: &FramingSystem, mb: &FramingMember) -> Option<String> {
    let origin = system_origin(sys)?;
    let along_x = sys.rule.direction.as_deref() != Some("y");
    let offset = if along_x { mb.start[1] - origin[1] } else { mb.start[0] - origin[0] };
    Some(m.field(offset))
}

fn member_cells(m: &Model, mb: &FramingMember) -> Vec<String> {
    vec![mb.key.clone(), mb.role.name().to_string(), section_text(m, mb), mb.plies.to_string(), m.field(mb.length()), mb.material.clone()]
}

fn section_text(m: &Model, mb: &FramingMember) -> String {
    tf("{} x {}", &[&m.field(mb.width), &m.field(mb.depth)])
}

fn row_of(m: &Model, mb: &bimcraft_core::model::FramingMember) -> MemberRow {
    MemberRow {
        key: mb.key.clone(),
        role: mb.role.name().into(),
        start: mb.start.map(|x| m.field(x)),
        end: mb.end.map(|x| m.field(x)),
        width: m.field(mb.width),
        depth: m.field(mb.depth),
        plies: mb.plies.to_string(),
        material: mb.material.clone(),
        density: mb.density.map_or_else(String::new, |x| x.to_string()),
    }
}

/// The members table as tabbed text: its headers and every row, as typed.
fn members_text(d: &MembersDraft) -> String {
    let mut out =
        ["Key", "Role", "Start X", "Start Y", "Start Z", "End X", "End Y", "End Z", "Width", "Depth", "Plies", "Material", "Density"]
            .join("\t");
    out.push('\n');
    for row in &d.rows {
        let cells = [
            row.key.as_str(),
            row.role.as_str(),
            row.start[0].as_str(),
            row.start[1].as_str(),
            row.start[2].as_str(),
            row.end[0].as_str(),
            row.end[1].as_str(),
            row.end[2].as_str(),
            row.width.as_str(),
            row.depth.as_str(),
            row.plies.as_str(),
            row.material.as_str(),
            row.density.as_str(),
        ];
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    out
}

fn members_fields(ui: &mut Ui, model: &Model, d: &mut MembersDraft) {
    ui.horizontal(|ui| {
        ui.label(t("System"));
        ui.label(d.system.map_or_else(|| t("none: manual members").to_string(), |id| model.shown(id)));
        ui.separator();
        ui.label(t("Host"));
        ui.label(d.host.map_or_else(|| t("none").to_string(), |id| format!("{} {}", what(model, id), model.shown(id))));
    });
    ui.checkbox(&mut d.prune, t("Remove the system's members whose keys are not here"));
    ui.label(t("One row per member; a blank key is left out."));
    let mut remove = None;
    Grid::new("framing-members-grid").num_columns(14).striped(true).spacing(egui::vec2(6.0, 3.0)).show(ui, |ui| {
        for h in [
            msg!("Key"),
            msg!("Role"),
            msg!("Start X"),
            msg!("Start Y"),
            msg!("Start Z"),
            msg!("End X"),
            msg!("End Y"),
            msg!("End Z"),
            msg!("Width"),
            msg!("Depth"),
            msg!("Plies"),
            msg!("Material"),
            msg!("Density"),
            "",
        ] {
            ui.label(RichText::new(t(h)).small().strong());
        }
        ui.end_row();
        for (i, row) in d.rows.iter_mut().enumerate() {
            ui.add(TextEdit::singleline(&mut row.key).desired_width(95.0));
            ComboBox::from_id_salt(("framing-member-role", i)).selected_text(&row.role).width(95.0).show_ui(ui, |ui| {
                for role in bimcraft_core::framing::Role::ALL {
                    ui.selectable_value(&mut row.role, role.name().to_string(), role.name());
                }
            });
            for (axis, value) in row.start.iter_mut().enumerate() {
                ui.add(TextEdit::singleline(value).desired_width(55.0).hint_text(format!("s{axis}")));
            }
            for (axis, value) in row.end.iter_mut().enumerate() {
                ui.add(TextEdit::singleline(value).desired_width(55.0).hint_text(format!("e{axis}")));
            }
            for value in [&mut row.width, &mut row.depth, &mut row.plies] {
                ui.add(TextEdit::singleline(value).desired_width(50.0));
            }
            ComboBox::from_id_salt(("framing-member-material", i))
                .selected_text(if row.material.is_empty() { t("None") } else { row.material.as_str() })
                .width(110.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut row.material, String::new(), t("None"));
                    for name in model.materials.keys() {
                        ui.selectable_value(&mut row.material, name.clone(), name);
                    }
                });
            ui.add(TextEdit::singleline(&mut row.density).desired_width(55.0));
            if ui.small_button("×").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        d.rows.remove(i);
    }
    if ui.button(t("Insert Member")).clicked() {
        d.rows.push(MemberRow::default());
    }
    if ui
        .button(t("Place by 2 Clicks"))
        .on_hover_text(t("Close the table and draw a member from its start to its end in the plan"))
        .clicked()
    {
        d.place = true;
    }
    if let Some(error) = &d.error {
        ui.colored_label(crate::style::pal().error, error);
    }
}

/// What the dialog of a system that lays beams gives, as `framing_system` takes it: what is left blank is its type's.
fn beam_system_params(model: &Model, d: &SystemDraft) -> Result<Value, String> {
    let direction = d.direction.trim();
    let direction = match direction {
        "" => None,
        given => Some(beams::bearing(Some(given)).map(beams::direction_name).map_err(|_| tf("`{}` is not an angle", &[given]))?),
    };
    let own = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_string());
    let rule = json!({
        "beam_type": own(&d.beam_type), "start": parse_len(model, &d.start)?, "spacing": parse_len(model, &d.spacing)?,
        "end": parse_len(model, &d.end)?, "layout": own(&d.layout), "spacing_rule": d.spacing_rule, "direction": direction,
    });
    Ok(json!({"id": d.id, "name": d.name, "rule": rule}))
}

fn system_run(app: &mut BimApp, model: &Model, d: &mut SystemDraft) -> Result<(), String> {
    if d.beams {
        let mut p = beam_system_params(model, d)?;
        if d.id.is_none() {
            let ty = app.ensure_system_type().ok_or_else(|| app.status.text.clone())?;
            (p["type"], p["host"]) = (json!(ty), json!(d.host));
            if d.name.trim().is_empty() {
                p["name"] = json!(free_system_name(model));
            }
        }
        let made = app.run("framing_system", p).ok_or_else(|| app.status.text.clone())?;
        select_system(app, &made);
        return Ok(());
    }
    let mut rule = serde_json::Map::new();
    if !d.framing_type.trim().is_empty() {
        rule.insert("framing_type".into(), json!(d.framing_type.trim()));
    }
    for (key, text) in [
        ("spacing", &d.spacing),
        ("thickness", &d.thickness),
        ("depth", &d.depth),
        ("header_height", &d.header_height),
        ("offset", &d.offset),
        ("length", &d.length),
    ] {
        if let Some(v) = parse_len(model, text)? {
            rule.insert(key.into(), json!(v));
        }
    }
    if let Some(v) = parse_num(&d.density)? {
        rule.insert("density".into(), json!(v));
    }
    if !d.material.trim().is_empty() {
        rule.insert("material".into(), json!(d.material.trim()));
    }
    if !d.direction.trim().is_empty() {
        rule.insert("direction".into(), json!(d.direction.trim()));
    }
    let mut p = json!({"name": d.name, "kind": d.kind, "rule": rule});
    if d.kind != "manual"
        && let Some(id) = d.host
    {
        p["host"] = json!(id);
    }
    if let Some(at) = parse_point(model, &d.at)? {
        p["at"] = json!(at);
    }
    if let Some(id) = d.id {
        p["id"] = json!(id);
    }
    // OK lays the rule out into members, as Revit's system does: a framed host's own framing, else a grid across the contour.
    p["generate"] = json!(true);
    let made = app.run("framing_system", p).ok_or_else(|| "the framing system was refused".to_string())?;
    select_system(app, &made);
    Ok(())
}

fn select_system(app: &mut BimApp, made: &Value) {
    if let Some(id) = made["id"].as_u64() {
        app.selection = vec![id];
        // The system is what the next action works on: show the contextual Modify tab, as finishing a floor's sketch does,
        // so its Mode panel's Edit Boundary is there at once.
        app.set_tool(Tool::Modify);
        app.raise_context();
    }
    app.status = generated_status(made);
}

/// The status after a system is generated: how many members it has, or the first warning that it could lay none.
pub(crate) fn generated_status(made: &Value) -> Status {
    let members = made["members"].as_array().map_or(0, Vec::len);
    let warnings: Vec<String> = made["generated"]["warnings"]
        .as_array()
        .map(|w| w.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    if members > 0 {
        Status { text: tf("Framing system saved with {} members.", &[&members.to_string()]), error: false, folders: Vec::new() }
    } else if let Some(warning) = warnings.first() {
        Status { text: tf("Framing system saved, but no members: {}", &[warning]), error: true, folders: Vec::new() }
    } else {
        Status { text: t("Framing system saved. It has no contour or host to lay members in.").into(), error: false, folders: Vec::new() }
    }
}

fn members_run(app: &mut BimApp, model: &Model, d: &mut MembersDraft) -> Result<(), String> {
    if d.prune && d.system.is_none() {
        return Err("`prune` needs a system".into());
    }
    let mut members = Vec::new();
    for row in &d.rows {
        let key = row.key.trim();
        if key.is_empty() {
            continue;
        }
        let required = |text: &str, what: &str| -> Result<f64, String> {
            parse_len(model, text)?.ok_or_else(|| tf("`{}`: `{}` is required", &[key, what]))
        };
        let start = [required(&row.start[0], "Start X")?, required(&row.start[1], "Start Y")?, required(&row.start[2], "Start Z")?];
        let end = [required(&row.end[0], "End X")?, required(&row.end[1], "End Y")?, required(&row.end[2], "End Z")?];
        let width = required(&row.width, "Width")?;
        let depth = required(&row.depth, "Depth")?;
        let plies = parse_num(&row.plies)?.unwrap_or(1.0);
        let plies = u32::try_from(plies as u64).unwrap_or(1);
        let density = parse_num(&row.density)?;
        let role =
            bimcraft_core::framing::Role::parse(&row.role).ok_or_else(|| tf("`{}`: `{}` is not a framing role", &[key, &row.role]))?;
        members.push(json!({
            "key": key, "role": role.name(), "start": start, "end": end, "width": width, "depth": depth,
            "plies": plies, "material": row.material, "density": density,
        }));
    }
    let mut p = json!({"members": members, "prune": d.prune});
    if let Some(id) = d.system {
        p["system"] = json!(id);
    }
    if let Some(id) = d.host {
        p["host"] = json!(id);
    }
    let made = app.run("framing_members", p).ok_or_else(|| "the members were refused".to_string())?;
    if let Some(id) = made["members"].as_array().and_then(|a| a.first()).and_then(|m| m["id"].as_u64()) {
        app.selection = vec![id];
    }
    let (created, updated, removed) =
        (made["created"].as_u64().unwrap_or(0), made["updated"].as_u64().unwrap_or(0), made["removed"].as_u64().unwrap_or(0));
    app.status = Status {
        text: tf("Framing members: {} made, {} updated, {} removed.", &[&created.to_string(), &updated.to_string(), &removed.to_string()]),
        error: false,
        folders: Vec::new(),
    };
    Ok(())
}
