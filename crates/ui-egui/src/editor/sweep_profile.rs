//! Select Profile in the family document: a Sweep's (or a Void Sweep's) profile taken from a profile family in place of one
//! drawn (`sweep.family`, `family::profile::ProfileUse`). The drop-down beside Edit Profile lists <By Sketch>, the profiles the
//! family nests and the project's; one of the project's goes into the family at Finish, so Cancel leaves nothing behind. Load
//! Profile reads one from a file; Edit Profile, with one picked, opens its document over the family's. Its outline is drawn on
//! the profile's plane as soon as it is picked. Properties' Profile group places and sizes it, while the sweep is made and
//! when a finished one is selected, each number with "=" (`nested::Rows`). The core does the work (`family::profile`).
use super::document::group;
use super::nested::{MAKING, Rows, SWEEP, parameter_rows, settable, width};
use super::*;
use crate::adaptive_editor::NestedSlot;
use crate::icons::Icon;
use bimcraft_core::family::profile::ProfileUse;
use bimcraft_core::family::{Frame, Val, nested};
use bimcraft_core::geom::P2;

/// The profile family a sweep being made takes its profile from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picked {
    pub(crate) used: ProfileUse,
    /// The project's family, which Finish copies into this one; none, one it nests already.
    pub(crate) from_project: Option<Arc<Family>>,
}

/// A picked profile's loops, kept with what they were worked out from.
pub(crate) struct Outline {
    of: Picked,
    values: BTreeMap<String, Val>,
    /// Its loops, each closed, and where its origin is.
    loops: Result<Placed, String>,
}

/// A type of a profile on its way into the family, and the finished sweep it is for; none, the one being made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) family: String,
    pub(crate) type_name: String,
    pub(crate) form: Option<usize>,
}

/// A profile's loops on its plane, and where its origin falls.
pub(super) type Placed = (Vec<Vec<P2>>, P2);

/// What the list picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Sketch,
    Family(String, String),
    /// The project's, in place of the one of that name the family nests, which differs: asked about first.
    Replace(String, String),
}

/// The profile families a sweep may take, each with its types: those the family nests, then the project's others.
#[derive(Default)]
pub(super) struct Choices {
    nested: Vec<(String, String)>,
    /// Whether the family nests another of the name, which picking this one replaces.
    project: Vec<(String, String, bool)>,
}

/// How many profiles the list shows with no filter over it.
const UNFILTERED: usize = 12;

/// A profile's type as the lists show it.
fn label(family: &str, type_name: &str) -> String {
    format!("{family} : {type_name}")
}

/// Whether two profiles are the same but for the ids their parts were given and how their numbers are written (a script's 20,
/// the editor's 20.0).
fn same(a: &Family, b: &Family) -> bool {
    fn bare(v: &mut Value) {
        match v {
            Value::Object(o) => {
                for k in ["id", "guid", "placed_origin"] {
                    o.remove(k);
                }
                o.values_mut().for_each(bare);
            }
            Value::Array(a) => a.iter_mut().for_each(bare),
            Value::Number(n) => *v = n.as_f64().into(),
            _ => {}
        }
    }
    let plain = |f: &Family| {
        let mut v = serde_json::to_value(f).unwrap_or_default();
        bare(&mut v);
        v
    };
    a == b || plain(a) == plain(b)
}

/// The family's profile and the project's of its name as last compared, and whether they are the [`same`]: the lists ask on
/// every frame.
pub(crate) type Compared = std::cell::RefCell<BTreeMap<String, (Family, Family, bool)>>;

/// `f`'s types, if it is a profile that has been drawn.
fn types<'a>(name: &'a str, f: &'a Family) -> impl Iterator<Item = (String, String)> + 'a {
    let drawn = f.is_profile() && !f.profile.is_empty();
    f.types.keys().filter(move |_| drawn).map(move |ty| (name.to_string(), ty.clone()))
}

/// `u` made a use of type `type_name` of profile `family` (`definition`): where it stands is kept, and what it sets of the
/// parameters that one has too.
fn change(u: &mut ProfileUse, family: String, type_name: String, definition: &Family) {
    (u.family, u.type_name) = (family, type_name);
    keep_known(u, definition);
}

/// What `u` sets that profile `definition` hasn't let go.
fn keep_known(u: &mut ProfileUse, definition: &Family) {
    u.params.retain(|k, _| definition.parameters.iter().any(|p| p.name == *k));
}

impl FamilyEditor {
    /// The profiles a sweep of this family may take, `project` the open project's families.
    pub(super) fn profile_choices(&self, project: &BTreeMap<String, Family>) -> Choices {
        let here = self.name.trim();
        Choices {
            nested: self.nested.iter().flat_map(|n| types(&n.name, &n.family)).collect(),
            project: project
                .iter()
                .filter(|(name, f)| f.is_profile() && name.as_str() != here)
                .filter_map(|(name, f)| match nested::find(&self.nested, name) {
                    Some(n) if self.same_profile(name, &n.family, f) => None,
                    n => Some((name, f, n.is_some())),
                })
                .flat_map(|(name, f, replaces)| types(name, f).map(move |(name, ty)| (name, ty, replaces)))
                .collect(),
        }
    }

    /// Whether profile `name`, the family's own `here`, is the `project`'s; compared again only once either has changed.
    fn same_profile(&self, name: &str, here: &Family, project: &Family) -> bool {
        let mut compared = self.compared.borrow_mut();
        match compared.get(name) {
            Some((a, b, answer)) if a == here && b == project => *answer,
            _ => {
                let answer = same(here, project);
                compared.insert(name.to_string(), (here.clone(), project.clone(), answer));
                answer
            }
        }
    }

    /// The definition of profile `family` a choice names: the one nested, else the project's, to be copied in.
    fn profile_definition(&self, project: &BTreeMap<String, Family>, family: &str) -> Option<(Family, bool)> {
        match nested::find(&self.nested, family) {
            Some(n) => Some((n.family.clone(), false)),
            None => project.get(family).map(|f| (f.clone(), true)),
        }
    }

    /// `choice` made the profile of the sweep being made; the lines drawn for it wait, and come back with <By Sketch>. One that
    /// can't be swept is refused, saying why, and what was picked stays.
    pub(super) fn pick_profile(&mut self, project: &BTreeMap<String, Family>, choice: Choice) -> Result<(), String> {
        let found = match &choice {
            Choice::Sketch | Choice::Replace(..) => None,
            Choice::Family(family, _) => self.profile_definition(project, family),
        };
        if let Choice::Replace(family, type_name) = choice {
            self.replace_profile(family, type_name, None);
            return Ok(());
        }
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        let was = s.profile.clone();
        match (choice, found) {
            (Choice::Sketch, _) => s.profile = None,
            (Choice::Family(family, type_name), Some((f, new))) => {
                let mut used = s.profile.take().map(|p| p.used).unwrap_or_default();
                change(&mut used, family, type_name, &f);
                s.profile = Some(Picked { used, from_project: new.then(|| Arc::new(f)) });
            }
            (Choice::Family(..) | Choice::Replace(..), _) => {}
        }
        self.work_out_picked();
        if let Some(why) = self.picked_problem() {
            if let Some(s) = self.sketch.as_mut() {
                s.profile = was;
            }
            return Err(why);
        }
        Ok(())
    }

    /// The project's profile `family` asked for in place of the family's own of that name, then type `type_name` of it picked:
    /// for finished sweep `form`, or the one being made.
    fn replace_profile(&mut self, family: String, type_name: String, form: Option<usize>) {
        self.profile_wanted = Some(Wanted { family, type_name, form });
        self.ask.replace_profile = true;
    }

    /// The picked profile's loops worked out for the type previewed, unless they are already.
    fn work_out_picked(&mut self) {
        let Some(s) = self.sketch.as_ref() else { return };
        let Some(of) = s.profile.clone() else {
            if let Some(s) = self.sketch.as_mut() {
                s.outline = None;
            }
            return;
        };
        let values = self.values();
        if s.outline.as_ref().is_some_and(|o| o.of == of && o.values == values) {
            return;
        }
        let loops = self.family().and_then(|mut f| {
            if let Some(p) = &of.from_project {
                f.nested.push(nested::NestedFamily { name: of.used.family.clone(), family: Family::clone(p), ..Default::default() });
            }
            // Each closed, drawn as a line round.
            let round = |mut r: Vec<P2>| {
                r.extend(r.first().copied());
                r
            };
            let regions = f.used_profile(&of.used, &values)?;
            let at = |e: &Expr| crate::adaptive_editor::worth(e, &values).unwrap_or_default();
            let origin = P2(at(&of.used.offset[0]), at(&of.used.offset[1]));
            Ok((regions.into_iter().flat_map(|r| std::iter::once(r.outer).chain(r.holes)).map(round).collect(), origin))
        });
        if let Some(s) = self.sketch.as_mut() {
            s.outline = Some(Outline { of, values, loops });
        }
    }

    /// `choice` made the profile of finished sweep `i`, which takes one from a family already; the project's is copied in.
    fn change_profile(&mut self, project: &BTreeMap<String, Family>, i: usize, choice: Choice) -> Result<(), String> {
        let (family, type_name) = match choice {
            Choice::Family(family, type_name) => (family, type_name),
            Choice::Replace(family, type_name) => {
                self.replace_profile(family, type_name, Some(i));
                return Ok(());
            }
            Choice::Sketch => return Ok(()),
        };
        let Some((f, new)) = self.profile_definition(project, &family) else { return Ok(()) };
        let (nested, forms) = (self.nested.clone(), self.forms.clone());
        if new {
            self.nest(&family, f.clone(), None, &BTreeMap::new())?;
        }
        if let Some(u) = self.forms.get_mut(i).and_then(|ft| ft.original.sweep.as_mut()).and_then(|s| s.family.as_mut()) {
            change(u, family, type_name, &f);
        }
        // Built as the type previewed: refused where the profile can't follow the path, the sweep as it was.
        let values = self.values();
        let mine = format!("form {}:", i + 1);
        let built = self.family().and_then(|f| match f.pieces(&values) {
            Err(e) if e.contains(&mine) => Err(e),
            _ => Ok(()),
        });
        if built.is_err() {
            (self.nested, self.forms) = (nested, forms);
        }
        built
    }

    /// The profile picked for the sweep being made, if it is the project's, copied into the family.
    pub(super) fn take_picked(&mut self) -> Result<(), String> {
        let Some(p) = self.sketch.as_ref().and_then(|s| s.profile.as_ref()) else { return Ok(()) };
        let Some(f) = p.from_project.clone() else { return Ok(()) };
        let name = p.used.family.clone();
        if nested::find(&self.nested, &name).is_none() {
            self.nest(&name, Family::clone(&f), None, &BTreeMap::new())?;
            if let Some(s) = self.sketch.as_mut() {
                s.taken.push(name);
            }
        }
        if let Some(p) = self.sketch.as_mut().and_then(|s| s.profile.as_mut()) {
            p.from_project = None;
        }
        Ok(())
    }

    /// Edit Profile with one picked: its document asked for over this one, whose sweep waits as it is.
    pub(super) fn edit_picked(&mut self) -> Result<(), String> {
        self.take_picked()?;
        self.open_nested = self.sketch.as_ref().and_then(|s| s.profile.as_ref()).map(|p| p.used.family.clone());
        Ok(())
    }

    /// Every sweep's use of nested profile `name`, the one being made's too.
    fn uses<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a ProfileUse> {
        let made = self.sketch.as_ref().and_then(|s| s.profile.as_ref()).map(|p| &p.used);
        let edited = self.sketch.as_ref().and_then(|s| s.index);
        let finished = self.forms.iter().enumerate().filter(move |(i, _)| Some(*i) != edited);
        finished.filter_map(|(_, f)| f.original.sweep.as_ref()?.family.as_ref()).chain(made).filter(move |u| u.family == name)
    }

    /// How many sweeps, finished or being made, take their profile from nested family `name`.
    pub(super) fn sweeps_of(&self, name: &str) -> usize {
        self.uses(name).count()
    }

    /// The profiles copied in for a sweep that ended up without them (it was cancelled, or took another) out again.
    pub(super) fn drop_taken(&mut self, taken: &[String]) {
        for name in taken {
            if self.sweeps_of(name) == 0 {
                self.nested.retain(|n| n.name != *name);
            }
        }
    }

    /// The nested families loaded again: every sweep lets go what it sets that its profile no longer has, which is said
    /// (`notice`). A type is never lost so: the core keeps those the family had.
    pub(super) fn profiles_reloaded(&mut self) {
        let FamilyEditor { nested, forms, sketch, .. } = self;
        let edited = sketch.as_ref().and_then(|s| s.index);
        let made = sketch.as_mut().and_then(|s| {
            s.outline = None;
            s.profile.as_mut()
        });
        let finished = forms.iter_mut().enumerate().filter(|(i, _)| Some(*i) != edited);
        let finished = finished.filter_map(|(_, ft)| ft.original.sweep.as_mut()?.family.as_mut());
        let mut lost: BTreeMap<String, (std::collections::BTreeSet<String>, usize)> = BTreeMap::new();
        for u in made.map(|p| &mut p.used).into_iter().chain(finished) {
            let Some(n) = nested::find(nested, &u.family) else { continue };
            let before: Vec<String> = u.params.keys().cloned().collect();
            keep_known(u, &n.family);
            let gone: Vec<String> = before.into_iter().filter(|k| !u.params.contains_key(k)).collect();
            if !gone.is_empty() {
                let (names, sweeps) = lost.entry(u.family.clone()).or_default();
                names.extend(gone);
                *sweeps += 1;
            }
        }
        if let Some((family, (names, sweeps))) = lost.into_iter().next() {
            let names = names.into_iter().collect::<Vec<_>>().join(", ");
            self.notice = Some(tf(
                "{} no longer has {}, which sweeps of this family set ({}): they follow its types now.",
                &[&family, &names, &sweeps.to_string()],
            ));
        }
    }

    /// The outline of the profile picked for the sweep being made, sized for the type previewed, and the plane it is on; none
    /// with none picked, or while the path doesn't chain or the profile can't be made ([`FamilyEditor::picked_problem`]).
    pub(crate) fn picked_outline(&mut self) -> Option<(Frame, Placed)> {
        self.work_out_picked();
        self.sketch.as_ref()?.profile.as_ref()?;
        let frame = self.profile_planes().into_iter().next()?;
        Some((frame, self.sketch.as_ref()?.outline.as_ref()?.loops.clone().ok()?))
    }

    /// Why the picked profile can't be made with what is set of it, as last worked out.
    fn picked_problem(&self) -> Option<String> {
        self.sketch.as_ref()?.outline.as_ref()?.loops.as_ref().err().cloned()
    }
}

/// The list of profiles, `now` shown, <By Sketch> in it where a sketch may be the profile: what was picked. Named by `name`
/// where no label beside it does.
pub(super) fn list(ui: &mut Ui, (salt, width): (&str, f32), now: Option<&ProfileUse>, choices: &Choices, name: Name) -> Option<Choice> {
    let mut picked = None;
    let sketch = matches!(name, Name::Own(_));
    let shown = now.map_or_else(|| t("<By Sketch>").to_string(), |u| label(&u.family, &u.type_name));
    let many = choices.nested.len() + choices.project.len() > UNFILTERED;
    // Open while a filter is typed: a pick closes it.
    let list = ComboBox::from_id_salt(salt).selected_text(shown.clone()).width(width).truncate();
    let c = list.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let key = UiId::unique("sweep-profile-filter");
        let mut filter = String::new();
        if many {
            filter = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
            let r = ui.add(TextEdit::singleline(&mut filter).hint_text(t("Filter")).desired_width(200.0));
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(key, filter.clone()));
        }
        let wanted = filter.trim().to_lowercase();
        let fits = |f: &str, ty: &str| wanted.is_empty() || label(f, ty).to_lowercase().contains(&wanted);
        let heading = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).small().color(pal().muted));
        if sketch && wanted.is_empty() && ui.selectable_label(now.is_none(), t("<By Sketch>")).clicked() {
            picked = Some(Choice::Sketch);
        }
        let nested: Vec<_> = choices.nested.iter().filter(|(f, ty)| fits(f, ty)).collect();
        if !nested.is_empty() {
            heading(ui, t("In this family"));
        }
        for (f, ty) in nested {
            let on = now.is_some_and(|u| u.family == *f && u.type_name == *ty);
            if ui.push_id("nested", |ui| ui.selectable_label(on, label(f, ty))).inner.clicked() {
                picked = Some(Choice::Family(f.clone(), ty.clone()));
            }
        }
        let project: Vec<_> = choices.project.iter().filter(|(f, ty, _)| fits(f, ty)).collect();
        if !project.is_empty() {
            heading(ui, t("In the project"));
        }
        for (f, ty, replaces) in project {
            let on = !replaces && now.is_some_and(|u| u.family == *f && u.type_name == *ty);
            let tip = if *replaces {
                t("The project's, which differs from this family's: it takes that one's place")
            } else {
                t("The project's: a copy of it goes into this family")
            };
            if ui.push_id("project", |ui| ui.selectable_label(on, label(f, ty))).inner.on_hover_text(tip).clicked() {
                let (f, ty) = (f.clone(), ty.clone());
                picked = Some(if *replaces { Choice::Replace(f, ty) } else { Choice::Family(f, ty) });
            }
        }
        if picked.is_some() {
            ui.data_mut(|d| d.remove::<String>(key));
            ui.close();
        }
    });
    match name {
        Name::Label(id) => {
            // Cut to the palette's width, its name in full.
            c.response.labelled_by(id).on_hover_text(&shown);
        }
        Name::Own(tip) => {
            let enabled = ui.is_enabled();
            c.response.widget_info(|| {
                let mut info = WidgetInfo::labeled(egui::Role::ComboBox, enabled, t("Select Profile"));
                info.current_text_value = Some(shown.clone());
                info
            });
            let full = if now.is_some() { format!("{shown}\n{tip}") } else { tip.to_string() };
            c.response.on_hover_text(full).on_disabled_hover_text(tip);
        }
    }
    picked
}

/// What names the list to a screen reader: the label beside it, or itself, with this tip.
pub(super) enum Name<'a> {
    Label(egui::Id),
    Own(&'a str),
}

/// The Profile group's rows: the list, where its origin goes on the plane, then the profile's own sizes. `id` is what "="
/// names the sweep by. What the list picked.
fn rows(ui: &mut Ui, rows: &mut Rows, id: &str, u: &mut ProfileUse, definition: Option<&Family>, choices: &Choices) -> Option<Choice> {
    let l = ui.label(t("Profile"));
    let picked = list(ui, ("properties-sweep-profile", width(ui) + 26.0), Some(u), choices, Name::Label(l.id));
    ui.end_row();
    let [x, y] = &mut u.offset;
    rows.number(ui, t("Horizontal Offset"), x, Holds::Length, id.to_string(), NestedSlot::X);
    rows.number(ui, t("Vertical Offset"), y, Holds::Length, id.to_string(), NestedSlot::Y);
    rows.number(ui, t("Angle"), &mut u.angle, Holds::Angle, id.to_string(), NestedSlot::Angle);
    let l = ui.label(t("Flip"));
    let tip = t("Flip: the profile turned over, to stand out the other side of the path");
    ui.add(egui::Checkbox::without_text(&mut u.flip)).labelled_by(l.id).on_hover_text(tip);
    ui.end_row();
    if let Some(f) = definition {
        let own = f.values(&u.type_name, &BTreeMap::new()).unwrap_or_default();
        parameter_rows(ui, rows, f.parameters.iter().filter(|p| settable(p)), &own, &mut u.params, id);
    }
    picked
}

impl BimApp {
    /// The Sweep panel's Select Profile and Load Profile, under Edit Profile. A swept blend's two profiles are drawn alone.
    pub(super) fn select_profile(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, sweep: bool) {
        let model = Arc::clone(&self.session.model);
        let choices = if sweep { ed.profile_choices(&model.families) } else { Choices::default() };
        let now = ed.sketch.as_ref().and_then(|s| s.profile.as_ref()).map(|p| p.used.clone());
        let tip = if sweep {
            t("Select Profile: sweep a profile family, from this family or the project, or the profile drawn with Edit Profile")
        } else {
            t("A swept blend's two profiles are drawn, with Profile 1 and Profile 2")
        };
        let mut picked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            picked = ui.add_enabled_ui(sweep, |ui| list(ui, ("sweep-profile", 150.0), now.as_ref(), &choices, Name::Own(tip))).inner;
            let tip = msg!("Flip: the profile turned over, to stand out the other side of the path");
            let flipped = now.as_ref().is_some_and(|u| u.flip);
            if ui.add_enabled_ui(now.is_some(), |ui| crate::small_button(ui, Icon::Flip, "Flip", flipped, tip)).inner.clicked()
                && let Some(p) = ed.sketch.as_mut().and_then(|s| s.profile.as_mut())
            {
                p.used.flip = !p.used.flip;
            }
        });
        if let Some(c) = picked {
            self.say_pick(ed.pick_profile(&model.families, c));
        }
        if sweep {
            let tip = msg!("Load Profile: a profile family's file, loaded into this family and swept");
            if crate::stacked_button(ui, Icon::LoadFamily, msg!("Load Profile"), false, tip).clicked() {
                ed.ask.load_profile = true;
            }
        }
    }

    /// Properties' Profile group of the sweep being made, while a profile is picked for it.
    pub(super) fn picked_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let Some(mut p) = ed.sketch.as_mut().filter(|s| s.parent()).and_then(|s| s.profile.take()) else { return };
        let model = Arc::clone(&self.session.model);
        let definition = p.from_project.clone().or_else(|| nested::find(&ed.nested, &p.used.family).map(|n| Arc::new(n.family.clone())));
        let picked = self.profile_group(ui, ed, MAKING, &mut p.used, definition.as_deref());
        if let Some(s) = ed.sketch.as_mut() {
            s.profile = Some(p);
        }
        if let Some(c) = picked {
            self.say_pick(ed.pick_profile(&model.families, c));
        }
        if let Some(why) = ed.picked_problem() {
            ui.add(egui::Label::new(RichText::new(why).color(pal().error)).wrap());
        }
    }

    /// Properties' Profile group of finished sweep `i`, where it takes its profile from a family.
    pub(super) fn family_sweep_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let used = |ed: &mut FamilyEditor| -> Option<ProfileUse> { ed.forms.get(i)?.original.sweep.as_ref()?.family.clone() };
        let Some(mut u) = used(ed) else { return };
        let definition = nested::find(&ed.nested, &u.family).map(|n| n.family.clone());
        let id = format!("{}{i}", SWEEP);
        let picked = self.profile_group(ui, ed, &id, &mut u, definition.as_ref());
        if let Some(s) = ed.forms.get_mut(i).and_then(|f| f.original.sweep.as_mut()) {
            s.family = Some(u);
        }
        if let Some(c) = picked {
            let model = Arc::clone(&self.session.model);
            self.say_pick(ed.change_profile(&model.families, i, c));
        }
    }

    /// The status bar after a pick: why it was refused, or nothing.
    fn say_pick(&mut self, done: Result<(), String>) {
        self.status = match done {
            Ok(()) => Status::default(),
            Err(text) => Status { text, error: true, folders: Vec::new() },
        };
    }

    /// The Profile group on `u`, "=" asked for given to `ed`: what the list picked.
    fn profile_group(
        &self,
        ui: &mut Ui,
        ed: &mut FamilyEditor,
        id: &str,
        u: &mut ProfileUse,
        definition: Option<&Family>,
    ) -> Option<Choice> {
        let model = &self.session.model;
        let materials: Vec<String> = model.materials.keys().cloned().collect();
        let (values, params, choices) = (ed.values(), ed.parameter_kinds(), ed.profile_choices(&model.families));
        let mut r = Rows { params: &params, values: &values, units: model.units, materials: &materials, asked: None };
        let mut picked = None;
        group(ui, msg!("Profile"), |ui| picked = rows(ui, &mut r, id, u, definition, &choices));
        if choices.project.iter().any(|(f, _, replaces)| *replaces && *f == u.family) {
            let note = tf("The project's {} differs from this family's copy: pick it in the list to take it.", &[&u.family]);
            ui.add(egui::Label::new(RichText::new(note).color(pal().muted)).wrap());
        }
        if r.asked.is_some() {
            ed.associating = r.asked;
        }
        picked
    }

    /// The project's profile `ed` wants in place of its own of that name: loaded into document `doc`, asking first.
    pub(super) fn replace_profile(&mut self, doc: tabs::DocId, wanted: Option<Wanted>) {
        let Some(w) = wanted else { return };
        let Some(family) = self.session.model.families.get(&w.family).cloned() else { return };
        self.nest_family(w.family, family, exists::After::Nest { doc, sweep: true });
    }

    /// Profile `name`, just loaded into `ed`, picked: the type wanted of it, else its first, for the sweep it was wanted for,
    /// else the one being made.
    pub(super) fn pick_loaded(&mut self, ed: &mut FamilyEditor, name: &str) {
        let Some(n) = nested::find(&ed.nested, name) else { return };
        let wanted = ed.profile_wanted.take().filter(|w| w.family == name && n.family.types.contains_key(&w.type_name));
        let first = n.family.types.keys().next().cloned().unwrap_or_default();
        let (type_name, form) = wanted.map_or((first, None), |w| (w.type_name, w.form));
        let choice = Choice::Family(name.to_string(), type_name);
        let none = BTreeMap::new();
        self.say_pick(match form {
            Some(i) => ed.change_profile(&none, i, choice),
            None => ed.pick_profile(&none, choice),
        });
    }

    /// Load Profile in family document `doc`: the profile family in the file at `path` loaded into it and picked for the sweep
    /// being made, asking first where it nests one of that name otherwise. A family of another kind is refused, nothing loaded.
    pub(crate) fn load_profile_file(&mut self, doc: tabs::DocId, path: &std::path::Path) {
        if self.doc(doc).is_none() {
            self.document_closed();
            return;
        }
        match read_family_file(path) {
            Ok((name, family)) if family.is_profile() && !family.profile.is_empty() => {
                if let Some(ed) = self.family_of_mut(doc) {
                    ed.profile_wanted = None;
                }
                self.nest_family(name, family, exists::After::Nest { doc, sweep: true });
            }
            Ok((name, _)) => {
                let text = tf("{} isn't a profile family with an outline: nothing was loaded", &[&name]);
                self.status = Status { text, error: true, folders: Vec::new() };
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }
}
