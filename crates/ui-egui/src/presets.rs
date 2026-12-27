//! What the window offers, and the layouts a user keeps: the discipline (Architecture, MEP, Structural, Landscape, Team), which
//! says the tabs it starts with; the tabs, panels and tools the user took out (Edit Tools); and presets, each of these with
//! where the palettes are and the layout, under a name. All of it the window's, kept in `settings.json`, never in a project. The same in both profiles: Rev's ribbon leaves
//! out and edits its buttons as BIMCraft's Tools palette does its rows (`ribbon::tool_rules`).

use std::collections::BTreeSet;

use bimcraft_i18n::msg;
use egui::containers::menu::MenuButton;
use egui::{Button, RichText, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::dock::{Docking, Palette, Policy};
use crate::lang::t;
use crate::style::{Profile, pal};
use crate::{BimApp, TABS, Tab};

/// The most presets kept, and the longest name one has.
pub const MOST: usize = 32;
const NAME: usize = 64;
/// The most tools a palette leaves out, and the longest name one has.
const HIDDEN: usize = 256;
const TOOL: usize = 64;
/// The most panel keys a file may hide, and the longest key one has (`tab:<tab>/<panel>`).
pub const MOST_PANELS: usize = 512;
pub const PANEL_KEY: usize = 160;
/// The most tabs a file may hide: BIMCraft's and as many plugins'.
const MOST_TABS: usize = 128;

/// Whose work the window is laid out for: the tabs it shows. Every discipline has Architecture, Insert, Annotate, View, Manage and
/// the rest of what all of them use ([`Discipline::tabs_hidden`] names only what is another's); Team has every tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Discipline {
    Architecture,
    Mep,
    Structural,
    Landscape,
    /// Everything: the default, so nobody loses a tool they had.
    #[default]
    Team,
}

/// The tabs that are one discipline's or another's, by name, with the disciplines that show them (Team shows all). A tab not here
/// is everyone's. A name may be of a tab this version doesn't draw yet: it takes its place when it comes.
const DISCIPLINE_TABS: [(&str, &[Discipline]); 9] = [
    ("Structure", &[Discipline::Structural]),
    ("Plumbing", &[Discipline::Mep]),
    ("HVAC", &[Discipline::Mep]),
    ("Electrical", &[Discipline::Mep]),
    ("Lightning Protection", &[Discipline::Mep]),
    ("Data", &[Discipline::Mep]),
    ("Massing", &[Discipline::Architecture, Discipline::Landscape]),
    ("Site", &[Discipline::Architecture, Discipline::Landscape]),
    ("Irrigation", &[Discipline::Landscape]),
];

impl Discipline {
    pub const ALL: [Discipline; 5] =
        [Discipline::Architecture, Discipline::Mep, Discipline::Structural, Discipline::Landscape, Discipline::Team];

    pub fn name(self) -> &'static str {
        match self {
            Discipline::Architecture => msg!("Architecture"),
            Discipline::Mep => msg!("MEP"),
            Discipline::Structural => msg!("Structural"),
            Discipline::Landscape => msg!("Landscape"),
            Discipline::Team => msg!("Team"),
        }
    }

    /// What it shows, in a line.
    pub fn about(self) -> &'static str {
        match self {
            Discipline::Architecture => msg!("The building and its masses, without the structure and services tabs"),
            Discipline::Mep => msg!("Plumbing, electrical, lightning protection and data, with the building they go in"),
            Discipline::Structural => msg!("Beams, foundations, framing and reinforcement, with the building they carry"),
            Discipline::Landscape => msg!("The site and its masses, with the building that stands on it"),
            Discipline::Team => msg!("Every tab and every tool"),
        }
    }

    /// What the settings file keeps.
    pub fn code(self) -> &'static str {
        match self {
            Discipline::Architecture => "architecture",
            Discipline::Mep => "mep",
            Discipline::Structural => "structural",
            Discipline::Landscape => "landscape",
            Discipline::Team => "team",
        }
    }

    pub fn from_code(code: &str) -> Option<Discipline> {
        Discipline::ALL.into_iter().find(|d| d.code() == code)
    }

    /// The tabs it leaves out, by their English names: the other disciplines'.
    pub fn tabs_hidden(self) -> BTreeSet<String> {
        let others = |shown: &[Discipline]| self != Discipline::Team && !shown.contains(&self);
        DISCIPLINE_TABS.iter().filter(|(_, shown)| others(shown)).map(|(tab, _)| tab.to_string()).collect()
    }
}

/// The tabs a settings file (or a preset) hides, by name (`Structure`, `plugin:<name>`), no longer than a panel's key.
pub fn tabs_from_json(v: &Value) -> BTreeSet<String> {
    names_from_json(v, MOST_TABS, PANEL_KEY)
}

/// The tools a settings file leaves out of the palette: names a tool's length, as many as there could be.
pub fn hidden_from_json(v: &Value) -> BTreeSet<String> {
    names_from_json(v, HIDDEN, TOOL)
}

/// The panels a settings file (or a preset) hides: keys of `tab:<tab>/<panel>`, no longer than [`PANEL_KEY`], at most
/// [`MOST_PANELS`] of them. Anything else is left out.
pub fn panels_from_json(v: &Value) -> BTreeSet<String> {
    names_from_json(v, MOST_PANELS, PANEL_KEY).into_iter().filter(|k| k.starts_with("tab:") && k.contains('/')).collect()
}

fn names_from_json(v: &Value, most: usize, longest: usize) -> BTreeSet<String> {
    let names = v.as_array().into_iter().flatten().filter_map(Value::as_str);
    names.filter(|n| !n.is_empty() && n.chars().count() <= longest).take(most).map(String::from).collect()
}

/// A layout the user keeps by a name: where the palettes are and which are closed, the panels and tools the window shows, its
/// profile, the discipline and the layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub docking: Docking,
    /// The tabs left out, by name.
    pub tabs_hidden: BTreeSet<String>,
    /// The ribbon panels taken out of the window (`tab:<tab>/<panel>`).
    pub panels_hidden: BTreeSet<String>,
    /// The tools left out of the palette and the ribbon.
    pub hidden: BTreeSet<String>,
    /// The interface the preset was kept in; None for one from before profiles were part of a preset: applying it leaves the
    /// window's profile alone.
    pub profile: Option<Profile>,
    pub discipline: Discipline,
    pub compact: bool,
}

impl Preset {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "name": self.name,
            "palettes": self.docking.to_json(&Palette::known()),
            "tabs_hidden": self.tabs_hidden,
            "panels_hidden": self.panels_hidden,
            "tools_hidden": self.hidden,
            "discipline": self.discipline.code(),
            "layout": if self.compact { "compact" } else { "floating" },
        });
        if let Some(profile) = self.profile {
            v["profile"] = json!(profile.code());
        }
        v
    }

    fn from_json(v: &Value) -> Option<Preset> {
        let name = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.chars().count() <= NAME)?;
        Some(Preset {
            name: name.to_string(),
            // A preset keeps exactly the palettes it was saved with: one added since stays closed.
            docking: Docking::from_json(&v["palettes"], Policy::Preset, &Palette::known()),
            tabs_hidden: tabs_from_json(&v["tabs_hidden"]),
            panels_hidden: panels_from_json(&v["panels_hidden"]),
            hidden: hidden_from_json(&v["tools_hidden"]),
            profile: v["profile"].as_str().and_then(Profile::from_code),
            // One from before there were disciplines kept a project's scale, which hid no tab: it is a team's.
            discipline: v["discipline"].as_str().and_then(Discipline::from_code).unwrap_or_default(),
            compact: v["layout"] == "compact",
        })
    }

    /// Its line in Settings: the profile it is kept in (the window's while it has none), how many palettes it shows, how many
    /// panels it hides, and its discipline.
    pub fn summary(&self, window: Profile) -> String {
        let palettes = Palette::known().into_iter().filter(|p| self.docking.shown(*p)).count();
        let profile = self.profile.unwrap_or(window).name();
        crate::lang::tf(
            "{} · {} palettes · {} panels hidden · {}",
            &[profile, &palettes.to_string(), &self.panels_hidden.len().to_string(), t(self.discipline.name())],
        )
    }

    /// The standard view of the preset's profile: its layout (`Docking::default` for BIMCraft, `Docking::revit` for Rev, and the
    /// window's while the preset has no profile), no hidden tabs, panels or tools, Team and the floating layout. The name and the profile
    /// are the preset's own: `window` is only what an old preset without one borrows.
    pub(crate) fn reset_to_standard(&mut self, window: Profile) {
        let profile = self.profile.unwrap_or(window);
        self.docking = match profile {
            Profile::BimCraft => Docking::default(),
            Profile::Rev => Docking::revit(),
            Profile::Archicad => Docking::archicad(),
        };
        self.tabs_hidden.clear();
        self.panels_hidden.clear();
        self.hidden.clear();
        self.discipline = Discipline::Team;
        self.compact = false;
    }
}

/// The presets a settings file keeps, as hostile as any file: each needs a name, a name is kept once, `MOST` at most.
pub fn presets_from_json(v: &Value) -> Vec<Preset> {
    let mut out: Vec<Preset> = Vec::new();
    for p in v.as_array().into_iter().flatten().filter_map(Preset::from_json) {
        if out.len() < MOST && !out.iter().any(|q| q.name == p.name) {
            out.push(p);
        }
    }
    out
}

/// A preset being edited: its saved name and the draft the dialog changes. The window is not touched until the preset is used.
#[derive(Clone)]
pub struct PresetEditor {
    pub name: String,
    pub draft: Preset,
}

impl BimApp {
    /// Edit Tools on or off. Done writes the window's arrangement into the preset the window wears, if one is chosen: Edit Tools is
    /// where a preset's palette layout, panels and tools are arranged, and Done is what keeps them.
    pub(crate) fn edit_tools(&mut self, on: bool) {
        self.editing_tools = on;
        if on {
            return;
        }
        let name = self.active_preset.clone().filter(|name| self.presets.iter().any(|p| p.name == *name));
        match name {
            Some(name) => {
                let _ = self.save_preset(&name);
            }
            None => {
                self.active_preset = None;
                self.status = crate::Status {
                    text: t("The window keeps this layout; save it as a preset to come back to it after another one").to_string(),
                    error: false,
                    folders: Vec::new(),
                };
            }
        }
    }

    /// Lays the window out for `d`: the tabs it shows, in place of those shown now. The panels and tools taken out one by one stay
    /// out, and the palettes and the project are as they were.
    pub(crate) fn pick_discipline(&mut self, d: Discipline) {
        (self.discipline, self.tabs_hidden) = (d, d.tabs_hidden());
        self.active_preset = None;
    }

    /// Whether the window shows `tab`: every one in Edit Tools, where each has its box; else those not taken out.
    pub(crate) fn tab_shown(&self, tab: Tab) -> bool {
        self.editing_tools || !self.tab_taken_out(tab)
    }

    /// Whether `tab` is out of the window: the discipline's doing or the user's. The contextual tab never is.
    pub(crate) fn tab_taken_out(&self, tab: Tab) -> bool {
        tab != Tab::Context && self.tabs_hidden.contains(&self.tab_name(tab))
    }

    /// The box of `tab` ticked or cleared in Edit Tools. The last tab left stays: a window with none has nowhere to go back to.
    pub(crate) fn toggle_tab(&mut self, tab: Tab) {
        let name = self.tab_name(tab);
        if self.tabs_hidden.remove(&name) {
            return;
        }
        if TABS.iter().filter(|(t, ..)| !self.tab_taken_out(*t)).any(|(t, ..)| *t != tab) {
            self.tabs_hidden.insert(name);
        }
    }

    /// Opens a tab that is shown when the open one is not (its discipline left, its box cleared): the first of those there are.
    pub(crate) fn leave_hidden_tab(&mut self) {
        let first = TABS.iter().map(|(t, ..)| *t).find(|t| self.tab_shown(*t)).unwrap_or(Tab::Architecture);
        if !self.tab_shown(self.tab) {
            self.tab = first;
        }
        if !self.tab_shown(self.back) {
            self.back = first;
        }
    }

    /// Puts the window as `p` keeps it: its profile first (the layout is drawn by it), then the palettes, the tabs, the panels, the
    /// tools, the discipline and the layout.
    pub(crate) fn apply_preset(&mut self, p: &Preset) {
        if let Some(profile) = p.profile {
            self.change_profile(profile);
        }
        self.docking = p.docking.clone();
        self.tabs_hidden = p.tabs_hidden.clone();
        self.panels_hidden = p.panels_hidden.clone();
        self.tools_hidden = p.hidden.clone();
        self.discipline = p.discipline;
        self.compact = p.compact;
        self.active_preset = Some(p.name.clone());
    }

    /// The preset as the window is now, under `name`: what Update from Current Layout and Save Preset keep.
    fn preset_now(&self, name: &str) -> Preset {
        Preset {
            name: name.to_string(),
            docking: self.docking.clone(),
            tabs_hidden: self.tabs_hidden.clone(),
            panels_hidden: self.panels_hidden.clone(),
            hidden: self.tools_hidden.clone(),
            profile: Some(self.profile),
            discipline: self.discipline,
            compact: self.compact,
        }
    }

    /// Keeps the layout now under `name`, in place of a preset of that name: true when it was kept.
    fn save_preset(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME {
            self.preset_note = Some(t("A preset needs a name, of at most 64 letters").to_string());
            return false;
        }
        let p = self.preset_now(name);
        let kept_name = p.name.clone();
        match self.presets.iter().position(|q| q.name == p.name) {
            Some(i) => self.presets[i] = p,
            None if self.presets.len() < MOST => self.presets.push(p),
            None => {
                self.preset_note = Some(t("That is as many presets as are kept: delete one first").to_string());
                return false;
            }
        }
        self.preset_note = None;
        // The preset is the window as it is now, so it is the one the window wears: the title bar's chip says so.
        self.active_preset = Some(kept_name);
        true
    }

    /// The chip on the title bar: the discipline, and under it the disciplines and the user's presets, to switch at any time.
    pub(crate) fn preset_chip(&mut self, ui: &mut Ui) {
        let chip = Button::new(RichText::new(t(self.discipline.name())).color(pal().app_bar_text))
            .fill(pal().app_bar_hover)
            .min_size(vec2(64.0, 24.0));
        MenuButton::from_button(chip).ui(ui, |ui| {
            ui.label(RichText::new(t("Presets")).strong());
            if self.discipline_choices(ui) {
                ui.close();
            }
            if !self.presets.is_empty() {
                ui.separator();
                ui.label(RichText::new(t("My presets")).strong());
                for p in self.presets.clone() {
                    let active = self.active_preset.as_deref() == Some(p.name.as_str());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // The preset applied is ticked; the others keep the tick's room.
                        ui.label(if active { RichText::new("✓").color(pal().accent) } else { RichText::new(" ") });
                        if ui.selectable_label(active, &p.name).clicked() {
                            self.apply_preset(&p);
                            ui.close();
                        }
                    });
                }
            }
            ui.separator();
            let edit = if self.editing_tools { msg!("Done Editing Tools") } else { msg!("Edit Tools") };
            if ui.button(t(edit)).clicked() {
                self.edit_tools(!self.editing_tools);
                ui.close();
            }
            if ui.button(t("Manage Presets…")).clicked() {
                self.settings_page = Some(crate::settings::Page::Interface);
                ui.close();
            }
        });
    }

    /// A radio button for each discipline, the window's picked, with what it shows in its tooltip. Whether one was picked.
    pub(crate) fn discipline_choices(&mut self, ui: &mut Ui) -> bool {
        let mut picked = false;
        for d in Discipline::ALL {
            if ui.radio(self.discipline == d, t(d.name())).on_hover_text(t(d.about())).clicked() {
                self.pick_discipline(d);
                picked = true;
            }
        }
        picked
    }

    /// Settings > User Interface's presets: the disciplines, each preset to use, edit or delete, the layout now kept under a
    /// name, and every tool and panel back.
    pub(crate) fn presets_section(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            self.discipline_choices(ui);
        });
        ui.label(
            RichText::new(t("A preset of your own keeps its palettes, tabs, panels, tools and profile: save one, then Edit it"))
                .small()
                .color(pal().muted),
        );
        ui.label(
            RichText::new(t("Select a preset, arrange the window in Edit Tools, then Done keeps it in that preset"))
                .small()
                .color(pal().muted),
        );
        let window = self.profile;
        let mut gone = None;
        let mut opening = None;
        for (i, p) in self.presets.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                let active = self.active_preset.as_deref() == Some(p.name.as_str());
                ui.label(if active { RichText::new("●").color(pal().accent) } else { RichText::new("○").color(pal().muted) });
                ui.label(&p.name);
                if ui.button(t("Use")).clicked() {
                    self.apply_preset(p);
                }
                if ui.button(t("Edit")).clicked() {
                    opening = Some(PresetEditor { name: p.name.clone(), draft: p.clone() });
                }
                if ui.button(t("Delete")).clicked() {
                    gone = Some(i);
                }
            });
            ui.label(RichText::new(p.summary(window)).small().color(pal().muted));
        }
        if let Some(editor) = opening {
            self.preset_editor = Some(editor);
        }
        if let Some(i) = gone {
            if self.active_preset.as_deref() == Some(self.presets[i].name.as_str()) {
                self.active_preset = None;
            }
            self.presets.remove(i);
        }
        ui.horizontal(|ui| {
            let label = ui.label(t("Preset name:"));
            ui.add(TextEdit::singleline(&mut self.preset_name).desired_width(180.0)).labelled_by(label.id);
            if ui
                .button(t("Save Preset"))
                .on_hover_text(t(
                    "The palettes, the tabs, the panels and the tools shown, the profile and the layout, kept under this name",
                ))
                .clicked()
            {
                let name = self.preset_name.clone();
                if self.save_preset(&name) {
                    // A name kept would make the next Save replace this preset: the next starts blank, a new one.
                    self.preset_name.clear();
                }
            }
        });
        ui.label(RichText::new(t("A new name makes a new preset; the same name replaces it")).small().color(pal().muted));
        if let Some(note) = &self.preset_note {
            ui.label(RichText::new(note).color(pal().error));
        }
        ui.horizontal(|ui| {
            if !self.tabs_hidden.is_empty() && ui.button(t("Show Every Tab")).clicked() {
                self.tabs_hidden.clear();
            }
            if !self.tools_hidden.is_empty() && ui.button(t("Show Every Tool")).clicked() {
                self.tools_hidden.clear();
            }
            if !self.panels_hidden.is_empty() && ui.button(t("Show Every Panel")).clicked() {
                self.panels_hidden.clear();
            }
        });
    }

    /// The preset editor: what the preset keeps, for the user to change without touching the window. Cancel (or the corner's
    /// close) leaves the preset as it was; OK keeps the draft, which the next Use puts on the window.
    pub(crate) fn preset_editor_window(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.preset_editor.clone() else { return };
        let mut draft = editor.draft.clone();
        let title = crate::lang::tf("Preset: {}", &[&editor.name]);
        let mut close = false;
        let mut ok = false;
        let mut reset = false;
        let mut update = false;
        let r = crate::popup::Modal::new(egui::Id::unique("preset-editor"), title).icon(crate::icons::Icon::Interface).width(560.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(t("This preset keeps its own palettes, panels and profile")).color(pal().muted));
                    ui.add_space(4.0);
                    crate::settings::heading(ui, msg!("Profile"));
                    ui.horizontal(|ui| {
                        for profile in Profile::ALL {
                            // A preset from before profiles were kept in them has none: neither is picked until the user picks one.
                            if ui.radio(draft.profile == Some(profile), profile.name()).clicked() {
                                draft.profile = Some(profile);
                            }
                        }
                    });
                    crate::settings::heading(ui, msg!("Discipline"));
                    ui.horizontal(|ui| {
                        for d in Discipline::ALL {
                            if ui.radio(draft.discipline == d, t(d.name())).on_hover_text(t(d.about())).clicked() {
                                (draft.discipline, draft.tabs_hidden) = (d, d.tabs_hidden());
                            }
                        }
                    });
                    crate::settings::heading(ui, msg!("Tabs"));
                    ui.horizontal_wrapped(|ui| {
                        for (tab, label, _) in TABS {
                            let mut on = !draft.tabs_hidden.contains(&self.tab_name(tab));
                            if ui.checkbox(&mut on, t(label)).changed() {
                                if on {
                                    draft.tabs_hidden.remove(&self.tab_name(tab));
                                } else {
                                    draft.tabs_hidden.insert(self.tab_name(tab));
                                }
                            }
                        }
                    });
                    crate::settings::heading(ui, msg!("Palettes"));
                    // The Tools palette is the tools' surface, not a palette: as the ribbon, it is not a box here; a preset keeps the
                    // layout's Tools as it is when it is saved or updated.
                    for p in Palette::switchable() {
                        let mut on = draft.docking.shown(p);
                        if ui.checkbox(&mut on, p.title()).changed() {
                            draft.docking.show(p, on);
                        }
                    }
                    crate::settings::heading(ui, msg!("Panels"));
                    ui.label(RichText::new(t("Tick the panels this preset shows; Find still has their tools")).small().color(pal().muted));
                    self.panel_tree(ui, &mut draft.panels_hidden);
                    crate::settings::heading(ui, msg!("Tools"));
                    ui.label(crate::lang::tf("{} hidden; edit them in Edit Tools after Use", &[&draft.hidden.len().to_string()]));
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if ui.button(t("Cancel")).clicked() {
                            close = true;
                        }
                        if ui.add(crate::popup::primary(t("OK"))).clicked() {
                            ok = true;
                        }
                        if ui
                            .button(t("Reset to Standard View"))
                            .on_hover_text(t("Reset the preset to the standard view, keeping its profile"))
                            .clicked()
                        {
                            reset = true;
                        }
                        if ui.button(t("Update from Current Layout")).clicked() {
                            update = true;
                        }
                    });
                });
            },
        );
        if update {
            draft = self.preset_now(&editor.name);
        }
        if reset {
            // The profile is the user's choice in this dialog and stays: the layout is the standard one for it.
            draft.reset_to_standard(self.profile);
        }
        if let Some(mut kept) = self.preset_editor.take() {
            if ok {
                kept.draft = draft;
                if let Some(slot) = self.presets.iter_mut().find(|p| p.name == kept.name) {
                    *slot = kept.draft;
                }
            } else if !close && !r.should_close() {
                kept.draft = draft;
                self.preset_editor = Some(kept);
            }
        }
    }

    /// The Panels section of the preset editor: each tab, and under it its panels as boxes to tick (ticked shows the panel). The
    /// keys are drawn grouped by tab, as the window has met them; a plugin's tab and panels are listed as its manifest names them.
    fn panel_tree(&self, ui: &mut Ui, hidden: &mut BTreeSet<String>) {
        let known = self.known_panel_keys();
        let mut keys: BTreeSet<String> = self.panel_keys.iter().chain(hidden.iter()).chain(known.iter()).cloned().collect();
        keys.retain(|k| k.starts_with("tab:") && k.contains('/'));
        let mut tabs: std::collections::BTreeMap<String, BTreeSet<String>> = std::collections::BTreeMap::new();
        for key in keys {
            let Some((tab, panel)) = key["tab:".len()..].split_once('/') else { continue };
            tabs.entry(tab.to_string()).or_default().insert(panel.to_string());
        }
        if tabs.is_empty() {
            ui.label(RichText::new(t("The window has not drawn a panel yet")).small().color(pal().muted));
            return;
        }
        for (tab, panels) in tabs {
            let label = crate::ribbon::tab_label(&tab);
            ui.label(RichText::new(label).strong());
            ui.indent(("preset-panels", &tab), |ui| {
                for panel in panels {
                    let key = format!("tab:{tab}/{panel}");
                    let mut on = !hidden.contains(&key);
                    if ui.checkbox(&mut on, t(&panel)).changed() {
                        if on {
                            hidden.remove(&key);
                        } else {
                            hidden.insert(key);
                        }
                    }
                }
            });
        }
    }

    /// The body of a tab every panel of which is hidden: says so, and brings them all back with a button.
    pub(crate) fn empty_tab_notice(&mut self, ui: &mut Ui, tab: &str) {
        ui.label(RichText::new(t("Every panel of this tab is hidden.")).color(pal().muted));
        if ui.button(t("Show the panels")).clicked() {
            let prefix = format!("tab:{tab}/");
            self.panels_hidden.retain(|key| !key.starts_with(&prefix));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_read_back_as_written_and_a_hostile_list_reads_as_sense() {
        let p = Preset {
            name: "Documentation".into(),
            docking: Docking::revit(),
            panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
            hidden: BTreeSet::from(["Door".to_string()]),
            profile: Some(Profile::Rev),
            tabs_hidden: BTreeSet::from(["Data".to_string()]),
            discipline: Discipline::Architecture,
            compact: true,
        };
        assert_eq!(presets_from_json(&json!([p.to_json()])), std::slice::from_ref(&p));
        let long = "x".repeat(NAME + 1);
        let hostile = json!([{"name": ""}, {"name": long}, {"no": "name"}, p.to_json(), p.to_json(), {"name": "B", "discipline": "huge", "scale": "sketch", "tools_hidden": [1, "", "Wall"]}]);
        let read = presets_from_json(&hostile);
        assert_eq!(read.len(), 2, "unnamed, too long and twice-named are left out");
        assert_eq!((read[1].discipline, read[1].hidden.iter().map(String::as_str).collect::<Vec<_>>()), (Discipline::Team, vec!["Wall"]));
        let many = Value::Array((0..100).map(|i| json!({"name": format!("p{i}")})).collect());
        assert_eq!(presets_from_json(&many).len(), MOST);
    }

    #[test]
    fn every_discipline_shows_what_all_use_and_its_own_and_team_shows_everything() {
        let hidden = |d: Discipline| d.tabs_hidden();
        assert!(hidden(Discipline::Team).is_empty());
        for d in Discipline::ALL {
            for tab in ["Architecture", "Insert", "Annotate", "Collaborate", "View", "Manage", "PyAddins", "Modify"] {
                assert!(!hidden(d).contains(tab), "{d:?} shows {tab}");
            }
            assert_eq!(Discipline::from_code(d.code()), Some(d));
        }
        for (d, own, others) in [
            (Discipline::Architecture, "Massing", "Structure"),
            (Discipline::Mep, "Plumbing", "Structure"),
            (Discipline::Structural, "Structure", "Plumbing"),
            (Discipline::Landscape, "Site", "Electrical"),
        ] {
            assert!(!hidden(d).contains(own) && hidden(d).contains(others), "{d:?}");
        }
        assert_eq!(Discipline::from_code("sketch"), None, "a scale of before is no discipline: the window has every tab");
    }
}
