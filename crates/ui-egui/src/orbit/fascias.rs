//! Roof: Fascia in the 3D view, as Revit's Place Fascia: the line of a level eave or of a gable's edge under the cursor lights
//! along the whole eave, or up both slopes of the gable, in the pre-selection colour, the line being the roof's underside or its top (Revit's two edges of an eave):
//! the one the fascia going on is on, unless the cursor is right on the other; a click hangs a fascia from it, and a click on an eave that has it already takes it off
//! (Revit's Add/Remove Segments), lit in the error colour. The first click starts a fascia and the clicks after it go on with it on that
//! roof, until Restart Fascia (the Placement panel) starts another; fascias mitre with any other of the same profile whose
//! origin meets theirs (`fascia.rs`, in the core). The Type Selector picks the fascia type, which holds the profile and the
//! material, as Revit's; the Options Bar says which way the fascia goes along a gable: up the slope, or level round the corner to the wall
//! behind (`GableRun`), and the line lit over a gable's edge is that one's. A project with no fascia type says so as the tool starts:
//! the Options Bar then adds the starter boards, the Type Selector lists the loaded profiles (one picked makes its type, and
//! the first click makes the first one's), and Edit Type makes one to open.
//!
//! A placed fascia is selected with a click on it in Modify, as Revit's Modify | Fascias (the fascia, not its roof): its
//! Properties are its type and instance values, Delete takes it alone, Flip About Horizontal Axis and Flip About Vertical
//! Axis turn its profile, and Add/Remove Segments lights each eave of its roof, a click adding it to the fascia or taking
//! it off.

use super::*;
use bimcraft_core::fascia::{self, Fascia, FasciaAt, GableRun, RakeCut};
use serde_json::Value;

/// How near the eave's line, in pixels, the cursor must be to pick it.
const REACH: f64 = 10.0;
/// How near a pick must be to a fascia, mm, to be on it.
const ON_FASCIA: f64 = 5.0;

/// The fascia of roof `hovered` under the pointer, where the pointer is on that roof now: what Modify lights and a click takes.
pub(super) fn hovered(m: &Model, hovered: Option<Id>, h: &sweep_edit::Hover) -> Option<(Id, usize)> {
    let (id, q) = h.under?;
    if hovered != Some(id) {
        return None;
    }
    fascia::which(m, id, q, ON_FASCIA).map(|i| (id, i))
}

/// The line fascia `f` of roof `roof` has, or would have, along edge `edge`: the roof's own, or a level return's.
fn line_along(base: &Model, roof: Id, f: &Fascia, edge: usize) -> Vec<[P3; 2]> {
    let on_eave = fascia::eave_line(base, roof, edge, f.at).is_some();
    match f.gable {
        GableRun::Return if !on_eave => fascia::level::return_lines(base, roof, f, edge),
        _ => fascia::edge_line(base, roof, edge, f.at),
    }
}

/// What a click of Add/Remove Segments on eave `edge` of roof `roof` would run for its fascia `n`: the eave taken off it
/// where it runs on it (the fascia gone with its last), else added. The line lit is the fascia's own, its top or bottom.
fn segment_aim(base: &Model, roof: Id, n: usize, edge: usize) -> Option<FasciaAim> {
    let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
    let f = r.fascias.get(n)?;
    let removing = f.edges.contains(&edge);
    // One it runs on lights though its return is gone from it, to be taken off.
    let line = match line_along(base, roof, f, edge) {
        line if line.is_empty() && removing => fascia::edge_line(base, roof, edge, f.at),
        line => line,
    };
    let line = Some(line).filter(|l| !l.is_empty())?;
    let (command, params) = match (removing, f.edges.len()) {
        (true, 1) => ("fascia_remove", json!({"roof": roof, "fascia": n})),
        (true, _) => {
            let edges: Vec<usize> = f.edges.iter().copied().filter(|k| *k != edge).collect();
            ("fascia_modify", json!({"roof": roof, "fascia": n, "edges": edges}))
        }
        (false, _) => {
            let mut edges = f.edges.clone();
            edges.push(edge);
            ("fascia_modify", json!({"roof": roof, "fascia": n, "edges": edges}))
        }
    };
    Some(FasciaAim { roof, edge, at: f.at, line, command, params, removing, other_way: false })
}

/// Whether pixel `at` is on an eave or a gable's edge (of roof `of`, if given), whichever way it faces the view of `aim`.
pub(super) fn on_an_edge(aim: &by_camera::Aim, at: (f64, f64), of: Option<Id>) -> bool {
    fascia::eave_at(aim.model, aim.sight.uncut(), at, REACH, &|id| of.is_none_or(|r| r == id) && (aim.shown)(id)).is_some()
}

/// The three ways the foot of a board up a gable is cut, as its End Cut lists them.
const VERTICAL: &str = msg!("Vertical");
const HORIZONTAL: &str = msg!("Horizontal");
const PERPENDICULAR: &str = msg!("Perpendicular");

/// The two ways a fascia goes along a gable, as the Options Bar and Along a Gable list them.
const FOLLOWS_ROOF: &str = msg!("Follows Roof");
const LEVEL_RETURN: &str = msg!("Level Return");
/// A Return Length left blank.
const TO_WALL: &str = msg!("To wall");

fn gable_label(run: GableRun) -> &'static str {
    match run {
        GableRun::Roof => t(FOLLOWS_ROOF),
        GableRun::Return => t(LEVEL_RETURN),
    }
}

fn cut_label(cut: RakeCut) -> &'static str {
    match cut {
        RakeCut::Vertical => VERTICAL,
        RakeCut::Horizontal => HORIZONTAL,
        RakeCut::Perpendicular => PERPENDICULAR,
    }
}

/// Over the loaded profiles in a list of fascia types: picking one makes its type.
pub(crate) const FROM_PROFILES: &str = msg!("New type from a loaded profile");

/// The eave a click would give or take a fascia: the roof, its edge, the line on it, the command and what it is given.
pub(crate) struct FasciaAim {
    pub(crate) roof: Id,
    pub(crate) edge: usize,
    pub(crate) at: FasciaAt,
    /// Stretch by stretch: a level eave's one, a gable's one up each slope.
    pub(crate) line: Vec<[P3; 2]>,
    pub(crate) command: &'static str,
    pub(crate) params: Value,
    pub(crate) removing: bool,
    /// The edge has this fascia already, going the other way along the gable: a click says where that is changed.
    other_way: bool,
}

impl BimApp {
    /// The fascia type Roof: Fascia places, as Revit's: the one the Type Selector picked while the project still has it, else
    /// its first.
    pub(crate) fn fascia_type(&self) -> Option<String> {
        let all = &self.session.model.types.fascia;
        self.types.get("fascia").filter(|t| all.contains_key(*t)).cloned().or_else(|| all.keys().next().cloned())
    }

    /// Whether Roof: Fascia is on in a project with no fascia type to place.
    pub(crate) fn fascia_wants_type(&self) -> bool {
        self.tool == Tool::Fascia && self.session.model.types.fascia.is_empty()
    }

    /// The loaded profiles no fascia type carries yet, each `Family : Type`: picked where a fascia type is, one makes its type.
    /// One a gutter type carries is a gutter's, so none is made of it unasked.
    pub(crate) fn fascia_profiles(&self) -> Vec<String> {
        let m = &self.session.model;
        let carried = |f: &str, ty: &str| {
            m.types.fascia.values().any(|t| t.profile == f && t.profile_type == ty)
                || m.types.gutter.values().any(|t| t.profile == f && t.profile_type == ty)
        };
        bimcraft_core::family::profile::choices(m)
            .into_iter()
            .map(|c| (c.family, c.type_name))
            // One with no outline drawn yet has nothing to carry.
            .filter(|(f, ty)| !carried(f, ty) && m.families.get(f).is_some_and(|x| !x.profile.is_empty()))
            .map(|(f, ty)| format!("{f} : {ty}"))
            .collect()
    }

    /// The fascia type a loaded profile `label` (as [`Self::fascia_profiles`] names it) makes: named as it, with a number after
    /// where another type has the name; with what `type` is given for it.
    fn fascia_type_of(&self, label: &str) -> Option<(String, Value)> {
        let (family, ty) = label.split_once(" : ")?;
        let taken = &self.session.model.types.fascia;
        let name = std::iter::once(label.to_string())
            .chain((2..).map(|n| format!("{label} {n}")))
            .take(taken.len() + 1)
            .find(|n| !taken.contains_key(n))?;
        let params = json!({"category": "fascia", "name": name, "profile": family, "profile_type": ty});
        Some((name, params))
    }

    /// Makes that fascia type, and gives its name.
    pub(crate) fn fascia_type_from(&mut self, label: &str) -> Option<String> {
        let (name, params) = self.fascia_type_of(label)?;
        self.run("type", params).map(|_| name)
    }

    /// Gives a project with no fascia type one, for Edit Type to open on: its first loaded profile's, else the starter boards.
    pub(crate) fn ensure_fascia_type(&mut self) -> bool {
        if !self.session.model.types.fascia.is_empty() {
            return true;
        }
        match self.fascia_profiles().first().cloned() {
            Some(profile) => self.fascia_type_from(&profile).is_some(),
            None => self.run("fascia_starters", json!({})).is_some(),
        }
    }

    /// Says what Roof: Fascia needs in a project with no fascia type: when the tool starts, and again where a click asks.
    pub(crate) fn say_fascia_wants_type(&mut self) {
        let text = match self.fascia_profiles().first() {
            None => {
                t("This project has no fascia type yet. Click Add 1x6 and 1x8 on the Options Bar to start with plain boards.").to_string()
            }
            Some(profile) => tf(
                "This project has no fascia type yet: the first click on an eave makes one of the profile {}. Pick another at the top of Properties, or click Add 1x6 and 1x8 on the Options Bar.",
                &[profile],
            ),
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// Roof: Fascia's Options Bar: which way it goes along a gable, and in a project with no fascia type, the starter boards.
    pub(crate) fn fascia_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Along a gable:"));
        let list = egui::ComboBox::from_id_salt("fascia-gable").selected_text(gable_label(self.fascia_gable)).show_ui(ui, |ui| {
            for (run, _) in GableRun::ALL {
                ui.selectable_value(&mut self.fascia_gable, run, gable_label(run));
            }
        });
        let tip = "Follows Roof: up the gable's slope to the peak. Level Return: round the eave's corner and level back to the wall behind, as on a half dormer";
        list.response.on_hover_text(t(tip)).labelled_by(l.id);
        if !self.fascia_wants_type() {
            return;
        }
        ui.label(t("No fascia type in this project yet."));
        if ui.button(t("Add 1x6 and 1x8")).clicked() && self.run("fascia_starters", json!({})).is_some() {
            self.status = Status {
                text: t("Added fascia types 1x6 and 1x8. Click a roof's eave or gable edge to run a fascia along it.").into(),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// Roof: Fascia's aim, and Add/Remove Segments', in the view of `aim`; none while another tool is on or off every eave.
    pub(super) fn fascia_hover(&mut self, aim: &by_camera::Aim) {
        let base = aim.model;
        if let Tool::FasciaSegments { roof, fascia: n } = self.tool {
            self.orbit.fascia = aim.at.and_then(|at| {
                let (r, edge, _) = fascia::eave_at(base, aim.sight, at, REACH, &|id| id == roof && (aim.shown)(id))?;
                segment_aim(base, r, n, edge)
            });
            return;
        }
        if self.tool != Tool::Fascia {
            self.orbit.fascia = None;
            self.fascia_current = None;
            return;
        }
        let type_name = self.fascia_type().unwrap_or_default();
        self.orbit.fascia = aim.at.and_then(|at| {
            let (roof, edge, line) = fascia::eave_for(base, aim.sight, at, REACH, aim.shown, &type_name, self.fascia_current)?;
            self.fascia_aim(base, roof, edge, line)
        });
    }

    /// What a click on line `at` of eave `edge` of roof `roof` would run: the eave taken off the fascia of the picked
    /// profile on that line that has it, or added to the fascia the clicks go on with, or a new fascia of the picked
    /// profile there.
    fn fascia_aim(&self, base: &Model, roof: Id, edge: usize, at: FasciaAt) -> Option<FasciaAim> {
        let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
        // With no type yet the eave lights all the same; the click makes one or says what is missing (`place_fascia`).
        let type_name = self.fascia_type().unwrap_or_default();
        let gable = self.fascia_gable;
        let on_eave = fascia::eave_line(base, roof, edge, at).is_some();
        let this_profile = |f: &Fascia| f.type_name == type_name && f.at == at;
        // One that goes the other way along a gable already isn't gone on with.
        let this_way = |f: &Fascia| f.gable == gable || !fascia::level::on_gable(base, r, f);
        // A fascia of this profile with the eave already: a click takes it off. Else the one the clicks go on with, on this
        // roof: a click adds the eave to it.
        let has = r.fascias.iter().position(|f| this_profile(f) && f.edges.contains(&edge));
        let current = self
            .fascia_current
            .filter(|(id, _)| *id == roof)
            .and_then(|(_, g)| r.fascias.iter().position(|f| f.guid == g && this_profile(f) && this_way(f)));
        let new = Fascia { type_name: type_name.clone(), at, gable, edges: vec![edge], ..Fascia::default() };
        let own = has.and_then(|j| r.fascias.get(j));
        let other_way = !on_eave && own.is_some_and(|f| f.gable != gable);
        let line = match line_along(base, roof, own.unwrap_or(&new), edge) {
            line if line.is_empty() && own.is_some() => fascia::edge_line(base, roof, edge, at),
            line => line,
        };
        let line = Some(line).filter(|l| !l.is_empty())?;
        let way = GableRun::ALL.iter().find(|(run, _)| *run == gable).map_or("roof", |(_, name)| *name);
        let (command, params, removing) = match (has, current.and_then(|j| r.fascias.get(j).map(|f| (j, f)))) {
            (Some(j), _) => match r.fascias.get(j) {
                Some(f) if f.edges.len() > 1 => {
                    let edges: Vec<usize> = f.edges.iter().copied().filter(|k| *k != edge).collect();
                    ("fascia_modify", json!({"roof": roof, "fascia": j, "edges": edges}), true)
                }
                _ => ("fascia_remove", json!({"roof": roof, "fascia": j}), true),
            },
            (None, Some((j, f))) => {
                let mut edges = f.edges.clone();
                edges.push(edge);
                let mut p = json!({"roof": roof, "fascia": j, "edges": edges});
                if f.gable != gable && !on_eave {
                    p["gable"] = json!(way);
                }
                ("fascia_modify", p, false)
            }
            (None, None) => {
                let at = serde_json::to_value(at).unwrap_or(Value::Null);
                ("fascia", json!({"roof": roof, "edges": [edge], "type": type_name, "at": at, "gable": way}), false)
            }
        };
        Some(FasciaAim { roof, edge, at, line, command, params, removing: removing && !other_way, other_way })
    }

    /// The lines of the roof's edges the fascia picked runs along.
    pub(super) fn fascia_lines_picked(&self) -> Vec<[P3; 2]> {
        let m = &self.session.model;
        let Some((roof, n)) = self.fascia_lit_alone() else { return Vec::new() };
        let Some(Element::Roof(r)) = m.elements.get(roof) else { return Vec::new() };
        let Some(f) = r.fascias.get(n) else { return Vec::new() };
        f.edges.iter().flat_map(|edge| line_along(m, roof, f, *edge)).collect()
    }

    /// The fascia picked, or the one Add/Remove Segments works on: lit alone, over its roof.
    pub(crate) fn fascia_lit_alone(&self) -> Option<(Id, usize)> {
        match self.tool {
            Tool::FasciaSegments { roof, fascia } => Some((roof, fascia)),
            _ => self.fascia_sel,
        }
    }

    /// What the 3D view tints as selected: the selection with its groups' members, less the wall of a sweep picked and the
    /// roof of a fascia picked, which are lit alone (`sweep_edit.rs`, [`Self::paint_fascia_selected`]).
    pub(crate) fn lit_in_3d(&self) -> Vec<Id> {
        let alone = [
            self.sweep_in_hand().or(self.reveal.sel).map(|(wall, _)| wall),
            self.fascia_lit_alone().or(self.gutter_sel).map(|(roof, _)| roof),
        ];
        let mut lit = self.lit_selection();
        lit.retain(|id| !alone.contains(&Some(*id)));
        lit
    }

    /// The fascia under the pointer tinted in the hover's colour, and the one picked as the selection is, each over its roof,
    /// which isn't.
    pub(crate) fn paint_fascia_selected(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let picked = self.fascia_lit_alone();
        if let Some(hot) = self.orbit.sweep_edit.hot.filter(|h| Some(*h) != picked) {
            self.paint_fascia_over(p, screen, hot, canvas_pal().hover);
        }
        if let Some(picked) = picked {
            self.paint_fascia_over(p, screen, picked, pal().accent);
        }
    }

    fn paint_fascia_over(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2, (roof, n): (Id, usize), ink: Color32) {
        let m = &self.session.model;
        let Some(Element::Roof(r)) = m.elements.get(roof) else { return };
        let Some(f) = r.fascias.get(n) else { return };
        let tint = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 150);
        sweep_edit::paint_tris(p, &fascia::preview(m, roof, f), screen, tint);
    }

    /// The eave's line under the cursor lit along the whole eave, as Revit lights what a click would pick: in the
    /// pre-selection colour, or the error colour where the click takes a fascia off.
    pub(crate) fn paint_fascia(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.fascia.as_ref() else { return };
        // The canvas's pre-selection colour, a 6 px strip with a translucent halo, as Roof: Gutter lights its edge.
        let ink = if aim.removing { canvas_pal().error } else { canvas_pal().hover };
        for stroke in [Stroke::new(12.0, ink.gamma_multiply(0.3)), Stroke::new(6.0, ink)] {
            for [a, b] in aim.line.iter().map(|s| s.map(screen)).filter(|s| s.iter().all(|p| p.is_finite())) {
                p.line_segment([a, b], stroke);
            }
        }
    }

    /// A click of Roof: Fascia: the eave under the cursor given its fascia, or one it has taken off. Says why
    /// where it can't be.
    pub(crate) fn place_fascia(&mut self) {
        // With no fascia type, the click makes one of the project's first loaded profile; with none loaded, says what to do.
        let first = if self.fascia_wants_type() { self.fascia_profiles().first().and_then(|p| self.fascia_type_of(p)) } else { None };
        if self.fascia_wants_type() && first.is_none() {
            self.say_fascia_wants_type();
            return;
        }
        // A click on white space finishes placing, as Revit's: the fascia ends and the tool goes back to Modify.
        let Some(aim) = self.orbit.fascia.take() else {
            self.finish_placing();
            return;
        };
        let _ = (aim.edge, aim.at);
        if aim.other_way {
            self.status = Status {
                text: t("This edge has this fascia already, going the other way along the gable. Select the fascia and change Along a Gable in Properties.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        let before = self.session.history().len();
        match first {
            Some((name, made)) => {
                let mut params = aim.params;
                params["type"] = json!(name);
                // The type and its first fascia, one step to undo.
                self.status = match self.exec_batch(msg!("Roof: Fascia"), &[("type", made), (aim.command, params)]) {
                    Ok(_) => Status::default(),
                    Err(text) => Status { text, error: true, folders: Vec::new() },
                };
            }
            None => {
                self.run(aim.command, aim.params);
            }
        }
        // A fascia just started is the one the clicks after go on with.
        if aim.command == "fascia"
            && self.session.history().len() > before
            && let Some(Element::Roof(r)) = self.session.model.elements.get(aim.roof)
            && let Some(f) = r.fascias.last()
        {
            self.fascia_current = Some((aim.roof, f.guid));
        }
    }

    /// A Modify click picked `picked`: the fascia under the cursor is selected with its roof, as Revit selects the fascia
    /// and not the roof; else none is. A wall sweep picked first keeps it.
    pub(super) fn fascia_pick_up(&mut self, base: &Model, picked: &[Id]) {
        self.fascia_sel = match (picked, self.orbit.sweep_edit.under) {
            // Tab went on past the fascia to its roof: the roof is what's picked.
            ([id], Some((under, q)))
                if *id == under
                    && self.selection == [*id]
                    && self.sweep_sel.is_none()
                    && self.orbit.sweep_edit.passed.is_none_or(|(past, _)| past != *id) =>
            {
                fascia::which(base, *id, q, ON_FASCIA).map(|i| (*id, i))
            }
            _ => None,
        };
    }

    /// The fascia Modify | Fascias works on: the one Add/Remove Segments has in hand, else the one selected.
    pub(crate) fn fascia_in_hand(&self) -> Option<(Id, usize)> {
        match self.tool {
            Tool::FasciaSegments { roof, fascia } => Some((roof, fascia)),
            _ => self.fascia_sel,
        }
    }

    /// A click of Add/Remove Segments: the eave lit added to the fascia in hand, or taken off it; its last taken off, the
    /// fascia goes and the tool ends.
    pub(crate) fn fascia_segments_click(&mut self) {
        let Tool::FasciaSegments { roof, .. } = self.tool else { return };
        let Some(aim) = self.orbit.fascia.take() else {
            self.status = Status {
                text: t("Click an eave or gable edge of the fascia's roof to add it to the fascia, or one it runs on to take it off.")
                    .into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        };
        let gone = aim.command == "fascia_remove";
        self.run(aim.command, aim.params);
        if gone {
            self.fascia_sel = None;
            self.set_tool(Tool::Modify);
            self.selection = vec![roof];
        }
    }

    /// Whether fascia `n` of roof `roof` runs up a gable, so that it has an end cut.
    fn fascia_climbs(&self, roof: Id, n: usize) -> bool {
        let m = &self.session.model;
        matches!(m.elements.get(roof), Some(Element::Roof(r)) if r.fascias.get(n).is_some_and(|f| fascia::rake::climbs(m, r, f)))
    }

    /// Fascia `n` of roof `roof` with `key` set to `value`, one `fascia_modify`.
    fn fascia_set(&mut self, roof: Id, n: usize, key: &str, value: Value) {
        let mut p = json!({"roof": roof, "fascia": n});
        p[key] = value;
        self.run("fascia_modify", p);
    }

    /// Modify | Place Fascia's Placement panel while Roof: Fascia is on (Restart Fascia), and Modify | Fascias' Profile
    /// panel while a fascia is selected (Add/Remove Segments and the two flips).
    pub(crate) fn fascia_panels(&mut self, ui: &mut Ui) {
        if let Some((roof, n)) = self.fascia_in_hand() {
            let Some(f) = self.session.model.elements.get(roof).and_then(|e| match e {
                Element::Roof(r) => r.fascias.get(n).cloned(),
                _ => None,
            }) else {
                return;
            };
            crate::ribbon::panel(ui, msg!("Profile"), |ui| {
                let tip =
                    msg!("Add/Remove Segments: click an eave of the roof to run this fascia along it, or one it runs on to take it off");
                let on = matches!(self.tool, Tool::FasciaSegments { .. });
                if crate::big_button(ui, Icon::SweepAddRemove, msg!("Add/Remove Segments"), on, tip).clicked() {
                    self.set_tool(Tool::FasciaSegments { roof, fascia: n });
                    self.fascia_sel = Some((roof, n));
                }
                let tip = msg!("Flip About Horizontal Axis: the profile turned upside down about the fascia's run");
                if crate::big_button(ui, Icon::Flip, msg!("Flip About Horizontal Axis"), f.upside_down, tip).clicked() {
                    self.fascia_set(roof, n, "upside_down", json!(!f.upside_down));
                }
                let tip = msg!("Flip About Vertical Axis: the profile turned to face the other way, in toward the roof or out");
                if crate::big_button(ui, Icon::Flip, msg!("Flip About Vertical Axis"), f.flip, tip).clicked() {
                    self.fascia_set(roof, n, "flip", json!(!f.flip));
                }
            });
            // Greyed on a board with no gable to climb, so that the ribbon keeps its shape from one fascia to the next.
            let climbs = self.fascia_climbs(roof, n);
            let chosen = climbs.then(|| cut_label(f.rake_cut));
            crate::ribbon::yielding_choice(ui, msg!("End Cut"), chosen, |ui| {
                ui.add_enabled_ui(climbs, |ui| {
                    for (cut, name) in RakeCut::ALL {
                        let (icon, label, tip) = match cut {
                            RakeCut::Vertical => (
                                Icon::CutVertical,
                                VERTICAL,
                                msg!("Vertical (plumb cut): the foot of a board up a gable, covering the end of the eave's fascia"),
                            ),
                            RakeCut::Horizontal => (
                                Icon::CutHorizontal,
                                HORIZONTAL,
                                msg!("Horizontal (level cut): the foot of a board up a gable, to land on a level cornice"),
                            ),
                            RakeCut::Perpendicular => (
                                Icon::CutPerpendicular,
                                PERPENDICULAR,
                                msg!("Perpendicular (square cut): the foot of a board up a gable, square to its length"),
                            ),
                        };
                        let r = crate::big_button(ui, icon, label, climbs && f.rake_cut == cut, tip);
                        if r.on_disabled_hover_text(t("End Cut is for a board up a gable edge")).clicked() && f.rake_cut != cut {
                            self.fascia_set(roof, n, "rake_cut", json!(name));
                        }
                    }
                });
            });
            return;
        }
        if self.tool != Tool::Fascia {
            return;
        }
        crate::ribbon::panel(ui, msg!("Placement"), |ui| {
            let tip = msg!("Restart Fascia: the next click starts a new fascia, rather than going on with the last one");
            if crate::big_button(ui, Icon::SweepRestart, msg!("Restart Fascia"), false, tip).clicked() {
                self.fascia_current = None;
            }
        });
    }

    /// A selected fascia's Properties, as Revit's: its type, picked here, and its instance values (Vertical and Horizontal
    /// Profile Offset, Angle, Mark), with its Length read only; each edit one `fascia_modify`.
    pub(crate) fn fascia_properties(&mut self, ui: &mut Ui, roof: Id, n: usize) {
        let m = Arc::clone(&self.session.model);
        let Some(Element::Roof(r)) = m.elements.get(roof) else { return };
        let Some(f) = r.fascias.get(n) else { return };
        let mut picked = None;
        let mut made_of = None;
        let profiles = self.fascia_profiles();
        ui.horizontal(|ui| {
            let l = ui.label(t("Type"));
            let r = egui::ComboBox::from_id_salt(("fascia-type", roof, n)).selected_text(&f.type_name).width(ui.available_width()).show_ui(
                ui,
                |ui| {
                    for name in m.types.fascia.keys() {
                        if ui.selectable_label(*name == f.type_name, name).clicked() && *name != f.type_name {
                            picked = Some(name.clone());
                        }
                    }
                    if !profiles.is_empty() {
                        ui.label(egui::RichText::new(t(FROM_PROFILES)).small().strong().color(pal().muted));
                    }
                    for profile in &profiles {
                        if ui.selectable_label(false, profile).clicked() {
                            made_of = Some(profile.clone());
                        }
                    }
                },
            );
            r.response.labelled_by(l.id);
        });
        if let Some(name) = picked {
            self.fascia_set(roof, n, "type", json!(name));
        }
        // A loaded profile picked: its type made and given to the fascia, one step to undo.
        if let Some((name, params)) = made_of.and_then(|profile| self.fascia_type_of(&profile)) {
            let given = ("fascia_modify", json!({"roof": roof, "fascia": n, "type": name}));
            self.status = match self.exec_batch(msg!("Fascia Type"), &[("type", params), given]) {
                Ok(_) => Status::default(),
                Err(text) => Status { text, error: true, folders: Vec::new() },
            };
        }
        ui.horizontal(|ui| {
            ui.label(format!("{} (1)", crate::lang::category("fascia", true)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Edit Type")).clicked() {
                    self.edit_type();
                }
            });
        });
        let units = m.units;
        // The key each row edits, its label, the text it shows, and how what is typed reads.
        let length = |s: &str| units.parse(s).map(|v| json!(v));
        let angle = |s: &str| s.trim().trim_end_matches('°').trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| json!(v));
        let mark = |s: &str| Some(json!(s.trim()));
        type Read<'a> = &'a dyn Fn(&str) -> Option<Value>;
        // To the wall when blank, as its hint says.
        let to_wall = |s: &str| match s.trim() {
            "" => Some(Value::Null),
            s => units.parse(s).map(|v| json!(v)),
        };
        let climbs = self.fascia_climbs(roof, n);
        let on_gable = fascia::level::on_gable(&m, r, f);
        let mut cut = None;
        let mut way = None;
        // Under group headers, as a wall sweep's and a soffit's: where it hangs, how long it runs, what it is called.
        type Row<'a> = (&'a str, &'a str, String, Read<'a>);
        let mut constraints: Vec<Row> = vec![
            ("vertical", msg!("Vertical Profile Offset"), units.with_unit(f.vertical), &length),
            ("horizontal", msg!("Horizontal Profile Offset"), units.with_unit(f.horizontal), &length),
            ("angle", msg!("Angle"), format!("{}°", f.angle), &angle),
        ];
        if climbs && f.rake_cut == RakeCut::Horizontal {
            constraints.push(("rake_cut_offset", msg!("End Cut Offset"), units.with_unit(f.rake_cut_offset), &length));
        }
        if on_gable && f.gable == GableRun::Return {
            let shown = f.return_length.map_or_else(String::new, |l| units.with_unit(l));
            constraints.push(("return_length", msg!("Return Length"), shown, &to_wall));
        }
        let mut change = None;
        let identity: Vec<Row> = vec![("mark", msg!("Mark"), f.mark.clone(), &mark)];
        for (i, (group, rows)) in [(msg!("Constraints"), constraints), (msg!("Identity Data"), identity)].into_iter().enumerate() {
            if i == 1 {
                crate::properties::group_header(ui, t("Dimensions"), true);
                crate::properties::grid(ui, ("fascia-dimensions", roof, n), |ui| {
                    ui.label(t("Length"));
                    ui.label(units.with_unit(fascia::length(&m, roof, n)));
                    ui.end_row();
                });
            }
            crate::properties::group_header(ui, t(group), true);
            crate::properties::grid(ui, ("fascia-properties", roof, n, i), |ui| {
                if i == 0 && on_gable {
                    let l = ui.label(t("Along a Gable"));
                    let list =
                        egui::ComboBox::from_id_salt(("fascia-way", roof, n)).selected_text(gable_label(f.gable)).show_ui(ui, |ui| {
                            for (run, name) in GableRun::ALL {
                                if ui.selectable_label(run == f.gable, gable_label(run)).clicked() && run != f.gable {
                                    way = Some(name);
                                }
                            }
                        });
                    list.response.labelled_by(l.id);
                    ui.end_row();
                }
                if i == 0 && climbs {
                    let l = ui.label(t("End Cut"));
                    let label = |c: RakeCut| t(cut_label(c));
                    let list = egui::ComboBox::from_id_salt(("fascia-cut", roof, n)).selected_text(label(f.rake_cut)).show_ui(ui, |ui| {
                        for (c, name) in RakeCut::ALL {
                            if ui.selectable_label(c == f.rake_cut, label(c)).clicked() && c != f.rake_cut {
                                cut = Some(name);
                            }
                        }
                    });
                    list.response.labelled_by(l.id);
                    ui.end_row();
                }
                for (key, label, current, read) in rows {
                    let l = ui.label(t(label));
                    let hint = if key == "return_length" { t(TO_WALL) } else { "" };
                    if let Some(typed) = self.field(ui, roof, &format!("fascia-{n}-{key}"), current, l.id, hint) {
                        change = Some((key, read(&typed), typed));
                    }
                    ui.end_row();
                }
            });
        }
        if let Some(name) = cut {
            self.fascia_set(roof, n, "rake_cut", json!(name));
        }
        if let Some(name) = way {
            self.fascia_set(roof, n, "gable", json!(name));
        }
        match change {
            Some((key, Some(v), _)) => self.fascia_set(roof, n, key, v),
            Some((_, None, typed)) => {
                self.status = Status { text: tf("`{}` is not a value here", &[typed.trim()]), error: true, folders: Vec::new() };
            }
            None => {}
        }
    }

    /// The fascia picked, as Modify | Fascias has it: its roof and its index.
    #[cfg(test)]
    pub(crate) fn fascia_selected(&self) -> Option<(Id, usize)> {
        self.fascia_sel
    }

    /// Fascia `n` of roof `roof` picked, as a click on it in Modify does.
    #[cfg(test)]
    pub(crate) fn select_fascia(&mut self, roof: Id, n: usize) {
        self.selection = vec![roof];
        self.fascia_sel = Some((roof, n));
    }

    /// The line a click would hang a fascia from (or take one off), lit, and whether it would take one off.
    #[cfg(test)]
    pub(crate) fn fascia_lit(&self) -> Option<([P3; 2], FasciaAt, bool)> {
        self.orbit.fascia.as_ref().and_then(|a| Some((*a.line.first()?, a.at, a.removing)))
    }

    /// How many stretches of an edge are lit: a gable's two slopes.
    #[cfg(test)]
    pub(crate) fn fascia_lit_stretches(&self) -> usize {
        self.orbit.fascia.as_ref().map_or(0, |a| a.line.len())
    }
}
